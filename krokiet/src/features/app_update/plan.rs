use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::package::{PackageProblem, inspect_package};
use super::process;
use crate::flk;

pub(crate) const GUI_EXE_NAME: &str = "czkawka-imgplus.exe";
pub(crate) const UPDATE_LOG_NAME: &str = "update.log";
const FREE_SPACE_MARGIN: u64 = 16 * 1024 * 1024;
static PROBE_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InstallBlocker {
    UnsupportedPlatform,
    NotPortableBuild,
    OtherInstanceRunning,
    InstallDirNotWritable,
    ParentDirNotWritable,
    InsufficientSpace { required: u64, available: u64 },
    PackageProblem(PackageProblem),
}

impl InstallBlocker {
    pub(crate) fn message(&self) -> String {
        match self {
            Self::UnsupportedPlatform => flk!("app_update_blocked_unsupported_platform"),
            Self::NotPortableBuild => flk!("app_update_blocked_not_portable"),
            Self::OtherInstanceRunning => flk!("app_update_blocked_other_instance"),
            Self::InstallDirNotWritable => flk!("app_update_blocked_install_dir"),
            Self::ParentDirNotWritable => flk!("app_update_blocked_parent_dir"),
            Self::InsufficientSpace { required, available } => flk!(
                "app_update_blocked_space",
                required = humansize::format_size(*required, humansize::BINARY),
                available = humansize::format_size(*available, humansize::BINARY)
            ),
            Self::PackageProblem(problem) => flk!("app_update_blocked_package", reason = problem.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InstallPlan {
    pub(crate) install_dir: PathBuf,
    pub(crate) parent_dir: PathBuf,
    pub(crate) package_path: PathBuf,
    pub(crate) staging_dir: PathBuf,
    pub(crate) backup_dir: PathBuf,
    pub(crate) log_path: PathBuf,
}

fn is_portable_executable(exe: &Path) -> bool {
    exe.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.eq_ignore_ascii_case(GUI_EXE_NAME))
}

pub(crate) fn probe_writable(directory: &Path) -> bool {
    let probe_name = format!(".czkawka-imgplus-write-probe-{}-{}", std::process::id(), PROBE_COUNTER.fetch_add(1, Ordering::Relaxed));
    let probe = directory.join(probe_name);
    let result = OpenOptions::new().write(true).create_new(true).open(&probe).and_then(|mut file| file.write_all(b"ok"));
    let _ = fs::remove_file(&probe);
    result.is_ok()
}

fn preflight_common(exe: &Path) -> Result<PathBuf, InstallBlocker> {
    if !cfg!(windows) {
        return Err(InstallBlocker::UnsupportedPlatform);
    }
    if !is_portable_executable(exe) {
        return Err(InstallBlocker::NotPortableBuild);
    }
    let Some(install_dir) = exe.parent().filter(|dir| !dir.as_os_str().is_empty()) else {
        return Err(InstallBlocker::NotPortableBuild);
    };
    if process::other_instances_running(install_dir, std::process::id()) {
        return Err(InstallBlocker::OtherInstanceRunning);
    }
    if !probe_writable(install_dir) {
        return Err(InstallBlocker::InstallDirNotWritable);
    }
    let Some(parent) = install_dir.parent() else {
        return Err(InstallBlocker::ParentDirNotWritable);
    };
    if !probe_writable(parent) {
        return Err(InstallBlocker::ParentDirNotWritable);
    }
    Ok(install_dir.to_path_buf())
}

pub(crate) fn preflight_download(exe: &Path, updates_dir: &Path, download_size: u64) -> Result<(), InstallBlocker> {
    let available = process::available_space(updates_dir).unwrap_or(u64::MAX);
    preflight_download_with_free(exe, download_size, available)
}

pub(crate) fn preflight_download_with_free(exe: &Path, download_size: u64, available: u64) -> Result<(), InstallBlocker> {
    preflight_common(exe)?;
    let required = download_size.saturating_add(FREE_SPACE_MARGIN);
    if available < required {
        return Err(InstallBlocker::InsufficientSpace { required, available });
    }
    Ok(())
}

fn unique_suffix() -> String {
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_millis());
    format!("{millis}-{}", std::process::id())
}

pub(crate) fn plan_install(exe: &Path, package_path: &Path, updates_dir: &Path) -> Result<InstallPlan, InstallBlocker> {
    let available = exe.parent().and_then(Path::parent).and_then(process::available_space).unwrap_or(u64::MAX);
    plan_install_with_free(exe, package_path, updates_dir, available)
}

pub(crate) fn plan_install_with_free(exe: &Path, package_path: &Path, updates_dir: &Path, available: u64) -> Result<InstallPlan, InstallBlocker> {
    let install_dir = preflight_common(exe)?;
    let info = inspect_package(package_path, GUI_EXE_NAME).map_err(InstallBlocker::PackageProblem)?;
    let package_size = fs::metadata(package_path)
        .map_err(|error| InstallBlocker::PackageProblem(PackageProblem::Unreadable(error.to_string())))?
        .len();
    let helper_size = fs::metadata(exe).map_or(0, |metadata| metadata.len());
    let required = package_size
        .saturating_add(info.uncompressed_bytes)
        .saturating_add(helper_size)
        .saturating_add(FREE_SPACE_MARGIN);
    if available < required {
        return Err(InstallBlocker::InsufficientSpace { required, available });
    }
    let parent_dir = install_dir.parent().map(Path::to_path_buf).ok_or(InstallBlocker::ParentDirNotWritable)?;
    let folder = install_dir.file_name().and_then(|name| name.to_str()).unwrap_or("Czkawka ImgPlus");
    let suffix = unique_suffix();
    Ok(InstallPlan {
        staging_dir: parent_dir.join(format!("{folder}.update-{suffix}")),
        backup_dir: parent_dir.join(format!("{folder}.old-{suffix}")),
        log_path: updates_dir.join(UPDATE_LOG_NAME),
        install_dir,
        parent_dir,
        package_path: package_path.to_path_buf(),
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    fn make_package(path: &Path) {
        let file = fs::File::create(path).expect("create zip");
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        writer.start_file(format!("Czkawka ImgPlus/{GUI_EXE_NAME}"), options).expect("exe");
        writer.write_all(b"MZ fake").expect("write exe");
        writer.start_file("Czkawka ImgPlus/README.txt", options).expect("readme");
        writer.write_all(b"read me").expect("write readme");
        writer.finish().expect("finish");
    }

    fn fake_portable() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let install = dir.path().join("Czkawka ImgPlus");
        let updates = dir.path().join("updates");
        fs::create_dir_all(&install).expect("install");
        fs::create_dir_all(&updates).expect("updates");
        let exe = install.join(GUI_EXE_NAME);
        fs::write(&exe, b"MZ").expect("exe");
        (dir, exe, updates)
    }

    #[test]
    fn rejects_non_portable_executables() {
        let dir = tempfile::tempdir().expect("tempdir");
        let exe = dir.path().join("krokiet.exe");
        fs::write(&exe, b"MZ").expect("exe");
        assert_eq!(preflight_common(&exe), Err(InstallBlocker::NotPortableBuild));
    }

    #[test]
    fn plans_an_install_next_to_the_install_folder() {
        let (_dir, exe, updates) = fake_portable();
        let package = updates.join("package.zip");
        make_package(&package);
        let plan = plan_install_with_free(&exe, &package, &updates, 10 * 1024 * 1024 * 1024).expect("plan");
        assert_eq!(plan.install_dir, exe.parent().expect("parent"));
        assert_eq!(plan.staging_dir.parent(), plan.install_dir.parent());
        assert_eq!(plan.backup_dir.parent(), plan.install_dir.parent());
        assert!(plan.staging_dir.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.contains(".update-")));
        assert!(plan.backup_dir.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.contains(".old-")));
        assert_eq!(plan.log_path, updates.join(UPDATE_LOG_NAME));
    }

    #[test]
    fn blocks_an_install_without_enough_space() {
        let (_dir, exe, updates) = fake_portable();
        let package = updates.join("package.zip");
        make_package(&package);
        let blocker = plan_install_with_free(&exe, &package, &updates, 1).expect_err("must block");
        assert!(matches!(blocker, InstallBlocker::InsufficientSpace { .. }));
    }

    #[test]
    fn blocks_an_install_of_a_invalid_package() {
        let (_dir, exe, updates) = fake_portable();
        let package = updates.join("package.zip");
        fs::write(&package, b"not a zip").expect("write");
        let blocker = plan_install_with_free(&exe, &package, &updates, u64::MAX).expect_err("must block");
        assert_eq!(blocker, InstallBlocker::PackageProblem(PackageProblem::NotZip));
    }

    #[test]
    fn preflight_reports_low_space_for_download() {
        let (_dir, exe, _updates) = fake_portable();
        let blocker = preflight_download_with_free(&exe, 100, 10).expect_err("must block");
        assert!(matches!(blocker, InstallBlocker::InsufficientSpace { .. }));
        preflight_download_with_free(&exe, 100, 100 * 1024 * 1024).expect("plenty of room");
    }

    #[test]
    fn rejects_a_missing_package() {
        let (_dir, exe, updates) = fake_portable();
        let blocker = plan_install_with_free(&exe, &updates.join("missing.zip"), &updates, u64::MAX).expect_err("must block");
        assert_eq!(blocker, InstallBlocker::PackageProblem(PackageProblem::Missing));
    }
}
