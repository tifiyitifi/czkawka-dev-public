use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use tempfile::TempDir;

use super::test_helpers::*;
use super::*;
#[test]
fn recovery_removes_a_temp_file_left_after_the_rewrite() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let before = read_entries(&path);
    let journal = ArchiveJournal {
        version: JOURNAL_VERSION,
        state: JournalState::TempWritten,
        original: path.clone(),
        temp: temp.path().join("book.cbz.czknew-test"),
        backup: temp.path().join("book.cbz.czkold-test"),
    };
    fs::write(&journal.temp, b"partial").unwrap();
    write_journal(&journal).unwrap();

    let recovery = recover_archive_with(&path, &remove_file).unwrap();
    assert_eq!(recovery, ArchiveRecovery::Nothing);
    assert!(!journal.temp.exists());
    assert!(!journal_path(&path).exists());
    assert_eq!(read_entries(&path), before);
}

#[test]
fn recovery_restores_the_original_when_the_archive_is_missing() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("book.cbz");
    write_zip(&path, &[("001.png", b"kept")], b"");

    let before = read_entries(&path);
    let backup = temp.path().join("book.cbz.czkold-test");
    fs::rename(&path, &backup).unwrap();
    let journal = ArchiveJournal {
        version: JOURNAL_VERSION,
        state: JournalState::Swapped,
        original: path.clone(),
        temp: temp.path().join("book.cbz.czknew-test"),
        backup,
    };
    write_journal(&journal).unwrap();

    let recovery = recover_archive_with(&path, &remove_file).unwrap();
    assert_eq!(recovery, ArchiveRecovery::RestoredOriginal { archive: path.clone() });
    assert_eq!(read_entries(&path), before);
    assert!(!journal_path(&path).exists());
}

#[test]
fn writing_the_journal_leaves_no_temp_file() {
    let temp = TempDir::new().unwrap();
    let archive = temp.path().join("book.cbz");
    let journal = journal_for(&archive);

    write_journal(&journal).unwrap();

    let path = journal_path(&archive);
    assert!(path.exists());
    assert!(!path.with_extension("json.tmp").exists());
    let decoded: ArchiveJournal = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(decoded.original, archive);
}

#[test]
fn planning_recovers_an_archive_left_as_a_backup() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let member = image_members(&path)[0].clone();
    let before = read_entries(&path);
    let backup = temp.path().join("book.cbz.czkold-test");
    fs::rename(&path, &backup).unwrap();
    let journal = ArchiveJournal {
        version: JOURNAL_VERSION,
        state: JournalState::Swapped,
        original: path.clone(),
        temp: temp.path().join("book.cbz.czknew-test"),
        backup,
    };
    write_journal(&journal).unwrap();

    let plans = plan_removals(&[member]).unwrap();

    assert_eq!(plans.len(), 1);
    assert_eq!(read_entries(&path), before);
    assert!(!journal_path(&path).exists());
}

#[test]
fn recovery_restores_the_backup_when_the_new_archive_does_not_open() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("book.cbz");
    write_zip(&path, &[("old.png", b"old")], b"");
    let before = read_entries(&path);

    let backup = temp.path().join("book.cbz.czkold-test");
    fs::write(&backup, fs::read(&path).unwrap()).unwrap();
    fs::write(&path, b"not a zip").unwrap();
    let journal = ArchiveJournal {
        version: JOURNAL_VERSION,
        state: JournalState::Swapped,
        original: path.clone(),
        temp: temp.path().join("book.cbz.czknew-test"),
        backup,
    };
    write_journal(&journal).unwrap();

    let recovery = recover_archive_with(&path, &remove_file).unwrap();
    assert_eq!(recovery, ArchiveRecovery::RestoredOriginal { archive: path.clone() });
    assert_eq!(read_entries(&path), before);
}

#[test]
fn recovery_reports_a_corrupt_backup_instead_of_claiming_success() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("book.cbz");
    fs::write(&path, b"not a zip").unwrap();

    let backup = temp.path().join("book.cbz.czkold-test");
    fs::write(&backup, b"also not a zip").unwrap();
    let journal = ArchiveJournal {
        version: JOURNAL_VERSION,
        state: JournalState::Swapped,
        original: path.clone(),
        temp: temp.path().join("book.cbz.czknew-test"),
        backup,
    };
    write_journal(&journal).unwrap();

    let error = recover_archive_with(&path, &remove_file).unwrap_err();

    assert!(error.contains("restore"), "{error}");
    assert!(!journal_path(&path).exists());
    assert_eq!(fs::read(&path).unwrap(), b"also not a zip");
}

#[test]
fn recovery_keeps_a_valid_rewritten_archive_and_trashes_the_backup() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("book.cbz");
    write_zip(&path, &[("new.png", b"new")], b"");

    let backup = temp.path().join("book.cbz.czkold-test");
    write_zip(&backup, &[("new.png", b"new"), ("old.png", b"old")], b"");
    let journal = ArchiveJournal {
        version: JOURNAL_VERSION,
        state: JournalState::Swapped,
        original: path.clone(),
        temp: temp.path().join("book.cbz.czknew-test"),
        backup: backup.clone(),
    };
    write_journal(&journal).unwrap();

    let recovery = recover_archive_with(&path, &remove_file).unwrap();
    assert_eq!(recovery, ArchiveRecovery::KeptRewrittenArchive { archive: path.clone() });
    assert!(!backup.exists());
    assert_eq!(read_entries(&path).0, vec!["new.png"]);
    assert!(!journal_path(&path).exists());
}

#[test]
fn randomized_rewrites_keep_exactly_the_unselected_payloads() {
    let temp = TempDir::new().unwrap();
    let mut rng = StdRng::seed_from_u64(20261128);

    for round in 0..25 {
        let path = temp.path().join(format!("book-{round}.cbz"));
        let count = rng.random_range(1..9);
        let entries: Vec<(String, Vec<u8>)> = (0..count)
            .map(|index| {
                let size = rng.random_range(1..64);
                let payload: Vec<u8> = (0..size).map(|_| rng.random_range(0..=255)).collect();
                (format!("page-{index:03}.png"), payload)
            })
            .collect();
        let raw_entries: Vec<(&str, &[u8])> = entries.iter().map(|(name, payload)| (name.as_str(), payload.as_slice())).collect();
        write_zip(&path, &raw_entries, b"comment");

        let members = image_members(&path);
        let mut selected: Vec<ArchiveMember> = members.iter().filter(|_| rng.random_range(0..3) == 0).cloned().collect();
        if selected.is_empty() {
            selected.push(members[0].clone());
        }
        let selected_names: Vec<String> = selected.iter().map(|member| member.name.clone()).collect();

        let plans = plan_removals(&selected).unwrap();
        if plans[0].removes_whole_archive() {
            execute_removals_with(&plans, &Arc::new(AtomicBool::new(false)), None, &remove_file, &swap_archives);
            assert!(!path.exists());
            continue;
        }
        let outcomes = execute_removals_with(&plans, &Arc::new(AtomicBool::new(false)), None, &remove_file, &swap_archives);
        assert!(matches!(outcomes[0], ArchiveDeletionOutcome::Removed { .. }), "{outcomes:?}");

        let (names, payloads, _comment) = read_entries(&path);
        let expected_names: Vec<String> = entries.iter().filter(|(name, _)| !selected_names.contains(name)).map(|(name, _)| name.clone()).collect();
        let expected_payloads: Vec<Vec<u8>> = entries
            .iter()
            .filter(|(name, _)| !selected_names.contains(name))
            .map(|(_, payload)| payload.clone())
            .collect();
        assert_eq!(names, expected_names);
        assert_eq!(payloads, expected_payloads);
    }
    assert!(archive_temp_files(temp.path()).is_empty());
}
