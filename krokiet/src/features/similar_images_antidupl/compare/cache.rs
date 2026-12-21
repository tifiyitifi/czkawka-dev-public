use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, Mutex};

use czkawka_core::common::split_path;
use czkawka_core::tools::similar_images_antidupl::SimilarImagesAntiDuplEntry;
use humansize::{BINARY, format_size};
use slint::{Model, ModelRc};

use super::ImageInfo;
use super::details::{parse_difference_bp, resolve_pixels};
use crate::SingleMainListModel;
use crate::common::{IntDataSimilarImages, StrDataSimilarImages, connect_i32_into_u64};
use crate::features::similar_images_antidupl::{ignore, quality};
use crate::shared_models::SharedModels;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GroupSummary {
    pub header_idx: usize,
    pub index: usize,
    pub files: usize,
    pub size: u64,
    pub folder: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CachedGroup {
    pub header_idx: usize,
    pub index: usize,
    pub size: u64,
    pub folder: String,
    pub images: Vec<ImageInfo>,
}

impl CachedGroup {
    pub(crate) fn files(&self) -> usize {
        self.images.len()
    }

    pub(crate) fn summary(&self) -> GroupSummary {
        GroupSummary {
            header_idx: self.header_idx,
            index: self.index,
            files: self.images.len(),
            size: self.size,
            folder: self.folder.clone(),
        }
    }
}

#[derive(Clone, Debug)]
struct CacheSnapshot {
    rows: usize,
    groups: Vec<CachedGroup>,
}

thread_local! {
    static CACHE: RefCell<Option<CacheSnapshot>> = const { RefCell::new(None) };
    static SHARED_MODELS: RefCell<Option<Arc<Mutex<SharedModels>>>> = const { RefCell::new(None) };
}

pub(crate) fn set_shared_models(shared: Arc<Mutex<SharedModels>>) {
    SHARED_MODELS.with(|slot| *slot.borrow_mut() = Some(shared));
}

pub(crate) fn clear() {
    CACHE.with(|slot| *slot.borrow_mut() = None);
}

pub(crate) fn is_present() -> bool {
    CACHE.with(|slot| slot.borrow().is_some())
}

pub(crate) fn set_from_groups(groups: Vec<Vec<SimilarImagesAntiDuplEntry>>) {
    let groups = build_from_entries(groups);
    let rows = snapshot_rows(&groups);
    CACHE.with(|slot| *slot.borrow_mut() = Some(CacheSnapshot { rows, groups }));
}

pub(crate) fn ensure(model: &ModelRc<SingleMainListModel>) {
    let rows = model.row_count();
    if CACHE.with(|slot| slot.borrow().as_ref().is_some_and(|cache| cache.rows == rows)) {
        return;
    }
    let groups = shared_groups();
    let groups = groups.map_or_else(|| build_from_model_rows(model), build_from_entries);
    let rows = snapshot_rows(&groups);
    CACHE.with(|slot| *slot.borrow_mut() = Some(CacheSnapshot { rows, groups }));
}

pub(crate) fn group(header_idx: usize) -> Option<CachedGroup> {
    CACHE.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|cache| cache.groups.iter().find(|group| group.header_idx == header_idx).cloned())
    })
}

pub(crate) fn summaries() -> Vec<GroupSummary> {
    CACHE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map_or_else(Vec::new, |cache| cache.groups.iter().map(CachedGroup::summary).collect())
    })
}

pub(crate) fn adjacent(header_idx: usize) -> (bool, bool) {
    CACHE.with(|slot| {
        let cache = slot.borrow();
        let Some(cache) = cache.as_ref() else {
            return (false, false);
        };
        let Some(position) = cache.groups.iter().position(|group| group.header_idx == header_idx) else {
            return (false, false);
        };
        (position > 0, position + 1 < cache.groups.len())
    })
}

fn snapshot_rows(groups: &[CachedGroup]) -> usize {
    groups.iter().map(|group| group.images.len() + 1).sum()
}

fn shared_groups() -> Option<Vec<Vec<SimilarImagesAntiDuplEntry>>> {
    SHARED_MODELS.with(|slot| {
        let shared = slot.borrow();
        let shared = shared.as_ref()?;
        let guard = shared.lock().ok()?;
        guard.shared_similar_images_antidupl_state.as_ref().map(|tool| tool.get_groups().clone())
    })
}

fn build_from_entries(mut groups: Vec<Vec<SimilarImagesAntiDuplEntry>>) -> Vec<CachedGroup> {
    ignore::filter_groups(&mut groups);
    let mut header_idx = 0;
    groups
        .into_iter()
        .enumerate()
        .map(|(position, group)| {
            let size = group.iter().map(|entry| entry.size).sum();
            let images: Vec<ImageInfo> = group.iter().map(image_from_entry).collect();
            let folder = images.first().map_or_else(String::new, |image| image.dir.clone());
            let cached = CachedGroup {
                header_idx,
                index: position + 1,
                size,
                folder,
                images,
            };
            header_idx += cached.images.len() + 1;
            cached
        })
        .collect()
}

fn build_from_model_rows(model: &ModelRc<SingleMainListModel>) -> Vec<CachedGroup> {
    let mut groups = Vec::new();
    let mut current: Option<CachedGroup> = None;
    for index in 0..model.row_count() {
        let Some(row) = model.row_data(index) else {
            continue;
        };
        if row.header_row {
            if let Some(group) = current.take() {
                groups.push(group);
            }
            current = Some(CachedGroup {
                header_idx: index,
                index: groups.len() + 1,
                size: 0,
                folder: String::new(),
                images: Vec::new(),
            });
        } else if let Some(group) = current.as_mut()
            && let Some(image) = image_from_row(&row)
        {
            if group.images.is_empty() {
                group.folder.clone_from(&image.dir);
            }
            group.size = group.size.saturating_add(image.size_bytes);
            group.images.push(image);
        }
    }
    if let Some(group) = current {
        groups.push(group);
    }
    groups
}

fn image_from_entry(entry: &SimilarImagesAntiDuplEntry) -> ImageInfo {
    let (dir, name) = split_path(&entry.path);
    ImageInfo {
        path: entry.path.clone(),
        name,
        dir,
        resolution: format!("{}x{}", entry.width, entry.height),
        size: format_size(entry.size, BINARY),
        difference_bp: entry.difference,
        pixels: u64::from(entry.width) * u64::from(entry.height),
        size_bytes: entry.size,
        modified_date: entry.modified_date,
        blockiness: entry.blockiness,
        blurring: entry.blurring,
    }
}

fn image_from_row(row: &SingleMainListModel) -> Option<ImageInfo> {
    let dir = row.val_str.row_data(StrDataSimilarImages::Path as usize)?.to_string();
    let name = row.val_str.row_data(StrDataSimilarImages::Name as usize)?.to_string();
    let resolution = row.val_str.row_data(StrDataSimilarImages::Resolution as usize)?.to_string();
    let size = row.val_str.row_data(StrDataSimilarImages::Size as usize)?.to_string();
    let similarity = row.val_str.row_data(StrDataSimilarImages::Similarity as usize)?.to_string();
    let modified_date = connect_i32_into_u64(
        row.val_int.row_data(IntDataSimilarImages::ModificationDatePart1 as usize).unwrap_or(0),
        row.val_int.row_data(IntDataSimilarImages::ModificationDatePart2 as usize).unwrap_or(0),
    );
    let path = Path::new(&dir).join(&name);
    let metadata = std::fs::metadata(&path).ok();
    let size_bytes = metadata.as_ref().map_or(0, std::fs::Metadata::len);
    let stored = quality::get(&path);
    Some(ImageInfo {
        path,
        name,
        dir,
        resolution: resolution.clone(),
        size,
        difference_bp: parse_difference_bp(&similarity),
        pixels: resolve_pixels(&resolution),
        size_bytes,
        modified_date,
        blockiness: stored.map(|quality| quality.blockiness),
        blurring: stored.map(|quality| quality.blurring),
    })
}

#[cfg(test)]
mod tests {
    use czkawka_core::common::config_cache_path::set_config_cache_path;
    use czkawka_core::tools::similar_images_antidupl::SimilarImagesAntiDuplEntry;

    use super::{build_from_entries, snapshot_rows};

    fn init_config_path() {
        let _ = set_config_cache_path("KrokietTest", "KrokietTest");
    }

    fn entry(name: &str, directory: &str, size: u64, difference: u32) -> SimilarImagesAntiDuplEntry {
        SimilarImagesAntiDuplEntry {
            path: std::path::Path::new(directory).join(name),
            size,
            width: 100,
            height: 50,
            modified_date: 7,
            side: 32,
            pixels: Vec::new(),
            fast: Vec::new(),
            pixel_hash: 0,
            blockiness: Some(1.5),
            blurring: Some(2.5),
            difference,
        }
    }

    #[test]
    fn groups_keep_their_header_positions_and_sizes() {
        init_config_path();
        let groups = build_from_entries(vec![
            vec![entry("a.jpg", "first", 10, 20), entry("b.jpg", "first", 25, 30)],
            vec![entry("c.jpg", "second", 5, 40), entry("d.jpg", "second", 1, 50), entry("e.jpg", "second", 2, 60)],
        ]);

        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].header_idx, 0);
        assert_eq!(groups[0].index, 1);
        assert_eq!(groups[0].size, 35);
        assert_eq!(groups[0].folder, "first");
        assert_eq!(groups[0].images[0].difference_bp, 20);
        assert_eq!(groups[0].images[0].pixels, 5_000);
        assert_eq!(groups[1].header_idx, 3);
        assert_eq!(groups[1].index, 2);
        assert_eq!(groups[1].size, 8);
        assert_eq!(groups[1].images.len(), 3);
        assert_eq!(snapshot_rows(&groups), 7);
    }

    #[test]
    fn a_single_file_group_is_dropped() {
        let groups = build_from_entries(vec![vec![entry("a.jpg", "first", 10, 20)]]);
        assert!(groups.is_empty());
    }
}
