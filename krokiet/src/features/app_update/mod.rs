mod check;
mod checksum;
mod download;
mod flow;
mod helper;
mod http;
mod job;
mod package;
mod pending;
mod plan;
mod process;
mod release;
mod texts;
mod ui;
mod ui_controls;
mod version;

use crate::MainWindow;

/// Handles the hidden helper mode before any Slint or settings initialization.
pub(crate) fn run_helper_if_requested() -> Option<i32> {
    let job_path = job::parse_helper_args(std::env::args_os())?;
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        let _ = std::env::set_current_dir(parent);
    }
    Some(helper::run_helper_job(&job_path))
}

pub(crate) fn connect(app: &MainWindow) {
    ui::connect(app);
}

pub(crate) fn refresh_texts(app: &MainWindow) {
    texts::refresh_texts(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_flag_is_recognized_from_process_arguments() {
        let dir = tempfile::tempdir().expect("tempdir");
        let job = dir.path().join("job.json");
        let parsed = job::parse_helper_args([
            std::ffi::OsString::from("czkawka-imgplus.exe"),
            std::ffi::OsString::from(job::HELPER_FLAG),
            job.clone().into_os_string(),
        ]);
        assert_eq!(parsed, Some(job));
        assert_eq!(
            version::display_version(),
            format!("{}-upstream-{}", env!("CARGO_PKG_VERSION"), version::upstream_version())
        );
    }
}
