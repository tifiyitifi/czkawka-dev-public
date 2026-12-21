use std::cmp::Ordering;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::version::{ForkVersion, pending_fork_version};

pub(crate) const PENDING_FILE_NAME: &str = "pending.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct PendingUpdate {
    pub(crate) from: String,
    pub(crate) to: String,
    pub(crate) package_path: PathBuf,
    pub(crate) backup_dir: PathBuf,
    pub(crate) started_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreviousReport {
    pub(crate) pending: PendingUpdate,
    pub(crate) applied: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PendingOutcome {
    Applied,
    NotApplied,
}

pub(crate) fn pending_outcome(running: ForkVersion, pending_to: &str) -> PendingOutcome {
    let Some(target) = pending_fork_version(pending_to) else {
        return PendingOutcome::NotApplied;
    };
    if running.cmp(&target) != Ordering::Less {
        PendingOutcome::Applied
    } else {
        PendingOutcome::NotApplied
    }
}

fn lexical_absolute(path: &Path) -> Option<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    return None;
                }
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Some(normalized)
}

pub(crate) fn is_inside_directory(path: &Path, directory: &Path) -> bool {
    let (Some(path), Some(directory)) = (lexical_absolute(path), lexical_absolute(directory)) else {
        return false;
    };
    let path_text = path.to_string_lossy().to_ascii_lowercase();
    let directory_text = directory.to_string_lossy().to_ascii_lowercase();
    let trimmed = directory_text.trim_end_matches(['/', '\\']);
    path_text.starts_with(&format!("{trimmed}/")) || path_text.starts_with(&format!("{trimmed}\\"))
}

pub(crate) fn is_backup_for_install(backup: &Path, install_dir: &Path) -> bool {
    let (Some(backup), Some(install)) = (lexical_absolute(backup), lexical_absolute(install_dir)) else {
        return false;
    };
    if backup.parent() != install.parent() {
        return false;
    }
    let Some(folder) = install.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let Some(name) = backup.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    name.to_ascii_lowercase().starts_with(&format!("{}.old-", folder.to_ascii_lowercase()))
}

pub(crate) fn pending_path(updates_dir: &Path) -> PathBuf {
    updates_dir.join(PENDING_FILE_NAME)
}

pub(crate) fn write_pending(updates_dir: &Path, pending: &PendingUpdate) -> Result<(), String> {
    fs::create_dir_all(updates_dir).map_err(|error| format!("cannot create updates folder: {error}"))?;
    let json = serde_json::to_vec_pretty(pending).map_err(|error| format!("cannot encode pending update: {error}"))?;
    let target = pending_path(updates_dir);
    let temp = updates_dir.join(format!("{PENDING_FILE_NAME}.tmp"));
    fs::write(&temp, json).map_err(|error| format!("cannot write pending update: {error}"))?;
    if target.exists() {
        fs::remove_file(&target).map_err(|error| format!("cannot replace pending update: {error}"))?;
    }
    fs::rename(&temp, &target).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("cannot publish pending update: {error}")
    })
}

pub(crate) fn clear_pending(updates_dir: &Path) {
    let _ = fs::remove_file(pending_path(updates_dir));
}

pub(crate) fn read_pending(updates_dir: &Path) -> Option<PendingUpdate> {
    let path = pending_path(updates_dir);
    let raw = fs::read_to_string(&path).ok()?;
    match serde_json::from_str::<PendingUpdate>(&raw) {
        Ok(pending) if !pending.to.trim().is_empty() => Some(pending),
        _ => {
            let _ = fs::remove_file(&path);
            None
        }
    }
}

fn remove_applied_artifacts(pending: &PendingUpdate, updates_dir: &Path, install_dir: &Path) {
    if is_inside_directory(&pending.package_path, updates_dir) {
        let _ = fs::remove_file(&pending.package_path);
    }
    if is_backup_for_install(&pending.backup_dir, install_dir) {
        let _ = fs::remove_dir_all(&pending.backup_dir);
    }
}

/// Reads and consumes the pending record, reporting whether the new version started.
pub(crate) fn take_previous_report(updates_dir: &Path, install_dir: &Path, running: ForkVersion) -> Option<PreviousReport> {
    let pending = read_pending(updates_dir)?;
    clear_pending(updates_dir);
    let applied = pending_outcome(running, &pending.to) == PendingOutcome::Applied;
    if applied {
        remove_applied_artifacts(&pending, updates_dir, install_dir);
    }
    Some(PreviousReport { pending, applied })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(backup: PathBuf, package: PathBuf) -> PendingUpdate {
        PendingUpdate {
            from: "12.0.2-upstream-12.0.2".to_string(),
            to: "12.1.0-upstream-12.0.2".to_string(),
            package_path: package,
            backup_dir: backup,
            started_at: "2026-12-21T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn outcome_compares_the_fork_version_only() {
        let running = ForkVersion { major: 12, minor: 1, patch: 0 };
        assert_eq!(pending_outcome(running, "12.1.0-upstream-12.0.2"), PendingOutcome::Applied);
        assert_eq!(pending_outcome(running, "12.1.0-upstream-12.9.9"), PendingOutcome::Applied);
        assert_eq!(pending_outcome(running, "12.2.0-upstream-12.0.2"), PendingOutcome::NotApplied);
        assert_eq!(pending_outcome(running, "garbage"), PendingOutcome::NotApplied);
    }

    #[test]
    fn round_trips_and_consumes_pending_records() {
        let dir = tempfile::tempdir().expect("tempdir");
        let updates = dir.path().join("updates");
        let install = dir.path().join("Czkawka ImgPlus");
        let package = updates.join("package.zip");
        let backup = dir.path().join("Czkawka ImgPlus.old-20261221-000000-1");
        fs::create_dir_all(&updates).expect("updates");
        fs::create_dir_all(&install).expect("install");
        fs::write(&package, b"zip").expect("package");
        fs::create_dir_all(backup.join("history")).expect("backup");
        fs::write(backup.join("history").join("old.json"), b"{}").expect("history");
        let pending = sample(backup.clone(), package.clone());
        write_pending(&updates, &pending).expect("write");
        assert_eq!(read_pending(&updates), Some(pending));

        let running = ForkVersion { major: 12, minor: 1, patch: 0 };
        let report = take_previous_report(&updates, &install, running).expect("report");
        assert!(report.applied);
        assert!(!pending_path(&updates).exists());
        assert!(!package.exists());
        assert!(!backup.exists());
        assert!(take_previous_report(&updates, &install, running).is_none());
    }

    #[test]
    fn failed_update_keeps_package_and_backup() {
        let dir = tempfile::tempdir().expect("tempdir");
        let updates = dir.path().join("updates");
        let install = dir.path().join("Czkawka ImgPlus");
        let package = updates.join("package.zip");
        let backup = dir.path().join("Czkawka ImgPlus.old-20261221-000000-2");
        fs::create_dir_all(&updates).expect("updates");
        fs::create_dir_all(&install).expect("install");
        fs::write(&package, b"zip").expect("package");
        fs::create_dir_all(&backup).expect("backup");
        write_pending(&updates, &sample(backup.clone(), package.clone())).expect("write");
        let running = ForkVersion { major: 12, minor: 0, patch: 2 };
        let report = take_previous_report(&updates, &install, running).expect("report");
        assert!(!report.applied);
        assert!(package.exists());
        assert!(backup.exists());
    }

    #[test]
    fn removes_corrupt_pending_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let updates = dir.path().join("updates");
        fs::create_dir_all(&updates).expect("updates");
        fs::write(pending_path(&updates), b"not json").expect("write");
        assert!(read_pending(&updates).is_none());
        assert!(!pending_path(&updates).exists());
    }

    #[test]
    fn refuses_to_delete_files_outside_the_allowed_directories() {
        let dir = tempfile::tempdir().expect("tempdir");
        let updates = dir.path().join("updates");
        let install = dir.path().join("Czkawka ImgPlus");
        let outside = dir.path().join("outside.txt");
        fs::create_dir_all(&updates).expect("updates");
        fs::create_dir_all(&install).expect("install");
        fs::write(&outside, b"keep").expect("outside");
        let backup = dir.path().join("other.old-20261221-000000-3");
        fs::create_dir_all(&backup).expect("backup");
        write_pending(&updates, &sample(backup.clone(), outside.clone())).expect("write");
        let running = ForkVersion { major: 12, minor: 1, patch: 0 };
        let report = take_previous_report(&updates, &install, running).expect("report");
        assert!(report.applied);
        assert!(outside.exists());
        assert!(backup.exists());
    }

    #[test]
    fn checks_directory_containment_without_filesystem_lookups() {
        assert!(is_inside_directory(Path::new("C:/work/app/updates/a.zip"), Path::new("C:/work/app/updates")));
        assert!(!is_inside_directory(Path::new("C:/work/app/updates-evil/a.zip"), Path::new("C:/work/app/updates")));
        assert!(!is_inside_directory(Path::new("C:/work/app/updates/../secret.txt"), Path::new("C:/work/app/updates")));
    }
}
