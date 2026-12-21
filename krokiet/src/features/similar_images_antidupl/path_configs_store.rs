use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::Local;
use czkawka_core::common::config_cache_path::get_config_cache_path;
use log::{error, info};
use serde::{Deserialize, Serialize};

use crate::features::similar_images_antidupl::path_config::AntiDuplPathConfig;
use crate::settings::model::SettingsCustom;

const STORE_FILE: &str = "antidupl_path_configs.json";
const STORE_VERSION: u32 = 1;

static STORE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct SavedPathConfig {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) saved_at_ms: i64,
    #[serde(default)]
    pub(crate) last_used_ms: i64,
    #[serde(default)]
    pub(crate) use_count: u32,
    #[serde(default)]
    pub(crate) included: Vec<String>,
    #[serde(default)]
    pub(crate) excluded: Vec<String>,
    #[serde(default)]
    pub(crate) referenced: Vec<String>,
    #[serde(default)]
    pub(crate) config: AntiDuplPathConfig,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoreFile {
    version: u32,
    #[serde(default)]
    configs: Vec<SavedPathConfig>,
}

fn store_file() -> Option<PathBuf> {
    get_config_cache_path().map(|paths| paths.config_folder.join(STORE_FILE))
}

fn now_ms() -> i64 {
    Local::now().timestamp_millis()
}

fn paths_to_strings(paths: &[PathBuf]) -> Vec<String> {
    paths.iter().map(|path| path.to_string_lossy().to_string()).collect()
}

fn content_id(included: &[String], excluded: &[String], referenced: &[String], config: &AntiDuplPathConfig) -> String {
    let mut included = included.to_vec();
    let mut excluded = excluded.to_vec();
    let mut referenced = referenced.to_vec();
    included.sort();
    excluded.sort();
    referenced.sort();
    let payload = serde_json::to_string(&(included, excluded, referenced, config)).unwrap_or_default();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in payload.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn default_name(included: &[String]) -> String {
    let first = included
        .first()
        .and_then(|path| Path::new(path).file_name())
        .map(|name| name.to_string_lossy().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Paths".to_string());
    format!("{first} ({} paths)", included.len())
}

fn load_from(file: &Path) -> Vec<SavedPathConfig> {
    let Ok(bytes) = std::fs::read(file) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_slice::<StoreFile>(&bytes) else {
        error!("Cannot parse the saved path configuration file \"{}\"", file.to_string_lossy());
        return Vec::new();
    };
    if parsed.version != STORE_VERSION {
        error!("Unsupported saved path configuration version {}", parsed.version);
        return Vec::new();
    }
    parsed.configs
}

fn save_to(file: &Path, configs: &[SavedPathConfig]) -> Result<(), String> {
    if let Some(parent) = file.parent()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        return Err(format!("Cannot create the configuration folder \"{}\": {error}", parent.to_string_lossy()));
    }
    let payload = StoreFile {
        version: STORE_VERSION,
        configs: configs.to_vec(),
    };
    let serialized = serde_json::to_vec_pretty(&payload).map_err(|error| format!("Cannot serialize the saved path configurations: {error}"))?;
    let temporary = file.with_extension("json.tmp");
    std::fs::write(&temporary, &serialized).map_err(|error| format!("Cannot write \"{}\": {error}", temporary.to_string_lossy()))?;
    std::fs::rename(&temporary, file).map_err(|error| format!("Cannot replace \"{}\": {error}", file.to_string_lossy()))
}

fn sort_by_recent(configs: &mut [SavedPathConfig]) {
    configs.sort_by(|first, second| second.last_used_ms.cmp(&first.last_used_ms).then_with(|| second.saved_at_ms.cmp(&first.saved_at_ms)));
}

pub(crate) fn load_all() -> Vec<SavedPathConfig> {
    let Some(file) = store_file() else {
        return Vec::new();
    };
    let mut configs = load_from(&file);
    sort_by_recent(&mut configs);
    configs
}

fn save_all(configs: &[SavedPathConfig]) -> Result<(), String> {
    let Some(file) = store_file() else {
        return Err("Cannot resolve the configuration folder".to_string());
    };
    save_to(&file, configs)
}

/// Records the current path configuration. Identical configurations only refresh their timestamp,
/// and the oldest entries beyond the configured limit are dropped.
pub(crate) fn auto_save(custom: &SettingsCustom) {
    if !custom.similar_images_antidupl_auto_save_path_config {
        return;
    }
    let _guard = STORE_LOCK.lock().expect("saved path configuration lock poisoned");

    let included = paths_to_strings(&custom.included_paths);
    let excluded = paths_to_strings(&custom.excluded_paths);
    let referenced = paths_to_strings(&custom.included_paths_referenced);
    let id = content_id(&included, &excluded, &referenced, &custom.similar_images_antidupl_path_config);

    let mut configs = load_all();
    let now = now_ms();
    if let Some(existing) = configs.iter_mut().find(|entry| entry.id == id) {
        existing.saved_at_ms = now;
        existing.last_used_ms = now;
        existing.use_count = existing.use_count.saturating_add(1);
    } else {
        configs.push(SavedPathConfig {
            id,
            name: default_name(&included),
            saved_at_ms: now,
            last_used_ms: now,
            use_count: 1,
            included,
            excluded,
            referenced,
            config: custom.similar_images_antidupl_path_config.clone(),
        });
    }

    sort_by_recent(&mut configs);
    let limit = usize::try_from(custom.similar_images_antidupl_path_config_max_entries).unwrap_or(50).max(1);
    configs.truncate(limit);
    if let Err(error) = save_all(&configs) {
        error!("Cannot save the path configuration history: {error}");
    } else {
        info!("Saved path configuration history with {} entries", configs.len());
    }
}

pub(crate) fn touch(id: &str) {
    let _guard = STORE_LOCK.lock().expect("saved path configuration lock poisoned");
    let mut configs = load_all();
    let Some(entry) = configs.iter_mut().find(|entry| entry.id == id) else {
        return;
    };
    entry.last_used_ms = now_ms();
    entry.use_count = entry.use_count.saturating_add(1);
    if let Err(error) = save_all(&configs) {
        error!("Cannot update the path configuration history: {error}");
    }
}

pub(crate) fn delete(id: &str) -> Result<(), String> {
    let _guard = STORE_LOCK.lock().expect("saved path configuration lock poisoned");
    let mut configs = load_all();
    configs.retain(|entry| entry.id != id);
    save_all(&configs)
}

pub(crate) fn rename(id: &str, name: &str) -> Result<(), String> {
    let _guard = STORE_LOCK.lock().expect("saved path configuration lock poisoned");
    let mut configs = load_all();
    let Some(entry) = configs.iter_mut().find(|entry| entry.id == id) else {
        return Err("The saved path configuration no longer exists".to_string());
    };
    entry.name = name.trim().to_string();
    save_all(&configs)
}

pub(crate) fn get(id: &str) -> Option<SavedPathConfig> {
    load_all().into_iter().find(|entry| entry.id == id)
}

/// Saves the configuration currently shown in the editor, even if auto-save is off.
pub(crate) fn save_current(custom: &SettingsCustom, name: &str) -> Result<(), String> {
    let _guard = STORE_LOCK.lock().expect("saved path configuration lock poisoned");
    let included = paths_to_strings(&custom.included_paths);
    let excluded = paths_to_strings(&custom.excluded_paths);
    let referenced = paths_to_strings(&custom.included_paths_referenced);
    let id = content_id(&included, &excluded, &referenced, &custom.similar_images_antidupl_path_config);
    let now = now_ms();
    let mut configs = load_all();
    if let Some(existing) = configs.iter_mut().find(|entry| entry.id == id) {
        existing.last_used_ms = now;
        existing.use_count = existing.use_count.saturating_add(1);
        if !name.trim().is_empty() {
            existing.name = name.trim().to_string();
        }
    } else {
        configs.push(SavedPathConfig {
            id,
            name: if name.trim().is_empty() { default_name(&included) } else { name.trim().to_string() },
            saved_at_ms: now,
            last_used_ms: now,
            use_count: 1,
            included,
            excluded,
            referenced,
            config: custom.similar_images_antidupl_path_config.clone(),
        });
    }
    sort_by_recent(&mut configs);
    let limit = usize::try_from(custom.similar_images_antidupl_path_config_max_entries).unwrap_or(50).max(1);
    configs.truncate(limit);
    save_all(&configs)
}

#[cfg(test)]
mod tests {
    use super::{SavedPathConfig, content_id, default_name, load_from, save_to, sort_by_recent};
    use crate::features::similar_images_antidupl::path_config::AntiDuplPathConfig;

    #[test]
    fn a_saved_configuration_survives_a_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("paths.json");
        let config = SavedPathConfig {
            id: "abc".to_string(),
            name: "Sample".to_string(),
            saved_at_ms: 10,
            last_used_ms: 20,
            use_count: 2,
            included: vec!["/a".to_string()],
            excluded: vec![],
            referenced: vec![],
            config: AntiDuplPathConfig::default(),
        };
        save_to(&file, std::slice::from_ref(&config)).unwrap();
        assert_eq!(load_from(&file), vec![config]);
    }

    #[test]
    fn identical_content_has_the_same_id() {
        let first = content_id(&["/a".to_string()], &[], &[], &AntiDuplPathConfig::default());
        let second = content_id(&["/a".to_string()], &[], &[], &AntiDuplPathConfig::default());
        let other = content_id(&["/b".to_string()], &[], &[], &AntiDuplPathConfig::default());
        assert_eq!(first, second);
        assert_ne!(first, other);
    }

    #[test]
    fn reordered_paths_have_the_same_id() {
        let first = content_id(&["/a".to_string(), "/b".to_string()], &[], &[], &AntiDuplPathConfig::default());
        let second = content_id(&["/b".to_string(), "/a".to_string()], &[], &[], &AntiDuplPathConfig::default());
        assert_eq!(first, second);
    }

    #[test]
    fn the_default_name_uses_the_last_component() {
        assert_eq!(default_name(&["/home/user/photos".to_string(), "/home/user/backup".to_string()]), "photos (2 paths)");
    }

    #[test]
    fn the_newest_configuration_comes_first() {
        let mut configs = vec![
            SavedPathConfig {
                last_used_ms: 1,
                ..SavedPathConfig::default()
            },
            SavedPathConfig {
                last_used_ms: 5,
                ..SavedPathConfig::default()
            },
        ];
        sort_by_recent(&mut configs);
        assert_eq!(configs[0].last_used_ms, 5);
    }
}
