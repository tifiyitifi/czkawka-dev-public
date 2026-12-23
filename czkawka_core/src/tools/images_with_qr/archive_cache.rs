use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use bincode::Options;
use log::warn;
use serde::{Deserialize, Serialize};

use crate::common::config_cache_path::get_config_cache_path;
use crate::common::traits::ResultEntry;
use crate::tools::images_with_qr::archive::ArchiveMember;
use crate::tools::images_with_qr::{ImHash, ImagesWithQrEntry};
use crate::tools::similar_images::SimilarImagesParameters;
use crate::tools::similar_images::core::{convert_algorithm_to_string, convert_filters_to_string};

pub(crate) const ARCHIVE_CACHE_VERSION: u32 = 2;
pub(crate) const MAX_CACHED_ARCHIVE_MEMBERS: usize = 500_000;
const CACHE_MEMORY_LIMIT: u64 = 8 * 1024 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CachedArchiveMember {
    pub index: usize,
    pub name: String,
    pub crc32: u32,
    pub uncompressed_size: u64,
    pub width: u32,
    pub height: u32,
    pub payloads: Vec<String>,
    pub hashes: Vec<ImHash>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CachedArchive {
    pub version: u32,
    pub path: PathBuf,
    pub archive_size: u64,
    pub archive_modified_date: u64,
    pub last_seen: u64,
    pub members: Vec<CachedArchiveMember>,
}

impl CachedArchive {
    pub(crate) fn stub(member: &ArchiveMember) -> Self {
        Self {
            version: ARCHIVE_CACHE_VERSION,
            path: member.archive_path.clone(),
            archive_size: member.archive_size,
            archive_modified_date: member.archive_modified_date,
            last_seen: 0,
            members: Vec::new(),
        }
    }
}

impl ResultEntry for CachedArchive {
    fn get_path(&self) -> &Path {
        &self.path
    }

    fn get_modified_date(&self) -> u64 {
        self.archive_modified_date
    }

    fn get_size(&self) -> u64 {
        self.archive_size
    }
}

pub(crate) fn archive_cache_file_name(params: &SimilarImagesParameters, compute_hashes: bool) -> String {
    format!(
        "cache_images_with_qr_archives_{}_{}_{}_{}_{}_{}.bin",
        params.hash_size,
        convert_algorithm_to_string(params.hash_alg),
        convert_filters_to_string(params.image_filter),
        params.geometric_invariance.as_cache_tag(),
        u8::from(compute_hashes),
        ARCHIVE_CACHE_VERSION,
    )
}

fn archive_key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// One stub per archive in the current scan, used to drop stale records while loading.
pub(crate) fn expected_archives(entries: &BTreeMap<String, ImagesWithQrEntry>) -> BTreeMap<String, CachedArchive> {
    let mut archives = BTreeMap::new();
    for entry in entries.values() {
        let Some(member) = &entry.archive else {
            continue;
        };
        archives.entry(archive_key(&member.archive_path)).or_insert_with(|| CachedArchive::stub(member));
    }
    archives
}

pub(crate) fn load_archive_cache(cache_file_name: &str, expected: &BTreeMap<String, CachedArchive>, delete_outdated: bool) -> BTreeMap<String, CachedArchive> {
    let Some(cache_folder) = get_config_cache_path().map(|paths| paths.cache_folder) else {
        return BTreeMap::new();
    };
    let path = cache_folder.join(cache_file_name);
    let Some(records) = load_cache_from_path(&path) else {
        return BTreeMap::new();
    };
    filter_loaded_records(records, expected, delete_outdated)
}

fn filter_loaded_records(mut records: BTreeMap<String, CachedArchive>, expected: &BTreeMap<String, CachedArchive>, delete_outdated: bool) -> BTreeMap<String, CachedArchive> {
    records.retain(|key, record| {
        if record.version != ARCHIVE_CACHE_VERSION {
            return false;
        }
        if delete_outdated && !record.path.exists() {
            return false;
        }
        match expected.get(key) {
            Some(expected_archive) => record.archive_size == expected_archive.archive_size && record.archive_modified_date == expected_archive.archive_modified_date,
            None => true,
        }
    });
    records
}

pub(crate) fn save_archive_cache(cache_file_name: &str, records: &BTreeMap<String, CachedArchive>) {
    let Some(cache_folder) = get_config_cache_path().map(|paths| paths.cache_folder) else {
        return;
    };
    let path = cache_folder.join(cache_file_name);
    if let Err(error) = save_cache_to_path(&path, records) {
        warn!("Cannot write archive QR cache \"{}\": {error}", path.display());
    }
}

fn load_cache_from_path(path: &Path) -> Option<BTreeMap<String, CachedArchive>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            warn!("Cannot open archive QR cache \"{}\": {error}", path.display());
            return None;
        }
    };
    let options = bincode::DefaultOptions::new().with_limit(CACHE_MEMORY_LIMIT);
    let records: Vec<CachedArchive> = match options.deserialize_from(BufReader::new(file)) {
        Ok(records) => records,
        Err(error) => {
            warn!("Ignoring unreadable archive QR cache \"{}\": {error}", path.display());
            return None;
        }
    };
    Some(records.into_iter().map(|record| (archive_key(&record.path), record)).collect())
}

fn save_cache_to_path(path: &Path, records: &BTreeMap<String, CachedArchive>) -> Result<(), String> {
    let file = File::create(path).map_err(|error| error.to_string())?;
    let values: Vec<&CachedArchive> = records.values().collect();
    let options = bincode::DefaultOptions::new().with_limit(CACHE_MEMORY_LIMIT);
    options.serialize_into(BufWriter::new(file), &values).map_err(|error| error.to_string())
}

/// Splits scanned entries into cache hits (with payloads filled in) and entries that need decoding.
pub(crate) fn split_cached_entries(
    entries: BTreeMap<String, ImagesWithQrEntry>,
    cache: &BTreeMap<String, CachedArchive>,
) -> (BTreeMap<String, ImagesWithQrEntry>, BTreeMap<String, ImagesWithQrEntry>) {
    let mut hits = BTreeMap::new();
    let mut misses = BTreeMap::new();
    for (key, mut entry) in entries {
        let cached = entry.archive.as_ref().and_then(|member| {
            let record = cache.get(&archive_key(&member.archive_path))?;
            if record.archive_size != member.archive_size || record.archive_modified_date != member.archive_modified_date {
                return None;
            }
            record.members.iter().find(|cached| cached_matches(cached, member))
        });
        if let Some(cached) = cached {
            entry.width = cached.width;
            entry.height = cached.height;
            entry.payloads = cached.payloads.clone();
            entry.hashes = cached.hashes.clone();
            hits.insert(key, entry);
        } else {
            misses.insert(key, entry);
        }
    }
    (hits, misses)
}

fn cached_matches(cached: &CachedArchiveMember, member: &ArchiveMember) -> bool {
    cached.index == member.index && cached.name == member.name && cached.crc32 == member.crc32 && cached.uncompressed_size == member.uncompressed_size
}

/// Replaces the records of archives touched by this scan and keeps unrelated cached archives.
pub(crate) fn record_entries(cache: &mut BTreeMap<String, CachedArchive>, entries: &[ImagesWithQrEntry]) {
    let now = current_unix_seconds();
    let mut by_archive: BTreeMap<String, CachedArchive> = BTreeMap::new();
    for entry in entries {
        let Some(member) = &entry.archive else {
            continue;
        };
        let record = by_archive.entry(archive_key(&member.archive_path)).or_insert_with(|| {
            let mut record = CachedArchive::stub(member);
            record.last_seen = now;
            record
        });
        record.members.push(CachedArchiveMember {
            index: member.index,
            name: member.name.clone(),
            crc32: member.crc32,
            uncompressed_size: member.uncompressed_size,
            width: entry.width,
            height: entry.height,
            payloads: entry.payloads.clone(),
            hashes: entry.hashes.clone(),
        });
    }
    for (key, mut record) in by_archive {
        record.members.sort_by_key(|member| member.index);
        record.members.dedup_by_key(|member| member.index);
        cache.insert(key, record);
    }
}

/// Drops the least recently seen archives until the cached member count fits the cap.
pub(crate) fn evict_cache(cache: &mut BTreeMap<String, CachedArchive>, max_members: usize) {
    let total_members = |cache: &BTreeMap<String, CachedArchive>| -> usize { cache.values().map(|record| record.members.len()).sum() };
    while total_members(cache) > max_members {
        let oldest = cache
            .iter()
            .min_by(|(left_key, left), (right_key, right)| left.last_seen.cmp(&right.last_seen).then_with(|| left_key.cmp(right_key)))
            .map(|(key, _)| key.clone());
        let Some(oldest) = oldest else {
            break;
        };
        cache.remove(&oldest);
    }
}

fn current_unix_seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_secs())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use tempfile::TempDir;

    use super::*;
    use crate::tools::images_with_qr::archive::ArchiveFormat;

    fn member(path: &str, index: usize, crc32: u32, size: u64) -> ArchiveMember {
        ArchiveMember {
            archive_path: PathBuf::from(path),
            archive_size: 100,
            archive_modified_date: 10,
            index,
            name: format!("pages/{index:03}.png"),
            crc32,
            uncompressed_size: size,
            format: ArchiveFormat::Zip,
        }
    }

    fn scanned_entry(member: ArchiveMember) -> ImagesWithQrEntry {
        ImagesWithQrEntry {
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
        }
    }

    fn cached_member(member: &ArchiveMember) -> CachedArchiveMember {
        CachedArchiveMember {
            index: member.index,
            name: member.name.clone(),
            crc32: member.crc32,
            uncompressed_size: member.uncompressed_size,
            width: 320,
            height: 320,
            payloads: vec!["https://example.test/cached".to_string()],
            hashes: vec![vec![7; 16]],
        }
    }

    fn record(members: &[ArchiveMember], last_seen: u64) -> CachedArchive {
        CachedArchive {
            version: ARCHIVE_CACHE_VERSION,
            path: members[0].archive_path.clone(),
            archive_size: members[0].archive_size,
            archive_modified_date: members[0].archive_modified_date,
            last_seen,
            members: members.iter().map(cached_member).collect(),
        }
    }

    fn total_members(cache: &BTreeMap<String, CachedArchive>) -> usize {
        cache.values().map(|record| record.members.len()).sum()
    }

    #[test]
    fn a_cached_member_fills_the_scan_entry_without_changing_its_identity() {
        let member = member("books/one.cbz", 2, 42, 1234);
        let mut cache = BTreeMap::new();
        cache.insert(archive_key(&member.archive_path), record(std::slice::from_ref(&member), 1));
        let entries = BTreeMap::from([(format!("{}#{}", member.archive_path.display(), member.index), scanned_entry(member.clone()))]);

        let (mut hits, misses) = split_cached_entries(entries, &cache);

        assert!(misses.is_empty());
        let hit = hits.remove(&format!("{}#{}", member.archive_path.display(), member.index)).unwrap();
        assert_eq!(hit.width, 320);
        assert_eq!(hit.height, 320);
        assert_eq!(hit.payloads, vec!["https://example.test/cached"]);
        assert_eq!(hit.hashes, vec![vec![7; 16]]);
        assert_eq!(hit.archive, Some(member));
        assert_eq!(hit.size, 1234);
    }

    #[test]
    fn a_changed_member_or_archive_metadata_misses_the_cache() {
        let member = member("books/one.cbz", 2, 42, 1234);
        let mut cache = BTreeMap::new();
        cache.insert(archive_key(&member.archive_path), record(std::slice::from_ref(&member), 1));

        let mut changed = member.clone();
        changed.crc32 = 43;
        let entries = BTreeMap::from([(format!("{}#{}", changed.archive_path.display(), changed.index), scanned_entry(changed))]);
        let (hits, misses) = split_cached_entries(entries, &cache);
        assert!(hits.is_empty());
        assert_eq!(misses.len(), 1);

        let mut changed_archive = member;
        changed_archive.archive_modified_date = 11;
        let entries = BTreeMap::from([(
            format!("{}#{}", changed_archive.archive_path.display(), changed_archive.index),
            scanned_entry(changed_archive),
        )]);
        let (hits, misses) = split_cached_entries(entries, &cache);
        assert!(hits.is_empty());
        assert_eq!(misses.len(), 1);
    }

    #[test]
    fn decoded_entries_update_their_archive_and_keep_other_records() {
        let first = member("books/one.cbz", 1, 1, 10);
        let other = member("books/two.cbz", 1, 2, 20);
        let mut cache = BTreeMap::new();
        cache.insert(archive_key(&other.archive_path), record(std::slice::from_ref(&other), 5));

        let mut decoded = scanned_entry(first.clone());
        decoded.width = 100;
        decoded.height = 50;
        decoded.payloads = vec!["payload".to_string()];
        decoded.hashes = vec![vec![1; 16]];
        record_entries(&mut cache, &[decoded]);

        let updated = cache.get(&archive_key(&first.archive_path)).unwrap();
        assert_eq!(updated.members.len(), 1);
        assert_eq!(updated.members[0].index, 1);
        assert_eq!(updated.members[0].width, 100);
        assert_eq!(updated.members[0].payloads, vec!["payload"]);
        assert!(updated.last_seen > 0);
        assert!(cache.contains_key(&archive_key(&other.archive_path)));
    }

    #[test]
    fn an_empty_payload_result_is_cached_too() {
        let member = member("books/one.cbz", 1, 1, 10);
        let mut cache = BTreeMap::new();
        record_entries(&mut cache, &[scanned_entry(member.clone())]);

        let entries = BTreeMap::from([(format!("{}#{}", member.archive_path.display(), member.index), scanned_entry(member))]);
        let (hits, misses) = split_cached_entries(entries, &cache);

        assert!(misses.is_empty());
        assert_eq!(hits.len(), 1);
        assert!(hits.values().next().unwrap().payloads.is_empty());
    }

    #[test]
    fn cache_eviction_drops_the_oldest_archives_until_the_cap_is_met() {
        let first = member("books/one.cbz", 1, 1, 10);
        let second = member("books/two.cbz", 1, 2, 20);
        let third = member("books/three.cbz", 1, 3, 30);
        let mut cache = BTreeMap::new();
        cache.insert(archive_key(&first.archive_path), record(std::slice::from_ref(&first), 1));
        cache.insert(archive_key(&second.archive_path), record(std::slice::from_ref(&second), 2));
        cache.insert(archive_key(&third.archive_path), record(std::slice::from_ref(&third), 3));

        evict_cache(&mut cache, 2);

        assert_eq!(total_members(&cache), 2);
        assert!(!cache.contains_key(&archive_key(&first.archive_path)));
        assert!(cache.contains_key(&archive_key(&second.archive_path)));
        assert!(cache.contains_key(&archive_key(&third.archive_path)));
    }

    #[test]
    fn a_single_archive_larger_than_the_cap_is_evicted() {
        let first = member("books/one.cbz", 1, 1, 10);
        let second = member("books/one.cbz", 2, 2, 20);
        let mut cache = BTreeMap::new();
        cache.insert(archive_key(&first.archive_path), record(&[first, second], 1));

        evict_cache(&mut cache, 1);

        assert!(cache.is_empty());
    }

    #[test]
    fn a_saved_cache_round_trips_through_the_file() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("cache.bin");
        let member = member("books/one.cbz", 1, 1, 10);
        let mut cache = BTreeMap::new();
        cache.insert(archive_key(&member.archive_path), record(std::slice::from_ref(&member), 3));

        save_cache_to_path(&path, &cache).unwrap();
        let loaded = load_cache_from_path(&path).unwrap();

        assert_eq!(loaded, cache);
    }

    #[test]
    fn a_corrupt_cache_file_is_ignored() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("cache.bin");
        fs::write(&path, b"not a cache").unwrap();

        assert!(load_cache_from_path(&path).is_none());
        assert!(load_cache_from_path(&temp.path().join("missing.bin")).is_none());
    }

    #[test]
    fn a_different_cache_version_is_dropped_on_load() {
        let member = member("books/one.cbz", 1, 1, 10);
        let mut old = record(std::slice::from_ref(&member), 1);
        old.version = ARCHIVE_CACHE_VERSION + 1;
        let records = BTreeMap::from([(archive_key(&member.archive_path), old)]);
        let expected = BTreeMap::from([(archive_key(&member.archive_path), CachedArchive::stub(&member))]);

        let filtered = filter_loaded_records(records, &expected, false);

        assert!(filtered.is_empty());
    }

    #[test]
    fn a_stale_archive_metadata_drops_the_cached_record() {
        let member = member("books/one.cbz", 1, 1, 10);
        let records = BTreeMap::from([(archive_key(&member.archive_path), record(std::slice::from_ref(&member), 1))]);
        let mut changed = member.clone();
        changed.archive_size = 101;
        let expected = BTreeMap::from([(archive_key(&member.archive_path), CachedArchive::stub(&changed))]);

        let filtered = filter_loaded_records(records, &expected, false);

        assert!(filtered.is_empty());
    }

    #[test]
    fn the_cache_file_name_carries_the_parameters_and_version() {
        let params = SimilarImagesParameters::new(
            10,
            16,
            image_hasher::HashAlg::Mean,
            image_hasher::FilterType::Lanczos3,
            false,
            false,
            crate::tools::similar_images::GeometricInvariance::Off,
        );
        let name = archive_cache_file_name(&params, true);
        assert!(name.starts_with("cache_images_with_qr_archives_"), "{name}");
        assert!(name.ends_with(&format!("_{ARCHIVE_CACHE_VERSION}.bin")), "{name}");
    }

    #[test]
    fn cached_entries_keep_the_original_preview_path_out_of_the_cache() {
        let member = member("books/one.cbz", 1, 1, 10);
        let mut cache = BTreeMap::new();
        let mut decoded = scanned_entry(member.clone());
        decoded.preview_path = Some(PathBuf::from("C:/temp/preview.png"));
        record_entries(&mut cache, &[decoded]);
        let entries = BTreeMap::from([(format!("{}#{}", member.archive_path.display(), member.index), scanned_entry(member))]);

        let (hits, _) = split_cached_entries(entries, &cache);

        let hit = hits.values().next().unwrap();
        assert!(hit.preview_path.is_none());
    }
}
