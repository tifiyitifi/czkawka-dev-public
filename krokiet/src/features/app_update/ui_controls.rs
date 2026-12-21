use std::sync::{Arc, Mutex};
use std::{fs, thread};

use log::{error, info, warn};
use slint::ComponentHandle;

use super::flow::{PrepareError, launch_helper, prepare_install};
use super::texts::download_error_text;
use super::ui::{Session, acquire_lease, current_exe, post, updates_directory};
use super::version::display_version;
use crate::{MainWindow, UpdateCallabler, UpdateState, flk};

pub(super) fn handle_install_outcome(app: &MainWindow, session: &Arc<Mutex<Session>>, result: Result<(), String>, clear_downloaded: bool) {
    if let Err(message) = result {
        let state = app.global::<UpdateState>();
        state.set_status_text(flk!("app_update_status_install_failed", reason = message).into());
        let mut guard = Session::lock(session);
        guard.busy = false;
        guard.lease = None;
        if clear_downloaded {
            guard.downloaded = None;
            state.set_downloaded(false);
            state.set_can_install(false);
            state.set_available(false);
        }
        return;
    }
    info!("Update helper started, closing the application");
    app.global::<UpdateState>().set_status_text(flk!("app_update_status_installing").into());
    if let Err(error) = slint::quit_event_loop() {
        error!("Could not stop the Slint event loop for the update: {error}");
        let state = app.global::<UpdateState>();
        state.set_status_text(flk!("app_update_status_install_failed", reason = error.to_string()).into());
        let mut guard = Session::lock(session);
        guard.busy = false;
        guard.lease = None;
    }
}

pub(super) fn connect_install(app: &MainWindow, session: Arc<Mutex<Session>>) {
    let weak = app.as_weak();
    app.global::<UpdateCallabler>().on_install_now(move || {
        let downloaded = {
            let mut guard = Session::lock(&session);
            if guard.busy {
                return;
            }
            let Some(downloaded) = guard.downloaded.clone() else {
                return;
            };
            let Some(updates_dir) = updates_directory() else {
                return;
            };
            if guard.lease.is_none() {
                let Some(lease) = acquire_lease(&updates_dir) else {
                    if let Some(app) = weak.upgrade() {
                        app.global::<UpdateState>().set_status_text(flk!("app_update_status_update_busy").into());
                    }
                    return;
                };
                guard.lease = Some(lease);
            }
            guard.busy = true;
            downloaded
        };
        let Some(app) = weak.upgrade() else {
            return;
        };
        app.global::<UpdateState>().set_status_text(flk!("app_update_status_installing_prepare").into());
        let weak_worker = weak.clone();
        let session_worker = Arc::clone(&session);
        thread::spawn(move || {
            let Some(exe) = current_exe() else {
                post(&weak_worker, move |app| {
                    handle_install_outcome(app, &session_worker, Err("cannot resolve the executable path".to_string()), false);
                });
                return;
            };
            let Some(updates_dir) = updates_directory() else {
                post(&weak_worker, move |app| {
                    handle_install_outcome(app, &session_worker, Err("cannot resolve the updates folder".to_string()), false);
                });
                return;
            };
            let mut clear_downloaded = false;
            let result = match prepare_install(&downloaded, &exe, &updates_dir, &display_version()) {
                Ok(prepared) => launch_helper(&prepared, &updates_dir),
                Err(PrepareError::Verify(error)) => {
                    let _ = fs::remove_file(&downloaded.path);
                    clear_downloaded = true;
                    Err(download_error_text(&error))
                }
                Err(PrepareError::Blocked(blocker)) => Err(blocker.message()),
                Err(PrepareError::Io(message)) => Err(message),
            };
            post(&weak_worker, move |app| {
                handle_install_outcome(app, &session_worker, result, clear_downloaded);
            });
        });
    });
}

pub(super) fn connect_dismiss(app: &MainWindow, session: Arc<Mutex<Session>>) {
    let weak = app.as_weak();
    app.global::<UpdateCallabler>().on_dismiss_update(move || {
        let mut guard = Session::lock(&session);
        if guard.busy {
            return;
        }
        guard.available = None;
        guard.downloaded = None;
        drop(guard);
        if let Some(app) = weak.upgrade() {
            let state = app.global::<UpdateState>();
            state.set_available(false);
            state.set_downloaded(false);
            state.set_can_download(false);
            state.set_can_install(false);
            state.set_notes_text("".into());
            state.set_progress_text("".into());
            state.set_progress(0.0);
            state.set_status_text(flk!("app_update_status_ready_to_check").into());
        }
    });
}

pub(super) fn connect_open_release_page(app: &MainWindow, session: Arc<Mutex<Session>>) {
    app.global::<UpdateCallabler>().on_open_release_page(move || {
        let url = {
            let guard = Session::lock(&session);
            guard.release_url.clone()
        };
        let Some(url) = url else {
            return;
        };
        if !url.starts_with("https://github.com/") {
            warn!("Refusing to open an untrusted update URL: {url}");
            return;
        }
        if let Err(error) = open::that_detached(&url) {
            error!("Failed to open release page: {error}");
        }
    });
}

pub(super) fn connect_dismiss_report(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<UpdateCallabler>().on_dismiss_report(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let state = app.global::<UpdateState>();
        state.set_report_visible(false);
        state.set_report_text("".into());
    });
}
