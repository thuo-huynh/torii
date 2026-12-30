//! Every suggested Podcast with a feed on the real network, the way a learner takes one: read, download,
//! ready to play. Run it by hand after a change to `starters.json`:
//! `cargo test -p fukikae-api --test podcast_feeds -- --ignored --nocapture`. `TORII_FEEDS` tries other feeds, one on each line.
use std::sync::atomic::AtomicBool;

use chrono::Utc;
use fukikae_api::{starters, Api, StudyEpisode};
use fukikae_media::Ffmpeg;

fn try_feed(link: &str) -> Result<String, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let api = Api::open(dir.path()).map_err(|e| e.to_string())?;
    let feed = api.feed_to_read(link, false).map_err(|e| e.to_string())?;
    let reading = feed.read(&|| Ok(None)).map_err(|e| e.to_string())?;
    api.feed_was_read(&feed, reading, Utc::now()).map_err(|e| e.to_string())?;
    let show = api.podcast(link).map_err(|e| e.to_string())?.ok_or("not kept")?;
    let words: String = show.episodes.iter().take(20).map(|e| e.title.as_str()).chain([show.about.as_str()]).collect();
    let kana = words.chars().filter(|c| ('\u{3041}'..='\u{30ff}').contains(c)).count();
    let newest = show.episodes.iter().find(|e| e.has_audio).ok_or("no audio")?;
    let StudyEpisode::Download(d) = api.study_episode(link, &newest.key).map_err(|e| e.to_string())? else { return Err("already there".into()) };
    let mut size = 0;
    let arrived = d.run(&Ffmpeg::from_path(), &mut |done, _| size = done, &AtomicBool::new(false), &mut |why| println!("  {why}")).map_err(|e| e.to_string())?;
    let added = api.episode_arrived(&d, arrived).map_err(|e| e.to_string())?;
    let src = api.study(added.source_id).map_err(|e| e.to_string())?.source;
    Ok(format!(
        "{} | {} | {} episodes, newest {} | {:.1} MB, {} s, feed says {} s | transcripts {} | {} kana | art {} | {}",
        show.title,
        show.author,
        show.episodes.len(),
        newest.published_at.map(|d| d.date_naive().to_string()).unwrap_or_default(),
        size as f64 / 1e6,
        src.duration_ms.unwrap_or_default() / 1000,
        newest.duration_ms.unwrap_or_default() / 1000,
        show.episodes.iter().filter(|e| e.has_transcript).count(),
        kana,
        show.art.unwrap_or_default(),
        show.about.chars().take(160).collect::<String>().replace('\n', " "),
    ))
}

#[test]
#[ignore = "needs the hosts of the podcasts"]
fn every_suggested_podcast_can_be_studied() {
    let others = std::env::var("TORII_FEEDS").unwrap_or_default();
    let feeds: Vec<String> = if others.trim().is_empty() { starters().into_iter().map(|s| s.feed).filter(|f| !f.starts_with("https://www.youtube.com/")).collect() } else { others.split_whitespace().map(String::from).collect() };
    let mut failed = 0;
    for feed in &feeds {
        match try_feed(feed) {
            Ok(what) => println!("OK {feed}\n  {what}"),
            Err(why) => {
                failed += 1;
                println!("FAILED {feed}\n  {why}");
            }
        }
    }
    assert_eq!(failed, 0, "of {}", feeds.len());
}
