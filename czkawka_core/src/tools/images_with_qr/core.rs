use std::collections::BTreeMap;
use std::mem;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::UNIX_EPOCH;

use crossbeam_channel::Sender;
use fun_time::fun_time;
use rayon::prelude::*;

use crate::common::cache::{load_and_split_cache_generalized_by_path, save_and_connect_cache_generalized_by_path};
use crate::common::dir_traversal::{DirTraversalBuilder, DirTraversalResult, inode, take_1_per_inode};
use crate::common::extensions::Extensions;
use crate::common::model::WorkContinueStatus;
use crate::common::progress_data::{ImagesWithQrStage, ProgressData, ToolStage};
use crate::common::progress_stop_handler::{check_if_stop_received, prepare_thread_handler_common};
use crate::common::tool_data::CommonData;
use crate::flc;
use crate::tools::images_with_qr::archive::{ARCHIVE_EXTENSIONS, ArchiveFormat, ArchiveMember, list_image_members, read_members};
use crate::tools::images_with_qr::archive_cache::{
    MAX_CACHED_ARCHIVE_MEMBERS, archive_cache_file_name, evict_cache, expected_archives, load_archive_cache, record_entries, save_archive_cache, split_cached_entries,
};
use crate::tools::images_with_qr::decode::{process_entry, process_entry_with_bytes};
use crate::tools::images_with_qr::grouping::group_entries;
use crate::tools::images_with_qr::rewrite::{ArchiveRecovery, recover_archive};
use crate::tools::images_with_qr::rewrite_journal::archive_from_journal_path;
use crate::tools::images_with_qr::{ImagesWithQr, ImagesWithQrEntry};
use crate::tools::similar_images::SimilarImagesParameters;
use crate::tools::similar_images::core::{convert_algorithm_to_string, convert_filters_to_string};

const CACHE_IMAGES_WITH_QR_VERSION: u8 = 102;

impl ImagesWithQr {
    #[fun_time(message = "check_files", level = "debug")]
    pub(crate) fn check_files(&mut self, stop_flag: &Arc<AtomicBool>, progress_sender: Option<&Sender<ProgressData>>) -> WorkContinueStatus {
        if self.get_scan_archives() {
            return self.check_archives(stop_flag, progress_sender);
        }

        let result = DirTraversalBuilder::new()
            .group_by(inode)
            .stop_flag(stop_flag)
            .progress_sender(progress_sender)
            .common_data(&self.common_data)
            .build()
            .run();

        match result {
            DirTraversalResult::SuccessFiles { grouped_file_entries, warnings } => {
                self.common_data.text_messages.warnings.extend(warnings);

                let progress_handler = prepare_thread_handler_common(progress_sender, ToolStage::ImagesWithQr(ImagesWithQrStage::HidingHardLinks), grouped_file_entries.len(), 0);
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
                        (key, entry.into_images_with_qr_entry())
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

    fn check_archives(&mut self, stop_flag: &Arc<AtomicBool>, progress_sender: Option<&Sender<ProgressData>>) -> WorkContinueStatus {
        let mut archive_common = self.common_data.clone();
        archive_common.extensions = Extensions::new();
        // The journal of a crashed removal lives next to its archive as a .json file; both are
        // collected here so a recovery can run before the archives are listed.
        let mut allowed: Vec<String> = ARCHIVE_EXTENSIONS.iter().map(|extension| (*extension).to_string()).collect();
        allowed.push("json".to_string());
        let extension_messages = archive_common.extensions.set_allowed_extensions(allowed);
        self.common_data.text_messages.warnings.extend(extension_messages.warnings);

        let result = DirTraversalBuilder::new()
            .group_by(inode)
            .stop_flag(stop_flag)
            .progress_sender(progress_sender)
            .common_data(&archive_common)
            .minimal_file_size(0)
            .maximal_file_size(u64::MAX)
            .build()
            .run();

        let DirTraversalResult::SuccessFiles { grouped_file_entries, warnings } = result else {
            return WorkContinueStatus::Stop;
        };
        self.common_data.text_messages.warnings.extend(warnings);

        let hide_hard_links = self.get_hide_hard_links();
        let (journals, mut archives): (Vec<_>, Vec<_>) = grouped_file_entries
            .into_iter()
            .flat_map(if hide_hard_links { take_1_per_inode } else { |(_, entries)| entries })
            .partition(|entry| archive_from_journal_path(&entry.path).is_some());

        for journal in journals {
            let Some(archive) = archive_from_journal_path(&journal.path) else {
                continue;
            };
            match recover_archive(&archive) {
                Ok(ArchiveRecovery::Nothing) => {}
                Ok(recovered) => {
                    log::info!("Recovered archive \"{}\" from its removal journal: {recovered:?}", archive.display());
                    if let Ok(metadata) = std::fs::metadata(&archive)
                        && !archives.iter().any(|existing| existing.path == archive)
                    {
                        let modified_date = metadata
                            .modified()
                            .ok()
                            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                            .map_or(0, |duration| duration.as_secs());
                        archives.push(crate::common::model::FileEntry {
                            path: archive,
                            size: metadata.len(),
                            modified_date,
                        });
                    }
                }
                Err(error) => self.common_data.text_messages.warnings.push(error),
            }
        }

        let progress_handler = prepare_thread_handler_common(
            progress_sender,
            ToolStage::ImagesWithQr(ImagesWithQrStage::ScanningArchives),
            archives.len(),
            archives.iter().map(|archive| archive.size).sum(),
        );

        let scans: Vec<_> = archives
            .into_par_iter()
            .map(|archive| {
                if check_if_stop_received(stop_flag) {
                    return None;
                }
                let scan = list_image_members(&archive.path, archive.size, archive.modified_date);
                progress_handler.increase_items(1);
                progress_handler.increase_size(archive.size);
                Some(scan)
            })
            .while_some()
            .collect();

        progress_handler.join_thread();

        if check_if_stop_received(stop_flag) {
            return WorkContinueStatus::Stop;
        }

        for scan in scans {
            self.common_data.text_messages.warnings.extend(scan.warnings);
            for member in scan.members {
                let entry = ImagesWithQrEntry {
                    path: member.archive_path.clone(),
                    size: member.uncompressed_size,
                    width: 0,
                    height: 0,
                    modified_date: member.archive_modified_date,
                    payloads: Vec::new(),
                    hashes: Vec::new(),
                    difference: 0,
                    archive: Some(member),
                    preview_path: None,
                };
                self.images_to_check.insert(entry.identity_key(), entry);
            }
        }

        self.information.initial_found_files = self.images_to_check.len();
        WorkContinueStatus::Continue
    }

    #[fun_time(message = "decode_and_hash", level = "debug")]
    pub(crate) fn decode_and_hash(&mut self, stop_flag: &Arc<AtomicBool>, progress_sender: Option<&Sender<ProgressData>>) -> WorkContinueStatus {
        if self.images_to_check.is_empty() {
            return WorkContinueStatus::Continue;
        }

        let archive_mode = self.get_scan_archives();
        let compute_hashes = self.grouping.uses_hashes(archive_mode);
        let cache_file_name = get_images_with_qr_cache_file(&self.params, compute_hashes);
        let mut loaded_hash_map: BTreeMap<String, ImagesWithQrEntry> = BTreeMap::new();
        let mut archive_cache: BTreeMap<String, crate::tools::images_with_qr::archive_cache::CachedArchive> = BTreeMap::new();
        let (records_already_cached, non_cached_files_to_check) = if archive_mode {
            let mut cached = BTreeMap::new();
            let mut missing = mem::take(&mut self.images_to_check);
            if self.get_use_cache() {
                let archive_cache_file_name = archive_cache_file_name(&self.params, compute_hashes);
                let expected = expected_archives(&missing);
                archive_cache = load_archive_cache(&archive_cache_file_name, &expected, self.get_delete_outdated_cache());
                let (hits, misses) = split_cached_entries(missing, &archive_cache);
                cached = hits;
                missing = misses;
            }
            (cached, missing)
        } else {
            let (loaded, cached, missing) = load_and_split_cache_generalized_by_path(&cache_file_name, mem::take(&mut self.images_to_check), self);
            loaded_hash_map = loaded;
            (cached, missing)
        };

        let progress_handler = prepare_thread_handler_common(
            progress_sender,
            ToolStage::ImagesWithQr(ImagesWithQrStage::DecodingAndHashing),
            non_cached_files_to_check.len(),
            non_cached_files_to_check.values().map(|entry| entry.size).sum(),
        );

        let (sequential, parallel): (Vec<_>, Vec<_>) = non_cached_files_to_check
            .into_iter()
            .partition(|(_path, entry)| entry.archive.as_ref().is_some_and(|member| member.format != ArchiveFormat::Zip));

        let (mut entries, mut errors): (Vec<ImagesWithQrEntry>, Vec<String>) = parallel
            .into_par_iter()
            .map(|(_path, entry)| {
                if check_if_stop_received(stop_flag) {
                    return None;
                }
                let size = entry.size;
                let result = process_entry(entry, &self.params, compute_hashes);
                progress_handler.increase_items(1);
                progress_handler.increase_size(size);
                Some(result)
            })
            .while_some()
            .partition_map(|result| match result {
                Ok(entry) => itertools::Either::Left(entry),
                Err(error) => itertools::Either::Right(error),
            });

        let mut by_archive: BTreeMap<PathBuf, Vec<ImagesWithQrEntry>> = BTreeMap::new();
        for (_path, entry) in sequential {
            if let Some(archive) = entry.archive.as_ref() {
                by_archive.entry(archive.archive_path.clone()).or_default().push(entry);
            }
        }
        let (sequential_entries, sequential_errors): (Vec<ImagesWithQrEntry>, Vec<String>) = by_archive
            .into_par_iter()
            .flat_map_iter(|(archive_path, group)| {
                let members: Vec<ArchiveMember> = group.iter().filter_map(|entry| entry.archive.clone()).collect();
                let mut payloads: BTreeMap<usize, Result<Vec<u8>, String>> = read_members(&archive_path, &members).into_iter().collect();
                group
                    .into_iter()
                    .filter_map(|entry| {
                        if check_if_stop_received(stop_flag) {
                            return None;
                        }
                        let index = entry.archive.as_ref().map_or(0, |member| member.index);
                        let size = entry.size;
                        let result = match payloads.remove(&index) {
                            Some(result) => result.and_then(|bytes| process_entry_with_bytes(entry, &self.params, compute_hashes, bytes)),
                            None => Err(flc!(
                                "core_qr_archive_member_read_failed",
                                path = archive_path.to_string_lossy(),
                                member = String::new(),
                                reason = "member was not decoded"
                            )),
                        };
                        progress_handler.increase_items(1);
                        progress_handler.increase_size(size);
                        Some(result)
                    })
                    .collect::<Vec<_>>()
                    .into_iter()
            })
            .partition_map(|result| match result {
                Ok(entry) => itertools::Either::Left(entry),
                Err(error) => itertools::Either::Right(error),
            });
        entries.extend(sequential_entries);
        errors.extend(sequential_errors);

        self.common_data.text_messages.errors.extend(errors);
        progress_handler.join_thread();

        entries.extend(records_already_cached.into_values());
        if archive_mode {
            if self.get_use_cache() {
                record_entries(&mut archive_cache, &entries);
                evict_cache(&mut archive_cache, MAX_CACHED_ARCHIVE_MEMBERS);
                save_archive_cache(&archive_cache_file_name(&self.params, compute_hashes), &archive_cache);
            }
        } else {
            self.save_to_cache(&cache_file_name, &entries, loaded_hash_map);
        }

        self.qr_entries = entries
            .into_iter()
            .filter(|entry| !entry.payloads.is_empty())
            .map(|entry| (entry.identity_key(), entry))
            .collect();
        self.information.number_of_qr_images = self.qr_entries.len();

        if check_if_stop_received(stop_flag) {
            return WorkContinueStatus::Stop;
        }

        WorkContinueStatus::Continue
    }

    fn save_to_cache(&mut self, cache_file_name: &str, entries: &[ImagesWithQrEntry], loaded_hash_map: BTreeMap<String, ImagesWithQrEntry>) {
        save_and_connect_cache_generalized_by_path(cache_file_name, entries, loaded_hash_map, self);
    }

    #[fun_time(message = "group_images", level = "debug")]
    pub(crate) fn group_images(&mut self, stop_flag: &Arc<AtomicBool>, progress_sender: Option<&Sender<ProgressData>>) -> WorkContinueStatus {
        if self.qr_entries.is_empty() {
            return WorkContinueStatus::Continue;
        }

        let entries_count = self.qr_entries.len();
        let progress_handler = prepare_thread_handler_common(progress_sender, ToolStage::ImagesWithQr(ImagesWithQrStage::Grouping), entries_count, 0);
        let entries = mem::take(&mut self.qr_entries);

        if check_if_stop_received(stop_flag) {
            progress_handler.join_thread();
            return WorkContinueStatus::Stop;
        }

        self.groups = group_entries(entries, &self.params, self.grouping);
        self.information.number_of_groups = self.groups.len();
        progress_handler.increase_items(entries_count);
        progress_handler.join_thread();

        WorkContinueStatus::Continue
    }
}

pub(super) fn get_images_with_qr_cache_file(params: &SimilarImagesParameters, compute_hashes: bool) -> String {
    format!(
        "cache_images_with_qr_{}_{}_{}_{}_{}_{}.bin",
        params.hash_size,
        convert_algorithm_to_string(params.hash_alg),
        convert_filters_to_string(params.image_filter),
        params.geometric_invariance.as_cache_tag(),
        u8::from(compute_hashes),
        CACHE_IMAGES_WITH_QR_VERSION,
    )
}
