use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use super::*;
use crate::tools::images_with_qr::archive::list_image_members;

pub(super) fn remove_file(path: &Path) -> Result<(), String> {
    fs::remove_file(path).map_err(|error| error.to_string())
}

pub(super) fn write_zip(path: &Path, entries: &[(&str, &[u8])], comment: &[u8]) {
    let file = File::create(path).unwrap();
    let mut writer = ZipWriter::new(file);
    writer.set_raw_comment(comment.to_vec().into_boxed_slice()).unwrap();
    for (name, data) in entries {
        writer.start_file(*name, SimpleFileOptions::default()).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap();
}

pub(super) fn image_members(path: &Path) -> Vec<ArchiveMember> {
    let metadata = fs::metadata(path).unwrap();
    let modified = metadata.modified().unwrap().duration_since(UNIX_EPOCH).unwrap().as_secs();
    list_image_members(path, metadata.len(), modified).members
}

pub(super) fn read_entries(path: &Path) -> (Vec<String>, Vec<Vec<u8>>, Vec<u8>) {
    let mut archive = ZipArchive::new(File::open(path).unwrap()).unwrap();
    let comment = archive.comment().to_vec();
    let mut names = Vec::new();
    let mut payloads = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        names.push(entry.name().unwrap().into_owned());
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        payloads.push(bytes);
    }
    (names, payloads, comment)
}

pub(super) fn archive_temp_files(directory: &Path) -> Vec<PathBuf> {
    fs::read_dir(directory)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.contains(TEMP_PREFIX) || name.contains(BACKUP_PREFIX) || name.ends_with(JOURNAL_SUFFIX)
        })
        .collect()
}

pub(super) fn book(directory: &Path) -> PathBuf {
    let path = directory.join("book.cbz");
    write_zip(
        &path,
        &[
            ("001.png", b"first page"),
            ("002.png", b"second page"),
            ("003.png", b"third page"),
            ("ComicInfo.xml", b"<xml/>"),
        ],
        b"archive comment",
    );
    path
}

pub(super) fn duplicate_name_book(directory: &Path) -> PathBuf {
    let path = directory.join("duplicate.cbz");
    write_zip(&path, &[("dup1.png", b"first page"), ("dup2.png", b"second page")], b"");
    rename_zip_entry(&path, "dup2.png", "dup1.png");
    path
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

pub(super) fn restore_writable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    #[cfg(not(unix))]
    {
        let mut permissions = fs::metadata(path).unwrap().permissions();
        #[expect(clippy::permissions_set_readonly_false, reason = "the test only restores the mode it set")]
        permissions.set_readonly(false);
        fs::set_permissions(path, permissions).unwrap();
    }
}
