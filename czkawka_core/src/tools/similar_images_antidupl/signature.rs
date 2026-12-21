use image::imageops::{self, FilterType};
use image::{DynamicImage, GrayImage};
use xxhash_rust::xxh3::xxh3_64;

use crate::tools::similar_images::GeometricInvariance;
use crate::tools::similar_images_antidupl::quality::image_quality;

const INITIAL_SIDE: u32 = 256;
const FAST_SIDE: u16 = 4;

pub struct Signature {
    pub pixels: Vec<u8>,
    pub fast: Vec<u8>,
    pub pixel_hash: u64,
    pub blockiness: f32,
    pub blurring: f32,
}

pub fn build_signature(image: &DynamicImage, side: u16, filter: FilterType) -> Signature {
    assert!(side.is_power_of_two() && side >= 16, "Invalid reduced image size {side}");

    let gray = image.to_luma8();
    let pixel_hash = xxh3_64(gray.as_raw());
    let quality = image_quality(&gray);

    let mut reduced = if gray.width() == INITIAL_SIDE && gray.height() == INITIAL_SIDE {
        gray
    } else {
        imageops::resize(&gray, INITIAL_SIDE, INITIAL_SIDE, filter)
    };

    while reduced.width() > u32::from(side) {
        reduced = reduce_2x2(&reduced);
    }

    let pixels = reduced.into_raw();
    let fast = compute_fast(&pixels, side);

    Signature {
        pixels,
        fast,
        pixel_hash,
        blockiness: quality.blockiness,
        blurring: quality.blurring,
    }
}

fn reduce_2x2(image: &GrayImage) -> GrayImage {
    let width = image.width() / 2;
    let height = image.height() / 2;
    let mut out = GrayImage::new(width, height);

    for y in 0..height {
        for x in 0..width {
            let p = |dx: u32, dy: u32| u32::from(image.get_pixel(x * 2 + dx, y * 2 + dy).0[0]);
            let value = (p(0, 0) + p(1, 0) + p(0, 1) + p(1, 1) + 2) / 4;
            out.put_pixel(x, y, image::Luma([value as u8]));
        }
    }
    out
}

pub fn compute_fast(pixels: &[u8], side: u16) -> Vec<u8> {
    let side_usize = usize::from(side);
    assert_eq!(pixels.len(), side_usize * side_usize, "Invalid pixel buffer size");

    let step = side_usize / usize::from(FAST_SIDE);
    let area = (step * step) as u32;
    let round = area / 2;
    let mut fast = vec![0u8; usize::from(FAST_SIDE) * usize::from(FAST_SIDE)];

    for fast_y in 0..usize::from(FAST_SIDE) {
        for fast_x in 0..usize::from(FAST_SIDE) {
            let mut sum = round;
            for y in fast_y * step..(fast_y + 1) * step {
                let row = y * side_usize;
                for x in fast_x * step..(fast_x + 1) * step {
                    sum += u32::from(pixels[row + x]);
                }
            }
            fast[fast_y * usize::from(FAST_SIDE) + fast_x] = (sum / area) as u8;
        }
    }
    fast
}

pub fn transformed_variants(invariance: GeometricInvariance, pixels: &[u8], side: u16) -> Vec<Vec<u8>> {
    let identity = pixels.to_vec();
    let image = GrayImage::from_raw(u32::from(side), u32::from(side), pixels.to_vec()).expect("Pixel buffer must match the reduced image size");

    match invariance {
        GeometricInvariance::Off => vec![identity],
        GeometricInvariance::MirrorFlip => vec![identity, imageops::flip_horizontal(&image).into_raw(), imageops::flip_vertical(&image).into_raw()],
        GeometricInvariance::MirrorFlipRotate90 => {
            let mirrored = imageops::flip_horizontal(&image);
            vec![
                identity,
                imageops::rotate90(&image).into_raw(),
                imageops::rotate180(&image).into_raw(),
                imageops::rotate270(&image).into_raw(),
                mirrored.clone().into_raw(),
                imageops::rotate90(&mirrored).into_raw(),
                imageops::rotate180(&mirrored).into_raw(),
                imageops::rotate270(&mirrored).into_raw(),
            ]
        }
    }
}

pub fn difference_percent(first: &[u8], second: &[u8], first_hash: u64, second_hash: u64) -> f64 {
    if first.len() != second.len() {
        return 100.0;
    }
    if first_hash != 0 && first_hash == second_hash {
        return 0.0;
    }

    let sum: u64 = first
        .iter()
        .zip(second)
        .map(|(a, b)| {
            let delta = i32::from(*a) - i32::from(*b);
            (delta * delta) as u64
        })
        .sum();

    let max = 255.0_f64 * 255.0 * first.len() as f64;
    let percent = (sum as f64 / max).sqrt() * 100.0;
    if sum == 0 {
        if first_hash == 0 || second_hash == 0 { 0.0 } else { 0.0001 }
    } else {
        percent.max(0.0001)
    }
}

pub fn fast_distance_sq(first: &[u8], second: &[u8]) -> u32 {
    first
        .iter()
        .zip(second)
        .map(|(a, b)| {
            let delta = i32::from(*a) - i32::from(*b);
            (delta * delta) as u32
        })
        .sum()
}

pub fn fast_radius(max_difference_percent: f64) -> u32 {
    let threshold_per_pixel = (max_difference_percent / 100.0 * 255.0).powi(2);
    let fast_threshold = f64::from(FAST_SIDE) * f64::from(FAST_SIDE) * threshold_per_pixel;
    fast_threshold.sqrt().floor() as u32
}

#[cfg(test)]
mod tests {
    use image::{DynamicImage, GrayImage, Luma};

    use super::{build_signature, compute_fast, difference_percent, fast_distance_sq};

    fn solid(value: u8) -> DynamicImage {
        DynamicImage::ImageLuma8(GrayImage::from_pixel(64, 64, Luma([value])))
    }

    #[test]
    fn identical_images_have_zero_difference() {
        let first = build_signature(&solid(120), 32, image::imageops::FilterType::Triangle);
        let second = build_signature(&solid(120), 32, image::imageops::FilterType::Triangle);
        assert_eq!(first.pixel_hash, second.pixel_hash);
        assert!(difference_percent(&first.pixels, &second.pixels, first.pixel_hash, second.pixel_hash).abs() < f64::EPSILON);
        assert_eq!(first.fast, second.fast);
        assert_eq!(fast_distance_sq(&first.fast, &second.fast), 0);
    }

    #[test]
    fn different_images_have_positive_difference() {
        let first = build_signature(&solid(10), 32, image::imageops::FilterType::Triangle);
        let second = build_signature(&solid(240), 32, image::imageops::FilterType::Triangle);
        assert!(difference_percent(&first.pixels, &second.pixels, first.pixel_hash, second.pixel_hash) > 50.0);
    }

    #[test]
    fn fast_blocks_are_computed() {
        let pixels = vec![255u8; 32 * 32];
        let fast = compute_fast(&pixels, 32);
        assert_eq!(fast, vec![255u8; 16]);
    }
}
