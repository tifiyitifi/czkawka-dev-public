use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use czkawka_core::common::config_cache_path::get_config_cache_path;
use czkawka_core::tools::similar_images_antidupl::SimilarImagesAntiDuplEntry;
use log::{error, info};
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;

use crate::shared_models::SharedModels;
use crate::{AntiDuplCallabler, AntiDuplState, GuiState, MainWindow, Settings};

mod helpers;
mod rename_ignore;
#[cfg(test)]
mod tests;
mod undo;

use helpers::{
    checked_paths, compare_path, enforce_limit, finalize_entry, rebuild_model, recover_pending_deletions, set_processing, set_status, stage_file, update_undo_ui, write_journal,
};
pub(crate) use rename_ignore::update_ignore_ui;
use rename_ignore::{perform_clear_ignored, perform_ignore_pair, perform_rename};
use undo::{perform_redo, perform_undo};
const JOURNAL_FILE: &str = "antidupl_undo_journal.json";
const MAX_UNDO_ENTRIES: usize = 20;
const TEMP_SUFFIX: &str = "czkdel";

static UNDO_STATE: OnceLock<Arc<Mutex<UndoState>>> = OnceLock::new();

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct StagedFile {
    original: PathBuf,
    temp: PathBuf,
}

pub(super) enum UndoEntry {
    Delete {
        files: Vec<StagedFile>,
        groups: Vec<(usize, Vec<SimilarImagesAntiDuplEntry>)>,
    },
    Rename {
        old: PathBuf,
        new: PathBuf,
    },
    IgnorePair {
        pair: crate::features::similar_images_antidupl::ignore::IgnoredPair,
    },
}

impl UndoEntry {
    fn files(&self) -> Vec<StagedFile> {
        match self {
            Self::Delete { files, .. } => files.clone(),
            Self::Rename { .. } | Self::IgnorePair { .. } => Vec::new(),
        }
    }
}

impl UndoEntry {
    fn description(&self) -> String {
        match self {
            Self::Delete { files, .. } => crate::flk!("antidupl_undo_delete", count = files.len()),
            Self::Rename { new, .. } => crate::flk!("antidupl_undo_rename", name = new.file_name().unwrap_or_default().to_string_lossy().to_string()),
            Self::IgnorePair { pair, .. } => crate::flk!(
                "antidupl_undo_ignore",
                first = pair.a.path.file_name().unwrap_or_default().to_string_lossy().to_string(),
                second = pair.b.path.file_name().unwrap_or_default().to_string_lossy().to_string()
            ),
        }
    }
}

pub(super) struct UndoState {
    undo: Vec<UndoEntry>,
    redo: Vec<UndoEntry>,
    /// Files whose final move to trash failed. They stay recoverable through the journal.
    pending_cleanup: Vec<StagedFile>,
    journal_path: Option<PathBuf>,
}

impl UndoState {
    fn new() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            pending_cleanup: Vec::new(),
            journal_path: get_config_cache_path().map(|path| path.cache_folder.join(JOURNAL_FILE)),
        }
    }

    fn journal_files(&self) -> Vec<StagedFile> {
        let mut files: Vec<StagedFile> = self.undo.iter().flat_map(UndoEntry::files).collect();
        files.extend(self.pending_cleanup.iter().cloned());
        files
    }
}

pub(crate) fn connect_actions(app: &MainWindow, shared_models: &Arc<Mutex<SharedModels>>) {
    let state = UNDO_STATE.get_or_init(|| Arc::new(Mutex::new(UndoState::new())));
    let shared_models = Arc::clone(shared_models);

    if let Some(warnings) = recover_pending_deletions(state)
        && !warnings.is_empty()
    {
        app.global::<AntiDuplState>().set_status_text(warnings.join(" | ").into());
    }
    update_undo_ui(app, state);
    update_ignore_ui(app);
    crate::features::similar_images_antidupl::hotkeys::connect(app);

    let a = app.as_weak();
    let state_undo = Arc::clone(state);
    let shared_undo = Arc::clone(&shared_models);
    app.global::<AntiDuplCallabler>().on_undo(move || {
        let app = a.upgrade().expect("Failed to upgrade app");
        perform_undo(&app, &state_undo, &shared_undo);
    });

    let a = app.as_weak();
    let state_redo = Arc::clone(state);
    let shared_redo = Arc::clone(&shared_models);
    app.global::<AntiDuplCallabler>().on_redo(move || {
        let app = a.upgrade().expect("Failed to upgrade app");
        perform_redo(&app, &state_redo, &shared_redo);
    });

    let a = app.as_weak();
    let state_delete = Arc::clone(state);
    let shared_delete = Arc::clone(&shared_models);
    app.global::<AntiDuplCallabler>().on_delete_left(move || {
        let app = a.upgrade().expect("Failed to upgrade app");
        perform_delete(&app, &state_delete, &shared_delete, DeleteTarget::Left);
    });

    let a = app.as_weak();
    let state_delete = Arc::clone(state);
    let shared_delete = Arc::clone(&shared_models);
    app.global::<AntiDuplCallabler>().on_delete_right(move || {
        let app = a.upgrade().expect("Failed to upgrade app");
        perform_delete(&app, &state_delete, &shared_delete, DeleteTarget::Right);
    });

    let a = app.as_weak();
    let state_delete = Arc::clone(state);
    let shared_delete = Arc::clone(&shared_models);
    app.global::<AntiDuplCallabler>().on_delete_both(move || {
        let app = a.upgrade().expect("Failed to upgrade app");
        perform_delete(&app, &state_delete, &shared_delete, DeleteTarget::Both);
    });

    let a = app.as_weak();
    let state_rename = Arc::clone(state);
    let shared_rename = Arc::clone(&shared_models);
    app.global::<AntiDuplCallabler>().on_rename_left(move || {
        let app = a.upgrade().expect("Failed to upgrade app");
        perform_rename(&app, &state_rename, &shared_rename, RenameDirection::LeftLikeRight);
    });

    let a = app.as_weak();
    let state_rename = Arc::clone(state);
    let shared_rename = Arc::clone(&shared_models);
    app.global::<AntiDuplCallabler>().on_rename_right(move || {
        let app = a.upgrade().expect("Failed to upgrade app");
        perform_rename(&app, &state_rename, &shared_rename, RenameDirection::RightLikeLeft);
    });

    let a = app.as_weak();
    let state_ignore = Arc::clone(state);
    let shared_ignore = Arc::clone(&shared_models);
    app.global::<AntiDuplCallabler>().on_ignore_pair(move || {
        let app = a.upgrade().expect("Failed to upgrade app");
        perform_ignore_pair(&app, &state_ignore, &shared_ignore);
    });

    let a = app.as_weak();
    let shared_clear = Arc::clone(&shared_models);
    app.global::<AntiDuplCallabler>().on_clear_ignored(move || {
        let app = a.upgrade().expect("Failed to upgrade app");
        perform_clear_ignored(&app, &shared_clear);
    });
}

pub(crate) fn finalize_pending(app: &MainWindow) {
    let Some(state) = UNDO_STATE.get() else {
        return;
    };
    let entries = drain_undo_and_redo(state);
    let mut failed = Vec::new();
    for entry in entries {
        failed.extend(finalize_entry(entry));
    }
    {
        let mut state = state.lock().expect("AntiDupl undo state poisoned");
        state.pending_cleanup.extend(failed);
        if let Err(error) = write_journal(&state.journal_path, &state.journal_files()) {
            error!("Cannot update the AntiDupl undo journal: {error}");
        }
    }
    update_undo_ui(app, state);
}

// A new scan replaces the results every undo entry points at, so keeping them would let undo mix two scans.
fn drain_undo_and_redo(state: &Arc<Mutex<UndoState>>) -> Vec<UndoEntry> {
    let mut state = state.lock().expect("AntiDupl undo state poisoned");
    state.redo.clear();
    std::mem::take(&mut state.undo)
}

pub(crate) fn shutdown() {
    let Some(state) = UNDO_STATE.get() else {
        return;
    };
    let entries = drain_undo_and_redo(state);
    let mut state = state.lock().expect("AntiDupl undo state poisoned");
    for entry in entries {
        let failed = finalize_entry(entry);
        state.pending_cleanup.extend(failed);
    }
    if let Err(error) = write_journal(&state.journal_path, &state.journal_files()) {
        error!("Cannot update the AntiDupl undo journal during shutdown: {error}");
    }
}

#[derive(Clone, Copy)]
enum DeleteTarget {
    Left,
    Right,
    Both,
}

#[derive(Clone, Copy)]
pub(super) enum RenameDirection {
    LeftLikeRight,
    RightLikeLeft,
}

fn perform_delete(app: &MainWindow, state: &Arc<Mutex<UndoState>>, shared_models: &Arc<Mutex<SharedModels>>, target: DeleteTarget) {
    if app.global::<AntiDuplState>().get_processing() {
        return;
    }

    let paths = match target {
        DeleteTarget::Left => compare_path(app, app.global::<GuiState>().get_compare_left_idx()).into_iter().collect(),
        DeleteTarget::Right => compare_path(app, app.global::<GuiState>().get_compare_right_idx()).into_iter().collect(),
        DeleteTarget::Both => {
            let mut paths = Vec::new();
            if let Some(path) = compare_path(app, app.global::<GuiState>().get_compare_left_idx()) {
                paths.push(path);
            }
            if let Some(path) = compare_path(app, app.global::<GuiState>().get_compare_right_idx())
                && !paths.contains(&path)
            {
                paths.push(path);
            }
            paths
        }
    };
    if paths.is_empty() {
        set_status(app, &crate::flk!("antidupl_no_image_selected"));
        return;
    }

    let surviving = match target {
        DeleteTarget::Left => compare_path(app, app.global::<GuiState>().get_compare_right_idx()),
        DeleteTarget::Right => compare_path(app, app.global::<GuiState>().get_compare_left_idx()),
        DeleteTarget::Both => None,
    };
    let fallback_header = app.global::<GuiState>().get_compare_current_group_header_flat_idx().max(0) as usize;

    if app.global::<Settings>().get_similar_images_antidupl_dry_run() {
        set_status(app, &crate::flk!("antidupl_dry_run_delete", count = paths.len()));
        return;
    }

    info!("AntiDupl delete: {} file(s)", paths.len());
    set_processing(app, true);
    let (staged, _failed, errors) = stage_delete_paths(&paths, state);
    if staged.is_empty() {
        set_status(app, &errors.join(" | "));
        set_processing(app, false);
        return;
    }

    let removed_groups = remove_staged_from_tool(shared_models, &staged);
    {
        let mut state = state.lock().expect("AntiDupl undo state poisoned");
        state.undo.push(UndoEntry::Delete {
            files: staged.clone(),
            groups: removed_groups,
        });
        state.redo.clear();
        enforce_limit(&mut state);
        if let Err(error) = write_journal(&state.journal_path, &state.journal_files()) {
            error!("Cannot update the AntiDupl undo journal: {error}");
        }
    }

    rebuild_model(app, shared_models);
    update_undo_ui(app, state);
    set_processing(app, false);
    crate::connect_compare::reopen_after_action(app, surviving.as_deref(), fallback_header);

    let mut message = crate::flk!("antidupl_files_staged", count = staged.len());
    if !errors.is_empty() {
        message.push_str(&crate::flk!("antidupl_failed_suffix", count = errors.len(), errors = errors.join(" | ")));
    }
    set_status(app, &message);
}

pub(crate) fn delete_checked(app: &MainWindow, shared_models: &Arc<Mutex<SharedModels>>) {
    if app.global::<AntiDuplState>().get_processing() {
        return;
    }
    let Some(state) = UNDO_STATE.get() else {
        return;
    };
    let model = app.get_similar_images_antidupl_model();
    let paths = checked_paths(&model);
    if paths.is_empty() {
        set_status(app, &crate::flk!("antidupl_no_image_selected"));
        return;
    }
    if app.global::<Settings>().get_similar_images_antidupl_dry_run() {
        set_status(app, &crate::flk!("antidupl_dry_run_delete", count = paths.len()));
        return;
    }

    set_processing(app, true);
    let (staged, _failed, errors) = stage_delete_paths(&paths, state);
    if staged.is_empty() {
        set_status(app, &errors.join(" | "));
        set_processing(app, false);
        return;
    }
    let removed_groups = remove_staged_from_tool(shared_models, &staged);
    {
        let mut state = state.lock().expect("AntiDupl undo state poisoned");
        state.undo.push(UndoEntry::Delete {
            files: staged.clone(),
            groups: removed_groups,
        });
        state.redo.clear();
        enforce_limit(&mut state);
        if let Err(error) = write_journal(&state.journal_path, &state.journal_files()) {
            error!("Cannot update the AntiDupl undo journal: {error}");
        }
    }
    let fallback_header = app.global::<GuiState>().get_compare_current_group_header_flat_idx().max(0) as usize;
    rebuild_model(app, shared_models);
    update_undo_ui(app, state);
    set_processing(app, false);
    crate::connect_compare::reopen_after_action(app, None, fallback_header);

    let mut message = crate::flk!("antidupl_files_staged", count = staged.len());
    if !errors.is_empty() {
        message.push_str(&crate::flk!("antidupl_failed_suffix", count = errors.len(), errors = errors.join(" | ")));
    }
    set_status(app, &message);
}

pub(super) fn stage_delete_paths(paths: &[PathBuf], state: &Arc<Mutex<UndoState>>) -> (Vec<StagedFile>, Vec<PathBuf>, Vec<String>) {
    let mut staged = Vec::new();
    let mut failed = Vec::new();
    let mut errors = Vec::new();
    {
        let state = state.lock().expect("AntiDupl undo state poisoned");
        for path in paths {
            match stage_file(path, &state, &staged) {
                Ok(file) => staged.push(file),
                Err(error) => {
                    errors.push(error);
                    failed.push(path.clone());
                }
            }
        }
    }
    for file in &staged {
        crate::features::thumbnail_grid::thumbnails::invalidate_path(&file.original);
    }
    (staged, failed, errors)
}

pub(super) fn remove_staged_from_tool(shared_models: &Arc<Mutex<SharedModels>>, staged: &[StagedFile]) -> Vec<(usize, Vec<SimilarImagesAntiDuplEntry>)> {
    let mut shared = shared_models.lock().expect("Shared models poisoned");
    match shared.shared_similar_images_antidupl_state.as_mut() {
        Some(tool) => tool.remove_paths(&staged.iter().map(|file| file.original.clone()).collect::<Vec<_>>()),
        None => Vec::new(),
    }
}
