use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use tempfile::TempDir;

use super::test_helpers::*;
use super::*;
#[test]
fn planning_a_removal_writes_nothing() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let before: Vec<PathBuf> = fs::read_dir(temp.path()).unwrap().map(|entry| entry.unwrap().path()).collect();

    let plan = plan_removals(&[image_members(&path)[0].clone()]).unwrap();
    assert_eq!(plan[0].members.len(), 1);

    let after: Vec<PathBuf> = fs::read_dir(temp.path()).unwrap().map(|entry| entry.unwrap().path()).collect();
    assert_eq!(before, after);
}

#[test]
fn removing_one_member_keeps_every_other_entry_byte_identical() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let members = image_members(&path);
    let selected = members.iter().find(|member| member.name == "002.png").unwrap().clone();

    let plans = plan_removals(&[selected]).unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].total_entries, 4);
    assert_eq!(plans[0].remaining_entries, 3);

    let outcomes = execute_removals_with(&plans, &Arc::new(AtomicBool::new(false)), None, &remove_file, &swap_archives);
    assert_eq!(
        outcomes,
        vec![ArchiveDeletionOutcome::Removed {
            archive: path.clone(),
            members: 1,
            freed_bytes: 11,
            backup_left: None,
        }]
    );

    let (names, payloads, comment) = read_entries(&path);
    assert_eq!(names, vec!["001.png", "003.png", "ComicInfo.xml"]);
    assert_eq!(payloads, vec![b"first page".to_vec(), b"third page".to_vec(), b"<xml/>".to_vec()]);
    assert_eq!(comment, b"archive comment");
    assert!(archive_temp_files(temp.path()).is_empty());
}

#[test]
fn removing_every_entry_trashes_the_whole_archive() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("small.cbz");
    write_zip(&path, &[("001.png", b"one"), ("002.png", b"two")], b"");

    let plans = plan_removals(&image_members(&path)).unwrap();
    assert!(plans[0].removes_whole_archive());
    let freed_bytes = plans[0].freed_bytes;

    let outcomes = execute_removals_with(&plans, &Arc::new(AtomicBool::new(false)), None, &remove_file, &swap_archives);
    assert_eq!(
        outcomes,
        vec![ArchiveDeletionOutcome::TrashedWholeArchive {
            archive: path.clone(),
            members: 2,
            freed_bytes,
        }]
    );
    assert!(!path.exists());
}

#[test]
fn a_changed_whole_archive_is_not_trashed() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("small.cbz");
    write_zip(&path, &[("001.png", b"one"), ("002.png", b"two")], b"");
    let plans = plan_removals(&image_members(&path)).unwrap();
    assert!(plans[0].removes_whole_archive());

    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(b"x").unwrap();
    file.sync_all().unwrap();

    let outcomes = execute_removals_with(&plans, &Arc::new(AtomicBool::new(false)), None, &remove_file, &swap_archives);
    assert!(matches!(outcomes[0], ArchiveDeletionOutcome::Skipped { .. }));
    assert!(path.exists());
}

#[test]
fn a_read_only_archive_is_skipped_before_writing() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let plans = plan_removals(&[image_members(&path)[0].clone()]).unwrap();
    let original = fs::read(&path).unwrap();
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap();

    let outcomes = execute_removals_with(&plans, &Arc::new(AtomicBool::new(false)), None, &remove_file, &swap_archives);

    assert!(matches!(&outcomes[0], ArchiveDeletionOutcome::Skipped { reason, .. } if reason.contains("read only")));
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(archive_temp_files(temp.path()).is_empty());

    restore_writable(&path);
}

#[test]
fn a_duplicate_selection_is_rewritten_only_once() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let member = image_members(&path).into_iter().find(|member| member.name == "002.png").unwrap();

    let plans = plan_removals(&[member.clone(), member]).unwrap();
    assert_eq!(plans[0].members.len(), 1);

    execute_removals_with(&plans, &Arc::new(AtomicBool::new(false)), None, &remove_file, &swap_archives);
    let (names, _payloads, _comment) = read_entries(&path);
    assert_eq!(names, vec!["001.png", "003.png", "ComicInfo.xml"]);
}

#[test]
fn an_archive_changed_after_the_scan_is_rejected_without_writing() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let members = image_members(&path);
    let selected = members[0].clone();

    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(b"x").unwrap();
    file.sync_all().unwrap();

    let error = plan_removals(&[selected]).unwrap_err();
    assert!(error.contains("changed"), "{error}");
    assert!(archive_temp_files(temp.path()).is_empty());
}

#[test]
fn a_stale_member_identity_is_rejected() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let mut member = image_members(&path).into_iter().find(|member| member.name == "001.png").unwrap();
    member.crc32 ^= 0xFFFF;

    let error = plan_removals(&[member]).unwrap_err();
    assert!(error.contains("001.png"), "{error}");
}

#[test]
fn a_stale_member_identity_is_rejected_again_before_writing() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let mut plan = plan_removals(&[image_members(&path)[0].clone()]).unwrap().remove(0);
    plan.members[0].crc32 ^= 0xFFFF;
    let rewritten = temp.path().join("rewritten.cbz");

    let error = write_rewritten_archive(&plan, &rewritten).unwrap_err();

    assert!(error.contains("changed"), "{error}");
    assert!(!rewritten.exists());
}

#[test]
fn a_failed_swap_failure_injection_leaves_the_original_intact() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let before = read_entries(&path);
    let plans = plan_removals(&[image_members(&path)[0].clone()]).unwrap();

    let outcomes = execute_removals_with(&plans, &Arc::new(AtomicBool::new(false)), None, &remove_file, &|_archive, _temp, _backup| {
        Err("injected swap failure".to_string())
    });
    assert!(matches!(outcomes[0], ArchiveDeletionOutcome::Failed { .. }));
    assert_eq!(read_entries(&path), before);
    assert!(archive_temp_files(temp.path()).is_empty());
}

#[test]
fn a_failed_verification_restores_the_backup_and_removes_the_journal() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let before = read_entries(&path);
    let plans = plan_removals(&[image_members(&path)[0].clone()]).unwrap();
    let invalid = temp.path().join("invalid.czknew");
    fs::write(&invalid, b"not a zip").unwrap();

    let outcomes = execute_removals_with(&plans, &Arc::new(AtomicBool::new(false)), None, &remove_file, &move |archive, _temp, backup| {
        fs::rename(archive, backup).map_err(|error| error.to_string())?;
        fs::rename(&invalid, archive).map_err(|error| error.to_string())?;
        Ok(())
    });

    assert!(matches!(outcomes[0], ArchiveDeletionOutcome::Failed { .. }));
    assert_eq!(read_entries(&path), before);
    assert!(!journal_path(&path).exists());
    assert!(archive_temp_files(temp.path()).is_empty());
}

#[test]
fn a_failed_swap_rollback_keeps_the_journal_for_recovery() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let before = read_entries(&path);
    let plans = plan_removals(&[image_members(&path)[0].clone()]).unwrap();

    let outcomes = execute_removals_with(&plans, &Arc::new(AtomicBool::new(false)), None, &remove_file, &|archive, _temp, backup| {
        fs::rename(archive, backup).map_err(|error| error.to_string())?;
        fs::create_dir(archive).map_err(|error| error.to_string())?;
        Err("injected rollback failure".to_string())
    });

    assert!(matches!(outcomes[0], ArchiveDeletionOutcome::Failed { .. }));
    assert!(path.is_dir());
    assert!(journal_path(&path).exists());
    assert!(archive_temp_files(temp.path()).iter().any(|path| path.to_string_lossy().contains(BACKUP_PREFIX)));

    fs::remove_dir(&path).unwrap();
    let recovery = recover_archive_with(&path, &remove_file).unwrap();
    assert_eq!(recovery, ArchiveRecovery::RestoredOriginal { archive: path.clone() });
    assert_eq!(read_entries(&path), before);
    assert!(!journal_path(&path).exists());
    assert!(archive_temp_files(temp.path()).is_empty());
}

#[test]
fn swap_rolls_back_when_the_temp_cannot_be_moved_into_place() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let before = read_entries(&path);
    let backup = temp.path().join("book.cbz.czkold-test");
    let missing_temp = temp.path().join("missing.czknew");

    assert!(swap_archives(&path, &missing_temp, &backup).is_err());
    assert!(!backup.exists());
    assert_eq!(read_entries(&path), before);
}

#[test]
fn a_failed_trash_keeps_the_backup_and_reports_it() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let plans = plan_removals(&[image_members(&path)[0].clone()]).unwrap();

    let outcomes = execute_removals_with(
        &plans,
        &Arc::new(AtomicBool::new(false)),
        None,
        &|_path| Err("trash unavailable".to_string()),
        &swap_archives,
    );
    let ArchiveDeletionOutcome::Removed { backup_left, .. } = &outcomes[0] else {
        panic!("expected a rewritten archive, got {:?}", outcomes[0]);
    };
    let backup_left = backup_left.as_ref().expect("the old archive must stay until the trash succeeds");
    assert!(backup_left.exists());
    assert_eq!(read_entries(&path).0, vec!["002.png", "003.png", "ComicInfo.xml"]);
    assert!(journal_path(&path).exists());
}

#[test]
fn stopping_before_an_archive_leaves_it_untouched() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let plans = plan_removals(&[image_members(&path)[0].clone()]).unwrap();
    let stop_flag = Arc::new(AtomicBool::new(true));

    let outcomes = execute_removals_with(&plans, &stop_flag, None, &remove_file, &swap_archives);
    assert_eq!(outcomes, vec![ArchiveDeletionOutcome::Cancelled { archive: path.clone() }]);
    assert_eq!(read_entries(&path).0, vec!["001.png", "002.png", "003.png", "ComicInfo.xml"]);
}

#[test]
fn progress_reports_every_archive() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let plans = plan_removals(&[image_members(&path)[0].clone()]).unwrap();
    let (sender, receiver) = crossbeam_channel::unbounded();

    execute_removals_with(&plans, &Arc::new(AtomicBool::new(false)), Some(&sender), &remove_file, &swap_archives);
    drop(sender);

    let messages: Vec<ProgressData> = receiver.iter().collect();
    let last = messages.last().expect("at least the initial progress message");
    assert_eq!(last.stage, ToolStage::RemovingArchiveMembers);
    assert_eq!(last.entries_checked, 1);
    assert_eq!(last.entries_to_check, 1);
}

#[test]
fn an_archive_with_duplicate_names_is_refused_in_planning() {
    let temp = TempDir::new().unwrap();
    let path = duplicate_name_book(temp.path());

    let error = plan_one_archive(&path, &[]).unwrap_err();

    assert!(error.contains("duplicate"), "{error}");
}

#[test]
fn an_archive_with_duplicate_names_is_refused_before_writing() {
    let temp = TempDir::new().unwrap();
    let path = duplicate_name_book(temp.path());
    let metadata = fs::metadata(&path).unwrap();
    let plan = ArchiveDeletionPlan {
        archive_path: path,
        archive_size: metadata.len(),
        archive_modified_date: metadata.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(),
        total_entries: 2,
        remaining_entries: 1,
        freed_bytes: 0,
        members: Vec::new(),
        format: crate::tools::images_with_qr::archive::ArchiveFormat::Zip,
        converted_path: None,
        estimated_write_bytes: metadata.len(),
    };
    let rewritten = temp.path().join("rewritten.cbz");

    let error = write_rewritten_archive(&plan, &rewritten).unwrap_err();

    assert!(error.contains("duplicate"), "{error}");
    assert!(!rewritten.exists());
}

fn write_rar(path: &std::path::Path, entries: &[(&str, &[u8])]) {
    let mut builder = rars::Builder::new(rars::ArchiveVersion::Rar50);
    for (name, data) in entries {
        builder.add_bytes(name.as_bytes().to_vec(), data.to_vec(), None, None).unwrap();
    }
    builder.write_to_path(path, None).unwrap();
}

fn write_7z(path: &std::path::Path, entries: &[(&str, &[u8])]) {
    let mut writer = sevenz_rust2::ArchiveWriter::create(path).unwrap();
    for (name, data) in entries {
        writer
            .push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(std::io::Cursor::new(data.to_vec())))
            .unwrap();
    }
    writer.finish().unwrap();
}

fn convert_archive(path: &std::path::Path, selected_name: &str) -> (PathBuf, Vec<ArchiveDeletionOutcome>) {
    let metadata = fs::metadata(path).unwrap();
    let modified = metadata.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let scan = crate::tools::images_with_qr::archive::list_image_members(path, metadata.len(), modified);
    assert!(scan.warnings.is_empty(), "{:?}", scan.warnings);
    let selected = scan.members.iter().find(|member| member.name == selected_name).unwrap().clone();
    let plans = plan_removals(&[selected]).unwrap();
    let target = plans[0].converted_path.clone().expect("non ZIP archives are converted");
    let outcomes = execute_removals_with(&plans, &Arc::new(AtomicBool::new(false)), None, &remove_file, &swap_archives);
    (target, outcomes)
}

#[test]
fn a_rar_archive_is_converted_to_zip_and_the_source_is_removed() {
    let temp = TempDir::new().unwrap();
    let source = temp.path().join("book.cbr");
    write_rar(&source, &[("001.png", b"one"), ("002.png", b"two"), ("ComicInfo.xml", b"<xml/>")]);

    let (target, outcomes) = convert_archive(&source, "002.png");

    assert_eq!(target, temp.path().join("book.cbz"));
    assert!(matches!(&outcomes[0], ArchiveDeletionOutcome::Removed { backup_left: None, .. }), "{outcomes:?}");
    assert!(!source.exists());
    let (names, payloads, _comment) = read_entries(&target);
    assert_eq!(names, vec!["001.png", "ComicInfo.xml"]);
    assert_eq!(payloads, vec![b"one".to_vec(), b"<xml/>".to_vec()]);
}

#[test]
fn a_7z_archive_is_converted_to_zip_and_the_source_is_removed() {
    let temp = TempDir::new().unwrap();
    let source = temp.path().join("book.cb7");
    write_7z(&source, &[("001.png", b"one"), ("002.png", b"two"), ("ComicInfo.xml", b"<xml/>")]);

    let (target, outcomes) = convert_archive(&source, "002.png");

    assert_eq!(target, temp.path().join("book.cbz"));
    assert!(matches!(&outcomes[0], ArchiveDeletionOutcome::Removed { backup_left: None, .. }), "{outcomes:?}");
    assert!(!source.exists());
    let (names, payloads, _comment) = read_entries(&target);
    assert_eq!(names, vec!["001.png", "ComicInfo.xml"]);
    assert_eq!(payloads, vec![b"one".to_vec(), b"<xml/>".to_vec()]);
}

#[test]
fn a_conversion_target_that_already_exists_is_refused() {
    let temp = TempDir::new().unwrap();
    let source = temp.path().join("book.cbr");
    write_rar(&source, &[("001.png", b"one")]);
    fs::write(temp.path().join("book.cbz"), b"already here").unwrap();

    let metadata = fs::metadata(&source).unwrap();
    let modified = metadata.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let scan = crate::tools::images_with_qr::archive::list_image_members(&source, metadata.len(), modified);
    let error = plan_removals(&[scan.members[0].clone()]).unwrap_err();

    assert!(error.contains("already exists"), "{error}");
}

#[test]
fn a_plan_estimates_the_bytes_it_will_write() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let archive_size = fs::metadata(&path).unwrap().len();
    let selected = image_members(&path).into_iter().find(|member| member.name == "002.png").unwrap();

    let plans = plan_removals_with(&[selected], &|_| Ok(u64::MAX)).unwrap();

    assert!(plans[0].estimated_write_bytes > 0);
    assert!(plans[0].estimated_write_bytes < archive_size, "{}", plans[0].estimated_write_bytes);

    let whole_path = temp.path().join("whole.cbz");
    write_zip(&whole_path, &[("001.png", b"one"), ("002.png", b"two")], b"");
    let whole = plan_removals_with(&image_members(&whole_path), &|_| Ok(u64::MAX)).unwrap();
    assert!(whole[0].removes_whole_archive());
    assert_eq!(whole[0].estimated_write_bytes, 0);
}

#[test]
fn a_conversion_plan_estimates_the_uncompressed_output() {
    let temp = TempDir::new().unwrap();
    let source = temp.path().join("book.cbr");
    write_rar(&source, &[("001.png", b"one"), ("002.png", b"two"), ("ComicInfo.xml", b"<xml/>")]);
    let metadata = fs::metadata(&source).unwrap();
    let modified = metadata.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let scan = crate::tools::images_with_qr::archive::list_image_members(&source, metadata.len(), modified);
    let selected = scan.members.iter().find(|member| member.name == "002.png").unwrap().clone();

    let plans = plan_removals_with(&[selected], &|_| Ok(u64::MAX)).unwrap();

    assert!(plans[0].estimated_write_bytes >= 4096 + b"one".len() as u64 + b"<xml/>".len() as u64);
}

#[test]
fn a_plan_that_does_not_fit_in_free_space_is_refused() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let selected = image_members(&path).into_iter().find(|member| member.name == "002.png").unwrap();
    let expected = plan_removals_with(std::slice::from_ref(&selected), &|_| Ok(u64::MAX)).unwrap()[0].estimated_write_bytes;

    let error = plan_removals_with(std::slice::from_ref(&selected), &|_| Ok(expected.saturating_sub(1))).unwrap_err();
    assert!(error.contains("free space"), "{error}");
    assert!(error.contains("available"), "{error}");

    let plans = plan_removals_with(&[image_members(&path)[0].clone()], &|_| Ok(u64::MAX)).unwrap();
    assert_eq!(plans.len(), 1);
    assert!(archive_temp_files(temp.path()).is_empty());
}

#[test]
fn free_space_is_summed_for_every_plan_on_the_same_volume() {
    let temp = TempDir::new().unwrap();
    let first = temp.path().join("first.cbz");
    let second = temp.path().join("second.cbz");
    write_zip(&first, &[("001.png", b"one"), ("002.png", b"two")], b"");
    write_zip(&second, &[("001.png", b"three"), ("002.png", b"four")], b"");
    let members: Vec<ArchiveMember> = image_members(&first)
        .into_iter()
        .chain(image_members(&second))
        .filter(|member| member.name == "002.png")
        .collect();
    let expected: u64 = plan_removals_with(&members, &|_| Ok(u64::MAX)).unwrap().iter().map(|plan| plan.estimated_write_bytes).sum();

    let error = plan_removals_with(&members, &|_| Ok(expected - 1)).unwrap_err();
    assert!(error.contains("free space"), "{error}");
    let plans = plan_removals_with(&members, &|_| Ok(expected)).unwrap();
    assert_eq!(plans.len(), 2);
}

#[test]
fn a_failed_free_space_query_refuses_the_plan() {
    let temp = TempDir::new().unwrap();
    let path = book(temp.path());
    let selected = image_members(&path)[0].clone();

    let error = plan_removals_with(&[selected], &|_| Err("query failed".to_string())).unwrap_err();

    assert!(error.contains("query failed"), "{error}");
}
