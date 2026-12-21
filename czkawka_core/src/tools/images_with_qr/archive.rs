use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::common::image_extensions::SIMILAR_IMAGES_EXTENSIONS;
use crate::flc;

// ZIP is the only container that can be rewritten in place; RAR and 7z are read and converted.
pub(crate) const ARCHIVE_EXTENSIONS: &[&str] = &["zip", "jar", "cbz", "7z", "cb7", "rar", "cbr"];
const MAX_IMAGES_PER_ARCHIVE: usize = 100_000;
const MAX_TOTAL_UNCOMPRESSED_BYTES: u64 = 8 * 1024 * 1024 * 1024;
pub(crate) const MAX_MEMBER_BYTES: u64 = 500 * 1024 * 1024;
pub(crate) const MAX_MEMBER_MB: u64 = MAX_MEMBER_BYTES / 1024 / 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchiveFormat {
    #[default]
    Zip,
    SevenZ,
    Rar,
}

impl ArchiveFormat {
    fn from_magic(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"Rar!") {
            Some(Self::Rar)
        } else if bytes.starts_with(b"7z\xbc\xaf\x27\x1c") {
            Some(Self::SevenZ)
        } else if bytes.starts_with(b"PK") {
            Some(Self::Zip)
        } else {
            None
        }
    }
}

pub(crate) fn detect_archive_format(path: &Path) -> Option<ArchiveFormat> {
    let mut file = File::open(path).ok()?;
    let mut magic = [0_u8; 8];
    let read = file.read(&mut magic).ok()?;
    ArchiveFormat::from_magic(magic.get(..read).unwrap_or_default())
}

/// Metadata of one file entry, used to verify a converted archive against its source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveEntryMeta {
    pub index: usize,
    pub name: String,
    pub size: u64,
    pub crc32: Option<u32>,
}

/// Receives kept entries in archive order. Returning `Ok(false)` requests a stop.
pub type EntrySink<'a> = dyn FnMut(usize, &str, u64, &mut dyn Read) -> Result<bool, String> + 'a;

pub fn entry_metadata(archive_path: &Path, format: ArchiveFormat) -> Result<Vec<ArchiveEntryMeta>, String> {
    match format {
        ArchiveFormat::Zip => zip_entry_metadata(archive_path),
        ArchiveFormat::SevenZ => crate::tools::images_with_qr::archive_7z::entry_metadata(archive_path),
        ArchiveFormat::Rar => crate::tools::images_with_qr::archive_rar::entry_metadata(archive_path),
    }
}

/// Streams every entry that is not selected, in archive order, with one decoder session.
pub fn stream_kept_entries(archive_path: &Path, format: ArchiveFormat, selected: &BTreeSet<usize>, sink: &mut EntrySink) -> Result<bool, String> {
    match format {
        ArchiveFormat::Zip => zip_stream_kept_entries(archive_path, selected, sink),
        ArchiveFormat::SevenZ => crate::tools::images_with_qr::archive_7z::stream_kept_entries(archive_path, selected, sink),
        ArchiveFormat::Rar => crate::tools::images_with_qr::archive_rar::stream_kept_entries(archive_path, selected, sink),
    }
}

fn zip_entry_metadata(archive_path: &Path) -> Result<Vec<ArchiveEntryMeta>, String> {
    let file = File::open(archive_path).map_err(|error| flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;
    let mut archive = ZipArchive::new(file).map_err(|error| flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;
    let mut metadata = Vec::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index_raw(index)
            .map_err(|error| flc!("core_qr_archive_entry_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|error| flc!("core_qr_archive_entry_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?
            .into_owned();
        metadata.push(ArchiveEntryMeta {
            index,
            name,
            size: entry.size(),
            crc32: Some(entry.crc32()),
        });
    }
    Ok(metadata)
}

fn zip_stream_kept_entries(archive_path: &Path, selected: &BTreeSet<usize>, sink: &mut EntrySink) -> Result<bool, String> {
    let file = File::open(archive_path).map_err(|error| flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;
    let mut archive = ZipArchive::new(file).map_err(|error| flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;
    for index in 0..archive.len() {
        if selected.contains(&index) {
            continue;
        }
        let mut entry = archive
            .by_index(index)
            .map_err(|error| flc!("core_qr_archive_entry_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|error| flc!("core_qr_archive_entry_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?
            .into_owned();
        if !sink(index, &name, entry.size(), &mut entry)? {
            return Ok(false);
        }
    }
    Ok(true)
}

#[derive(Clone, Copy)]
pub(crate) struct ArchiveLimits {
    pub max_images: usize,
    pub max_total_uncompressed: u64,
    pub max_member: u64,
}

impl ArchiveLimits {
    pub(crate) const DEFAULT: Self = Self {
        max_images: MAX_IMAGES_PER_ARCHIVE,
        max_total_uncompressed: MAX_TOTAL_UNCOMPRESSED_BYTES,
        max_member: MAX_MEMBER_BYTES,
    };

    pub(crate) fn total_mb(self) -> u64 {
        self.max_total_uncompressed / 1024 / 1024
    }

    pub(crate) fn member_mb(self) -> u64 {
        self.max_member / 1024 / 1024
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveMember {
    pub archive_path: PathBuf,
    pub archive_size: u64,
    pub archive_modified_date: u64,
    pub index: usize,
    pub name: String,
    pub crc32: u32,
    pub uncompressed_size: u64,
    #[serde(default)]
    pub format: ArchiveFormat,
}

pub(crate) struct ArchiveMemberScan {
    pub members: Vec<ArchiveMember>,
    pub warnings: Vec<String>,
}

pub(crate) fn list_image_members(archive_path: &Path, archive_size: u64, archive_modified_date: u64) -> ArchiveMemberScan {
    match detect_archive_format(archive_path) {
        Some(ArchiveFormat::SevenZ) => crate::tools::images_with_qr::archive_7z::list_image_members(archive_path, archive_size, archive_modified_date),
        Some(ArchiveFormat::Rar) => crate::tools::images_with_qr::archive_rar::list_image_members(archive_path, archive_size, archive_modified_date),
        _ => list_zip_image_members_with_limits(archive_path, archive_size, archive_modified_date, ArchiveLimits::DEFAULT),
    }
}

fn list_zip_image_members_with_limits(archive_path: &Path, archive_size: u64, archive_modified_date: u64, limits: ArchiveLimits) -> ArchiveMemberScan {
    let mut scan = ArchiveMemberScan {
        members: Vec::new(),
        warnings: Vec::new(),
    };

    let file = match File::open(archive_path) {
        Ok(file) => file,
        Err(error) => {
            scan.warnings
                .push(flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()));
            return scan;
        }
    };
    let mut archive = match ZipArchive::new(file) {
        Ok(archive) => archive,
        Err(error) => {
            scan.warnings
                .push(flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()));
            return scan;
        }
    };
    if archive.has_duplicate_names() {
        // The central directory is keyed by name, so shadowed entries cannot be addressed or copied.
        scan.warnings.push(flc!("core_qr_archive_duplicate_names", path = archive_path.to_string_lossy()));
        return scan;
    }

    let mut total_uncompressed = 0_u64;
    let mut member_limit_reported = false;
    for index in 0..archive.len() {
        let entry = match archive.by_index_raw(index) {
            Ok(entry) => entry,
            Err(error) => {
                scan.warnings
                    .push(flc!("core_qr_archive_entry_failed", path = archive_path.to_string_lossy(), reason = error.to_string()));
                continue;
            }
        };

        if entry.is_dir() || entry.is_symlink() {
            continue;
        }

        let name = match entry.name() {
            Ok(name) => name.into_owned(),
            Err(error) => {
                scan.warnings
                    .push(flc!("core_qr_archive_entry_failed", path = archive_path.to_string_lossy(), reason = error.to_string()));
                continue;
            }
        };
        if !is_image_member_name(&name) {
            continue;
        }

        let uncompressed_size = entry.size();
        if uncompressed_size == 0 {
            continue;
        }
        if uncompressed_size > limits.max_member {
            if !member_limit_reported {
                member_limit_reported = true;
                scan.warnings.push(flc!(
                    "core_qr_archive_member_too_large",
                    member = name,
                    path = archive_path.to_string_lossy(),
                    limit = limits.member_mb()
                ));
            }
            continue;
        }

        total_uncompressed = total_uncompressed.saturating_add(uncompressed_size);
        if scan.members.len() >= limits.max_images {
            scan.warnings
                .push(flc!("core_qr_archive_entry_limit", path = archive_path.to_string_lossy(), limit = limits.max_images));
            break;
        }
        if total_uncompressed > limits.max_total_uncompressed {
            scan.warnings
                .push(flc!("core_qr_archive_size_limit", path = archive_path.to_string_lossy(), limit = limits.total_mb()));
            break;
        }

        scan.members.push(ArchiveMember {
            archive_path: archive_path.to_path_buf(),
            archive_size,
            archive_modified_date,
            index,
            name,
            crc32: entry.crc32(),
            uncompressed_size,
            format: ArchiveFormat::Zip,
        });
    }

    scan.members
        .sort_by(|left, right| natural_cmp(&left.name, &right.name).then_with(|| left.index.cmp(&right.index)));
    scan
}

pub(crate) fn read_member(member: &ArchiveMember) -> Result<Vec<u8>, String> {
    match member.format {
        ArchiveFormat::Zip => read_zip_member(member),
        ArchiveFormat::SevenZ => single_member(crate::tools::images_with_qr::archive_7z::read_members(&member.archive_path, std::slice::from_ref(member))),
        ArchiveFormat::Rar => single_member(crate::tools::images_with_qr::archive_rar::read_members(&member.archive_path, std::slice::from_ref(member))),
    }
}

/// Reads several members of one archive. Non-ZIP formats decode the archive in one pass, so a
/// solid archive is not decompressed once per member.
pub fn read_members(archive_path: &Path, members: &[ArchiveMember]) -> Vec<(usize, Result<Vec<u8>, String>)> {
    match members.first().map(|member| member.format) {
        Some(ArchiveFormat::SevenZ) => crate::tools::images_with_qr::archive_7z::read_members(archive_path, members),
        Some(ArchiveFormat::Rar) => crate::tools::images_with_qr::archive_rar::read_members(archive_path, members),
        _ => members.iter().map(|member| (member.index, read_zip_member(member))).collect(),
    }
}

fn single_member(mut results: Vec<(usize, Result<Vec<u8>, String>)>) -> Result<Vec<u8>, String> {
    match results.pop() {
        Some((_, result)) => result,
        None => Err("no member was requested".to_string()),
    }
}

fn read_zip_member(member: &ArchiveMember) -> Result<Vec<u8>, String> {
    let file = File::open(&member.archive_path).map_err(|error| flc!("core_qr_archive_open_failed", path = member.archive_path.to_string_lossy(), reason = error.to_string()))?;
    let mut archive = ZipArchive::new(file).map_err(|error| flc!("core_qr_archive_open_failed", path = member.archive_path.to_string_lossy(), reason = error.to_string()))?;
    let entry = archive.by_index(member.index).map_err(|error| {
        flc!(
            "core_qr_archive_member_read_failed",
            path = member.archive_path.to_string_lossy(),
            member = member.name.clone(),
            reason = error.to_string()
        )
    })?;

    let name = entry
        .name()
        .map_err(|error| {
            flc!(
                "core_qr_archive_member_read_failed",
                path = member.archive_path.to_string_lossy(),
                member = member.name.clone(),
                reason = error.to_string()
            )
        })?
        .into_owned();
    if name != member.name || entry.crc32() != member.crc32 || entry.size() != member.uncompressed_size {
        return Err(flc!(
            "core_qr_archive_member_changed",
            path = member.archive_path.to_string_lossy(),
            member = member.name.clone()
        ));
    }

    let mut bytes = Vec::with_capacity(capacity_hint(member.uncompressed_size));
    entry.take(MAX_MEMBER_BYTES + 1).read_to_end(&mut bytes).map_err(|error| {
        flc!(
            "core_qr_archive_member_read_failed",
            path = member.archive_path.to_string_lossy(),
            member = member.name.clone(),
            reason = error.to_string()
        )
    })?;
    if bytes.len() as u64 > MAX_MEMBER_BYTES {
        return Err(flc!(
            "core_qr_archive_member_too_large",
            path = member.archive_path.to_string_lossy(),
            member = member.name.clone(),
            limit = MAX_MEMBER_MB
        ));
    }

    Ok(bytes)
}

fn capacity_hint(uncompressed_size: u64) -> usize {
    // The read cap rejects oversized members anyway; do not reserve more than it can accept.
    usize::try_from(uncompressed_size.min(MAX_MEMBER_BYTES + 1)).unwrap_or(0)
}

pub fn extract_member_to_path(member: &ArchiveMember, target: &Path) -> Result<(), String> {
    let bytes = read_member(member)?;
    let mut file = File::create(target).map_err(|error| flc!("core_qr_archive_preview_failed", path = target.to_string_lossy(), reason = error.to_string()))?;
    file.write_all(&bytes)
        .map_err(|error| flc!("core_qr_archive_preview_failed", path = target.to_string_lossy(), reason = error.to_string()))
}

pub(crate) fn is_image_member_name(name: &str) -> bool {
    if name.contains("__MACOSX") || name.rsplit(['/', '\\']).next().is_some_and(|file_name| file_name.starts_with("._")) {
        return false;
    }
    let Some(extension) = member_extension(name) else {
        return false;
    };
    SIMILAR_IMAGES_EXTENSIONS.contains(&extension.as_str())
}

pub fn member_extension(name: &str) -> Option<String> {
    let file_name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let (_, extension) = file_name.rsplit_once('.')?;
    let extension = extension.to_ascii_lowercase();
    (!extension.is_empty()).then_some(extension)
}

pub(crate) fn natural_cmp(left: &str, right: &str) -> Ordering {
    let mut left_chars = left.chars().peekable();
    let mut right_chars = right.chars().peekable();

    loop {
        match (left_chars.peek().copied(), right_chars.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(left_char), Some(right_char)) if left_char.is_ascii_digit() && right_char.is_ascii_digit() => {
                let left_number = take_number(&mut left_chars);
                let right_number = take_number(&mut right_chars);
                let ordering = compare_numbers(&left_number, &right_number);
                if ordering != Ordering::Equal {
                    return ordering;
                }
            }
            (Some(_), Some(_)) => {
                let left_char = left_chars.next().expect("peeked char exists").to_ascii_lowercase();
                let right_char = right_chars.next().expect("peeked char exists").to_ascii_lowercase();
                let ordering = left_char.cmp(&right_char);
                if ordering != Ordering::Equal {
                    return ordering;
                }
            }
        }
    }
}

fn take_number(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut number = String::new();
    while let Some(char) = chars.peek().copied() {
        if !char.is_ascii_digit() {
            break;
        }
        number.push(char);
        chars.next();
    }
    number
}

fn compare_numbers(left: &str, right: &str) -> Ordering {
    let left = left.trim_start_matches('0');
    let right = right.trim_start_matches('0');
    left.len().cmp(&right.len()).then_with(|| left.cmp(right))
}

#[cfg(test)]
#[path = "archive_tests.rs"]
mod tests;
