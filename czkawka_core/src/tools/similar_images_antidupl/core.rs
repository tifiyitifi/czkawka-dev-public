use std::collections::{BTreeMap, HashMap};
use std::mem;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crossbeam_channel::Sender;
use fun_time::fun_time;
use rayon::prelude::*;

use crate::common::bk_tree::{BKTree, Metric};
use crate::common::cache::{load_and_split_cache_generalized_by_path, save_and_connect_cache_generalized_by_path};
use crate::common::dir_traversal::{DirTraversalBuilder, DirTraversalResult, inode, take_1_per_inode};
use crate::common::image::load_image_from_path;
use crate::common::image_bridge::{to_dynamic_image, to_hasher_filter};
use crate::common::model::WorkContinueStatus;
use crate::common::progress_data::{ProgressData, SimilarImagesAntiDuplStage, ToolStage};
use crate::common::progress_stop_handler::{check_if_stop_received, prepare_thread_handler_common};
use crate::common::tool_data::CommonData;
use crate::tools::similar_images::GeometricInvariance;
use crate::tools::similar_images::core::convert_filters_to_string;
use crate::tools::similar_images_antidupl::grouping::{DisjointSet, collect_groups, exclude_items_with_same_resolution, exclude_items_with_same_size};
use crate::tools::similar_images_antidupl::scope::{EntryScope, entry_scope, pair_allowed, path_key, resolve_rule};
use crate::tools::similar_images_antidupl::signature::{build_signature, compute_fast, difference_percent, fast_distance_sq, fast_radius, transformed_variants};
use crate::tools::similar_images_antidupl::{SimilarImagesAntiDupl, SimilarImagesAntiDuplEntry, SimilarImagesAntiDuplParameters};

const CACHE_SIMILAR_IMAGES_ANTIDUPL_VERSION: u8 = 101;
const MAX_DIFFERENCE_FOR_RATIO: i64 = 1;

#[derive(Default)]
struct FastEuclidean;

impl Metric<Vec<u8>> for FastEuclidean {
    fn distance(&self, first: &Vec<u8>, second: &Vec<u8>) -> u32 {
        fast_distance_sq(first, second).isqrt()
    }

    fn threshold_distance(&self, first: &Vec<u8>, second: &Vec<u8>, threshold: u32) -> Option<u32> {
        let distance = self.distance(first, second);
        (distance <= threshold).then_some(distance)
    }
}

impl SimilarImagesAntiDupl {
    #[fun_time(message = "check_files", level = "debug")]
    pub(crate) fn check_files(&mut self, stop_flag: &Arc<AtomicBool>, progress_sender: Option<&Sender<ProgressData>>) -> WorkContinueStatus {
        let root_recursion = self.root_recursion_map();
        let result = DirTraversalBuilder::new()
            .group_by(inode)
            .root_recursion(root_recursion)
            .stop_flag(stop_flag)
            .progress_sender(progress_sender)
            .common_data(&self.common_data)
            .build()
            .run();

        match result {
            DirTraversalResult::SuccessFiles { grouped_file_entries, warnings } => {
                self.common_data.text_messages.warnings.extend(warnings);

                let progress_handler = prepare_thread_handler_common(
                    progress_sender,
                    ToolStage::SimilarImagesAntiDupl(SimilarImagesAntiDuplStage::HidingHardLinks),
                    grouped_file_entries.len(),
                    0,
                );
                let hide_hard_links = self.get_hide_hard_links();
                self.images_to_check = grouped_file_entries
                    .into_par_iter()
                    .map(|(inode, entries)| {
                        if check_if_stop_received(stop_flag) {
                            return None;
                        }
                        progress_handler.increase_items(1);
                        Some((inode, entries))
                    })
                    .while_some()
                    .flat_map(if hide_hard_links { take_1_per_inode } else { |(_, entries)| entries })
                    .map(|entry| {
                        let key = entry.path.to_string_lossy().to_string();
                        (key, entry.into_anti_dupl_entry())
                    })
                    .collect();

                progress_handler.join_thread();

                if check_if_stop_received(stop_flag) {
                    return WorkContinueStatus::Stop;
                }

                self.information.initial_found_files = self.images_to_check.len();
                WorkContinueStatus::Continue
            }
            DirTraversalResult::Stopped => WorkContinueStatus::Stop,
        }
    }

    fn root_recursion_map(&self) -> HashMap<PathBuf, bool> {
        self.common_data
            .directories
            .included_directories
            .iter()
            .map(|dir| {
                let recursive = resolve_rule(&self.path_rules, &path_key(dir)).map_or(self.common_data.recursive_search, |rule| rule.recursive);
                (dir.clone(), recursive)
            })
            .collect()
    }

    #[fun_time(message = "scan_images", level = "debug")]
    pub(crate) fn scan_images(&mut self, stop_flag: &Arc<AtomicBool>, progress_sender: Option<&Sender<ProgressData>>) -> WorkContinueStatus {
        if self.images_to_check.is_empty() {
            return WorkContinueStatus::Continue;
        }

        let cache_file_name = get_anti_dupl_cache_file(&self.params);
        let (loaded_hash_map, records_already_cached, non_cached_files_to_check) =
            load_and_split_cache_generalized_by_path(&cache_file_name, mem::take(&mut self.images_to_check), self);

        let progress_handler = prepare_thread_handler_common(
            progress_sender,
            ToolStage::SimilarImagesAntiDupl(SimilarImagesAntiDuplStage::CalculatingSignatures),
            non_cached_files_to_check.len(),
            non_cached_files_to_check.values().map(|entry| entry.size).sum(),
        );

        let (mut entries, errors): (Vec<SimilarImagesAntiDuplEntry>, Vec<String>) = non_cached_files_to_check
            .into_par_iter()
            .map(|(_path, mut entry)| {
                if check_if_stop_received(stop_flag) {
                    return None;
                }
                let size = entry.size;
                let result = fill_entry_signature(&mut entry, &self.params);
                progress_handler.increase_items(1);
                progress_handler.increase_size(size);
                Some(result.map(|()| entry))
            })
            .while_some()
            .partition_map(|result| match result {
                Ok(entry) => itertools::Either::Left(entry),
                Err(error) => itertools::Either::Right(error),
            });

        self.common_data.text_messages.errors.extend(errors);
        progress_handler.join_thread();

        entries.extend(records_already_cached.into_values());
        self.save_to_cache(&cache_file_name, &entries, loaded_hash_map);

        self.entries = entries.into_iter().map(|entry| (entry.path.to_string_lossy().to_string(), entry)).collect();

        if check_if_stop_received(stop_flag) {
            return WorkContinueStatus::Stop;
        }

        WorkContinueStatus::Continue
    }

    fn save_to_cache(&mut self, cache_file_name: &str, entries: &[SimilarImagesAntiDuplEntry], loaded_hash_map: BTreeMap<String, SimilarImagesAntiDuplEntry>) {
        save_and_connect_cache_generalized_by_path(cache_file_name, entries, loaded_hash_map, self);
    }

    #[fun_time(message = "find_similar_images", level = "debug")]
    pub(crate) fn find_similar_images(&mut self, stop_flag: &Arc<AtomicBool>, progress_sender: Option<&Sender<ProgressData>>) -> WorkContinueStatus {
        if self.entries.is_empty() {
            return WorkContinueStatus::Continue;
        }

        let entries: Vec<SimilarImagesAntiDuplEntry> = mem::take(&mut self.entries).into_values().collect();
        let progress_handler = prepare_thread_handler_common(
            progress_sender,
            ToolStage::SimilarImagesAntiDupl(SimilarImagesAntiDuplStage::ComparingSignatures),
            entries.len(),
            0,
        );

        let index_by_path: HashMap<String, usize> = entries.iter().enumerate().map(|(index, entry)| (entry.path.to_string_lossy().to_string(), index)).collect();

        let mut folder_ids: HashMap<String, u32> = HashMap::new();
        let scopes: Vec<EntryScope> = entries
            .iter()
            .map(|entry| {
                let key = path_key(&entry.path);
                let parent_key = entry.path.parent().map_or_else(String::new, path_key);
                let next_folder = folder_ids.len() as u32;
                let folder = *folder_ids.entry(parent_key).or_insert(next_folder);
                entry_scope(&self.path_rules, &key, folder)
            })
            .collect();

        let mut dsu = DisjointSet::new(entries.len());
        let mut best_difference = vec![f64::INFINITY; entries.len()];
        let mut tree: BKTree<Vec<u8>, FastEuclidean> = BKTree::new(FastEuclidean);
        let mut paths_by_fast: HashMap<Vec<u8>, Vec<String>> = HashMap::new();
        let radius = fast_radius(self.params.max_difference_percent);

        for (index, entry) in entries.iter().enumerate() {
            if check_if_stop_received(stop_flag) {
                progress_handler.join_thread();
                return WorkContinueStatus::Stop;
            }

            let mut candidate_differences: HashMap<usize, f64> = HashMap::new();
            for variant in transformed_variants(self.params.geometric_invariance, &entry.pixels, entry.side) {
                let fast = compute_fast(&variant, entry.side);
                for (_distance, key) in tree.find(&fast, radius) {
                    let Some(paths) = paths_by_fast.get(key) else {
                        continue;
                    };
                    for path in paths {
                        let Some(&candidate_index) = index_by_path.get(path) else {
                            continue;
                        };
                        if candidate_index >= index {
                            continue;
                        }
                        if !pair_allowed(scopes[index], scopes[candidate_index]) {
                            continue;
                        }
                        let candidate = &entries[candidate_index];
                        if self.params.ratio_control && !ratio_is_close(entry, candidate, self.params.geometric_invariance != GeometricInvariance::Off) {
                            continue;
                        }
                        let difference = difference_percent(&variant, &candidate.pixels, 0, candidate.pixel_hash);
                        candidate_differences
                            .entry(candidate_index)
                            .and_modify(|best| *best = best.min(difference))
                            .or_insert(difference);
                    }
                }
            }

            for (candidate_index, difference) in candidate_differences {
                if difference > self.params.max_difference_percent {
                    continue;
                }
                dsu.union(index, candidate_index);
                if difference < best_difference[index] {
                    best_difference[index] = difference;
                }
                if difference < best_difference[candidate_index] {
                    best_difference[candidate_index] = difference;
                }
            }

            let key = entry.fast.clone();
            tree.add(key.clone());
            paths_by_fast.entry(key).or_default().push(entry.path.to_string_lossy().to_string());
            progress_handler.increase_items(1);
        }

        let mut groups = collect_groups(&entries, dsu, &best_difference);
        if self.params.exclude_images_with_same_size {
            groups = exclude_items_with_same_size(groups);
        }
        if self.params.exclude_images_with_same_resolution {
            groups = exclude_items_with_same_resolution(groups);
        }

        self.information.number_of_groups = groups.len();
        self.information.number_of_duplicates = groups.iter().map(|group| group.len().saturating_sub(1)).sum();
        self.groups = groups;
        progress_handler.join_thread();

        WorkContinueStatus::Continue
    }
}

fn fill_entry_signature(entry: &mut SimilarImagesAntiDuplEntry, params: &SimilarImagesAntiDuplParameters) -> Result<(), String> {
    let loaded = load_image_from_path(&entry.path.to_string_lossy(), None)?;
    entry.width = loaded.image.width();
    entry.height = loaded.image.height();
    let signature = build_signature(&to_dynamic_image(loaded.image), params.reduced_size, params.image_filter);
    entry.side = params.reduced_size;
    entry.pixels = signature.pixels;
    entry.fast = signature.fast;
    entry.pixel_hash = signature.pixel_hash;
    entry.blockiness = Some(signature.blockiness);
    entry.blurring = Some(signature.blurring);
    Ok(())
}

fn ratio_is_close(first: &SimilarImagesAntiDuplEntry, second: &SimilarImagesAntiDuplEntry, allow_rotated: bool) -> bool {
    if first.width == 0 || first.height == 0 || second.width == 0 || second.height == 0 {
        return false;
    }
    let direct = (ratio_code(first.width, first.height) - ratio_code(second.width, second.height)).abs();
    if direct <= MAX_DIFFERENCE_FOR_RATIO {
        return true;
    }
    // A 90 degree rotation swaps the sides, so a portrait original legitimately matches a landscape scan.
    allow_rotated && (ratio_code(first.height, first.width) - ratio_code(second.width, second.height)).abs() <= MAX_DIFFERENCE_FOR_RATIO
}

fn ratio_code(width: u32, height: u32) -> i64 {
    let width = i64::from(width);
    let height = i64::from(height);
    if width > height { height * 32 / width - 32 } else { 32 - width * 32 / height }
}

fn get_anti_dupl_cache_file(params: &SimilarImagesAntiDuplParameters) -> String {
    format!(
        "cache_similar_images_antidupl_{}_{}_{}.bin",
        params.reduced_size,
        convert_filters_to_string(to_hasher_filter(params.image_filter)),
        CACHE_SIMILAR_IMAGES_ANTIDUPL_VERSION,
    )
}
