use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::job::{UpdateJob, read_job};
use super::package::{PackageProblem, extract_package};
use super::plan::GUI_EXE_NAME;
use super::process;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ApplyError {
    InvalidJob(String),
    WaitingFailed,
    Package(PackageProblem),
    Io(String),
}

impl std::fmt::Display for ApplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidJob(message) => write!(f, "invalid update job: {message}"),
            Self::WaitingFailed => write!(f, "timed out waiting for the application to close"),
            Self::Package(problem) => write!(f, "{problem}"),
            Self::Io(message) => write!(f, "file operation failed: {message}"),
        }
    }
}

fn append_log(log_path: &Path, message: &str) {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_secs());
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = writeln!(file, "[{stamp}] {message}");
    }
}

fn validate_job(job: &UpdateJob) -> Result<(), ApplyError> {
    if !job.install_dir.is_absolute() || !job.package_path.is_absolute() || !job.staging_dir.is_absolute() || !job.backup_dir.is_absolute() {
        return Err(ApplyError::InvalidJob("all paths must be absolute".to_string()));
    }
    let Some(parent) = job.install_dir.parent() else {
        return Err(ApplyError::InvalidJob("installation folder has no parent".to_string()));
    };
    let Some(folder) = job.install_dir.file_name().and_then(|name| name.to_str()) else {
        return Err(ApplyError::InvalidJob("installation folder has no name".to_string()));
    };
    if job.staging_dir.parent() != Some(parent) || job.backup_dir.parent() != Some(parent) {
        return Err(ApplyError::InvalidJob("staging and backup folders must sit next to the installation".to_string()));
    }
    let staging_name = job.staging_dir.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let backup_name = job.backup_dir.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let update_prefix = format!("{folder}.update-");
    let backup_prefix = format!("{folder}.old-");
    if !staging_name.starts_with(&update_prefix) || !backup_name.starts_with(&backup_prefix) {
        return Err(ApplyError::InvalidJob("unexpected staging or backup folder name".to_string()));
    }
    if !job.install_dir.join(GUI_EXE_NAME).is_file() {
        return Err(ApplyError::InvalidJob("the installation executable is missing".to_string()));
    }
    if !job.package_path.is_file() {
        return Err(ApplyError::InvalidJob("the downloaded package is missing".to_string()));
    }
    if job.staging_dir.exists() || job.backup_dir.exists() {
        return Err(ApplyError::InvalidJob("staging or backup folder already exists".to_string()));
    }
    Ok(())
}

fn apply_update_with<F>(job: &UpdateJob, log: &mut dyn FnMut(&str), mut rename: F) -> Result<(), ApplyError>
where
    F: FnMut(&Path, &Path) -> std::io::Result<()>,
{
    validate_job(job)?;
    log("Validating and extracting the update package");
    let source_dir = match extract_package(&job.package_path, &job.staging_dir, GUI_EXE_NAME) {
        Ok(source_dir) => source_dir,
        Err(problem) => {
            let _ = fs::remove_dir_all(&job.staging_dir);
            return Err(ApplyError::Package(problem));
        }
    };

    log("Replacing the program folder");
    if let Err(error) = rename(&job.install_dir, &job.backup_dir) {
        let _ = fs::remove_dir_all(&job.staging_dir);
        return Err(ApplyError::Io(format!("cannot rename the installation folder: {error}")));
    }
    if let Err(error) = rename(&source_dir, &job.install_dir) {
        let rollback = rename(&job.backup_dir, &job.install_dir);
        let _ = fs::remove_dir_all(&job.staging_dir);
        return Err(ApplyError::Io(match rollback {
            Ok(()) => format!("cannot move the new build into place, rolled back: {error}"),
            Err(rollback_error) => format!("cannot move the new build into place ({error}) and rollback failed ({rollback_error})"),
        }));
    }

    let old_history = job.backup_dir.join("history");
    if old_history.is_dir() {
        log("Preserving the history folder");
        let destination = job.install_dir.join("history");
        if let Err(error) = fs::rename(&old_history, &destination) {
            let _ = rename(&job.install_dir, &source_dir);
            let rollback = rename(&job.backup_dir, &job.install_dir);
            let _ = fs::remove_dir_all(&job.staging_dir);
            return Err(ApplyError::Io(match rollback {
                Ok(()) => format!("cannot preserve the history folder, rolled back: {error}"),
                Err(rollback_error) => format!("cannot preserve the history folder ({error}) and rollback failed ({rollback_error})"),
            }));
        }
    }

    if source_dir != job.staging_dir {
        let _ = fs::remove_dir_all(&job.staging_dir);
    }
    log("Update applied");
    Ok(())
}

pub(crate) fn apply_update(job: &UpdateJob, log: &mut dyn FnMut(&str)) -> Result<(), ApplyError> {
    apply_update_with(job, log, |from, to| fs::rename(from, to))
}

fn launch_app(install_dir: &Path) -> bool {
    let exe = install_dir.join(GUI_EXE_NAME);
    if !exe.is_file() {
        return false;
    }
    Command::new(&exe).current_dir(install_dir).spawn().is_ok()
}

/// Runs the hidden `--apply-update <job>` mode and returns the process exit code.
pub(crate) fn run_helper_job(job_path: &Path) -> i32 {
    let job = match read_job(job_path) {
        Ok(job) => job,
        Err(error) => {
            append_log(&job_path.parent().map_or_else(PathBuf::new, |parent| parent.join("update.log")), &error);
            return 1;
        }
    };
    let log_path = job.log_path.clone();
    let mut log = |message: &str| append_log(&log_path, message);
    log("Starting the update helper");
    if let Err(error) = validate_job(&job) {
        log(&error.to_string());
        return 1;
    }
    if !process::wait_until_released(&job.install_dir, job.parent_pid, Duration::from_secs(60)) {
        log(&ApplyError::WaitingFailed.to_string());
        let _ = launch_app(&job.install_dir);
        return 1;
    }
    match apply_update(&job, &mut log) {
        Ok(()) => {
            if launch_app(&job.install_dir) {
                log("Started the new version");
                0
            } else {
                log("The update was applied but the new version could not be started");
                1
            }
        }
        Err(error) => {
            log(&error.to_string());
            let _ = launch_app(&job.install_dir);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::io::Write;

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    fn make_package(path: &Path, entries: &[(&str, &[u8])]) {
        let file = fs::File::create(path).expect("zip");
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        for (name, data) in entries {
            writer.start_file(*name, options).expect("entry");
            writer.write_all(data).expect("write");
        }
        writer.finish().expect("finish");
    }

    fn setup() -> (tempfile::TempDir, UpdateJob, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let install = root.join("Czkawka ImgPlus");
        let updates = root.join("updates");
        fs::create_dir_all(install.join("history")).expect("install");
        fs::create_dir_all(&updates).expect("updates");
        fs::write(install.join(GUI_EXE_NAME), b"old exe").expect("old exe");
        fs::write(install.join("README.txt"), b"old readme").expect("old readme");
        fs::write(install.join("history").join("scan.json"), b"old history").expect("history");
        let package = updates.join("package.zip");
        let exe_entry = format!("Czkawka ImgPlus/{GUI_EXE_NAME}");
        make_package(
            &package,
            &[
                (exe_entry.as_str(), b"new exe".as_slice()),
                ("Czkawka ImgPlus/README.txt", b"new readme"),
                ("Czkawka ImgPlus/new-launcher.bat", b"@echo off"),
            ],
        );
        let job = UpdateJob {
            install_dir: install,
            package_path: package.clone(),
            staging_dir: root.join("Czkawka ImgPlus.update-1"),
            backup_dir: root.join("Czkawka ImgPlus.old-1"),
            log_path: updates.join("update.log"),
            from_version: "12.0.2-upstream-12.0.2".to_string(),
            to_version: "12.1.0-upstream-12.0.2".to_string(),
            parent_pid: 0,
        };
        (dir, job, package)
    }

    #[test]
    fn applies_a_package_and_preserves_history_in_the_new_folder() {
        let (_dir, job, _package) = setup();
        apply_update(&job, &mut |_| {}).expect("apply");
        assert_eq!(fs::read(job.install_dir.join(GUI_EXE_NAME)).expect("exe"), b"new exe");
        assert_eq!(fs::read(job.install_dir.join("history").join("scan.json")).expect("history"), b"old history");
        assert!(job.install_dir.join("new-launcher.bat").is_file());
        assert!(job.backup_dir.is_dir());
        assert!(!job.backup_dir.join("history").exists());
        assert!(!job.staging_dir.exists());
    }

    #[test]
    fn rolls_back_when_the_new_folder_cannot_be_moved_into_place() {
        let (_dir, job, _package) = setup();
        let calls = Cell::new(0_u32);
        let result = apply_update_with(&job, &mut |_| {}, |from, to| {
            let call = calls.get() + 1;
            calls.set(call);
            if call == 2 {
                return Err(std::io::Error::other("simulated move failure"));
            }
            fs::rename(from, to)
        });
        assert!(matches!(result, Err(ApplyError::Io(_))));
        assert_eq!(calls.get(), 3);
        assert_eq!(fs::read(job.install_dir.join(GUI_EXE_NAME)).expect("old exe"), b"old exe");
        assert_eq!(fs::read(job.install_dir.join("history").join("scan.json")).expect("history"), b"old history");
        assert!(!job.backup_dir.exists());
        assert!(!job.staging_dir.exists());
    }

    #[test]
    fn rejects_a_traversal_package_without_touching_the_installation() {
        let (_dir, job, package) = setup();
        make_package(&package, &[(GUI_EXE_NAME, b"new"), ("../escape.txt", b"evil")]);
        let result = apply_update(&job, &mut |_| {});
        assert!(matches!(result, Err(ApplyError::Package(PackageProblem::UnsafeEntry(_)))));
        assert_eq!(fs::read(job.install_dir.join(GUI_EXE_NAME)).expect("old exe"), b"old exe");
        assert!(!job.staging_dir.exists());
    }

    #[test]
    fn rejects_a_package_without_the_executable() {
        let (_dir, job, package) = setup();
        make_package(&package, &[("Czkawka ImgPlus/other.exe", b"new")]);
        let result = apply_update(&job, &mut |_| {});
        assert!(matches!(result, Err(ApplyError::Package(PackageProblem::MissingExecutable))));
        assert_eq!(fs::read(job.install_dir.join(GUI_EXE_NAME)).expect("old exe"), b"old exe");
    }

    #[test]
    fn rejects_staging_folders_outside_the_installation_parent() {
        let (_dir, mut job, _package) = setup();
        job.staging_dir = PathBuf::from("C:/work/elsewhere");
        let result = apply_update(&job, &mut |_| {});
        assert!(matches!(result, Err(ApplyError::InvalidJob(_))));
    }

    #[test]
    fn rejects_a_drive_root_installation() {
        let (_dir, mut job, _package) = setup();
        job.install_dir = PathBuf::from("C:/");
        job.staging_dir = PathBuf::from("C:/a/x.update-1");
        job.backup_dir = PathBuf::from("C:/a/x.old-1");
        let result = apply_update(&job, &mut |_| {});
        assert!(matches!(result, Err(ApplyError::InvalidJob(_))));
    }
}
