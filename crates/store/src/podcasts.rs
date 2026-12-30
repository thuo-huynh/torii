//! Podcasts the learner follows, with the Episodes last read, and what a Source made from an
//! Episode keeps for itself: it outlives both.
use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use fukikae_podcast::{Episode, Feed, TranscriptLink, Version};
use rusqlite::{params, OptionalExtension, Row};

use crate::{NewSource, Result, SourceKind, Store};

/// A followed Podcast as it was last read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowedPodcast {
    pub feed: Feed,
    pub version: Version,
    pub read_at: DateTime<Utc>,
    /// Keys of the Episodes the learner has not seen.
    pub new: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PodcastSummary {
    pub feed_url: String,
    pub title: String,
    pub author: String,
    pub art: Option<String>,
    pub read_at: DateTime<Utc>,
    pub new_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEpisode {
    pub feed_url: String,
    pub podcast: String,
    pub podcast_art: Option<String>,
    pub episode: Episode,
}

/// Where a podcast Source came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpisodeOrigin {
    pub key: String,
    pub podcast: String,
    pub audio_url: String,
    pub art: Option<String>,
}

const EPISODE: &str = "e.key, e.title, e.notes, e.audio_url, e.duration_ms, e.published_at, e.art_url, e.transcripts";

fn episode(r: &Row) -> rusqlite::Result<Episode> {
    let transcripts: String = r.get(7)?;
    Ok(Episode {
        key: r.get(0)?,
        title: r.get(1)?,
        notes: r.get(2)?,
        audio: r.get(3)?,
        duration_ms: r.get::<_, Option<i64>>(4)?.map(|d| d as u64),
        published_at: r.get(5)?,
        art: r.get(6)?,
        transcripts: serde_json::from_str::<Vec<TranscriptLink>>(&transcripts).unwrap_or_default(),
    })
}

impl Store {
    /// Keeps what was just read of a Podcast. The first time this starts following it, and none
    /// of its Episodes are new. Later, Episodes not there before are new and those gone from the
    /// feed go; Sources made from them stay.
    pub fn save_podcast(&self, feed_url: &str, feed: &Feed, version: &Version, at: DateTime<Utc>) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let old: Option<(i64, DateTime<Utc>)> = tx.query_row("SELECT id, followed_at FROM podcast WHERE feed_url = ?1", [feed_url], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        let id: i64 = tx.query_row(
            "INSERT INTO podcast(feed_url, title, author, art_url, about, followed_at, read_at, etag, modified, complete) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8, ?9)
             ON CONFLICT(feed_url) DO UPDATE SET title = excluded.title, author = excluded.author, art_url = excluded.art_url,
               about = excluded.about, read_at = excluded.read_at, etag = excluded.etag, modified = excluded.modified, complete = excluded.complete
             RETURNING id",
            params![feed_url, feed.title, feed.author, feed.art, feed.about, at, version.etag, version.modified, feed.complete],
            |r| r.get(0),
        )?;
        let known: HashMap<String, bool> = {
            let mut q = tx.prepare("SELECT key, is_new FROM episode WHERE podcast_id = ?1")?;
            q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?
        };
        tx.execute("DELETE FROM episode WHERE podcast_id = ?1", [id])?;
        {
            let mut ins = tx.prepare(
                "INSERT INTO episode(podcast_id, place, key, title, notes, audio_url, duration_ms, published_at, art_url, transcripts, is_new)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?;
            let mut met_known = false;
            for (place, e) in feed.episodes.iter().enumerate() {
                // A feed that gives its old Episodes new ids must not make all of them new.
                // One without a date is new when it stands above all that were known.
                let recent = |followed: DateTime<Utc>| e.published_at.map_or(!met_known, |p| p > followed - Duration::days(1));
                let new = match (known.get(&e.key), old) {
                    (Some(new), _) => *new,
                    (None, Some((_, followed))) => recent(followed),
                    (None, None) => false,
                };
                met_known |= known.contains_key(&e.key);
                let transcripts = serde_json::to_string(&e.transcripts)?;
                ins.execute(params![id, place as i64, e.key, e.title, e.notes, e.audio, e.duration_ms.map(|d| d as i64), e.published_at, e.art, transcripts, new])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// The feed was read and had not changed.
    pub fn podcast_unchanged(&self, feed_url: &str, at: DateTime<Utc>) -> Result<()> {
        self.conn.execute("UPDATE podcast SET read_at = ?2 WHERE feed_url = ?1", params![feed_url, at])?;
        Ok(())
    }

    /// Stops following. Sources made from its Episodes stay.
    pub fn unfollow(&self, feed_url: &str) -> Result<()> {
        self.conn.execute("DELETE FROM podcast WHERE feed_url = ?1", [feed_url])?;
        Ok(())
    }

    pub fn followed_podcast(&self, feed_url: &str) -> Result<Option<FollowedPodcast>> {
        let found = self
            .conn
            .query_row("SELECT id, title, author, art_url, about, read_at, etag, modified, complete FROM podcast WHERE feed_url = ?1", [feed_url], |r| {
                let feed = Feed { title: r.get(1)?, author: r.get(2)?, art: r.get(3)?, about: r.get(4)?, episodes: Vec::new(), complete: r.get(8)? };
                Ok((r.get::<_, i64>(0)?, feed, r.get(5)?, Version { etag: r.get(6)?, modified: r.get(7)? }))
            })
            .optional()?;
        let Some((id, mut feed, read_at, version)) = found else { return Ok(None) };
        let mut q = self.conn.prepare(&format!("SELECT {EPISODE}, e.is_new FROM episode e WHERE e.podcast_id = ?1 ORDER BY e.place"))?;
        let mut new = HashSet::new();
        for row in q.query_map([id], |r| Ok((episode(r)?, r.get::<_, bool>(8)?)))? {
            let (e, is_new) = row?;
            if is_new {
                new.insert(e.key.clone());
            }
            feed.episodes.push(e);
        }
        Ok(Some(FollowedPodcast { feed, version, read_at, new }))
    }

    /// Every followed Podcast by name.
    pub fn followed_podcasts(&self) -> Result<Vec<PodcastSummary>> {
        let mut q = self.conn.prepare(
            "SELECT feed_url, title, author, art_url, read_at, (SELECT count(*) FROM episode WHERE podcast_id = p.id AND is_new) FROM podcast p ORDER BY title COLLATE NOCASE, id",
        )?;
        let rows = q.query_map([], |r| {
            Ok(PodcastSummary { feed_url: r.get(0)?, title: r.get(1)?, author: r.get(2)?, art: r.get(3)?, read_at: r.get(4)?, new_count: r.get::<_, i64>(5)? as usize })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// New Episodes of all followed Podcasts, newest first.
    pub fn new_episodes(&self, limit: usize) -> Result<Vec<NewEpisode>> {
        let mut q = self.conn.prepare(&format!(
            "SELECT {EPISODE}, p.feed_url, p.title, p.art_url FROM episode e JOIN podcast p ON p.id = e.podcast_id
             WHERE e.is_new ORDER BY coalesce(e.published_at, p.read_at) DESC, e.place LIMIT ?1"
        ))?;
        let rows = q.query_map([limit as i64], |r| Ok(NewEpisode { episode: episode(r)?, feed_url: r.get(8)?, podcast: r.get(9)?, podcast_art: r.get(10)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The learner has seen the Episodes of this Podcast, or of all of them.
    pub fn episodes_seen(&self, feed_url: Option<&str>) -> Result<()> {
        self.conn.execute("UPDATE episode SET is_new = 0 WHERE is_new AND (?1 IS NULL OR podcast_id = (SELECT id FROM podcast WHERE feed_url = ?1))", [feed_url])?;
        Ok(())
    }

    /// Episode keys of all Sources that can be Episodes, each with its Source. An Episode of a
    /// YouTube channel has the id of its video as key, and is an ordinary YouTube Source.
    pub fn episode_sources(&self) -> Result<HashMap<String, i64>> {
        let mut q = self.conn.prepare("SELECT origin_uri, id FROM source WHERE kind IN ('podcast', 'youtube') ORDER BY id DESC")?;
        Ok(q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds the Source of an Episode whose audio is at `media_path`.
    pub fn add_episode_source(&self, title: &str, from: &EpisodeOrigin, media_path: &str, duration_ms: Option<u64>) -> Result<i64> {
        let tx = self.conn.unchecked_transaction()?;
        let id = self.add_source(&NewSource { kind: SourceKind::Podcast, title: title.into(), origin_uri: from.key.clone(), media_path: Some(media_path.into()), duration_ms })?;
        tx.execute("INSERT INTO podcast_source(source_id, podcast, audio_url, art_url) VALUES (?1, ?2, ?3, ?4)", params![id, from.podcast, from.audio_url, from.art])?;
        tx.commit()?;
        Ok(id)
    }

    pub fn episode_origin(&self, source_id: i64) -> Result<Option<EpisodeOrigin>> {
        Ok(self
            .conn
            .query_row(
                "SELECT s.origin_uri, p.podcast, p.audio_url, p.art_url FROM podcast_source p JOIN source s ON s.id = p.source_id WHERE s.id = ?1",
                [source_id],
                |r| Ok(EpisodeOrigin { key: r.get(0)?, podcast: r.get(1)?, audio_url: r.get(2)?, art: r.get(3)? }),
            )
            .optional()?)
    }

    pub fn set_duration(&self, source_id: i64, duration_ms: u64) -> Result<()> {
        self.conn.execute("UPDATE source SET duration_ms = ?2 WHERE id = ?1", params![source_id, duration_ms as i64])?;
        Ok(())
    }
}
