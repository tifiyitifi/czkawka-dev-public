use std::collections::HashMap;
use std::path::Path;
use std::sync::{OnceLock, RwLock};
use std::time::UNIX_EPOCH;

use czkawka_core::tools::similar_images_antidupl::SimilarImagesAntiDuplEntry;
use czkawka_core::tools::similar_images_antidupl::quality::ImageQuality;

#[derive(Clone, Copy)]
struct StoredQuality {
    size: u64,
    modified: u64,
    quality: ImageQuality,
}

static QUALITY: OnceLock<RwLock<HashMap<String, StoredQuality>>> = OnceLock::new();

fn store() -> &'static RwLock<HashMap<String, StoredQuality>> {
    QUALITY.get_or_init(|| RwLock::new(HashMap::new()))
}

fn path_key(path: &Path) -> String {
    if cfg!(windows) {
        path.to_string_lossy().replace('/', "\\").to_lowercase()
    } else {
        path.to_string_lossy().to_string()
    }
}

pub(crate) fn set_from_groups(groups: &[Vec<SimilarImagesAntiDuplEntry>]) {
    let mut map = HashMap::new();
    for entry in groups.iter().flatten() {
        let (Some(blockiness), Some(blurring)) = (entry.blockiness, entry.blurring) else {
            continue;
        };
        map.insert(
            path_key(&entry.path),
            StoredQuality {
                size: entry.size,
                modified: entry.modified_date,
                quality: ImageQuality { blockiness, blurring },
            },
        );
    }
    *store().write().expect("AntiDupl quality lock poisoned") = map;
}

pub(crate) fn get(path: &Path) -> Option<ImageQuality> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    get_with(path, metadata.len(), modified)
}

pub(crate) fn get_with(path: &Path, size: u64, modified: u64) -> Option<ImageQuality> {
    let map = store().read().expect("AntiDupl quality lock poisoned");
    let stored = map.get(&path_key(path))?;
    (stored.size == size && stored.modified == modified).then_some(stored.quality)
}

pub(crate) fn rename(old: &Path, new: &Path) {
    let mut map = store().write().expect("AntiDupl quality lock poisoned");
    if let Some(value) = map.remove(&path_key(old)) {
        map.insert(path_key(new), value);
    }
}

pub(crate) fn format_blockiness(quality: Option<ImageQuality>) -> String {
    quality.map_or_else(|| "-".to_string(), |quality| format!("{:.2}%", quality.blockiness))
}

pub(crate) fn format_blurring(quality: Option<ImageQuality>) -> String {
    quality.map_or_else(|| "-".to_string(), |quality| format!("{:.2}", quality.blurring))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::UNIX_EPOCH;

    use czkawka_core::tools::similar_images_antidupl::SimilarImagesAntiDuplEntry;
    use czkawka_core::tools::similar_images_antidupl::quality::ImageQuality;

    use super::{format_blurring, get, path_key, set_from_groups};

    #[test]
    fn windows_keys_ignore_separators_and_case() {
        if cfg!(windows) {
            assert_eq!(path_key(std::path::Path::new("first/Second.JPG")), path_key(std::path::Path::new("first\\second.jpg")));
        }
    }

    #[test]
    fn quality_text_has_a_fallback() {
        assert_eq!(format_blurring(None), "-");
        assert_eq!(format_blurring(Some(ImageQuality { blockiness: 0.0, blurring: 2.5 })), "2.50");
    }

    #[test]
    fn the_map_validates_size_and_modification_time() {
        let dir = std::env::temp_dir().join(format!("czkawka-quality-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("image.jpg");
        std::fs::write(&path, b"payload").unwrap();
        let metadata = std::fs::metadata(&path).unwrap();
        let modified = metadata.modified().unwrap().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let entry = SimilarImagesAntiDuplEntry {
            path: path.clone(),
            size: metadata.len(),
            width: 1,
            height: 1,
            modified_date: modified,
            side: 32,
            pixels: Vec::new(),
            fast: Vec::new(),
            pixel_hash: 0,
            blockiness: Some(2.0),
            blurring: Some(3.0),
            difference: 0,
        };
        set_from_groups(&[vec![entry]]);
        assert_eq!(get(&path), Some(ImageQuality { blockiness: 2.0, blurring: 3.0 }));
        std::fs::write(&path, b"changed payload").unwrap();
        assert_eq!(get(&path), None);
        let _ = std::fs::remove_dir_all(PathBuf::from(&dir));
    }
}
