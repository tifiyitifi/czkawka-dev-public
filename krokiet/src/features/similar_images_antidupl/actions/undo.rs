use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use czkawka_core::tools::similar_images_antidupl::SimilarImagesAntiDuplEntry;
use log::{error, info};
use slint::ComponentHandle;

use super::helpers::{append_status, enforce_limit, filter_groups, rebuild_model, restore_staged_file, set_processing, set_status, update_undo_ui, write_journal};
use super::rename_ignore::update_ignore_ui;
use super::{StagedFile, UndoEntry, UndoState, remove_staged_from_tool, stage_delete_paths};
use crate::shared_models::SharedModels;
use crate::{AntiDuplState, GuiState, MainWindow};
pub(super) fn perform_undo(app: &MainWindow, state: &Arc<Mutex<UndoState>>, shared_models: &Arc<Mutex<SharedModels>>) {
    if app.global::<AntiDuplState>().get_processing() {
        return;
    }
    set_processing(app, true);
    let fallback_header = app.global::<GuiState>().get_compare_current_group_header_flat_idx().max(0) as usize;

    let entry = {
        let mut state = state.lock().expect("AntiDupl undo state poisoned");
        state.undo.pop()
    };
    let Some(entry) = entry else {
        set_status(app, &crate::flk!("antidupl_nothing_to_undo"));
        set_processing(app, false);
        return;
    };

    let description = entry.description();
    info!("AntiDupl undo: {description}");
    let mut message = crate::flk!("antidupl_undid", description = description);
    let mut partial_files = Vec::new();
    let mut partial_groups = Vec::new();
    let mut redo_entry = None;
    let reopen_path: Option<PathBuf>;
    match entry {
        UndoEntry::Delete { files, groups } => {
            let outcome = undo_delete(files, groups);
            if let Some(UndoEntry::Delete { files, groups }) = outcome.retry_entry {
                partial_files = files;
                partial_groups = groups;
            }
            if !outcome.groups_to_restore.is_empty() {
                let mut shared = shared_models.lock().expect("Shared models poisoned");
                if let Some(tool) = shared.shared_similar_images_antidupl_state.as_mut() {
                    tool.restore_groups(outcome.groups_to_restore);
                }
            }
            if !outcome.errors.is_empty() {
                append_status(
                    &mut message,
                    &crate::flk!("antidupl_failed_suffix", count = outcome.errors.len(), errors = outcome.errors.join(" | ")),
                );
            }
            redo_entry = outcome.redo_entry;
            reopen_path = outcome.reopen_path;
        }
        UndoEntry::Rename { old, new } => {
            reopen_path = Some(old.clone());
            if new.exists() && !old.exists() {
                if let Err(error) = std::fs::rename(&new, &old) {
                    append_status(&mut message, &crate::flk!("antidupl_rename_failed", reason = error.to_string()));
                    redo_entry = None;
                    let mut state = state.lock().expect("AntiDupl undo state poisoned");
                    state.undo.push(UndoEntry::Rename { old, new });
                } else {
                    let mut shared = shared_models.lock().expect("Shared models poisoned");
                    if let Some(tool) = shared.shared_similar_images_antidupl_state.as_mut() {
                        tool.rename_path(&new, &old);
                    }
                    crate::features::similar_images_antidupl::quality::rename(&new, &old);
                    crate::features::thumbnail_grid::thumbnails::invalidate_path(&new);
                    crate::features::thumbnail_grid::thumbnails::invalidate_path(&old);
                    redo_entry = Some(UndoEntry::Rename { old, new });
                }
            } else {
                append_status(&mut message, &crate::flk!("antidupl_rename_undo_target_changed"));
                let mut state = state.lock().expect("AntiDupl undo state poisoned");
                state.undo.push(UndoEntry::Rename { old, new });
            }
        }
        UndoEntry::IgnorePair { pair } => {
            reopen_path = Some(pair.a.path.clone());
            let redo_candidate = UndoEntry::IgnorePair { pair: pair.clone() };
            if !crate::features::similar_images_antidupl::ignore::remove_pair(&pair) {
                append_status(&mut message, &crate::flk!("antidupl_ignore_pair_already_removed"));
            }
            if let Err(error) = crate::features::similar_images_antidupl::ignore::save() {
                append_status(&mut message, &crate::flk!("antidupl_ignore_save_failed", reason = error));
            }
            redo_entry = Some(redo_candidate);
        }
    }

    if !partial_files.is_empty() {
        let mut state = state.lock().expect("AntiDupl undo state poisoned");
        state.undo.push(UndoEntry::Delete {
            files: partial_files,
            groups: partial_groups,
        });
    }
    if let Some(entry) = redo_entry {
        let mut state = state.lock().expect("AntiDupl undo state poisoned");
        state.redo.push(entry);
    }

    rebuild_model(app, shared_models);
    {
        let state = state.lock().expect("AntiDupl undo state poisoned");
        if let Err(error) = write_journal(&state.journal_path, &state.journal_files()) {
            error!("Cannot update the AntiDupl undo journal: {error}");
        }
    }
    update_undo_ui(app, state);
    update_ignore_ui(app);
    set_processing(app, false);
    crate::connect_compare::reopen_after_action(app, reopen_path.as_deref(), fallback_header);
    set_status(app, &message);
}

pub(super) struct DeleteUndoOutcome {
    pub(super) errors: Vec<String>,
    pub(super) groups_to_restore: Vec<(usize, Vec<SimilarImagesAntiDuplEntry>)>,
    pub(super) redo_entry: Option<UndoEntry>,
    pub(super) retry_entry: Option<UndoEntry>,
    pub(super) reopen_path: Option<PathBuf>,
}

pub(super) fn undo_delete(files: Vec<StagedFile>, groups: Vec<(usize, Vec<SimilarImagesAntiDuplEntry>)>) -> DeleteUndoOutcome {
    let redo_candidate = UndoEntry::Delete {
        files: files.clone(),
        groups: groups.clone(),
    };
    let first_file = files.first().map(|file| file.original.clone());
    let mut restored = Vec::new();
    let mut failed = Vec::new();
    let mut errors = Vec::new();
    for file in files {
        match restore_staged_file(&file) {
            Ok(()) => restored.push(file.original),
            Err(error) => {
                errors.push(error);
                failed.push(file);
            }
        }
    }
    // A failed restore can leave a user-recreated file at the old path; it is not the staged image.
    let failed_paths: HashSet<PathBuf> = failed.iter().map(|file| file.original.clone()).collect();
    let mut available: HashSet<PathBuf> = groups
        .iter()
        .flat_map(|(_, entries)| entries.iter())
        .filter(|entry| entry.path.exists() && !failed_paths.contains(&entry.path))
        .map(|entry| entry.path.clone())
        .collect();
    available.extend(restored.iter().cloned());
    let retry_entry = if failed.is_empty() {
        None
    } else {
        Some(UndoEntry::Delete {
            files: failed.clone(),
            groups: groups.clone(),
        })
    };
    let groups_to_restore = filter_groups(groups, &available);
    let redo_entry = errors.is_empty().then_some(redo_candidate);
    DeleteUndoOutcome {
        errors,
        groups_to_restore,
        redo_entry,
        retry_entry,
        reopen_path: restored.first().cloned().or(first_file),
    }
}

pub(super) fn perform_redo(app: &MainWindow, state: &Arc<Mutex<UndoState>>, shared_models: &Arc<Mutex<SharedModels>>) {
    if app.global::<AntiDuplState>().get_processing() {
        return;
    }
    set_processing(app, true);
    let fallback_header = app.global::<GuiState>().get_compare_current_group_header_flat_idx().max(0) as usize;

    let entry = {
        let mut state = state.lock().expect("AntiDupl undo state poisoned");
        state.redo.pop()
    };
    let Some(entry) = entry else {
        set_status(app, &crate::flk!("antidupl_nothing_to_redo"));
        set_processing(app, false);
        return;
    };

    let description = entry.description();
    info!("AntiDupl redo: {description}");
    let mut message = crate::flk!("antidupl_redid", description = description);
    let reopen_path: Option<PathBuf>;
    match entry {
        UndoEntry::Delete { files, groups } => {
            let paths: Vec<PathBuf> = files.iter().map(|file| file.original.clone()).collect();
            let (staged, failed, errors) = stage_delete_paths(&paths, state);
            if staged.is_empty() {
                let mut state = state.lock().expect("AntiDupl undo state poisoned");
                state.redo.push(UndoEntry::Delete { files, groups });
                drop(state);
                set_status(app, &errors.join(" | "));
                set_processing(app, false);
                return;
            }
            let removed_groups = remove_staged_from_tool(shared_models, &staged);
            reopen_path = None;
            {
                let mut state = state.lock().expect("AntiDupl undo state poisoned");
                state.undo.push(UndoEntry::Delete {
                    files: staged,
                    groups: removed_groups,
                });
                if !failed.is_empty() {
                    state.redo.push(UndoEntry::Delete {
                        files: files.iter().filter(|file| failed.contains(&file.original)).cloned().collect(),
                        groups,
                    });
                }
                enforce_limit(&mut state);
                if let Err(error) = write_journal(&state.journal_path, &state.journal_files()) {
                    error!("Cannot update the AntiDupl undo journal: {error}");
                }
            }
            if !errors.is_empty() {
                append_status(&mut message, &crate::flk!("antidupl_failed_suffix", count = errors.len(), errors = errors.join(" | ")));
            }
        }
        UndoEntry::Rename { old, new } => {
            reopen_path = Some(new.clone());
            if new.exists() || !old.exists() {
                append_status(&mut message, &crate::flk!("antidupl_rename_redo_files_changed"));
                let mut state = state.lock().expect("AntiDupl undo state poisoned");
                state.redo.push(UndoEntry::Rename { old, new });
            } else if let Err(error) = std::fs::rename(&old, &new) {
                append_status(&mut message, &crate::flk!("antidupl_rename_failed", reason = error.to_string()));
                let mut state = state.lock().expect("AntiDupl undo state poisoned");
                state.redo.push(UndoEntry::Rename { old, new });
            } else {
                let mut shared = shared_models.lock().expect("Shared models poisoned");
                if let Some(tool) = shared.shared_similar_images_antidupl_state.as_mut() {
                    tool.rename_path(&old, &new);
                }
                crate::features::similar_images_antidupl::quality::rename(&old, &new);
                crate::features::thumbnail_grid::thumbnails::invalidate_path(&old);
                crate::features::thumbnail_grid::thumbnails::invalidate_path(&new);
                let mut state = state.lock().expect("AntiDupl undo state poisoned");
                state.undo.push(UndoEntry::Rename { old, new });
            }
        }
        UndoEntry::IgnorePair { pair } => {
            reopen_path = Some(pair.a.path.clone());
            if !crate::features::similar_images_antidupl::ignore::add_pair(&pair) {
                append_status(&mut message, &crate::flk!("antidupl_pair_already_ignored"));
            }
            if let Err(error) = crate::features::similar_images_antidupl::ignore::save() {
                append_status(&mut message, &crate::flk!("antidupl_ignore_save_failed", reason = error));
            }
            let mut state = state.lock().expect("AntiDupl undo state poisoned");
            state.undo.push(UndoEntry::IgnorePair { pair });
            enforce_limit(&mut state);
        }
    }

    rebuild_model(app, shared_models);
    {
        let state = state.lock().expect("AntiDupl undo state poisoned");
        if let Err(error) = write_journal(&state.journal_path, &state.journal_files()) {
            error!("Cannot update the AntiDupl undo journal: {error}");
        }
    }
    update_undo_ui(app, state);
    update_ignore_ui(app);
    set_processing(app, false);
    crate::connect_compare::reopen_after_action(app, reopen_path.as_deref(), fallback_header);
    set_status(app, &message);
}
