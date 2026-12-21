use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use czkawka_core::tools::similar_images_antidupl::SimilarImagesAntiDuplEntry;
use slint::{ModelRc, VecModel};

use super::helpers::{checked_paths, enforce_limit_with, finalize_entry_with, recover_pending_deletions, restore_staged_file, temp_path, unique_destination, write_journal};
use super::undo::undo_delete;
use super::{MAX_UNDO_ENTRIES, StagedFile, UndoEntry, UndoState, drain_undo_and_redo, stage_delete_paths, stage_file};

fn temp_dir(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("czkawka-antidupl-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn cleanup(path: &Path) {
    let _ = fs::remove_dir_all(path);
}

#[test]
fn temp_path_avoids_collisions() {
    let dir = temp_dir("temp-path");
    let file = dir.join("image.jpg");
    fs::write(&file, b"x").unwrap();
    let first = temp_path(&file).unwrap();
    assert_eq!(first.file_name().unwrap().to_string_lossy(), "image.jpg.czkdel");
    fs::write(&first, b"x").unwrap();
    let second = temp_path(&file).unwrap();
    assert_eq!(second.file_name().unwrap().to_string_lossy(), "image.jpg.1.czkdel");
    cleanup(&dir);
}

#[test]
fn unique_destination_adds_suffix() {
    let dir = temp_dir("destination");
    let old = dir.join("a.jpg");
    fs::write(&old, b"a").unwrap();
    let target = dir.join("b.jpg");
    fs::write(&target, b"b").unwrap();
    let destination = unique_destination(&old, target.file_name().unwrap());
    assert_eq!(destination.file_name().unwrap().to_string_lossy(), "b_2.jpg");
    cleanup(&dir);
}

#[test]
fn staged_delete_can_be_restored() {
    let dir = temp_dir("undo");
    let file = dir.join("image.jpg");
    fs::write(&file, b"payload").unwrap();
    let state = UndoState {
        undo: Vec::new(),
        redo: Vec::new(),
        pending_cleanup: Vec::new(),
        journal_path: Some(dir.join("journal.json")),
    };

    let staged = stage_file(&file, &state, &[]).unwrap();
    assert!(!file.exists());
    assert!(staged.temp.exists());
    assert_eq!(fs::read(&staged.temp).unwrap(), b"payload");

    restore_staged_file(&staged).unwrap();
    assert!(file.exists());
    assert!(!staged.temp.exists());
    assert_eq!(fs::read(&file).unwrap(), b"payload");

    write_journal(&state.journal_path, &[]).unwrap();
    cleanup(&dir);
}

fn row(checked: bool, header: bool, dir: &str, name: &str) -> crate::SingleMainListModel {
    let mut values = vec![slint::SharedString::from(""); 6];
    values[crate::common::StrDataSimilarImages::Name as usize] = name.into();
    values[crate::common::StrDataSimilarImages::Path as usize] = dir.into();
    crate::SingleMainListModel {
        checked,
        header_row: header,
        filled_header_row: header,
        focused_row: false,
        val_str: ModelRc::new(VecModel::from(values)),
        val_int: ModelRc::new(VecModel::from(Vec::<i32>::new())),
    }
}

#[test]
fn checked_rows_produce_unique_paths() {
    let model = ModelRc::new(VecModel::from(vec![
        row(false, true, "", ""),
        row(true, false, "images", "a.jpg"),
        row(true, false, "images", "a.jpg"),
        row(false, false, "images", "b.jpg"),
    ]));
    assert_eq!(checked_paths(&model), vec![PathBuf::from("images").join("a.jpg")]);
}

#[test]
fn a_restored_delete_can_be_staged_again_for_redo() {
    let dir = temp_dir("redo");
    let file = dir.join("image.jpg");
    fs::write(&file, b"payload").unwrap();
    let state = UndoState {
        undo: Vec::new(),
        redo: Vec::new(),
        pending_cleanup: Vec::new(),
        journal_path: Some(dir.join("journal.json")),
    };

    let first = stage_file(&file, &state, &[]).unwrap();
    restore_staged_file(&first).unwrap();
    let second = stage_file(&file, &state, &[]).unwrap();

    assert!(!file.exists());
    assert_eq!(fs::read(&second.temp).unwrap(), b"payload");
    restore_staged_file(&second).unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"payload");
    cleanup(&dir);
}

#[test]
fn restore_refuses_to_overwrite_existing_file() {
    let dir = temp_dir("overwrite");
    let file = dir.join("image.jpg");
    fs::write(&file, b"old").unwrap();
    let temp = dir.join("image.jpg.czkdel");
    fs::write(&temp, b"new").unwrap();
    let staged = StagedFile { original: file.clone(), temp };

    assert!(restore_staged_file(&staged).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"old");
    cleanup(&dir);
}

#[test]
fn journal_write_failure_leaves_the_original_file_in_place() {
    let dir = temp_dir("journal-failure");
    let file = dir.join("image.jpg");
    fs::write(&file, b"payload").unwrap();
    let blocker = dir.join("blocked");
    fs::write(&blocker, b"x").unwrap();
    let state = UndoState {
        undo: Vec::new(),
        redo: Vec::new(),
        pending_cleanup: Vec::new(),
        journal_path: Some(blocker.join("journal.json")),
    };

    stage_file(&file, &state, &[]).unwrap_err();
    assert!(file.exists());
    assert!(!dir.join("image.jpg.czkdel").exists());
    cleanup(&dir);
}

#[test]
fn corrupt_journal_is_preserved_for_manual_recovery() {
    let dir = temp_dir("corrupt-journal");
    let journal = dir.join("journal.json");
    fs::write(&journal, "{ this is not json").unwrap();
    let state = UndoState {
        undo: Vec::new(),
        redo: Vec::new(),
        pending_cleanup: Vec::new(),
        journal_path: Some(journal.clone()),
    };
    let state = Arc::new(Mutex::new(state));

    let warnings = recover_pending_deletions(&state).unwrap();
    assert!(!warnings.is_empty());
    assert_eq!(fs::read_to_string(&journal).unwrap(), "{ this is not json");
    cleanup(&dir);
}

#[test]
fn journal_restores_pending_deletes_on_startup() {
    let dir = temp_dir("journal");
    let file = dir.join("image.jpg");
    fs::write(&file, b"payload").unwrap();
    let temp = dir.join("image.jpg.czkdel");
    fs::rename(&file, &temp).unwrap();
    let journal = dir.join("journal.json");
    write_journal(
        &Some(journal.clone()),
        &[StagedFile {
            original: file.clone(),
            temp: temp.clone(),
        }],
    )
    .unwrap();
    let state = UndoState {
        undo: Vec::new(),
        redo: Vec::new(),
        pending_cleanup: Vec::new(),
        journal_path: Some(journal.clone()),
    };
    let state = Arc::new(Mutex::new(state));

    let warnings = recover_pending_deletions(&state).unwrap();
    assert!(warnings.is_empty());
    assert!(file.exists());
    assert!(!temp.exists());
    assert_eq!(fs::read(&file).unwrap(), b"payload");
    assert_eq!(fs::read_to_string(&journal).unwrap().trim(), "[]");
    cleanup(&dir);
}

fn entry(path: &Path) -> SimilarImagesAntiDuplEntry {
    SimilarImagesAntiDuplEntry {
        path: path.to_path_buf(),
        size: 0,
        width: 0,
        height: 0,
        modified_date: 0,
        side: 0,
        pixels: Vec::new(),
        fast: Vec::new(),
        pixel_hash: 0,
        blockiness: None,
        blurring: None,
        difference: 0,
    }
}

fn journal_state(dir: &Path) -> UndoState {
    UndoState {
        undo: Vec::new(),
        redo: Vec::new(),
        pending_cleanup: Vec::new(),
        journal_path: Some(dir.join("journal.json")),
    }
}

#[test]
fn a_partial_undo_keeps_the_failed_file_and_its_group() {
    let dir = temp_dir("partial-undo");
    let a = dir.join("a.jpg");
    let b = dir.join("b.jpg");
    fs::write(&a, b"a").unwrap();
    fs::write(&b, b"b").unwrap();
    let state = journal_state(&dir);
    let staged_a = stage_file(&a, &state, &[]).unwrap();
    let staged_b = stage_file(&b, &state, &[]).unwrap();
    let groups = vec![(0, vec![entry(&a), entry(&b)])];

    fs::write(&b, b"newer").unwrap();
    let staged_b_temp = staged_b.temp.clone();
    let first = undo_delete(vec![staged_a, staged_b], groups);
    assert_eq!(first.errors.len(), 1);
    assert!(first.redo_entry.is_none());
    assert_eq!(first.reopen_path.as_deref(), Some(a.as_path()));
    assert!(staged_b_temp.exists());
    assert!(first.groups_to_restore.is_empty(), "a recreated file must not rejoin the group");

    let retry = first.retry_entry.expect("a partial undo must keep a retry entry");
    let UndoEntry::Delete { files, groups } = retry else {
        panic!("the retry entry must stay a delete entry");
    };
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].original, b);
    assert_eq!(groups[0].1.len(), 2);

    fs::remove_file(&b).unwrap();
    let second = undo_delete(files, groups);
    assert!(second.errors.is_empty());
    assert!(second.redo_entry.is_some());
    assert_eq!(second.groups_to_restore.len(), 1);
    assert_eq!(second.groups_to_restore[0].1.len(), 2);
    assert_eq!(fs::read(&b).unwrap(), b"b");
    cleanup(&dir);
}

#[test]
fn a_partial_redo_keeps_the_failed_files_for_another_attempt() {
    let dir = temp_dir("partial-redo");
    let file = dir.join("a.jpg");
    fs::write(&file, b"a").unwrap();
    let missing = dir.join("missing.jpg");
    let journal = dir.join("journal.json");
    let state = Arc::new(Mutex::new(journal_state(&dir)));

    let (staged, failed, errors) = stage_delete_paths(&[file.clone(), missing.clone()], &state);
    assert_eq!(staged.len(), 1);
    assert_eq!(failed, vec![missing]);
    assert_eq!(errors.len(), 1);
    assert!(!file.exists());
    assert!(staged[0].temp.exists());
    let written: Vec<StagedFile> = serde_json::from_str(&fs::read_to_string(&journal).unwrap()).unwrap();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].original, file);
    cleanup(&dir);
}

#[test]
fn a_failed_trash_move_keeps_the_staged_file_recoverable() {
    let dir = temp_dir("finalize-failure");
    let file = dir.join("image.jpg");
    fs::write(&file, b"payload").unwrap();
    let state = journal_state(&dir);
    let staged = stage_file(&file, &state, &[]).unwrap();

    let entry = UndoEntry::Delete {
        files: vec![staged.clone()],
        groups: Vec::new(),
    };
    let failed = finalize_entry_with(entry, &|_| Err("trash unavailable".to_string()));

    assert_eq!(failed.len(), 1);
    assert!(!file.exists());
    assert!(staged.temp.exists());
    assert_eq!(fs::read(&staged.temp).unwrap(), b"payload");
    cleanup(&dir);
}

#[test]
fn a_successful_finalize_trashes_the_staged_file() {
    let dir = temp_dir("finalize-success");
    let file = dir.join("image.jpg");
    fs::write(&file, b"payload").unwrap();
    let state = journal_state(&dir);
    let staged = stage_file(&file, &state, &[]).unwrap();

    let entry = UndoEntry::Delete {
        files: vec![staged.clone()],
        groups: Vec::new(),
    };
    let failed = finalize_entry_with(entry, &|path| fs::remove_file(path).map_err(|error| error.to_string()));

    assert!(failed.is_empty());
    assert!(!file.exists());
    assert!(!staged.temp.exists());
    cleanup(&dir);
}

#[test]
fn the_undo_limit_drops_only_the_oldest_entry() {
    let dir = temp_dir("undo-limit");
    let mut state = journal_state(&dir);
    for index in 0..=MAX_UNDO_ENTRIES {
        state.undo.push(UndoEntry::Rename {
            old: dir.join(format!("{index}.old")),
            new: dir.join(format!("{index}.new")),
        });
    }

    enforce_limit_with(&mut state, |_| Vec::new());

    assert_eq!(state.undo.len(), MAX_UNDO_ENTRIES);
    assert!(matches!(
        state.undo.first(),
        Some(UndoEntry::Rename { old, .. }) if old == &dir.join("1.old")
    ));
    cleanup(&dir);
}

#[test]
fn draining_the_undo_state_leaves_nothing_to_undo_or_redo() {
    let dir = temp_dir("drain");
    let mut state = journal_state(&dir);
    state.undo.push(UndoEntry::Rename {
        old: dir.join("a.jpg"),
        new: dir.join("b.jpg"),
    });
    state.undo.push(UndoEntry::Delete {
        files: Vec::new(),
        groups: Vec::new(),
    });
    state.redo.push(UndoEntry::Rename {
        old: dir.join("c.jpg"),
        new: dir.join("d.jpg"),
    });
    let state = Arc::new(Mutex::new(state));

    let drained = drain_undo_and_redo(&state);

    assert_eq!(drained.len(), 2);
    let state = state.lock().unwrap();
    assert!(state.undo.is_empty());
    assert!(state.redo.is_empty());
    cleanup(&dir);
}
