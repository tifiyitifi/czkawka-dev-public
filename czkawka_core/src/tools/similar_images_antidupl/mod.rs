// Dense pixel and disjoint-set loops index buffers whose sizes are checked on creation.
#![allow(clippy::indexing_slicing)]

pub mod core;
mod grouping;
pub mod quality;
mod scope;
mod signature;
#[cfg(test)]
mod tests;
pub mod traits;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use image::imageops::FilterType;
use serde::{Deserialize, Serialize};

use crate::common::model::FileEntry;
use crate::common::tool_data::CommonToolData;
use crate::common::traits::ResultEntry;
use crate::tools::similar_images::GeometricInvariance;

pub const DEFAULT_MAX_DIFFERENCE_PERCENT: f64 = 5.0;
pub const DEFAULT_REDUCED_SIZE: u16 = 32;
pub const ALLOWED_REDUCED_SIZES: &[u16] = &[16, 32, 64, 128];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AntiDuplGroupScope {
    #[default]
    Any,
    IntraOnly,
    InterOnly,
}

impl AntiDuplGroupScope {
    pub const fn index(self) -> i32 {
        match self {
            Self::Any => 0,
            Self::IntraOnly => 1,
            Self::InterOnly => 2,
        }
    }

    pub const fn from_index(value: i32) -> Self {
        match value {
            1 => Self::IntraOnly,
            2 => Self::InterOnly,
            _ => Self::Any,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AntiDuplFolderRule {
    #[default]
    Any,
    SameFolderOnly,
    NoSameFolder,
}

impl AntiDuplFolderRule {
    pub const fn index(self) -> i32 {
        match self {
            Self::Any => 0,
            Self::SameFolderOnly => 1,
            Self::NoSameFolder => 2,
        }
    }

    pub const fn from_index(value: i32) -> Self {
        match value {
            1 => Self::SameFolderOnly,
            2 => Self::NoSameFolder,
            _ => Self::Any,
        }
    }

    pub const fn permits_same_folder(self) -> bool {
        !matches!(self, Self::NoSameFolder)
    }

    pub const fn permits_different_folder(self) -> bool {
        !matches!(self, Self::SameFolderOnly)
    }
}

#[derive(Clone, Debug)]
pub struct AntiDuplPathGroup {
    pub id: u32,
    pub scope: AntiDuplGroupScope,
}

#[derive(Clone, Debug)]
pub struct AntiDuplPathRule {
    pub path: PathBuf,
    pub group: Option<u32>,
    pub folder_rule: AntiDuplFolderRule,
    pub recursive: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimilarImagesAntiDuplEntry {
    pub path: PathBuf,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub modified_date: u64,
    pub side: u16,
    pub pixels: Vec<u8>,
    pub fast: Vec<u8>,
    pub pixel_hash: u64,
    /// AntiDupl blockiness percentage, computed from the full grayscale image.
    #[serde(default)]
    pub blockiness: Option<f32>,
    /// AntiDupl blur radius in pixels, computed from the full grayscale image.
    #[serde(default)]
    pub blurring: Option<f32>,
    /// Difference in basis points (1/1000 of a percent), so the UI can sort without floats.
    pub difference: u32,
}

impl ResultEntry for SimilarImagesAntiDuplEntry {
    fn get_path(&self) -> &Path {
        &self.path
    }
    fn get_modified_date(&self) -> u64 {
        self.modified_date
    }
    fn get_size(&self) -> u64 {
        self.size
    }
}

impl FileEntry {
    fn into_anti_dupl_entry(self) -> SimilarImagesAntiDuplEntry {
        SimilarImagesAntiDuplEntry {
            path: self.path,
            size: self.size,
            width: 0,
            height: 0,
            modified_date: self.modified_date,
            side: DEFAULT_REDUCED_SIZE,
            pixels: Vec::new(),
            fast: Vec::new(),
            pixel_hash: 0,
            blockiness: None,
            blurring: None,
            difference: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SimilarImagesAntiDuplParameters {
    pub max_difference_percent: f64,
    pub reduced_size: u16,
    pub geometric_invariance: GeometricInvariance,
    pub ratio_control: bool,
    pub exclude_images_with_same_size: bool,
    pub exclude_images_with_same_resolution: bool,
    pub image_filter: FilterType,
}

impl Default for SimilarImagesAntiDuplParameters {
    fn default() -> Self {
        Self {
            max_difference_percent: DEFAULT_MAX_DIFFERENCE_PERCENT,
            reduced_size: DEFAULT_REDUCED_SIZE,
            geometric_invariance: GeometricInvariance::Off,
            ratio_control: true,
            exclude_images_with_same_size: false,
            exclude_images_with_same_resolution: false,
            image_filter: FilterType::Lanczos3,
        }
    }
}

impl SimilarImagesAntiDuplParameters {
    pub fn new(
        max_difference_percent: f64,
        reduced_size: u16,
        geometric_invariance: GeometricInvariance,
        ratio_control: bool,
        exclude_images_with_same_size: bool,
        exclude_images_with_same_resolution: bool,
        image_filter: FilterType,
    ) -> Self {
        assert!(ALLOWED_REDUCED_SIZES.contains(&reduced_size), "Unsupported reduced image size {reduced_size}");
        Self {
            max_difference_percent: max_difference_percent.clamp(0.0, 50.0),
            reduced_size,
            geometric_invariance,
            ratio_control,
            exclude_images_with_same_size,
            exclude_images_with_same_resolution,
            image_filter,
        }
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Info {
    pub initial_found_files: usize,
    pub number_of_duplicates: usize,
    pub number_of_groups: usize,
    pub scanning_time: Duration,
}

pub struct SimilarImagesAntiDupl {
    common_data: CommonToolData,
    information: Info,
    params: SimilarImagesAntiDuplParameters,
    images_to_check: BTreeMap<String, SimilarImagesAntiDuplEntry>,
    entries: BTreeMap<String, SimilarImagesAntiDuplEntry>,
    groups: Vec<Vec<SimilarImagesAntiDuplEntry>>,
    path_rules: Vec<scope::ResolvedPathRule>,
}

impl SimilarImagesAntiDupl {
    pub fn new(params: SimilarImagesAntiDuplParameters) -> Self {
        Self {
            common_data: CommonToolData::new(crate::common::model::ToolType::SimilarImagesAntiDupl),
            information: Info::default(),
            params,
            images_to_check: BTreeMap::new(),
            entries: BTreeMap::new(),
            groups: Vec::new(),
            path_rules: Vec::new(),
        }
    }

    /// Assigns the per-path comparison rules and recursion flags. An empty list keeps the
    /// default behaviour, where every pair is compared and the global recursion setting wins.
    pub fn set_path_config(&mut self, groups: &[AntiDuplPathGroup], rules: &[AntiDuplPathRule]) {
        self.path_rules = scope::build_rules(groups, rules);
    }

    pub const fn get_groups(&self) -> &Vec<Vec<SimilarImagesAntiDuplEntry>> {
        &self.groups
    }

    pub const fn get_information(&self) -> Info {
        self.information
    }

    pub fn get_params(&self) -> &SimilarImagesAntiDuplParameters {
        &self.params
    }

    pub fn update_grouped_entries(&mut self, groups: Vec<Vec<SimilarImagesAntiDuplEntry>>) {
        self.groups = groups;
        self.refresh_info();
    }

    /// Removes matching entries from every group and returns the original groups that were
    /// touched, together with their previous position. Used by the Krokiet undo stack.
    pub fn remove_paths(&mut self, paths: &[PathBuf]) -> Vec<(usize, Vec<SimilarImagesAntiDuplEntry>)> {
        let paths: std::collections::HashSet<PathBuf> = paths.iter().cloned().collect();
        let mut touched = Vec::new();
        let mut kept_groups = Vec::with_capacity(self.groups.len());

        for (index, group) in std::mem::take(&mut self.groups).into_iter().enumerate() {
            if group.iter().any(|entry| paths.contains(&entry.path)) {
                touched.push((index, group.clone()));
                let kept: Vec<_> = group.into_iter().filter(|entry| !paths.contains(&entry.path)).collect();
                if kept.len() > 1 {
                    kept_groups.push(kept);
                }
            } else {
                kept_groups.push(group);
            }
        }

        self.groups = kept_groups;
        self.refresh_info();
        touched
    }

    /// Replaces the result with a saved scan. Signatures are not needed for display or actions.
    pub fn set_loaded_groups(&mut self, groups: Vec<Vec<SimilarImagesAntiDuplEntry>>) {
        self.groups = groups;
        self.refresh_info();
    }

    pub fn restore_groups(&mut self, groups: Vec<(usize, Vec<SimilarImagesAntiDuplEntry>)>) {
        for (index, group) in groups {
            let paths: std::collections::HashSet<PathBuf> = group.iter().map(|entry| entry.path.clone()).collect();
            self.groups.retain(|existing| !existing.iter().any(|entry| paths.contains(&entry.path)));
            let insert_at = index.min(self.groups.len());
            self.groups.insert(insert_at, group);
        }
        self.refresh_info();
    }

    pub fn rename_path(&mut self, old: &Path, new: &Path) {
        for group in &mut self.groups {
            for entry in group {
                if entry.path == old {
                    entry.path = new.to_path_buf();
                }
            }
        }
    }

    fn refresh_info(&mut self) {
        self.information.number_of_groups = self.groups.len();
        self.information.number_of_duplicates = self.groups.iter().map(|group| group.len().saturating_sub(1)).sum();
    }
}
