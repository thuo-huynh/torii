//! Finding a Podcast by name in Apple's directory, in the Japanese store. Apple sometimes
//! refuses for a while (403), which is an ordinary answer here, not a surprise.
use serde_json::Value;

use crate::{fetch_text, web_address, Error, Result};

pub const APPLE: &str = "https://itunes.apple.com";
const MOST: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub feed: String,
    pub title: String,
    pub author: String,
    pub art: Option<String>,
}

/// `base` is [`APPLE`], or another server in tests.
pub fn search(base: &str, name: &str) -> Result<Vec<Found>> {
    let mut address = url::Url::parse(base).and_then(|b| b.join("/search")).map_err(|_| Error::Address)?;
    address.query_pairs_mut().extend_pairs([("media", "podcast"), ("country", "JP"), ("lang", "ja_jp"), ("limit", "30"), ("term", name.trim())]);
    let answer: Value = serde_json::from_str(&fetch_text(address.as_str(), MOST)?).map_err(|_| Error::NotAFeed)?;
    let mut seen = std::collections::HashSet::new();
    Ok(answer["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let word = |name: &str| r[name].as_str().unwrap_or_default().trim().to_string();
            // Some shows are only in Apple's own app.
            let feed = web_address(r["feedUrl"].as_str()?)?;
            let art = ["artworkUrl600", "artworkUrl100"].iter().find_map(|n| web_address(r[n].as_str()?));
            Some(Found { feed, title: word("collectionName"), author: word("artistName"), art })
        })
        .filter(|f| !f.title.is_empty() && seen.insert(f.feed.clone()))
        .collect())
}
