use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use image::{GrayImage, ImageFormat, Luma, imageops};
use image_hasher::{FilterType, HashAlg};
use qrcode::QrCode;
use tempfile::TempDir;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::grouping::group_entries;
use super::*;
use crate::common::tool_data::{CommonData, DeleteMethod};
use crate::common::traits::Search;
use crate::tools::similar_images::{GeometricInvariance, SimilarImagesParameters};

fn params(max_difference: u32) -> SimilarImagesParameters {
    SimilarImagesParameters::new(max_difference, 16, HashAlg::Mean, FilterType::Lanczos3, false, false, GeometricInvariance::Off)
}

fn entry(path: &str, payloads: &[&str], hash: u8, size: u64) -> ImagesWithQrEntry {
    let mut hash_bytes = vec![0; 16];
    hash_bytes[0] = hash;
    ImagesWithQrEntry {
        path: PathBuf::from(path),
        size,
        width: 100,
        height: 100,
        modified_date: 0,
        payloads: payloads.iter().map(|payload| (*payload).to_string()).collect(),
        hashes: vec![hash_bytes],
        difference: 0,
        archive: None,
        preview_path: None,
    }
}

fn groups(entries: Vec<ImagesWithQrEntry>) -> Vec<QrImageGroup> {
    groups_with(entries, QrGroupingOptions::default())
}

fn hashing_options() -> QrGroupingOptions {
    QrGroupingOptions {
        mode: QrGroupingMode::VisualHash,
        compute_hashes: true,
        compare_within_archive: false,
        compare_across_archives: false,
    }
}

fn path_options() -> QrGroupingOptions {
    QrGroupingOptions {
        mode: QrGroupingMode::Path,
        compute_hashes: false,
        compare_within_archive: false,
        compare_across_archives: false,
    }
}

fn groups_with(entries: Vec<ImagesWithQrEntry>, options: QrGroupingOptions) -> Vec<QrImageGroup> {
    let entries = entries
        .into_iter()
        .map(|entry| (entry.path.to_string_lossy().to_string(), entry))
        .collect::<BTreeMap<_, _>>();
    group_entries(entries, &params(2), options)
}

#[test]
fn a_qr_image_without_a_similar_peer_is_its_own_group() {
    let result = groups(vec![entry("a.png", &["https://example.test/a"], 0b0000_0000, 10)]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 1);
}

#[test]
fn payload_sets_are_order_independent() {
    let result = groups(vec![
        entry("a.png", &["https://example.test/a", "https://example.test/b"], 0, 10),
        entry("b.png", &["https://example.test/b", "https://example.test/a"], 1, 20),
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
}

#[test]
fn images_with_the_same_qr_content_and_similar_hashes_are_grouped() {
    let result = groups_with(
        vec![
            entry("a.png", &["https://example.test/a"], 0b0000_0000, 10),
            entry("b.png", &["https://example.test/a"], 0b0000_0001, 20),
        ],
        hashing_options(),
    );
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
    assert_eq!(result[0].payloads, vec!["https://example.test/a"]);
    assert!(result[0].compared);
}

#[test]
fn images_with_different_qr_content_are_never_grouped() {
    let result = groups(vec![
        entry("a.png", &["https://example.test/a"], 0b0000_0000, 10),
        entry("b.png", &["https://example.test/b"], 0b0000_0000, 20),
    ]);
    assert_eq!(result.len(), 2);
    assert!(result.iter().all(|group| group.files.len() == 1));
}

#[test]
fn images_with_the_same_qr_content_but_dissimilar_hashes_are_split() {
    let result = groups_with(
        vec![
            entry("a.png", &["https://example.test/a"], 0b0000_0000, 10),
            entry("b.png", &["https://example.test/a"], 0b1111_1111, 20),
        ],
        hashing_options(),
    );
    assert_eq!(result.len(), 2);
    assert!(result.iter().all(|group| group.files.len() == 1));
}

#[test]
fn content_mode_ignores_dissimilar_hashes_and_skips_clustering() {
    let result = groups_with(
        vec![
            entry("a.png", &["https://example.test/a"], 0b0000_0000, 10),
            entry("b.png", &["https://example.test/a"], 0b1111_1111, 20),
        ],
        QrGroupingOptions {
            mode: QrGroupingMode::Content,
            compute_hashes: false,
            compare_within_archive: false,
            compare_across_archives: false,
        },
    );
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
    assert!(!result[0].compared);
    assert!(result[0].files.iter().all(|entry| entry.difference == 0));
}

#[test]
fn a_single_qr_image_is_kept_as_its_own_group() {
    let temp = TempDir::new().unwrap();
    write_qr(&temp.path().join("single.png"), "https://example.test/single", false);

    let groups = scan(temp.path());

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].files.len(), 1);
    assert_eq!(groups[0].payloads, vec!["https://example.test/single"]);
}

#[test]
fn an_inverted_qr_image_is_detected() {
    let temp = TempDir::new().unwrap();
    write_qr(&temp.path().join("inverted.png"), "https://example.test/inverted", true);

    let groups = scan(temp.path());

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].files.len(), 1);
}

#[test]
fn default_scan_skips_hashes_and_groups_by_qr_content() {
    let temp = TempDir::new().unwrap();
    write_qr(&temp.path().join("a.png"), "https://example.test/shared", false);
    write_qr(&temp.path().join("b.png"), "https://example.test/shared", false);

    let groups = scan(temp.path());

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].files.len(), 2);
    assert!(!groups[0].compared);
    assert!(groups[0].files.iter().all(|entry| entry.hashes.is_empty()));
}

#[test]
fn images_with_the_same_qr_content_are_grouped_by_hash() {
    let temp = TempDir::new().unwrap();
    write_qr(&temp.path().join("a.png"), "https://example.test/shared", false);
    write_qr(&temp.path().join("b.png"), "https://example.test/shared", false);

    let groups = scan_with(temp.path(), hashing_options());

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].files.len(), 2);
    assert!(groups[0].compared);
    assert!(groups[0].files.iter().all(|entry| !entry.hashes.is_empty()));
}

#[test]
fn visual_hash_mode_computes_hashes_and_splits_dissimilar_loose_images() {
    let temp = TempDir::new().unwrap();
    write_qr(&temp.path().join("a.png"), "https://example.test/shared", false);
    write_qr(&temp.path().join("b.png"), "https://example.test/shared", true);

    let groups = scan_with(temp.path(), hashing_options());

    assert_eq!(groups.len(), 2);
    assert!(groups.iter().all(|group| group.compared && group.files.len() == 1));
    assert!(groups.iter().flat_map(|group| group.files.iter()).all(|entry| !entry.hashes.is_empty()));
}

#[test]
fn path_mode_groups_loose_images_by_parent_directory() {
    let temp = TempDir::new().unwrap();
    let first = temp.path().join("first");
    let second = temp.path().join("second");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    write_qr(&first.join("a.png"), "https://example.test/a", false);
    write_qr(&first.join("b.png"), "https://example.test/b", false);
    write_qr(&second.join("c.png"), "https://example.test/a", false);

    let groups = scan_with(temp.path(), path_options());

    assert_eq!(groups.len(), 2);
    let by_scope: BTreeMap<_, _> = groups
        .iter()
        .map(|group| {
            let name = group
                .scope_path
                .as_deref()
                .and_then(Path::file_name)
                .map(|name| name.to_string_lossy().to_ascii_lowercase());
            (name, group.files.len())
        })
        .collect();
    assert_eq!(by_scope.get(&Some("first".to_string())), Some(&2));
    assert_eq!(by_scope.get(&Some("second".to_string())), Some(&1));
    assert!(groups.iter().all(|group| !group.compared && group.files.iter().all(|entry| entry.hashes.is_empty())));
}

#[test]
fn images_with_different_qr_content_remain_separate_groups() {
    let temp = TempDir::new().unwrap();
    write_qr(&temp.path().join("a.png"), "https://example.test/a", false);
    write_qr(&temp.path().join("b.png"), "https://example.test/b", false);

    let groups = scan(temp.path());

    assert_eq!(groups.len(), 2);
    assert!(groups.iter().all(|group| group.files.len() == 1));
}

#[test]
fn a_broken_image_is_reported_without_aborting_the_scan() {
    let temp = TempDir::new().unwrap();
    std::fs::write(temp.path().join("broken.png"), b"not an image").unwrap();
    write_qr(&temp.path().join("valid.png"), "https://example.test/valid", false);

    let mut tool = new_tool();
    tool.set_included_paths(vec![temp.path().to_path_buf()]);
    tool.search(&Arc::new(AtomicBool::new(false)), None);

    assert_eq!(tool.get_groups().len(), 1);
    assert!(tool.get_text_messages().errors.iter().any(|error| error.contains("broken.png")));
}

#[test]
fn a_decoder_panic_is_reported_without_aborting_the_scan() {
    let temp = TempDir::new().unwrap();
    write_panicking_qr_image(&temp.path().join("pathological.png"));
    write_qr(&temp.path().join("valid.png"), "https://example.test/valid", false);

    let mut tool = new_tool();
    tool.set_included_paths(vec![temp.path().to_path_buf()]);
    tool.search(&Arc::new(AtomicBool::new(false)), None);

    assert_eq!(tool.get_groups().len(), 1);
    assert_eq!(tool.get_groups()[0].files.len(), 1);
    assert!(tool.get_text_messages().errors.iter().any(|error| error.contains("pathological.png")));
}

#[test]
fn a_qr_image_inside_a_zip_is_found_with_its_member_identity() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cbz");
    write_qr_archive(&archive_path, "pages/001.png", "https://example.test/zip");

    let groups = scan_archives(temp.path());

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].files.len(), 1);
    let entry = &groups[0].files[0];
    assert_eq!(entry.path.to_string_lossy().to_lowercase(), archive_path.to_string_lossy().to_lowercase());
    let member = entry.archive.as_ref().expect("archive member identity");
    assert_eq!(member.name, "pages/001.png");
    assert_eq!(member.archive_path.to_string_lossy().to_lowercase(), archive_path.to_string_lossy().to_lowercase());
}

#[test]
fn an_archive_scan_recovers_a_removal_left_at_a_backup() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cbz");
    write_qr_archive(&archive_path, "pages/001.png", "https://example.test/recovered");
    // A crash between the two swap renames leaves only the backup plus the journal.
    let backup = temp.path().join("book.cbz.czkold-1-0");
    std::fs::rename(&archive_path, &backup).unwrap();
    let journal = temp.path().join("book.cbz.czkjournal.json");
    std::fs::write(
        &journal,
        serde_json::json!({
            "version": 1,
            "state": "Swapped",
            "original": archive_path,
            "temp": temp.path().join("book.cbz.czknew-1-0"),
            "backup": backup,
        })
        .to_string(),
    )
    .unwrap();

    let groups = scan_archives(temp.path());

    assert!(archive_path.exists(), "the backup is restored to the original path");
    assert!(!journal.exists(), "the journal is removed after recovery");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].payloads, vec!["https://example.test/recovered"]);
}

#[test]
fn a_broken_archive_is_reported_without_aborting_the_scan() {
    let temp = TempDir::new().unwrap();
    std::fs::write(temp.path().join("broken.cbz"), b"not a zip").unwrap();
    write_qr_archive(&temp.path().join("valid.cbz"), "001.png", "https://example.test/valid");

    let mut tool = new_tool();
    tool.set_scan_archives(true);
    tool.set_included_paths(vec![temp.path().to_path_buf()]);
    tool.search(&Arc::new(AtomicBool::new(false)), None);

    assert_eq!(tool.get_groups().len(), 1);
    assert!(tool.get_text_messages().warnings.iter().any(|warning| warning.contains("broken.cbz")));
}

#[test]
fn archive_members_are_never_deleted_by_the_scan() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cbz");
    write_qr_archive(&archive_path, "001.png", "https://example.test/zip");

    let mut tool = new_tool();
    tool.set_scan_archives(true);
    tool.set_delete_method(DeleteMethod::Delete);
    tool.set_included_paths(vec![temp.path().to_path_buf()]);
    tool.search(&Arc::new(AtomicBool::new(false)), None);

    assert!(!tool.get_groups().is_empty());
    assert!(archive_path.exists());
}

#[test]
fn archive_mode_ignores_loose_images() {
    let temp = TempDir::new().unwrap();
    write_qr(&temp.path().join("loose.png"), "https://example.test/loose", false);
    write_qr_archive(&temp.path().join("book.cbz"), "pages/001.png", "https://example.test/zip");

    let groups = scan_archives(temp.path());

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].payloads, vec!["https://example.test/zip"]);
}

#[test]
fn a_stopped_archive_scan_reports_no_groups() {
    let temp = TempDir::new().unwrap();
    write_qr_archive(&temp.path().join("book.cbz"), "001.png", "https://example.test/zip");

    let mut tool = new_tool();
    tool.set_scan_archives(true);
    tool.set_included_paths(vec![temp.path().to_path_buf()]);
    tool.search(&Arc::new(AtomicBool::new(true)), None);

    assert!(tool.get_stopped_search());
    assert!(tool.get_groups().is_empty());
}

#[test]
fn path_mode_groups_each_archive_as_one_group() {
    let temp = TempDir::new().unwrap();
    write_qr_archive_pages(&temp.path().join("second.cbz"), &[("pages/001.png", "https://example.test/shared", false)]);
    write_qr_archive_pages(
        &temp.path().join("first.cbz"),
        &[("pages/001.png", "https://example.test/a", false), ("pages/002.png", "https://example.test/b", false)],
    );

    let groups = scan_archives(temp.path());

    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].archive_path().and_then(|path| path.file_name()), Some(std::ffi::OsStr::new("first.cbz")));
    assert_eq!(groups[0].scope_path.as_deref().and_then(Path::file_name), Some(std::ffi::OsStr::new("first.cbz")));
    assert_eq!(groups[0].files.len(), 2);
    assert_eq!(groups[0].payload_set_count(), 2);
    assert!(!groups[0].compared);
    assert!(groups[0].files.iter().all(|entry| entry.difference == 0));
    assert_eq!(groups[1].archive_path().and_then(|path| path.file_name()), Some(std::ffi::OsStr::new("second.cbz")));
    assert_eq!(groups[1].files.len(), 1);
}

#[test]
fn archive_hash_mode_without_comparison_falls_back_to_content_without_hashing() {
    let temp = TempDir::new().unwrap();
    let pages = [("pages/001.png", "https://example.test/shared", false)];
    write_qr_archive_pages(&temp.path().join("a.cbz"), &pages);
    write_qr_archive_pages(&temp.path().join("b.cbz"), &pages);

    let groups = scan_archives_with(temp.path(), hashing_options());

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].files.len(), 2);
    assert!(!groups[0].compared);
    assert_eq!(groups[0].scope_path, None);
    assert!(groups[0].files.iter().all(|entry| entry.hashes.is_empty()));
}

#[test]
fn without_comparison_pages_keep_the_archive_group_and_page_order() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cbz");
    write_qr_archive_pages(
        &archive_path,
        &[("pages/10.png", "https://example.test/shared", false), ("pages/2.png", "https://example.test/shared", true)],
    );

    let groups = scan_archives(temp.path());

    assert_eq!(groups.len(), 1);
    assert!(!groups[0].compared);
    assert_eq!(groups[0].payload_set_count(), 1);
    assert!(groups[0].files.iter().all(|entry| entry.difference == 0));
    let names: Vec<_> = groups[0].files.iter().map(|entry| entry.archive.as_ref().expect("archive member").name.as_str()).collect();
    assert_eq!(names, ["pages/2.png", "pages/10.png"]);
}

#[test]
fn comparing_pages_inside_an_archive_splits_its_group() {
    let temp = TempDir::new().unwrap();
    write_qr_archive_pages(
        &temp.path().join("book.cbz"),
        &[
            ("pages/001.png", "https://example.test/shared", false),
            ("pages/002.png", "https://example.test/shared", true),
        ],
    );

    let groups = scan_archives_with(
        temp.path(),
        QrGroupingOptions {
            mode: QrGroupingMode::VisualHash,
            compute_hashes: true,
            compare_within_archive: true,
            compare_across_archives: false,
        },
    );

    assert_eq!(groups.len(), 2);
    assert!(groups.iter().all(|group| group.archive_path().is_some_and(|path| path.ends_with("book.cbz"))));
    assert!(groups.iter().all(|group| group.compared));
    let names: BTreeMap<_, _> = groups
        .iter()
        .flat_map(|group| group.files.iter())
        .map(|entry| (entry.archive.as_ref().expect("archive member").name.clone(), entry.difference))
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains_key("pages/001.png"));
    assert!(names.contains_key("pages/002.png"));
}

#[test]
fn comparing_pages_across_archives_merges_archives_without_path_grouping() {
    let temp = TempDir::new().unwrap();
    let pages = [("pages/001.png", "https://example.test/shared", false)];
    write_qr_archive_pages(&temp.path().join("a.cbz"), &pages);
    write_qr_archive_pages(&temp.path().join("b.cbz"), &pages);

    let path_grouped = scan_archives_with(temp.path(), path_options());
    assert_eq!(path_grouped.len(), 2, "path grouping keeps each archive separate");

    let within_only = scan_archives_with(
        temp.path(),
        QrGroupingOptions {
            mode: QrGroupingMode::VisualHash,
            compute_hashes: true,
            compare_within_archive: true,
            compare_across_archives: false,
        },
    );
    assert_eq!(within_only.len(), 2);
    assert!(within_only.iter().all(|group| group.files.len() == 1));

    let across = scan_archives_with(
        temp.path(),
        QrGroupingOptions {
            mode: QrGroupingMode::VisualHash,
            compute_hashes: true,
            compare_within_archive: false,
            compare_across_archives: true,
        },
    );
    assert_eq!(across.len(), 1);
    assert_eq!(across[0].files.len(), 2);
    assert_eq!(across[0].scope_path, None);
    assert!(across[0].compared);
    assert!(across[0].files.iter().all(|entry| !entry.hashes.is_empty()));
}

#[test]
fn turning_off_hash_grouping_restores_payload_groups() {
    let result = groups_with(
        vec![
            archive_qr_entry("a.cbz", 0, "001.png", "https://example.test/a", 0, 10),
            archive_qr_entry("b.cbz", 0, "001.png", "https://example.test/a", 0b1111_1111, 20),
        ],
        QrGroupingOptions {
            mode: QrGroupingMode::Content,
            compute_hashes: false,
            compare_within_archive: false,
            compare_across_archives: false,
        },
    );

    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
    assert!(!result[0].compared);
    assert_eq!(result[0].scope_path, None);
    assert!(result[0].files.iter().all(|entry| entry.difference == 0));
}

#[test]
fn archive_groups_are_sorted_by_archive_path() {
    let result = groups_with(
        vec![
            archive_qr_entry("z.cbz", 0, "001.png", "https://example.test/a", 0, 10),
            archive_qr_entry("a.cbz", 0, "001.png", "https://example.test/a", 0, 20),
        ],
        path_options(),
    );

    assert_eq!(result.len(), 2);
    assert_eq!(result[0].archive_path(), Some(Path::new("a.cbz")));
    assert_eq!(result[1].archive_path(), Some(Path::new("z.cbz")));
}

#[test]
fn saved_results_default_the_new_grouping_options() {
    let saved: SavedResults = serde_json::from_str(
        r#"{"groups":[],"information":{"initial_found_files":0,"number_of_qr_images":0,"number_of_groups":0,"scanning_time":{"secs":0,"nanos":0}},"scan_archives":true}"#,
    )
    .unwrap();

    assert_eq!(saved.grouping, QrGroupingOptions::default());
    assert_eq!(saved.grouping.mode, QrGroupingMode::VisualHash);
    assert!(!saved.grouping.compute_hashes);
    assert!(!saved.grouping.compare_within_archive);
    assert!(!saved.grouping.compare_across_archives);
}

#[test]
fn legacy_grouping_keys_load_without_hashing() {
    let saved: SavedResults = serde_json::from_str(
        r#"{"groups":[],"information":{"initial_found_files":0,"number_of_qr_images":0,"number_of_groups":0,"scanning_time":{"secs":0,"nanos":0}},"scan_archives":true,"grouping":{"group_by_archive":true,"compare_within_archive":false,"compare_across_archives":false}}"#,
    )
    .unwrap();

    assert_eq!(saved.grouping.mode, QrGroupingMode::VisualHash);
    assert!(!saved.grouping.compute_hashes);
}

#[test]
fn cache_file_names_separate_hash_modes() {
    let without_hashes = super::core::get_images_with_qr_cache_file(&params(2), false);
    let with_hashes = super::core::get_images_with_qr_cache_file(&params(2), true);
    assert_ne!(without_hashes, with_hashes);
    assert_ne!(
        super::archive_cache::archive_cache_file_name(&params(2), false),
        super::archive_cache::archive_cache_file_name(&params(2), true)
    );
}

fn scan_archives(path: &Path) -> Vec<QrImageGroup> {
    scan_archives_with(path, path_options())
}

fn scan_archives_with(path: &Path, options: QrGroupingOptions) -> Vec<QrImageGroup> {
    let mut tool = new_tool();
    tool.set_scan_archives(true);
    tool.set_grouping_options(options);
    tool.set_included_paths(vec![path.to_path_buf()]);
    tool.search(&Arc::new(AtomicBool::new(false)), None);
    tool.get_groups().clone()
}

fn scan(path: &Path) -> Vec<QrImageGroup> {
    scan_with(path, QrGroupingOptions::default())
}

fn scan_with(path: &Path, options: QrGroupingOptions) -> Vec<QrImageGroup> {
    let mut tool = new_tool();
    tool.set_grouping_options(options);
    tool.set_included_paths(vec![path.to_path_buf()]);
    tool.search(&Arc::new(AtomicBool::new(false)), None);
    tool.get_groups().clone()
}

fn new_tool() -> ImagesWithQr {
    let mut tool = ImagesWithQr::new(params(10));
    tool.set_recursive_search(true);
    tool.set_use_cache(false);
    tool.set_hide_hard_links(true);
    tool
}

fn write_panicking_qr_image(path: &Path) {
    // rqrr 0.11 panics in detect_grids on this 43x43 noise pattern (rqrr#59).
    const FUZZ_INPUT: [u8; 54] = [
        0x2a, 0x2a, 0x2a, 0x2a, 0x2a, 0x2a, 0xd8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00,
        0x36, 0xff, 0x01, 0x06, 0xff, 0x2b, 0xeb, 0x00, 0x00, 0x00, 0xbb, 0x14, 0xa4, 0x78, 0x00, 0x00, 0x66, 0x33, 0x3b, 0x14, 0x00, 0x00, 0x3b, 0x14, 0x00, 0x00,
    ];
    let width = 1 + usize::from(FUZZ_INPUT[0]) % 48;
    let height = 1 + usize::from(FUZZ_INPUT[1]) % 48;
    let pixels: Vec<u8> = FUZZ_INPUT[2..].iter().copied().cycle().take(width * height).collect();
    let image = GrayImage::from_raw(width as u32, height as u32, pixels).unwrap();
    image::DynamicImage::ImageLuma8(image).save(path).unwrap();
}

fn write_qr(path: &Path, payload: &str, inverted: bool) {
    let code = QrCode::new(payload.as_bytes()).unwrap();
    let mut image = code.render::<Luma<u8>>().min_dimensions(320, 320).build();
    if inverted {
        imageops::invert(&mut image);
    }
    image::DynamicImage::ImageLuma8(image).save(path).unwrap();
}

fn qr_png_bytes(payload: &str, inverted: bool) -> Vec<u8> {
    let code = QrCode::new(payload.as_bytes()).unwrap();
    let mut image = code.render::<Luma<u8>>().min_dimensions(320, 320).build();
    if inverted {
        imageops::invert(&mut image);
    }
    let mut bytes = Vec::new();
    image::DynamicImage::ImageLuma8(image).write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png).unwrap();
    bytes
}

fn write_qr_archive(path: &Path, member: &str, payload: &str) {
    write_qr_archive_pages(path, &[(member, payload, false)]);
}

fn write_qr_archive_pages(path: &Path, pages: &[(&str, &str, bool)]) {
    let file = std::fs::File::create(path).unwrap();
    let mut writer = ZipWriter::new(file);
    for (member, payload, inverted) in pages {
        writer.start_file(*member, SimpleFileOptions::default()).unwrap();
        writer.write_all(&qr_png_bytes(payload, *inverted)).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn saved_results_restore_the_qr_groups() {
    let original = groups(vec![entry("a.png", &["https://example.test/a"], 0, 10), entry("b.png", &["https://example.test/a"], 0, 10)]);
    let info = Info {
        initial_found_files: 2,
        number_of_qr_images: 2,
        number_of_groups: 1,
        scanning_time: std::time::Duration::from_millis(5),
    };
    let tool = ImagesWithQr::from_saved_results(
        params(2),
        SavedResults {
            groups: original.clone(),
            information: info,
            scan_archives: false,
            grouping: QrGroupingOptions::default(),
        },
    );
    let saved = tool.saved_results();
    assert_eq!(saved.groups, original);
    assert_eq!(saved.information.number_of_groups, 1);
    assert!(!saved.scan_archives);
}

fn archive_entry(archive: &str, index: usize, name: &str) -> ImagesWithQrEntry {
    archive_qr_entry(archive, index, name, "https://example.test/a", 0, 10)
}

fn archive_qr_entry(archive: &str, index: usize, name: &str, payload: &str, hash: u8, size: u64) -> ImagesWithQrEntry {
    let mut entry = entry(name, &[payload], hash, size);
    entry.path = PathBuf::from(archive);
    entry.archive = Some(ArchiveMember {
        archive_path: PathBuf::from(archive),
        archive_size: 100,
        archive_modified_date: 1,
        index,
        name: name.to_string(),
        crc32: index as u32,
        uncompressed_size: size,
        format: crate::tools::images_with_qr::archive::ArchiveFormat::Zip,
    });
    entry
}

#[test]
fn a_removal_refreshes_only_the_touched_archive() {
    let mut tool = ImagesWithQr::new(params(2));
    tool.groups = vec![
        QrImageGroup {
            payloads: vec!["a".to_string()],
            files: vec![archive_entry("books/one.cbz", 10, "one/10.png"), archive_entry("books/one.cbz", 20, "one/20.png")],
            compared: false,
            scope_path: Some(PathBuf::from("books/one.cbz")),
        },
        QrImageGroup {
            payloads: vec!["b".to_string()],
            files: vec![archive_entry("books/two.cbz", 5, "two/5.png")],
            compared: false,
            scope_path: Some(PathBuf::from("books/two.cbz")),
        },
    ];
    tool.information.number_of_qr_images = 3;
    tool.information.number_of_groups = 2;

    let refresh = ArchiveMemberRefresh {
        archive_path: PathBuf::from("books/one.cbz"),
        new_archive_path: PathBuf::from("books/one.cbz"),
        removed_indices: [10].into(),
        new_archive_size: 200,
        new_archive_modified_date: 2,
    };
    tool.apply_member_removal(&[refresh]);

    let remaining = &tool.get_groups()[0].files;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].archive.as_ref().unwrap().index, 19);
    assert_eq!(remaining[0].archive.as_ref().unwrap().archive_size, 200);
    assert_eq!(remaining[0].archive.as_ref().unwrap().archive_modified_date, 2);
    assert_eq!(tool.get_groups()[1].files[0].archive.as_ref().unwrap().index, 5);
    assert_eq!(tool.get_groups()[1].files[0].archive.as_ref().unwrap().archive_size, 100);
    assert_eq!(tool.get_information().number_of_qr_images, 2);
    assert_eq!(tool.get_information().number_of_groups, 2);
}

#[test]
fn a_removal_drops_a_group_that_loses_every_file() {
    let mut tool = ImagesWithQr::new(params(2));
    tool.groups = vec![QrImageGroup {
        payloads: vec!["a".to_string()],
        files: vec![archive_entry("books/one.cbz", 3, "one/3.png")],
        compared: false,
        scope_path: Some(PathBuf::from("books/one.cbz")),
    }];

    let refresh = ArchiveMemberRefresh {
        archive_path: PathBuf::from("books/one.cbz"),
        new_archive_path: PathBuf::from("books/one.cbz"),
        removed_indices: [3].into(),
        new_archive_size: 1,
        new_archive_modified_date: 1,
    };
    tool.apply_member_removal(&[refresh]);

    assert!(tool.get_groups().is_empty());
    assert_eq!(tool.get_information().number_of_groups, 0);
}

#[test]
fn a_converted_archive_keeps_its_group_identity() {
    let mut tool = ImagesWithQr::new(params(2));
    tool.groups = vec![QrImageGroup {
        payloads: vec!["a".to_string()],
        files: vec![archive_entry("books/old.cbr", 0, "001.png")],
        compared: false,
        scope_path: Some(PathBuf::from("books/old.cbr")),
    }];

    let refresh = ArchiveMemberRefresh {
        archive_path: PathBuf::from("books/old.cbr"),
        new_archive_path: PathBuf::from("books/old.cbz"),
        removed_indices: BTreeSet::new(),
        new_archive_size: 200,
        new_archive_modified_date: 2,
    };
    tool.apply_member_removal(&[refresh]);

    assert_eq!(tool.get_groups().len(), 1);
    assert_eq!(tool.get_groups()[0].archive_path(), Some(Path::new("books/old.cbz")));
    assert_eq!(tool.get_groups()[0].scope_path.as_deref(), Some(Path::new("books/old.cbz")));
    assert_eq!(tool.get_groups()[0].files[0].archive.as_ref().unwrap().archive_path, PathBuf::from("books/old.cbz"));
}
