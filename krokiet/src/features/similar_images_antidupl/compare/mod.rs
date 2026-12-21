use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use humansize::{BINARY, format_size};
use log::debug;
use slint::{ComponentHandle, Model, VecModel};

use crate::connect_scan::get_dt_timestamp_string;
use crate::shared_models::SharedModels;
use crate::{AntiDuplCallabler, AntiDuplGroupRow, AntiDuplPairRow, AntiDuplState, CompareImageData, GuiState, MainWindow, flk};

mod cache;
mod details;
mod loader;
#[cfg(test)]
mod tests;

use cache::CachedGroup;
use details::{build_pairs, format_difference, group_title, open_details, quality_flags};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ImageInfo {
    pub path: PathBuf,
    pub name: String,
    pub dir: String,
    pub resolution: String,
    pub size: String,
    pub difference_bp: u32,
    pub pixels: u64,
    pub size_bytes: u64,
    pub modified_date: u64,
    pub blockiness: Option<f32>,
    pub blurring: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PairInfo {
    pub pair: usize,
    pub left: usize,
    pub right: usize,
    pub difference_bp: u32,
}

pub(crate) fn set_shared_models(shared: Arc<Mutex<SharedModels>>) {
    cache::set_shared_models(shared);
}

pub(crate) fn connect(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_select_pair(move |left, right| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        select_pair(&app, left, right);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_pair_prev(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        move_pair_selection(&app, -1);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_pair_next(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        move_pair_selection(&app, 1);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_pair_step(move |delta| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        move_pair_selection(&app, delta);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_group_step(move |delta| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        move_group_selection(&app, delta);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_close_compare(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        crate::connect_compare::close_compare(&app);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_open_image(move |left| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let Some(path) = compare_path(&app, left) else {
            return;
        };
        open_path(&path);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_open_both_images(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        for left in [true, false] {
            if let Some(path) = compare_path(&app, left) {
                open_path(&path);
            }
        }
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_open_both_folders(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let mut folders: Vec<String> = Vec::new();
        for left in [true, false] {
            let Some(path) = compare_path(&app, left) else {
                continue;
            };
            let Some(parent) = std::path::Path::new(&path).parent() else {
                continue;
            };
            let parent = parent.to_string_lossy().into_owned();
            if !folders.contains(&parent) {
                folders.push(parent);
            }
        }
        for folder in folders {
            open_path(&folder);
        }
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_copy_paths(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let paths: Vec<String> = [true, false].into_iter().filter_map(|left| compare_path(&app, left)).collect();
        if paths.is_empty() {
            return;
        }
        crate::connect_row_selection::clipboard::set_clipboard(paths.join("\n"));
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_sync_pair_selection(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        sync_pair_selection(&app);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_select_group(move |header_idx| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if header_idx < 0 {
            return;
        }
        crate::connect_compare::open_compare_group(&app, header_idx as usize);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_open_details(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        open_details(&app);
    });

    let weak = app.as_weak();
    app.global::<AntiDuplCallabler>().on_close_details(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        app.global::<AntiDuplState>().set_details_visible(false);
    });
}

fn compare_path(app: &MainWindow, left: bool) -> Option<String> {
    let gui_state = app.global::<GuiState>();
    let images = gui_state.get_compare_images();
    let index = if left { gui_state.get_compare_left_idx() } else { gui_state.get_compare_right_idx() };
    if index < 0 {
        return None;
    }
    images.row_data(index as usize).map(|image| image.path.to_string())
}

fn open_path(path: &str) {
    if let Err(error) = open::that_detached(path) {
        log::error!("Failed to open \"{path}\": {error}");
    }
}

pub(crate) fn set_groups(app: &MainWindow, groups: Vec<Vec<czkawka_core::tools::similar_images_antidupl::SimilarImagesAntiDuplEntry>>) {
    cache::set_from_groups(groups);
    rebuild_group_rows(app);
}

pub(crate) fn clear_cache() {
    cache::clear();
}

pub(crate) fn refresh_after_model_change(app: &MainWindow, shared_models: &Arc<Mutex<SharedModels>>) {
    if !cache::is_present() {
        return;
    }
    let groups = {
        let shared = shared_models.lock().expect("Shared models poisoned");
        shared
            .shared_similar_images_antidupl_state
            .as_ref()
            .map(|tool| tool.get_groups().clone())
            .unwrap_or_default()
    };
    cache::set_from_groups(groups);
    rebuild_group_rows(app);
}

pub(crate) fn request_pair(app: &MainWindow, left_idx: i32, right_idx: i32) {
    let images = app.global::<GuiState>().get_compare_images();
    let (Ok(left), Ok(right)) = (u32::try_from(left_idx), u32::try_from(right_idx)) else {
        return;
    };
    let (Some(left), Some(right)) = (images.row_data(left as usize), images.row_data(right as usize)) else {
        return;
    };
    loader::request_pair(app, left_idx, right_idx, left.path.to_string(), right.path.to_string());
}

pub(crate) fn cancel_loading(app: &MainWindow) {
    loader::cancel(app);
}

pub(crate) fn open_group(app: &MainWindow, header_idx: usize) -> bool {
    let model = app.get_similar_images_antidupl_model();
    cache::ensure(&model);
    let Some(group) = cache::group(header_idx) else {
        return false;
    };
    loader::cancel(app);

    let gui_state = app.global::<GuiState>();
    gui_state.set_compare_current_group_header_flat_idx(header_idx as i32);
    let (has_prev, has_next) = cache::adjacent(header_idx);
    gui_state.set_compare_has_prev_group(has_prev);
    gui_state.set_compare_has_next_group(has_next);
    gui_state.set_compare_loading(false);
    gui_state.set_compare_cancelling(false);
    gui_state.set_compare_visible(true);
    gui_state.set_compare_images(Rc::new(VecModel::from(build_compare_images(app, &group))).into());
    gui_state.set_compare_left_idx(-1);
    gui_state.set_compare_right_idx(-1);
    gui_state.set_compare_left_image(slint::Image::default());
    gui_state.set_compare_right_image(slint::Image::default());
    gui_state.set_compare_diff_image(slint::Image::default());

    rebuild_group_rows(app);
    rebuild_pairs_for_group(app, &group);
    if let Some(pair) = app.global::<AntiDuplState>().get_compare_pairs().row_data(0) {
        crate::connect_compare::set_compare_pair(app, pair.left_idx, pair.right_idx);
        sync_pair_selection(app);
    } else {
        app.global::<AntiDuplState>().set_pair_loading(false);
    }
    debug!(
        "AntiDupl open group: header={header_idx} files={} pairs={}",
        group.files(),
        app.global::<AntiDuplState>().get_compare_pairs().row_count()
    );
    true
}

fn build_compare_images(app: &MainWindow, group: &CachedGroup) -> Vec<CompareImageData> {
    let model = app.get_similar_images_antidupl_model();
    group
        .images
        .iter()
        .enumerate()
        .map(|(offset, image)| {
            let flat_idx = group.header_idx + 1 + offset;
            let checked = model.row_data(flat_idx).is_some_and(|row| row.checked);
            CompareImageData {
                path: image.path.to_string_lossy().to_string().into(),
                dir: image.dir.as_str().into(),
                name: image.name.as_str().into(),
                size: image.size.as_str().into(),
                resolution: image.resolution.as_str().into(),
                modification_date: get_dt_timestamp_string(image.modified_date).into(),
                similarity: format_difference(image.difference_bp).into(),
                blockiness: format_blockiness_value(image.blockiness).into(),
                blurring: format_blurring_value(image.blurring).into(),
                checked,
                thumbnail: slint::Image::default(),
                flat_idx: flat_idx as i32,
            }
        })
        .collect()
}

fn format_blockiness_value(value: Option<f32>) -> String {
    value.map_or_else(|| "-".to_string(), |value| format!("{value:.2}%"))
}

fn format_blurring_value(value: Option<f32>) -> String {
    value.map_or_else(|| "-".to_string(), |value| format!("{value:.2}"))
}

fn rebuild_pairs_for_group(app: &MainWindow, group: &CachedGroup) {
    let infos = &group.images;
    let mut pairs = build_pairs(infos);
    pairs.retain(|pair| {
        let left = infos.get(pair.left).expect("pair.left is an index into images");
        let right = infos.get(pair.right).expect("pair.right is an index into images");
        !crate::features::similar_images_antidupl::ignore::is_pair_ignored(&left.path, left.size_bytes, left.modified_date, &right.path, right.size_bytes, right.modified_date)
    });
    for (index, pair) in pairs.iter_mut().enumerate() {
        pair.pair = index + 1;
    }
    let rows: Vec<AntiDuplPairRow> = pairs
        .iter()
        .map(|pair| {
            let left = infos.get(pair.left).expect("pair.left is an index into images");
            let right = infos.get(pair.right).expect("pair.right is an index into images");
            let quality = quality_flags(left, right);
            AntiDuplPairRow {
                pair: pair.pair as i32,
                left_idx: pair.left as i32,
                right_idx: pair.right as i32,
                difference: format_difference(pair.difference_bp).into(),
                left_name: left.name.as_str().into(),
                left_dir: left.dir.as_str().into(),
                left_resolution: left.resolution.as_str().into(),
                left_size: left.size.as_str().into(),
                right_name: right.name.as_str().into(),
                right_dir: right.dir.as_str().into(),
                right_resolution: right.resolution.as_str().into(),
                right_size: right.size.as_str().into(),
                left_res_better: quality.left_res_better,
                left_size_better: quality.left_size_better,
                right_res_better: quality.right_res_better,
                right_size_better: quality.right_size_better,
            }
        })
        .collect();

    let state = app.global::<AntiDuplState>();
    state.set_compare_pairs(Rc::new(VecModel::from(rows)).into());
    state.set_compare_group_text(group_title(group.index, infos.len(), pairs.len()).into());
    sync_pair_selection(app);
    refresh_position(app);
}

pub(crate) fn rebuild_groups(app: &MainWindow) {
    cache::ensure(&app.get_similar_images_antidupl_model());
    rebuild_group_rows(app);
}

fn rebuild_group_rows(app: &MainWindow) {
    let current_header = app.global::<GuiState>().get_compare_current_group_header_flat_idx();
    let groups = cache::summaries();

    let rows: Vec<AntiDuplGroupRow> = groups
        .iter()
        .map(|group| AntiDuplGroupRow {
            index: group.index as i32,
            header_idx: group.header_idx as i32,
            files: group.files as i32,
            text: flk!("antidupl_group_header", group = group.index, files = group.files, size = format_size(group.size, BINARY)).into(),
            folder: group.folder.as_str().into(),
            current: group.header_idx as i32 == current_header,
        })
        .collect();

    let total_files: usize = groups.iter().map(|group| group.files).sum();
    let selected = groups.iter().position(|group| group.header_idx as i32 == current_header).map_or(-1, |index| index as i32);
    let state = app.global::<AntiDuplState>();
    state.set_all_groups(Rc::new(VecModel::from(rows)).into());
    state.set_compare_group_selected(selected);
    state.set_compare_groups_summary(flk!("antidupl_compare_groups_summary_text", groups = groups.len(), files = total_files).into());
    refresh_position(app);
}

fn select_pair(app: &MainWindow, left: i32, right: i32) {
    debug!("AntiDupl select pair: left={left} right={right}");
    if left == right || left < 0 || right < 0 {
        return;
    }
    crate::connect_compare::set_compare_pair(app, left, right);
    sync_pair_selection(app);
}

fn move_pair_selection(app: &MainWindow, delta: i32) {
    let state = app.global::<AntiDuplState>();
    let pairs = state.get_compare_pairs();
    let Some(target) = step_target(state.get_compare_pair_selected(), pairs.row_count(), delta) else {
        return;
    };
    let pair = pairs.row_data(target).expect("target is within compare_pairs bounds");
    select_pair(app, pair.left_idx, pair.right_idx);
}

fn move_group_selection(app: &MainWindow, delta: i32) {
    cache::ensure(&app.get_similar_images_antidupl_model());
    let state = app.global::<AntiDuplState>();
    let groups = state.get_all_groups();
    let Some(target) = step_target(state.get_compare_group_selected(), groups.row_count(), delta) else {
        return;
    };
    let group = groups.row_data(target).expect("target is within all_groups bounds");
    crate::connect_compare::open_compare_group(app, group.header_idx as usize);
}

fn step_target(current: i32, count: usize, delta: i32) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let last = count as i32 - 1;
    if current < 0 {
        return Some(if delta < 0 { last as usize } else { 0 });
    }
    Some((current.saturating_add(delta)).clamp(0, last) as usize)
}

fn sync_pair_selection(app: &MainWindow) {
    let state = app.global::<AntiDuplState>();
    let pairs = state.get_compare_pairs();
    let gui = app.global::<GuiState>();
    let left = gui.get_compare_left_idx();
    let right = gui.get_compare_right_idx();
    let selected = pairs
        .iter()
        .position(|pair| (pair.left_idx == left && pair.right_idx == right) || (pair.left_idx == right && pair.right_idx == left))
        .map_or(-1, |index| index as i32);
    state.set_compare_pair_selected(selected);

    if selected >= 0 {
        let pair = pairs.row_data(selected as usize).expect("selected is within compare_pairs bounds");
        state.set_left_res_better(pair.left_res_better);
        state.set_left_size_better(pair.left_size_better);
        state.set_right_res_better(pair.right_res_better);
        state.set_right_size_better(pair.right_size_better);
    } else {
        state.set_left_res_better(false);
        state.set_left_size_better(false);
        state.set_right_res_better(false);
        state.set_right_size_better(false);
    }
    refresh_position(app);
}

pub(crate) fn refresh_position(app: &MainWindow) {
    let state = app.global::<AntiDuplState>();
    let groups = state.get_all_groups();
    let pairs = state.get_compare_pairs();
    let group = state.get_compare_group_selected();
    let pair = state.get_compare_pair_selected();
    let text = if group < 0 || groups.row_count() == 0 {
        String::new()
    } else {
        let group_number = (group + 1) as usize;
        let group_count = groups.row_count();
        if pair >= 0 && pairs.row_count() > 0 {
            let pair_number = (pair + 1) as usize;
            let pair_count = pairs.row_count();
            flk!(
                "antidupl_compare_position_text",
                group = group_number,
                groups = group_count,
                pair = pair_number,
                pairs = pair_count
            )
        } else {
            flk!("antidupl_compare_group_position_text", group = group_number, groups = group_count)
        }
    };
    state.set_compare_position_text(text.into());
}
