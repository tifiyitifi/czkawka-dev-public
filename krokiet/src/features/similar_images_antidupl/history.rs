use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{Local, TimeZone};
use czkawka_core::common::tool_data::CommonData;
use czkawka_core::tools::similar_images_antidupl::{SimilarImagesAntiDupl, SimilarImagesAntiDuplEntry, SimilarImagesAntiDuplParameters};
use humansize::{BINARY, format_size};
use rfd::MessageDialogResult;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::common::{create_excluded_paths_model_from_pathbuf, create_included_paths_model_from_pathbuf};
use crate::connect_scan::{ScanData, reset_selection_at_end, rows_into_model};
use crate::features::similar_images_antidupl::actions;
use crate::features::similar_images_antidupl::history_store::{
    HistoryFile, HistoryMeta, InfoSnapshot, SCHEMA, ScanSnapshot, clamp_max_entries, current_file, history_dir, load_index_entries, meta_file_path, prune, read_history,
    refresh_index_entry, save_index, set_current, snapshot_groups, write_history, write_history_to,
};
use crate::features::similar_images_antidupl::scan::rows_from_groups;
use crate::features::thumbnail_grid::{grid, thumbnails};
use crate::shared_models::SharedModels;
use crate::{ActiveTab, AntiDuplCallabler, AntiDuplHistoryEntry, AntiDuplState, Callabler, GuiState, MainWindow, Settings, Translations, flk};

pub(crate) fn connect(app: &MainWindow, shared_models: &Arc<Mutex<SharedModels>>) {
    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_open_history(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        open_popup(&app);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_close_history(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        app.global::<AntiDuplState>().set_history_visible(false);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_history_select(move |index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        select(&app, index);
    });

    let weak = app.as_weak();
    let shared_load = Arc::clone(shared_models);
    app.global::<AntiDuplCallabler>().on_history_load(move |index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        load_index(&app, &shared_load, index as usize, true);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_history_rerun(move |index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        rerun(&app, index as usize);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_history_delete(move |index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        delete(&app, index as usize);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_history_open_folder(move || {
        let Some(_app) = weak.upgrade() else {
            return;
        };
        if let Some(dir) = history_dir()
            && let Err(error) = open::that_detached(&dir)
        {
            log::error!("Failed to open the AntiDupl history folder \"{}\": {error}", dir.to_string_lossy());
        }
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_history_settings_changed(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let max_entries = clamp_max_entries(app.global::<Settings>().get_similar_images_antidupl_history_max_entries());
        app.global::<Settings>().set_similar_images_antidupl_history_max_entries(max_entries as f32);
        prune(max_entries as usize);
        refresh_estimate(&app);
        refresh_popup(&app);
    });

    refresh_estimate(app);
}

pub(crate) fn save_scan(tool: &SimilarImagesAntiDupl, scan_data: &ScanData) {
    if !scan_data.custom_settings.similar_images_antidupl_history_enabled || tool.get_stopped_search() {
        set_current(None);
        return;
    }
    let groups = tool.get_groups();
    if groups.is_empty() {
        set_current(None);
        return;
    }
    let info = tool.get_information();
    let history = HistoryFile {
        schema: SCHEMA,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        created_at_ms: Local::now().timestamp_millis(),
        duration_ms: info.scanning_time.as_millis() as u64,
        scan: ScanSnapshot::from_settings(&scan_data.custom_settings),
        info: InfoSnapshot {
            groups: info.number_of_groups,
            duplicates: info.number_of_duplicates,
            files: groups.iter().map(Vec::len).sum(),
            found: info.initial_found_files,
        },
        groups: snapshot_groups(groups),
    };
    let max_entries = clamp_max_entries(scan_data.custom_settings.similar_images_antidupl_history_max_entries as f32) as usize;
    match write_history(&history, max_entries) {
        Ok(meta) => {
            set_current(Some(meta_file_path(&meta.file)));
            log::info!("Saved AntiDupl scan history: {}", meta.file);
        }
        Err(error) => log::error!("Failed to save AntiDupl scan history: {error}"),
    }
}

pub(crate) fn update_current(app: &MainWindow, shared_models: &Arc<Mutex<SharedModels>>) {
    let path = current_file();
    let Some(path) = path else {
        return;
    };
    let mut history = match read_history(&path) {
        Ok(history) => history,
        Err(error) => {
            log::error!("Failed to read AntiDupl history \"{}\": {error}", path.to_string_lossy());
            return;
        }
    };
    let groups = {
        let shared = shared_models.lock().expect("Shared models poisoned");
        shared
            .shared_similar_images_antidupl_state
            .as_ref()
            .map(|tool| tool.get_groups().clone())
            .unwrap_or_default()
    };
    if groups.is_empty() {
        return;
    }
    let found = history.info.found;
    history.groups = snapshot_groups(&groups);
    history.info = InfoSnapshot {
        groups: groups.len(),
        duplicates: groups.iter().map(|group| group.len().saturating_sub(1)).sum(),
        files: groups.iter().map(Vec::len).sum(),
        found,
    };
    if let Err(error) = write_history_to(&path, &history) {
        log::error!("Failed to update AntiDupl history \"{}\": {error}", path.to_string_lossy());
    } else {
        refresh_index_entry(&path);
    }
    refresh_estimate(app);
}

pub(crate) fn load_latest_on_startup(app: &MainWindow, shared_models: &Arc<Mutex<SharedModels>>) {
    if !app.global::<Settings>().get_similar_images_antidupl_history_enabled() || !app.global::<Settings>().get_similar_images_antidupl_history_load_last() {
        return;
    }
    let entries = load_index_entries();
    if let Some(meta) = entries.first() {
        let path = meta_file_path(&meta.file);
        if let Err(error) = load_file(app, shared_models, &path, false) {
            log::error!("Failed to load the newest AntiDupl history: {error}");
        }
    }
}

fn open_popup(app: &MainWindow) {
    refresh_popup(app);
    app.global::<AntiDuplState>().set_history_visible(true);
}

fn refresh_popup(app: &MainWindow) {
    let metas = load_index_entries();
    let entries: Vec<AntiDuplHistoryEntry> = metas.iter().map(slint_entry).collect();
    let state = app.global::<AntiDuplState>();
    state.set_history_entries(ModelRc::new(VecModel::from(entries)));
    let selected = if metas.is_empty() { -1 } else { 0 };
    state.set_history_selected(selected);
    if selected >= 0 {
        state.set_history_details(details_text(&metas[0]).into());
    } else {
        state.set_history_details(SharedString::new());
    }
    drop(state);
    refresh_estimate(app);
}

fn select(app: &MainWindow, index: i32) {
    let metas = load_index_entries();
    let state = app.global::<AntiDuplState>();
    state.set_history_selected(index);
    if let Some(meta) = metas.get(index.max(0) as usize) {
        state.set_history_details(details_text(meta).into());
    }
}

fn load_index(app: &MainWindow, shared_models: &Arc<Mutex<SharedModels>>, index: usize, confirm_undo: bool) {
    let metas = load_index_entries();
    let Some(meta) = metas.get(index) else {
        return;
    };
    let path = meta_file_path(&meta.file);
    if let Err(error) = load_file(app, shared_models, &path, confirm_undo) {
        log::error!("Failed to load AntiDupl history \"{}\": {error}", path.to_string_lossy());
        app.global::<AntiDuplState>().set_status_text(error.into());
    }
}

fn load_file(app: &MainWindow, shared_models: &Arc<Mutex<SharedModels>>, path: &Path, confirm_undo: bool) -> Result<(), String> {
    if confirm_undo && app.global::<AntiDuplState>().get_can_undo() {
        let result = rfd::MessageDialog::new()
            .set_title(flk!("antidupl_history_confirm_load_title"))
            .set_description(flk!("antidupl_history_confirm_load_message"))
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show();
        if result != MessageDialogResult::Ok {
            return Ok(());
        }
        actions::finalize_pending(app);
    }

    crate::features::similar_images_antidupl::compare::clear_cache();
    let prepare_compare_groups = app.global::<Settings>().get_similar_images_antidupl_prepare_compare_groups();
    let history = read_history(path)?;
    if history.schema != SCHEMA {
        return Err(format!("Unsupported history schema {} in {}", history.schema, path.to_string_lossy()));
    }

    let mut missing = 0usize;
    let groups: Vec<Vec<SimilarImagesAntiDuplEntry>> = history
        .groups
        .into_iter()
        .filter_map(|group| {
            let mut kept = Vec::with_capacity(group.len());
            for entry in group {
                if entry.path.is_file() {
                    kept.push(entry.into_entry());
                } else {
                    missing += 1;
                }
            }
            (kept.len() > 1).then_some(kept)
        })
        .collect();

    if groups.is_empty() {
        return Err(flk!("antidupl_history_empty_result"));
    }
    let mut display_groups = groups.clone();
    crate::features::similar_images_antidupl::ignore::filter_groups(&mut display_groups);
    let files: usize = display_groups.iter().map(Vec::len).sum();
    let group_count = display_groups.len();

    crate::features::similar_images_antidupl::quality::set_from_groups(&groups);
    let compare_groups = groups.clone();
    let mut tool = SimilarImagesAntiDupl::new(SimilarImagesAntiDuplParameters::default());
    tool.set_loaded_groups(groups.clone());
    shared_models.lock().expect("Shared models poisoned").shared_similar_images_antidupl_state = Some(tool);

    app.set_similar_images_antidupl_model(rows_into_model(rows_from_groups(groups)));
    if prepare_compare_groups {
        crate::features::similar_images_antidupl::compare::set_groups(app, compare_groups);
    }
    reset_selection_at_end(app, ActiveTab::SimilarImagesAntiDupl);
    thumbnails::reset_for_model(app);
    grid::rebuild(app);

    set_current(Some(path.to_path_buf()));
    app.global::<AntiDuplState>().set_history_visible(false);

    let when = Local
        .timestamp_millis_opt(history.created_at_ms)
        .single()
        .map_or_else(String::new, |time| time.format("%Y-%m-%d %H:%M:%S").to_string());
    let message = if missing == 0 {
        flk!("antidupl_history_loaded", files = files, groups = group_count, when = when)
    } else {
        flk!("antidupl_history_loaded_missing", files = files, groups = group_count, when = when, missing = missing)
    };
    log::info!(
        "Loaded AntiDupl history \"{}\": {} files in {} groups, {} missing",
        path.to_string_lossy(),
        files,
        group_count,
        missing
    );
    app.global::<AntiDuplState>().set_status_text(message.clone().into());
    app.global::<GuiState>().set_info_text(message.into());
    refresh_estimate(app);
    Ok(())
}

fn rerun(app: &MainWindow, index: usize) {
    let metas = load_index_entries();
    let Some(meta) = metas.get(index) else {
        return;
    };
    let path = meta_file_path(&meta.file);
    let history = match read_history(&path) {
        Ok(history) => history,
        Err(error) => {
            app.global::<AntiDuplState>().set_status_text(error.into());
            return;
        }
    };

    let result = rfd::MessageDialog::new()
        .set_title(flk!("antidupl_history_confirm_rerun_title"))
        .set_description(flk!("antidupl_history_confirm_rerun_message"))
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    if result != MessageDialogResult::Yes {
        return;
    }
    if app.global::<AntiDuplState>().get_can_undo() {
        let result = rfd::MessageDialog::new()
            .set_title(flk!("antidupl_history_confirm_load_title"))
            .set_description(flk!("antidupl_history_confirm_load_message"))
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show();
        if result != MessageDialogResult::Ok {
            return;
        }
        actions::finalize_pending(app);
    }

    apply_snapshot(app, &history.scan);
    app.global::<AntiDuplState>().set_history_visible(false);
    app.global::<GuiState>().set_active_tab(ActiveTab::SimilarImagesAntiDupl);
    app.global::<Callabler>().invoke_tab_changed();
    app.set_scanning(true);
    app.set_text_summary_text(app.global::<Translations>().get_searching_text());
    app.invoke_scan_starting(ActiveTab::SimilarImagesAntiDupl);
}

fn apply_snapshot(app: &MainWindow, scan: &ScanSnapshot) {
    let settings = app.global::<Settings>();
    settings.set_similar_images_antidupl_current_difference(scan.max_difference.clamp(0.0, 50.0));
    settings.set_similar_images_antidupl_detect_transformations(scan.detect_transformations);
    settings.set_similar_images_antidupl_ignore_same_size(scan.ignore_same_size);
    settings.set_similar_images_antidupl_ignore_same_resolution(scan.ignore_same_resolution);
    settings.set_similar_images_antidupl_dry_run(scan.dry_run);
    settings.set_excluded_items(scan.excluded_items.clone().into());
    settings.set_allowed_extensions(scan.allowed_extensions.clone().into());
    settings.set_excluded_extensions(scan.excluded_extensions.clone().into());
    settings.set_minimum_file_size(scan.minimum_file_size.to_string().into());
    settings.set_maximum_file_size(scan.maximum_file_size.to_string().into());
    settings.set_recursive_search(scan.recursive_search);
    settings.set_use_cache(scan.use_cache);
    settings.set_ignore_other_filesystems(scan.ignore_other_file_systems);
    settings.set_delete_outdated_cache_entries(scan.delete_outdated_cache_entries);
    settings.set_hide_hard_links(scan.hide_hard_links);
    crate::features::similar_images_antidupl::path_groups::set_config(scan.path_config.clone());
    crate::features::similar_images_antidupl::path_groups::refresh_summary(app);

    let included: Vec<PathBuf> = scan.included_paths.iter().map(PathBuf::from).collect();
    let referenced: Vec<PathBuf> = scan.included_paths_referenced.iter().map(PathBuf::from).collect();
    let excluded: Vec<PathBuf> = scan.excluded_paths.iter().map(PathBuf::from).collect();
    settings.set_included_paths_model(create_included_paths_model_from_pathbuf(&included, &referenced, &[]));
    settings.set_excluded_paths_model(create_excluded_paths_model_from_pathbuf(&excluded));
}

fn delete(app: &MainWindow, index: usize) {
    let mut metas = load_index_entries();
    let Some(meta) = metas.get(index).cloned() else {
        return;
    };
    let result = rfd::MessageDialog::new()
        .set_title(flk!("antidupl_history_confirm_delete_title"))
        .set_description(flk!("antidupl_history_confirm_delete_message"))
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    if result != MessageDialogResult::Yes {
        return;
    }
    let path = meta_file_path(&meta.file);
    if let Err(error) = std::fs::remove_file(&path) {
        app.global::<AntiDuplState>()
            .set_status_text(flk!("antidupl_history_delete_failed", reason = error.to_string()).into());
        return;
    }
    metas.remove(index);
    save_index(&metas);
    if current_file().as_deref() == Some(path.as_path()) {
        set_current(None);
    }
    refresh_popup(app);
}

pub(crate) fn refresh_estimate(app: &MainWindow) {
    let metas = load_index_entries();
    let count = metas.len();
    let total: u64 = metas.iter().map(|meta| meta.bytes).sum();
    let max_entries = clamp_max_entries(app.global::<Settings>().get_similar_images_antidupl_history_max_entries()) as usize;
    let text = if count == 0 {
        flk!("antidupl_history_estimate_empty", max = max_entries)
    } else {
        let projected = (total / count as u64) * max_entries as u64;
        flk!(
            "antidupl_history_estimate_text",
            count = count,
            total = format_size(total, BINARY),
            max = max_entries,
            projected = format_size(projected, BINARY)
        )
    };
    app.global::<AntiDuplState>().set_history_estimate(text.into());
    app.global::<AntiDuplState>().set_history_total(format_size(total, BINARY).into());
}

fn slint_entry(meta: &HistoryMeta) -> AntiDuplHistoryEntry {
    let when = Local
        .timestamp_millis_opt(meta.created_at_ms)
        .single()
        .map_or_else(String::new, |time| time.format("%Y-%m-%d %H:%M:%S").to_string());
    AntiDuplHistoryEntry {
        when: when.into(),
        summary: flk!(
            "antidupl_history_entry_summary",
            groups = meta.groups,
            files = meta.files,
            duration = format_duration(meta.duration_ms)
        )
        .into(),
        roots: meta.roots.join(" | ").into(),
        size: format_size(meta.bytes, BINARY).into(),
    }
}

fn details_text(meta: &HistoryMeta) -> String {
    let when = Local
        .timestamp_millis_opt(meta.created_at_ms)
        .single()
        .map_or_else(String::new, |time| time.format("%Y-%m-%d %H:%M:%S").to_string());
    [
        flk!("antidupl_history_details_created", when = when),
        flk!("antidupl_history_details_result", groups = meta.groups, duplicates = meta.duplicates, files = meta.files),
        flk!("antidupl_history_details_duration", duration = format_duration(meta.duration_ms)),
        flk!("antidupl_history_details_scanned", files = meta.found),
        flk!("antidupl_history_details_roots", roots = meta.roots.join(", ")),
        flk!(
            "antidupl_history_details_settings",
            difference = format!("{:.2}", meta.max_difference),
            transformations = if meta.detect_transformations { "on" } else { "off" },
            same_size = if meta.ignore_same_size { "yes" } else { "no" },
            same_resolution = if meta.ignore_same_resolution { "yes" } else { "no" }
        ),
        flk!("antidupl_history_details_version", version = meta.app_version.as_str()),
        flk!("antidupl_history_details_file", file = meta.file.as_str()),
    ]
    .join("\n")
}

fn format_duration(ms: u64) -> String {
    if ms < 1000 {
        return format!("{ms} ms");
    }
    let seconds = ms / 1000;
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}m {}s", seconds / 60, seconds % 60)
    }
}
