// fork: image-bridge
//!
//! Upstream decodes with `imagia`, while the fork's QR and AntiDupl slices still
//! work on `image` pixel types. These conversions are the only place where the
//! two meet, so a later migration can delete this module as a whole.

use image::{DynamicImage, GrayImage, RgbaImage};

/// Converts a decoded `imagia` image into the `image` types the fork slices use.
pub fn to_dynamic_image(source: imagia::Image) -> DynamicImage {
    let (width, height) = (source.width(), source.height());
    let rgba = source.into_rgba8();
    // into_rgba8 always returns exactly width * height * 4 bytes.
    let buffer = RgbaImage::from_raw(width, height, rgba).expect("imagia RGBA8 buffer must match its dimensions");
    DynamicImage::ImageRgba8(buffer)
}

/// Wraps an 8-bit grayscale buffer for crates that hash `imagia` images.
pub fn from_gray(gray: &GrayImage) -> imagia::Image {
    imagia::Image::from_u8(gray.width(), gray.height(), imagia::ColorType::Gray, gray.as_raw().clone()).expect("a grayscale buffer always matches its dimensions")
}

/// Maps the `image` resize filter onto the one the hasher accepts.
pub fn to_hasher_filter(filter: image::imageops::FilterType) -> image_hasher::FilterType {
    match filter {
        image::imageops::FilterType::Nearest => image_hasher::FilterType::Nearest,
        image::imageops::FilterType::Triangle => image_hasher::FilterType::Triangle,
        image::imageops::FilterType::CatmullRom => image_hasher::FilterType::CatmullRom,
        image::imageops::FilterType::Gaussian => image_hasher::FilterType::Gaussian,
        image::imageops::FilterType::Lanczos3 => image_hasher::FilterType::Lanczos3,
    }
}
