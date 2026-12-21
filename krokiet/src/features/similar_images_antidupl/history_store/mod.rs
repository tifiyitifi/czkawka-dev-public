use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use chrono::{Local, TimeZone};
use czkawka_core::common::config_cache_path::get_config_cache_path;
use czkawka_core::tools::similar_images_antidupl::{DEFAULT_REDUCED_SIZE, SimilarImagesAntiDuplEntry};
use serde::{Deserialize, Serialize};

use crate::settings::model::SettingsCustom;

pub(crate) const SCHEMA: u32 = 1;
const HISTORY_SUBFOLDER: &str = "similar_images_antidupl";
const INDEX_FILE: &str = "index.json";

static CURRENT_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
static WRITE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct HistoryFile {
    pub(crate) schema: u32,
    pub(crate) app_version: String,
    pub(crate) created_at_ms: i64,
    pub(crate) duration_ms: u64,
    pub(crate) scan: ScanSnapshot,
    pub(crate) info: InfoSnapshot,
    pub(crate) groups: Vec<Vec<EntrySnapshot>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct EntrySnapshot {
    pub(crate) path: PathBuf,
    pub(crate) size: u64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) modified_date: u64,
    #[serde(default)]
    pub(crate) blockiness: Option<f32>,
    #[serde(default)]
    pub(crate) blurring: Option<f32>,
    pub(crate) difference: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct InfoSnapshot {
    pub(crate) groups: usize,
    pub(crate) duplicates: usize,
    pub(crate) files: usize,
    #[serde(default)]
    pub(crate) found: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ScanSnapshot {
    pub(crate) included_paths: Vec<String>,
    pub(crate) included_paths_referenced: Vec<String>,
    pub(crate) excluded_paths: Vec<String>,
    pub(crate) excluded_items: String,
    pub(crate) allowed_extensions: String,
    pub(crate) excluded_extensions: String,
    pub(crate) minimum_file_size: i32,
    pub(crate) maximum_file_size: i32,
    pub(crate) recursive_search: bool,
    pub(crate) use_cache: bool,
    pub(crate) ignore_other_file_systems: bool,
    pub(crate) delete_outdated_cache_entries: bool,
    pub(crate) hide_hard_links: bool,
    pub(crate) max_difference: f32,
    pub(crate) detect_transformations: bool,
    pub(crate) ignore_same_size: bool,
    pub(crate) ignore_same_resolution: bool,
    pub(crate) dry_run: bool,
    #[serde(default)]
    pub(crate) path_config: crate::features::similar_images_antidupl::path_config::AntiDuplPathConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct HistoryMeta {
    pub(crate) file: String,
    pub(crate) created_at_ms: i64,
    pub(crate) groups: usize,
    pub(crate) duplicates: usize,
    pub(crate) files: usize,
    pub(crate) duration_ms: u64,
    pub(crate) bytes: u64,
    pub(crate) roots: Vec<String>,
    pub(crate) app_version: String,
    #[serde(default)]
    pub(crate) found: usize,
    #[serde(default)]
    pub(crate) max_difference: f32,
    #[serde(default)]
    pub(crate) detect_transformations: bool,
    #[serde(default)]
    pub(crate) ignore_same_size: bool,
    #[serde(default)]
    pub(crate) ignore_same_resolution: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct HistoryIndex {
    schema: u32,
    entries: Vec<HistoryMeta>,
}

pub(crate) fn current_file() -> Option<PathBuf> {
    CURRENT_FILE.lock().expect("AntiDupl history current lock poisoned").clone()
}

pub(crate) fn set_current(path: Option<PathBuf>) {
    *CURRENT_FILE.lock().expect("AntiDupl history current lock poisoned") = path;
}

pub(crate) fn prune(max_entries: usize) {
    let _guard = WRITE_LOCK.lock().expect("AntiDupl history write lock poisoned");
    let mut metas = load_index_entries();
    if metas.len() <= max_entries {
        save_index_unlocked(&metas);
        return;
    }
    let removed = metas.split_off(max_entries);
    let mut current = CURRENT_FILE.lock().expect("AntiDupl history current lock poisoned");
    for meta in removed {
        let path = meta_file_path(&meta.file);
        if current.as_deref() == Some(path.as_path()) {
            *current = None;
        }
        if let Err(error) = std::fs::remove_file(&path) {
            log::error!("Failed to prune AntiDupl history \"{}\": {error}", path.to_string_lossy());
        }
    }
    drop(current);
    save_index_unlocked(&metas);
}

pub(crate) fn load_index_entries() -> Vec<HistoryMeta> {
    let Some(dir) = history_dir() else {
        return Vec::new();
    };
    let mut index = read_index(&dir);
    index.entries.retain(|meta| meta_file_path(&meta.file).is_file());
    index.entries.sort_by_key(|entry| std::cmp::Reverse(entry.created_at_ms));
    index.entries
}

pub(crate) fn write_history(history: &HistoryFile, max_entries: usize) -> Result<HistoryMeta, String> {
    let dir = history_dir().ok_or_else(|| "Cannot resolve the history folder".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|error| format!("Cannot create {}: {error}", dir.to_string_lossy()))?;
    let _guard = WRITE_LOCK.lock().expect("AntiDupl history write lock poisoned");

    let base = Local
        .timestamp_millis_opt(history.created_at_ms)
        .single()
        .unwrap_or_else(Local::now)
        .format("%Y%m%d-%H%M%S")
        .to_string();
    let mut path = dir.join(format!("{base}.json"));
    for suffix in 1..1000 {
        if !path.exists() {
            break;
        }
        path = dir.join(format!("{base}_{suffix}.json"));
    }
    write_history_to(&path, history)?;

    let bytes = std::fs::metadata(&path).map_or(0, |meta| meta.len());
    let meta = history_meta(history, path.file_name().unwrap_or_default().to_string_lossy().to_string(), bytes);
    let mut index = read_index(&dir);
    index.entries.push(meta.clone());
    index.entries.sort_by_key(|entry| std::cmp::Reverse(entry.created_at_ms));
    index.entries.truncate(max_entries.max(1));
    // Without a persisted index the new file is unknown to the next load, so never prune it.
    match save_index_to(&dir, &index) {
        Ok(()) => prune_files(&dir, &index.entries),
        Err(error) => log::error!("{error}"),
    }
    Ok(meta)
}

pub(crate) fn write_history_to(path: &Path, history: &HistoryFile) -> Result<(), String> {
    let bytes = serde_json::to_vec(history).map_err(|error| format!("Cannot serialize history: {error}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes).map_err(|error| format!("Cannot write {}: {error}", tmp.to_string_lossy()))?;
    std::fs::rename(&tmp, path).map_err(|error| format!("Cannot replace {}: {error}", path.to_string_lossy()))
}

pub(crate) fn read_history(path: &Path) -> Result<HistoryFile, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("Cannot read {}: {error}", path.to_string_lossy()))?;
    serde_json::from_slice(&bytes).map_err(|error| format!("Cannot parse {}: {error}", path.to_string_lossy()))
}

pub(crate) fn refresh_index_entry(path: &Path) {
    let _guard = WRITE_LOCK.lock().expect("AntiDupl history write lock poisoned");
    let Some(dir) = history_dir() else {
        return;
    };
    let Some(name) = path.file_name().and_then(|name| name.to_str()).map(str::to_string) else {
        return;
    };
    let Ok(history) = read_history(path) else {
        return;
    };
    let bytes = std::fs::metadata(path).map_or(0, |meta| meta.len());
    let mut index = read_index(&dir);
    if let Some(meta) = index.entries.iter_mut().find(|meta| meta.file == name) {
        meta.bytes = bytes;
        meta.groups = history.info.groups;
        meta.duplicates = history.info.duplicates;
        meta.files = history.info.files;
        meta.duration_ms = history.duration_ms;
        if let Err(error) = save_index_to(&dir, &index) {
            log::error!("{error}");
        }
    }
}

pub(crate) fn save_index(metas: &[HistoryMeta]) {
    let _guard = WRITE_LOCK.lock().expect("AntiDupl history write lock poisoned");
    save_index_unlocked(metas);
}

fn save_index_unlocked(metas: &[HistoryMeta]) {
    if let Some(dir) = history_dir() {
        let index = HistoryIndex {
            schema: SCHEMA,
            entries: metas.to_vec(),
        };
        if let Err(error) = save_index_to(&dir, &index) {
            log::error!("{error}");
        }
    }
}

pub(crate) fn meta_file_path(file: &str) -> PathBuf {
    history_dir().map_or_else(|| PathBuf::from(file), |dir| dir.join(file))
}

pub(crate) fn clamp_max_entries(value: f32) -> i32 {
    (value.round() as i32).clamp(crate::settings::model::MIN_ANTIDUPL_HISTORY_ENTRIES, crate::settings::model::MAX_ANTIDUPL_HISTORY_ENTRIES)
}

pub(crate) fn history_meta(history: &HistoryFile, file: String, bytes: u64) -> HistoryMeta {
    HistoryMeta {
        file,
        created_at_ms: history.created_at_ms,
        groups: history.info.groups,
        duplicates: history.info.duplicates,
        files: history.info.files,
        duration_ms: history.duration_ms,
        bytes,
        roots: history.scan.included_paths.clone(),
        app_version: history.app_version.clone(),
        found: history.info.found,
        max_difference: history.scan.max_difference,
        detect_transformations: history.scan.detect_transformations,
        ignore_same_size: history.scan.ignore_same_size,
        ignore_same_resolution: history.scan.ignore_same_resolution,
    }
}

pub(crate) fn snapshot_groups(groups: &[Vec<SimilarImagesAntiDuplEntry>]) -> Vec<Vec<EntrySnapshot>> {
    groups
        .iter()
        .map(|group| {
            group
                .iter()
                .map(|entry| EntrySnapshot {
                    path: entry.path.clone(),
                    size: entry.size,
                    width: entry.width,
                    height: entry.height,
                    modified_date: entry.modified_date,
                    blockiness: entry.blockiness,
                    blurring: entry.blurring,
                    difference: entry.difference,
                })
                .collect()
        })
        .collect()
}

impl EntrySnapshot {
    pub(crate) fn into_entry(self) -> SimilarImagesAntiDuplEntry {
        SimilarImagesAntiDuplEntry {
            path: self.path,
            size: self.size,
            width: self.width,
            height: self.height,
            modified_date: self.modified_date,
            side: DEFAULT_REDUCED_SIZE,
            pixels: Vec::new(),
            fast: Vec::new(),
            pixel_hash: 0,
            blockiness: self.blockiness,
            blurring: self.blurring,
            difference: self.difference,
        }
    }
}

impl ScanSnapshot {
    pub(crate) fn from_settings(settings: &SettingsCustom) -> Self {
        Self {
            included_paths: settings.enabled_included_paths().iter().map(|path| path.to_string_lossy().to_string()).collect(),
            included_paths_referenced: settings.enabled_reference_paths().iter().map(|path| path.to_string_lossy().to_string()).collect(),
            excluded_paths: settings.excluded_paths.iter().map(|path| path.to_string_lossy().to_string()).collect(),
            excluded_items: settings.excluded_items.clone(),
            allowed_extensions: settings.allowed_extensions.clone(),
            excluded_extensions: settings.excluded_extensions.clone(),
            minimum_file_size: settings.minimum_file_size,
            maximum_file_size: settings.maximum_file_size,
            recursive_search: settings.recursive_search,
            use_cache: settings.use_cache,
            ignore_other_file_systems: settings.ignore_other_file_systems,
            delete_outdated_cache_entries: settings.delete_outdated_cache_entries,
            hide_hard_links: settings.hide_hard_links,
            max_difference: settings.similar_images_antidupl_current_difference,
            detect_transformations: settings.similar_images_antidupl_detect_transformations,
            ignore_same_size: settings.similar_images_antidupl_ignore_same_size,
            ignore_same_resolution: settings.similar_images_antidupl_ignore_same_resolution,
            dry_run: settings.similar_images_antidupl_dry_run,
            path_config: settings.similar_images_antidupl_path_config.clone(),
        }
    }
}

fn read_index(dir: &Path) -> HistoryIndex {
    let path = dir.join(INDEX_FILE);
    if let Ok(bytes) = std::fs::read(&path)
        && let Ok(index) = serde_json::from_slice::<HistoryIndex>(&bytes)
        && index.schema == SCHEMA
    {
        return index;
    }
    rebuild_index(dir)
}

fn rebuild_index(dir: &Path) -> HistoryIndex {
    let mut entries = Vec::new();
    if let Ok(read_dir) = std::fs::read_dir(dir) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|extension| extension != "json") || path.file_name().is_some_and(|name| name == INDEX_FILE) {
                continue;
            }
            let Ok(history) = read_history(&path) else {
                continue;
            };
            if history.schema != SCHEMA {
                continue;
            }
            let bytes = entry.metadata().map_or(0, |meta| meta.len());
            entries.push(history_meta(&history, path.file_name().unwrap_or_default().to_string_lossy().to_string(), bytes));
        }
    }
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.created_at_ms));
    let index = HistoryIndex { schema: SCHEMA, entries };
    if let Err(error) = save_index_to(dir, &index) {
        log::error!("{error}");
    }
    index
}

fn save_index_to(dir: &Path, index: &HistoryIndex) -> Result<(), String> {
    let path = dir.join(INDEX_FILE);
    let tmp = dir.join("index.json.tmp");
    let bytes = serde_json::to_vec(index).map_err(|error| format!("Cannot serialize the AntiDupl history index: {error}"))?;
    std::fs::write(&tmp, bytes)
        .and_then(|()| std::fs::rename(&tmp, &path))
        .map_err(|error| format!("Cannot save AntiDupl history index \"{}\": {error}", path.to_string_lossy()))
}

fn prune_files(dir: &Path, metas: &[HistoryMeta]) {
    let keep: std::collections::HashSet<&str> = metas.iter().map(|meta| meta.file.as_str()).collect();
    if let Ok(read_dir) = std::fs::read_dir(dir) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name == INDEX_FILE || keep.contains(name) {
                continue;
            }
            let _ = std::fs::remove_file(&path);
        }
    }
}

pub(crate) fn history_dir() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(dir) = executable_history_dir() {
            return Some(dir);
        }
        let dir = get_config_cache_path().map(|path| path.cache_folder.join("history").join(HISTORY_SUBFOLDER));
        if let Some(dir) = dir
            && std::fs::create_dir_all(&dir).is_ok()
        {
            return Some(dir);
        }
        None
    })
    .clone()
}

fn executable_history_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.join("history").join(HISTORY_SUBFOLDER);
    std::fs::create_dir_all(&dir).ok()?;
    let probe = dir.join(".write_probe");
    std::fs::write(&probe, b"").ok()?;
    let _ = std::fs::remove_file(&probe);
    Some(dir)
}

#[cfg(test)]
mod tests;
