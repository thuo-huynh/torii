//! Transcripts a feed links to: VTT, SRT and the JSON of the podcast namespace.
use fukikae_core::subtitle::{self, Cue, Format};
use serde_json::Value;

use crate::feed::{TranscriptFormat, TranscriptLink};
use crate::{fetch_text, Error, Result};

const MOST: usize = 8 * 1024 * 1024;

pub fn fetch(link: &TranscriptLink) -> Result<Vec<Cue>> {
    let cues = parse(&fetch_text(&link.url, MOST)?, link.format);
    if cues.is_empty() { Err(Error::NoTimes) } else { Ok(cues) }
}

/// Empty when nothing in it has a time.
pub fn parse(text: &str, format: TranscriptFormat) -> Vec<Cue> {
    let mut cues = match format {
        TranscriptFormat::Vtt => subtitle::parse(text, Format::Vtt).unwrap_or_default(),
        TranscriptFormat::Srt => subtitle::parse(text, Format::Srt).unwrap_or_default(),
        TranscriptFormat::Json => json(text),
    };
    // Players go by the order and the end of each Line; some files have neither right.
    cues.retain(|c| c.end_ms >= c.start_ms);
    cues.sort_by_key(|c| c.start_ms);
    // A transcript whose times are all the same has none.
    if cues.len() > 1 && cues.first().map(|c| c.start_ms) == cues.last().map(|c| c.start_ms) {
        cues.clear();
    }
    cues
}

fn json(text: &str) -> Vec<Cue> {
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    let segments: Vec<(f64, Option<f64>, &str)> = value["segments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| Some((s["startTime"].as_f64()?, s["endTime"].as_f64(), s["body"].as_str()?.trim())))
        .filter(|(start, _, body)| *start >= 0.0 && !body.is_empty())
        .collect();
    let ms = |seconds: f64| (seconds * 1000.0) as u64;
    segments
        .iter()
        .enumerate()
        .map(|(i, (start, end, body))| {
            // Some leave the end out: it lasts until the next one.
            let end = end.or_else(|| segments.get(i + 1).map(|n| n.0)).unwrap_or(start + 5.0);
            Cue { start_ms: ms(*start), end_ms: ms(end), text: body.to_string() }
        })
        .collect()
}
