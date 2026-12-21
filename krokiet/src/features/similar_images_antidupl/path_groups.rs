use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::features::similar_images_antidupl::path_config::AntiDuplPathConfig;
pub(crate) use crate::features::similar_images_antidupl::path_group_connect::connect;
use crate::features::similar_images_antidupl::path_group_rows::{
    config_from_rows, default_group_name, model_to_rows, next_group_id, rows_from_config, rows_to_model, ungrouped_name,
};
use crate::features::similar_images_antidupl::{path_configs_store, path_selection};
use crate::{AntiDuplPathRow, AntiDuplState, MainWindow, Settings, flk};

#[derive(Clone, Debug)]
pub(crate) struct GroupData {
    pub(crate) id: i32,
    pub(crate) name: String,
    pub(crate) scope: i32,
}

#[derive(Clone, Debug)]
pub(crate) struct PathData {
    pub(crate) path: String,
    pub(crate) same_folder_only: bool,
    pub(crate) no_same_folder: bool,
    pub(crate) recursive: bool,
}

pub(crate) fn included_paths(app: &MainWindow) -> Vec<String> {
    app.global::<Settings>().get_included_paths_model().iter().map(|row| row.path.to_string()).collect()
}

pub(crate) fn read_rows(app: &MainWindow) -> Vec<AntiDuplPathRow> {
    app.global::<AntiDuplState>().get_path_rows().iter().collect()
}

fn write_rows(app: &MainWindow, rows: Vec<AntiDuplPathRow>) {
    app.global::<AntiDuplState>().set_path_rows(ModelRc::new(VecModel::from(rows)));
}

fn anchor_cell() -> &'static std::sync::Mutex<Option<String>> {
    static ANCHOR: std::sync::OnceLock<std::sync::Mutex<Option<String>>> = std::sync::OnceLock::new();
    ANCHOR.get_or_init(|| std::sync::Mutex::new(None))
}

pub(crate) fn get_anchor() -> Option<String> {
    anchor_cell().lock().expect("AntiDupl path selection anchor lock poisoned").clone()
}

pub(crate) fn set_anchor(anchor: Option<String>) {
    *anchor_cell().lock().expect("AntiDupl path selection anchor lock poisoned") = anchor;
}

fn row_changed(old: &AntiDuplPathRow, new: &AntiDuplPathRow) -> bool {
    old.kind != new.kind
        || old.id != new.id
        || old.name != new.name
        || old.scope != new.scope
        || old.path != new.path
        || old.same_folder_only != new.same_folder_only
        || old.no_same_folder != new.no_same_folder
        || old.recursive != new.recursive
        || old.selected != new.selected
}

fn commit_rows(app: &MainWindow, old: &[AntiDuplPathRow], new: &[AntiDuplPathRow]) {
    let model = app.global::<AntiDuplState>().get_path_rows();
    for (index, (before, after)) in old.iter().zip(new.iter()).enumerate() {
        if row_changed(before, after) {
            model.set_row_data(index, after.clone());
        }
    }
}

fn sync_selection(app: &MainWindow, rows: &[AntiDuplPathRow]) {
    let count = path_selection::selected_count(rows);
    let state = app.global::<AntiDuplState>();
    state.set_path_rows_selected_count(i32::try_from(count).unwrap_or(i32::MAX));
    let text = if count == 0 {
        SharedString::default()
    } else {
        flk!("antidupl_path_groups_selected", count = count).into()
    };
    state.set_path_groups_selection_text(text);
}

pub(crate) fn update_rows(app: &MainWindow, rows: &[AntiDuplPathRow]) {
    let old = read_rows(app);
    commit_rows(app, &old, rows);
    sync_selection(app, rows);
}

fn write_rows_preserving_selection(app: &MainWindow, mut rows: Vec<AntiDuplPathRow>) {
    let selected = path_selection::selected_paths(&read_rows(app));
    path_selection::restore(&mut rows, &selected);
    write_rows(app, rows.clone());
    sync_selection(app, &rows);
}

pub(crate) fn set_path_menu_state(app: &MainWindow, kind: i32, group_row: i32, rows: &[AntiDuplPathRow]) {
    let state = app.global::<AntiDuplState>();
    state.set_path_menu_kind(kind);
    state.set_path_menu_group_row(group_row);
    state.set_path_menu_folder_state(path_selection::folder_state(rows));
    state.set_path_menu_recursion_state(path_selection::recursion_state(rows));
}

pub(crate) fn group_id_at(app: &MainWindow, target_index: i32) -> i32 {
    app.global::<AntiDuplState>()
        .get_path_group_target_ids()
        .iter()
        .nth(usize::try_from(target_index).unwrap_or(usize::MAX))
        .unwrap_or(-1)
}

fn refresh_targets(app: &MainWindow) {
    let rows = read_rows(app);
    let mut names: Vec<SharedString> = Vec::new();
    let mut ids: Vec<i32> = Vec::new();
    for row in rows {
        if row.kind != 0 {
            continue;
        }
        names.push(if row.id == -1 { ungrouped_name() } else { row.name });
        ids.push(row.id);
    }
    let state = app.global::<AntiDuplState>();
    let previous = state.get_path_group_target_index();
    let previous_id = state.get_path_group_target_ids().iter().nth(usize::try_from(previous).unwrap_or(usize::MAX));
    state.set_path_group_target_names(ModelRc::new(VecModel::from(names.clone())));
    state.set_path_group_target_ids(ModelRc::new(VecModel::from(ids.clone())));
    let index = previous_id.and_then(|id| ids.iter().position(|candidate| *candidate == id)).unwrap_or(0);
    state.set_path_group_target_index(i32::try_from(index).unwrap_or(0));
}

pub(crate) fn refresh_summary(app: &MainWindow) {
    let config = current_config();
    let paths = included_paths(app).len();
    app.global::<AntiDuplState>().set_path_groups_summary(summary_text(config.groups.len(), paths));
}

fn summary_text(groups: usize, paths: usize) -> SharedString {
    flk!("antidupl_path_groups_summary", groups = groups, paths = paths).into()
}

fn refresh_summary_from_rows(app: &MainWindow) {
    let rows = read_rows(app);
    let groups = rows.iter().filter(|row| row.kind == 0 && row.id != -1).count();
    let paths = rows.iter().filter(|row| row.kind == 1).count();
    app.global::<AntiDuplState>().set_path_groups_summary(summary_text(groups, paths));
}

pub(crate) fn open(app: &MainWindow) {
    let included = included_paths(app);
    let mut config = current_config();
    config.prune(&included);
    config.redraw_next_id();

    let default_recursive = app.global::<Settings>().get_recursive_search();
    let rows = rows_from_config(&config, &included, default_recursive);
    write_rows(app, rows.clone());
    set_anchor(None);
    let state = app.global::<AntiDuplState>();
    state.set_path_groups_tab(0);
    state.set_path_text_focus_id(-1);
    state.set_path_groups_visible(true);
    state.set_path_groups_summary(summary_text(config.groups.len(), included.len()));
    state.set_status_text(SharedString::default());
    sync_selection(app, &rows);

    refresh_targets(app);
    crate::features::similar_images_antidupl::path_configs_ui::refresh(app);
}

pub(crate) fn add_group(app: &MainWindow) {
    let rows = read_rows(app);
    let (mut groups, mut paths) = rows_to_model(&rows);
    let id = next_group_id(&groups);
    let ungrouped = groups.len() - 1;
    groups.insert(
        ungrouped,
        GroupData {
            id,
            name: default_group_name(groups.len()),
            scope: 0,
        },
    );
    paths.insert(ungrouped, Vec::new());
    write_rows_preserving_selection(app, model_to_rows(&groups, &paths));
    refresh_targets(app);
    refresh_summary_from_rows(app);
}

pub(crate) fn delete_group(app: &MainWindow, row_index: i32) {
    let rows = read_rows(app);
    let Some(row) = rows.get(usize::try_from(row_index).unwrap_or(usize::MAX)) else {
        return;
    };
    if row.kind != 0 || row.id < 0 {
        return;
    }
    let group_id = row.id;
    let (mut groups, mut paths) = rows_to_model(&rows);
    let Some(index) = groups.iter().position(|group| group.id == group_id) else {
        return;
    };
    let removed_paths = paths.remove(index);
    groups.remove(index);
    if let Some(ungrouped) = groups.iter().position(|group| group.id == -1)
        && let Some(target) = paths.get_mut(ungrouped)
    {
        target.extend(removed_paths);
    }
    write_rows_preserving_selection(app, model_to_rows(&groups, &paths));
    refresh_targets(app);
    refresh_summary_from_rows(app);
}

pub(crate) fn move_path(app: &MainWindow, path: &str, group_id: i32) {
    let rows = read_rows(app);
    let selected = path_selection::selected_paths(&rows);
    let paths_to_move = if selected.iter().any(|candidate| candidate == path) {
        selected
    } else {
        vec![path.to_string()]
    };
    move_paths_to_group(app, &paths_to_move, group_id);
}

pub(crate) fn move_paths_to_group(app: &MainWindow, paths_to_move: &[String], group_id: i32) {
    if paths_to_move.is_empty() {
        return;
    }
    let rows = read_rows(app);
    let (groups, mut grouped_paths) = rows_to_model(&rows);
    let Some(target) = groups.iter().position(|group| group.id == group_id) else {
        return;
    };
    let mut moved = Vec::new();
    for group_paths in &mut grouped_paths {
        let mut index = 0;
        while index < group_paths.len() {
            if paths_to_move.iter().any(|path| path == &group_paths[index].path) {
                moved.push(group_paths.remove(index));
            } else {
                index += 1;
            }
        }
    }
    if moved.is_empty() {
        return;
    }
    grouped_paths[target].append(&mut moved);
    let selection = if path_selection::selected_count(&rows) > 0 {
        path_selection::selected_paths(&rows)
    } else {
        paths_to_move.to_vec()
    };
    let mut rebuilt = model_to_rows(&groups, &grouped_paths);
    path_selection::restore(&mut rebuilt, &selection);
    write_rows(app, rebuilt.clone());
    sync_selection(app, &rebuilt);
    refresh_targets(app);
}

pub(crate) fn move_selected(app: &MainWindow, target_index: i32) {
    let rows = read_rows(app);
    let paths = path_selection::selected_paths(&rows);
    move_paths_to_group(app, &paths, group_id_at(app, target_index));
}

pub(crate) fn reset(app: &MainWindow) {
    let rows = read_rows(app);
    let (_, paths) = rows_to_model(&rows);
    let mut all_paths = Vec::new();
    for group_paths in paths {
        for mut path in group_paths {
            path.same_folder_only = false;
            path.no_same_folder = false;
            all_paths.push(path);
        }
    }
    let groups = [GroupData {
        id: -1,
        name: String::new(),
        scope: 0,
    }];
    let paths = [all_paths];
    let rows = model_to_rows(&groups, &paths);
    write_rows(app, rows.clone());
    set_anchor(None);
    sync_selection(app, &rows);
    refresh_targets(app);
    refresh_summary_from_rows(app);
}

pub(crate) fn apply(app: &MainWindow) {
    let rows = read_rows(app);
    let config = config_from_rows(&rows);
    set_config(config);
    refresh_summary(app);
    let state = app.global::<AntiDuplState>();
    state.set_path_text_focus_id(-1);
    state.set_path_groups_visible(false);
}

fn current_config_cell() -> &'static std::sync::Mutex<AntiDuplPathConfig> {
    static CONFIG: std::sync::OnceLock<std::sync::Mutex<AntiDuplPathConfig>> = std::sync::OnceLock::new();
    CONFIG.get_or_init(|| std::sync::Mutex::new(AntiDuplPathConfig::default()))
}

pub(crate) fn set_config(config: AntiDuplPathConfig) {
    *current_config_cell().lock().expect("AntiDupl path configuration lock poisoned") = config;
}

pub(crate) fn current_config() -> AntiDuplPathConfig {
    current_config_cell().lock().expect("AntiDupl path configuration lock poisoned").clone()
}

/// Applies a saved configuration without touching the scan options.
pub(crate) fn restore_saved(app: &MainWindow, saved: &path_configs_store::SavedPathConfig) {
    let included: Vec<std::path::PathBuf> = saved.included.iter().map(std::path::PathBuf::from).collect();
    let referenced: Vec<std::path::PathBuf> = saved.referenced.iter().map(std::path::PathBuf::from).collect();
    let excluded: Vec<std::path::PathBuf> = saved.excluded.iter().map(std::path::PathBuf::from).collect();
    let settings = app.global::<Settings>();
    settings.set_included_paths_model(crate::common::create_included_paths_model_from_pathbuf(&included, &referenced, &[]));
    settings.set_excluded_paths_model(crate::common::create_excluded_paths_model_from_pathbuf(&excluded));

    set_config(saved.config.clone());
    let mut config = saved.config.clone();
    config.redraw_next_id();
    let default_recursive = settings.get_recursive_search();
    let rows = rows_from_config(&config, &saved.included, default_recursive);
    write_rows(app, rows.clone());
    set_anchor(None);
    sync_selection(app, &rows);
    refresh_summary(app);
    refresh_targets(app);
}

/// Builds the persisted configuration from a list of rows. Used by the saved-config editor.
pub(crate) fn config_of_rows(rows: &[AntiDuplPathRow]) -> AntiDuplPathConfig {
    config_from_rows(rows)
}

pub(crate) fn rows_of_current_editor(app: &MainWindow) -> Vec<AntiDuplPathRow> {
    read_rows(app)
}
