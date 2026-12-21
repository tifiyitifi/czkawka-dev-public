use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::UNIX_EPOCH;

use crossbeam_channel::{Receiver, Sender, unbounded};
use czkawka_core::common::image::{ImgResizeOptions, load_image_from_path};
use log::{debug, trace};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel, Weak};

use crate::features::thumbnail_grid::{row_path, tool_model};
use crate::settings::model::{DEFAULT_ANTIDUPL_THUMBNAIL_SIZE, MAX_ANTIDUPL_THUMBNAIL_SIZE, MIN_ANTIDUPL_THUMBNAIL_SIZE};
use crate::{MainWindow, ThumbnailGridState, flk};

const CACHE_ENTRIES: usize = 400;
const CACHE_BYTES: usize = 64 * 1024 * 1024;
const WORKER_COUNT: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct CacheKey {
    path: PathBuf,
    modified_ms: u64,
    size: u64,
    decode_size: u32,
}

#[derive(Default)]
struct Cache {
    images: HashMap<CacheKey, Arc<SharedPixelBuffer<Rgba8Pixel>>>,
    order: VecDeque<CacheKey>,
    failed: HashSet<CacheKey>,
    bytes: usize,
}

struct Job {
    generation: u64,
    index: usize,
    key: CacheKey,
}

static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
static SENDER: OnceLock<Sender<Job>> = OnceLock::new();
static IN_FLIGHT: OnceLock<Mutex<HashSet<(usize, PathBuf)>>> = OnceLock::new();
static LOADED: OnceLock<Mutex<VecDeque<usize>>> = OnceLock::new();
static GENERATION: AtomicU64 = AtomicU64::new(0);
static SIZE: AtomicU32 = AtomicU32::new(DEFAULT_ANTIDUPL_THUMBNAIL_SIZE as u32);

pub(crate) fn connect(app: &MainWindow) {
    SIZE.store(
        clamp_size(app.global::<crate::Settings>().get_similar_images_antidupl_thumbnail_size().round() as i32),
        Ordering::Relaxed,
    );
    let (sender, receiver) = unbounded();
    if SENDER.set(sender).is_err() {
        return;
    }
    for worker in 0..WORKER_COUNT {
        let receiver = receiver.clone();
        let weak = app.as_weak();
        thread::Builder::new()
            .name(format!("antidupl-thumbnail-{worker}"))
            .spawn(move || run_worker(&weak, receiver))
            .expect("Failed to start the AntiDupl thumbnail worker");
    }
    let weak = app.as_weak();
    app.global::<crate::ThumbnailGridCallabler>().on_request_thumbnail(move |index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if index >= 0 {
            request(&app, index as usize);
        }
    });
    update_cache_info(app);
}

fn run_worker(weak: &Weak<MainWindow>, receiver: Receiver<Job>) {
    for job in receiver {
        if job.generation != GENERATION.load(Ordering::Relaxed) {
            remove_in_flight(job.index, &job.key.path);
            continue;
        }

        if let Some(buffer) = cached(&job.key) {
            deliver(weak, job, buffer);
            continue;
        }

        match decode(&job.key) {
            Some(buffer) => {
                if job.generation == GENERATION.load(Ordering::Relaxed) {
                    store_in_cache(&job.key, &buffer);
                }
                deliver(weak, job, buffer);
            }
            None => {
                mark_failed(&job.key);
                remove_in_flight(job.index, &job.key.path);
            }
        }
    }
}

fn decode(key: &CacheKey) -> Option<Arc<SharedPixelBuffer<Rgba8Pixel>>> {
    let size = SIZE.load(Ordering::Relaxed).clamp(MIN_ANTIDUPL_THUMBNAIL_SIZE as u32, MAX_ANTIDUPL_THUMBNAIL_SIZE as u32);
    let path = key.path.to_string_lossy().to_string();
    match load_image_from_path(
        &path,
        Some(ImgResizeOptions {
            max_width: size,
            max_height: size,
        }),
    ) {
        Ok(loaded) => {
            let (width, height) = (loaded.image.width(), loaded.image.height());
            let rgba = loaded.image.into_rgba8();
            Some(Arc::new(SharedPixelBuffer::clone_from_slice(&rgba, width, height)))
        }
        Err(error) => {
            debug!("Cannot decode AntiDupl thumbnail \"{}\": {error}", key.path.to_string_lossy());
            None
        }
    }
}

fn deliver(weak: &Weak<MainWindow>, job: Job, buffer: Arc<SharedPixelBuffer<Rgba8Pixel>>) {
    let index = job.index;
    let expected = job.key.path.clone();
    let weak = weak.clone();
    let result = weak.upgrade_in_event_loop(move |app| {
        if job.generation == GENERATION.load(Ordering::Relaxed) {
            let current = tool_model(&app).and_then(|(tool, model)| row_path(&model, tool, job.index));
            if current.as_deref() == Some(job.key.path.as_path()) {
                set_row_image(&app, job.index, Image::from_rgba8((*buffer).clone()));
            } else {
                debug!(
                    "thumbnail: dropping the decoded image for row {} because it now shows {:?}",
                    job.index,
                    current.as_ref().map(|path| path.to_string_lossy().to_string())
                );
            }
        } else {
            debug!("thumbnail: dropping a decoded image for row {} from an older layout", job.index);
        }
        remove_in_flight(job.index, &job.key.path);
    });
    if let Err(error) = result {
        trace!("Dropping AntiDupl thumbnail after event loop shutdown: {error}");
        remove_in_flight(index, &expected);
    }
}

pub(crate) fn request(app: &MainWindow, index: usize) {
    let Some((tool, model)) = tool_model(app) else {
        return;
    };
    let Some(path) = row_path(&model, tool, index) else {
        debug!("thumbnail: no image path for row {index} of {tool:?}");
        return;
    };
    let key = cache_key(&path);

    if let Some(buffer) = cached(&key) {
        set_row_image(app, index, Image::from_rgba8((*buffer).clone()));
        return;
    }

    if is_failed(&key) {
        return;
    }

    if !mark_in_flight(index, &key.path) {
        return;
    }

    let Some(sender) = SENDER.get() else {
        remove_in_flight(index, &key.path);
        return;
    };
    let path_for_cleanup = key.path.clone();
    let job = Job {
        generation: GENERATION.load(Ordering::Relaxed),
        index,
        key,
    };
    if sender.send(job).is_err() {
        remove_in_flight(index, &path_for_cleanup);
    }
}

pub(crate) fn reset_for_model(app: &MainWindow) {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    if let Some(in_flight) = IN_FLIGHT.get() {
        in_flight.lock().expect("AntiDupl thumbnail in-flight lock poisoned").clear();
    }
    if let Some(loaded) = LOADED.get() {
        loaded.lock().expect("AntiDupl thumbnail loaded lock poisoned").clear();
    }
    let model = tool_model(app);
    let count = model.as_ref().map_or(0, |(_, model)| model.row_count());
    debug!("thumbnail: reset_for_model has_model={} rows={count}", model.is_some());
    let images: Vec<Image> = (0..count).map(|_| Image::default()).collect();
    app.global::<ThumbnailGridState>().set_thumbnails(ModelRc::new(VecModel::from(images)));
}

/// Starts an in-place model change: in-flight decodes are dropped and the row bookkeeping is
/// cleared, but the decoded images already in the model stay where they are.
pub(crate) fn begin_model_change() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    if let Some(in_flight) = IN_FLIGHT.get() {
        in_flight.lock().expect("AntiDupl thumbnail in-flight lock poisoned").clear();
    }
    if let Some(loaded) = LOADED.get() {
        loaded.lock().expect("AntiDupl thumbnail loaded lock poisoned").clear();
    }
}

pub(crate) fn clear(app: &MainWindow) {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    if let Some(in_flight) = IN_FLIGHT.get() {
        in_flight.lock().expect("AntiDupl thumbnail in-flight lock poisoned").clear();
    }
    if let Some(loaded) = LOADED.get() {
        loaded.lock().expect("AntiDupl thumbnail loaded lock poisoned").clear();
    }
    if let Some(cache) = CACHE.get() {
        let mut cache = cache.lock().expect("AntiDupl thumbnail cache lock poisoned");
        cache.images.clear();
        cache.order.clear();
        cache.failed.clear();
        cache.bytes = 0;
    }
    app.global::<ThumbnailGridState>().set_thumbnails(ModelRc::new(VecModel::from(Vec::<Image>::new())));
}

pub(crate) fn set_size(app: &MainWindow, size: i32) {
    let size = clamp_size(size);
    if SIZE.swap(size, Ordering::Relaxed) == size {
        return;
    }
    clear(app);
    update_cache_info(app);
}

fn clamp_size(size: i32) -> u32 {
    size.clamp(MIN_ANTIDUPL_THUMBNAIL_SIZE, MAX_ANTIDUPL_THUMBNAIL_SIZE) as u32
}

pub(crate) fn invalidate_path(path: &Path) {
    let Some(cache) = CACHE.get() else {
        return;
    };
    let mut cache = cache.lock().expect("AntiDupl thumbnail cache lock poisoned");
    cache.images.retain(|key, _| key.path != path);
    cache.order.retain(|key| key.path != path);
    cache.failed.retain(|key| key.path != path);
    cache.bytes = cache.images.values().map(|buffer| buffer_bytes(buffer)).sum();
}

pub(crate) fn refresh_info(app: &MainWindow) {
    update_cache_info(app);
}

fn update_cache_info(app: &MainWindow) {
    let size = SIZE.load(Ordering::Relaxed);
    let (count, bytes) = cache_capacity(size);
    let megabytes = bytes as f64 / 1024.0 / 1024.0;
    let text = flk!("antidupl_thumbnail_cache_info", size = size, count = count, mb = format!("{megabytes:.0}"));
    app.global::<ThumbnailGridState>().set_thumbnail_cache_info(text.into());
}

fn cache_capacity(size: u32) -> (usize, u64) {
    let tile_bytes = u64::from(size.max(1)) * u64::from(size.max(1)) * 4;
    let entries = (CACHE_BYTES as u64 / tile_bytes).min(CACHE_ENTRIES as u64);
    (entries as usize, entries * tile_bytes)
}

fn cache_key(path: &Path) -> CacheKey {
    cache_key_with_size(path, SIZE.load(Ordering::Relaxed))
}

fn cache_key_with_size(path: &Path, decode_size: u32) -> CacheKey {
    let metadata = std::fs::metadata(path).ok();
    let size = metadata.as_ref().map_or(0, std::fs::Metadata::len);
    let modified_ms = metadata
        .and_then(|metadata| metadata.modified().ok())
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_millis() as u64);
    CacheKey {
        path: path.to_path_buf(),
        modified_ms,
        size,
        decode_size,
    }
}

fn cached(key: &CacheKey) -> Option<Arc<SharedPixelBuffer<Rgba8Pixel>>> {
    let cache = CACHE.get_or_init(|| Mutex::new(Cache::default()));
    let mut cache = cache.lock().expect("AntiDupl thumbnail cache lock poisoned");
    let buffer = cache.images.get(key).cloned()?;
    cache.order.retain(|existing| existing != key);
    cache.order.push_back(key.clone());
    Some(buffer)
}

fn store_in_cache(key: &CacheKey, buffer: &Arc<SharedPixelBuffer<Rgba8Pixel>>) {
    let cache = CACHE.get_or_init(|| Mutex::new(Cache::default()));
    let mut cache = cache.lock().expect("AntiDupl thumbnail cache lock poisoned");
    match cache.images.insert(key.clone(), Arc::clone(buffer)) {
        Some(replaced) => {
            cache.bytes = cache.bytes.saturating_sub(buffer_bytes(&replaced)) + buffer_bytes(buffer);
            cache.order.retain(|existing| existing != key);
        }
        None => {
            cache.bytes += buffer_bytes(buffer);
        }
    }
    cache.order.push_back(key.clone());

    while cache.images.len() > CACHE_ENTRIES || cache.bytes > CACHE_BYTES {
        let Some(oldest) = cache.order.pop_front() else {
            break;
        };
        if let Some(removed) = cache.images.remove(&oldest) {
            cache.bytes = cache.bytes.saturating_sub(buffer_bytes(&removed));
        }
    }
}

fn mark_failed(key: &CacheKey) {
    let cache = CACHE.get_or_init(|| Mutex::new(Cache::default()));
    let mut cache = cache.lock().expect("AntiDupl thumbnail cache lock poisoned");
    cache.failed.insert(key.clone());
}

fn is_failed(key: &CacheKey) -> bool {
    let cache = CACHE.get_or_init(|| Mutex::new(Cache::default()));
    let cache = cache.lock().expect("AntiDupl thumbnail cache lock poisoned");
    let failed = cache.failed.contains(key);
    if failed {
        debug!("thumbnail: negative cache hit for \"{}\"", key.path.to_string_lossy());
    }
    failed
}

fn mark_in_flight(index: usize, path: &Path) -> bool {
    let in_flight = IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()));
    let mut in_flight = in_flight.lock().expect("AntiDupl thumbnail in-flight lock poisoned");
    in_flight.insert((index, path.to_path_buf()))
}

fn remove_in_flight(index: usize, path: &Path) {
    if let Some(in_flight) = IN_FLIGHT.get() {
        in_flight.lock().expect("AntiDupl thumbnail in-flight lock poisoned").remove(&(index, path.to_path_buf()));
    }
}

fn buffer_bytes(buffer: &SharedPixelBuffer<Rgba8Pixel>) -> usize {
    buffer.width() as usize * buffer.height() as usize * 4
}

fn set_row_image(app: &MainWindow, index: usize, image: Image) {
    {
        let thumbnails = app.global::<ThumbnailGridState>().get_thumbnails();
        let Some(thumbnails) = thumbnails.as_any().downcast_ref::<VecModel<Image>>() else {
            debug!("thumbnail: the image model is not a VecModel, dropping row {index}");
            return;
        };
        if index >= thumbnails.row_count() {
            debug!("thumbnail: dropping the image for row {index}, the model has {} rows", thumbnails.row_count());
            return;
        }
        thumbnails.set_row_data(index, image);
    }
    remember_loaded(app, index);
}

fn remember_loaded(app: &MainWindow, index: usize) {
    let limit = model_image_limit(SIZE.load(Ordering::Relaxed));
    let evicted: Vec<usize> = {
        let loaded = LOADED.get_or_init(|| Mutex::new(VecDeque::new()));
        let mut loaded = loaded.lock().expect("AntiDupl thumbnail loaded lock poisoned");
        loaded.retain(|existing| *existing != index);
        loaded.push_back(index);

        let mut evicted = Vec::new();
        while loaded.len() > limit {
            let Some(oldest) = loaded.pop_front() else {
                break;
            };
            if oldest.abs_diff(index) <= 64 {
                loaded.push_back(oldest);
                break;
            }
            evicted.push(oldest);
        }
        evicted
    };

    if evicted.is_empty() {
        return;
    }
    if let Some(thumbnails) = app.global::<ThumbnailGridState>().get_thumbnails().as_any().downcast_ref::<VecModel<Image>>() {
        for old in evicted {
            if old < thumbnails.row_count() {
                thumbnails.set_row_data(old, Image::default());
            }
        }
    }
}

fn model_image_limit(size: u32) -> usize {
    (48 * 1024 * 1024 / (size as usize * size as usize * 4).max(1)).clamp(200, 800)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::{CACHE_BYTES, CACHE_ENTRIES, cache_capacity, cache_key_with_size, clamp_size};

    #[test]
    fn cache_capacity_stops_at_the_entry_limit_for_small_tiles() {
        assert_eq!(cache_capacity(64), (CACHE_ENTRIES, CACHE_ENTRIES as u64 * 64 * 64 * 4));
    }

    #[test]
    fn cache_capacity_stops_at_the_byte_limit_for_large_tiles() {
        assert_eq!(cache_capacity(256), (CACHE_BYTES / (256 * 256 * 4), CACHE_BYTES as u64));
    }

    #[test]
    fn cache_capacity_handles_a_zero_size() {
        assert_eq!(cache_capacity(0).0, CACHE_ENTRIES);
    }

    #[test]
    fn the_cache_key_separates_the_decode_sizes() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("page.png");
        fs::write(&path, b"payload").unwrap();

        let small = cache_key_with_size(&path, 128);
        let large = cache_key_with_size(&path, 256);

        assert_ne!(small, large);
        assert_eq!(small.path, large.path);
        assert_eq!(small.decode_size, 128);
        assert_eq!(large.decode_size, 256);
    }

    #[test]
    fn the_thumbnail_size_is_clamped_to_the_configured_range() {
        assert_eq!(clamp_size(32), 64);
        assert_eq!(clamp_size(128), 128);
        assert_eq!(clamp_size(999), 256);
    }

    #[test]
    fn replacing_a_cached_thumbnail_keeps_the_byte_count_right() {
        let cache = super::CACHE.get_or_init(|| std::sync::Mutex::new(super::Cache::default()));
        {
            let mut cache = cache.lock().unwrap();
            cache.images.clear();
            cache.order.clear();
            cache.failed.clear();
            cache.bytes = 0;
        }
        let key = super::CacheKey {
            path: std::path::PathBuf::from("page.png"),
            modified_ms: 0,
            size: 0,
            decode_size: 128,
        };
        let small = std::sync::Arc::new(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(4, 4));
        let large = std::sync::Arc::new(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(8, 8));

        super::store_in_cache(&key, &small);
        super::store_in_cache(&key, &large);

        assert_eq!(cache.lock().unwrap().bytes, 8 * 8 * 4);
    }
}
