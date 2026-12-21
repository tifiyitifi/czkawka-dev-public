use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use rars::{ArchiveReadOptions, ArchiveReader, ExtractionDecision};

use crate::flc;
use crate::tools::images_with_qr::archive::{
    ArchiveEntryMeta, ArchiveFormat, ArchiveLimits, ArchiveMember, ArchiveMemberScan, EntrySink, MAX_MEMBER_BYTES, is_image_member_name, natural_cmp,
};

pub(super) fn list_image_members(archive_path: &Path, archive_size: u64, archive_modified_date: u64) -> ArchiveMemberScan {
    list_image_members_with_limits(archive_path, archive_size, archive_modified_date, ArchiveLimits::DEFAULT)
}

fn list_image_members_with_limits(archive_path: &Path, archive_size: u64, archive_modified_date: u64, limits: ArchiveLimits) -> ArchiveMemberScan {
    let mut scan = ArchiveMemberScan {
        members: Vec::new(),
        warnings: Vec::new(),
    };
    let archive = match ArchiveReader::read_path(archive_path) {
        Ok(archive) => archive,
        Err(error) => {
            scan.warnings
                .push(flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()));
            return scan;
        }
    };

    let mut total_uncompressed = 0_u64;
    let mut member_limit_reported = false;
    for (index, member) in archive.members().enumerate() {
        if member.meta.is_directory || !member.meta.has_payload() {
            continue;
        }
        let name = member.meta.name_lossy();
        if !is_image_member_name(&name) {
            continue;
        }
        if member.meta.is_encrypted {
            scan.warnings
                .push(flc!("core_qr_archive_member_encrypted", member = name, path = archive_path.to_string_lossy()));
            continue;
        }
        let uncompressed_size = member.meta.unpacked_size;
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
        let Some(crc32) = member.crc32() else {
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
            format: ArchiveFormat::Rar,
        });
    }

    scan.members
        .sort_by(|left, right| natural_cmp(&left.name, &right.name).then_with(|| left.index.cmp(&right.index)));
    scan
}

/// Reads the requested members in one decoder session, so a solid archive is decoded once.
pub(super) fn read_members(archive_path: &Path, members: &[ArchiveMember]) -> Vec<(usize, Result<Vec<u8>, String>)> {
    let indices: Vec<usize> = members.iter().map(|member| member.index).collect();
    let archive = match ArchiveReader::read_path(archive_path) {
        Ok(archive) => archive,
        Err(error) => {
            let reason = error.to_string();
            return members
                .iter()
                .map(|member| {
                    (
                        member.index,
                        Err(flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = reason.clone())),
                    )
                })
                .collect();
        }
    };

    match archive.read_members_at(&indices, None) {
        Ok(payloads) => {
            let payloads: BTreeMap<usize, Option<Vec<u8>>> = indices.into_iter().zip(payloads).collect();
            members
                .iter()
                .map(|member| {
                    let result = match payloads.get(&member.index) {
                        Some(Some(bytes)) => Ok(bytes.clone()),
                        Some(None) => Err(flc!(
                            "core_qr_archive_member_read_failed",
                            path = archive_path.to_string_lossy(),
                            member = member.name.clone(),
                            reason = "member has no payload"
                        )),
                        None => Err(flc!(
                            "core_qr_archive_member_read_failed",
                            path = archive_path.to_string_lossy(),
                            member = member.name.clone(),
                            reason = "member was not decoded"
                        )),
                    };
                    (member.index, result)
                })
                .collect()
        }
        Err(error) => {
            let reason = error.to_string();
            members
                .iter()
                .map(|member| {
                    (
                        member.index,
                        Err(flc!(
                            "core_qr_archive_member_read_failed",
                            path = archive_path.to_string_lossy(),
                            member = member.name.clone(),
                            reason = reason.clone()
                        )),
                    )
                })
                .collect()
        }
    }
}
type Pending = (usize, String, u64, Arc<Mutex<Vec<u8>>>);

struct SharedBuffer {
    buffer: Arc<Mutex<Vec<u8>>>,
    limit: u64,
}

impl Write for SharedBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let mut buffer = self.buffer.lock().expect("pending member buffer poisoned");
        if buffer.len() as u64 + bytes.len() as u64 > self.limit {
            return Err(std::io::Error::other("member is larger than the member limit"));
        }
        buffer.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn flush_pending(pending: &mut Option<Pending>, sink: &mut EntrySink) -> Result<bool, String> {
    let Some((index, name, size, buffer)) = pending.take() else {
        return Ok(true);
    };
    let bytes = buffer.lock().expect("pending member buffer poisoned");
    sink(index, &name, size, &mut Cursor::new(bytes.as_slice()))
}

pub(super) fn entry_metadata(archive_path: &Path) -> Result<Vec<ArchiveEntryMeta>, String> {
    let archive = ArchiveReader::read_path(archive_path).map_err(|error| flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;
    Ok(archive
        .members()
        .enumerate()
        .filter(|(_, member)| !member.meta.is_directory && member.meta.has_payload())
        .map(|(index, member)| ArchiveEntryMeta {
            index,
            name: member.meta.name_lossy(),
            size: member.meta.unpacked_size,
            crc32: member.crc32(),
        })
        .collect())
}

pub(super) fn stream_kept_entries(archive_path: &Path, selected: &BTreeSet<usize>, sink: &mut EntrySink) -> Result<bool, String> {
    let archive = ArchiveReader::read_path(archive_path).map_err(|error| flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;

    let mut index = 0;
    let mut pending: Option<Pending> = None;
    let mut stopped = false;
    let mut sink_error: Option<String> = None;
    let outcome = archive.extract_with_control(ArchiveReadOptions::default(), |member| {
        if sink_error.is_none() && !stopped {
            match flush_pending(&mut pending, sink) {
                Ok(true) => {}
                Ok(false) => stopped = true,
                Err(error) => sink_error = Some(error),
            }
        } else {
            pending = None;
        }
        let current = index;
        index += 1;
        if stopped || sink_error.is_some() {
            return Ok(ExtractionDecision::Extract(Box::new(std::io::sink())));
        }
        if selected.contains(&current) {
            return Ok(ExtractionDecision::Extract(Box::new(std::io::sink())));
        }
        let buffer = Arc::new(Mutex::new(Vec::new()));
        pending = Some((current, member.meta.name_lossy(), member.meta.unpacked_size, Arc::clone(&buffer)));
        Ok(ExtractionDecision::Extract(Box::new(SharedBuffer { buffer, limit: MAX_MEMBER_BYTES })))
    });

    if let Some(error) = sink_error {
        return Err(error);
    }
    outcome.map_err(|error| flc!("core_qr_archive_entry_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;
    if stopped {
        return Ok(false);
    }
    flush_pending(&mut pending, sink)?;
    Ok(true)
}
