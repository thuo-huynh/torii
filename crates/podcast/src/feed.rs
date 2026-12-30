//! Podcast feeds: RSS 2.0 with Apple's and Podcasting 2.0's additions. Feeds are written by
//! strangers and by many programs, so everything but the audio address may be missing or wrong.
use chrono::{DateTime, Utc};
use roxmltree::{Document, Node, ParsingOptions};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::notes::plain;
use crate::{web_address, Error, Result};

/// A daily show for twenty years fits.
const MOST: usize = 8000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    pub title: String,
    pub author: String,
    /// Address of the square picture.
    pub art: Option<String>,
    pub about: String,
    /// Newest first.
    pub episodes: Vec<Episode>,
    /// False when there are older Episodes that were not asked for.
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Episode {
    /// The same each time the feed is read, and different in every feed.
    pub key: String,
    pub title: String,
    pub notes: String,
    /// `None` when the Episode is only a video.
    pub audio: Option<String>,
    pub duration_ms: Option<u64>,
    pub published_at: Option<DateTime<Utc>>,
    /// Its own picture, if it has one.
    pub art: Option<String>,
    /// Transcripts with times that Torii can read, the one to try first in front.
    pub transcripts: Vec<TranscriptLink>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptLink {
    pub url: String,
    pub format: TranscriptFormat,
    /// As the feed says, such as "ja" or "ja-JP".
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TranscriptFormat {
    Vtt,
    Srt,
    Json,
}

const ITUNES: &str = "itunes.com";
const CONTENT: &str = "content";
const PODCAST: &str = "podcast";

/// Children by name. Feeds write the addresses of these namespaces in several ways, so a
/// word out of the address tells them apart; an empty one is RSS itself.
fn children<'a, 'b>(node: Node<'a, 'a>, space: &'b str, name: &'b str) -> impl Iterator<Item = Node<'a, 'a>> + use<'a, 'b> {
    node.children().filter(move |c| {
        let tag = c.tag_name();
        let namespace = tag.namespace().unwrap_or_default().to_lowercase();
        tag.name() == name && if space.is_empty() { namespace.is_empty() } else { namespace.contains(space) }
    })
}

/// CDATA and text come as separate nodes.
fn text(node: Node, space: &str, name: &str) -> String {
    let Some(node) = children(node, space, name).next() else { return String::new() };
    let all: String = node.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect();
    all.trim().to_string()
}

fn picture(node: Node) -> Option<String> {
    children(node, ITUNES, "image").next().and_then(|i| i.attribute("href")).and_then(web_address)
}

/// `h:mm:ss`, `mm:ss` or seconds, with or without parts of a second.
fn duration(value: &str) -> Option<u64> {
    let seconds = value.split(':').try_fold(0.0, |total, part| part.trim().parse::<f64>().ok().map(|n| total * 60.0 + n))?;
    (1.0..1e6).contains(&seconds).then_some((seconds * 1000.0) as u64)
}

/// The name of the day is only decoration, and some feeds have it wrong.
fn date(value: &str) -> Option<DateTime<Utc>> {
    let value = value.split_once(',').map_or(value, |(_, rest)| rest).trim().replace("JST", "+0900");
    DateTime::parse_from_rfc2822(&value).or_else(|_| DateTime::parse_from_rfc3339(&value)).ok().map(|at| at.to_utc())
}

/// Feeds are careless with types, so the ending of the address counts too.
fn is_video(mime: &str, url: &str) -> bool {
    let path = url::Url::parse(url).map(|u| u.path().to_ascii_lowercase()).unwrap_or_default();
    let ends = |all: &[&str]| all.iter().any(|e| path.ends_with(e));
    if ends(&[".mp3", ".m4a", ".aac", ".ogg", ".opus", ".wav"]) {
        return false;
    }
    mime.starts_with("video/") || !mime.starts_with("audio/") && ends(&[".mp4", ".m4v", ".mov", ".webm"])
}

fn transcripts(item: Node) -> Vec<TranscriptLink> {
    let mut found: Vec<_> = children(item, PODCAST, "transcript")
        .filter_map(|t| {
            let mime = t.attribute("type").unwrap_or_default().to_lowercase();
            let format = if mime.contains("vtt") {
                TranscriptFormat::Vtt
            } else if mime.contains("srt") || mime.contains("subrip") {
                TranscriptFormat::Srt
            } else if mime.contains("json") {
                TranscriptFormat::Json
            } else {
                // HTML and plain text have no times.
                return None;
            };
            let lang = t.attribute("language").map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty());
            Some(TranscriptLink { url: web_address(t.attribute("url")?)?, format, lang })
        })
        .collect();
    // One that says it is Japanese first, one that says it is something else last.
    found.sort_by_key(|t| match &t.lang {
        Some(l) if l.starts_with("ja") => 0,
        None => 1,
        Some(_) => 2,
    });
    found
}

/// `None` for an item with nothing to play.
fn episode(item: Node, feed_url: &str) -> Option<Episode> {
    let files: Vec<(String, bool)> = children(item, "", "enclosure")
        .filter_map(|e| {
            let url = web_address(e.attribute("url")?)?;
            let mime = e.attribute("type").unwrap_or_default().trim().to_ascii_lowercase();
            // A few feeds enclose the picture.
            (!mime.starts_with("image/")).then(|| (is_video(&mime, &url), url)).map(|(v, u)| (u, v))
        })
        .collect();
    let first = files.first()?.0.clone();
    let audio = files.into_iter().find(|(_, video)| !video).map(|(url, _)| url);
    let guid = text(item, "", "guid");
    let title = text(item, "", "title");
    let notes = [text(item, CONTENT, "encoded"), text(item, "", "description"), text(item, ITUNES, "summary")];
    Some(Episode {
        key: key(feed_url, if guid.is_empty() { audio.as_deref().unwrap_or(&first) } else { &guid }),
        title: if title.is_empty() { "—".into() } else { title },
        notes: notes.iter().find(|n| !n.is_empty()).map(|n| plain(n)).unwrap_or_default(),
        audio,
        duration_ms: duration(&text(item, ITUNES, "duration")),
        published_at: date(&text(item, "", "pubDate")),
        art: picture(item),
        transcripts: transcripts(item),
    })
}

/// Never change this: it says which Episodes are in the Library, and it names their files.
fn key(feed_url: &str, id: &str) -> String {
    let hash = Sha256::digest(format!("{feed_url}\n{id}"));
    hash.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// `feed_url` as [`web_address`] writes it.
pub fn parse(xml: &str, feed_url: &str) -> Result<Feed> {
    // Harmless declarations are common; the parser limits what entities may grow to.
    let options = ParsingOptions { allow_dtd: true, ..ParsingOptions::default() };
    let xml = xml.trim_start_matches('\u{feff}').trim_start();
    let document = Document::parse_with_options(xml, options).map_err(|_| Error::NotAFeed)?;
    let channel = document.root_element().children().find(|c| c.tag_name().name() == "channel").ok_or(Error::NotAFeed)?;
    let mut seen = std::collections::HashSet::new();
    let mut episodes: Vec<Episode> = children(channel, "", "item").filter_map(|i| episode(i, feed_url)).filter(|e| seen.insert(e.key.clone())).take(MOST).collect();
    if episodes.is_empty() {
        return Err(Error::NoEpisodes);
    }
    // One without a date keeps its place after the one above it.
    let mut above = DateTime::<Utc>::MAX_UTC;
    let mut dated: Vec<_> = episodes
        .drain(..)
        .map(|e| {
            above = e.published_at.unwrap_or(above);
            (above, e)
        })
        .collect();
    dated.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let title = text(channel, "", "title");
    let old_picture = || children(channel, "", "image").next().and_then(|i| web_address(&text(i, "", "url")));
    Ok(Feed {
        title: if title.is_empty() { "Podcast".into() } else { title },
        author: text(channel, ITUNES, "author"),
        art: picture(channel).or_else(old_picture),
        about: plain(&text(channel, "", "description")),
        episodes: dated.into_iter().map(|(_, e)| e).collect(),
        complete: true,
    })
}
