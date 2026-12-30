//! Podcast commands: the network and the downloads of Episodes, all away from the threads that
//! answer the window, because a podcast's server may take half a minute to say nothing.
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use fukikae_api::{parts, ApiError, EpisodeDownload, FeedToRead, FoundPodcastDto, PodcastDto, PodcastsDto, StudyEpisode};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::log::{self, Step};
use crate::{with_api, App, Res};

/// Runs `work` where it may wait for a server.
async fn slowly<T: Send + 'static>(work: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    let done = tauri::async_runtime::spawn_blocking(work).await;
    done.unwrap_or_else(|_| Err(ApiError::Busy("Lỗi không mong muốn, chi tiết trong nhật ký (Cài đặt, Mở thư mục nhật ký).".into())))
}

// ---------- reading ----------

/// What the Podcast screen shows without the network.
#[tauri::command(async)]
pub fn podcasts(app: State<App>) -> Res<PodcastsDto> {
    app.with(|a| a.podcasts())
}

/// A Podcast as it was last read, or `None` when it has to be read first.
#[tauri::command(async)]
pub fn podcast(app: State<App>, feed: String) -> Res<Option<PodcastDto>> {
    app.with(|a| a.podcast(&feed))
}

fn ytdlp(handle: &AppHandle) -> Res<Option<fukikae_api::YtDlp>> {
    let app = handle.state::<App>();
    crate::ytdlp(&app.paths, &app.models)
}

/// Returns the address the Podcast is kept under.
fn read(handle: &AppHandle, feed: &FeedToRead) -> Res<String> {
    let reading = feed.read(&|| ytdlp(handle)).inspect_err(|e| log::error(&format!("podcast {}: {e} {e:?}", fukikae_api::for_log(&feed.feed))))?;
    with_api(handle, |a| a.feed_was_read(feed, reading, Utc::now()))
}

/// Reads a Podcast from its server. With `older`, more of its old Episodes than before.
#[tauri::command]
pub async fn read_podcast(handle: AppHandle, link: String, older: bool) -> Res<PodcastDto> {
    slowly(move || {
        let feed = with_api(&handle, |a| a.feed_to_read(&link, older))?;
        let kept = read(&handle, &feed)?;
        with_api(&handle, |a| a.podcast(&kept))?.ok_or(ApiError::NotFound)
    })
    .await
}

#[tauri::command]
pub async fn search_podcasts(name: String) -> Res<Vec<FoundPodcastDto>> {
    slowly(move || fukikae_api::search_podcasts(fukikae_api::APPLE, &name).inspect_err(|e| log::error(&format!("podcast directory: {e}")))).await
}

/// YouTube channels by name.
#[tauri::command]
pub async fn search_channels(handle: AppHandle, name: String) -> Res<Vec<FoundPodcastDto>> {
    slowly(move || fukikae_api::search_channels(&|| ytdlp(&handle), &name).inspect_err(|e| log::error(&format!("channel search: {e} {e:?}")))).await
}

/// The picture at an address of a feed, as a file the window may show.
#[tauri::command]
pub async fn podcast_art(handle: AppHandle, address: String) -> Res<String> {
    slowly(move || {
        let app = handle.state::<App>();
        let ffmpeg = parts::ffmpeg(&app.models).ok();
        Ok(fukikae_api::podcast_art(&address, &app.paths.covers(), ffmpeg.as_ref())?.display().to_string())
    })
    .await
}

/// Reads every followed Podcast, a few at a time. One that fails keeps its Episodes and does
/// not hold up the others. Returns how many failed.
fn read_all(handle: &AppHandle, channels: bool) -> Res<usize> {
    let feeds = with_api(handle, |a| a.feeds_to_read(channels))?;
    let (next, failed) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|s| {
        for _ in 0..feeds.len().min(4) {
            s.spawn(|| {
                while let Some(feed) = feeds.get(next.fetch_add(1, Ordering::SeqCst)) {
                    if read(handle, feed).is_err() {
                        failed.fetch_add(1, Ordering::SeqCst);
                    }
                }
            });
        }
    });
    let _ = handle.emit("podcasts-changed", ());
    Ok(failed.into_inner())
}

#[tauri::command]
pub async fn refresh_podcasts(handle: AppHandle) -> Res<usize> {
    slowly(move || read_all(&handle, true)).await
}

/// Reads the followed Podcasts soon after the start and every hour, also from the tray;
/// YouTube channels only every sixth time.
/// It downloads no Episode and shows no notification.
pub fn keep_up(handle: AppHandle) {
    std::thread::spawn(move || {
        // The start is busy enough.
        std::thread::sleep(Duration::from_secs(6));
        let mut hour = 0u64;
        loop {
            // Each failure is in the log already.
            let _ = read_all(&handle, hour.is_multiple_of(6));
            hour += 1;
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
}

#[tauri::command(async)]
pub fn follow_podcast(app: State<App>, feed: String) -> Res<()> {
    app.with(|a| a.follow(&feed, Utc::now()))
}

#[tauri::command(async)]
pub fn unfollow_podcast(app: State<App>, feed: String) -> Res<()> {
    app.with(|a| a.unfollow(&feed))
}

/// The new Episodes of one Podcast, or of all of them, are not new any more.
#[tauri::command(async)]
pub fn episodes_seen(app: State<App>, feed: Option<String>) -> Res<()> {
    app.with(|a| a.episodes_seen(feed.as_deref()))
}

#[tauri::command(async)]
pub fn episode_notes(app: State<App>, feed: String, key: String) -> Res<String> {
    app.with(|a| a.episode_notes(&feed, &key))
}

// ---------- downloading ----------

/// One Episode waiting for its download or in the middle of it.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Downloading {
    key: String,
    title: String,
    /// The Source that gets its audio back, if it had one before.
    source_id: Option<i64>,
    running: bool,
    done: u64,
    /// 0 when the server does not say.
    total: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct EpisodeDone {
    key: String,
    title: String,
    /// `None` after a stop or a failure.
    source_id: Option<i64>,
    /// The audio has another length than before, so the Lines may be off.
    shifted: bool,
    error: Option<String>,
}

struct Entry {
    shown: Downloading,
    download: EpisodeDownload,
    stop: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct Queue(Mutex<Episodes>);

#[derive(Default)]
struct Episodes {
    /// The first one is being downloaded.
    all: Vec<Entry>,
    /// Whether a thread is working through them.
    working: bool,
}

impl Queue {
    fn with<T>(&self, f: impl FnOnce(&mut Episodes) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(|p| p.into_inner()))
    }
}

fn add(handle: &AppHandle, download: EpisodeDownload, source_id: Option<i64>) {
    let key = download.key().to_string();
    let shown = Downloading { key, title: download.title.clone(), source_id, running: false, done: 0, total: 0 };
    let idle = handle.state::<App>().episodes.with(|q| {
        if q.all.iter().any(|e| e.shown.key == shown.key) {
            return false;
        }
        q.all.push(Entry { shown: shown.clone(), download, stop: Arc::default() });
        let _ = handle.emit("episode-progress", shown);
        !std::mem::replace(&mut q.working, true)
    });
    if idle {
        let handle = handle.clone();
        std::thread::spawn(move || work_through(&handle));
    }
}

/// Downloads one Episode after another until none is waiting.
fn work_through(handle: &AppHandle) {
    let queue = &handle.state::<App>().episodes;
    while let Some((download, stop, mut shown)) = queue.with(|q| {
        let next = q.all.first_mut().map(|e| {
            e.shown.running = true;
            (e.download.clone(), e.stop.clone(), e.shown.clone())
        });
        q.working = next.is_some();
        next
    }) {
        let step = Step::begin("episode", "tải một tập podcast");
        let _ = handle.emit("episode-progress", &shown);
        let mut last = 0u64;
        let mut progress = |done: u64, total: u64| {
            // About two hundred events, or one for each MB when nobody knows the size.
            if done == total || done.saturating_sub(last) >= if total > 0 { total / 200 } else { 1_000_000 } {
                last = done;
                (shown.done, shown.total) = (done, total);
                queue.with(|q| q.all.iter_mut().filter(|e| e.shown.key == shown.key).for_each(|e| e.shown = shown.clone()));
                let _ = handle.emit("episode-progress", &shown);
            }
        };
        // A panic is logged by the hook; the ones waiting must still get their turn.
        let added = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let ffmpeg = parts::ffmpeg(&handle.state::<App>().models)?;
            let arrived = download.run(&ffmpeg, &mut progress, &stop, &mut |why| log::info(&format!("episode {}: {why}", download.key())))?;
            with_api(handle, |a| a.episode_arrived(&download, arrived))
        }))
        .unwrap_or_else(|_| Err(ApiError::Media("Lỗi không mong muốn, chi tiết trong nhật ký (Cài đặt, Mở thư mục nhật ký).".into())));
        drop(step);
        queue.with(|q| q.all.retain(|e| e.shown.key != download.key()));
        match &added {
            Ok(a) => log::info(&format!("episode {} is source {}", download.key(), a.source_id)),
            Err(e) => log::error(&format!("episode {} from {}: {e}", download.key(), download.for_log())),
        }
        let _ = handle.state::<App>().covers.send(());
        done(handle, &download, added.as_ref().ok().map(|a| (a.source_id, a.shifted)), added.err());
    }
}

fn done(handle: &AppHandle, download: &EpisodeDownload, added: Option<(i64, bool)>, error: Option<ApiError>) {
    let _ = handle.emit(
        "episode-done",
        EpisodeDone {
            key: download.key().into(),
            title: download.title.clone(),
            source_id: added.map(|a| a.0),
            shifted: added.is_some_and(|a| a.1),
            error: error.filter(|e| !matches!(e, ApiError::Cancelled)).map(|e| e.to_string()),
        },
    );
}

/// Returns the Source of an Episode that is in the Library already. Otherwise it is downloaded,
/// and an `episode-done` event says when it is there.
#[tauri::command(async)]
pub fn study_episode(handle: AppHandle, app: State<App>, feed: String, key: String) -> Res<Option<i64>> {
    match app.with(|a| a.study_episode(&feed, &key))? {
        StudyEpisode::Open(id) => Ok(Some(id)),
        StudyEpisode::Download(d) => {
            // The window plays what ffmpeg makes of the file.
            parts::ffmpeg(&app.models)?;
            add(&handle, d, None);
            Ok(None)
        }
    }
}

/// Downloads the audio of a Source again.
#[tauri::command(async)]
pub fn episode_audio_again(handle: AppHandle, app: State<App>, source_id: i64) -> Res<()> {
    parts::ffmpeg(&app.models)?;
    let download = app.with(|a| a.audio_again(source_id))?;
    add(&handle, download, Some(source_id));
    Ok(())
}

#[tauri::command(async)]
pub fn episode_downloads(app: State<App>) -> Vec<Downloading> {
    app.episodes.with(|q| q.all.iter().map(|e| e.shown.clone()).collect())
}

fn stop(handle: &AppHandle, wanted: impl Fn(&Entry) -> bool) {
    let waiting = handle.state::<App>().episodes.with(|q| {
        q.all.iter().filter(|e| wanted(e)).for_each(|e| e.stop.store(true, Ordering::SeqCst));
        // The one in the middle of its download ends by itself.
        q.all.extract_if(.., |e| !e.shown.running && wanted(e)).collect::<Vec<_>>()
    });
    for e in waiting {
        done(handle, &e.download, None, None);
    }
}

#[tauri::command(async)]
pub fn stop_episode(handle: AppHandle, key: String) {
    stop(&handle, |e| e.shown.key == key);
}

/// The Source is being deleted: it needs no audio.
pub fn stop_for_source(handle: &AppHandle, source_id: i64) {
    stop(handle, |e| e.shown.source_id == Some(source_id));
}
