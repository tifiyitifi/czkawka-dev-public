use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use czkawka_core::common::config_cache_path::get_config_cache_path;
use log::{info, warn};
use slint::ComponentHandle;

use super::check::{AvailableUpdate, CheckOutcome, check_for_update};
use super::flow::{DownloadFlowOutcome, DownloadedPackage, run_download_flow};
use super::http::UreqTransport;
use super::pending::take_previous_report;
use super::plan::{InstallBlocker, preflight_download};
use super::release::{repository_releases_url, update_repo};
use super::texts::{download_error_text, failure_text, progress_text, refresh_texts, truncate_notes};
use super::ui_controls::{connect_dismiss, connect_dismiss_report, connect_install, connect_open_release_page};
use super::version::{current_fork_version, display_version};
use crate::{MainWindow, UpdateCallabler, UpdateState, flk};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

pub(super) struct UpdateLease {
    _file: File,
}

#[derive(Default)]
pub(super) struct Session {
    pub(super) busy: bool,
    pub(super) cancel: Option<Arc<AtomicBool>>,
    pub(super) lease: Option<UpdateLease>,
    pub(super) available: Option<AvailableUpdate>,
    pub(super) downloaded: Option<DownloadedPackage>,
    pub(super) release_url: Option<String>,
}

impl Session {
    pub(super) fn lock(session: &Mutex<Self>) -> std::sync::MutexGuard<'_, Self> {
        session.lock().expect("app update session lock poisoned")
    }
}

pub(super) fn acquire_lease(updates_dir: &Path) -> Option<UpdateLease> {
    fs::create_dir_all(updates_dir).ok()?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(updates_dir.join("update.lock"))
        .ok()?;
    file.try_lock().ok()?;
    Some(UpdateLease { _file: file })
}

pub(crate) fn updates_directory() -> Option<PathBuf> {
    let cache_folder = get_config_cache_path()?.cache_folder;
    let is_cache_folder = cache_folder
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("cache"));
    let base = if is_cache_folder { cache_folder.parent() } else { None };
    Some(base.unwrap_or(&cache_folder).join("updates"))
}

pub(super) fn post(weak: &slint::Weak<MainWindow>, callback: impl FnOnce(&MainWindow) + Send + 'static) {
    if let Err(error) = weak.upgrade_in_event_loop(move |app| callback(&app)) {
        warn!("Could not deliver update UI state: {error}");
    }
}

fn cleanup_stale_update_files(updates_dir: &Path) {
    let Ok(entries) = fs::read_dir(updates_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let is_old_helper = name.starts_with("helper-") && name.ends_with(".exe");
        let is_old_job = name.starts_with("job-") && name.ends_with(".json");
        if is_old_helper || is_old_job {
            let _ = fs::remove_file(path);
        }
    }
}

fn report_previous_update(app: &MainWindow) {
    let Some(updates_dir) = updates_directory() else {
        return;
    };
    let Some(exe) = std::env::current_exe().ok() else {
        return;
    };
    let Some(install_dir) = exe.parent() else {
        return;
    };
    let Some(current) = current_fork_version() else {
        return;
    };
    if let Some(report) = take_previous_report(&updates_dir, install_dir, current) {
        let text = if report.applied {
            info!("Previous update applied: {} -> {}", report.pending.from, report.pending.to);
            flk!("app_update_report_applied", from = report.pending.from, to = report.pending.to)
        } else {
            warn!("Previous update did not apply: {} -> {}", report.pending.from, report.pending.to);
            flk!("app_update_report_not_applied", from = report.pending.from, to = report.pending.to)
        };
        let state = app.global::<UpdateState>();
        state.set_report_text(text.into());
        state.set_report_visible(true);
    }
    cleanup_stale_update_files(&updates_dir);
}

pub(super) fn current_exe() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

pub(crate) fn connect(app: &MainWindow) {
    refresh_texts(app);
    {
        let state = app.global::<UpdateState>();
        state.set_app_version(display_version().into());
        state.set_configured(update_repo().is_some());
        state.set_status_text(flk!("app_update_status_ready_to_check").into());
    }
    report_previous_update(app);

    let session = Arc::new(Mutex::new(Session::default()));
    connect_check(app, Arc::clone(&session));
    connect_download(app, Arc::clone(&session));
    connect_cancel(app, Arc::clone(&session));
    connect_install(app, Arc::clone(&session));
    connect_dismiss(app, Arc::clone(&session));
    connect_open_release_page(app, Arc::clone(&session));
    connect_dismiss_report(app);
}

fn set_repo_release_page(app: &MainWindow, session: &Arc<Mutex<Session>>) {
    let url = update_repo().map(repository_releases_url);
    let mut guard = Session::lock(session);
    guard.release_url = url;
    let available = guard.release_url.is_some();
    drop(guard);
    app.global::<UpdateState>().set_release_page_available(available);
}

fn handle_check_outcome(app: &MainWindow, session: &Arc<Mutex<Session>>, outcome: CheckOutcome) {
    let state = app.global::<UpdateState>();
    state.set_checking(false);
    state.set_available(false);
    state.set_downloaded(false);
    state.set_can_download(false);
    state.set_can_install(false);
    state.set_notes_text("".into());
    state.set_release_page_available(false);
    {
        let mut guard = Session::lock(session);
        guard.busy = false;
        guard.available = None;
        guard.downloaded = None;
        guard.release_url = None;
    }
    match outcome {
        CheckOutcome::NotConfigured => {
            state.set_status_text(flk!("app_update_status_not_configured").into());
        }
        CheckOutcome::NoRelease => {
            state.set_status_text(flk!("app_update_status_no_release").into());
            set_repo_release_page(app, session);
        }
        CheckOutcome::UpToDate { version } => {
            state.set_status_text(flk!("app_update_status_up_to_date", version = version).into());
            set_repo_release_page(app, session);
        }
        CheckOutcome::Ahead { current, latest } => {
            state.set_status_text(flk!("app_update_status_ahead", current = current, latest = latest).into());
            set_repo_release_page(app, session);
        }
        CheckOutcome::Failed(failure) => {
            warn!("Update check failed: {:?} {:?}", failure.reason, failure.detail);
            state.set_status_text(failure_text(&failure).into());
            if update_repo().is_some() {
                set_repo_release_page(app, session);
            }
        }
        CheckOutcome::Available(update) => {
            let version = update.release.display_version.clone();
            let mut status = flk!("app_update_status_available", version = version);
            let mut can_download = false;
            match (current_exe(), updates_directory()) {
                (Some(exe), Some(updates_dir)) => match preflight_download(&exe, &updates_dir, update.asset.size) {
                    Ok(()) => can_download = true,
                    Err(blocker) => status = format!("{status}\n{}", blocker.message()),
                },
                _ => status = format!("{status}\n{}", InstallBlocker::NotPortableBuild.message()),
            }
            info!("Update available: {}", update.release.display_version);
            state.set_status_text(status.into());
            state.set_notes_text(truncate_notes(&update.release.notes).into());
            state.set_available(true);
            state.set_can_download(can_download);
            state.set_release_page_available(true);
            let mut guard = Session::lock(session);
            guard.release_url = Some(update.release.page_url.clone());
            guard.available = Some(update);
        }
    }
}

fn connect_check(app: &MainWindow, session: Arc<Mutex<Session>>) {
    let weak = app.as_weak();
    app.global::<UpdateCallabler>().on_check_for_update(move || {
        {
            let mut guard = Session::lock(&session);
            if guard.busy {
                return;
            }
            guard.busy = true;
            guard.available = None;
            guard.downloaded = None;
            guard.cancel = None;
        }
        let Some(app) = weak.upgrade() else {
            return;
        };
        {
            let state = app.global::<UpdateState>();
            state.set_checking(true);
            state.set_downloading(false);
            state.set_downloaded(false);
            state.set_available(false);
            state.set_can_download(false);
            state.set_can_install(false);
            state.set_release_page_available(false);
            state.set_notes_text("".into());
            state.set_progress(0.0);
            state.set_progress_text("".into());
            state.set_status_text(flk!("app_update_status_checking").into());
        }
        let weak_worker = weak.clone();
        let session_worker = Arc::clone(&session);
        thread::spawn(move || {
            let transport = UreqTransport;
            let outcome = check_for_update(&transport);
            post(&weak_worker, move |app| {
                handle_check_outcome(app, &session_worker, outcome);
            });
        });
    });
}

fn handle_download_outcome(app: &MainWindow, session: &Arc<Mutex<Session>>, outcome: DownloadFlowOutcome) {
    let state = app.global::<UpdateState>();
    state.set_downloading(false);
    state.set_progress_text("".into());
    {
        let mut guard = Session::lock(session);
        guard.busy = false;
        guard.cancel = None;
        guard.lease = None;
    }
    match outcome {
        DownloadFlowOutcome::Ready(downloaded) => {
            state.set_available(false);
            state.set_downloaded(true);
            state.set_can_download(false);
            state.set_can_install(true);
            let version = downloaded.version_text.clone();
            state.set_status_text(flk!("app_update_status_ready", version = version).into());
            let mut guard = Session::lock(session);
            guard.downloaded = Some(downloaded);
        }
        DownloadFlowOutcome::Failed(error) => {
            warn!("Update download failed: {error}");
            state.set_downloaded(false);
            state.set_can_install(false);
            state.set_status_text(download_error_text(&error).into());
        }
        DownloadFlowOutcome::Blocked(blocker) => {
            warn!("Downloaded update cannot be installed: {blocker:?}");
            state.set_downloaded(false);
            state.set_can_install(false);
            state.set_status_text(format!("{}\n{}", flk!("app_update_status_download_complete_blocked"), blocker.message()).into());
        }
    }
}

fn connect_download(app: &MainWindow, session: Arc<Mutex<Session>>) {
    let weak = app.as_weak();
    app.global::<UpdateCallabler>().on_download_and_install(move || {
        let update = {
            let mut guard = Session::lock(&session);
            if guard.busy {
                return;
            }
            let Some(update) = guard.available.clone() else {
                return;
            };
            let Some(exe) = current_exe() else {
                return;
            };
            let Some(updates_dir) = updates_directory() else {
                return;
            };
            if let Err(blocker) = preflight_download(&exe, &updates_dir, update.asset.size) {
                guard.busy = false;
                if let Some(app) = weak.upgrade() {
                    app.global::<UpdateState>().set_status_text(blocker.message().into());
                }
                return;
            }
            let Some(lease) = acquire_lease(&updates_dir) else {
                if let Some(app) = weak.upgrade() {
                    app.global::<UpdateState>().set_status_text(flk!("app_update_status_update_busy").into());
                }
                return;
            };
            guard.busy = true;
            guard.cancel = Some(Arc::new(AtomicBool::new(false)));
            guard.lease = Some(lease);
            guard.downloaded = None;
            update
        };
        let cancel = {
            let guard = Session::lock(&session);
            guard.cancel.clone().unwrap_or_else(|| Arc::new(AtomicBool::new(false)))
        };
        let Some(app) = weak.upgrade() else {
            return;
        };
        {
            let state = app.global::<UpdateState>();
            state.set_downloading(true);
            state.set_downloaded(false);
            state.set_can_install(false);
            state.set_available(true);
            state.set_progress(0.0);
            state.set_progress_text("".into());
            state.set_status_text(flk!("app_update_status_downloading").into());
        }
        let weak_worker = weak.clone();
        let session_worker = Arc::clone(&session);
        let weak_progress = weak.clone();
        thread::spawn(move || {
            let Some(exe) = current_exe() else {
                return;
            };
            let Some(updates_dir) = updates_directory() else {
                return;
            };
            let transport = UreqTransport;
            let mut last_update = Instant::now() - PROGRESS_INTERVAL;
            let mut progress = move |received: u64, total: u64| {
                let now = Instant::now();
                let finished = total > 0 && received >= total;
                if !finished && now.duration_since(last_update) < PROGRESS_INTERVAL {
                    return;
                }
                last_update = now;
                let fraction = if total > 0 { (received as f64 / total as f64).clamp(0.0, 1.0) as f32 } else { 0.0 };
                let text = progress_text(received, total);
                let weak_progress = weak_progress.clone();
                post(&weak_progress, move |app| {
                    let state = app.global::<UpdateState>();
                    state.set_progress(fraction);
                    state.set_progress_text(text.into());
                });
            };
            let outcome = run_download_flow(&transport, &update, &exe, &updates_dir, &cancel, &mut progress);
            post(&weak_worker, move |app| {
                handle_download_outcome(app, &session_worker, outcome);
            });
        });
    });
}

fn connect_cancel(app: &MainWindow, session: Arc<Mutex<Session>>) {
    app.global::<UpdateCallabler>().on_cancel_download(move || {
        let guard = Session::lock(&session);
        if let Some(cancel) = &guard.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    });
}
