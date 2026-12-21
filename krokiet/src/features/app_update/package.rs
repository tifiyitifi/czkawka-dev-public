use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use zip::ZipArchive;

pub(crate) const MAX_PACKAGE_ENTRIES: usize = 20_000;
pub(crate) const MAX_PACKAGE_UNCOMPRESSED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PackageProblem {
    Missing,
    Unreadable(String),
    NotZip,
    UnsafeEntry(String),
    Symlink(String),
    DuplicateEntry(String),
    ReservedPath(String),
    TooManyEntries,
    TooLarge,
    MissingExecutable,
    AmbiguousLayout,
    ExtractionFailed(String),
}

impl std::fmt::Display for PackageProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => write!(f, "package file is missing"),
            Self::Unreadable(message) => write!(f, "package cannot be opened: {message}"),
            Self::NotZip => write!(f, "package is not a readable ZIP archive"),
            Self::UnsafeEntry(name) => write!(f, "package entry has an unsafe path: {name}"),
            Self::Symlink(name) => write!(f, "package contains a symlink entry: {name}"),
            Self::DuplicateEntry(name) => write!(f, "package contains a duplicate entry: {name}"),
            Self::ReservedPath(name) => write!(f, "package contains a reserved path: {name}"),
            Self::TooManyEntries => write!(f, "package contains too many entries"),
            Self::TooLarge => write!(f, "package expands to too many bytes"),
            Self::MissingExecutable => write!(f, "package does not contain the expected executable"),
            Self::AmbiguousLayout => write!(f, "package contains more than one application folder"),
            Self::ExtractionFailed(message) => write!(f, "package extraction failed: {message}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PackageInfo {
    pub(crate) entries: u64,
    pub(crate) uncompressed_bytes: u64,
}

fn normalize_entry_name(raw: &str) -> Option<Vec<String>> {
    if raw.contains('\0') {
        return None;
    }
    let replaced = raw.replace('\\', "/");
    if replaced.starts_with('/') {
        return None;
    }
    let mut parts = Vec::new();
    for part in replaced.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return None;
        }
        if part.contains(':') {
            return None;
        }
        parts.push(part.to_string());
    }
    if parts.is_empty() { None } else { Some(parts) }
}

pub(crate) fn inspect_archive(archive: &mut ZipArchive<File>, exe_name: &str, max_entries: usize, max_uncompressed_bytes: u64) -> Result<PackageInfo, PackageProblem> {
    if archive.len() > max_entries {
        return Err(PackageProblem::TooManyEntries);
    }
    let mut seen = HashSet::new();
    let mut total_uncompressed = 0_u64;
    let mut executable_found = false;
    let mut entries = 0_u64;

    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|error| PackageProblem::Unreadable(error.to_string()))?;
        let raw_name = entry.name().map_err(|error| PackageProblem::Unreadable(error.to_string()))?.into_owned();
        let Some(parts) = normalize_entry_name(&raw_name) else {
            return Err(PackageProblem::UnsafeEntry(raw_name));
        };
        if entry.unix_mode().is_some_and(|mode| (mode & 0o170000) == 0o120000) {
            return Err(PackageProblem::Symlink(raw_name));
        }
        if parts.iter().any(|part| part.eq_ignore_ascii_case("history")) {
            return Err(PackageProblem::ReservedPath(raw_name));
        }
        let key = parts.iter().map(|part| part.to_ascii_lowercase()).collect::<Vec<_>>().join("/");
        if !seen.insert(key) {
            return Err(PackageProblem::DuplicateEntry(raw_name));
        }
        if !entry.is_dir() {
            entries += 1;
            total_uncompressed = total_uncompressed.saturating_add(entry.size());
            if total_uncompressed > max_uncompressed_bytes {
                return Err(PackageProblem::TooLarge);
            }
            if parts.len() <= 2 && parts.last().is_some_and(|name| name.eq_ignore_ascii_case(exe_name)) {
                executable_found = true;
            }
        }
    }
    if !executable_found {
        return Err(PackageProblem::MissingExecutable);
    }
    Ok(PackageInfo {
        entries,
        uncompressed_bytes: total_uncompressed,
    })
}

pub(crate) fn inspect_package(package_path: &Path, exe_name: &str) -> Result<PackageInfo, PackageProblem> {
    if !package_path.is_file() {
        return Err(PackageProblem::Missing);
    }
    let file = File::open(package_path).map_err(|error| PackageProblem::Unreadable(error.to_string()))?;
    let mut archive = ZipArchive::new(file).map_err(|_| PackageProblem::NotZip)?;
    inspect_archive(&mut archive, exe_name, MAX_PACKAGE_ENTRIES, MAX_PACKAGE_UNCOMPRESSED_BYTES)
}

/// Extracts a verified package below `staging_dir` and returns the folder that holds the executable.
pub(crate) fn extract_package(package_path: &Path, staging_dir: &Path, exe_name: &str) -> Result<PathBuf, PackageProblem> {
    if !package_path.is_file() {
        return Err(PackageProblem::Missing);
    }
    let file = File::open(package_path).map_err(|error| PackageProblem::Unreadable(error.to_string()))?;
    let mut archive = ZipArchive::new(file).map_err(|_| PackageProblem::NotZip)?;
    inspect_archive(&mut archive, exe_name, MAX_PACKAGE_ENTRIES, MAX_PACKAGE_UNCOMPRESSED_BYTES)?;
    fs::create_dir_all(staging_dir).map_err(|error| PackageProblem::ExtractionFailed(error.to_string()))?;

    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| PackageProblem::ExtractionFailed(error.to_string()))?;
        let raw_name = entry.name().map_err(|error| PackageProblem::ExtractionFailed(error.to_string()))?.into_owned();
        let parts = normalize_entry_name(&raw_name).ok_or_else(|| PackageProblem::UnsafeEntry(raw_name.clone()))?;
        let mut destination = staging_dir.to_path_buf();
        for part in &parts {
            destination.push(part);
        }
        if entry.is_dir() {
            fs::create_dir_all(&destination).map_err(|error| PackageProblem::ExtractionFailed(error.to_string()))?;
            continue;
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|error| PackageProblem::ExtractionFailed(error.to_string()))?;
        }
        let declared = entry.size();
        let mut output = File::create(&destination).map_err(|error| PackageProblem::ExtractionFailed(error.to_string()))?;
        let copied = {
            let mut limited = (&mut entry).take(declared.saturating_add(1));
            io::copy(&mut limited, &mut output).map_err(|error| PackageProblem::ExtractionFailed(error.to_string()))?
        };
        if copied != declared {
            return Err(PackageProblem::ExtractionFailed(format!(
                "size mismatch while extracting {raw_name}: {copied} != {declared}"
            )));
        }
    }

    if staging_dir.join(exe_name).is_file() {
        return Ok(staging_dir.to_path_buf());
    }
    let mut candidates = Vec::new();
    for entry in fs::read_dir(staging_dir).map_err(|error| PackageProblem::ExtractionFailed(error.to_string()))? {
        let entry = entry.map_err(|error| PackageProblem::ExtractionFailed(error.to_string()))?;
        let path = entry.path();
        if path.is_dir() && path.join(exe_name).is_file() {
            candidates.push(path);
        }
    }
    match candidates.len() {
        0 => Err(PackageProblem::MissingExecutable),
        1 => Ok(candidates.remove(0)),
        _ => Err(PackageProblem::AmbiguousLayout),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use super::*;

    const EXE: &str = "czkawka-imgplus.exe";

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).expect("create zip");
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in entries {
            writer.start_file(*name, options).expect("start entry");
            writer.write_all(data).expect("write entry");
        }
        writer.finish().expect("finish zip");
    }

    #[test]
    fn inspects_and_extracts_a_wrapped_package() {
        let dir = tempfile::tempdir().expect("tempdir");
        let zip = dir.path().join("package.zip");
        make_zip(
            &zip,
            &[
                ("Czkawka ImgPlus/czkawka-imgplus.exe", b"MZ fake exe"),
                ("Czkawka ImgPlus/README.txt", b"read me"),
                ("Czkawka ImgPlus/launcher.bat", b"@echo off"),
            ],
        );
        let info = inspect_package(&zip, EXE).expect("valid package");
        assert_eq!(info.entries, 3);
        assert!(info.uncompressed_bytes > 0);
        let staging = dir.path().join("staging");
        let source = extract_package(&zip, &staging, EXE).expect("extract");
        assert_eq!(source, staging.join("Czkawka ImgPlus"));
        assert!(source.join(EXE).is_file());
        assert_eq!(fs::read(source.join("README.txt")).expect("read"), b"read me");
    }

    #[test]
    fn accepts_a_flat_package_root() {
        let dir = tempfile::tempdir().expect("tempdir");
        let zip = dir.path().join("package.zip");
        make_zip(&zip, &[(EXE, b"MZ"), ("README.txt", b"read me")]);
        let staging = dir.path().join("staging");
        let source = extract_package(&zip, &staging, EXE).expect("extract");
        assert_eq!(source, staging);
    }

    #[test]
    fn rejects_path_traversal_and_reserved_paths() {
        let dir = tempfile::tempdir().expect("tempdir");
        let zip = dir.path().join("evil.zip");
        make_zip(&zip, &[(EXE, b"MZ"), ("../evil.txt", b"evil")]);
        assert!(matches!(inspect_package(&zip, EXE), Err(PackageProblem::UnsafeEntry(_))));

        let zip = dir.path().join("reserved.zip");
        make_zip(&zip, &[(EXE, b"MZ"), ("history/session.json", b"{}")]);
        assert!(matches!(inspect_package(&zip, EXE), Err(PackageProblem::ReservedPath(_))));
    }

    #[test]
    fn rejects_a_zip_without_the_expected_executable() {
        let dir = tempfile::tempdir().expect("tempdir");
        let zip = dir.path().join("other.zip");
        make_zip(&zip, &[("other.exe", b"MZ")]);
        assert_eq!(inspect_package(&zip, EXE), Err(PackageProblem::MissingExecutable));
    }

    #[test]
    fn rejects_non_zip_and_missing_packages() {
        let dir = tempfile::tempdir().expect("tempdir");
        let zip = dir.path().join("fake.zip");
        fs::write(&zip, b"<html>not a zip</html>").expect("write");
        assert_eq!(inspect_package(&zip, EXE), Err(PackageProblem::NotZip));
        assert_eq!(inspect_package(&dir.path().join("missing.zip"), EXE), Err(PackageProblem::Missing));
    }

    #[test]
    fn enforces_entry_and_size_limits() {
        let dir = tempfile::tempdir().expect("tempdir");
        let zip = dir.path().join("package.zip");
        make_zip(&zip, &[(EXE, b"MZ"), ("data.bin", &[0_u8; 32])]);
        let file = File::open(&zip).expect("open");
        let mut archive = ZipArchive::new(file).expect("archive");
        assert_eq!(inspect_archive(&mut archive, EXE, 1, 1000), Err(PackageProblem::TooManyEntries));
        let file = File::open(&zip).expect("open");
        let mut archive = ZipArchive::new(file).expect("archive");
        assert_eq!(inspect_archive(&mut archive, EXE, 10, 10), Err(PackageProblem::TooLarge));
    }

    #[test]
    fn rejects_duplicate_entries_even_with_different_case() {
        let dir = tempfile::tempdir().expect("tempdir");
        let zip = dir.path().join("duplicate.zip");
        make_zip(&zip, &[(EXE, b"MZ"), ("README.txt", b"a"), ("readme.txt", b"b")]);
        assert!(matches!(inspect_package(&zip, EXE), Err(PackageProblem::DuplicateEntry(_))));
    }
}
