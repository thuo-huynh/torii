//! YouTube channels as Podcasts (ADR 0023): finding them by name and listing their ordinary
//! videos through yt-dlp, and the small feed YouTube keeps of the newest ones.
use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::ytdlp::{Listing, YtDlp};
use crate::YtError;

pub const YOUTUBE: &str = "https://www.youtube.com";
const CHANNEL: &str = "https://www.youtube.com/channel/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub id: String,
    pub title: String,
    /// Such as "@yurugengo".
    pub handle: String,
    pub art: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    pub id: String,
    pub title: String,
    pub handle: String,
    pub about: String,
    pub art: Option<String>,
    /// Newest first.
    pub videos: Vec<Video>,
    /// There are no older videos than these.
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub duration_ms: Option<u64>,
    /// Only the feed says it: a channel's list has "3 years ago" there.
    pub published_at: Option<DateTime<Utc>>,
}

fn is_channel_id(id: &str) -> bool {
    id.len() == 24 && id.starts_with("UC") && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

/// The address of a channel by its id, which never changes.
pub fn address(id: &str) -> String {
    format!("{CHANNEL}{id}")
}

/// The id in an address [`address`] made.
pub fn id_in(address: &str) -> Option<&str> {
    address.strip_prefix(CHANNEL).filter(|id| is_channel_id(id))
}

/// The address of the channel a link leads to, without the tab it is open on. One with a name
/// in it (`/@name`) has to be listed before its id is known. `None` for any other link.
pub fn link(text: &str) -> Option<String> {
    let url = url::Url::parse(text.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !matches!(url.host_str()?, "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com") {
        return None;
    }
    let mut parts = url.path_segments()?;
    match (parts.next()?, parts.next().unwrap_or_default()) {
        ("channel", id) => is_channel_id(id).then(|| address(id)),
        (kind @ ("c" | "user"), name) if !name.is_empty() => Some(format!("{YOUTUBE}/{kind}/{name}")),
        (name, _) if name.len() > 1 && name.starts_with('@') => Some(format!("{YOUTUBE}/{name}")),
        _ => None,
    }
}

fn word(v: &Value, name: &str) -> String {
    v[name].as_str().unwrap_or_default().trim().to_string()
}

fn picture(v: &Value) -> Option<String> {
    let url = v["thumbnails"].as_array()?.last()?["url"].as_str()?;
    Some(if url.starts_with("//") { format!("https:{url}") } else { url.to_string() })
}

/// Channels out of yt-dlp's list of a search page.
pub fn parse_found(json: &str) -> Result<Vec<Found>, YtError> {
    let v: Value = serde_json::from_str(json).map_err(|e| YtError::Changed(e.to_string()))?;
    let entries = v["entries"].as_array().ok_or_else(|| YtError::Changed("no list of channels".into()))?;
    let mut seen = std::collections::HashSet::new();
    Ok(entries
        .iter()
        .map(|e| Found { id: word(e, "id"), title: word(e, "title"), handle: word(e, "uploader_id"), art: picture(e) })
        .filter(|f| is_channel_id(&f.id) && !f.title.is_empty() && seen.insert(f.id.clone()))
        .collect())
}

/// A channel out of the list of its videos, when `asked` videos were asked for.
pub fn from_listing(l: Listing, asked: usize) -> Result<Channel, YtError> {
    let id = l.channel_id.filter(|id| is_channel_id(id)).ok_or_else(|| YtError::Changed("no channel in the list".into()))?;
    let videos = l
        .videos
        .into_iter()
        // Only for paying members, or a stream that is on or still to come.
        .filter(|v| v.availability.as_deref().is_none_or(|a| matches!(a, "public" | "unlisted")) && !matches!(v.live_status.as_deref(), Some("is_live" | "is_upcoming")))
        .filter(|v| crate::video_id(&v.id).is_some())
        .map(|v| Video { id: v.id, title: v.title, duration_ms: v.duration_ms, published_at: None })
        .collect();
    Ok(Channel { id, title: l.channel.unwrap_or(l.title), handle: l.uploader_id.unwrap_or_default(), about: l.description, art: l.avatar, videos, complete: l.read < asked })
}

/// Videos out of a feed of YouTube.
pub fn parse_newest(xml: &str) -> Result<Vec<Video>, YtError> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| YtError::Changed(e.to_string()))?;
    if doc.root_element().tag_name().name() != "feed" {
        return Err(YtError::Changed("not a feed".into()));
    }
    let text = |e: roxmltree::Node, name: &str| e.children().find(|c| c.tag_name().name() == name).and_then(|c| c.text()).unwrap_or_default().trim().to_string();
    Ok(doc
        .root_element()
        .children()
        .filter(|c| c.tag_name().name() == "entry")
        .map(|e| Video {
            id: text(e, "videoId"),
            title: text(e, "title"),
            duration_ms: None,
            published_at: DateTime::parse_from_rfc3339(&text(e, "published")).ok().map(|t| t.to_utc()),
        })
        .filter(|v| crate::video_id(&v.id).is_some())
        .collect())
}

/// The 15 newest ordinary videos of a channel: no Shorts, no streams, none for members only.
/// `base` is [`YOUTUBE`], or another server in tests.
pub fn newest(base: &str, id: &str) -> Result<Vec<Video>, YtError> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(20))).build().into();
    // YouTube keeps this list under the channel's own id with other letters in front.
    let address = format!("{base}/feeds/videos.xml?playlist_id=UULF{}", id.trim_start_matches("UC"));
    // Its feeds often say 5xx and answer a moment later.
    let mut tries = 0;
    let body = loop {
        tries += 1;
        match agent.get(&address).call().and_then(|mut r| r.body_mut().read_to_string()) {
            Ok(body) => break body,
            Err(ureq::Error::StatusCode(500..=599)) if tries < 3 => std::thread::sleep(std::time::Duration::from_secs(1)),
            Err(ureq::Error::StatusCode(404)) => return Err(YtError::Missing("404".into())),
            Err(e) => return Err(crate::net(e)),
        }
    };
    parse_newest(&body)
}

impl YtDlp {
    /// Channels by name.
    pub fn search_channels(&self, name: &str) -> Result<Vec<Found>, YtError> {
        let mut url = url::Url::parse(YOUTUBE).and_then(|u| u.join("/results")).expect("a fixed address");
        // `sp` is YouTube's own filter for "channels".
        url.query_pairs_mut().append_pair("search_query", name.trim()).append_pair("sp", "EgIQAg==");
        parse_found(&self.search_page(url.as_str(), 20)?)
    }

    /// The channel at an address from [`link`] with its newest `count` videos.
    pub fn channel(&self, address: &str, count: usize) -> Result<Channel, YtError> {
        let listed = self.list(&format!("{address}/videos"), 1, count).map_err(|e| match e {
            YtError::Unplayable(m) | YtError::Changed(m) if m.contains("does not have a") || m.contains("HTTP Error 404") => YtError::Missing(m),
            e => e,
        })?;
        from_listing(listed, count)
    }
}
