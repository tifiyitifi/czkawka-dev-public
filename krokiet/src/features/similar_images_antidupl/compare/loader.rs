use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::Instant;

use czkawka_core::common::consts::DEFAULT_THREAD_SIZE;
use czkawka_core::common::image::{ImgResizeOptions, load_image_from_path};
use log::{debug, error, warn};
use slint::{ComponentHandle, Weak};

use crate::{AntiDuplState, GuiState, MainWindow};

/// More than this would allocate several hundred MiB per image without a visible gain.
const MAX_COMPARE_PIXELS: u64 = 80_000_000;
const LOAD_WIDTH: u32 = 1200;
const LOAD_HEIGHT: u32 = 900;

#[derive(Clone, Debug)]
struct PairRequest {
    generation: u64,
    left_idx: i32,
    right_idx: i32,
    left_path: String,
    right_path: String,
}

struct LoadedPixels {
    data: Vec<u8>,
    width: u32,
    height: u32,
}

impl LoadedPixels {
    fn into_image(self) -> slint::Image {
        if self.width == 0 || self.height == 0 {
            return slint::Image::default();
        }
        let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&self.data, self.width, self.height);
        slint::Image::from_rgba8(buffer)
    }
}

thread_local! {
    static LOADER: RefCell<Option<Sender<PairRequest>>> = const { RefCell::new(None) };
    static GENERATION: RefCell<Arc<AtomicU64>> = RefCell::new(Arc::new(AtomicU64::new(0)));
}

fn generation() -> Arc<AtomicU64> {
    GENERATION.with(|slot| slot.borrow().clone())
}

fn sender(app: &MainWindow) -> Sender<PairRequest> {
    if let Some(sender) = LOADER.with(|slot| slot.borrow().clone()) {
        return sender;
    }
    let (sender, receiver) = channel();
    let weak = app.as_weak();
    let generation = generation();
    thread::Builder::new()
        .name("antidupl-compare-loader".to_string())
        .stack_size(DEFAULT_THREAD_SIZE)
        .spawn(move || worker(receiver, weak, generation))
        .expect("Cannot start the AntiDupl compare image loader");
    LOADER.with(|slot| *slot.borrow_mut() = Some(sender.clone()));
    sender
}

pub(crate) fn request_pair(app: &MainWindow, left_idx: i32, right_idx: i32, left_path: String, right_path: String) {
    let generation = generation().fetch_add(1, Ordering::SeqCst) + 1;
    app.global::<AntiDuplState>().set_pair_loading(true);
    app.global::<AntiDuplState>().set_compare_left_error("".into());
    app.global::<AntiDuplState>().set_compare_right_error("".into());
    let request = PairRequest {
        generation,
        left_idx,
        right_idx,
        left_path,
        right_path,
    };
    if let Err(error) = sender(app).send(request) {
        error!("Cannot queue the AntiDupl compare image load: {error}");
        app.global::<AntiDuplState>().set_pair_loading(false);
        LOADER.with(|slot| *slot.borrow_mut() = None);
    }
}

pub(crate) fn cancel(app: &MainWindow) {
    generation().fetch_add(1, Ordering::SeqCst);
    app.global::<AntiDuplState>().set_pair_loading(false);
    app.global::<AntiDuplState>().set_compare_left_error("".into());
    app.global::<AntiDuplState>().set_compare_right_error("".into());
}

#[expect(clippy::needless_pass_by_value, reason = "the worker owns the channel, the window handle and the shared generation")]
fn worker(receiver: std::sync::mpsc::Receiver<PairRequest>, weak: Weak<MainWindow>, generation: Arc<AtomicU64>) {
    while let Ok(mut request) = receiver.recv() {
        while let Ok(newer) = receiver.try_recv() {
            request = newer;
        }
        if generation.load(Ordering::Relaxed) != request.generation {
            continue;
        }

        let started = Instant::now();
        let left = load_pixels(&request.left_path);
        if generation.load(Ordering::Relaxed) != request.generation {
            continue;
        }
        let right = load_pixels(&request.right_path);
        if generation.load(Ordering::Relaxed) != request.generation {
            continue;
        }
        debug!(
            "AntiDupl compare loader: left={} right={} elapsed={:?}",
            request.left_idx,
            request.right_idx,
            started.elapsed()
        );

        let callback_generation = Arc::clone(&generation);
        if let Err(error) = weak.upgrade_in_event_loop(move |app| {
            if callback_generation.load(Ordering::Relaxed) != request.generation {
                return;
            }
            let gui = app.global::<GuiState>();
            if gui.get_compare_left_idx() != request.left_idx || gui.get_compare_right_idx() != request.right_idx {
                return;
            }
            app.global::<AntiDuplState>()
                .set_compare_left_error(left.as_ref().err().cloned().unwrap_or_default().into());
            app.global::<AntiDuplState>()
                .set_compare_right_error(right.as_ref().err().cloned().unwrap_or_default().into());
            gui.set_compare_left_image(left.map_or_else(|_| slint::Image::default(), LoadedPixels::into_image));
            gui.set_compare_right_image(right.map_or_else(|_| slint::Image::default(), LoadedPixels::into_image));
            app.global::<AntiDuplState>().set_pair_loading(false);
        }) {
            debug!("AntiDupl compare loader stopped before updating the window: {error}");
        }
    }
}

fn load_pixels(path: &str) -> Result<LoadedPixels, String> {
    if let Some((width, height)) = image_dimensions(path) {
        let pixels = u64::from(width) * u64::from(height);
        if pixels > MAX_COMPARE_PIXELS {
            warn!("AntiDupl compare image \"{path}\" is {width}x{height}, more than the {MAX_COMPARE_PIXELS} pixel limit");
            return Err(crate::flk!("antidupl_compare_image_too_large", width = width, height = height, max = MAX_COMPARE_PIXELS));
        }
    }

    let options = Some(ImgResizeOptions {
        max_width: LOAD_WIDTH,
        max_height: LOAD_HEIGHT,
    });
    match load_image_from_path(path, options) {
        Ok(result) => {
            let (width, height) = (result.image.width(), result.image.height());
            Ok(LoadedPixels {
                width,
                height,
                data: result.image.into_rgba8(),
            })
        }
        Err(error) => {
            error!("Failed to load the AntiDupl compare image \"{path}\": {error}");
            Err(error)
        }
    }
}

fn image_dimensions(path: &str) -> Option<(u32, u32)> {
    let reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    reader.into_dimensions().ok()
}

#[cfg(test)]
mod tests {
    use super::load_pixels;

    #[test]
    fn a_missing_image_reports_an_error_instead_of_an_empty_pane() {
        let Err(error) = load_pixels("this/file/does/not/exist.png") else {
            panic!("a missing image must not load");
        };
        assert!(!error.is_empty());
    }

    #[test]
    fn a_small_image_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("small.png");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255])).save(&path).unwrap();

        let pixels = load_pixels(path.to_str().unwrap()).unwrap();
        assert_eq!((pixels.width, pixels.height), (4, 4));
        assert_eq!(pixels.data.len(), 4 * 4 * 4);
    }
}
