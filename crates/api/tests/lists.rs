//! Study lists through the API. YouTube's answers are handed in, or come from a stand-in yt-dlp.
use std::path::PathBuf;

use fukikae_api::{playlist_id, Api, ApiError, Listing};
use fukikae_core::subtitle::Cue;
use fukikae_youtube::ytdlp::ListedVideo;
use fukikae_youtube::{Captions, Kind};

fn api(name: &str) -> (Api, PathBuf) {
    let d = std::env::temp_dir().join(format!("fukikae-api-lists-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    (Api::open(&d).unwrap(), d)
}

fn text(api: &Api, title: &str) -> i64 {
    api.add_text(title, "お寺に行きました。静かでした。").unwrap()
}

fn video(n: u32) -> ListedVideo {
    ListedVideo { id: format!("aaaaaaaaaa{n}"), title: format!("第{n}回"), duration_ms: Some(60_000), timestamp: None, availability: None, live_status: None }
}

fn listing(videos: &[u32]) -> Listing {
    Listing { title: "やさしい日本語".into(), total: Some(videos.len()), read: videos.len(), videos: videos.iter().map(|&n| video(n)).collect(), ..Default::default() }
}

fn study_video(api: &Api, n: u32) -> i64 {
    let cue = |s, t: &str| Cue { start_ms: s, end_ms: s + 900, text: t.into() };
    let ja = Some((Kind::Manual, vec![cue(0, "はい。"), cue(1_000, "そうです。")]));
    api.add_youtube(&format!("aaaaaaaaaa{n}"), Captions { title: format!("第{n}回"), duration_ms: None, ja, vi: None }).unwrap()
}

fn titles(api: &Api, list: i64) -> Vec<String> {
    api.study_list(list).unwrap().entries.into_iter().map(|e| e.title).collect()
}

fn finish(api: &Api, source: i64) {
    let last = api.study(source).unwrap().lines.last().unwrap().id;
    api.set_progress(source, last, false).unwrap();
}

#[test]
fn a_source_can_be_in_many_lists_but_once_in_each() {
    let (api, _) = api("many");
    let (a, b) = (text(&api, "A"), text(&api, "B"));
    let (n3, trip) = (api.add_study_list(" N3 ").unwrap(), api.add_study_list("Du lịch").unwrap());
    assert!(matches!(api.add_study_list("  "), Err(ApiError::ListName)));

    assert!(api.add_to_study_list(n3, a).unwrap());
    assert!(!api.add_to_study_list(n3, a).unwrap(), "it is there already");
    api.add_to_study_list(n3, b).unwrap();
    api.add_to_study_list(trip, a).unwrap();

    assert_eq!(titles(&api, n3), ["A", "B"]);
    let has: Vec<_> = api.study_lists(Some(b)).unwrap().into_iter().map(|l| (l.name, l.total, l.has)).collect();
    assert!(has.contains(&("N3".into(), 2, true)) && has.contains(&("Du lịch".into(), 1, false)), "{has:?}");
    api.rename_study_list(n3, "N3 nghe").unwrap();
    assert_eq!(api.study_list(n3).unwrap().name, "N3 nghe");
}

#[test]
fn the_order_is_kept_and_an_entry_taken_out_returns_to_its_place() {
    let (api, dir) = api("order");
    let list = api.add_study_list("L").unwrap();
    for t in ["A", "B", "C"] {
        api.add_to_study_list(list, text(&api, t)).unwrap();
    }
    let ids: Vec<_> = api.study_list(list).unwrap().entries.iter().map(|e| e.id).collect();

    api.order_study_list(list, &[ids[2], ids[0], ids[1]]).unwrap();
    api.set_entry_removed(ids[0], true).unwrap();
    assert_eq!(titles(&api, list), ["C", "B"]);
    api.set_entry_removed(ids[0], false).unwrap();
    assert_eq!(titles(&api, list), ["C", "A", "B"]);

    drop(api);
    assert_eq!(titles(&Api::open(&dir).unwrap(), list), ["C", "A", "B"]);
}

#[test]
fn an_entry_taken_out_can_be_added_again_at_the_end() {
    let (api, _) = api("again");
    let list = api.add_study_list("L").unwrap();
    let (a, b) = (text(&api, "A"), text(&api, "B"));
    api.add_to_study_list(list, a).unwrap();
    api.add_to_study_list(list, b).unwrap();
    api.set_entry_removed(api.study_list(list).unwrap().entries[0].id, true).unwrap();

    assert!(api.add_to_study_list(list, a).unwrap());
    assert_eq!(titles(&api, list), ["B", "A"]);
}

#[test]
fn deleting_a_list_keeps_its_sources_and_deleting_a_source_takes_it_out_of_every_list() {
    let (api, dir) = api("delete");
    let (a, b) = (text(&api, "A"), text(&api, "B"));
    let (one, two) = (api.add_study_list("1").unwrap(), api.add_study_list("2").unwrap());
    for l in [one, two] {
        api.add_to_study_list(l, a).unwrap();
        api.add_to_study_list(l, b).unwrap();
    }

    api.delete_study_list(one).unwrap();
    assert_eq!(api.library().unwrap().len(), 2);
    assert!(matches!(api.study_list(one), Err(ApiError::NotFound)));
    api.delete_source(a, &dir).unwrap();
    assert_eq!(titles(&api, two), ["B"]);
}

#[test]
fn a_source_is_finished_at_its_last_line_and_stays_so() {
    let (api, _) = api("finished");
    let a = text(&api, "A");
    let lines: Vec<_> = api.study(a).unwrap().lines.iter().map(|l| l.id).collect();
    let finished = || api.library().unwrap()[0].finished;

    api.set_progress(a, lines[0], false).unwrap();
    assert!(!finished());
    api.set_progress(a, lines[1], true).unwrap();
    assert!(!finished(), "more Lines are still being made");
    api.set_progress(a, lines[1], false).unwrap();
    assert!(finished());
    api.set_progress(a, lines[0], false).unwrap();
    assert!(finished(), "going back to the start does not undo it");
}

#[test]
fn the_next_entry_is_the_first_unfinished_one_after_the_source_then_from_the_top() {
    let (api, _) = api("next");
    let s: Vec<_> = ["A", "B", "C"].iter().map(|t| text(&api, t)).collect();
    let list = api.add_study_list("L").unwrap();
    s.iter().for_each(|&id| assert!(api.add_to_study_list(list, id).unwrap()));
    let next = |from: i64| api.next_in_list(list, from).unwrap().unwrap().entry.map(|e| e.title);

    finish(&api, s[1]);
    assert_eq!(next(s[0]).as_deref(), Some("C"), "B is finished");
    finish(&api, s[2]);
    assert_eq!(next(s[2]).as_deref(), Some("A"), "back to the top");
    finish(&api, s[0]);
    assert_eq!(next(s[0]), None);
    assert!(api.next_in_list(list, text(&api, "D")).unwrap().is_none(), "D is not in the list");
}

#[test]
fn home_goes_on_with_the_list_used_last_while_the_learner_is_at_the_end() {
    let (api, _) = api("home");
    let (a, b, c) = (text(&api, "A"), text(&api, "B"), text(&api, "C"));
    let (one, two) = (api.add_study_list("1").unwrap(), api.add_study_list("2").unwrap());
    for (l, s) in [(one, a), (one, b), (two, a), (two, c)] {
        api.add_to_study_list(l, s).unwrap();
    }
    let next = || api.home(chrono::Utc::now()).unwrap().next.map(|n| (n.list, n.entry.unwrap().title));
    assert_eq!(next(), None, "nothing is finished");

    api.use_study_list(one).unwrap();
    finish(&api, a);
    assert_eq!(next(), Some(("1".into(), "B".into())));
    api.set_progress(a, api.study(a).unwrap().lines[0].id, false).unwrap();
    assert_eq!(next(), None, "the learner is going through A again");
}

#[test]
fn a_playlist_becomes_a_list_whose_videos_are_not_in_the_library() {
    let (api, dir) = api("playlist");
    let two = study_video(&api, 2);

    let read = api.add_playlist("PL1", listing(&[1, 2, 3])).unwrap();
    assert_eq!((read.added, read.cut_from), (3, None));
    let view = api.study_list(read.list_id).unwrap();
    assert!(view.playlist && view.read_at.is_some());
    assert_eq!(view.name, "やさしい日本語");
    assert_eq!(view.entries.iter().map(|e| e.source.as_ref().map(|s| s.id)).collect::<Vec<_>>(), [None, Some(two), None]);
    assert_eq!(api.library().unwrap().len(), 1);

    let one = study_video(&api, 1);
    assert_eq!(api.study_list(read.list_id).unwrap().entries[0].source.as_ref().unwrap().id, one);
    assert!(!api.add_to_study_list(read.list_id, one).unwrap(), "its video is in the list");
    api.delete_source(one, &dir).unwrap();
    assert_eq!(titles(&api, read.list_id), ["第1回", "第2回", "第3回"], "the video stays where it was");
    assert!(api.study_list(read.list_id).unwrap().entries[0].source.is_none());

    assert_eq!(api.add_playlist("PL1", listing(&[1])).unwrap().list_id, read.list_id);
}

#[test]
fn reading_a_playlist_again_adds_only_what_the_list_never_had() {
    let (api, _) = api("update");
    let list = api.add_playlist("PL1", listing(&[1, 2, 3])).unwrap().list_id;
    let own = text(&api, "Bài của tôi");
    api.add_to_study_list(list, own).unwrap();
    api.add_to_study_list(list, study_video(&api, 5)).unwrap();
    let ids: Vec<_> = api.study_list(list).unwrap().entries.iter().map(|e| e.id).collect();
    api.order_study_list(list, &[ids[3], ids[0], ids[1], ids[2], ids[4]]).unwrap();
    api.set_entry_removed(ids[1], true).unwrap();

    let read = api.update_playlist(list, listing(&[2, 3, 4, 5])).unwrap();

    assert_eq!(read.added, 1, "2 was taken out, 5 is there as a Source, 1 is gone from YouTube");
    assert_eq!(titles(&api, list), ["Bài của tôi", "第1回", "第3回", "第5回", "第4回"]);
    assert_eq!(api.playlist_of(list).unwrap(), "PL1");
}

#[test]
fn a_very_long_playlist_says_how_much_was_left_out() {
    let (api, _) = api("long");
    let long = Listing { total: Some(812), read: 500, ..listing(&[1, 2]) };
    assert_eq!(api.add_playlist("PL1", long).unwrap().cut_from, Some(812));
}

#[test]
fn links_name_a_playlist_except_the_ones_made_for_one_viewer() {
    assert_eq!(playlist_id("https://www.youtube.com/playlist?list=PLabc-1_2&si=x").unwrap(), "PLabc-1_2");
    assert_eq!(playlist_id("https://www.youtube.com/watch?v=aaaaaaaaaa1&list=PLabc&index=2").unwrap(), "PLabc");
    assert_eq!(playlist_id("https://youtu.be/aaaaaaaaaa1?list=PLabc").unwrap(), "PLabc");
    assert!(matches!(playlist_id("https://www.youtube.com/watch?v=aaaaaaaaaa1&list=RDaaaaaaaaaa1"), Err(ApiError::PlaylistMix)));
    assert!(matches!(playlist_id("https://www.youtube.com/playlist?list=WL"), Err(ApiError::PlaylistSignIn)));
    for bad in ["https://youtu.be/aaaaaaaaaa1", "https://example.com/playlist?list=PLabc", "https://www.youtube.com/playlist?list=../x"] {
        assert!(matches!(playlist_id(bad), Err(ApiError::InvalidYoutubeLink)), "{bad}");
    }
}

#[test]
fn lists_and_finished_sources_are_in_the_backup() {
    let (api, dir) = api("backup");
    let a = text(&api, "A");
    finish(&api, a);
    let list = api.add_study_list("L").unwrap();
    api.add_to_study_list(list, a).unwrap();
    let (file, other) = (dir.join("backup.sqlite"), dir.join("other"));
    api.export(&file).unwrap();

    Api::restore(&other, &file).unwrap();

    let entries = Api::open(&other).unwrap().study_list(list).unwrap().entries;
    assert_eq!(entries.iter().map(|e| (e.title.as_str(), e.finished)).collect::<Vec<_>>(), [("A", true)]);
}

/// What the learner reads for each way YouTube says no.
#[cfg(unix)]
#[test]
fn youtube_refusals_are_told_apart() {
    use std::os::unix::fs::PermissionsExt;
    let (_, dir) = api("refusals");
    let exe = dir.join("yt-dlp");
    std::fs::write(&exe, "#!/bin/sh\ncase \"$*\" in *-U*) exit 1 ;; esac\nfor url; do :; done\ncat \"$(dirname \"$0\")/${url##*=}\" >&2\n[ \"${url##*=}\" = empty ] && echo '{\"title\":\"t\",\"entries\":[]}' && exit 0\nexit 1\n").unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let ytdlp = fukikae_api::YtDlp { exe, ffmpeg_dir: None };
    let answer = |name: &str, error: &str| {
        std::fs::write(dir.join(name), error).unwrap();
        fukikae_api::fetch_playlist(name, &ytdlp).unwrap_err()
    };

    assert!(matches!(answer("private", "ERROR: [youtube:tab] x: YouTube said: The playlist does not exist."), ApiError::PlaylistGone));
    assert!(matches!(answer("typo", "ERROR: [youtube:tab] x: Unable to download API page: HTTP Error 400: Bad Request"), ApiError::PlaylistGone));
    assert!(matches!(answer("mix", "ERROR: [youtube:tab] x: YouTube said: This playlist type is unviewable."), ApiError::PlaylistMix));
    assert!(matches!(answer("limited", "ERROR: [youtube:tab] x: Unable to download API page: HTTP Error 429: Too Many Requests"), ApiError::PlaylistLimited));
    assert!(matches!(answer("offline", "ERROR: [youtube:tab] x: Failed to resolve (getaddrinfo failed)"), ApiError::PlaylistOffline));
    assert!(matches!(answer("strange", "ERROR: [youtube:tab] x: something new"), ApiError::PlaylistUnread(_)));
    assert!(matches!(answer("empty", ""), ApiError::PlaylistEmpty));
}
