use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use czkawka_core::common::config_cache_path::get_config_cache_path;
use czkawka_core::tools::similar_images_antidupl::SimilarImagesAntiDuplEntry;
use log::{error, info};
use serde::{Deserialize, Serialize};

const IGNORE_FILE: &str = "antidupl_ignored.json";
const IGNORE_VERSION: u32 = 1;
const MAX_GROUP_PAIR_CHECK: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct IgnoredImage {
    pub(crate) path: PathBuf,
    pub(crate) size: u64,
    pub(crate) modified: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct IgnoredPair {
    pub(crate) a: IgnoredImage,
    pub(crate) b: IgnoredImage,
}

#[derive(Debug, Serialize, Deserialize)]
struct IgnoreFile {
    version: u32,
    pairs: Vec<IgnoredPair>,
}

#[derive(Default)]
struct IgnoreStore {
    pairs: HashMap<(String, String), IgnoredPair>,
    file: Option<PathBuf>,
    load_failed: bool,
}

impl IgnoreStore {
    fn load() -> Self {
        let Some(file) = ignore_file() else {
            return Self::default();
        };
        let mut store = Self {
            pairs: HashMap::new(),
            file: Some(file.clone()),
            load_failed: false,
        };
        let bytes = match std::fs::read(&file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return store,
            Err(error) => {
                error!("Cannot read AntiDupl ignore file \"{}\": {error}", file.to_string_lossy());
                store.load_failed = true;
                return store;
            }
        };
        let Ok(parsed) = serde_json::from_slice::<IgnoreFile>(&bytes) else {
            error!("Cannot parse AntiDupl ignore file \"{}\"", file.to_string_lossy());
            return store;
        };
        if parsed.version != IGNORE_VERSION {
            error!("Unsupported AntiDupl ignore file version {}", parsed.version);
            return store;
        }
        for pair in parsed.pairs {
            store.pairs.insert(pair_key(&pair.a.path, &pair.b.path), pair);
        }
        info!("Loaded {} ignored AntiDupl pair(s)", store.pairs.len());
        store
    }

    fn save(&self) -> Result<(), String> {
        let Some(file) = &self.file else {
            return Err("Cannot resolve the config folder".to_string());
        };
        if self.load_failed {
            return Err(format!("Refusing to overwrite the unreadable ignore file {}", file.to_string_lossy()));
        }
        let Some(parent) = file.parent() else {
            return Err(format!("Invalid ignore file path {}", file.to_string_lossy()));
        };
        std::fs::create_dir_all(parent).map_err(|error| format!("Cannot create {}: {error}", parent.to_string_lossy()))?;
        let mut pairs: Vec<&IgnoredPair> = self.pairs.values().collect();
        pairs.sort_by_key(|pair| pair_key(&pair.a.path, &pair.b.path));
        let file_data = IgnoreFile {
            version: IGNORE_VERSION,
            pairs: pairs.into_iter().cloned().collect(),
        };
        let bytes = serde_json::to_vec_pretty(&file_data).map_err(|error| format!("Cannot serialize ignored pairs: {error}"))?;
        let tmp = file.with_extension("json.tmp");
        std::fs::write(&tmp, bytes).map_err(|error| format!("Cannot write {}: {error}", tmp.to_string_lossy()))?;
        std::fs::rename(&tmp, file).map_err(|error| format!("Cannot replace {}: {error}", file.to_string_lossy()))
    }
}

static STORE: OnceLock<RwLock<IgnoreStore>> = OnceLock::new();

fn store() -> &'static RwLock<IgnoreStore> {
    STORE.get_or_init(|| RwLock::new(IgnoreStore::load()))
}

fn ignore_file() -> Option<PathBuf> {
    get_config_cache_path().map(|paths| paths.config_folder.join(IGNORE_FILE))
}

fn path_key(path: &Path) -> String {
    if cfg!(windows) {
        path.to_string_lossy().replace('/', "\\").to_lowercase()
    } else {
        path.to_string_lossy().to_string()
    }
}

fn pair_key(first: &Path, second: &Path) -> (String, String) {
    let first = path_key(first);
    let second = path_key(second);
    if first <= second { (first, second) } else { (second, first) }
}

pub(crate) fn make_image(path: &Path) -> Result<IgnoredImage, String> {
    let metadata = std::fs::metadata(path).map_err(|error| format!("{}: {error}", path.to_string_lossy()))?;
    let modified = metadata
        .modified()
        .map_err(|error| format!("{}: {error}", path.to_string_lossy()))?
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("{}: {error}", path.to_string_lossy()))?
        .as_secs();
    Ok(IgnoredImage {
        path: path.to_path_buf(),
        size: metadata.len(),
        modified,
    })
}

pub(crate) fn make_pair(first: &Path, second: &Path) -> Result<IgnoredPair, String> {
    let first = make_image(first)?;
    let second = make_image(second)?;
    if path_key(&first.path) <= path_key(&second.path) {
        Ok(IgnoredPair { a: first, b: second })
    } else {
        Ok(IgnoredPair { a: second, b: first })
    }
}

pub(crate) fn add_pair(pair: &IgnoredPair) -> bool {
    let mut store = store().write().expect("AntiDupl ignore lock poisoned");
    insert_pair(&mut store.pairs, pair)
}

fn insert_pair(pairs: &mut HashMap<(String, String), IgnoredPair>, pair: &IgnoredPair) -> bool {
    let key = pair_key(&pair.a.path, &pair.b.path);
    if pairs.get(&key).is_some_and(|existing| existing == pair) {
        return false;
    }
    pairs.insert(key, pair.clone());
    true
}

pub(crate) fn remove_pair(pair: &IgnoredPair) -> bool {
    let mut store = store().write().expect("AntiDupl ignore lock poisoned");
    store.pairs.remove(&pair_key(&pair.a.path, &pair.b.path)).is_some()
}

pub(crate) fn save() -> Result<(), String> {
    store().read().expect("AntiDupl ignore lock poisoned").save()
}

pub(crate) fn count() -> usize {
    store().read().expect("AntiDupl ignore lock poisoned").pairs.len()
}

pub(crate) fn clear_all() -> usize {
    let mut store = store().write().expect("AntiDupl ignore lock poisoned");
    let count = store.pairs.len();
    store.pairs.clear();
    count
}

fn matches(pair: &IgnoredPair, a: &Path, a_size: u64, a_modified: u64, b: &Path, b_size: u64, b_modified: u64) -> bool {
    let a_key = path_key(a);
    let b_key = path_key(b);
    (path_key(&pair.a.path) == a_key
        && pair.a.size == a_size
        && pair.a.modified == a_modified
        && path_key(&pair.b.path) == b_key
        && pair.b.size == b_size
        && pair.b.modified == b_modified)
        || (path_key(&pair.a.path) == b_key
            && pair.a.size == b_size
            && pair.a.modified == b_modified
            && path_key(&pair.b.path) == a_key
            && pair.b.size == a_size
            && pair.b.modified == a_modified)
}

pub(crate) fn is_pair_ignored(a: &Path, a_size: u64, a_modified: u64, b: &Path, b_size: u64, b_modified: u64) -> bool {
    let store = store().read().expect("AntiDupl ignore lock poisoned");
    store
        .pairs
        .get(&pair_key(a, b))
        .is_some_and(|pair| matches(pair, a, a_size, a_modified, b, b_size, b_modified))
}

pub(crate) fn is_pair_ignored_entries(first: &SimilarImagesAntiDuplEntry, second: &SimilarImagesAntiDuplEntry) -> bool {
    if is_pair_ignored(&first.path, first.size, first.modified_date, &second.path, second.size, second.modified_date) {
        return true;
    }
    let key = pair_key(&first.path, &second.path);
    if !store().read().expect("AntiDupl ignore lock poisoned").pairs.contains_key(&key) {
        return false;
    }
    let (Ok(first), Ok(second)) = (make_image(&first.path), make_image(&second.path)) else {
        return false;
    };
    is_pair_ignored(&first.path, first.size, first.modified, &second.path, second.size, second.modified)
}

pub(crate) fn filter_groups(groups: &mut Vec<Vec<SimilarImagesAntiDuplEntry>>) {
    groups.retain(|group| has_visible_pair(group));
}

pub(crate) fn has_visible_pair(group: &[SimilarImagesAntiDuplEntry]) -> bool {
    if group.len() < 2 {
        return false;
    }
    if group.len() > MAX_GROUP_PAIR_CHECK {
        return true;
    }
    for left in 0..group.len() {
        for right in (left + 1)..group.len() {
            if !is_pair_ignored_entries(&group[left], &group[right]) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use super::{IgnoredImage, IgnoredPair, insert_pair, pair_key, path_key};

    fn image(path: &str, size: u64, modified: u64) -> IgnoredImage {
        IgnoredImage {
            path: PathBuf::from(path),
            size,
            modified,
        }
    }

    #[test]
    fn a_pair_key_is_order_independent() {
        assert_eq!(pair_key(&PathBuf::from("a"), &PathBuf::from("b")), pair_key(&PathBuf::from("b"), &PathBuf::from("a")));
        assert_eq!(pair_key(&PathBuf::from("a"), &PathBuf::from("b")).0, "a");
    }

    #[test]
    fn windows_paths_compare_case_insensitively() {
        let first = PathBuf::from("first/Second.JPG");
        let second = PathBuf::from("first\\second.jpg");
        if cfg!(windows) {
            assert_eq!(path_key(&first), path_key(&second));
        } else {
            assert_ne!(path_key(&first), path_key(&second));
        }
    }

    #[test]
    fn an_ignored_pair_with_new_metadata_replaces_the_stale_entry() {
        let mut pairs = HashMap::new();
        let stale = IgnoredPair {
            a: image("a", 10, 20),
            b: image("b", 30, 40),
        };
        let fresh = IgnoredPair {
            a: image("a", 11, 21),
            b: image("b", 30, 40),
        };
        assert!(insert_pair(&mut pairs, &stale));
        assert!(!insert_pair(&mut pairs, &stale));
        assert!(insert_pair(&mut pairs, &fresh));
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs.values().next(), Some(&fresh));
    }

    #[test]
    fn a_stored_pair_matches_both_orientations() {
        let pair = IgnoredPair {
            a: image("a", 10, 20),
            b: image("b", 30, 40),
        };
        assert!(super::matches(&pair, &PathBuf::from("a"), 10, 20, &PathBuf::from("b"), 30, 40));
        assert!(super::matches(&pair, &PathBuf::from("b"), 30, 40, &PathBuf::from("a"), 10, 20));
        assert!(!super::matches(&pair, &PathBuf::from("a"), 11, 20, &PathBuf::from("b"), 30, 40));
    }

    #[test]
    fn an_unreadable_ignore_file_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("antidupl_ignored.json");
        std::fs::write(&file, b"keep me").unwrap();
        let store = super::IgnoreStore {
            pairs: HashMap::new(),
            file: Some(file.clone()),
            load_failed: true,
        };

        assert!(store.save().is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"keep me");
    }
}
