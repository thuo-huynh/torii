//! YouTube channels: links to them, and what yt-dlp and YouTube's feed say about them.
use fukikae_youtube::channel::{address, from_listing, id_in, link, newest, parse_found, parse_newest, YOUTUBE};
use fukikae_youtube::ytdlp::{parse_listing, YtDlp};

const ID: &str = "UCmpkIzF3xFzhPez7gXOyhVg";

#[test]
fn every_form_of_a_channel_link_is_known_and_others_are_not() {
    let by_id = Some(address(ID));
    assert_eq!(link(&format!("https://www.youtube.com/channel/{ID}")), by_id);
    assert_eq!(link(&format!(" http://m.youtube.com/channel/{ID}/videos?view=0 ")), by_id);
    assert_eq!(link("https://youtube.com/@yurugengo/podcasts").as_deref(), Some("https://www.youtube.com/@yurugengo"));
    assert_eq!(link("https://www.youtube.com/c/Some/videos").as_deref(), Some("https://www.youtube.com/c/Some"));
    assert_eq!(id_in(&address(ID)), Some(ID));
    for other in ["https://www.youtube.com/watch?v=y3IlkfVkB4Q", "https://www.youtube.com/playlist?list=PLx", "https://www.youtube.com/channel/short", "https://example.com/@yurugengo", "https://www.youtube.com/@", "@yurugengo"] {
        assert_eq!(link(other), None, "{other}");
    }
}

#[test]
fn found_channels_have_a_name_and_a_picture_the_app_can_fetch() {
    let json = format!(
        r#"{{"entries":[
        {{"id":"{ID}","title":"ゆる言語学ラジオ","uploader_id":"@yurugengo","thumbnails":[{{"url":"//yt3.ggpht.com/a=s88","height":88,"width":88}},{{"url":"//yt3.ggpht.com/a=s176","height":176,"width":176}}]}},
        {{"id":"{ID}","title":"again"}},
        {{"id":"y3IlkfVkB4Q","title":"a video"}}]}}"#
    );
    let found = parse_found(&json).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].title.as_str(), found[0].handle.as_str(), found[0].art.as_deref()), ("ゆる言語学ラジオ", "@yurugengo", Some("https://yt3.ggpht.com/a=s176")));
    assert!(parse_found("null").is_err());
}

#[test]
fn a_channel_lists_what_everybody_can_watch() {
    let json = format!(
        r#"{{"channel_id":"{ID}","channel":"ゆる言語学ラジオ","title":"ゆる言語学ラジオ - 動画","uploader_id":"@yurugengo","description":"言語の話",
        "thumbnails":[{{"id":"banner_uncropped","url":"https://x/banner"}},{{"id":"7","url":"https://x/900","width":900,"height":900}},{{"id":"avatar_uncropped","url":"https://x/face"}}],
        "entries":[
        {{"id":"y3IlkfVkB4Q","title":"一","duration":3508,"availability":null}},
        {{"id":"Gzq9K4L631A","title":"会員","availability":"subscriber_only"}},
        {{"id":"FupSOv6MYjU","title":"これから","live_status":"is_upcoming"}}]}}"#
    );
    let listing = parse_listing(&json).unwrap();
    let c = from_listing(listing.clone(), 3).unwrap();
    assert_eq!((c.id.as_str(), c.title.as_str(), c.about.as_str(), c.art.as_deref()), (ID, "ゆる言語学ラジオ", "言語の話", Some("https://x/face")));
    assert_eq!(c.videos.len(), 1);
    assert_eq!((c.videos[0].title.as_str(), c.videos[0].duration_ms), ("一", Some(3_508_000)));
    // The ones left out count: three were asked for and three came, so there may be more.
    assert!(!c.complete);
    assert!(from_listing(listing, 100).unwrap().complete);
}

#[test]
fn the_feed_gives_exact_times() {
    let xml = r#"<?xml version="1.0"?><feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns="http://www.w3.org/2005/Atom"><title>Videos</title>
        <entry><yt:videoId>NZWJNzVVqak</yt:videoId><title>冬 &amp; 日常</title><published>2026-12-28T09:30:00+00:00</published></entry></feed>"#;
    let v = parse_newest(xml).unwrap();
    assert_eq!((v[0].id.as_str(), v[0].title.as_str(), v[0].published_at.unwrap().timestamp()), ("NZWJNzVVqak", "冬 & 日常", 1798450200));
    assert!(parse_newest("<html></html>").is_err());
}

/// `cargo test -p fukikae-youtube --test channel -- --ignored --nocapture`, with yt-dlp on PATH.
#[test]
#[ignore = "needs YouTube and yt-dlp"]
fn youtube_still_answers_like_this() {
    let y = YtDlp { exe: "yt-dlp".into(), ffmpeg_dir: None };
    let found = y.search_channels("ゆる言語学ラジオ").unwrap();
    assert!(found.iter().any(|f| f.id == ID), "{found:?}");
    let c = y.channel(&link("https://www.youtube.com/@yurugengo").unwrap(), 100).unwrap();
    assert_eq!((c.id.as_str(), c.title.as_str(), c.complete), (ID, "ゆる言語学ラジオ", false));
    assert!(c.art.is_some() && c.videos.len() > 80);
    let new = newest(YOUTUBE, ID).unwrap();
    assert!(new.iter().all(|n| n.published_at.is_some()));
    assert!(!new.is_empty() && new.iter().all(|n| c.videos.iter().any(|v| v.id == n.id)));
    assert!(matches!(y.channel("https://www.youtube.com/@this-does-not-exist-torii-0", 5), Err(fukikae_youtube::YtError::Missing(_))));
}
