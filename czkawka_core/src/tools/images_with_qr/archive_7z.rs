use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;

use sevenz_rust2::{Archive, ArchiveReader, Password};

use crate::flc;
use crate::tools::images_with_qr::archive::{ArchiveEntryMeta, ArchiveFormat, ArchiveLimits, ArchiveMember, ArchiveMemberScan, EntrySink, is_image_member_name, natural_cmp};

pub(super) fn list_image_members(archive_path: &Path, archive_size: u64, archive_modified_date: u64) -> ArchiveMemberScan {
    list_image_members_with_limits(archive_path, archive_size, archive_modified_date, ArchiveLimits::DEFAULT)
}

fn list_image_members_with_limits(archive_path: &Path, archive_size: u64, archive_modified_date: u64, limits: ArchiveLimits) -> ArchiveMemberScan {
    let mut scan = ArchiveMemberScan {
        members: Vec::new(),
        warnings: Vec::new(),
    };
    let archive = match Archive::open(archive_path) {
        Ok(archive) => archive,
        Err(error) => {
            scan.warnings
                .push(flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()));
            return scan;
        }
    };

    let mut total_uncompressed = 0_u64;
    let mut member_limit_reported = false;
    for (index, entry) in archive.files.iter().enumerate() {
        if entry.is_directory() {
            continue;
        }
        let name = entry.name().to_string();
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
        let Some(crc32) = (entry.has_crc).then_some(entry.crc as u32) else {
            scan.warnings
                .push(flc!("core_qr_archive_member_without_crc", member = name, path = archive_path.to_string_lossy()));
            continue;
        };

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
            crc32,
            uncompressed_size,
            format: ArchiveFormat::SevenZ,
        });
    }

    scan.members
        .sort_by(|left, right| natural_cmp(&left.name, &right.name).then_with(|| left.index.cmp(&right.index)));
    scan
}

/// Reads the requested members in one sequential pass, so a solid archive is decoded once.
pub(super) fn read_members(archive_path: &Path, members: &[ArchiveMember]) -> Vec<(usize, Result<Vec<u8>, String>)> {
    let by_name: BTreeMap<&str, usize> = members.iter().map(|member| (member.name.as_str(), member.index)).collect();
    let sizes: BTreeMap<usize, u64> = members.iter().map(|member| (member.index, member.uncompressed_size)).collect();
    let mut results: BTreeMap<usize, Result<Vec<u8>, String>> = members
        .iter()
        .map(|member| {
            (
                member.index,
                Err(flc!(
                    "core_qr_archive_member_read_failed",
                    path = archive_path.to_string_lossy(),
                    member = member.name.clone(),
                    reason = "member not found"
                )),
            )
        })
        .collect();

    let mut reader = match ArchiveReader::open(archive_path, Password::empty()) {
        Ok(reader) => reader,
        Err(error) => {
            let reason = error.to_string();
            return results
                .into_keys()
                .map(|index| {
                    (
                        index,
                        Err(flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = reason.clone())),
                    )
                })
                .collect();
        }
    };

    let outcome = reader.for_each_entries(|entry, entry_reader| {
        let Some(&index) = by_name.get(entry.name()) else {
            return Ok(true);
        };
        let size = sizes.get(&index).copied().unwrap_or(0);
        let mut bytes = Vec::with_capacity(usize::try_from(size.min(crate::tools::images_with_qr::archive::MAX_MEMBER_BYTES + 1)).unwrap_or(0));
        let read = entry_reader.take(crate::tools::images_with_qr::archive::MAX_MEMBER_BYTES + 1).read_to_end(&mut bytes);
        results.insert(
            index,
            match read {
                Ok(_) if bytes.len() as u64 > crate::tools::images_with_qr::archive::MAX_MEMBER_BYTES => Err(flc!(
                    "core_qr_archive_member_too_large",
                    path = archive_path.to_string_lossy(),
                    member = entry.name().to_string(),
                    limit = crate::tools::images_with_qr::archive::MAX_MEMBER_MB
                )),
                Ok(_) => Ok(bytes),
                Err(error) => Err(flc!(
                    "core_qr_archive_member_read_failed",
                    path = archive_path.to_string_lossy(),
                    member = entry.name().to_string(),
                    reason = error.to_string()
                )),
            },
        );
        Ok(true)
    });

    if let Err(error) = outcome {
        let reason = error.to_string();
        for (index, result) in &mut results {
            if result.is_err() && !reason.is_empty() {
                *result = Err(flc!(
                    "core_qr_archive_member_read_failed",
                    path = archive_path.to_string_lossy(),
                    member = members.iter().find(|member| member.index == *index).map_or_else(String::new, |member| member.name.clone()),
                    reason = reason.clone()
                ));
            }
        }
    }

    members
        .iter()
        .map(|member| {
            let result = results.remove(&member.index).unwrap_or_else(|| {
                Err(flc!(
                    "core_qr_archive_member_read_failed",
                    path = archive_path.to_string_lossy(),
                    member = member.name.clone(),
                    reason = "member was not decoded"
                ))
            });
            (member.index, result)
        })
        .collect()
}

pub(super) fn entry_metadata(archive_path: &Path) -> Result<Vec<ArchiveEntryMeta>, String> {
    let archive = Archive::open(archive_path).map_err(|error| flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;
    Ok(archive
        .files
        .iter()
        .enumerate()
        .filter(|(_, entry)| !entry.is_directory())
        .map(|(index, entry)| ArchiveEntryMeta {
            index,
            name: entry.name().to_string(),
            size: entry.size(),
            crc32: entry.has_crc.then_some(entry.crc as u32),
        })
        .collect())
}

pub(super) fn stream_kept_entries(archive_path: &Path, selected: &BTreeSet<usize>, sink: &mut EntrySink) -> Result<bool, String> {
    let mut reader = ArchiveReader::open(archive_path, Password::empty())
        .map_err(|error| flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;
    let mut index = 0;
    let mut stopped = false;
    let mut sink_error: Option<String> = None;
    let outcome = reader.for_each_entries(|entry, mut entry_reader| {
        let current = index;
        index += 1;
        if stopped || sink_error.is_some() || entry.is_directory() || selected.contains(&current) {
            return Ok(true);
        }
        match sink(current, entry.name(), entry.size(), &mut entry_reader) {
            Ok(true) => {}
            Ok(false) => stopped = true,
            Err(error) => sink_error = Some(error),
        }
        Ok(true)
    });
    if let Some(error) = sink_error {
        return Err(error);
    }
    outcome.map_err(|error| flc!("core_qr_archive_entry_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;
    Ok(!stopped)
}
