use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use super::check::AvailableUpdate;
use super::download::{DownloadError, download_update, fetch_expected_checksum, verify_existing_package};
use super::http::HttpTransport;
use super::job::{HELPER_FLAG, UpdateJob, write_job};
use super::pending::{PendingUpdate, clear_pending, write_pending};
use super::plan::{InstallBlocker, InstallPlan, plan_install};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DownloadedPackage {
    pub(crate) path: PathBuf,
    pub(crate) size: u64,
    pub(crate) sha256: String,
    pub(crate) version_text: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DownloadFlowOutcome {
    Ready(DownloadedPackage),
    Failed(DownloadError),
    Blocked(InstallBlocker),
}

pub(crate) fn run_download_flow(
    transport: &dyn HttpTransport,
    update: &AvailableUpdate,
    exe: &Path,
    updates_dir: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(u64, u64),
) -> DownloadFlowOutcome {
    let Some(checksum_asset) = update.checksum_asset.as_ref() else {
        return DownloadFlowOutcome::Failed(DownloadError::MissingChecksum);
    };
    let expected_sha256 = match fetch_expected_checksum(transport, checksum_asset, &update.asset.name) {
        Ok(value) => value,
        Err(error) => return DownloadFlowOutcome::Failed(error),
    };
    let path = match download_update(transport, &update.asset, &expected_sha256, updates_dir, cancel, progress) {
        Ok(path) => path,
        Err(error) => return DownloadFlowOutcome::Failed(error),
    };
    match plan_install(exe, &path, updates_dir) {
        Ok(_) => {
            let size = fs::metadata(&path).map_or(update.asset.size, |metadata| metadata.len());
            DownloadFlowOutcome::Ready(DownloadedPackage {
                path,
                size,
                sha256: expected_sha256,
                version_text: update.release.display_version.clone(),
            })
        }
        Err(blocker) => {
            if matches!(blocker, InstallBlocker::PackageProblem(_)) {
                let _ = fs::remove_file(&path);
            }
            DownloadFlowOutcome::Blocked(blocker)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedInstall {
    pub(crate) job_path: PathBuf,
    pub(crate) helper_path: PathBuf,
    pub(crate) job: UpdateJob,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PrepareError {
    Verify(DownloadError),
    Blocked(InstallBlocker),
    Io(String),
}

fn unique_suffix() -> String {
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_millis());
    format!("{millis}-{}", std::process::id())
}

pub(crate) fn prepare_install(package: &DownloadedPackage, exe: &Path, updates_dir: &Path, from_version: &str) -> Result<PreparedInstall, PrepareError> {
    verify_existing_package(&package.path, package.size, &package.sha256).map_err(PrepareError::Verify)?;
    let plan: InstallPlan = plan_install(exe, &package.path, updates_dir).map_err(PrepareError::Blocked)?;
    fs::create_dir_all(updates_dir).map_err(|error| PrepareError::Io(format!("cannot create updates folder: {error}")))?;
    let suffix = unique_suffix();
    let helper_path = updates_dir.join(format!("helper-{suffix}.exe"));
    let job_path = updates_dir.join(format!("job-{suffix}.json"));
    let job = UpdateJob {
        install_dir: plan.install_dir.clone(),
        package_path: plan.package_path.clone(),
        staging_dir: plan.staging_dir.clone(),
        backup_dir: plan.backup_dir.clone(),
        log_path: plan.log_path.clone(),
        from_version: from_version.to_string(),
        to_version: package.version_text.clone(),
        parent_pid: std::process::id(),
    };

    let prepared = (|| -> Result<(), PrepareError> {
        fs::copy(exe, &helper_path).map_err(|error| PrepareError::Io(format!("cannot copy the update helper: {error}")))?;
        write_job(&job_path, &job).map_err(PrepareError::Io)?;
        let pending = PendingUpdate {
            from: from_version.to_string(),
            to: package.version_text.clone(),
            package_path: package.path.clone(),
            backup_dir: plan.backup_dir.clone(),
            started_at: format!("unix:{}", SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())),
        };
        write_pending(updates_dir, &pending).map_err(PrepareError::Io)
    })();

    if let Err(error) = prepared {
        let _ = fs::remove_file(&job_path);
        let _ = fs::remove_file(&helper_path);
        clear_pending(updates_dir);
        return Err(error);
    }
    Ok(PreparedInstall { job_path, helper_path, job })
}

pub(crate) fn abort_prepared_install(updates_dir: &Path, prepared: &PreparedInstall) {
    clear_pending(updates_dir);
    let _ = fs::remove_file(&prepared.job_path);
    let _ = fs::remove_file(&prepared.helper_path);
}

/// Launches the copied helper detached. The caller quits the application immediately afterwards.
pub(crate) fn launch_helper(prepared: &PreparedInstall, updates_dir: &Path) -> Result<(), String> {
    let mut command = Command::new(&prepared.helper_path);
    command
        .arg(HELPER_FLAG)
        .arg(&prepared.job_path)
        .current_dir(updates_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }

    command.spawn().map(|_| ()).map_err(|error| {
        abort_prepared_install(updates_dir, prepared);
        format!("cannot start the update helper: {error}")
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::atomic::AtomicBool;

    use sha2::{Digest, Sha256};
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::super::http::{GetRequest, HttpError, HttpText, StreamRequest};
    use super::super::plan::GUI_EXE_NAME;
    use super::super::release::{CHECKSUM_ASSET_NAME, ReleaseAsset, ReleaseInfo};
    use super::super::version::ForkVersion;
    use super::*;

    const VERSION: &str = "12.1.0-upstream-12.0.2";
    const PACKAGE: &str = "czkawka-imgplus-windows-12.1.0-upstream-12.0.2-portable.zip";

    struct FakeServer {
        checksums: String,
        package: Vec<u8>,
    }

    impl HttpTransport for FakeServer {
        fn get_text(&self, request: GetRequest<'_>) -> Result<HttpText, HttpError> {
            if request.url.ends_with(CHECKSUM_ASSET_NAME) {
                return Ok(HttpText {
                    status: 200,
                    body: self.checksums.clone(),
                });
            }
            Err(HttpError::Status(404))
        }

        fn stream_to(&self, _request: StreamRequest<'_>, sink: &mut dyn Write, progress: &mut dyn FnMut(u64, u64), _cancel: &AtomicBool) -> Result<u64, HttpError> {
            let mut sent = 0_u64;
            for chunk in self.package.chunks(5) {
                sink.write_all(chunk).map_err(|error| HttpError::Storage(error.to_string()))?;
                sent += chunk.len() as u64;
                progress(sent, self.package.len() as u64);
            }
            Ok(sent)
        }
    }

    fn make_zip_bytes() -> Vec<u8> {
        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut cursor);
            let options = SimpleFileOptions::default();
            writer.start_file(format!("Czkawka ImgPlus/{GUI_EXE_NAME}"), options).expect("exe");
            writer.write_all(b"MZ new exe").expect("write");
            writer.finish().expect("finish");
        }
        cursor.into_inner()
    }

    fn sha256_hex(data: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(data);
        hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn available(package_bytes: &[u8], checksums: Option<String>) -> (AvailableUpdate, FakeServer) {
        let asset = ReleaseAsset {
            name: PACKAGE.to_string(),
            url: "https://github.com/example/repo/releases/download/tag/file.zip".to_string(),
            size: package_bytes.len() as u64,
        };
        let checksum_asset = Some(ReleaseAsset {
            name: CHECKSUM_ASSET_NAME.to_string(),
            url: "https://github.com/example/repo/releases/download/tag/SHA256SUMS.txt".to_string(),
            size: 80,
        });
        let checksums = checksums.unwrap_or_else(|| format!("{}  {PACKAGE}\n", sha256_hex(package_bytes)));
        let release = ReleaseInfo {
            fork_version: ForkVersion { major: 12, minor: 1, patch: 0 },
            display_version: VERSION.to_string(),
            page_url: "https://github.com/example/repo/releases/tag/tag".to_string(),
            notes: String::new(),
            assets: vec![asset.clone()],
        };
        (
            AvailableUpdate { release, asset, checksum_asset },
            FakeServer {
                checksums,
                package: package_bytes.to_vec(),
            },
        )
    }

    fn portable_exe() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let install = dir.path().join("Czkawka ImgPlus");
        let updates = dir.path().join("updates");
        fs::create_dir_all(&install).expect("install");
        fs::create_dir_all(&updates).expect("updates");
        let exe = install.join(GUI_EXE_NAME);
        fs::write(&exe, b"MZ old exe").expect("old exe");
        (dir, exe, updates)
    }

    #[test]
    fn full_download_flow_verifies_and_plans_the_install() {
        let package = make_zip_bytes();
        let (update, server) = available(&package, None);
        let (_dir, exe, updates) = portable_exe();
        let outcome = run_download_flow(&server, &update, &exe, &updates, &AtomicBool::new(false), |_, _| {});
        let DownloadFlowOutcome::Ready(downloaded) = outcome else {
            panic!("expected ready download, got {outcome:?}");
        };
        assert_eq!(downloaded.version_text, VERSION);
        assert_eq!(fs::read(&downloaded.path).expect("package"), package);
    }

    #[test]
    fn download_flow_rejects_a_missing_checksum_asset() {
        let package = make_zip_bytes();
        let (mut update, server) = available(&package, None);
        update.checksum_asset = None;
        let (_dir, exe, updates) = portable_exe();
        let outcome = run_download_flow(&server, &update, &exe, &updates, &AtomicBool::new(false), |_, _| {});
        assert_eq!(outcome, DownloadFlowOutcome::Failed(DownloadError::MissingChecksum));
    }

    #[test]
    fn download_flow_rejects_a_package_that_is_not_a_zip() {
        let package = b"not a zip".to_vec();
        let (update, server) = available(&package, None);
        let (_dir, exe, updates) = portable_exe();
        let outcome = run_download_flow(&server, &update, &exe, &updates, &AtomicBool::new(false), |_, _| {});
        assert!(matches!(outcome, DownloadFlowOutcome::Blocked(InstallBlocker::PackageProblem(_))));
        assert!(!updates.join(PACKAGE).exists());
    }

    #[test]
    fn prepare_install_writes_the_helper_job_and_pending_record() {
        let package = make_zip_bytes();
        let (update, server) = available(&package, None);
        let (_dir, exe, updates) = portable_exe();
        let DownloadFlowOutcome::Ready(downloaded) = run_download_flow(&server, &update, &exe, &updates, &AtomicBool::new(false), |_, _| {}) else {
            panic!("download should succeed");
        };
        let prepared = prepare_install(&downloaded, &exe, &updates, "12.0.2-upstream-12.0.2").expect("prepare");
        assert!(prepared.helper_path.is_file());
        assert!(prepared.job_path.is_file());
        assert!(updates.join("pending.json").is_file());
        assert_eq!(prepared.job.to_version, VERSION);
        assert!(
            prepared
                .job
                .backup_dir
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.contains(".old-"))
        );

        abort_prepared_install(&updates, &prepared);
        assert!(!updates.join("pending.json").exists());
        assert!(!prepared.job_path.exists());
        assert!(!prepared.helper_path.exists());
    }

    #[test]
    fn prepare_install_refuses_a_package_changed_after_download() {
        let package = make_zip_bytes();
        let (update, server) = available(&package, None);
        let (_dir, exe, updates) = portable_exe();
        let DownloadFlowOutcome::Ready(mut downloaded) = run_download_flow(&server, &update, &exe, &updates, &AtomicBool::new(false), |_, _| {}) else {
            panic!("download should succeed");
        };
        fs::write(&downloaded.path, b"tampered after download").expect("tamper");
        downloaded.size = fs::metadata(&downloaded.path).expect("metadata").len();
        let error = prepare_install(&downloaded, &exe, &updates, "12.0.2-upstream-12.0.2").expect_err("must refuse");
        assert_eq!(error, PrepareError::Verify(DownloadError::ChecksumMismatch));
        assert!(!updates.join("pending.json").exists());
    }
}
