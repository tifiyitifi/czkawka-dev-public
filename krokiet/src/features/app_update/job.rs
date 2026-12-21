use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub(crate) const HELPER_FLAG: &str = "--apply-update";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct UpdateJob {
    pub(crate) install_dir: PathBuf,
    pub(crate) package_path: PathBuf,
    pub(crate) staging_dir: PathBuf,
    pub(crate) backup_dir: PathBuf,
    pub(crate) log_path: PathBuf,
    pub(crate) from_version: String,
    pub(crate) to_version: String,
    pub(crate) parent_pid: u32,
}

pub(crate) fn parse_helper_args(args: impl IntoIterator<Item = OsString>) -> Option<PathBuf> {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == HELPER_FLAG {
            return args.next().map(PathBuf::from);
        }
    }
    None
}

pub(crate) fn write_job(path: &Path, job: &UpdateJob) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(job).map_err(|error| format!("cannot encode update job: {error}"))?;
    fs::write(path, json).map_err(|error| format!("cannot write update job: {error}"))
}

pub(crate) fn read_job(path: &Path) -> Result<UpdateJob, String> {
    let raw = fs::read_to_string(path).map_err(|error| format!("cannot read update job: {error}"))?;
    serde_json::from_str(&raw).map_err(|error| format!("cannot parse update job: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_helper_flag_and_job_path() {
        let args = vec![
            OsString::from("czkawka-imgplus.exe"),
            OsString::from("--apply-update"),
            OsString::from("C:/work/updates/job.json"),
        ];
        assert_eq!(parse_helper_args(args), Some(PathBuf::from("C:/work/updates/job.json")));
        assert_eq!(parse_helper_args(vec![OsString::from("czkawka-imgplus.exe")]), None);
        assert_eq!(parse_helper_args(vec![OsString::from("--apply-update")]), None);
    }

    #[test]
    fn round_trips_a_job_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("job.json");
        let job = UpdateJob {
            install_dir: dir.path().join("install"),
            package_path: dir.path().join("package.zip"),
            staging_dir: dir.path().join("install.update-1"),
            backup_dir: dir.path().join("install.old-1"),
            log_path: dir.path().join("update.log"),
            from_version: "12.0.2-upstream-12.0.2".to_string(),
            to_version: "12.1.0-upstream-12.0.2".to_string(),
            parent_pid: 42,
        };
        write_job(&path, &job).expect("write");
        assert_eq!(read_job(&path).expect("read"), job);
    }
}
