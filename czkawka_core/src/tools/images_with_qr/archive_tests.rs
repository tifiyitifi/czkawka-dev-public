use std::fs::{self, File};
use std::io::Write;

use tempfile::TempDir;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::*;

#[test]
fn natural_order_puts_page_10_after_page_9() {
    let mut names = vec!["010.jpg", "9.jpg", "001.jpg", "1.jpg"];
    names.sort_by(|left, right| natural_cmp(left, right));
    assert_eq!(names, vec!["001.jpg", "1.jpg", "9.jpg", "010.jpg"]);
}

#[test]
fn macos_metadata_and_non_images_are_ignored() {
    assert!(!is_image_member_name("__MACOSX/001.jpg"));
    assert!(!is_image_member_name("._001.jpg"));
    assert!(!is_image_member_name("ComicInfo.xml"));
    assert!(is_image_member_name("pages/001.JPG"));
}

#[test]
fn a_zip_lists_its_image_members_with_identity() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cbz");
    write_zip(&archive_path, &[("pages/10.jpg", b"ten"), ("pages/2.png", b"two"), ("ComicInfo.xml", b"xml")]);

    let scan = list_image_members(&archive_path, 123, 456);

    assert!(scan.warnings.is_empty(), "{:?}", scan.warnings);
    assert_eq!(scan.members.len(), 2);
    assert_eq!(scan.members[0].name, "pages/2.png");
    assert_eq!(scan.members[1].name, "pages/10.jpg");
    assert_eq!(scan.members[0].archive_size, 123);
    assert_eq!(scan.members[0].archive_modified_date, 456);
}

#[test]
fn an_archive_with_duplicate_entry_names_is_reported_and_skipped() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("duplicate.cbz");
    write_zip(&archive_path, &[("dup1.png", b"first"), ("dup2.png", b"second")]);
    rename_zip_entry(&archive_path, "dup2.png", "dup1.png");

    let scan = list_image_members(&archive_path, 0, 0);

    assert!(scan.members.is_empty());
    assert_eq!(scan.warnings.len(), 1);
    assert!(scan.warnings[0].contains("duplicate"), "{:?}", scan.warnings);
}

#[test]
fn the_read_capacity_is_capped_by_the_member_limit() {
    assert_eq!(capacity_hint(10), 10);
    assert_eq!(capacity_hint(u64::MAX), (MAX_MEMBER_BYTES + 1) as usize);
}

#[test]
fn a_changed_member_is_rejected() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cbz");
    write_zip(&archive_path, &[("001.png", b"first")]);

    let scan = list_image_members(&archive_path, 0, 0);
    let mut member = scan.members[0].clone();
    member.crc32 = member.crc32.wrapping_add(1);

    assert!(read_member(&member).unwrap_err().contains("changed"));
}

#[test]
fn an_archive_stops_at_the_image_limit() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cbz");
    write_zip(&archive_path, &[("1.jpg", b"a"), ("2.jpg", b"b"), ("3.jpg", b"c")]);

    let scan = list_zip_image_members_with_limits(
        &archive_path,
        0,
        0,
        ArchiveLimits {
            max_images: 2,
            max_total_uncompressed: u64::MAX,
            max_member: u64::MAX,
        },
    );

    assert_eq!(scan.members.len(), 2);
    assert_eq!(scan.warnings.len(), 1);
    assert!(scan.warnings[0].contains("image entries"), "{:?}", scan.warnings);
    assert!(scan.warnings[0].contains('2'), "{:?}", scan.warnings);
}

#[test]
fn a_member_over_the_member_limit_is_skipped() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cbz");
    write_zip(&archive_path, &[("1.jpg", b"abc"), ("2.jpg", b"12345"), ("3.jpg", b"1234567")]);

    let scan = list_zip_image_members_with_limits(
        &archive_path,
        0,
        0,
        ArchiveLimits {
            max_images: usize::MAX,
            max_total_uncompressed: u64::MAX,
            max_member: 5,
        },
    );

    let names: Vec<&str> = scan.members.iter().map(|member| member.name.as_str()).collect();
    assert_eq!(names, vec!["1.jpg", "2.jpg"]);
    assert_eq!(scan.warnings.len(), 1);
    assert!(scan.warnings[0].contains("3.jpg"), "{:?}", scan.warnings);
}

#[test]
fn the_total_uncompressed_limit_stops_the_scan() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cbz");
    write_zip(&archive_path, &[("1.jpg", b"aaaa"), ("2.jpg", b"bbbb"), ("3.jpg", b"cccc")]);

    let scan = list_zip_image_members_with_limits(
        &archive_path,
        0,
        0,
        ArchiveLimits {
            max_images: usize::MAX,
            max_total_uncompressed: 10,
            max_member: u64::MAX,
        },
    );

    assert_eq!(scan.members.len(), 2);
    assert_eq!(scan.warnings.len(), 1);
    assert!(scan.warnings[0].contains("MB"));
}

#[test]
fn a_zero_length_member_is_ignored() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cbz");
    write_zip(&archive_path, &[("empty.jpg", b""), ("page.jpg", b"x")]);

    let scan = list_image_members(&archive_path, 0, 0);

    assert_eq!(scan.members.len(), 1);
    assert_eq!(scan.members[0].name, "page.jpg");
}

#[test]
fn a_member_extracts_to_the_requested_file() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cbz");
    write_zip(&archive_path, &[("001.jpg", b"payload")]);
    let scan = list_image_members(&archive_path, 0, 0);
    let target = temp.path().join("preview.jpg");

    extract_member_to_path(&scan.members[0], &target).unwrap();

    assert_eq!(fs::read(&target).unwrap(), b"payload");
}

#[test]
fn an_extract_to_a_missing_directory_reports_the_preview_path() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cbz");
    write_zip(&archive_path, &[("001.jpg", b"payload")]);
    let scan = list_image_members(&archive_path, 0, 0);
    let target = temp.path().join("missing").join("preview.jpg");

    let error = extract_member_to_path(&scan.members[0], &target).unwrap_err();

    assert!(error.contains("preview"), "{error}");
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let file = File::create(path).unwrap();
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default();
    for (name, data) in entries {
        writer.start_file(*name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap();
}

// The zip writer rejects duplicate names, so patch the stored names to build a malformed archive.
fn rename_zip_entry(path: &Path, from: &str, to: &str) {
    assert_eq!(from.len(), to.len(), "the patch must not move the archive offsets");
    let mut bytes = fs::read(path).unwrap();
    let (from, to) = (from.as_bytes(), to.as_bytes());
    for index in 0..=bytes.len() - from.len() {
        if &bytes[index..index + from.len()] == from {
            bytes[index..index + from.len()].copy_from_slice(to);
        }
    }
    fs::write(path, bytes).unwrap();
}

fn write_7z(path: &Path, entries: &[(&str, &[u8])]) {
    let mut writer = sevenz_rust2::ArchiveWriter::create(path).unwrap();
    for (name, data) in entries {
        writer
            .push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(std::io::Cursor::new(data.to_vec())))
            .unwrap();
    }
    writer.finish().unwrap();
}

fn write_rar(path: &Path, entries: &[(&str, &[u8])]) {
    let mut builder = rars::Builder::new(rars::ArchiveVersion::Rar50);
    for (name, data) in entries {
        builder.add_bytes(name.as_bytes().to_vec(), data.to_vec(), None, None).unwrap();
    }
    builder.write_to_path(path, None).unwrap();
}

fn payloads_by_index(archive_path: &Path, members: &[ArchiveMember]) -> Vec<(usize, String)> {
    read_members(archive_path, members)
        .into_iter()
        .map(|(index, result)| (index, String::from_utf8(result.unwrap()).unwrap()))
        .collect()
}

#[test]
fn a_7z_lists_and_reads_its_image_members() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cb7");
    write_7z(&archive_path, &[("pages/10.jpg", b"ten"), ("pages/2.png", b"two"), ("ComicInfo.xml", b"xml")]);

    let scan = list_image_members(&archive_path, 123, 456);

    assert!(scan.warnings.is_empty(), "{:?}", scan.warnings);
    let names: Vec<&str> = scan.members.iter().map(|member| member.name.as_str()).collect();
    assert_eq!(names, vec!["pages/2.png", "pages/10.jpg"]);
    assert_eq!(scan.members[0].format, ArchiveFormat::SevenZ);
    assert_eq!(scan.members[0].archive_size, 123);
    assert_eq!(payloads_by_index(&archive_path, &scan.members), vec![(1, "two".to_string()), (0, "ten".to_string())]);
}

#[test]
fn a_rar_lists_and_reads_its_image_members() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("book.cbr");
    write_rar(&archive_path, &[("pages/10.jpg", b"ten"), ("pages/2.png", b"two"), ("ComicInfo.xml", b"xml")]);

    let scan = list_image_members(&archive_path, 123, 456);

    assert!(scan.warnings.is_empty(), "{:?}", scan.warnings);
    let names: Vec<&str> = scan.members.iter().map(|member| member.name.as_str()).collect();
    assert_eq!(names, vec!["pages/2.png", "pages/10.jpg"]);
    assert_eq!(scan.members[0].format, ArchiveFormat::Rar);
    assert_eq!(payloads_by_index(&archive_path, &scan.members), vec![(1, "two".to_string()), (0, "ten".to_string())]);
}

#[test]
fn the_format_is_detected_by_magic_not_by_extension() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("actually_rar.cbz");
    write_rar(&archive_path, &[("001.png", b"page")]);

    let scan = list_image_members(&archive_path, 0, 0);

    assert_eq!(scan.members.len(), 1);
    assert_eq!(scan.members[0].format, ArchiveFormat::Rar);
}

#[test]
fn a_broken_7z_is_reported_without_panicking() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("broken.cb7");
    fs::write(&archive_path, b"7z\xbc\xaf\x27\x1cbroken").unwrap();

    let scan = list_image_members(&archive_path, 0, 0);

    assert!(scan.members.is_empty());
    assert_eq!(scan.warnings.len(), 1);
}

#[test]
fn a_broken_rar_is_reported_without_panicking() {
    let temp = TempDir::new().unwrap();
    let archive_path = temp.path().join("broken.cbr");
    fs::write(&archive_path, b"Rar!\x1a\x07broken").unwrap();

    let scan = list_image_members(&archive_path, 0, 0);

    assert!(scan.members.is_empty());
    assert_eq!(scan.warnings.len(), 1);
}
