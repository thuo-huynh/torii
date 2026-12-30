//! YouTube channels as Podcasts. A stand-in script plays yt-dlp, and a small server YouTube's feeds.
#![cfg(unix)]
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use chrono::{Duration, Utc};
use fukikae_api::{Api, ApiError, PodcastDto, YtDlp};

const ID: &str = "UCmpkIzF3xFzhPez7gXOyhVg";
const NAMED: &str = "https://www.youtube.com/@yurugengo";

fn address() -> String {
    format!("https://www.youtube.com/channel/{ID}")
}

fn video(n: usize) -> String {
    format!("video-{n:05}")
}

struct Place {
    dir: tempfile::TempDir,
    base: String,
    /// What the feed answers: a status and a body.
    feed: Arc<Mutex<(u16, String)>>,
}

impl Place {
    fn new() -> Place {
        let dir = tempfile::tempdir().unwrap();
        // Prints `list.json` for as many videos as asked for, and notes how it was called.
        let script = format!(
            "#!/bin/sh\necho \"$*\" >> '{0}/calls'\n[ -f '{0}/error' ] && {{ cat '{0}/error' >&2; exit 1; }}\nfor a in \"$@\"; do case \"$a\" in 1:*) n=${{a#1:}};; esac; done\ncat '{0}/head'; head -n \"$n\" '{0}/videos' | paste -sd, -; echo ']}}'\n",
            dir.path().display()
        );
        std::fs::write(dir.path().join("yt-dlp"), script).unwrap();
        std::fs::set_permissions(dir.path().join("yt-dlp"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let feed = Arc::new(Mutex::new((404, String::new())));
        let answer = feed.clone();
        std::thread::spawn(move || {
            for mut client in listener.incoming().flatten() {
                let asked = BufReader::new(client.try_clone().unwrap()).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).next().unwrap_or_default();
                let (status, body) = if asked.contains(&format!("playlist_id=UULF{} ", &ID[2..])) { answer.lock().unwrap().clone() } else { (400, String::new()) };
                let _ = client.write_all(format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
            }
        });
        Place { dir, base, feed }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn api(&self) -> Api {
        Api::open(&self.file("data")).unwrap().with_youtube(&self.base)
    }

    /// The channel has these videos, newest first.
    fn videos(&self, numbers: impl Iterator<Item = usize>) {
        let head = format!(r#"{{"channel_id":"{ID}","channel":"ゆる言語学ラジオ","uploader_id":"@yurugengo","description":"言語の話","entries":["#);
        std::fs::write(self.file("head"), head).unwrap();
        let all: Vec<String> = numbers.map(|n| format!(r#"{{"id":"{}","title":"第{n}回","duration":60}}"#, video(n))).collect();
        std::fs::write(self.file("videos"), all.join("\n") + "\n").unwrap();
    }

    fn feed(&self, numbers: impl Iterator<Item = usize>) {
        let now = Utc::now().to_rfc3339();
        let entries: String = numbers.map(|n| format!("<entry><videoId>{}</videoId><title>第{n}回</title><published>{now}</published></entry>", video(n))).collect();
        *self.feed.lock().unwrap() = (200, format!("<feed>{entries}</feed>"));
    }

    fn ytdlp(&self) -> Result<Option<YtDlp>, ApiError> {
        Ok(Some(YtDlp { exe: self.file("yt-dlp"), ffmpeg_dir: None }))
    }

    fn calls(&self) -> usize {
        std::fs::read_to_string(self.file("calls")).unwrap_or_default().lines().count()
    }

    fn read(&self, api: &Api, link: &str, older: bool) -> Result<PodcastDto, ApiError> {
        let feed = api.feed_to_read(link, older)?;
        let read = feed.read(&|| self.ytdlp())?;
        let kept = api.feed_was_read(&feed, read, Utc::now())?;
        Ok(api.podcast(&kept)?.unwrap())
    }
}

fn titles(p: &PodcastDto) -> Vec<&str> {
    p.episodes.iter().map(|e| e.title.as_str()).collect()
}

#[test]
fn a_channel_opens_like_a_podcast_and_shows_older_videos_when_asked() {
    let p = Place::new();
    p.videos((1..=150).rev());
    p.feed([150].into_iter());
    let api = p.api();
    let show = p.read(&api, &format!("{NAMED}/videos"), false).unwrap();
    assert_eq!((show.feed, show.title.as_str(), show.author.as_str(), show.about.as_str()), (address(), "ゆる言語学ラジオ", "@yurugengo", "言語の話"));
    assert_eq!((show.episodes.len(), show.more, show.episodes[0].title.as_str()), (100, true, "第150回"));
    assert!(show.episodes[0].has_audio && show.episodes[0].published_at.is_some() && show.episodes[1].published_at.is_none());

    // Looking again takes only the feed.
    assert_eq!(p.read(&api, &address(), false).unwrap().episodes.len(), 100);
    assert_eq!(p.calls(), 1);

    let all = p.read(&api, &address(), true).unwrap();
    assert_eq!((all.episodes.len(), all.more), (150, false));
}

#[test]
fn new_videos_of_a_followed_channel_come_from_the_feed() {
    let p = Place::new();
    p.videos((1..=3).rev());
    let api = p.api();
    p.read(&api, &address(), false).unwrap();
    api.follow(&address(), Utc::now() - Duration::hours(1)).unwrap();
    assert!(api.feeds_to_read(false).unwrap().is_empty());
    assert_eq!(api.feeds_to_read(true).unwrap().len(), 1);

    p.feed((2..=4).rev());
    let show = p.read(&api, &address(), false).unwrap();
    assert_eq!(titles(&show), ["第4回", "第3回", "第2回", "第1回"]);
    assert_eq!(show.episodes.iter().map(|e| (e.is_new, e.duration_ms)).collect::<Vec<_>>(), [(true, None), (false, Some(60_000)), (false, Some(60_000)), (false, Some(60_000))]);
    assert_eq!(show.title, "ゆる言語学ラジオ");
    assert_eq!(p.calls(), 1);
    let new = api.podcasts().unwrap().new_episodes;
    assert_eq!((new.len(), new[0].feed.as_str(), new[0].episode.key.as_str()), (1, address().as_str(), "video-00004"));
}

#[test]
fn when_the_feed_no_longer_reaches_back_the_channel_is_listed() {
    let p = Place::new();
    p.videos((1..=3).rev());
    let api = p.api();
    p.read(&api, &address(), false).unwrap();
    p.videos((1..=30).rev());
    p.feed((16..=30).rev());
    assert_eq!(p.read(&api, &address(), false).unwrap().episodes.len(), 30);
}

#[test]
fn when_the_feed_is_out_of_order_the_channel_is_listed_and_dates_stay() {
    let p = Place::new();
    p.videos((1..=3).rev());
    p.feed((1..=3).rev());
    let api = p.api();
    p.read(&api, &address(), false).unwrap();
    api.follow(&address(), Utc::now()).unwrap();
    p.videos((1..=4).rev());
    *p.feed.lock().unwrap() = (503, String::new());
    let show = p.read(&api, &address(), false).unwrap();
    assert_eq!(titles(&show), ["第4回", "第3回", "第2回", "第1回"]);
    assert_eq!(show.episodes.iter().map(|e| (e.is_new, e.published_at.is_some())).collect::<Vec<_>>(), [(true, false), (false, true), (false, true), (false, true)]);
}

#[test]
fn older_videos_of_a_followed_channel_are_not_new() {
    let p = Place::new();
    p.videos((1..=130).rev());
    let api = p.api();
    p.read(&api, &address(), false).unwrap();
    api.follow(&address(), Utc::now()).unwrap();
    let show = p.read(&api, &address(), true).unwrap();
    assert_eq!((show.episodes.len(), show.more, show.episodes.iter().filter(|e| e.is_new).count()), (130, false, 0));
    assert!(!p.api().podcast(&address()).unwrap().unwrap().more, "kept after a restart");
}

#[test]
fn a_video_already_in_the_library_is_known_by_its_source() {
    let p = Place::new();
    p.videos((1..=2).rev());
    let api = p.api();
    let captions = fukikae_youtube::Captions { title: "第1回".into(), duration_ms: None, ja: None, vi: None };
    let id = api.add_youtube(&video(1), captions).unwrap();
    let show = p.read(&api, &address(), false).unwrap();
    assert_eq!(show.episodes.iter().map(|e| e.source_id).collect::<Vec<_>>(), [None, Some(id)]);
}

#[test]
fn what_youtube_refuses_is_said_plainly_and_the_list_stays() {
    let p = Place::new();
    p.videos(1..=1);
    let api = p.api();
    p.read(&api, &address(), false).unwrap();
    *p.feed.lock().unwrap() = (429, String::new());
    assert!(matches!(p.read(&api, &address(), false), Err(ApiError::ChannelLimited)));
    assert_eq!(api.podcast(&address()).unwrap().unwrap().episodes.len(), 1);

    let says = |text: &str| std::fs::write(p.file("error"), text).unwrap();
    says("ERROR: [youtube:tab] x: This channel does not have a videos tab");
    assert!(matches!(p.read(&api, NAMED, false), Err(ApiError::ChannelMissing)));
    says("ERROR: [youtube:tab] x: Unable to download API page: HTTP Error 429: Too Many Requests");
    assert!(matches!(p.read(&api, NAMED, false), Err(ApiError::ChannelLimited)));
    assert!(matches!(fukikae_api::search_channels(&|| p.ytdlp(), "言語"), Err(ApiError::ChannelLimited)));
    assert!(matches!(fukikae_api::search_channels(&|| Ok(None), "言語"), Err(ApiError::PartMissing(_))));
}
