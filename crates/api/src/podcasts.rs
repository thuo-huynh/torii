//! Podcasts: opening and following them, and bringing an Episode into the Library.
//!
//! Everything slow (feeds, pictures, audio) is a function or a value that needs no [`Api`], so
//! the database stays free: ask the Api what to do, do it, then hand the result back.
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use chrono::{DateTime, Utc};
use fukikae_core::language::{detect, Lang};
use fukikae_media::Ffmpeg;
use fukikae_podcast::{Episode, Error, Feed, TranscriptLink, Version};
use fukikae_youtube::channel::{self, Channel, Video};
use fukikae_youtube::ytdlp::YtDlp;
use fukikae_youtube::YtError;
use fukikae_store::{EpisodeOrigin, SourceKind, TrackOrigin};

use crate::covers::name_of;
use crate::import::PreparedTrack;
use crate::{Api, ApiError, EpisodeDto, FollowedDto, FoundPodcastDto, NewEpisodeDto, PodcastDto, PodcastsDto, Result, StarterDto};

pub use fukikae_podcast::{directory::APPLE, for_log, Reading};

/// Files the window may play from the folder of Episodes.
pub const AUDIO_EXTS: &[&str] = &["m4a", "ogg", "wav"];
/// Where Episodes are kept, in the data folder (ADR 0021).
const EPISODES: &str = "podcasts";
/// Two downloads of one Episode this far apart in length have different advertisements in them.
const SAME_LENGTH_MS: u64 = 1500;
/// How many videos of a YouTube channel are asked for at a time.
const VIDEOS: usize = 100;

/// The last few Podcasts opened without following them, newest last.
#[derive(Default)]
pub(crate) struct Opened(RefCell<Vec<(String, Feed)>>);

impl Opened {
    fn put(&self, feed_url: &str, feed: Feed) {
        let mut all = self.0.borrow_mut();
        all.retain(|(url, _)| url != feed_url);
        if all.len() >= 6 {
            all.remove(0);
        }
        all.push((feed_url.into(), feed));
    }

    fn get(&self, feed_url: &str) -> Option<Feed> {
        self.0.borrow().iter().find(|(url, _)| url == feed_url).map(|(_, f)| f.clone())
    }
}

fn feed_error(e: Error) -> ApiError {
    match e {
        Error::Address => ApiError::PodcastLink,
        Error::NoEpisodes => ApiError::PodcastEmpty,
        Error::TooLarge => ApiError::PodcastTooLarge,
        Error::Timeout => ApiError::PodcastTimeout,
        Error::Offline(_) => ApiError::PodcastOffline,
        Error::Refused(code) => ApiError::PodcastRefused(code),
        _ => ApiError::NotAPodcast,
    }
}

fn audio_error(e: Error) -> ApiError {
    match e {
        Error::Cancelled => ApiError::Cancelled,
        Error::DiskFull => ApiError::DiskFull,
        Error::Disk(e) => ApiError::File { path: EPISODES.into(), reason: e },
        Error::Refused(code) => ApiError::AudioRefused(code),
        Error::Offline(_) | Error::Timeout => ApiError::AudioOffline,
        _ => ApiError::NotAudio,
    }
}

fn channel_error(e: YtError) -> ApiError {
    match e {
        YtError::Network(_) => ApiError::ChannelOffline,
        YtError::Missing(_) => ApiError::ChannelMissing,
        e if crate::limited(&e.to_string()) => ApiError::ChannelLimited,
        e => ApiError::ChannelUnread(e.to_string()),
    }
}

/// The address of a feed or a YouTube channel as Torii keeps it, checked before anything goes to
/// the network.
pub fn podcast_address(link: &str) -> Result<String> {
    if let Some(channel) = channel::link(link) {
        return Ok(channel);
    }
    fukikae_podcast::web_address(link).ok_or(ApiError::PodcastLink)
}

/// Gives yt-dlp, when something needs it.
pub type GetYtDlp<'a> = &'a dyn Fn() -> Result<Option<YtDlp>>;

/// A Podcast to read, and what Torii has of it already.
#[derive(Debug, Clone)]
pub struct FeedToRead {
    pub feed: String,
    how: How,
}

#[derive(Debug, Clone)]
enum How {
    Feed(Version),
    /// A YouTube channel. Its feed, on the server `base`, is enough when it reaches back to a
    /// video that is `known`; otherwise `count` videos are listed.
    Channel { base: String, known: HashSet<String>, count: usize },
}

/// What was read of a Podcast.
#[derive(Debug)]
pub enum WasRead {
    Feed(Reading),
    /// The videos that were listed, and those in the feed.
    Channel(Channel, Vec<Video>),
    Newest(Vec<Video>),
}

impl FeedToRead {
    /// Asks the server. Takes seconds.
    pub fn read(&self, ytdlp: GetYtDlp) -> Result<WasRead> {
        match &self.how {
            How::Feed(version) => fukikae_podcast::read(&self.feed, version).map(WasRead::Feed).map_err(feed_error),
            How::Channel { base, known, count } => {
                let mut asked = None;
                if let Some(id) = channel::id_in(&self.feed).filter(|_| !known.is_empty()) {
                    match channel::newest(base, id).map_err(channel_error) {
                        Ok(newest) if newest.is_empty() || newest.iter().any(|v| known.contains(&v.id)) => return Ok(WasRead::Newest(newest)),
                        Err(e @ (ApiError::ChannelOffline | ApiError::ChannelLimited)) => return Err(e),
                        // A feed that is out of order says nothing about the channel.
                        other => asked = Some(other.unwrap_or_default()),
                    }
                }
                let listed = with_ytdlp(ytdlp, |y| y.channel(&self.feed, *count))?;
                // Only the feed has dates. The list is good without them.
                let newest = asked.unwrap_or_else(|| channel::newest(base, &listed.id).unwrap_or_default());
                Ok(WasRead::Channel(listed, newest))
            }
        }
    }
}

fn with_ytdlp<T>(ytdlp: GetYtDlp, ask: impl FnMut(&YtDlp) -> std::result::Result<T, YtError>) -> Result<T> {
    let tool = ytdlp()?.ok_or_else(|| crate::parts::missing("ytdlp"))?;
    crate::with_fresh_ytdlp(&tool, ask).map_err(channel_error)
}

/// An Episode of a channel. It becomes an ordinary YouTube Source, so it has no audio of its own.
fn video_episode(v: Video) -> Episode {
    Episode { key: v.id, title: v.title, notes: String::new(), audio: None, duration_ms: v.duration_ms, published_at: v.published_at, art: None, transcripts: Vec::new() }
}

fn channel_feed(c: Channel) -> Feed {
    Feed { title: c.title, author: c.handle, art: c.art, about: c.about, episodes: c.videos.into_iter().map(video_episode).collect(), complete: c.complete }
}

/// Puts the newest videos on top of those Torii has. What the feed says is exact, but it does
/// not say how long a video is.
fn put_newest(feed: &mut Feed, newest: Vec<Video>) {
    let mut top: Vec<Episode> = newest.into_iter().map(video_episode).collect();
    feed.episodes.retain(|old| match top.iter_mut().find(|e| e.key == old.key) {
        Some(e) => {
            e.duration_ms = old.duration_ms;
            false
        }
        None => true,
    });
    top.append(&mut feed.episodes);
    feed.episodes = top;
}

/// YouTube channels by name.
pub fn search_channels(ytdlp: GetYtDlp, name: &str) -> Result<Vec<FoundPodcastDto>> {
    let found = with_ytdlp(ytdlp, |y| y.search_channels(name))?;
    Ok(found.into_iter().map(|f| FoundPodcastDto { feed: channel::address(&f.id), title: f.title, author: f.handle, art: f.art }).collect())
}

/// Podcasts by name from the directory at `base`, which is [`APPLE`] outside tests.
pub fn search_podcasts(base: &str, name: &str) -> Result<Vec<FoundPodcastDto>> {
    let found = fukikae_podcast::directory::search(base, name).map_err(|_| ApiError::Directory)?;
    Ok(found.into_iter().map(|f| FoundPodcastDto { feed: f.feed, title: f.title, author: f.author, art: f.art }).collect())
}

/// The picture at `address` as a file in `dir`, downloaded the first time. The window may only
/// show pictures from this computer, and those of podcasts are often far larger than it needs.
pub fn podcast_art(address: &str, dir: &Path, ffmpeg: Option<&Ffmpeg>) -> Result<PathBuf> {
    let file = dir.join(format!("art-{}.jpg", name_of(address)));
    if file.exists() {
        return Ok(file);
    }
    let io = |e: std::io::Error| ApiError::File { path: file.display().to_string(), reason: e.to_string() };
    let bytes = fukikae_podcast::picture(address).map_err(feed_error)?;
    std::fs::create_dir_all(dir).map_err(io)?;
    // The same picture can be asked for twice at once.
    static TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let turn = TURN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (raw, small) = (file.with_extension(format!("{turn}.raw")), file.with_extension(format!("{turn}.jpg")));
    std::fs::write(&raw, bytes).map_err(io)?;
    let shrunk = ffmpeg.is_some_and(|f| f.shrink(&raw, 600, &small).is_ok());
    let done = std::fs::rename(if shrunk { &small } else { &raw }, &file).map_err(io);
    let _ = std::fs::remove_file(&raw);
    let _ = std::fs::remove_file(&small);
    done.map(|()| file)
}

/// Removes what a download left behind when the app was closed in the middle of it.
pub(crate) fn sweep(data_dir: &Path) {
    for file in std::fs::read_dir(data_dir.join(EPISODES)).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if name.ends_with(".part") || name.ends_with(".tmp") || name.contains("-raw.") {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// What to do when the learner wants to study an Episode.
pub enum StudyEpisode {
    /// It is in the Library already.
    Open(i64),
    Download(EpisodeDownload),
}

/// The audio of an Episode still to be downloaded.
#[derive(Debug, Clone)]
pub struct EpisodeDownload {
    pub title: String,
    from: EpisodeOrigin,
    transcripts: Vec<TranscriptLink>,
    /// As the feed says.
    duration_ms: Option<u64>,
    /// The Source that lost its audio, when this is not the first download.
    source_id: Option<i64>,
    dir: PathBuf,
}

/// An Episode's audio on this computer, not yet in the Library.
#[derive(Debug)]
pub struct EpisodeArrived {
    file: PathBuf,
    duration_ms: Option<u64>,
    tracks: Vec<PreparedTrack>,
}

/// The Source an Episode became.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EpisodeAdded {
    pub source_id: i64,
    /// Downloaded again, the audio has another length: the Lines may be off.
    pub shifted: bool,
}

impl EpisodeDownload {
    pub fn key(&self) -> &str {
        &self.from.key
    }

    /// The address without what may be private in it.
    pub fn for_log(&self) -> String {
        for_log(&self.from.audio_url)
    }

    /// Downloads the audio, and the transcript if the feed has one that can be used. `skipped`
    /// hears why one cannot, for the log.
    pub fn run(&self, ffmpeg: &Ffmpeg, progress: &mut dyn FnMut(u64, u64), cancel: &AtomicBool, skipped: &mut dyn FnMut(&str)) -> Result<EpisodeArrived> {
        // Under another name until the window can play it, so nothing half done is in the way.
        let raw = fukikae_podcast::download(&self.from.audio_url, &self.dir, &format!("{}-raw", self.key()), progress, cancel).map_err(audio_error)?;
        let place = |ending: &str| self.dir.join(format!("{}.{ending}", self.key()));
        let made = place("tmp");
        let file = match ffmpeg.seekable_audio(&raw, &made) {
            Ok(true) => place("m4a"),
            Ok(false) => place(&raw.extension().unwrap_or_default().to_string_lossy()),
            Err(e) => {
                skipped(&format!("audio: {e}"));
                let _ = std::fs::remove_file(&raw);
                let _ = std::fs::remove_file(&made);
                return Err(if e.to_string().contains("No space left") { ApiError::DiskFull } else { ApiError::NotAudio });
            }
        };
        let from = if made.exists() { &made } else { &raw };
        let moved = std::fs::rename(from, &file).map_err(|e| ApiError::File { path: file.display().to_string(), reason: e.to_string() });
        let _ = std::fs::remove_file(&raw);
        let _ = std::fs::remove_file(&made);
        moved?;
        let duration_ms = ffmpeg.probe(&file).ok().and_then(|i| i.duration_ms).or(self.duration_ms);
        let tracks = if self.source_id.is_none() { self.transcript(skipped).into_iter().collect() } else { Vec::new() };
        Ok(EpisodeArrived { file, duration_ms, tracks })
    }

    fn transcript(&self, skipped: &mut dyn FnMut(&str)) -> Option<PreparedTrack> {
        // A feed can list one for every language.
        self.transcripts.iter().take(5).find_map(|link| {
            let cues = fukikae_podcast::transcript::fetch(link).map_err(|e| skipped(&format!("{:?} transcript: {e}", link.format))).ok()?;
            let all: String = cues.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n");
            if detect(&all) != Some(Lang::Ja) {
                skipped(&format!("{:?} transcript: not Japanese", link.format));
                return None;
            }
            Some(PreparedTrack { lang: Lang::Ja, origin: TrackOrigin::Feed, cues })
        })
    }
}

impl Api {
    /// Everything the Podcast screen shows without the network.
    pub fn podcasts(&self) -> Result<PodcastsDto> {
        let sources = self.store.episode_sources()?;
        let followed = self.store.followed_podcasts()?;
        let new_episodes = self.store.new_episodes(30)?;
        Ok(PodcastsDto {
            starters: starters().into_iter().filter(|s| !followed.iter().any(|f| f.feed_url == s.feed)).collect(),
            followed: followed.into_iter().map(|p| FollowedDto { feed: p.feed_url, title: p.title, author: p.author, art: p.art, read_at: p.read_at, new_count: p.new_count }).collect(),
            new_episodes: new_episodes
                .into_iter()
                .map(|n| NewEpisodeDto { art: n.episode.art.clone().or(n.podcast_art), episode: episode_dto(&n.feed_url, &n.episode, true, sources.get(&n.episode.key).copied()), feed: n.feed_url, podcast: n.podcast })
                .collect(),
        })
    }

    /// A Podcast as Torii has it now: followed, or opened since the start. Otherwise it has to
    /// be read first.
    pub fn podcast(&self, link: &str) -> Result<Option<PodcastDto>> {
        let feed_url = podcast_address(link)?;
        let saved = self.store.followed_podcast(&feed_url)?;
        let (read_at, new) = match &saved {
            Some(p) => (Some(p.read_at), p.new.clone()),
            None => Default::default(),
        };
        let Some(feed) = saved.map(|p| p.feed).or_else(|| self.opened.get(&feed_url)) else { return Ok(None) };
        let sources = self.store.episode_sources()?;
        Ok(Some(PodcastDto {
            episodes: feed.episodes.iter().map(|e| episode_dto(&feed_url, e, new.contains(&e.key), sources.get(&e.key).copied())).collect(),
            feed: feed_url,
            title: feed.title,
            author: feed.author,
            art: feed.art,
            about: feed.about,
            more: !feed.complete,
            followed: read_at.is_some(),
            read_at,
        }))
    }

    /// Asks `base` instead of YouTube for the feeds of channels.
    pub fn with_youtube(mut self, base: &str) -> Self {
        self.youtube = base.into();
        self
    }

    /// What [`FeedToRead::read`] needs to know about one Podcast. With `older`, older Episodes
    /// than those Torii has are asked for too.
    pub fn feed_to_read(&self, link: &str, older: bool) -> Result<FeedToRead> {
        let feed = podcast_address(link)?;
        let saved = self.store.followed_podcast(&feed)?;
        if channel::link(&feed).is_none() {
            return Ok(FeedToRead { feed, how: How::Feed(saved.map(|p| p.version).unwrap_or_default()) });
        }
        let known: HashSet<String> = saved.map(|p| p.feed).or_else(|| self.opened.get(&feed)).into_iter().flat_map(|f| f.episodes).map(|e| e.key).collect();
        let count = if older { known.len() + VIDEOS } else { known.len().max(VIDEOS) };
        let how = How::Channel { base: self.youtube.clone(), known: if older { HashSet::new() } else { known }, count };
        Ok(FeedToRead { feed, how })
    }

    /// Every followed Podcast, to look for new Episodes. YouTube limits those who ask often, so
    /// its channels can be left out.
    pub fn feeds_to_read(&self, channels: bool) -> Result<Vec<FeedToRead>> {
        let followed = self.store.followed_podcasts()?;
        followed.iter().filter(|p| channels || channel::id_in(&p.feed_url).is_none()).map(|p| self.feed_to_read(&p.feed_url, false)).collect()
    }

    /// Keeps what was read. A Podcast that is not followed, or not any more, is only remembered
    /// until the app closes. Returns the address it is kept under: a link to a channel by name
    /// becomes the one with its id.
    pub fn feed_was_read(&self, feed: &FeedToRead, reading: WasRead, at: DateTime<Utc>) -> Result<String> {
        let mut address = feed.feed.clone();
        let (read, version) = match reading {
            WasRead::Feed(Reading::Same) => {
                self.store.podcast_unchanged(&address, at)?;
                return Ok(address);
            }
            WasRead::Feed(Reading::New(read, version)) => (read, version),
            WasRead::Channel(c, newest) => {
                address = channel::address(&c.id);
                if c.videos.is_empty() && c.complete {
                    return Err(ApiError::ChannelMissing);
                }
                let mut feed = channel_feed(c);
                put_newest(&mut feed, newest);
                // The list has no dates, so those Torii already had stay.
                let dates: HashMap<String, _> = self.feed_of(&address).map(|f| f.episodes).unwrap_or_default().into_iter().map(|e| (e.key, e.published_at)).collect();
                for e in feed.episodes.iter_mut().filter(|e| e.published_at.is_none()) {
                    e.published_at = dates.get(&e.key).copied().flatten();
                }
                (feed, Version::default())
            }
            WasRead::Newest(videos) => {
                // Closed or unfollowed while YouTube answered.
                let Ok(mut known) = self.feed_of(&address) else { return Ok(address) };
                put_newest(&mut known, videos);
                (known, Version::default())
            }
        };
        if self.store.followed_podcast(&address)?.is_some() {
            self.store.save_podcast(&address, &read, &version, at)?;
        } else {
            self.opened.put(&address, read);
        }
        Ok(address)
    }

    /// Follows a Podcast that is open. Following it twice changes nothing.
    pub fn follow(&self, link: &str, at: DateTime<Utc>) -> Result<()> {
        let feed_url = podcast_address(link)?;
        if self.store.followed_podcast(&feed_url)?.is_some() {
            return Ok(());
        }
        let feed = self.opened.get(&feed_url).ok_or(ApiError::NotFound)?;
        // No version: the server is asked for the whole feed once more, which is cheap and safe.
        Ok(self.store.save_podcast(&feed_url, &feed, &Version::default(), at)?)
    }

    /// Stops following. The Podcast stays open, and Sources made from its Episodes stay too.
    pub fn unfollow(&self, link: &str) -> Result<()> {
        let feed_url = podcast_address(link)?;
        if let Some(p) = self.store.followed_podcast(&feed_url)? {
            self.opened.put(&feed_url, p.feed);
            self.store.unfollow(&feed_url)?;
        }
        Ok(())
    }

    /// The learner has seen the new Episodes of one Podcast, or of all.
    pub fn episodes_seen(&self, link: Option<&str>) -> Result<()> {
        let feed_url = link.map(podcast_address).transpose()?;
        Ok(self.store.episodes_seen(feed_url.as_deref())?)
    }

    fn feed_of(&self, feed_url: &str) -> Result<Feed> {
        let saved = self.store.followed_podcast(feed_url)?.map(|p| p.feed);
        saved.or_else(|| self.opened.get(feed_url)).ok_or(ApiError::NotFound)
    }

    /// What the feed says about an Episode, as plain text.
    pub fn episode_notes(&self, link: &str, key: &str) -> Result<String> {
        let feed = self.feed_of(&podcast_address(link)?)?;
        feed.episodes.into_iter().find(|e| e.key == key).map(|e| e.notes).ok_or(ApiError::NotFound)
    }

    /// Opens the Source of an Episode, or says what to download to make one.
    pub fn study_episode(&self, link: &str, key: &str) -> Result<StudyEpisode> {
        if let Some(id) = self.store.find_source(SourceKind::Podcast, key)? {
            return Ok(StudyEpisode::Open(id));
        }
        let feed = self.feed_of(&podcast_address(link)?)?;
        let e = feed.episodes.into_iter().find(|e| e.key == key).ok_or(ApiError::NotFound)?;
        Ok(StudyEpisode::Download(EpisodeDownload {
            title: e.title,
            from: EpisodeOrigin { key: e.key, podcast: feed.title, audio_url: e.audio.ok_or(ApiError::NotAudio)?, art: e.art.or(feed.art) },
            transcripts: e.transcripts,
            duration_ms: e.duration_ms,
            source_id: None,
            dir: self.data_dir.join(EPISODES),
        }))
    }

    /// What to download for a Source whose audio is gone, such as after a restore.
    pub fn audio_again(&self, source_id: i64) -> Result<EpisodeDownload> {
        let from = self.store.episode_origin(source_id)?.ok_or(ApiError::NotFound)?;
        Ok(EpisodeDownload { title: self.store.source(source_id)?.title, from, transcripts: Vec::new(), duration_ms: None, source_id: Some(source_id), dir: self.data_dir.join(EPISODES) })
    }

    /// Puts a downloaded Episode in the Library, or gives a Source its audio back. If that
    /// fails the file goes too.
    pub fn episode_arrived(&self, download: &EpisodeDownload, arrived: EpisodeArrived) -> Result<EpisodeAdded> {
        let file = arrived.file.clone();
        self.place_episode(download, arrived).inspect_err(|_| {
            let _ = std::fs::remove_file(file);
        })
    }

    fn place_episode(&self, download: &EpisodeDownload, arrived: EpisodeArrived) -> Result<EpisodeAdded> {
        let name = arrived.file.file_name().unwrap_or_default().to_string_lossy();
        // Relative, so a backup works on another computer.
        let media = format!("{EPISODES}/{name}");
        if let Some(source_id) = download.source_id {
            let before = self.store.source(source_id)?;
            self.store.set_media_path(source_id, &media)?;
            if let Some(old) = before.media_path.map(|m| self.episode_file(&m)).filter(|old| *old != arrived.file) {
                let _ = std::fs::remove_file(old);
            }
            let shifted = matches!((before.duration_ms, arrived.duration_ms), (Some(a), Some(b)) if a.abs_diff(b) > SAME_LENGTH_MS);
            if let Some(ms) = arrived.duration_ms {
                self.store.set_duration(source_id, ms)?;
            }
            return Ok(EpisodeAdded { source_id, shifted });
        }
        let source_id = self.store.add_episode_source(&download.title, &download.from, &media, arrived.duration_ms)?;
        if let Err(e) = self.add_tracks_and_pair(source_id, arrived.tracks) {
            let _ = self.store.delete_source(source_id);
            return Err(e);
        }
        Ok(EpisodeAdded { source_id, shifted: false })
    }

    /// The file of an Episode from what the database says. Only its name counts, so a crafted
    /// backup cannot reach files elsewhere.
    pub(crate) fn episode_file(&self, media: &str) -> PathBuf {
        let name = media.rsplit(['/', '\\']).next().filter(|n| !matches!(*n, "" | "." | "..") && !n.contains(':')).unwrap_or("missing");
        self.data_dir.join(EPISODES).join(name)
    }

    /// What the window plays for a Source.
    pub(crate) fn media_path(&self, kind: SourceKind, media: Option<String>) -> String {
        match (kind, media) {
            (SourceKind::Podcast, Some(m)) => self.episode_file(&m).display().to_string(),
            (_, m) => m.unwrap_or_default(),
        }
    }
}

fn episode_dto(feed: &str, e: &Episode, is_new: bool, source_id: Option<i64>) -> EpisodeDto {
    EpisodeDto {
        key: e.key.clone(),
        title: e.title.clone(),
        duration_ms: e.duration_ms,
        published_at: e.published_at,
        has_audio: e.audio.is_some() || channel::id_in(feed).is_some(),
        has_transcript: !e.transcripts.is_empty(),
        is_new,
        source_id,
    }
}

/// Podcasts for somebody who does not know any. Only feeds that were read, found to be
/// Japanese and downloaded from belong in the list.
pub fn starters() -> Vec<StarterDto> {
    serde_json::from_str(include_str!("starters.json")).expect("checked by a test")
}
