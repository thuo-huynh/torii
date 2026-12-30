use fukikae_store::Store;

#[test]
fn reopening_a_database_keeps_data_and_does_not_rerun_migrations() {
    let dir = std::env::temp_dir().join(format!("fukikae-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("data.sqlite");
    {
        let s = Store::open(&path).unwrap();
        s.set_setting("theme", "dark").unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(s.schema_version().unwrap(), 4);
    assert_eq!(s.setting("theme").unwrap().as_deref(), Some("dark"));
}

#[test]
fn a_source_left_at_its_last_line_by_an_older_version_is_finished() {
    let path = std::env::temp_dir().join(format!("fukikae-finished-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    Store::open(&path).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    // Back to version 3, the one before Study lists.
    db.execute_batch(
        "DROP TABLE study_list_entry; DROP TABLE study_list; ALTER TABLE source DROP COLUMN finished_at; PRAGMA user_version = 3;
         INSERT INTO source(id, kind, title, origin_uri, created_at, last_studied_at, progress_line_id) VALUES
           (1, 'text', 'done', '', '2026-01-01T00:00:00Z', '2026-01-03T00:00:00Z', 12), (2, 'text', 'half', '', '2026-01-01T00:00:00Z', '2026-01-02T00:00:00Z', 21);
         INSERT INTO track(id, source_id, lang, origin) VALUES (1, 1, 'ja', 'file'), (2, 2, 'ja', 'file');
         INSERT INTO line(id, track_id, idx, text) VALUES (11, 1, 0, 'a'), (12, 1, 1, 'b'), (21, 2, 0, 'a'), (22, 2, 1, 'b');",
    )
    .unwrap();
    drop(db);

    let library = Store::open(&path).unwrap().library().unwrap();
    assert_eq!(library.iter().map(|l| (l.title.as_str(), l.finished)).collect::<Vec<_>>(), [("done", true), ("half", false)]);
}
