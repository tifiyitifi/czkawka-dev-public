pub mod archive;
mod archive_7z;
pub(crate) mod archive_cache;
mod archive_rar;
pub mod core;
mod decode;
mod grouping;
pub mod rewrite;
mod rewrite_journal;
mod rewrite_space;
#[cfg(test)]
mod tests;
pub mod traits;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::common::model::FileEntry;
use crate::common::tool_data::CommonToolData;
use crate::common::traits::ResultEntry;
use crate::tools::images_with_qr::archive::ArchiveMember;
use crate::tools::similar_images::SimilarImagesParameters;

pub type ImHash = Vec<u8>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImagesWithQrEntry {
    pub path: PathBuf,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub modified_date: u64,
    pub payloads: Vec<String>,
    pub hashes: Vec<ImHash>,
    pub difference: u32,
    #[serde(default)]
    pub archive: Option<ArchiveMember>,
    #[serde(skip)]
    pub preview_path: Option<PathBuf>,
}

impl ImagesWithQrEntry {
    pub fn identity_key(&self) -> String {
        match &self.archive {
            Some(member) => format!("{}#{}", member.archive_path.to_string_lossy(), member.index),
            None => self.path.to_string_lossy().to_string(),
        }
    }

    pub(crate) fn cmp_order(left: &Self, right: &Self) -> std::cmp::Ordering {
        match (&left.archive, &right.archive) {
            (Some(left_member), Some(right_member)) => left_member
                .archive_path
                .to_string_lossy()
                .cmp(&right_member.archive_path.to_string_lossy())
                .then_with(|| archive::natural_cmp(&left_member.name, &right_member.name))
                .then_with(|| left_member.index.cmp(&right_member.index)),
            (None, None) => left.path.to_string_lossy().cmp(&right.path.to_string_lossy()),
            (None, Some(_)) => std::cmp::Ordering::Less,
            (Some(_), None) => std::cmp::Ordering::Greater,
        }
    }
}

impl ResultEntry for ImagesWithQrEntry {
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
    fn into_images_with_qr_entry(self) -> ImagesWithQrEntry {
        ImagesWithQrEntry {
            path: self.path,
            size: self.size,
            width: 0,
            height: 0,
            modified_date: self.modified_date,
            payloads: Vec::new(),
            hashes: Vec::new(),
            difference: 0,
            archive: None,
            preview_path: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QrImageGroup {
    pub payloads: Vec<String>,
    pub files: Vec<ImagesWithQrEntry>,
    /// Whether visual similarity was compared for this group; false leaves the similarity column blank.
    #[serde(default = "default_compared")]
    pub compared: bool,
    /// Path scope of a path or single-archive group, used for its header and stable row identity.
    #[serde(default)]
    pub scope_path: Option<PathBuf>,
}

fn default_compared() -> bool {
    true
}

impl QrImageGroup {
    pub fn total_size(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    /// The archive path shared by every member, when the group belongs to one archive.
    pub fn archive_path(&self) -> Option<&Path> {
        let first = self.files.first()?;
        let archive_path = &first.archive.as_ref()?.archive_path;
        self.files
            .iter()
            .all(|entry| entry.archive.as_ref().is_some_and(|member| member.archive_path == *archive_path))
            .then_some(archive_path.as_path())
    }

    /// Number of distinct QR content sets across the group members.
    pub fn payload_set_count(&self) -> usize {
        self.files
            .iter()
            .map(|entry| {
                let mut payloads = entry.payloads.clone();
                payloads.sort();
                payloads.dedup();
                payloads
            })
            .collect::<BTreeSet<_>>()
            .len()
    }
}

/// Grouping and comparison choices for Images with QR.
///
/// Hashes are only computed for visual comparison: `VisualHash` requires `compute_hashes`, and in
/// archive scans it also requires a comparison scope. Otherwise grouping falls back to QR content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QrGroupingMode {
    Content,
    #[default]
    VisualHash,
    Path,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QrGroupingOptions {
    #[serde(default)]
    pub mode: QrGroupingMode,
    #[serde(default)]
    pub compute_hashes: bool,
    #[serde(default)]
    pub compare_within_archive: bool,
    #[serde(default)]
    pub compare_across_archives: bool,
}

impl QrGroupingOptions {
    /// Whether this scan actually computes and uses perceptual hashes.
    pub const fn uses_hashes(self, archive_scan: bool) -> bool {
        self.compute_hashes && matches!(self.mode, QrGroupingMode::VisualHash) && (!archive_scan || self.compare_within_archive || self.compare_across_archives)
    }

    /// Grouping mode after disabling hashes or an archive comparison with no scope.
    pub const fn effective_mode(self, archive_scan: bool) -> QrGroupingMode {
        match self.mode {
            QrGroupingMode::Path => QrGroupingMode::Path,
            QrGroupingMode::VisualHash if self.uses_hashes(archive_scan) => QrGroupingMode::VisualHash,
            QrGroupingMode::Content | QrGroupingMode::VisualHash => QrGroupingMode::Content,
        }
    }
}

impl Default for QrGroupingOptions {
    fn default() -> Self {
        Self {
            mode: QrGroupingMode::VisualHash,
            compute_hashes: false,
            compare_within_archive: false,
            compare_across_archives: false,
        }
    }
}

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Info {
    pub initial_found_files: usize,
    pub number_of_qr_images: usize,
    pub number_of_groups: usize,
    pub scanning_time: Duration,
}

pub struct ImagesWithQr {
    common_data: CommonToolData,
    information: Info,
    params: SimilarImagesParameters,
    images_to_check: BTreeMap<String, ImagesWithQrEntry>,
    qr_entries: BTreeMap<String, ImagesWithQrEntry>,
    groups: Vec<QrImageGroup>,
    scan_archives: bool,
    grouping: QrGroupingOptions,
}

/// The state of one archive after a successful removal, used to refresh the results without a
/// rescan. Kept member identities (name, CRC32, uncompressed size) are unchanged; only the
/// archive path, the member index and the archive metadata move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveMemberRefresh {
    pub archive_path: PathBuf,
    pub new_archive_path: PathBuf,
    pub removed_indices: BTreeSet<usize>,
    pub new_archive_size: u64,
    pub new_archive_modified_date: u64,
}

impl ArchiveMemberRefresh {
    pub fn shifted_index(&self, index: usize) -> Option<usize> {
        if self.removed_indices.contains(&index) {
            return None;
        }
        Some(index - self.removed_indices.iter().filter(|removed| **removed < index).count())
    }
}

impl ImagesWithQr {
    pub fn new(params: SimilarImagesParameters) -> Self {
        Self {
            common_data: CommonToolData::new(crate::common::model::ToolType::ImagesWithQr),
            information: Info::default(),
            params,
            images_to_check: BTreeMap::new(),
            qr_entries: BTreeMap::new(),
            groups: Vec::new(),
            scan_archives: false,
            grouping: QrGroupingOptions::default(),
        }
    }

    pub fn set_scan_archives(&mut self, scan_archives: bool) {
        self.scan_archives = scan_archives;
    }

    pub const fn get_scan_archives(&self) -> bool {
        self.scan_archives
    }

    pub fn set_grouping_options(&mut self, grouping: QrGroupingOptions) {
        self.grouping = grouping;
    }

    pub const fn get_grouping_options(&self) -> QrGroupingOptions {
        self.grouping
    }

    pub const fn get_groups(&self) -> &Vec<QrImageGroup> {
        &self.groups
    }

    pub const fn get_information(&self) -> Info {
        self.information
    }

    pub fn get_params(&self) -> &SimilarImagesParameters {
        &self.params
    }

    pub fn get_groups_mut(&mut self) -> &mut Vec<QrImageGroup> {
        &mut self.groups
    }

    // fork: images-with-qr - after a successful archive removal the rows are refreshed in place
    // instead of rescanning every archive.
    pub fn apply_member_removal(&mut self, refreshes: &[ArchiveMemberRefresh]) {
        if refreshes.is_empty() {
            return;
        }
        let by_path: BTreeMap<&Path, &ArchiveMemberRefresh> = refreshes.iter().map(|refresh| (refresh.archive_path.as_path(), refresh)).collect();

        for group in &mut self.groups {
            group.files.retain_mut(|entry| {
                let Some(member) = &mut entry.archive else {
                    return true;
                };
                let Some(refresh) = by_path.get(member.archive_path.as_path()) else {
                    return true;
                };
                let Some(index) = refresh.shifted_index(member.index) else {
                    return false;
                };
                member.index = index;
                member.archive_path = refresh.new_archive_path.clone();
                member.archive_size = refresh.new_archive_size;
                member.archive_modified_date = refresh.new_archive_modified_date;
                entry.path = member.archive_path.clone();
                entry.modified_date = member.archive_modified_date;
                true
            });
            if let Some(scope_path) = &group.scope_path
                && let Some(refresh) = by_path.get(scope_path.as_path())
            {
                group.scope_path = Some(refresh.new_archive_path.clone());
            }
        }
        self.groups.retain(|group| !group.files.is_empty());
        self.information.number_of_qr_images = self.groups.iter().map(|group| group.files.len()).sum();
        self.information.number_of_groups = self.groups.len();
    }

    // fork: session - a serializable snapshot of the QR results, used to reopen the last scan.
    pub fn saved_results(&self) -> SavedResults {
        SavedResults {
            groups: self.groups.clone(),
            information: self.information,
            scan_archives: self.scan_archives,
            grouping: self.grouping,
        }
    }

    pub fn from_saved_results(params: SimilarImagesParameters, saved: SavedResults) -> Self {
        let mut tool = Self::new(params);
        tool.groups = saved.groups;
        tool.information = saved.information;
        tool.scan_archives = saved.scan_archives;
        tool.grouping = saved.grouping;
        tool
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedResults {
    pub groups: Vec<QrImageGroup>,
    pub information: Info,
    pub scan_archives: bool,
    #[serde(default)]
    pub grouping: QrGroupingOptions,
}
