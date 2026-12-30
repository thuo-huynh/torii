//! Study lists: studying Sources one after another.
use chrono::{DateTime, Utc};
use fukikae_store::{ListEntry, PlaylistVideo, StudyList};
use fukikae_youtube::YtError;
use serde::Serialize;

use crate::{with_fresh_ytdlp, Api, ApiError, LibraryItemDto, Listing, Result, YtDlp};

/// The most videos taken from one playlist.
pub const PLAYLIST_LIMIT: usize = 500;

/// One Study list among the others.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyListDto {
    pub id: i64,
    pub name: String,
    pub total: usize,
    pub finished: usize,
    /// True when it was made from a YouTube playlist.
    pub playlist: bool,
    /// True when the Source asked about is in it.
    pub has: bool,
}

/// A Source, or a Playlist video that is not one yet.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListEntryDto {
    pub id: i64,
    pub source: Option<LibraryItemDto>,
    pub video_id: Option<String>,
    pub title: String,
    pub duration_ms: Option<u64>,
    pub finished: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListViewDto {
    pub id: i64,
    pub name: String,
    pub playlist: bool,
    /// When the playlist was last read.
    pub read_at: Option<DateTime<Utc>>,
    pub entries: Vec<ListEntryDto>,
}

/// What comes after a Source in a Study list.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NextDto {
    pub list_id: i64,
    pub list: String,
    /// Nothing when all the others are Finished.
    pub entry: Option<ListEntryDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistReadDto {
    pub list_id: i64,
    /// Videos that were not in the Study list before.
    pub added: usize,
    /// How many the playlist has, when that is more than the app takes.
    pub cut_from: Option<usize>,
}

impl Api {
    /// Most recently used first. `source_id` asks which of them have that Source.
    pub fn study_lists(&self, source_id: Option<i64>) -> Result<Vec<StudyListDto>> {
        let library = self.library()?;
        self.store
            .lists()?
            .into_iter()
            .map(|l| {
                let entries = self.entries(&l, &library)?;
                Ok(StudyListDto {
                    id: l.id,
                    name: l.name,
                    total: entries.len(),
                    finished: entries.iter().filter(|e| e.finished).count(),
                    playlist: l.playlist_id.is_some(),
                    has: source_id.is_some() && entries.iter().any(|e| e.source.as_ref().map(|s| s.id) == source_id),
                })
            })
            .collect()
    }

    pub fn study_list(&self, id: i64) -> Result<ListViewDto> {
        let l = self.store.list(id)?;
        let entries = self.entries(&l, &self.library()?)?;
        Ok(ListViewDto { id, name: l.name, playlist: l.playlist_id.is_some(), read_at: l.read_at, entries })
    }

    fn entries(&self, list: &StudyList, library: &[LibraryItemDto]) -> Result<Vec<ListEntryDto>> {
        let entry = |e: ListEntry| {
            let source = library.iter().find(|l| Some(l.id) == e.source_id).cloned();
            let (video_id, title, duration_ms) = e.video.map(|v| (Some(v.id), v.title, v.duration_ms)).unwrap_or_default();
            ListEntryDto {
                id: e.id,
                title: source.as_ref().map(|s| s.title.clone()).unwrap_or(title),
                duration_ms: source.as_ref().and_then(|s| s.duration_ms).or(duration_ms),
                finished: source.as_ref().is_some_and(|s| s.finished),
                source,
                video_id,
            }
        };
        Ok(self.store.list_entries(list.id)?.into_iter().map(entry).collect())
    }

    pub fn add_study_list(&self, name: &str) -> Result<i64> {
        Ok(self.store.add_list(list_name(name)?, Utc::now())?)
    }

    pub fn rename_study_list(&self, id: i64, name: &str) -> Result<()> {
        Ok(self.store.rename_list(id, list_name(name)?)?)
    }

    pub fn delete_study_list(&self, id: i64) -> Result<()> {
        Ok(self.store.delete_list(id)?)
    }

    /// False when the Source is in the Study list already.
    pub fn add_to_study_list(&self, list_id: i64, source_id: i64) -> Result<bool> {
        self.store.list(list_id)?;
        self.store.source(source_id)?;
        Ok(self.store.add_to_list(list_id, source_id)?)
    }

    pub fn set_entry_removed(&self, entry_id: i64, removed: bool) -> Result<()> {
        Ok(self.store.set_entry_removed(entry_id, removed)?)
    }

    pub fn order_study_list(&self, list_id: i64, entries: &[i64]) -> Result<()> {
        Ok(self.store.order_list(list_id, entries)?)
    }

    /// The learner opened a Source from this Study list.
    pub fn use_study_list(&self, id: i64) -> Result<()> {
        Ok(self.store.use_list(id, Utc::now())?)
    }

    /// The next entry after a Source that is not Finished, going on from the top after the last one.
    /// Nothing when the Source is not in the Study list.
    pub fn next_in_list(&self, list_id: i64, source_id: i64) -> Result<Option<NextDto>> {
        self.next(self.store.list(list_id)?, source_id, &self.library()?)
    }

    fn next(&self, list: StudyList, source_id: i64, library: &[LibraryItemDto]) -> Result<Option<NextDto>> {
        let mut entries = self.entries(&list, library)?;
        let Some(at) = entries.iter().position(|e| e.source.as_ref().is_some_and(|s| s.id == source_id)) else { return Ok(None) };
        entries.rotate_left(at);
        Ok(Some(NextDto { list_id: list.id, list: list.name, entry: entries.into_iter().skip(1).find(|e| !e.finished) }))
    }

    /// What Home offers when the Source studied last is Finished and the learner is still at its end:
    /// the next entry of the Study list used last that has it.
    pub(crate) fn next_at_home(&self, library: &[LibraryItemDto]) -> Result<Option<NextDto>> {
        let Some(last) = library.first().filter(|l| l.finished && l.progress_idx.is_some_and(|i| i + 1 == l.line_count)) else { return Ok(None) };
        for list in self.store.lists()? {
            if let Some(next) = self.next(list, last.id, library)? {
                return Ok(next.entry.is_some().then_some(next));
            }
        }
        Ok(None)
    }

    // ---------- YouTube playlists ----------

    /// The Study list already made from a playlist.
    pub fn find_playlist(&self, playlist_id: &str) -> Result<Option<i64>> {
        Ok(self.store.find_playlist(playlist_id)?)
    }

    /// Makes a Study list from what [`fetch_playlist`] read.
    pub fn add_playlist(&self, playlist_id: &str, listing: Listing) -> Result<PlaylistReadDto> {
        if let Some(list_id) = self.find_playlist(playlist_id)? {
            return Ok(PlaylistReadDto { list_id, added: 0, cut_from: None });
        }
        let cut_from = cut_from(&listing);
        let name = if listing.title.trim().is_empty() { "Playlist YouTube".to_string() } else { listing.title.trim().to_string() };
        let videos = videos(listing);
        let list_id = self.store.add_playlist(playlist_id, &name, &videos, Utc::now())?;
        Ok(PlaylistReadDto { list_id, added: videos.len(), cut_from })
    }

    /// The YouTube playlist a Study list was made from.
    pub fn playlist_of(&self, list_id: i64) -> Result<String> {
        self.store.list(list_id)?.playlist_id.ok_or(ApiError::NotFound)
    }

    /// Adds the playlist's new videos at the end of its Study list.
    pub fn update_playlist(&self, list_id: i64, listing: Listing) -> Result<PlaylistReadDto> {
        self.store.list(list_id)?;
        let cut_from = cut_from(&listing);
        Ok(PlaylistReadDto { list_id, added: self.store.update_playlist(list_id, &videos(listing), Utc::now())?, cut_from })
    }
}

fn list_name(name: &str) -> Result<&str> {
    match name.trim() {
        "" => Err(ApiError::ListName),
        n => Ok(n),
    }
}

fn cut_from(l: &Listing) -> Option<usize> {
    l.total.filter(|&t| l.read >= PLAYLIST_LIMIT && t > l.read)
}

fn videos(l: Listing) -> Vec<PlaylistVideo> {
    l.videos.into_iter().map(|v| PlaylistVideo { id: v.id, title: v.title, duration_ms: v.duration_ms }).collect()
}

/// The id of the playlist a link names. Refuses the lists YouTube makes for one viewer.
pub fn playlist_id(link: &str) -> Result<String> {
    let id = fukikae_youtube::playlist_id(link).ok_or(ApiError::InvalidYoutubeLink)?;
    // Curated lists of YouTube Music start like a Mix but are the same for everybody.
    if id.starts_with("RD") && !id.starts_with("RDCLAK") {
        return Err(ApiError::PlaylistMix);
    }
    if ["WL", "LL", "LM"].contains(&id.as_str()) {
        return Err(ApiError::PlaylistSignIn);
    }
    Ok(id)
}

/// Asks YouTube once for the names of a playlist's videos; nothing else about them is fetched.
pub fn fetch_playlist(playlist_id: &str, ytdlp: &YtDlp) -> Result<Listing> {
    let url = format!("https://www.youtube.com/playlist?list={playlist_id}");
    let listing = with_fresh_ytdlp(ytdlp, |y| match y.list(&url, 1, PLAYLIST_LIMIT) {
        // A new yt-dlp would get the same answer.
        Err(e) if playlist_refusal(&e).is_some() => Ok(Err(e)),
        other => other.map(Ok),
    })
    .and_then(|r| r)
    .map_err(|e| playlist_refusal(&e).unwrap_or_else(|| ApiError::PlaylistUnread(e.to_string())))?;
    if listing.videos.is_empty() { Err(ApiError::PlaylistEmpty) } else { Ok(listing) }
}

/// What the learner is told about an answer that is not about yt-dlp being old.
fn playlist_refusal(e: &YtError) -> Option<ApiError> {
    let text = e.to_string();
    let says = |words: &[&str]| words.iter().any(|w| text.contains(w));
    if matches!(e, YtError::Network(_)) {
        Some(ApiError::PlaylistOffline)
    } else if says(&["HTTP Error 429", "not a bot"]) {
        Some(ApiError::PlaylistLimited)
    } else if says(&["unviewable"]) {
        Some(ApiError::PlaylistMix)
    } else if says(&["does not exist", "HTTP Error 400", "HTTP Error 404", "is private"]) {
        Some(ApiError::PlaylistGone)
    } else {
        None
    }
}
