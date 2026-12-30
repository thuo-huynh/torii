//! Podcasts from a feed to a Source, against a server in the test itself.
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, Utc};
use fukikae_api::{Api, ApiError, CaptionMedia, EpisodeAdded, EpisodeDto, OriginDto, PodcastDto, Reading, StudyEpisode, WasRead};
use fukikae_media::Ffmpeg;

#[derive(Clone, Default)]
struct Answer {
    status: u16,
    headers: String,
    body: Vec<u8>,
    /// Says it is this much longer than it is, as when the line drops.
    missing: usize,
}

/// A server whose answers the test can change.
#[derive(Clone)]
struct Server {
    base: String,
    pages: Arc<Mutex<HashMap<String, Answer>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Server { base: format!("http://{}", listener.local_addr().unwrap()), pages: Arc::default(), asked: Arc::default() };
        let s = server.clone();
        std::thread::spawn(move || {
            for mut client in listener.incoming().flatten() {
                let mut lines = BufReader::new(client.try_clone().unwrap()).lines().map_while(Result::ok).take_while(|l| !l.is_empty());
                let Some(first) = lines.next() else { continue };
                let headers: Vec<String> = lines.collect();
                let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
                s.asked.lock().unwrap().push(path.clone());
                let page = s.pages.lock().unwrap().get(path.split('?').next().unwrap()).cloned();
                let mut a = page.unwrap_or(Answer { status: 404, ..Default::default() });
                let known = headers.iter().find_map(|h| h.to_lowercase().strip_prefix("if-none-match: ").map(String::from));
                if known.is_some_and(|k| a.headers.to_lowercase().contains(&format!("etag: {k}"))) {
                    a = Answer { status: 304, ..Default::default() };
                }
                let _ = client.write_all(format!("HTTP/1.1 {} X\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n", a.status, a.headers, a.body.len() + a.missing).as_bytes());
                let _ = client.write_all(&a.body);
            }
        });
        server
    }

    fn put(&self, path: &str, body: impl Into<Vec<u8>>) -> String {
        self.answer(path, Answer { status: 200, body: body.into(), ..Default::default() })
    }

    fn answer(&self, path: &str, answer: Answer) -> String {
        self.pages.lock().unwrap().insert(path.into(), answer);
        format!("{}{path}", self.base)
    }

    fn times_asked(&self, path: &str) -> usize {
        self.asked.lock().unwrap().iter().filter(|p| *p == path).count()
    }

    /// A feed at `/feed` with these items.
    fn feed(&self, items: &str) -> String {
        self.put("/feed", rss(items))
    }
}

fn rss(items: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd" xmlns:podcast="https://podcastindex.org/namespace/1.0">
<channel><title>朝のにほんご</title><itunes:author>Hana</itunes:author><description><![CDATA[<p>毎朝の<b>話</b></p><script>x()</script>]]></description>
<itunes:image href="https://example.com/art.jpg"/>{items}</channel></rss>"#
    )
}

fn item(server: &Server, name: &str, more: &str) -> String {
    format!(
        r#"<item><title>第{name}話</title><guid>id-{name}</guid><pubDate>Mon, 0{name} Jan 2024 08:00:00 GMT</pubDate>
<enclosure url="{}/{name}.mp3?token=secret&amp;n={name}" type="audio/mpeg" length="1"/><itunes:duration>0:03</itunes:duration>{more}</item>"#,
        server.base
    )
}

struct Place {
    dir: tempfile::TempDir,
    server: Server,
}

impl Place {
    fn new() -> Place {
        Place { dir: tempfile::tempdir().unwrap(), server: Server::start() }
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    fn api(&self) -> Api {
        Api::open(&self.data()).unwrap().with_covers(self.dir.path().join("covers"))
    }

    /// Sound in the format of `ending`, served as `/<name>`.
    fn sound(&self, name: &str, ending: &str, seconds: u32) -> Vec<u8> {
        let out = self.dir.path().join(format!("sound-{seconds}.{ending}"));
        assert!(
            Command::new("ffmpeg")
                .args(["-y", "-v", "error", "-f", "lavfi", "-i", &format!("sine=frequency=440:duration={seconds}"), "-ac", "1"])
                .arg(&out)
                .status()
                .unwrap()
                .success()
        );
        let bytes = std::fs::read(out).unwrap();
        self.server.put(name, bytes.clone());
        bytes
    }

    fn audio_files(&self) -> Vec<String> {
        std::fs::read_dir(self.data().join("podcasts")).map(|d| d.flatten().map(|f| f.file_name().into_string().unwrap()).collect()).unwrap_or_default()
    }
}

/// What the app does when the learner opens a Podcast.
fn read(api: &Api, link: &str) -> Result<PodcastDto, ApiError> {
    read_at(api, link, Utc::now())
}

fn read_at(api: &Api, link: &str, at: DateTime<Utc>) -> Result<PodcastDto, ApiError> {
    let feed = api.feed_to_read(link, false)?;
    let reading = feed.read(&|| Ok(None))?;
    api.feed_was_read(&feed, reading, at)?;
    Ok(api.podcast(link)?.unwrap())
}

/// What the app does when the learner presses Học, to the end.
fn study(api: &Api, link: &str, key: &str) -> Result<i64, ApiError> {
    match api.study_episode(link, key)? {
        StudyEpisode::Open(id) => Ok(id),
        StudyEpisode::Download(d) => {
            let arrived = d.run(&Ffmpeg::from_path(), &mut |_, _| {}, &AtomicBool::new(false), &mut |_| {})?;
            Ok(api.episode_arrived(&d, arrived)?.source_id)
        }
    }
}

fn titles(p: &PodcastDto) -> Vec<&str> {
    p.episodes.iter().map(|e| e.title.as_str()).collect()
}

fn new_ones(p: &PodcastDto) -> Vec<&str> {
    p.episodes.iter().filter(|e| e.is_new).map(|e| e.title.as_str()).collect()
}

fn episode<'a>(p: &'a PodcastDto, title: &str) -> &'a EpisodeDto {
    p.episodes.iter().find(|e| e.title == title).unwrap()
}

// ---------- opening a Podcast ----------

#[test]
fn a_feed_shows_the_podcast_and_its_episodes_newest_first() {
    let p = Place::new();
    let link = p.server.feed(&(item(&p.server, "1", "<description>&lt;p&gt;一&lt;/p&gt;&lt;p&gt;二&lt;/p&gt;</description>") + &item(&p.server, "2", "")));
    let api = p.api();
    assert!(api.podcast(&link).unwrap().is_none());

    let show = read(&api, &format!("  {link}#top ")).unwrap();

    assert_eq!((show.title.as_str(), show.author.as_str(), show.about.as_str()), ("朝のにほんご", "Hana", "毎朝の話"));
    assert_eq!(show.feed, link);
    assert_eq!(show.art.as_deref(), Some("https://example.com/art.jpg"));
    assert!(!show.followed);
    assert_eq!(titles(&show), ["第2話", "第1話"]);
    let first = episode(&show, "第1話");
    assert_eq!(first.duration_ms, Some(3000));
    assert_eq!(first.published_at.unwrap().to_rfc3339(), "2024-01-01T08:00:00+00:00");
    assert!(first.has_audio && !first.is_new && first.source_id.is_none());
    assert_eq!(api.episode_notes(&link, &first.key).unwrap(), "一\n二");
}

#[test]
fn an_episode_may_lack_nearly_everything() {
    let p = Place::new();
    let link = p.server.feed(
        r#"<item><enclosure url="https://example.com/a.mp3" type=""/><pubDate>yesterday</pubDate><itunes:duration>long</itunes:duration></item>
           <item><title>映像</title><enclosure url="https://example.com/b.mp4" type="video/mp4"/></item>
           <item><title>記事だけ</title></item>
           <item><title>変な住所</title><enclosure url="file:///etc/passwd" type="audio/mpeg"/></item>"#,
    );
    let api = p.api();
    let show = read(&api, &link).unwrap();
    assert_eq!(titles(&show), ["—", "映像"]);
    assert_eq!((show.episodes[0].duration_ms, show.episodes[0].published_at), (None, None));
    assert!(show.episodes[0].has_audio && !show.episodes[1].has_audio);
    // The same Episode the next time, and in another run of the app.
    assert_eq!(read(&p.api(), &link).unwrap().episodes[0].key, show.episodes[0].key);
    assert!(matches!(api.study_episode(&link, &show.episodes[1].key), Err(ApiError::NotAudio)));
}

#[test]
fn what_is_wrong_with_a_link_is_said_plainly() {
    let p = Place::new();
    let api = p.api();
    let error = |link: &str| read(&api, link).unwrap_err();
    assert!(matches!(error("ftp://example.com/feed"), ApiError::PodcastLink));
    assert!(matches!(error("file:///C:/feed.xml"), ApiError::PodcastLink));
    assert!(matches!(error("nihongo"), ApiError::PodcastLink));
    assert!(matches!(error(&p.server.put("/page", "<!DOCTYPE html><html><body><br>Podcast</body></html>")), ApiError::NotAPodcast));
    assert!(matches!(error(&p.server.put("/empty", rss(""))), ApiError::PodcastEmpty));
    assert!(matches!(error(&format!("{}/gone", p.server.base)), ApiError::PodcastRefused(404)));
    assert!(matches!(error(&p.server.put("/huge", vec![b' '; 41 * 1024 * 1024])), ApiError::PodcastTooLarge));
    // Nobody listens there.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    assert!(matches!(error(&format!("http://{closed}/feed")), ApiError::PodcastOffline));
}

#[test]
fn the_log_gets_no_password_of_a_private_feed() {
    assert_eq!(fukikae_api::for_log("https://me:pass@example.com/private/abc?token=secret"), "https://example.com/…");
}

#[test]
fn a_picture_is_kept_small_on_this_computer() {
    let p = Place::new();
    let big = p.dir.path().join("big.png");
    assert!(Command::new("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "color=orange:size=1400x1400", "-frames:v", "1"]).arg(&big).status().unwrap().success());
    let link = p.server.put("/art.png", std::fs::read(big).unwrap());
    let (dir, ffmpeg) = (p.dir.path().join("covers"), Ffmpeg::from_path());

    let file = fukikae_api::podcast_art(&link, &dir, Some(&ffmpeg)).unwrap();
    assert!(std::fs::read(&file).unwrap().starts_with(b"\xFF\xD8\xFF"));
    assert_eq!(fukikae_api::podcast_art(&link, &dir, Some(&ffmpeg)).unwrap(), file);
    assert_eq!(p.server.times_asked("/art.png"), 1);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

    let page = p.server.put("/art.html", "<html>");
    assert!(fukikae_api::podcast_art(&page, &dir, Some(&ffmpeg)).is_err());
}

// ---------- studying an Episode ----------

#[test]
fn studying_an_episode_puts_it_in_the_library_once() {
    let p = Place::new();
    let link = p.server.feed(&(item(&p.server, "1", "") + &item(&p.server, "2", "")));
    p.sound("/1.mp3", "mp3", 3);
    let api = p.api();
    let show = read(&api, &link).unwrap();
    let key = &episode(&show, "第1話").key;

    let id = study(&api, &link, key).unwrap();

    let view = api.study(id).unwrap();
    assert_eq!((view.source.title.as_str(), view.source.podcast.as_deref()), ("第1話", Some("朝のにほんご")));
    assert!(view.lines.is_empty() && !view.source.audio_missing);
    let file = PathBuf::from(&view.source.media_path);
    assert!(file.is_absolute() && file.starts_with(p.data()) && file.exists());
    assert!(view.source.duration_ms.unwrap().abs_diff(3000) < 100);
    assert_eq!(p.audio_files(), [format!("{key}.m4a")]);
    assert_eq!(serde_json::to_value(&api.library().unwrap()[0]).unwrap()["kind"], "podcast");
    assert_eq!(episode(&api.podcast(&link).unwrap().unwrap(), "第1話").source_id, Some(id));

    assert_eq!(study(&api, &link, key).unwrap(), id);
    assert_eq!((api.library().unwrap().len(), p.server.times_asked("/1.mp3?token=secret&n=1")), (1, 1));
}

#[test]
fn the_kind_of_audio_is_read_from_the_file_not_the_feed() {
    let p = Place::new();
    for (ending, kept) in [("mp3", "m4a"), ("aac", "m4a"), ("m4a", "m4a"),  ("ogg", "ogg"), ("opus", "ogg"), ("wav", "wav")] {
        let link = p.server.feed(&item(&p.server, "1", &format!("<guid>{ending}</guid>")));
        p.sound("/1.mp3", ending, 1);
        let api = Api::open(&p.dir.path().join(ending)).unwrap();
        let show = read(&api, &link).unwrap();
        let id = study(&api, &link, &show.episodes[0].key).unwrap();
        assert!(api.study(id).unwrap().source.media_path.ends_with(&format!(".{kept}")), "{ending}");
    }
}

#[test]
fn a_download_that_fails_or_is_stopped_leaves_nothing() {
    let p = Place::new();
    let link = p.server.feed(&item(&p.server, "1", ""));
    let sound = p.sound("/1.mp3", "mp3", 3);
    let api = p.api();
    let key = read(&api, &link).unwrap().episodes[0].key.clone();
    let error = || study(&api, &link, &key).unwrap_err();

    p.server.answer("/1.mp3", Answer { status: 200, body: sound[..9000].to_vec(), missing: 5000, ..Default::default() });
    assert!(matches!(error(), ApiError::AudioOffline));
    p.server.put("/1.mp3", "<html>Please pay for this Episode</html>");
    assert!(matches!(error(), ApiError::NotAudio));
    p.server.put("/1.mp3", b"ID3 but nothing else in it".to_vec());
    assert!(matches!(error(), ApiError::NotAudio));
    p.server.answer("/1.mp3", Answer { status: 403, ..Default::default() });
    assert!(matches!(error(), ApiError::AudioRefused(403)));

    p.server.put("/1.mp3", sound);
    let StudyEpisode::Download(d) = api.study_episode(&link, &key).unwrap() else { panic!("not in the Library") };
    let stop = AtomicBool::new(false);
    let stopped = d.run(&Ffmpeg::from_path(), &mut |_, _| stop.store(true, std::sync::atomic::Ordering::SeqCst), &stop, &mut |_| {});
    assert!(matches!(stopped, Err(ApiError::Cancelled)));

    assert!(api.library().unwrap().is_empty() && p.audio_files().is_empty());
    // The app was killed in the middle of one.
    std::fs::write(p.data().join("podcasts/abc-raw.part"), "half").unwrap();
    let api = p.api();
    assert!(p.audio_files().is_empty());
    read(&api, &link).unwrap();
    assert!(study(&api, &link, &key).is_ok());
}

// ---------- Lines ----------

const JA: &str = "WEBVTT\n\n00:00.500 --> 00:01.000\n<v Hana>おはようございます。\n\n00:01.500 --> 00:02.500\n今日は寒いですね。\n";

fn transcript(server: &Server, path: &str, mime: &str) -> String {
    format!(r#"<podcast:transcript url="{}{path}" type="{mime}"/>"#, server.base)
}

fn study_only_episode(p: &Place, api: &Api, more: &str) -> (i64, Vec<String>) {
    let link = p.server.feed(&item(&p.server, "1", more));
    p.sound("/1.mp3", "mp3", 3);
    let show = read(api, &link).unwrap();
    let StudyEpisode::Download(d) = api.study_episode(&link, &show.episodes[0].key).unwrap() else { panic!("not in the Library") };
    let mut skipped = Vec::new();
    let arrived = d.run(&Ffmpeg::from_path(), &mut |_, _| {}, &AtomicBool::new(false), &mut |s| skipped.push(s.to_string())).unwrap();
    (api.episode_arrived(&d, arrived).unwrap().source_id, skipped)
}

#[test]
fn an_episode_can_be_studied_with_the_transcript_of_its_feed() {
    let json = r#"{"version":"1.0.0","segments":[{"speaker":"Hana","startTime":0.5,"endTime":1,"body":"おはようございます。"},{"startTime":1.5,"body":"今日は寒いですね。"}]}"#;
    let srt = "1\r\n00:00:00,500 --> 00:00:01,000\r\nおはようございます。\r\n\r\n2\r\n00:00:01,500 --> 00:00:02,500\r\n今日は寒いですね。\r\n";
    for (mime, text) in [("text/vtt", JA), ("application/srt", srt), ("application/json", json)] {
        let p = Place::new();
        let api = p.api();
        p.server.put("/t", text);
        let (id, skipped) = study_only_episode(&p, &api, &transcript(&p.server, "/t", mime));
        let view = api.study(id).unwrap();
        assert_eq!(view.lines.iter().map(|l| (l.start_ms, l.ja.as_str())).collect::<Vec<_>>(), [(500, "おはようございます。"), (1500, "今日は寒いですね。")], "{mime}");
        assert_eq!(view.source.ja_origin, Some(OriginDto::Feed));
        assert!(skipped.is_empty());
        // Its Lines go to Machine translation as speech does.
        assert_eq!(api.to_translate(id, false).unwrap().len(), 2);
        assert!(api.is_spoken(id).unwrap());
    }
}

#[test]
fn a_transcript_that_is_no_use_is_passed_over() {
    let p = Place::new();
    let api = p.api();
    p.server.put("/en", "WEBVTT\n\n00:00.500 --> 00:01.000\nGood morning everyone.\n");
    p.server.put("/untimed", r#"{"segments":[{"body":"おはようございます。"}]}"#);
    let links = [("/en", "text/vtt"), ("/untimed", "application/json"), ("/gone", "application/srt"), ("/page", "text/html")];
    let more: String = links.iter().map(|(path, mime)| transcript(&p.server, path, mime)).collect();
    let (id, skipped) = study_only_episode(&p, &api, &more);
    assert!(api.study(id).unwrap().lines.is_empty());
    // One reason for each Torii tried; the page has no times and is not asked for.
    assert_eq!((skipped.len(), p.server.times_asked("/page")), (3, 0));
    assert!(skipped.iter().all(|s| !s.contains("http")));

    p.server.put("/t", JA);
    let (p2, more) = (Place::new(), more + &transcript(&p.server, "/t", "text/vtt"));
    let api = p2.api();
    let (id, _) = study_only_episode(&p2, &api, &more);
    assert_eq!(api.study(id).unwrap().lines.len(), 2);
}

#[test]
fn captions_offset_and_subtitle_files_work_for_an_episode() {
    let p = Place::new();
    let api = p.api();
    let (id, _) = study_only_episode(&p, &api, "");
    let CaptionMedia::File(file) = api.caption_media(id).unwrap() else { panic!("a file") };
    assert!(Path::new(&file).exists());
    let job = api.begin_captions(id).unwrap();
    api.add_caption(job.track_id, 200, 900, "おはようございます。").unwrap();
    api.end_captions(id, job.track_id).unwrap();
    let line = api.study(id).unwrap().lines[0].clone();
    assert_eq!(line.ja, "おはようございます。");

    api.set_offset(id, 300).unwrap();
    let clip = api.clip(line.id).unwrap();
    assert_eq!((clip.media_path, clip.start_ms, clip.end_ms), (file, 500, 1200));

    let own = p.dir.path().join("own.vtt");
    std::fs::write(&own, JA).unwrap();
    api.attach_subtitles(id, &[own]).unwrap();
    assert_eq!(api.study(id).unwrap().source.ja_origin, Some(OriginDto::File));
}

// ---------- finding one by name ----------

#[test]
fn the_directory_finds_podcasts_by_name() {
    let p = Place::new();
    p.server.put(
        "/search",
        r#"{"resultCount":3,"results":[
            {"collectionName":"にほんごの森","artistName":"Mori","feedUrl":"https://example.com/mori.xml","artworkUrl600":"https://example.com/600.jpg"},
            {"collectionName":"Only on Apple","artistName":"X"},
            {"collectionName":"にほんごの森","artistName":"Mori","feedUrl":"https://example.com/mori.xml"}]}"#,
    );
    let found = fukikae_api::search_podcasts(&p.server.base, " 森 & 川 ").unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].title.as_str(), found[0].author.as_str(), found[0].feed.as_str(), found[0].art.as_deref()), ("にほんごの森", "Mori", "https://example.com/mori.xml", Some("https://example.com/600.jpg")));
    let asked = p.server.asked.lock().unwrap()[0].clone();
    assert!(asked.contains("country=JP") && asked.contains("media=podcast") && asked.ends_with("term=%E6%A3%AE+%26+%E5%B7%9D"), "{asked}");

    p.server.put("/search", r#"{"resultCount":0,"results":[]}"#);
    assert!(fukikae_api::search_podcasts(&p.server.base, "x").unwrap().is_empty());
    p.server.answer("/search", Answer { status: 403, ..Default::default() });
    assert!(matches!(fukikae_api::search_podcasts(&p.server.base, "x"), Err(ApiError::Directory)));
}

#[test]
fn every_suggested_podcast_is_complete() {
    let all = fukikae_api::starters();
    for s in &all {
        assert_eq!(fukikae_api::podcast_address(&s.feed).unwrap(), s.feed);
        assert!(!s.title.is_empty() && s.why.chars().count() > 10 && s.art.is_some(), "{}", s.title);
    }
}

// ---------- following ----------

#[test]
fn a_followed_podcast_is_there_without_the_network() {
    let p = Place::new();
    let link = p.server.feed(&(item(&p.server, "1", "") + &item(&p.server, "2", "")));
    let at = Utc::now() - Duration::hours(3);
    {
        let api = p.api();
        read(&api, &link).unwrap();
        api.follow(&link, at).unwrap();
        api.follow(&link, Utc::now()).unwrap();
    }
    p.server.pages.lock().unwrap().clear();

    let api = p.api();
    let all = api.podcasts().unwrap();
    assert_eq!(all.followed.iter().map(|f| (f.title.as_str(), f.new_count, f.read_at)).collect::<Vec<_>>(), [("朝のにほんご", 0, at)]);
    assert!(all.new_episodes.is_empty());
    assert!(matches!(read(&api, &link), Err(ApiError::PodcastRefused(404))));
    let show = api.podcast(&link).unwrap().unwrap();
    assert_eq!((show.followed, show.read_at, titles(&show)), (true, Some(at), vec!["第2話", "第1話"]));
}

#[test]
fn unfollowing_keeps_what_was_studied() {
    let p = Place::new();
    let api = p.api();
    let (id, _) = study_only_episode(&p, &api, "");
    let link = format!("{}/feed", p.server.base);
    api.follow(&link, Utc::now()).unwrap();
    api.unfollow(&link).unwrap();
    assert!(api.podcasts().unwrap().followed.is_empty());
    assert!(Path::new(&api.study(id).unwrap().source.media_path).exists());
    // Still open, and it can be followed again.
    let show = api.podcast(&link).unwrap().unwrap();
    assert_eq!((show.followed, show.episodes[0].source_id), (false, Some(id)));
    api.follow(&link, Utc::now()).unwrap();
}

#[test]
fn episodes_that_come_after_following_are_new_until_seen() {
    let p = Place::new();
    let api = p.api();
    let link = p.server.feed(&(item(&p.server, "1", "") + &item(&p.server, "2", "")));
    let followed: DateTime<Utc> = "2024-01-02T12:00:00Z".parse().unwrap();
    assert!(new_ones(&read(&api, &link).unwrap()).is_empty());
    api.follow(&link, followed).unwrap();
    assert!(new_ones(&read(&api, &link).unwrap()).is_empty());

    // One came, one went.
    p.server.feed(&(item(&p.server, "2", "") + &item(&p.server, "3", "")));
    let show = read(&api, &link).unwrap();
    assert_eq!((titles(&show), new_ones(&show)), (vec!["第3話", "第2話"], vec!["第3話"]));
    let all = api.podcasts().unwrap();
    assert_eq!((all.followed[0].new_count, all.new_episodes[0].episode.title.as_str(), all.new_episodes[0].podcast.as_str()), (1, "第3話", "朝のにほんご"));
    // Reading again does not make it seen.
    assert_eq!(new_ones(&read(&api, &link).unwrap()), ["第3話"]);

    api.episodes_seen(Some(&link)).unwrap();
    assert!(new_ones(&read(&api, &link).unwrap()).is_empty() && api.podcasts().unwrap().new_episodes.is_empty());

    // A feed that numbers its Episodes anew has nothing new.
    p.server.feed(&item(&p.server, "1", "").replace("id-1", "other-1"));
    assert!(new_ones(&read(&api, &link).unwrap()).is_empty());
}

#[test]
fn a_feed_that_has_not_changed_is_not_sent_again_and_one_that_fails_keeps_its_list() {
    let p = Place::new();
    let api = p.api();
    let feed = |etag: &str, items: &str| p.server.answer("/feed", Answer { status: 200, headers: format!("ETag: \"{etag}\"\r\n"), body: rss(items).into(), missing: 0 });
    let link = feed("a", &item(&p.server, "1", ""));
    read(&api, &link).unwrap();
    api.follow(&link, Utc::now()).unwrap();
    read(&api, &link).unwrap();

    let again = api.feeds_to_read(true).unwrap().remove(0);
    let reading = again.read(&|| Ok(None)).unwrap();
    assert!(matches!(reading, WasRead::Feed(Reading::Same)));
    let at = Utc::now() + Duration::hours(1);
    api.feed_was_read(&again, reading, at).unwrap();
    assert_eq!(api.podcasts().unwrap().followed[0].read_at, at);

    p.server.put("/feed", "<html>503</html>");
    assert!(api.feeds_to_read(true).unwrap()[0].read(&|| Ok(None)).is_err());
    assert_eq!(titles(&api.podcast(&link).unwrap().unwrap()), ["第1話"]);
}

#[test]
fn a_reading_that_ends_after_unfollowing_does_not_follow_again() {
    let p = Place::new();
    let api = p.api();
    let link = p.server.feed(&item(&p.server, "1", ""));
    read(&api, &link).unwrap();
    api.follow(&link, Utc::now()).unwrap();
    let feed = api.feeds_to_read(true).unwrap().remove(0);
    let reading = feed.read(&|| Ok(None)).unwrap();
    api.unfollow(&link).unwrap();
    api.feed_was_read(&feed, reading, Utc::now()).unwrap();
    assert!(api.podcasts().unwrap().followed.is_empty());
}

// ---------- deleting, backup, downloading again ----------

#[test]
fn deleting_the_source_deletes_its_audio_and_keeps_saved_words() {
    let p = Place::new();
    let api = p.api();
    p.server.put("/t", JA);
    let (id, _) = study_only_episode(&p, &api, &transcript(&p.server, "/t", "text/vtt"));
    let line = api.study(id).unwrap().lines[0].id;
    api.save_word("寒い", "さむい", "lạnh", line, Some(1500)).unwrap();
    assert_eq!(p.audio_files().len(), 1);

    api.delete_source(id, &p.dir.path().join("media")).unwrap();

    assert!(p.audio_files().is_empty());
    assert_eq!(api.saved_words().unwrap().len(), 1);
    let link = format!("{}/feed", p.server.base);
    assert_eq!(api.podcast(&link).unwrap().unwrap().episodes[0].source_id, None);
}

#[test]
fn a_backup_brings_podcasts_and_lines_to_another_computer_and_the_audio_comes_again() {
    let p = Place::new();
    let api = p.api();
    p.server.put("/t", JA);
    let (id, _) = study_only_episode(&p, &api, &transcript(&p.server, "/t", "text/vtt"));
    let link = format!("{}/feed", p.server.base);
    api.follow(&link, Utc::now()).unwrap();
    let line = api.study(id).unwrap().lines[1].clone();
    api.set_progress(id, line.id, false).unwrap();
    api.set_learner_translation(line.id, "Hôm nay lạnh nhỉ.").unwrap();
    let backup = p.dir.path().join("backup.sqlite");
    api.export(&backup).unwrap();

    let other = p.dir.path().join("other");
    Api::restore(&other, &backup).unwrap();
    let api = Api::open(&other).unwrap();
    assert_eq!(api.podcasts().unwrap().followed.len(), 1);
    let view = api.study(id).unwrap();
    assert!(view.source.audio_missing && view.lines.len() == 2);
    assert_eq!(view.source.progress_line_id, Some(line.id));
    assert!(matches!(api.caption_media(id), Err(ApiError::AudioMissing)));
    assert!(matches!(api.clip(line.id), Err(ApiError::AudioMissing)));

    let again = |seconds| {
        p.sound("/1.mp3", "mp3", seconds);
        let d = api.audio_again(id).unwrap();
        let arrived = d.run(&Ffmpeg::from_path(), &mut |_, _| {}, &AtomicBool::new(false), &mut |_| {}).unwrap();
        api.episode_arrived(&d, arrived).unwrap()
    };
    assert_eq!(again(3), EpisodeAdded { source_id: id, shifted: false });
    let view = api.study(id).unwrap();
    assert!(!view.source.audio_missing && view.source.media_path.starts_with(other.to_str().unwrap()));
    assert_eq!(view.lines[1].vi.as_ref().map(|v| (v.text.as_str(), v.machine)), Some(("Hôm nay lạnh nhỉ.", false)));
    // Longer than the last time: other advertisements.
    assert_eq!(again(6), EpisodeAdded { source_id: id, shifted: true });
    assert_eq!(again(6), EpisodeAdded { source_id: id, shifted: false });
}

#[test]
fn the_cover_of_an_episode_is_the_picture_in_the_feed() {
    let p = Place::new();
    let api = p.api();
    let art = p.dir.path().join("art.jpg");
    assert!(Command::new("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "color=orange:size=300x300", "-frames:v", "1"]).arg(&art).status().unwrap().success());
    let art = p.server.put("/art.jpg", std::fs::read(art).unwrap());
    let (id, _) = study_only_episode(&p, &api, &format!(r#"<itunes:image href="{art}"/>"#));
    for job in api.missing_covers().unwrap() {
        job.make(&Ffmpeg::from_path()).unwrap();
    }
    let cover = api.study(id).unwrap().source.cover.expect("a cover");
    assert_eq!(api.library().unwrap()[0].cover.as_deref(), Some(cover.as_str()));
    assert!(api.cover_color(id, &Ffmpeg::from_path()).unwrap().is_some());
    api.delete_source(id, &p.dir.path().join("media")).unwrap();
    assert!(!Path::new(&cover).exists());
}
