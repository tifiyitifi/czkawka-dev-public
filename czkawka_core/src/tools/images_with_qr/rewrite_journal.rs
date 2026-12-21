use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::common::fs_ops::trash_delete;
use crate::flc;

pub(super) const JOURNAL_SUFFIX: &str = ".czkjournal.json";
pub(super) const TEMP_PREFIX: &str = ".czknew-";
pub(super) const BACKUP_PREFIX: &str = ".czkold-";
pub(super) const JOURNAL_VERSION: u32 = 1;

static OPERATION_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveRecovery {
    Nothing,
    RestoredOriginal { archive: PathBuf },
    KeptRewrittenArchive { archive: PathBuf },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum JournalState {
    Planned,
    TempWritten,
    Verified,
    Swapped,
    BackupTrashed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct ArchiveJournal {
    pub(super) version: u32,
    pub(super) state: JournalState,
    pub(super) original: PathBuf,
    pub(super) temp: PathBuf,
    pub(super) backup: PathBuf,
}

pub(super) fn journal_for(original: &Path) -> ArchiveJournal {
    ArchiveJournal {
        version: JOURNAL_VERSION,
        state: JournalState::Planned,
        original: original.to_path_buf(),
        temp: unique_sibling(original, TEMP_PREFIX),
        backup: unique_sibling(original, BACKUP_PREFIX),
    }
}

pub(super) fn journal_path(archive: &Path) -> PathBuf {
    let mut name = archive.as_os_str().to_os_string();
    name.push(JOURNAL_SUFFIX);
    PathBuf::from(name)
}

/// The archive a journal belongs to, or `None` when the name is not a journal.
pub(super) fn archive_from_journal_path(journal: &Path) -> Option<PathBuf> {
    let name = journal.file_name()?.to_string_lossy();
    let archive = name.strip_suffix(JOURNAL_SUFFIX)?;
    (!archive.is_empty()).then(|| journal.with_file_name(archive))
}

pub(super) fn write_journal(journal: &ArchiveJournal) -> Result<(), String> {
    let path = journal_path(&journal.original);
    let temp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(journal).map_err(|error| flc!("core_qr_archive_remove_journal_failed", path = path.to_string_lossy(), reason = error.to_string()))?;
    let mut file = File::create(&temp).map_err(|error| flc!("core_qr_archive_remove_journal_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    file.write_all(&bytes)
        .map_err(|error| flc!("core_qr_archive_remove_journal_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    file.sync_all()
        .map_err(|error| flc!("core_qr_archive_remove_journal_failed", path = temp.to_string_lossy(), reason = error.to_string()))?;
    drop(file);
    // A crash mid-write must leave the previous journal readable, not a truncated JSON file.
    fs::rename(&temp, &path).map_err(|error| flc!("core_qr_archive_remove_journal_failed", path = path.to_string_lossy(), reason = error.to_string()))
}

pub(super) fn remove_journal(archive: &Path) {
    remove_file_if_exists(&journal_path(archive));
}

pub fn recover_archive(archive: &Path) -> Result<ArchiveRecovery, String> {
    recover_archive_with(archive, &|path| trash_delete(path))
}

pub(super) fn recover_archive_with<F>(archive: &Path, trash: &F) -> Result<ArchiveRecovery, String>
where
    F: Fn(&Path) -> Result<(), String>,
{
    let journal_path = journal_path(archive);
    if !journal_path.exists() {
        return Ok(ArchiveRecovery::Nothing);
    }
    let journal = read_journal(&journal_path)?;
    let original_exists = journal.original.exists();
    let original_opens = archive_opens(&journal.original);

    remove_file_if_exists(&journal.temp);

    if !original_exists {
        if journal.backup.exists() {
            fs::rename(&journal.backup, &journal.original).map_err(|error| {
                flc!(
                    "core_qr_archive_remove_restore_failed",
                    path = journal.original.to_string_lossy(),
                    reason = error.to_string()
                )
            })?;
            remove_journal(&journal.original);
            return Ok(ArchiveRecovery::RestoredOriginal { archive: journal.original });
        }
        remove_journal(&journal.original);
        return Ok(ArchiveRecovery::Nothing);
    }

    if !journal.backup.exists() {
        remove_journal(&journal.original);
        return Ok(ArchiveRecovery::Nothing);
    }

    if original_opens {
        trash(&journal.backup).map_err(|error| flc!("core_qr_archive_remove_trash_failed", path = journal.backup.to_string_lossy(), reason = error))?;
        remove_journal(&journal.original);
        Ok(ArchiveRecovery::KeptRewrittenArchive { archive: journal.original })
    } else {
        let backup_opens = archive_opens(&journal.backup);
        remove_file_if_exists(&journal.original);
        fs::rename(&journal.backup, &journal.original).map_err(|error| {
            flc!(
                "core_qr_archive_remove_restore_failed",
                path = journal.original.to_string_lossy(),
                reason = error.to_string()
            )
        })?;
        remove_journal(&journal.original);
        if !backup_opens {
            return Err(flc!(
                "core_qr_archive_remove_restore_failed",
                path = journal.original.to_string_lossy(),
                reason = "the restored backup does not open"
            ));
        }
        Ok(ArchiveRecovery::RestoredOriginal { archive: journal.original })
    }
}

fn read_journal(path: &Path) -> Result<ArchiveJournal, String> {
    let bytes = fs::read(path).map_err(|error| flc!("core_qr_archive_remove_journal_failed", path = path.to_string_lossy(), reason = error.to_string()))?;
    let journal: ArchiveJournal =
        serde_json::from_slice(&bytes).map_err(|error| flc!("core_qr_archive_remove_journal_failed", path = path.to_string_lossy(), reason = error.to_string()))?;
    if journal.version != JOURNAL_VERSION {
        return Err(flc!(
            "core_qr_archive_remove_journal_failed",
            path = path.to_string_lossy(),
            reason = "unsupported journal version"
        ));
    }
    Ok(journal)
}

pub(super) fn archive_opens(path: &Path) -> bool {
    File::open(path).ok().and_then(|file| ZipArchive::new(file).ok()).is_some()
}

fn unique_sibling(archive: &Path, prefix: &str) -> PathBuf {
    let mut name = archive.file_name().map_or_else(|| OsString::from("archive.zip"), |name| name.to_os_string());
    name.push(prefix);
    name.push(std::process::id().to_string());
    name.push("-");
    name.push(OPERATION_COUNTER.fetch_add(1, Ordering::Relaxed).to_string());

    let mut path = archive.to_path_buf();
    path.set_file_name(name);
    path
}

pub(super) fn remove_file_if_exists(path: &Path) -> bool {
    match fs::remove_file(path) {
        Ok(()) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        Err(error) => {
            log::warn!("Cannot remove \"{}\": {error}", path.display());
            false
        }
    }
}
