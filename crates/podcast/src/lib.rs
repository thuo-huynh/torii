//! Everything Torii asks podcast servers for: feeds, pictures, transcripts, audio, and the
//! directory to find a Podcast by name. What comes back is not to be trusted: sizes and waits
//! are limited, only http and https are followed, and nothing is shown as HTML.
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub mod directory;
pub mod feed;
mod notes;
pub mod transcript;

pub use feed::{Episode, Feed, TranscriptFormat, TranscriptLink};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not an http or https address")]
    Address,
    #[error("not a podcast feed")]
    NotAFeed,
    #[error("the feed has no episodes")]
    NoEpisodes,
    #[error("too large")]
    TooLarge,
    #[error("no connection: {0}")]
    Offline(String),
    #[error("no answer in time")]
    Timeout,
    #[error("the server answered {0}")]
    Refused(u16),
    #[error("not a picture")]
    NotAPicture,
    #[error("not audio")]
    NotAudio,
    #[error("no times in the transcript")]
    NoTimes,
    #[error("cancelled")]
    Cancelled,
    #[error("the disk is full")]
    DiskFull,
    #[error("disk: {0}")]
    Disk(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// The largest feeds, with full notes for every Episode, come to some 20 MB.
const MOST_FEED: usize = 40 * 1024 * 1024;
const MOST_PICTURE: usize = 15 * 1024 * 1024;
/// About a day of ordinary podcast audio.
const MOST_AUDIO: u64 = 2 * 1024 * 1024 * 1024;

/// Servers turn away programs without a name.
const AGENT: &str = concat!("Torii/", env!("CARGO_PKG_VERSION"));

/// The address written the one way Torii keeps it, or `None` if it is not http or https.
pub fn web_address(address: &str) -> Option<String> {
    let mut url = url::Url::parse(address.trim()).ok()?;
    url.set_fragment(None);
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then(|| url.to_string())
}

/// An address fit for the log: private feeds carry a password in the rest of it.
pub fn for_log(address: &str) -> String {
    match url::Url::parse(address) {
        Ok(u) => format!("{}://{}/…", u.scheme(), u.host_str().unwrap_or("?")),
        Err(_) => "?".into(),
    }
}

impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::Timeout(_) => Error::Timeout,
            ureq::Error::StatusCode(code) => Error::Refused(code),
            ureq::Error::BodyExceedsLimit(_) => Error::TooLarge,
            ureq::Error::BadUri(_) => Error::Address,
            ureq::Error::Io(e) => read_error(e),
            // Its words can hold the whole address, which must not reach the log.
            ureq::Error::HostNotFound => Error::Offline("host not found".into()),
            ureq::Error::ConnectionFailed => Error::Offline("connection failed".into()),
            ureq::Error::Tls(_) | ureq::Error::Rustls(_) => Error::Offline("no secure connection".into()),
            _ => Error::Offline("the answer could not be read".into()),
        }
    }
}

/// While a body is read, ureq hides its own errors in those of `Read`.
fn read_error(e: std::io::Error) -> Error {
    if e.kind() == std::io::ErrorKind::TimedOut {
        return Error::Timeout;
    }
    let kind = e.kind();
    match e.into_inner().map(|inner| inner.downcast::<ureq::Error>()) {
        Some(Ok(inner)) if !matches!(*inner, ureq::Error::Io(_)) => (*inner).into(),
        _ => Error::Offline(kind.to_string()),
    }
}

fn disk(e: std::io::Error) -> Error {
    if e.kind() == std::io::ErrorKind::StorageFull { Error::DiskFull } else { Error::Disk(e.to_string()) }
}

/// `whole` is the most time for everything; without it only silence ends the wait.
fn agent(whole: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(AGENT)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .timeout_global(whole)
        .max_redirects(12)
        .build()
        .into()
}

const SOON: Option<Duration> = Some(Duration::from_secs(20));

fn body(mut answer: ureq::http::Response<ureq::Body>, most: usize) -> Result<Vec<u8>> {
    Ok(answer.body_mut().with_config().limit(most as u64).read_to_vec()?)
}

pub(crate) fn fetch_text(address: &str, most: usize) -> Result<String> {
    let address = web_address(address).ok_or(Error::Address)?;
    Ok(String::from_utf8_lossy(&body(agent(SOON).get(&address).call()?, most)?).into_owned())
}

/// What a server said about a version of a feed, to ask later whether there is a newer one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Version {
    pub etag: Option<String>,
    pub modified: Option<String>,
}

#[derive(Debug)]
pub enum Reading {
    New(Feed, Version),
    /// Nothing changed since `known`.
    Same,
}

/// Reads a feed, unless it is still the version `known`.
pub fn read(feed_url: &str, known: &Version) -> Result<Reading> {
    let feed_url = web_address(feed_url).ok_or(Error::Address)?;
    let mut ask = agent(Some(Duration::from_secs(90))).get(&feed_url);
    if let Some(etag) = &known.etag {
        ask = ask.header("If-None-Match", etag);
    }
    if let Some(modified) = &known.modified {
        ask = ask.header("If-Modified-Since", modified);
    }
    let answer = ask.call()?;
    if answer.status().as_u16() == 304 {
        return Ok(Reading::Same);
    }
    let said = |name: &str| answer.headers().get(name).and_then(|v| v.to_str().ok()).map(String::from);
    let version = Version { etag: said("etag"), modified: said("last-modified") };
    let xml = body(answer, MOST_FEED)?;
    Ok(Reading::New(feed::parse(&String::from_utf8_lossy(&xml), &feed_url)?, version))
}

/// A picture in a format the window shows.
pub fn picture(address: &str) -> Result<Vec<u8>> {
    let address = web_address(address).ok_or(Error::Address)?;
    let bytes = body(agent(Some(Duration::from_secs(40))).get(&address).call()?, MOST_PICTURE)?;
    let known = bytes.starts_with(b"\xFF\xD8\xFF") || bytes.starts_with(b"\x89PNG") || bytes.starts_with(b"GIF8") || bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP");
    if known { Ok(bytes) } else { Err(Error::NotAPicture) }
}

/// The ending for a file that starts with these bytes, if the window can play it.
fn audio_ending(start: &[u8]) -> Option<&'static str> {
    match start {
        [b'I', b'D', b'3', ..] => Some("mp3"),
        [b'O', b'g', b'g', b'S', ..] => Some("ogg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E', ..] => Some("wav"),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some("m4a"),
        // The layer bits are 00 only in AAC, where MP3 has 01.
        [0xFF, b, ..] if b & 0xF6 == 0xF0 => Some("aac"),
        [0xFF, b, ..] if b & 0xE6 == 0xE2 => Some("mp3"),
        _ => None,
    }
}

/// Downloads an Episode's audio to `dir/<name>.<ending>`, the ending from what the file is.
/// The file is there only once it is whole; after a failure or a stop nothing is left.
/// The total is 0 when the server does not say.
pub fn download(address: &str, dir: &Path, name: &str, progress: &mut dyn FnMut(u64, u64), cancel: &AtomicBool) -> Result<PathBuf> {
    let address = web_address(address).ok_or(Error::Address)?;
    std::fs::create_dir_all(dir).map_err(disk)?;
    let part = dir.join(format!("{name}.part"));
    let res = fetch_audio(&address, &part, progress, cancel).and_then(|ending| {
        let file = dir.join(format!("{name}.{ending}"));
        std::fs::rename(&part, &file).map_err(disk).map(|()| file)
    });
    if res.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    res
}

fn fetch_audio(address: &str, part: &Path, progress: &mut dyn FnMut(u64, u64), cancel: &AtomicBool) -> Result<&'static str> {
    let stopped = || if cancel.load(Ordering::SeqCst) { Err(Error::Cancelled) } else { Ok(()) };
    stopped()?;
    let mut answer = agent(None).get(address).call()?;
    let total = answer.body().content_length().unwrap_or(0);
    if total > MOST_AUDIO {
        return Err(Error::TooLarge);
    }
    let mut out = File::create(part).map_err(disk)?;
    let mut body = answer.body_mut().with_config().limit(MOST_AUDIO).reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut start: Vec<u8> = Vec::new();
    let mut ending = None;
    let mut done = 0u64;
    loop {
        stopped()?;
        let n = body.read(&mut buf).map_err(read_error)?;
        if n == 0 {
            break;
        }
        if ending.is_none() {
            start.extend_from_slice(&buf[..n]);
            if start.len() >= 12 {
                ending = Some(audio_ending(&start).ok_or(Error::NotAudio)?);
            }
        }
        out.write_all(&buf[..n]).map_err(disk)?;
        done += n as u64;
        progress(done, total);
    }
    if done < total {
        return Err(Error::Offline(format!("the audio stopped at {done} of {total} bytes")));
    }
    out.sync_all().map_err(disk)?;
    ending.ok_or(Error::NotAudio)
}
