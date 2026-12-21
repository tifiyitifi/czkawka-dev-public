use std::path::PathBuf;
use std::rc::Rc;

use humansize::{BINARY, format_size};
use slint::{ComponentHandle, Model, VecModel};

use super::{ImageInfo, PairInfo};
use crate::{AntiDuplState, GuiState, MainWindow, flk};
pub(super) fn resolve_pixels(resolution: &str) -> u64 {
    let mut parts = resolution.split(['x', 'X']);
    let width = parts.next().and_then(|value| value.trim().parse::<u64>().ok()).unwrap_or(0);
    let height = parts.next().and_then(|value| value.trim().parse::<u64>().ok()).unwrap_or(0);
    width.saturating_mul(height)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Quality {
    pub(super) left_res_better: bool,
    pub(super) left_size_better: bool,
    pub(super) right_res_better: bool,
    pub(super) right_size_better: bool,
}

pub(super) fn quality_flags(left: &ImageInfo, right: &ImageInfo) -> Quality {
    Quality {
        left_res_better: left.pixels > right.pixels,
        left_size_better: left.size_bytes > right.size_bytes,
        right_res_better: right.pixels > left.pixels,
        right_size_better: right.size_bytes > left.size_bytes,
    }
}

pub(super) fn group_title(group: usize, files: usize, pairs: usize) -> String {
    flk!("antidupl_compare_group_title_text", group = group, files = files, pairs = pairs)
}

pub(crate) fn build_pairs(images: &[ImageInfo]) -> Vec<PairInfo> {
    let mut pairs = Vec::with_capacity(images.len().saturating_mul(images.len().saturating_sub(1)) / 2);
    for left in 0..images.len() {
        for right in (left + 1)..images.len() {
            pairs.push(PairInfo {
                pair: 0,
                left,
                right,
                difference_bp: images[left].difference_bp.max(images[right].difference_bp),
            });
        }
    }
    pairs.sort_by_key(|pair| (pair.difference_bp, pair.left, pair.right));
    for (index, pair) in pairs.iter_mut().enumerate() {
        pair.pair = index + 1;
    }
    pairs
}

pub(crate) fn parse_difference_bp(value: &str) -> u32 {
    value
        .trim()
        .trim_end_matches('%')
        .parse::<f64>()
        .map_or(0, |percent| (percent * 1000.0).round().max(0.0) as u32)
}

pub(super) fn format_difference(basis_points: u32) -> String {
    format!("{:.2}%", f64::from(basis_points) / 1000.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    LargerFile,
    HigherResolution,
    LowerBlockiness,
    NewerFile,
}

impl Reason {
    fn text(self) -> String {
        match self {
            Self::LargerFile => flk!("antidupl_details_reason_size_text"),
            Self::HigherResolution => flk!("antidupl_details_reason_resolution_text"),
            Self::LowerBlockiness => flk!("antidupl_details_reason_blockiness_text"),
            Self::NewerFile => flk!("antidupl_details_reason_newer_text"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Recommendation {
    KeepLeft(Reason),
    KeepRight(Reason),
    None,
}

pub(crate) fn recommend(left: &ImageInfo, right: &ImageInfo, difference_bp: u32) -> Recommendation {
    if difference_bp == 0 {
        if left.size_bytes > right.size_bytes {
            return Recommendation::KeepLeft(Reason::LargerFile);
        }
        if right.size_bytes > left.size_bytes {
            return Recommendation::KeepRight(Reason::LargerFile);
        }
        if left.modified_date > right.modified_date {
            return Recommendation::KeepLeft(Reason::NewerFile);
        }
        if right.modified_date > left.modified_date {
            return Recommendation::KeepRight(Reason::NewerFile);
        }
        return Recommendation::None;
    }

    let left_ok = left.size_bytes >= right.size_bytes && left.pixels >= right.pixels && blockiness_not_worse(left, right);
    let right_ok = right.size_bytes >= left.size_bytes && right.pixels >= left.pixels && blockiness_not_worse(right, left);
    match (left_ok, right_ok) {
        (true, false) => Recommendation::KeepLeft(reason_for(left, right)),
        (false, true) => Recommendation::KeepRight(reason_for(right, left)),
        _ => Recommendation::None,
    }
}

fn blockiness_not_worse(candidate: &ImageInfo, other: &ImageInfo) -> bool {
    match (candidate.blockiness, other.blockiness) {
        (Some(candidate), Some(other)) => candidate <= other,
        _ => true,
    }
}

fn reason_for(candidate: &ImageInfo, other: &ImageInfo) -> Reason {
    if candidate.size_bytes > other.size_bytes {
        Reason::LargerFile
    } else if candidate.pixels > other.pixels {
        Reason::HigherResolution
    } else {
        Reason::LowerBlockiness
    }
}

pub(super) fn open_details(app: &MainWindow) {
    let gui = app.global::<GuiState>();
    let images = gui.get_compare_images();
    let left_idx = gui.get_compare_left_idx();
    let right_idx = gui.get_compare_right_idx();
    if left_idx < 0 || right_idx < 0 || left_idx as usize >= images.row_count() || right_idx as usize >= images.row_count() {
        return;
    }
    let left_image = images.row_data(left_idx as usize).expect("left_idx is within compare_images bounds");
    let right_image = images.row_data(right_idx as usize).expect("right_idx is within compare_images bounds");
    let left = image_info(&left_image);
    let right = image_info(&right_image);

    let state = app.global::<AntiDuplState>();
    let pair_difference = if state.get_compare_pair_selected() >= 0 {
        state
            .get_compare_pairs()
            .row_data(state.get_compare_pair_selected() as usize)
            .map_or_else(|| parse_difference_bp(&left_image.similarity), |pair| parse_difference_bp(&pair.difference))
    } else {
        left.difference_bp.max(right.difference_bp)
    };

    let rows = vec![
        detail_row(
            flk!("antidupl_details_difference_text"),
            format_difference(pair_difference),
            format_difference(pair_difference),
            false,
            false,
        ),
        detail_row(
            flk!("antidupl_details_size_text"),
            format_size(left.size_bytes, BINARY),
            format_size(right.size_bytes, BINARY),
            left.size_bytes > right.size_bytes,
            right.size_bytes > left.size_bytes,
        ),
        detail_row(
            flk!("antidupl_details_dimensions_text"),
            left.resolution.clone(),
            right.resolution.clone(),
            left.pixels > right.pixels,
            right.pixels > left.pixels,
        ),
        detail_row(
            flk!("antidupl_details_pixels_text"),
            left.pixels.to_string(),
            right.pixels.to_string(),
            left.pixels > right.pixels,
            right.pixels > left.pixels,
        ),
        detail_row(
            flk!("antidupl_details_blockiness_text"),
            left.blockiness.map_or_else(|| "-".to_string(), |value| format!("{value:.2}%")),
            right.blockiness.map_or_else(|| "-".to_string(), |value| format!("{value:.2}%")),
            false,
            false,
        ),
        detail_row(
            flk!("antidupl_details_blurring_text"),
            left.blurring.map_or_else(|| "-".to_string(), |value| format!("{value:.2}")),
            right.blurring.map_or_else(|| "-".to_string(), |value| format!("{value:.2}")),
            false,
            false,
        ),
        detail_row(
            flk!("antidupl_details_modified_text"),
            left_image.modification_date.to_string(),
            right_image.modification_date.to_string(),
            false,
            false,
        ),
    ];
    state.set_details_rows(Rc::new(VecModel::from(rows)).into());
    state.set_details_title(flk!("antidupl_details_title_text").into());
    let recommendation = match recommend(&left, &right, pair_difference) {
        Recommendation::KeepLeft(reason) => flk!("antidupl_details_keep_left_text", reason = reason.text()),
        Recommendation::KeepRight(reason) => flk!("antidupl_details_keep_right_text", reason = reason.text()),
        Recommendation::None => flk!("antidupl_details_no_recommendation_text"),
    };
    state.set_details_recommendation(recommendation.into());
    state.set_details_visible(true);
    state.set_help_visible(false);
    state.set_hotkey_visible(false);
}

fn detail_row(label: String, left: String, right: String, left_better: bool, right_better: bool) -> crate::AntiDuplDetailRow {
    crate::AntiDuplDetailRow {
        label: label.into(),
        left: left.into(),
        right: right.into(),
        left_better,
        right_better,
    }
}

fn image_info(image: &crate::CompareImageData) -> ImageInfo {
    let path = image.path.to_string();
    let resolution = image.resolution.to_string();
    let metadata = std::fs::metadata(&path).ok();
    let modified_date = metadata
        .as_ref()
        .and_then(|metadata| metadata.modified().ok())
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_secs());
    let quality = crate::features::similar_images_antidupl::quality::get(std::path::Path::new(&path));
    ImageInfo {
        path: PathBuf::from(&path),
        name: image.name.to_string(),
        dir: image.dir.to_string(),
        resolution: resolution.clone(),
        size: image.size.to_string(),
        difference_bp: parse_difference_bp(&image.similarity),
        pixels: resolve_pixels(&resolution),
        size_bytes: metadata.as_ref().map_or(0, |metadata| metadata.len()),
        modified_date,
        blockiness: quality.map(|quality| quality.blockiness),
        blurring: quality.map(|quality| quality.blurring),
    }
}
