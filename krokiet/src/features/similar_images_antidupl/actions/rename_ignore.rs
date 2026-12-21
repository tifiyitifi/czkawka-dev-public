use std::sync::{Arc, Mutex};

use log::error;
use slint::ComponentHandle;

use super::helpers::{append_status, compare_path, enforce_limit, rebuild_model, set_processing, set_status, unique_destination, update_undo_ui, write_journal};
use super::{RenameDirection, UndoEntry, UndoState};
use crate::shared_models::SharedModels;
use crate::{AntiDuplState, GuiState, MainWindow, Settings};
pub(super) fn perform_rename(app: &MainWindow, state: &Arc<Mutex<UndoState>>, shared_models: &Arc<Mutex<SharedModels>>, direction: RenameDirection) {
    if app.global::<AntiDuplState>().get_processing() {
        return;
    }
    let fallback_header = app.global::<GuiState>().get_compare_current_group_header_flat_idx().max(0) as usize;
    let (old, target) = match direction {
        RenameDirection::LeftLikeRight => (
            compare_path(app, app.global::<GuiState>().get_compare_left_idx()),
            compare_path(app, app.global::<GuiState>().get_compare_right_idx()),
        ),
        RenameDirection::RightLikeLeft => (
            compare_path(app, app.global::<GuiState>().get_compare_right_idx()),
            compare_path(app, app.global::<GuiState>().get_compare_left_idx()),
        ),
    };
    let (Some(old), Some(target)) = (old, target) else {
        set_status(app, &crate::flk!("antidupl_no_image_selected"));
        return;
    };
    if old.parent() != target.parent() {
        set_status(app, &crate::flk!("antidupl_rename_cross_folder"));
        return;
    }
    let Some(file_name) = target.file_name() else {
        set_status(app, &crate::flk!("antidupl_rename_invalid_name"));
        return;
    };
    if old.file_name() == Some(file_name) {
        set_status(app, &crate::flk!("antidupl_rename_same_name"));
        return;
    }
    let destination = unique_destination(&old, file_name);
    if destination == old {
        set_status(app, &crate::flk!("antidupl_rename_same_name"));
        return;
    }
    if app.global::<Settings>().get_similar_images_antidupl_dry_run() {
        set_status(app, &crate::flk!("antidupl_dry_run_rename", path = destination.to_string_lossy().to_string()));
        return;
    }

    if let Err(error) = std::fs::rename(&old, &destination) {
        set_status(app, &crate::flk!("antidupl_rename_failed", reason = error.to_string()));
        return;
    }
    {
        let mut shared = shared_models.lock().expect("Shared models poisoned");
        if let Some(tool) = shared.shared_similar_images_antidupl_state.as_mut() {
            tool.rename_path(&old, &destination);
        }
    }
    crate::features::thumbnail_grid::thumbnails::invalidate_path(&old);
    crate::features::thumbnail_grid::thumbnails::invalidate_path(&destination);
    crate::features::similar_images_antidupl::quality::rename(&old, &destination);
    {
        let mut state = state.lock().expect("AntiDupl undo state poisoned");
        state.undo.push(UndoEntry::Rename { old, new: destination.clone() });
        state.redo.clear();
        enforce_limit(&mut state);
        if let Err(error) = write_journal(&state.journal_path, &state.journal_files()) {
            error!("Cannot update the AntiDupl undo journal: {error}");
        }
    }
    rebuild_model(app, shared_models);
    update_undo_ui(app, state);
    crate::connect_compare::reopen_after_action(app, Some(destination.as_path()), fallback_header);
    set_status(app, &crate::flk!("antidupl_renamed", path = destination.to_string_lossy().to_string()));
}

pub(super) fn perform_ignore_pair(app: &MainWindow, state: &Arc<Mutex<UndoState>>, shared_models: &Arc<Mutex<SharedModels>>) {
    if app.global::<AntiDuplState>().get_processing() {
        return;
    }
    let left = compare_path(app, app.global::<GuiState>().get_compare_left_idx());
    let right = compare_path(app, app.global::<GuiState>().get_compare_right_idx());
    let (Some(left), Some(right)) = (left, right) else {
        set_status(app, &crate::flk!("antidupl_no_image_selected"));
        return;
    };
    let fallback_header = app.global::<GuiState>().get_compare_current_group_header_flat_idx().max(0) as usize;
    let pair = match crate::features::similar_images_antidupl::ignore::make_pair(&left, &right) {
        Ok(pair) => pair,
        Err(error) => {
            set_status(app, &crate::flk!("antidupl_ignore_failed", reason = error));
            return;
        }
    };
    if !crate::features::similar_images_antidupl::ignore::add_pair(&pair) {
        set_status(app, &crate::flk!("antidupl_pair_already_ignored"));
        return;
    }
    let mut message = crate::flk!("antidupl_pair_ignored");
    if let Err(error) = crate::features::similar_images_antidupl::ignore::save() {
        append_status(&mut message, &crate::flk!("antidupl_ignore_save_failed", reason = error));
    }

    set_processing(app, true);
    {
        let mut state = state.lock().expect("AntiDupl undo state poisoned");
        state.undo.push(UndoEntry::IgnorePair { pair });
        state.redo.clear();
        enforce_limit(&mut state);
        if let Err(error) = write_journal(&state.journal_path, &state.journal_files()) {
            error!("Cannot update the AntiDupl undo journal: {error}");
        }
    }
    rebuild_model(app, shared_models);
    update_undo_ui(app, state);
    update_ignore_ui(app);
    set_processing(app, false);
    crate::connect_compare::reopen_after_action(app, None, fallback_header);
    set_status(app, &message);
}

pub(super) fn perform_clear_ignored(app: &MainWindow, shared_models: &Arc<Mutex<SharedModels>>) {
    if app.global::<AntiDuplState>().get_processing() {
        return;
    }
    let count = crate::features::similar_images_antidupl::ignore::count();
    if count == 0 {
        set_status(app, &crate::flk!("antidupl_no_ignored_pairs"));
        return;
    }
    let result = rfd::MessageDialog::new()
        .set_title(crate::flk!("antidupl_clear_ignored_title"))
        .set_description(crate::flk!("antidupl_clear_ignored_message", count = count))
        .set_buttons(rfd::MessageButtons::OkCancel)
        .show();
    if result != rfd::MessageDialogResult::Ok {
        return;
    }
    let fallback_header = app.global::<GuiState>().get_compare_current_group_header_flat_idx().max(0) as usize;
    let cleared = crate::features::similar_images_antidupl::ignore::clear_all();
    let mut message = crate::flk!("antidupl_ignored_cleared", count = cleared);
    if let Err(error) = crate::features::similar_images_antidupl::ignore::save() {
        message.push_str(&format!("; ignore file not saved: {error}"));
    }
    rebuild_model(app, shared_models);
    update_ignore_ui(app);
    crate::connect_compare::reopen_after_action(app, None, fallback_header);
    set_status(app, &message);
}

pub(crate) fn update_ignore_ui(app: &MainWindow) {
    let count = crate::features::similar_images_antidupl::ignore::count();
    let state = app.global::<AntiDuplState>();
    state.set_ignored_count(count as i32);
    state.set_ignored_summary(crate::flk!("antidupl_ignored_count_text", count = count).into());
}
