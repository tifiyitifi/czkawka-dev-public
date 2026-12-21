use slint::{ModelRc, SharedString, VecModel};

use super::*;
use crate::common::{MAX_INT_DATA_IMAGES_WITH_QR, MAX_STR_DATA_IMAGES_WITH_QR, split_u64_into_i32s};

fn archive_row() -> SingleMainListModel {
    let mut ints = vec![0; MAX_INT_DATA_IMAGES_WITH_QR];
    let uncompressed = split_u64_into_i32s(5 * 1024 * 1024 * 1024);
    let archive_size = split_u64_into_i32s(7 * 1024 * 1024 * 1024);
    let modified = split_u64_into_i32s(1_700_000_000);
    ints[IntDataImagesWithQr::ArchiveMember as usize] = 1;
    ints[IntDataImagesWithQr::ArchiveIndex as usize] = 42;
    ints[IntDataImagesWithQr::ArchiveCrc32 as usize] = -1;
    ints[IntDataImagesWithQr::ArchiveUncompressedSizePart1 as usize] = uncompressed.0;
    ints[IntDataImagesWithQr::ArchiveUncompressedSizePart2 as usize] = uncompressed.1;
    ints[IntDataImagesWithQr::ArchiveFileSizePart1 as usize] = archive_size.0;
    ints[IntDataImagesWithQr::ArchiveFileSizePart2 as usize] = archive_size.1;
    ints[IntDataImagesWithQr::ArchiveFileModifiedPart1 as usize] = modified.0;
    ints[IntDataImagesWithQr::ArchiveFileModifiedPart2 as usize] = modified.1;

    let mut strings = vec![SharedString::default(); MAX_STR_DATA_IMAGES_WITH_QR];
    strings[StrDataImagesWithQr::Path as usize] = "C:/tmp/books/one.cbz".into();
    strings[StrDataImagesWithQr::Name as usize] = "pages/001.png".into();

    SingleMainListModel {
        checked: true,
        filled_header_row: false,
        header_row: false,
        focused_row: false,
        val_int: ModelRc::new(VecModel::from(ints)),
        val_str: ModelRc::new(VecModel::from(strings)),
    }
}

#[test]
fn a_row_rebuilds_the_exact_archive_member_identity() {
    let member = archive_member_from_row(&archive_row()).expect("an archive row must rebuild a member");
    assert_eq!(member.archive_path, PathBuf::from("C:/tmp/books/one.cbz"));
    assert_eq!(member.name, "pages/001.png");
    assert_eq!(member.index, 42);
    assert_eq!(member.crc32, u32::MAX);
    assert_eq!(member.uncompressed_size, 5 * 1024 * 1024 * 1024);
    assert_eq!(member.archive_size, 7 * 1024 * 1024 * 1024);
    assert_eq!(member.archive_modified_date, 1_700_000_000);
}

#[test]
fn a_loose_image_row_has_no_archive_member() {
    let mut row = archive_row();
    let mut ints: Vec<i32> = row.val_int.iter().collect();
    ints[IntDataImagesWithQr::ArchiveMember as usize] = 0;
    row.val_int = ModelRc::new(VecModel::from(ints));
    assert!(archive_member_from_row(&row).is_none());
}

#[test]
fn the_dry_run_lists_every_archive_and_the_totals() {
    let plan = ArchiveDeletionPlan {
        archive_path: PathBuf::from("C:/tmp/books/one.cbz"),
        archive_size: 100,
        archive_modified_date: 1,
        total_entries: 5,
        remaining_entries: 4,
        freed_bytes: 1024,
        members: vec![],
        format: czkawka_core::tools::images_with_qr::archive::ArchiveFormat::Zip,
        converted_path: None,
        estimated_write_bytes: 100,
    };
    let text = plan_confirmation(&[plan]);
    assert!(text.contains("one.cbz"), "{text}");
    assert!(text.contains("1 KiB"), "{text}");
    assert!(text.contains('4'), "{text}");
    assert!(text.contains("new archive"), "{text}");
    assert!(text.contains("free space"), "{text}");
    assert!(text.contains("recycle bin"), "{text}");
    assert!(text.contains("written only once"), "{text}");
}

#[test]
fn a_whole_archive_popup_explains_that_nothing_is_rewritten() {
    let plan = ArchiveDeletionPlan {
        archive_path: PathBuf::from("C:/tmp/books/one.cbz"),
        archive_size: 100,
        archive_modified_date: 1,
        total_entries: 2,
        remaining_entries: 0,
        freed_bytes: 1024,
        members: vec![],
        format: czkawka_core::tools::images_with_qr::archive::ArchiveFormat::Zip,
        converted_path: None,
        estimated_write_bytes: 0,
    };
    let text = plan_confirmation(&[plan]);
    assert!(text.contains("nothing is rewritten"), "{text}");
}

#[test]
fn the_dry_run_names_the_conversion_target() {
    let plan = ArchiveDeletionPlan {
        archive_path: PathBuf::from("C:/tmp/books/one.cbr"),
        archive_size: 100,
        archive_modified_date: 1,
        total_entries: 5,
        remaining_entries: 4,
        freed_bytes: 1024,
        members: vec![],
        format: czkawka_core::tools::images_with_qr::archive::ArchiveFormat::Rar,
        converted_path: Some(PathBuf::from("C:/tmp/books/one.cbz")),
        estimated_write_bytes: 100,
    };
    let text = plan_confirmation(&[plan]);
    assert!(text.contains("one.cbz"), "{text}");
    assert!(text.contains("converting to"), "{text}");
}

#[test]
fn a_successful_removal_is_reported_as_a_change() {
    let outcome = ArchiveDeletionOutcome::Removed {
        archive: PathBuf::from("C:/tmp/books/one.cbz"),
        members: 2,
        freed_bytes: 1024,
        backup_left: None,
    };
    let (summary, details, changed) = summarize_outcomes(&[outcome]);
    assert!(changed);
    assert!(summary.contains('2'), "{summary}");
    assert!(details.contains("one.cbz"), "{details}");
}

#[test]
fn a_whole_archive_reports_its_members_and_freed_size() {
    let outcome = ArchiveDeletionOutcome::TrashedWholeArchive {
        archive: PathBuf::from("C:/tmp/books/one.cbz"),
        members: 3,
        freed_bytes: 2048,
    };
    let (summary, details, changed) = summarize_outcomes(&[outcome]);
    assert!(changed);
    assert!(summary.contains('3'), "{summary}");
    assert!(summary.contains("2 KiB"), "{summary}");
    assert!(details.contains("one.cbz"), "{details}");
}

#[test]
fn a_skipped_archive_is_not_a_change() {
    let outcome = ArchiveDeletionOutcome::Skipped {
        archive: PathBuf::from("C:/tmp/books/one.cbz"),
        reason: "changed after the scan".into(),
    };
    let (_summary, details, changed) = summarize_outcomes(&[outcome]);
    assert!(!changed);
    assert!(details.contains("changed after the scan"), "{details}");
}

#[test]
fn a_refresh_carries_the_focus_and_the_checkbox_by_identity() {
    let mut old_row = archive_row();
    old_row.focused_row = true;
    let mut new_row = archive_row();
    new_row.checked = false;
    new_row.focused_row = false;

    rows_diff::carry_row_flags(GridTool::ImagesWithQr, &[old_row], std::slice::from_mut(&mut new_row));

    assert!(new_row.checked);
    assert!(new_row.focused_row);
}

#[test]
fn a_converted_archive_refreshes_from_its_new_path() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("one.cbr");
    let target = temp.path().join("one.cbz");
    std::fs::write(&target, b"converted").unwrap();
    let plan = ArchiveDeletionPlan {
        archive_path: source.clone(),
        archive_size: 10,
        archive_modified_date: 1,
        total_entries: 3,
        remaining_entries: 2,
        freed_bytes: 0,
        members: vec![],
        format: czkawka_core::tools::images_with_qr::archive::ArchiveFormat::Rar,
        converted_path: Some(target.clone()),
        estimated_write_bytes: 10,
    };
    let outcome = ArchiveDeletionOutcome::Removed {
        archive: source.clone(),
        members: 1,
        freed_bytes: 0,
        backup_left: None,
    };

    let (refreshes, unrefreshable) = refreshes_from_outcomes(&[plan], &[outcome]);

    assert!(!unrefreshable);
    assert_eq!(refreshes.len(), 1);
    assert_eq!(refreshes[0].archive_path, source);
    assert_eq!(refreshes[0].new_archive_path, target);
    assert_eq!(refreshes[0].new_archive_size, b"converted".len() as u64);
}
