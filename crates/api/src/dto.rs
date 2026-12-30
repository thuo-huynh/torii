//! Shapes sent to the window as JSON (camelCase).
use chrono::{DateTime, Utc};
use fukikae_core::analyze::Word;
use fukikae_dict::Entry;
use fukikae_store::{LibraryItem, SavedWordView, SourceKind, TrackOrigin};
use serde::Serialize;

use crate::Role;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum KindDto {
    LocalVideo,
    Youtube,
    Pdf,
    Text,
    Podcast,
}

impl From<SourceKind> for KindDto {
    fn from(k: SourceKind) -> Self {
        match k {
            SourceKind::LocalVideo => KindDto::LocalVideo,
            SourceKind::Youtube => KindDto::Youtube,
            SourceKind::Pdf => KindDto::Pdf,
            SourceKind::Text => KindDto::Text,
            SourceKind::Podcast => KindDto::Podcast,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OriginDto {
    Embedded,
    File,
    Youtube,
    /// The transcript a podcast feed links to.
    Feed,
    /// Made from speech on this computer. Whisper was the first Model to do it.
    Whisper,
    Machine,
}

impl From<TrackOrigin> for OriginDto {
    fn from(o: TrackOrigin) -> Self {
        match o {
            TrackOrigin::Embedded => OriginDto::Embedded,
            TrackOrigin::File => OriginDto::File,
            TrackOrigin::Youtube => OriginDto::Youtube,
            TrackOrigin::Feed => OriginDto::Feed,
            TrackOrigin::Whisper => OriginDto::Whisper,
            TrackOrigin::Machine => OriginDto::Machine,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItemDto {
    pub id: i64,
    pub kind: KindDto,
    pub title: String,
    pub duration_ms: Option<u64>,
    pub line_count: usize,
    pub saved_count: usize,
    pub progress_idx: Option<usize>,
    pub last_studied_at: Option<DateTime<Utc>>,
    /// The learner has been at its last Line.
    pub finished: bool,
    pub ja_origin: Option<OriginDto>,
    pub vi_origin: Option<OriginDto>,
    /// A picture on disk, once there is one.
    pub cover: Option<String>,
}

impl LibraryItemDto {
    pub(crate) fn new(l: LibraryItem, cover: Option<String>) -> Self {
        LibraryItemDto {
            id: l.id,
            kind: l.kind.into(),
            title: l.title,
            duration_ms: l.duration_ms,
            line_count: l.line_count,
            saved_count: l.saved_count,
            progress_idx: l.progress_idx,
            last_studied_at: l.last_studied_at,
            finished: l.finished,
            ja_origin: l.ja_origin.map(Into::into),
            vi_origin: l.vi_origin.map(Into::into),
            cover,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DueWordDto {
    pub lemma: String,
    pub reading: String,
    /// The Line it was met in.
    pub example: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeDto {
    pub due_count: usize,
    /// The first few Due Cards.
    pub due_words: Vec<DueWordDto>,
    pub library: Vec<LibraryItemDto>,
    /// The Line to go on with in the first Source of the library.
    pub current: Option<LineDto>,
    /// What a Study list goes on with, when that first Source is Finished.
    pub next: Option<crate::NextDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDto {
    pub id: i64,
    pub title: String,
    pub kind: KindDto,
    /// File the player loads (possibly a remuxed copy in the cache).
    pub media_path: String,
    pub duration_ms: Option<u64>,
    pub offset_ms: i64,
    pub progress_line_id: Option<i64>,
    pub ja_origin: Option<OriginDto>,
    pub vi_origin: Option<OriginDto>,
    /// Name of the Podcast an Episode is from.
    pub podcast: Option<String>,
    /// A picture on disk, once there is one.
    pub cover: Option<String>,
    /// True when the app no longer has the Episode's audio and has to download it again.
    pub audio_missing: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RubyDto {
    pub text: String,
    pub reading: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordDto {
    pub surface: String,
    pub reading: String,
    pub lemma: String,
    pub lemma_reading: String,
    pub role: Option<Role>,
    pub uncertain: bool,
    pub ruby: Vec<RubyDto>,
}

impl From<Word> for WordDto {
    fn from(w: Word) -> Self {
        WordDto {
            surface: w.surface,
            reading: w.reading,
            lemma: w.lemma,
            lemma_reading: w.lemma_reading,
            role: w.role.map(Into::into),
            uncertain: w.uncertain,
            ruby: w.ruby.into_iter().map(|r| RubyDto { text: r.text, reading: r.reading }).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViDto {
    pub text: String,
    pub machine: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LineDto {
    pub id: i64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub ja: String,
    pub words: Vec<WordDto>,
    pub vi: Option<ViDto>,
    /// PDF page, from 1.
    pub page: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyDto {
    pub source: SourceDto,
    pub lines: Vec<LineDto>,
    /// False until the app can split Lines into Words.
    pub has_words: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HanVietDto {
    pub kanji: String,
    pub readings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedRefDto {
    pub id: i64,
    pub meaning_vi: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LookupDto {
    pub lemma: String,
    pub reading: String,
    pub romaji: String,
    pub entries: Vec<Entry>,
    pub han_viet: Vec<HanVietDto>,
    pub saved: Option<SavedRefDto>,
    pub has_dictionary: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExampleRefDto {
    pub line_id: i64,
    pub ja: String,
    pub at_ms: Option<i64>,
    pub source_id: i64,
    pub source_title: String,
    pub source_kind: KindDto,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedWordDto {
    pub id: i64,
    pub lemma: String,
    pub reading: String,
    pub meaning_vi: String,
    pub due_at: DateTime<Utc>,
    pub examples: Vec<ExampleRefDto>,
}

impl From<SavedWordView> for SavedWordDto {
    fn from(w: SavedWordView) -> Self {
        SavedWordDto {
            id: w.id,
            lemma: w.lemma,
            reading: w.reading,
            meaning_vi: w.meaning_vi,
            due_at: w.due_at,
            examples: w
                .examples
                .into_iter()
                .map(|e| ExampleRefDto { line_id: e.line_id, ja: e.ja, at_ms: e.at_ms, source_id: e.source_id, source_title: e.source_title, source_kind: e.source_kind.into() })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExampleDto {
    pub line_id: i64,
    pub ja: String,
    pub words: Vec<WordDto>,
    pub vi: Option<ViDto>,
    pub at_ms: Option<i64>,
    pub source_id: i64,
    pub source_title: String,
    pub source_kind: KindDto,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCardDto {
    pub saved_word_id: i64,
    pub lemma: String,
    pub reading: String,
    pub romaji: String,
    pub meaning_vi: String,
    pub example: Option<ExampleDto>,
    pub han_viet: Vec<HanVietDto>,
    pub entries: Vec<Entry>,
    /// Time until due again for Again, Hard, Good, Easy.
    pub next_due_ms: [i64; 4],
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipDto {
    pub source_id: i64,
    pub media_path: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChunkDto {
    pub surface: String,
    pub reading: String,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationDto {
    pub chunks: Vec<ChunkDto>,
    pub correct: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingDto {
    pub id: i64,
    pub path: String,
}

/// A captions run in progress: where its Lines go and what to listen to.
#[derive(Debug, Clone)]
pub struct CaptionJob {
    pub track_id: i64,
    pub media: CaptionMedia,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptionMedia {
    /// A video on this computer, or an Episode's audio.
    File(String),
    /// A YouTube video id; only its audio stream is fetched.
    Youtube(String),
}

/// One Podcast with its Episodes, newest first.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PodcastDto {
    /// Address of its feed or YouTube channel, which is what names it.
    pub feed: String,
    pub title: String,
    pub author: String,
    /// Address of its picture; see [`crate::podcast_art`].
    pub art: Option<String>,
    pub about: String,
    pub followed: bool,
    /// When a followed Podcast was last read.
    pub read_at: Option<DateTime<Utc>>,
    pub episodes: Vec<EpisodeDto>,
    /// There are older Episodes to ask for.
    pub more: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeDto {
    pub key: String,
    pub title: String,
    pub duration_ms: Option<u64>,
    pub published_at: Option<DateTime<Utc>>,
    /// False when a feed has only a video of it, which Torii does not play.
    pub has_audio: bool,
    /// The feed links to a transcript that may have times.
    pub has_transcript: bool,
    pub is_new: bool,
    /// Its Source, once the learner studies it.
    pub source_id: Option<i64>,
}

/// A new Episode, with the Podcast it is from.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewEpisodeDto {
    pub feed: String,
    pub podcast: String,
    pub art: Option<String>,
    #[serde(flatten)]
    pub episode: EpisodeDto,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowedDto {
    pub feed: String,
    pub title: String,
    pub author: String,
    pub art: Option<String>,
    pub read_at: DateTime<Utc>,
    pub new_count: usize,
}

/// What the Podcast screen shows without the network.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PodcastsDto {
    pub followed: Vec<FollowedDto>,
    pub new_episodes: Vec<NewEpisodeDto>,
    pub starters: Vec<StarterDto>,
}

/// A Podcast Torii suggests to somebody who has none yet.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StarterDto {
    pub feed: String,
    pub title: String,
    pub art: Option<String>,
    /// Who it suits, in Vietnamese.
    pub why: String,
}

/// A Podcast found by name.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundPodcastDto {
    pub feed: String,
    pub title: String,
    pub author: String,
    pub art: Option<String>,
}
