//! Study lists: Sources, and videos of a YouTube playlist that are not Sources yet, in the
//! learner's order.
use chrono::{DateTime, Utc};
use rusqlite::{params, OptionalExtension};

use crate::{Result, Store, StoreError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StudyList {
    pub id: i64,
    pub name: String,
    /// The YouTube playlist it was made from.
    pub playlist_id: Option<String>,
    /// When that playlist was last read.
    pub read_at: Option<DateTime<Utc>>,
}

/// A video of a YouTube playlist, as YouTube lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistVideo {
    pub id: String,
    pub title: String,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListEntry {
    pub id: i64,
    /// A Playlist video finds its Source by the video, however that Source was added.
    pub source_id: Option<i64>,
    pub video: Option<PlaylistVideo>,
}

/// An entry's Source: its own, or the one made from its video.
const SOURCE: &str = "coalesce(e.source_id, (SELECT min(s.id) FROM source s WHERE s.kind = 'youtube' AND s.origin_uri = e.video_id))";

impl Store {
    pub fn add_list(&self, name: &str, at: DateTime<Utc>) -> Result<i64> {
        self.conn.execute("INSERT INTO study_list(name, created_at, used_at) VALUES (?1, ?2, ?2)", params![name, at])?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Most recently used first.
    pub fn lists(&self) -> Result<Vec<StudyList>> {
        let mut q = self.conn.prepare("SELECT id, name, playlist_id, read_at FROM study_list ORDER BY used_at DESC, id DESC")?;
        let rows = q.query_map([], |r| Ok(StudyList { id: r.get(0)?, name: r.get(1)?, playlist_id: r.get(2)?, read_at: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn list(&self, id: i64) -> Result<StudyList> {
        self.lists()?.into_iter().find(|l| l.id == id).ok_or(StoreError::NotFound)
    }

    pub fn rename_list(&self, id: i64, name: &str) -> Result<()> {
        found(self.conn.execute("UPDATE study_list SET name = ?2 WHERE id = ?1", params![id, name])?)
    }

    /// Its Sources stay in the Library.
    pub fn delete_list(&self, id: i64) -> Result<()> {
        found(self.conn.execute("DELETE FROM study_list WHERE id = ?1", [id])?)
    }

    pub fn use_list(&self, id: i64, at: DateTime<Utc>) -> Result<()> {
        found(self.conn.execute("UPDATE study_list SET used_at = ?2 WHERE id = ?1", params![id, at])?)
    }

    /// In the learner's order, without those taken out.
    pub fn list_entries(&self, list_id: i64) -> Result<Vec<ListEntry>> {
        let mut q = self.conn.prepare(&format!(
            "SELECT e.id, {SOURCE}, e.video_id, e.title, e.duration_ms FROM study_list_entry e WHERE e.list_id = ?1 AND NOT e.removed ORDER BY e.place, e.id"
        ))?;
        let rows = q.query_map([list_id], |r| {
            let video = match r.get::<_, Option<String>>(2)? {
                Some(id) => Some(PlaylistVideo { id, title: r.get(3)?, duration_ms: r.get::<_, Option<i64>>(4)?.map(|d| d as u64) }),
                None => None,
            };
            Ok(ListEntry { id: r.get(0)?, source_id: r.get(1)?, video })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Puts a Source at the end of a Study list. False when it is there already.
    pub fn add_to_list(&self, list_id: i64, source_id: i64) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let old: Option<(i64, bool)> = tx
            .query_row(&format!("SELECT e.id, e.removed FROM study_list_entry e WHERE e.list_id = ?1 AND {SOURCE} = ?2 ORDER BY e.removed LIMIT 1"), [list_id, source_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        match old {
            Some((_, false)) => return Ok(false),
            Some((id, true)) => {
                tx.execute(&format!("UPDATE study_list_entry SET removed = 0, place = ({END}) WHERE id = ?2"), [list_id, id])?;
            }
            None => {
                tx.execute(&format!("INSERT INTO study_list_entry(list_id, place, source_id) VALUES (?1, ({END}), ?2)"), [list_id, source_id])?;
            }
        }
        tx.commit()?;
        Ok(true)
    }

    /// Takes an entry out, or puts it back where it was. The row stays, so that a Playlist video
    /// taken out does not come back when its playlist is read again.
    pub fn set_entry_removed(&self, entry_id: i64, removed: bool) -> Result<()> {
        found(self.conn.execute("UPDATE study_list_entry SET removed = ?2 WHERE id = ?1", params![entry_id, removed])?)
    }

    /// `entries` in their new order; ids of other lists are ignored.
    pub fn order_list(&self, list_id: i64, entries: &[i64]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut q = tx.prepare("UPDATE study_list_entry SET place = ?3 WHERE id = ?2 AND list_id = ?1")?;
            for (place, id) in entries.iter().enumerate() {
                q.execute(params![list_id, id, place as i64])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn find_playlist(&self, playlist_id: &str) -> Result<Option<i64>> {
        Ok(self.conn.query_row("SELECT id FROM study_list WHERE playlist_id = ?1", [playlist_id], |r| r.get(0)).optional()?)
    }

    /// Makes a Study list from a YouTube playlist, all of it or nothing.
    pub fn add_playlist(&self, playlist_id: &str, name: &str, videos: &[PlaylistVideo], at: DateTime<Utc>) -> Result<i64> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("INSERT INTO study_list(name, created_at, used_at, playlist_id) VALUES (?1, ?2, ?2, ?3)", params![name, at, playlist_id])?;
        let id = tx.last_insert_rowid();
        add_videos(&tx, id, videos, at)?;
        tx.commit()?;
        Ok(id)
    }

    /// Adds the videos a Study list has never had at its end, and answers how many. The rest of
    /// the list stays as the learner left it.
    pub fn update_playlist(&self, list_id: i64, videos: &[PlaylistVideo], at: DateTime<Utc>) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let added = add_videos(&tx, list_id, videos, at)?;
        tx.commit()?;
        Ok(added)
    }
}

/// The place after the last entry of list ?1.
const END: &str = "SELECT coalesce(max(place), -1) + 1 FROM study_list_entry WHERE list_id = ?1";

fn add_videos(tx: &rusqlite::Transaction, list_id: i64, videos: &[PlaylistVideo], at: DateTime<Utc>) -> Result<usize> {
    let mut known = tx.prepare(
        "SELECT EXISTS(SELECT 1 FROM study_list_entry e LEFT JOIN source s ON s.id = e.source_id
         WHERE e.list_id = ?1 AND (e.video_id = ?2 OR (s.kind = 'youtube' AND s.origin_uri = ?2)))",
    )?;
    let mut add = tx.prepare(&format!("INSERT INTO study_list_entry(list_id, place, video_id, title, duration_ms) VALUES (?1, ({END}), ?2, ?3, ?4)"))?;
    let mut added = 0;
    for v in videos {
        if !known.query_row(params![list_id, v.id], |r| r.get::<_, bool>(0))? {
            added += add.execute(params![list_id, v.id, v.title, v.duration_ms.map(|d| d as i64)])?;
        }
    }
    tx.execute("UPDATE study_list SET read_at = ?2 WHERE id = ?1", params![list_id, at])?;
    Ok(added)
}

fn found(changed: usize) -> Result<()> {
    if changed == 0 { Err(StoreError::NotFound) } else { Ok(()) }
}
