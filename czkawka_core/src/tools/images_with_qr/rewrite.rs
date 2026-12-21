use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::UNIX_EPOCH;

use crossbeam_channel::Sender;
use humansize::{BINARY, format_size};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::common::fs_ops::trash_delete;
use crate::common::progress_data::{ProgressData, ToolStage};
use crate::common::progress_stop_handler::check_if_stop_received;
use crate::flc;
use crate::tools::images_with_qr::archive::{ArchiveFormat, ArchiveMember, detect_archive_format, entry_metadata, is_image_member_name, stream_kept_entries};
#[cfg(test)]
use crate::tools::images_with_qr::rewrite_journal::journal_path;
#[cfg(test)]
pub(super) use crate::tools::images_with_qr::rewrite_journal::{ArchiveJournal, BACKUP_PREFIX, JOURNAL_SUFFIX, JOURNAL_VERSION, TEMP_PREFIX};
pub use crate::tools::images_with_qr::rewrite_journal::{ArchiveRecovery, recover_archive};
use crate::tools::images_with_qr::rewrite_journal::{JournalState, archive_opens, journal_for, recover_archive_with, remove_file_if_exists, remove_journal, write_journal};
use crate::tools::images_with_qr::rewrite_space::{available_space, volume_key};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveDeletionPlan {
    pub archive_path: PathBuf,
    pub archive_size: u64,
    pub archive_modified_date: u64,
    pub total_entries: usize,
    pub remaining_entries: usize,
    pub freed_bytes: u64,
    pub members: Vec<ArchiveMember>,
    pub format: ArchiveFormat,
    /// Set when the source container cannot be rewritten and is converted to ZIP.
    pub converted_path: Option<PathBuf>,
    /// Conservative size of the new archive written next to the source; zero when the whole archive is trashed.
    pub estimated_write_bytes: u64,
}

impl ArchiveDeletionPlan {
    pub const fn removes_whole_archive(&self) -> bool {
        self.remaining_entries == 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveDeletionOutcome {
    Removed {
        archive: PathBuf,
        members: usize,
        freed_bytes: u64,
        backup_left: Option<PathBuf>,
    },
    TrashedWholeArchive {
        archive: PathBuf,
        members: usize,
        freed_bytes: u64,
    },
    Skipped {
        archive: PathBuf,
        reason: String,
    },
    Failed {
        archive: PathBuf,
        reason: String,
    },
    Cancelled {
        archive: PathBuf,
    },
}

pub fn plan_removals(members: &[ArchiveMember]) -> Result<Vec<ArchiveDeletionPlan>, String> {
    plan_removals_with(members, &available_space)
}

pub(crate) fn plan_removals_with(members: &[ArchiveMember], free_space: &dyn Fn(&Path) -> Result<u64, String>) -> Result<Vec<ArchiveDeletionPlan>, String> {
    if members.is_empty() {
        return Err(flc!("core_qr_archive_remove_empty_selection"));
    }

    let mut grouped: BTreeMap<PathBuf, Vec<&ArchiveMember>> = BTreeMap::new();
    for member in members {
        grouped.entry(member.archive_path.clone()).or_default().push(member);
    }

    let plans = grouped
        .into_iter()
        .map(|(archive_path, selected)| plan_one_archive(&archive_path, &selected))
        .collect::<Result<Vec<_>, _>>()?;
    ensure_free_space(&plans, free_space)?;
    Ok(plans)
}

fn ensure_free_space(plans: &[ArchiveDeletionPlan], free_space: &dyn Fn(&Path) -> Result<u64, String>) -> Result<(), String> {
    let mut by_volume: BTreeMap<String, (u64, PathBuf)> = BTreeMap::new();
    for plan in plans {
        if plan.estimated_write_bytes == 0 {
            continue;
        }
        let directory = plan.archive_path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
        let entry = by_volume.entry(volume_key(directory)).or_insert_with(|| (0, directory.to_path_buf()));
        entry.0 = entry.0.saturating_add(plan.estimated_write_bytes);
    }

    for (_volume, (needed, directory)) in by_volume {
        let available = free_space(&directory).map_err(|reason| flc!("core_qr_archive_remove_free_space_check_failed", path = directory.to_string_lossy(), reason = reason))?;
        if needed > available {
            return Err(flc!(
                "core_qr_archive_remove_not_enough_space",
                path = directory.to_string_lossy(),
                needed = format_size(needed, BINARY),
                available = format_size(available, BINARY)
            ));
        }
    }
    Ok(())
}

fn archive_metadata(archive_path: &Path) -> Result<fs::Metadata, String> {
    match fs::metadata(archive_path) {
        Ok(metadata) => Ok(metadata),
        // A crash between the two swap renames leaves only the backup plus a journal.
        Err(error) if error.kind() == ErrorKind::NotFound => {
            recover_archive(archive_path)?;
            fs::metadata(archive_path).map_err(|error| flc!("core_qr_archive_remove_archive_missing", path = archive_path.to_string_lossy(), reason = error.to_string()))
        }
        Err(error) => Err(flc!(
            "core_qr_archive_remove_archive_missing",
            path = archive_path.to_string_lossy(),
            reason = error.to_string()
        )),
    }
}

fn plan_one_archive(archive_path: &Path, selected: &[&ArchiveMember]) -> Result<ArchiveDeletionPlan, String> {
    let format = detect_archive_format(archive_path).unwrap_or(ArchiveFormat::Zip);
    let metadata = archive_metadata(archive_path)?;
    let modified_date = modified_seconds(&metadata);
    let archive_size = metadata.len();

    let mut deduplicated: BTreeMap<usize, ArchiveMember> = BTreeMap::new();
    for member in selected {
        if member.archive_size != archive_size || member.archive_modified_date != modified_date {
            return Err(flc!("core_qr_archive_remove_archive_changed", path = archive_path.to_string_lossy()));
        }
        match deduplicated.get(&member.index) {
            Some(existing) if existing != *member => {
                return Err(flc!(
                    "core_qr_archive_remove_conflicting_selection",
                    path = archive_path.to_string_lossy(),
                    member = member.name.clone()
                ));
            }
            Some(_) => {}
            None => {
                deduplicated.insert(member.index, (*member).clone());
            }
        }
    }

    let (total_entries, converted_path, estimated_write_bytes) = if format == ArchiveFormat::Zip {
        let file = File::open(archive_path).map_err(|error| flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;
        let mut archive = ZipArchive::new(file).map_err(|error| flc!("core_qr_archive_open_failed", path = archive_path.to_string_lossy(), reason = error.to_string()))?;
        if archive.has_duplicate_names() {
            return Err(flc!("core_qr_archive_duplicate_names", path = archive_path.to_string_lossy()));
        }
        let total_entries = archive.len();
        let mut removed_compressed_bytes = 0_u64;
        for member in deduplicated.values() {
            removed_compressed_bytes = removed_compressed_bytes.saturating_add(verify_member(&mut archive, member)?);
        }
        let remaining_entries = total_entries.saturating_sub(deduplicated.len());
        let estimated = if remaining_entries == 0 {
            0
        } else {
            // The new archive drops the removed local headers, payloads and central directory entries.
            archive_size.saturating_sub(removed_compressed_bytes)
        };
        (total_entries, None, estimated)
    } else {
        let entries = entry_metadata(archive_path, format)?;
        let by_index: BTreeMap<usize, &crate::tools::images_with_qr::archive::ArchiveEntryMeta> = entries.iter().map(|entry| (entry.index, entry)).collect();
        for member in deduplicated.values() {
            let Some(entry) = by_index.get(&member.index) else {
                return Err(flc!(
                    "core_qr_archive_remove_member_changed",
                    path = archive_path.to_string_lossy(),
                    member = member.name.clone(),
                    reason = "entry is gone"
                ));
            };
            let crc_changed = entry.crc32.is_some_and(|crc| crc != member.crc32);
            let name_changed = entry.name != member.name;
            let size_changed = entry.size != member.uncompressed_size;
            if name_changed || size_changed || crc_changed {
                return Err(flc!(
                    "core_qr_archive_remove_member_changed",
                    path = archive_path.to_string_lossy(),
                    member = member.name.clone(),
                    reason = "entry identity changed"
                ));
            }
        }
        let target = conversion_target(archive_path);
        if target == archive_path {
            return Err(flc!("core_qr_archive_convert_same_name", path = archive_path.to_string_lossy()));
        }
        if target.exists() {
            return Err(flc!("core_qr_archive_convert_target_exists", path = target.to_string_lossy()));
        }
        let remaining_entries = entries.len().saturating_sub(deduplicated.len());
        let estimated = if remaining_entries == 0 { 0 } else { estimate_conversion_size(&entries, &deduplicated) };
        (entries.len(), Some(target), estimated)
    };

    let freed_bytes = deduplicated.values().map(|member| member.uncompressed_size).sum();
    let remaining_entries = total_entries.saturating_sub(deduplicated.len());
    Ok(ArchiveDeletionPlan {
        archive_path: archive_path.to_path_buf(),
        archive_size,
        archive_modified_date: modified_date,
        total_entries,
        remaining_entries,
        freed_bytes,
        members: deduplicated.into_values().collect(),
        format,
        converted_path,
        estimated_write_bytes,
    })
}

/// Upper bound for the converted ZIP: stored images keep their size and deflated text keeps its
/// uncompressed size plus a generous per-entry overhead.
fn estimate_conversion_size(entries: &[crate::tools::images_with_qr::archive::ArchiveEntryMeta], selected: &BTreeMap<usize, ArchiveMember>) -> u64 {
    let mut total = 4096_u64;
    for entry in entries {
        if selected.contains_key(&entry.index) {
            continue;
        }
        let data_overhead = if is_image_member_name(&entry.name) { 128 } else { entry.size / 100 + 256 };
        let overhead = data_overhead.saturating_add(entry.name.len() as u64);
        total = total.saturating_add(entry.size).saturating_add(overhead);
    }
    total
}

/// The converted archive keeps the comic intent: a comic RAR/7z becomes CBZ, everything else ZIP.
pub fn conversion_target(archive_path: &Path) -> PathBuf {
    let extension = archive_path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_ascii_lowercase();
    match extension.as_str() {
        "cbr" | "cb7" => archive_path.with_extension("cbz"),
        _ => archive_path.with_extension("zip"),
    }
}

fn verify_member(archive: &mut ZipArchive<File>, member: &ArchiveMember) -> Result<u64, String> {
    let entry = archive.by_index_raw(member.index).map_err(|error| {
        flc!(
            "core_qr_archive_remove_member_changed",
            path = member.archive_path.to_string_lossy(),
            member = member.name.clone(),
            reason = error.to_string()
        )
    })?;
    let name = entry
        .name()
        .map_err(|error| {
            flc!(
                "core_qr_archive_remove_member_changed",
                path = member.archive_path.to_string_lossy(),
                member = member.name.clone(),
                reason = error.to_string()
            )
        })?
        .into_owned();
    if name != member.name || entry.crc32() != member.crc32 || entry.size() != member.uncompressed_size {
        return Err(flc!(
            "core_qr_archive_remove_member_changed",
            path = member.archive_path.to_string_lossy(),
            member = member.name.clone(),
            reason = "entry identity changed"
        ));
    }
    Ok(entry.compressed_size())
}

pub fn execute_removals(plans: &[ArchiveDeletionPlan], stop_flag: &Arc<AtomicBool>, progress_sender: Option<&Sender<ProgressData>>) -> Vec<ArchiveDeletionOutcome> {
    execute_removals_with(plans, stop_flag, progress_sender, &|path| trash_delete(path), &|archive, temp, backup| {
        swap_archives(archive, temp, backup)
    })
}

fn execute_removals_with<F, S>(
    plans: &[ArchiveDeletionPlan],
    stop_flag: &Arc<AtomicBool>,
    progress_sender: Option<&Sender<ProgressData>>,
    trash: &F,
    swap: &S,
) -> Vec<ArchiveDeletionOutcome>
where
    F: Fn(&Path) -> Result<(), String>,
    S: Fn(&Path, &Path, &Path) -> Result<(), String>,
{
    let bytes_to_check = plans.iter().map(|plan| plan.archive_size).sum();
    let mut progress = ProgressData::new(ToolStage::RemovingArchiveMembers, plans.len(), bytes_to_check);
    let mut outcomes = Vec::with_capacity(plans.len());
    if let Some(sender) = progress_sender {
        let _ = sender.send(progress);
    }

    for plan in plans {
        if check_if_stop_received(stop_flag) {
            outcomes.push(ArchiveDeletionOutcome::Cancelled {
                archive: plan.archive_path.clone(),
            });
            continue;
        }
        outcomes.push(execute_one(plan, trash, swap, stop_flag));
        progress.entries_checked += 1;
        progress.bytes_checked += plan.archive_size;
        if let Some(sender) = progress_sender {
            let _ = sender.send(progress);
        }
    }

    outcomes
}

fn execute_one<F, S>(plan: &ArchiveDeletionPlan, trash: &F, swap: &S, stop_flag: &Arc<AtomicBool>) -> ArchiveDeletionOutcome
where
    F: Fn(&Path) -> Result<(), String>,
    S: Fn(&Path, &Path, &Path) -> Result<(), String>,
{
    let archive = plan.archive_path.clone();
    if let Err(reason) = recover_archive_with(&archive, trash) {
        return ArchiveDeletionOutcome::Skipped { archive, reason };
    }
    if let Err(reason) = preflight(plan) {
        return ArchiveDeletionOutcome::Skipped { archive, reason };
    }
    if plan.removes_whole_archive() {
        return trash_whole_archive(plan, trash);
    }
    if plan.format != ArchiveFormat::Zip {
        return match convert_and_swap(plan, trash, stop_flag) {
            Ok(ConversionResult::Done(backup_left)) => ArchiveDeletionOutcome::Removed {
                archive,
                members: plan.members.len(),
                freed_bytes: plan.freed_bytes,
                backup_left,
            },
            Ok(ConversionResult::Stopped) => ArchiveDeletionOutcome::Cancelled { archive },
            Err(reason) => ArchiveDeletionOutcome::Failed { archive, reason },
        };
    }
    match rewrite_and_swap(plan, trash, swap) {
        Ok(backup_left) => ArchiveDeletionOutcome::Removed {
            archive,
            members: plan.members.len(),
            freed_bytes: plan.freed_bytes,
            backup_left,
        },
        Err(reason) => ArchiveDeletionOutcome::Failed { archive, reason },
    }
}

enum ConversionResult {
    Done(Option<PathBuf>),
    Stopped,
}

/// Converting has to decompress and recompress, so the confirmation warns above this size.
pub const CONVERSION_WARNING_BYTES: u64 = 256 * 1024 * 1024;

fn convert_and_swap<F>(plan: &ArchiveDeletionPlan, trash: &F, stop_flag: &Arc<AtomicBool>) -> Result<ConversionResult, String>
where
    F: Fn(&Path) -> Result<(), String>,
{
    let target = plan
        .converted_path
        .as_ref()
        .ok_or_else(|| flc!("core_qr_archive_convert_target_missing", path = plan.archive_path.to_string_lossy()))?;
    if target.exists() {
        return Err(flc!("core_qr_archive_convert_target_exists", path = target.to_string_lossy()));
    }
    let temp = conversion_temp_path(target);
    remove_file_if_exists(&temp);

    match write_conversion(plan, &temp, stop_flag) {
        Ok(true) => {}
        Ok(false) => {
            remove_file_if_exists(&temp);
            return Ok(ConversionResult::Stopped);
        }
        Err(error) => {
            remove_file_if_exists(&temp);
            return Err(error);
        }
    }
    if let Err(error) = verify_conversion(plan, &temp) {
        remove_file_if_exists(&temp);
        return Err(error);
    }
    fs::rename(&temp, target).map_err(|error| flc!("core_qr_archive_remove_swap_failed", path = target.to_string_lossy(), reason = error.to_string()))?;
    if !archive_opens(target) {
        remove_file_if_exists(target);
        return Err(flc!(
            "core_qr_archive_remove_swap_failed",
            path = target.to_string_lossy(),
            reason = "the converted archive does not open"
        ));
    }
    match trash(&plan.archive_path) {
        Ok(()) => Ok(ConversionResult::Done(None)),
        Err(error) => {
            log::warn!("Cannot move the source archive to the recycle bin: {error}");
            Ok(ConversionResult::Done(Some(plan.archive_path.clone())))
        }
    }
}

fn conversion_temp_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().map_or_else(|| std::ffi::OsString::from("archive.zip"), |name| name.to_os_string());
    name.push(".czknew");
    target.with_file_name(name)
}

fn write_conversion(plan: &ArchiveDeletionPlan, temp: &Path, stop_flag: &Arc<AtomicBool>) -> Result<bool, String> {
    let file = File::create(temp).map_err(|error| flc!("core_qr_archive_remove_write_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    let mut writer = ZipWriter::new(file);
    let selected: BTreeSet<usize> = plan.members.iter().map(|member| member.index).collect();
    let mut added = 0_usize;

    let completed = stream_kept_entries(&plan.archive_path, plan.format, &selected, &mut |_index, name, size, reader| {
        if check_if_stop_received(stop_flag) {
            return Ok(false);
        }
        let name = safe_member_name(name)?;
        let method = if is_image_member_name(&name) {
            zip::CompressionMethod::Stored
        } else {
            zip::CompressionMethod::Deflated
        };
        let options = SimpleFileOptions::default().compression_method(method).large_file(size >= u32::MAX as u64);
        writer
            .start_file(name, options)
            .map_err(|error| flc!("core_qr_archive_remove_write_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
        std::io::copy(reader, &mut writer).map_err(|error| flc!("core_qr_archive_remove_write_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
        added += 1;
        Ok(true)
    })?;

    if !completed {
        return Ok(false);
    }
    if added != plan.remaining_entries {
        return Err(flc!(
            "core_qr_archive_remove_verify_failed",
            path = temp.to_string_lossy(),
            reason = format!("wrote {added} of {} entries", plan.remaining_entries)
        ));
    }
    let output = writer
        .finish()
        .map_err(|error| flc!("core_qr_archive_remove_write_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    output
        .sync_all()
        .map_err(|error| flc!("core_qr_archive_remove_write_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    Ok(true)
}

fn safe_member_name(name: &str) -> Result<String, String> {
    let normalized = name.replace('\\', "/");
    let unsafe_name = normalized.is_empty() || normalized.starts_with('/') || normalized.split('/').any(|part| part.is_empty() || part == ".." || part.contains(':'));
    if unsafe_name {
        return Err(flc!("core_qr_archive_convert_unsafe_name", member = name.to_string()));
    }
    Ok(normalized)
}

fn verify_conversion(plan: &ArchiveDeletionPlan, temp: &Path) -> Result<(), String> {
    let file = File::open(temp).map_err(|error| flc!("core_qr_archive_remove_verify_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    let mut converted = ZipArchive::new(file).map_err(|error| flc!("core_qr_archive_remove_verify_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    if converted.len() != plan.remaining_entries {
        return Err(flc!(
            "core_qr_archive_remove_verify_failed",
            path = temp.to_string_lossy(),
            reason = format!("expected {} entries, found {}", plan.remaining_entries, converted.len())
        ));
    }

    let entries = entry_metadata(&plan.archive_path, plan.format)?;
    let selected: BTreeSet<usize> = plan.members.iter().map(|member| member.index).collect();
    let mut expected = entries.iter().filter(|entry| !selected.contains(&entry.index));
    for index in 0..converted.len() {
        let entry = converted
            .by_index_raw(index)
            .map_err(|error| flc!("core_qr_archive_remove_verify_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
        let want = expected.next().ok_or_else(|| {
            flc!(
                "core_qr_archive_remove_verify_failed",
                path = temp.to_string_lossy(),
                reason = format!("entry {index} has no source entry")
            )
        })?;
        let name = entry
            .name()
            .map_err(|error| flc!("core_qr_archive_remove_verify_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
        let crc_changed = want.crc32.is_some_and(|crc| entry.crc32() != crc);
        if name != want.name.replace('\\', "/") || entry.size() != want.size || crc_changed {
            return Err(flc!(
                "core_qr_archive_remove_verify_failed",
                path = temp.to_string_lossy(),
                reason = format!("entry {index} does not match the source archive")
            ));
        }
    }
    if expected.next().is_some() {
        return Err(flc!(
            "core_qr_archive_remove_verify_failed",
            path = temp.to_string_lossy(),
            reason = "not every source entry was written"
        ));
    }
    Ok(())
}

fn preflight(plan: &ArchiveDeletionPlan) -> Result<(), String> {
    let metadata = fs::metadata(&plan.archive_path).map_err(|error| {
        flc!(
            "core_qr_archive_remove_archive_missing",
            path = plan.archive_path.to_string_lossy(),
            reason = error.to_string()
        )
    })?;
    if metadata.len() != plan.archive_size || modified_seconds(&metadata) != plan.archive_modified_date {
        return Err(flc!("core_qr_archive_remove_archive_changed", path = plan.archive_path.to_string_lossy()));
    }
    if metadata.permissions().readonly() {
        return Err(flc!("core_qr_archive_remove_read_only", path = plan.archive_path.to_string_lossy()));
    }
    Ok(())
}

fn trash_whole_archive<F>(plan: &ArchiveDeletionPlan, trash: &F) -> ArchiveDeletionOutcome
where
    F: Fn(&Path) -> Result<(), String>,
{
    let archive = plan.archive_path.as_path();
    let mut journal = journal_for(archive);
    if let Err(reason) = write_journal(&journal) {
        return ArchiveDeletionOutcome::Failed {
            archive: archive.to_path_buf(),
            reason,
        };
    }
    journal.state = JournalState::BackupTrashed;
    if let Err(error) = trash(archive) {
        remove_journal(archive);
        return ArchiveDeletionOutcome::Failed {
            archive: archive.to_path_buf(),
            reason: flc!("core_qr_archive_remove_trash_failed", path = archive.to_string_lossy(), reason = error),
        };
    }
    let _ = write_journal(&journal);
    remove_journal(archive);
    ArchiveDeletionOutcome::TrashedWholeArchive {
        archive: plan.archive_path.clone(),
        members: plan.members.len(),
        // Report the same uncompressed total the confirmation showed, not the compressed file size.
        freed_bytes: plan.freed_bytes,
    }
}

// A temp archive that cannot be deleted stays recoverable only while the journal names it.
fn remove_temp_and_journal(archive: &Path, temp: &Path) {
    if remove_file_if_exists(temp) {
        remove_journal(archive);
    }
}

fn rewrite_and_swap<F, S>(plan: &ArchiveDeletionPlan, trash: &F, swap: &S) -> Result<Option<PathBuf>, String>
where
    F: Fn(&Path) -> Result<(), String>,
    S: Fn(&Path, &Path, &Path) -> Result<(), String>,
{
    let mut journal = journal_for(&plan.archive_path);
    let temp = journal.temp.clone();
    let backup = journal.backup.clone();
    write_journal(&journal)?;

    let comment = match write_rewritten_archive(plan, &temp) {
        Ok(comment) => comment,
        Err(reason) => {
            remove_temp_and_journal(&plan.archive_path, &temp);
            return Err(reason);
        }
    };
    journal.state = JournalState::TempWritten;
    if let Err(reason) = write_journal(&journal) {
        remove_temp_and_journal(&plan.archive_path, &temp);
        return Err(reason);
    }

    if let Err(reason) = verify_rewritten_archive(plan, &temp, &comment) {
        remove_temp_and_journal(&plan.archive_path, &temp);
        return Err(reason);
    }
    journal.state = JournalState::Verified;
    if let Err(reason) = write_journal(&journal) {
        remove_temp_and_journal(&plan.archive_path, &temp);
        return Err(reason);
    }

    if let Err(reason) = swap(&plan.archive_path, &temp, &backup) {
        // Keep the journal and temp/backup when the rollback failed. The next attempt can
        // restore the archive from the backup instead of losing the only recovery record.
        if archive_opens(&plan.archive_path) {
            remove_temp_and_journal(&plan.archive_path, &temp);
        }
        return Err(reason);
    }
    journal.state = JournalState::Swapped;
    if let Err(error) = write_journal(&journal) {
        log::warn!("Cannot update the archive recovery journal after the swap: {error}");
    }

    if let Err(reason) = verify_swapped_archive(plan) {
        if fs::remove_file(&plan.archive_path).is_ok() && fs::rename(&backup, &plan.archive_path).is_ok() && archive_opens(&plan.archive_path) {
            remove_temp_and_journal(&plan.archive_path, &temp);
        }
        return Err(reason);
    }

    journal.state = JournalState::BackupTrashed;
    if let Err(error) = trash(&backup) {
        log::warn!("Cannot move the old archive to the recycle bin: {error}");
        // Keep the journal at Swapped so recovery retries the trash next time.
        journal.state = JournalState::Swapped;
        let _ = write_journal(&journal);
        return Ok(Some(backup));
    }
    let _ = write_journal(&journal);
    remove_journal(&plan.archive_path);
    Ok(None)
}

fn write_rewritten_archive(plan: &ArchiveDeletionPlan, temp: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(&plan.archive_path).map_err(|error| flc!("core_qr_archive_open_failed", path = plan.archive_path.to_string_lossy(), reason = error.to_string()))?;
    let mut archive = ZipArchive::new(file).map_err(|error| flc!("core_qr_archive_open_failed", path = plan.archive_path.to_string_lossy(), reason = error.to_string()))?;
    if archive.has_duplicate_names() {
        return Err(flc!("core_qr_archive_duplicate_names", path = plan.archive_path.to_string_lossy()));
    }
    // The archive may have been replaced between the confirmation popup and this write.
    for member in &plan.members {
        verify_member(&mut archive, member)?;
    }
    let comment = archive.comment().to_vec();
    let selected: BTreeSet<usize> = plan.members.iter().map(|member| member.index).collect();

    let output = File::create(temp).map_err(|error| flc!("core_qr_archive_remove_write_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    let mut writer = ZipWriter::new(output);
    writer
        .set_raw_comment(comment.clone().into_boxed_slice())
        .map_err(|error| flc!("core_qr_archive_remove_write_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;

    for index in 0..archive.len() {
        if selected.contains(&index) {
            continue;
        }
        let entry = archive.by_index_raw(index).map_err(|error| {
            flc!(
                "core_qr_archive_remove_write_failed",
                path = plan.archive_path.to_string_lossy(),
                reason = error.to_string()
            )
        })?;
        writer
            .raw_copy_file(entry)
            .map_err(|error| flc!("core_qr_archive_remove_write_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    }

    let output = writer
        .finish()
        .map_err(|error| flc!("core_qr_archive_remove_write_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    output
        .sync_all()
        .map_err(|error| flc!("core_qr_archive_remove_write_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    Ok(comment)
}

fn verify_rewritten_archive(plan: &ArchiveDeletionPlan, temp: &Path, expected_comment: &[u8]) -> Result<(), String> {
    let file = File::open(temp).map_err(|error| flc!("core_qr_archive_remove_verify_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    let mut rewritten = ZipArchive::new(file).map_err(|error| flc!("core_qr_archive_remove_verify_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    let source_file = File::open(&plan.archive_path).map_err(|error| {
        flc!(
            "core_qr_archive_remove_verify_failed",
            path = plan.archive_path.to_string_lossy(),
            reason = error.to_string()
        )
    })?;
    let mut source = ZipArchive::new(source_file).map_err(|error| {
        flc!(
            "core_qr_archive_remove_verify_failed",
            path = plan.archive_path.to_string_lossy(),
            reason = error.to_string()
        )
    })?;

    if rewritten.len() != plan.remaining_entries {
        return Err(flc!(
            "core_qr_archive_remove_verify_failed",
            path = temp.to_string_lossy(),
            reason = format!("expected {} entries, found {}", plan.remaining_entries, rewritten.len())
        ));
    }
    if rewritten.comment() != expected_comment {
        return Err(flc!("core_qr_archive_remove_verify_failed", path = temp.to_string_lossy(), reason = "comment changed"));
    }

    let selected: BTreeSet<usize> = plan.members.iter().map(|member| member.index).collect();
    let mut rewritten_index = 0;
    for source_index in 0..source.len() {
        if selected.contains(&source_index) {
            continue;
        }
        let source_entry = source.by_index_raw(source_index).map_err(|error| {
            flc!(
                "core_qr_archive_remove_verify_failed",
                path = plan.archive_path.to_string_lossy(),
                reason = error.to_string()
            )
        })?;
        let rewritten_entry = rewritten
            .by_index_raw(rewritten_index)
            .map_err(|error| flc!("core_qr_archive_remove_verify_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
        if !same_entry(&source_entry, &rewritten_entry) {
            return Err(flc!(
                "core_qr_archive_remove_verify_failed",
                path = temp.to_string_lossy(),
                reason = format!("entry {rewritten_index} does not match the source archive")
            ));
        }
        rewritten_index += 1;
    }
    if rewritten_index != rewritten.len() {
        return Err(flc!(
            "core_qr_archive_remove_verify_failed",
            path = temp.to_string_lossy(),
            reason = format!("compared {rewritten_index} of {} entries", rewritten.len())
        ));
    }
    Ok(())
}

fn same_entry(source: &zip::read::ZipFile<'_, File>, rewritten: &zip::read::ZipFile<'_, File>) -> bool {
    match (source.name(), rewritten.name()) {
        (Ok(source_name), Ok(rewritten_name)) => source_name == rewritten_name && source.crc32() == rewritten.crc32() && source.size() == rewritten.size(),
        _ => false,
    }
}

fn verify_swapped_archive(plan: &ArchiveDeletionPlan) -> Result<(), String> {
    let file =
        File::open(&plan.archive_path).map_err(|error| flc!("core_qr_archive_remove_swap_failed", path = plan.archive_path.to_string_lossy(), reason = error.to_string()))?;
    let archive = ZipArchive::new(file).map_err(|error| flc!("core_qr_archive_remove_swap_failed", path = plan.archive_path.to_string_lossy(), reason = error.to_string()))?;
    if archive.len() != plan.remaining_entries {
        return Err(flc!(
            "core_qr_archive_remove_swap_failed",
            path = plan.archive_path.to_string_lossy(),
            reason = format!("expected {} entries, found {}", plan.remaining_entries, archive.len())
        ));
    }
    Ok(())
}

fn swap_archives(archive: &Path, temp: &Path, backup: &Path) -> Result<(), String> {
    fs::rename(archive, backup).map_err(|error| flc!("core_qr_archive_remove_swap_failed", path = archive.to_string_lossy(), reason = error.to_string()))?;
    if let Err(error) = fs::rename(temp, archive) {
        if let Err(rollback_error) = fs::rename(backup, archive) {
            return Err(flc!(
                "core_qr_archive_remove_swap_failed",
                path = archive.to_string_lossy(),
                reason = format!("{error}; rollback failed: {rollback_error}")
            ));
        }
        return Err(flc!("core_qr_archive_remove_swap_failed", path = archive.to_string_lossy(), reason = error.to_string()));
    }
    Ok(())
}

fn modified_seconds(metadata: &fs::Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_secs())
}

#[cfg(test)]
#[path = "rewrite_recovery_tests.rs"]
mod recovery_tests;
#[cfg(test)]
#[path = "rewrite_test_helpers.rs"]
mod test_helpers;
#[cfg(test)]
#[path = "rewrite_tests.rs"]
mod tests;
