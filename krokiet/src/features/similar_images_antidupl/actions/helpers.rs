use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use czkawka_core::common::fs_ops::trash_delete;
use czkawka_core::tools::similar_images_antidupl::SimilarImagesAntiDuplEntry;
use log::error;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::{MAX_UNDO_ENTRIES, StagedFile, TEMP_SUFFIX, UndoEntry, UndoState};
use crate::connect_row_selection::checker::set_number_of_enabled_items;
use crate::connect_scan::rows_into_model;
use crate::features::similar_images_antidupl::scan::rows_from_groups;
use crate::features::thumbnail_grid::{GridTool, grid, grid_enabled, rows_diff, viewport};
use crate::shared_models::SharedModels;
use crate::{ActiveTab, AntiDuplState, GuiState, MainWindow, SingleMainListModel};
pub(super) fn stage_file(path: &Path, state: &UndoState, existing: &[StagedFile]) -> Result<StagedFile, String> {
    if !path.is_file() {
        return Err(format!("{} is not a file", path.to_string_lossy()));
    }
    let temp = temp_path(path)?;
    let staged = StagedFile {
        original: path.to_path_buf(),
        temp: temp.clone(),
    };

    let mut pending = state.journal_files();
    pending.extend_from_slice(existing);
    pending.push(staged.clone());
    write_journal(&state.journal_path, &pending)?;

    if let Err(error) = std::fs::rename(path, &temp) {
        pending.pop();
        if let Err(journal_error) = write_journal(&state.journal_path, &pending) {
            error!("Cannot roll back the AntiDupl undo journal: {journal_error}");
        }
        return Err(format!("{}: {error}", path.to_string_lossy()));
    }
    Ok(staged)
}

pub(super) fn restore_staged_file(file: &StagedFile) -> Result<(), String> {
    if !file.temp.exists() {
        return Err(format!("temporary file {} is missing", file.temp.to_string_lossy()));
    }
    if file.original.exists() {
        return Err(format!("{} already exists", file.original.to_string_lossy()));
    }
    std::fs::rename(&file.temp, &file.original).map_err(|error| format!("{}: {error}", file.original.to_string_lossy()))
}

pub(super) fn temp_path(path: &Path) -> Result<PathBuf, String> {
    let file_name = path.file_name().ok_or_else(|| format!("Invalid path {}", path.to_string_lossy()))?;
    for index in 0..1000 {
        let suffix = if index == 0 { format!(".{TEMP_SUFFIX}") } else { format!(".{index}.{TEMP_SUFFIX}") };
        let candidate = path.with_file_name(format!("{}{}", file_name.to_string_lossy(), suffix));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(format!("Cannot find a free temporary name for {}", path.to_string_lossy()))
}

pub(super) fn unique_destination(old: &Path, target_name: &std::ffi::OsStr) -> PathBuf {
    let Some(parent) = old.parent() else {
        return old.to_path_buf();
    };
    let candidate = parent.join(target_name);
    if candidate != old && !candidate.exists() {
        return candidate;
    }
    let stem = Path::new(target_name).file_stem().unwrap_or_default().to_string_lossy().to_string();
    let extension = Path::new(target_name).extension().map(|value| value.to_string_lossy().to_string());
    for index in 2..10_000 {
        let name = match &extension {
            Some(extension) => format!("{stem}_{index}.{extension}"),
            None => format!("{stem}_{index}"),
        };
        let candidate = parent.join(name);
        if candidate != old && !candidate.exists() {
            return candidate;
        }
    }
    old.to_path_buf()
}

pub(super) fn checked_paths(model: &slint::ModelRc<crate::SingleMainListModel>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut seen = HashSet::new();
    for row in model.iter() {
        if row.header_row || !row.checked {
            continue;
        }
        let Some(dir) = row.val_str.row_data(crate::common::StrDataSimilarImages::Path as usize) else {
            continue;
        };
        let Some(name) = row.val_str.row_data(crate::common::StrDataSimilarImages::Name as usize) else {
            continue;
        };
        let path = Path::new(dir.as_str()).join(name.as_str());
        if seen.insert(path.clone()) {
            paths.push(path);
        }
    }
    paths
}

pub(super) fn compare_path(app: &MainWindow, index: i32) -> Option<PathBuf> {
    let images = app.global::<GuiState>().get_compare_images();
    let image = images.row_data(index.max(0) as usize)?;
    Some(Path::new(image.dir.as_str()).join(image.name.as_str()))
}

pub(super) fn filter_groups(groups: Vec<(usize, Vec<SimilarImagesAntiDuplEntry>)>, restored: &HashSet<PathBuf>) -> Vec<(usize, Vec<SimilarImagesAntiDuplEntry>)> {
    groups
        .into_iter()
        .filter_map(|(index, group)| {
            let kept: Vec<_> = group.into_iter().filter(|entry| restored.contains(&entry.path)).collect();
            (kept.len() > 1).then_some((index, kept))
        })
        .collect()
}

pub(super) fn rebuild_model(app: &MainWindow, shared_models: &Arc<Mutex<SharedModels>>) {
    let groups = {
        let shared = shared_models.lock().expect("Shared models poisoned");
        shared
            .shared_similar_images_antidupl_state
            .as_ref()
            .map(|tool| tool.get_groups().clone())
            .unwrap_or_default()
    };
    let mut new_rows: Vec<SingleMainListModel> = rows_into_model(rows_from_groups(groups)).iter().collect();
    let sort_mode = app.global::<GuiState>().get_similar_images_antidupl_sort_mode();
    let sort_column = app.global::<GuiState>().get_similar_images_antidupl_sort_column();
    if sort_mode != crate::SortColumnMode::None && sort_column >= 0 {
        // The table still shows its sort arrow, so a rebuilt model must keep that order.
        new_rows = crate::connect_sort::sort_rows(new_rows, ActiveTab::SimilarImagesAntiDupl, sort_mode, sort_column);
    }

    if app.global::<GuiState>().get_active_tab() == ActiveTab::SimilarImagesAntiDupl {
        refresh_live_model(app, &mut new_rows);
    } else {
        // Another tab owns the shared thumbnail model right now; only the stored rows move.
        app.set_similar_images_antidupl_model(ModelRc::new(VecModel::from(new_rows)));
    }

    // fork: similar-images-antidupl - a smaller model leaves cached focus indices out of range
    crate::connect_row_selection::reset_selection(app, ActiveTab::SimilarImagesAntiDupl, true);
    let checked = app.get_similar_images_antidupl_model().iter().filter(|row| row.checked).count();
    set_number_of_enabled_items(app, ActiveTab::SimilarImagesAntiDupl, checked as u64);
    crate::features::similar_images_antidupl::compare::refresh_after_model_change(app, shared_models);
    crate::features::similar_images_antidupl::history::update_current(app, shared_models);
    app.global::<GuiState>().set_preview_visible(false);
}

fn refresh_live_model(app: &MainWindow, new_rows: &mut Vec<SingleMainListModel>) {
    let old_rows: Vec<SingleMainListModel> = app.get_similar_images_antidupl_model().iter().collect();
    rows_diff::carry_row_flags(GridTool::SimilarImagesAntiDupl, &old_rows, new_rows);
    let updates = rows_diff::diff_rows(GridTool::SimilarImagesAntiDupl, &old_rows, new_rows);
    let moved = rows_diff::has_moved_rows(GridTool::SimilarImagesAntiDupl, &old_rows, &updates);
    log::debug!(
        "antidupl-refresh: rows {} -> {}, {} row update(s), moved={moved}",
        old_rows.len(),
        new_rows.len(),
        updates.len()
    );

    if moved {
        // A column sort ordered the live model differently, so a splice would move every row.
        replace_model(app, std::mem::take(new_rows));
        return;
    }

    viewport::capture_removal(app);
    match rows_diff::apply_updates(app, GridTool::SimilarImagesAntiDupl, &updates) {
        Some(report) => {
            log::debug!(
                "antidupl-refresh: patched {} removed, {} inserted, {} updated",
                report.removed,
                report.inserted,
                report.updated
            );
            if grid_enabled(app, ActiveTab::SimilarImagesAntiDupl) {
                grid::rebuild(app);
            } else {
                viewport::restore(app);
            }
        }
        None => replace_model(app, std::mem::take(new_rows)),
    }
}

fn replace_model(app: &MainWindow, rows: Vec<SingleMainListModel>) {
    viewport::capture_removal(app);
    app.set_similar_images_antidupl_model(ModelRc::new(VecModel::from(rows)));
    crate::features::thumbnail_grid::refresh_after_model_change(app);
}

pub(super) fn update_undo_ui(app: &MainWindow, state: &Arc<Mutex<UndoState>>) {
    let state = state.lock().expect("AntiDupl undo state poisoned");
    let gui = app.global::<AntiDuplState>();
    gui.set_can_undo(!state.undo.is_empty());
    gui.set_undo_label(state.undo.last().map_or_else(String::new, UndoEntry::description).into());
    gui.set_can_redo(!state.redo.is_empty());
    gui.set_redo_label(state.redo.last().map_or_else(String::new, UndoEntry::description).into());
}

pub(super) fn set_processing(app: &MainWindow, processing: bool) {
    app.global::<AntiDuplState>().set_processing(processing);
}

pub(super) fn set_status(app: &MainWindow, text: &str) {
    app.global::<AntiDuplState>().set_status_text(text.into());
    app.global::<GuiState>().set_info_text(text.into());
}

pub(super) fn append_status(message: &mut String, text: &str) {
    message.push_str("; ");
    message.push_str(text);
}

pub(super) fn enforce_limit(state: &mut UndoState) {
    enforce_limit_with(state, finalize_entry);
}

pub(super) fn enforce_limit_with(state: &mut UndoState, finalize: fn(UndoEntry) -> Vec<StagedFile>) {
    while state.undo.len() > MAX_UNDO_ENTRIES {
        let entry = state.undo.remove(0);
        let failed = finalize(entry);
        state.pending_cleanup.extend(failed);
    }
}

pub(super) fn finalize_entry(entry: UndoEntry) -> Vec<StagedFile> {
    finalize_entry_with(entry, &|path| trash_delete(path))
}

pub(super) fn finalize_entry_with(entry: UndoEntry, trash: &dyn Fn(&Path) -> Result<(), String>) -> Vec<StagedFile> {
    let mut failed = Vec::new();
    if let UndoEntry::Delete { files, .. } = entry {
        for file in files {
            if !file.temp.exists() {
                continue;
            }
            if !file.original.exists() {
                if let Err(error) = std::fs::rename(&file.temp, &file.original) {
                    error!("Cannot restore {} before moving it to trash: {error}", file.original.to_string_lossy());
                    failed.push(file);
                    continue;
                }
                if let Err(error) = trash(&file.original) {
                    error!("Cannot move {} to trash: {error}", file.original.to_string_lossy());
                    if let Err(restage_error) = std::fs::rename(&file.original, &file.temp) {
                        error!("Cannot stage {} again after a failed trash move: {restage_error}", file.original.to_string_lossy());
                    } else {
                        failed.push(file);
                    }
                }
            } else if let Err(error) = trash(&file.temp) {
                error!("Cannot move {} to trash: {error}", file.temp.to_string_lossy());
                failed.push(file);
            }
        }
    }
    failed
}

pub(super) fn write_journal(path: &Option<PathBuf>, files: &[StagedFile]) -> Result<(), String> {
    let Some(path) = path else {
        return Ok(());
    };
    let parent = path.parent().ok_or_else(|| format!("Invalid undo journal path {}", path.to_string_lossy()))?;
    std::fs::create_dir_all(parent).map_err(|error| format!("Cannot create {}: {error}", parent.to_string_lossy()))?;
    let serialized = serde_json::to_string_pretty(files).map_err(|error| format!("Cannot serialize the undo journal: {error}"))?;
    let temp = path.with_extension("json.tmp");
    let mut file = std::fs::File::create(&temp).map_err(|error| format!("Cannot write {}: {error}", temp.to_string_lossy()))?;
    file.write_all(serialized.as_bytes())
        .map_err(|error| format!("Cannot write {}: {error}", temp.to_string_lossy()))?;
    file.sync_all().map_err(|error| format!("Cannot sync {}: {error}", temp.to_string_lossy()))?;
    drop(file);
    std::fs::rename(&temp, path).map_err(|error| format!("Cannot commit {}: {error}", path.to_string_lossy()))
}

pub(super) fn recover_pending_deletions(state: &Arc<Mutex<UndoState>>) -> Option<Vec<String>> {
    let state = state.lock().ok()?;
    let path = state.journal_path.as_ref()?;
    if !path.exists() {
        return Some(Vec::new());
    }
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) => return Some(vec![crate::flk!("antidupl_journal_read_failed", reason = error.to_string())]),
    };
    let files: Vec<StagedFile> = match serde_json::from_str(&content) {
        Ok(files) => files,
        Err(error) => {
            return Some(vec![crate::flk!(
                "antidupl_journal_parse_failed",
                path = path.to_string_lossy().to_string(),
                reason = error.to_string()
            )]);
        }
    };
    let mut warnings = Vec::new();
    let mut unresolved = Vec::new();
    for file in files {
        if !file.temp.exists() {
            continue;
        }
        if file.original.exists() {
            warnings.push(crate::flk!("antidupl_restore_conflict", path = file.original.to_string_lossy().to_string()));
            unresolved.push(file);
            continue;
        }
        if let Err(error) = std::fs::rename(&file.temp, &file.original) {
            warnings.push(crate::flk!(
                "antidupl_restore_failed",
                path = file.original.to_string_lossy().to_string(),
                reason = error.to_string()
            ));
            unresolved.push(file);
        }
    }
    if let Err(error) = write_journal(&state.journal_path, &unresolved) {
        warnings.push(crate::flk!("antidupl_journal_update_failed", reason = error));
    }
    Some(warnings)
}
