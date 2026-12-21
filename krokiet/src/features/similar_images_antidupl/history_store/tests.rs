use super::*;

fn snapshot() -> ScanSnapshot {
    ScanSnapshot {
        included_paths: vec!["images".to_string()],
        included_paths_referenced: Vec::new(),
        excluded_paths: Vec::new(),
        excluded_items: String::new(),
        allowed_extensions: String::new(),
        excluded_extensions: String::new(),
        minimum_file_size: 16,
        maximum_file_size: i32::MAX,
        recursive_search: true,
        use_cache: true,
        ignore_other_file_systems: false,
        delete_outdated_cache_entries: true,
        hide_hard_links: true,
        max_difference: 5.0,
        detect_transformations: false,
        ignore_same_size: false,
        ignore_same_resolution: false,
        dry_run: false,
        path_config: crate::features::similar_images_antidupl::path_config::AntiDuplPathConfig::default(),
    }
}

fn history() -> HistoryFile {
    HistoryFile {
        schema: SCHEMA,
        app_version: "test".to_string(),
        created_at_ms: 1_700_000_000_000,
        duration_ms: 1234,
        scan: snapshot(),
        info: InfoSnapshot {
            groups: 1,
            duplicates: 1,
            files: 2,
            found: 4,
        },
        groups: vec![vec![
            EntrySnapshot {
                path: PathBuf::from("images/a.jpg"),
                size: 10,
                width: 64,
                height: 64,
                modified_date: 7,
                blockiness: Some(1.5),
                blurring: Some(2.5),
                difference: 42,
            },
            EntrySnapshot {
                path: PathBuf::from("images/b.jpg"),
                size: 20,
                width: 64,
                height: 64,
                modified_date: 8,
                blockiness: Some(3.5),
                blurring: Some(4.5),
                difference: 0,
            },
        ]],
    }
}

#[test]
fn json_round_trip_keeps_groups_and_scan_settings() {
    let history = history();
    let bytes = serde_json::to_vec(&history).expect("history must serialize");
    let decoded: HistoryFile = serde_json::from_slice(&bytes).expect("history must deserialize");

    assert_eq!(decoded.schema, SCHEMA);
    assert_eq!(decoded.info.groups, 1);
    assert!((decoded.scan.max_difference - 5.0).abs() < f32::EPSILON);
    assert_eq!(decoded.groups[0].len(), 2);
    assert_eq!(decoded.groups[0][0].path, PathBuf::from("images/a.jpg"));
    assert_eq!(decoded.groups[0][1].difference, 0);
}

#[test]
fn entry_snapshot_rebuilds_an_entry_without_signatures() {
    let mut history = history();
    let entry = history.groups.remove(0).remove(0).into_entry();

    assert_eq!(entry.path, PathBuf::from("images/a.jpg"));
    assert_eq!(entry.difference, 42);
    assert!(entry.pixels.is_empty());
    assert!(entry.fast.is_empty());
}

#[test]
fn history_meta_keeps_size_and_roots() {
    let history = history();
    let meta = history_meta(&history, "20260101-120000.json".to_string(), 512);

    assert_eq!(meta.file, "20260101-120000.json");
    assert_eq!(meta.groups, 1);
    assert_eq!(meta.found, 4);
    assert_eq!(meta.bytes, 512);
    assert_eq!(meta.roots, vec!["images".to_string()]);
    assert!((meta.max_difference - 5.0).abs() < f32::EPSILON);
}
