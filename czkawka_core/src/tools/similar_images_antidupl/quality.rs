use image::GrayImage;

const BLOCKINESS_SIZE: usize = 8;
const BLUR_EDGE_CROP: f64 = 0.1;
const BLUR_QUANTILE: f64 = 0.001;
const BLUR_LEVELS_MAX: usize = 16;
const BLUR_SIZE_MIN: u32 = 64;
const BLUR_AREA_MIN: u32 = 256;
const BLUR_RANGE_THRESHOLD: f64 = 64.0;
const BLUR_RANGE_MIN: f64 = 16.0;
const HISTOGRAM_SIZE: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ImageQuality {
    pub blockiness: f32,
    pub blurring: f32,
}

pub fn image_quality(gray: &GrayImage) -> ImageQuality {
    ImageQuality {
        blockiness: blockiness(gray),
        blurring: blurring(gray),
    }
}

/// AntiDupl blockiness: sum the absolute gradient per row and per column, fold the
/// values into eight lanes and compare the two strongest lanes.
pub fn blockiness(gray: &GrayImage) -> f32 {
    let width = gray.width() as usize;
    let height = gray.height() as usize;
    if width <= BLOCKINESS_SIZE || height <= BLOCKINESS_SIZE {
        return 0.0;
    }
    let raw = gray.as_raw();

    let mut row_sums = vec![0u64; height];
    for (y, row) in raw.chunks_exact(width).enumerate().skip(1) {
        let previous = &raw[(y - 1) * width..y * width];
        row_sums[y] = row.iter().zip(previous).map(|(current, previous)| u64::from(current.abs_diff(*previous))).sum();
    }

    let mut col_sums = vec![0u64; width];
    for row in raw.chunks_exact(width).skip(1) {
        for (x, pair) in row.windows(2).enumerate() {
            col_sums[x + 1] += u64::from(pair[1].abs_diff(pair[0]));
        }
    }

    blockiness_sums(&row_sums).min(blockiness_sums(&col_sums)) as f32
}

fn blockiness_sums(sums: &[u64]) -> f64 {
    if sums.len() <= BLOCKINESS_SIZE {
        return 0.0;
    }
    let end = (sums.len() - 1) / BLOCKINESS_SIZE * BLOCKINESS_SIZE;
    let mut blocks = [0u64; BLOCKINESS_SIZE];
    for (index, value) in sums.iter().take(end).enumerate() {
        blocks[index % BLOCKINESS_SIZE] += *value;
    }
    blocks.sort_unstable_by(|left, right| right.cmp(left));
    let denominator = blocks[0] as f64 + blocks[1] as f64;
    if denominator == 0.0 {
        0.0
    } else {
        (blocks[0] as f64 - blocks[1] as f64) / denominator * 100.0
    }
}

/// AntiDupl blurring: the radius where the second-derivative quantile crosses a
/// range-dependent threshold over a 2x2 pyramid.
pub fn blurring(gray: &GrayImage) -> f32 {
    if gray.width() < BLUR_SIZE_MIN || gray.height() < BLUR_SIZE_MIN {
        return 0.0;
    }

    let x0 = (BLUR_EDGE_CROP * f64::from(gray.width())).floor() as u32;
    let y0 = (BLUR_EDGE_CROP * f64::from(gray.height())).floor() as u32;
    let x1 = ((1.0 - BLUR_EDGE_CROP) * f64::from(gray.width())).ceil() as u32;
    let y1 = ((1.0 - BLUR_EDGE_CROP) * f64::from(gray.height())).ceil() as u32;
    let cropped = image::imageops::crop_imm(gray, x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0)).to_image();

    let mut levels = Vec::with_capacity(BLUR_LEVELS_MAX);
    let mut current = cropped;
    let mut scale = 1u32;
    loop {
        let derivative = second_derivative_histogram(&current);
        levels.push(Level {
            scale,
            gray_histogram: gray_histogram(&current),
            quantile: quantile(&derivative, 1.0 - BLUR_QUANTILE),
        });

        let next_width = current.width().div_ceil(2);
        let next_height = current.height().div_ceil(2);
        if levels.len() >= BLUR_LEVELS_MAX || next_width < 3 || next_height < 3 || next_width * next_height < BLUR_AREA_MIN {
            break;
        }
        current = reduce_2x2(&current);
        scale *= 2;
    }

    let range = range_of(&levels);
    let threshold = blur_threshold(range);
    let radius = blur_radius(&levels, range, threshold);
    if range >= BLUR_RANGE_MIN {
        radius as f32
    } else {
        levels.last().map_or(0, |level| level.scale) as f32
    }
}

struct Level {
    scale: u32,
    gray_histogram: [u32; HISTOGRAM_SIZE],
    quantile: f64,
}

fn gray_histogram(gray: &GrayImage) -> [u32; HISTOGRAM_SIZE] {
    let mut histogram = [0u32; HISTOGRAM_SIZE];
    for value in gray.as_raw() {
        histogram[usize::from(*value)] += 1;
    }
    histogram
}

fn second_derivative_histogram(gray: &GrayImage) -> [u32; HISTOGRAM_SIZE] {
    let width = gray.width() as usize;
    let height = gray.height() as usize;
    let raw = gray.as_raw();
    let mut histogram = [0u32; HISTOGRAM_SIZE];
    if width < 3 || height < 3 {
        return histogram;
    }
    for y in 1..height - 1 {
        for x in 1..width - 1 {
            let center = u32::from(raw[y * width + x]);
            let avg_x = (u32::from(raw[y * width + x - 1]) + u32::from(raw[y * width + x + 1])).div_ceil(2);
            let avg_y = (u32::from(raw[(y - 1) * width + x]) + u32::from(raw[(y + 1) * width + x])).div_ceil(2);
            let dx = center.abs_diff(avg_x);
            let dy = center.abs_diff(avg_y);
            histogram[dx.max(dy) as usize] += 1;
        }
    }
    histogram
}

fn quantile(histogram: &[u32; HISTOGRAM_SIZE], threshold: f64) -> f64 {
    let total: u64 = histogram.iter().map(|value| u64::from(*value)).sum();
    if total == 0 {
        return 0.0;
    }
    let bound = if threshold < 0.5 {
        (total as f64 * threshold).ceil() as u64
    } else {
        (total as f64 * threshold).floor() as u64
    };
    let mut sum = 0u64;
    let mut index = 0usize;
    while index < HISTOGRAM_SIZE && sum <= bound {
        sum += u64::from(histogram[index]);
        index += 1;
    }
    index -= 1;
    let last = (sum - u64::from(histogram[index])) as f64 / total as f64;
    let current = sum as f64 / total as f64;
    if (current - last).abs() < f64::EPSILON {
        index as f64
    } else {
        index as f64 + (threshold - last) / (current - last)
    }
}

fn range_of(levels: &[Level]) -> f64 {
    let histogram = levels[levels.len() / 3].gray_histogram;
    let high = quantile(&histogram, 1.0 - BLUR_QUANTILE);
    let low = quantile(&histogram, BLUR_QUANTILE);
    high - low
}

fn blur_threshold(range: f64) -> f64 {
    if range <= 0.0 {
        return 0.0;
    }
    let exponent = if range < BLUR_RANGE_THRESHOLD { -0.125 } else { 0.125 };
    range * (BLUR_RANGE_THRESHOLD / range).powf(exponent) / 6.0
}

fn blur_radius(levels: &[Level], range: f64, threshold: f64) -> f64 {
    let Some(first_minimum) = (0..levels.len().saturating_sub(1)).find(|index| levels[*index].quantile < levels[*index + 1].quantile) else {
        return 0.0;
    };
    let mut transition = None;
    for (index, level) in levels.iter().enumerate().skip(first_minimum) {
        if level.quantile < threshold {
            transition = Some(index);
        }
        if level.quantile > threshold {
            break;
        }
    }

    let radius = if let Some(transition) = transition {
        if transition < levels.len() - 1 {
            let before = levels[transition].quantile;
            let after = levels[transition + 1].quantile;
            if (after - before).abs() < f64::EPSILON {
                0.0
            } else {
                (f64::from(levels[transition].scale) * (after - threshold) + f64::from(levels[transition + 1].scale) * (threshold - before)) / (after - before)
            }
        } else {
            0.0
        }
    } else if levels[first_minimum].quantile < threshold {
        if first_minimum == 0 {
            if levels[0].quantile > 0.0 { threshold / levels[0].quantile } else { 0.0 }
        } else {
            let y0 = levels[first_minimum - 1].quantile;
            let y1 = levels[first_minimum].quantile;
            let y2 = levels[first_minimum + 1].quantile;
            let denominator = y2 + y0 - 2.0 * y1;
            if denominator.abs() < f64::EPSILON {
                0.0
            } else {
                let x = -(y2 - y0) / denominator / 2.0;
                if x > 0.0 {
                    f64::from(levels[first_minimum].scale) * (1.0 - x) + f64::from(levels[first_minimum + 1].scale) * x
                } else {
                    f64::from(levels[first_minimum].scale) * (1.0 + x) - f64::from(levels[first_minimum - 1].scale) * x
                }
            }
        }
    } else if levels[0].quantile > 0.0 {
        threshold / levels[0].quantile
    } else {
        0.0
    };

    if range >= BLUR_RANGE_MIN {
        radius
    } else {
        levels.last().map_or(0.0, |level| f64::from(level.scale))
    }
}

fn reduce_2x2(gray: &GrayImage) -> GrayImage {
    let width = gray.width() / 2;
    let height = gray.height() / 2;
    let mut out = GrayImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let pixel = |dx: u32, dy: u32| u32::from(gray.get_pixel(x * 2 + dx, y * 2 + dy).0[0]);
            let value = (pixel(0, 0) + pixel(1, 0) + pixel(0, 1) + pixel(1, 1) + 2) / 4;
            out.put_pixel(x, y, image::Luma([value as u8]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use image::{GrayImage, Luma};

    use super::{blockiness, blurring, image_quality};

    fn solid(size: u32, value: u8) -> GrayImage {
        GrayImage::from_pixel(size, size, Luma([value]))
    }

    fn checker(size: u32) -> GrayImage {
        GrayImage::from_fn(size, size, |x, y| Luma([if (x + y).is_multiple_of(2) { 0 } else { 255 }]))
    }

    fn blocks(size: u32, block: u32) -> GrayImage {
        GrayImage::from_fn(size, size, |x, y| Luma([if (x / block + y / block).is_multiple_of(2) { 0 } else { 255 }]))
    }

    fn box_blur(gray: &GrayImage) -> GrayImage {
        let width = gray.width();
        let height = gray.height();
        GrayImage::from_fn(width, height, |x, y| {
            let mut sum = 0u32;
            let mut count = 0u32;
            for dy in 0..3 {
                for dx in 0..3 {
                    let sx = (x + dx).saturating_sub(1).min(width - 1);
                    let sy = (y + dy).saturating_sub(1).min(height - 1);
                    sum += u32::from(gray.get_pixel(sx, sy).0[0]);
                    count += 1;
                }
            }
            Luma([(sum / count) as u8])
        })
    }

    #[test]
    fn a_flat_image_has_no_blockiness() {
        let quality = image_quality(&solid(128, 120));
        assert!(quality.blockiness < f32::EPSILON);
        assert!(quality.blurring >= 0.0);
    }

    #[test]
    fn aligned_eight_pixel_blocks_are_detected() {
        assert!(blockiness(&blocks(128, 8)) > 20.0);
        assert!(blockiness(&solid(128, 120)) < f32::EPSILON);
    }

    #[test]
    fn a_blurred_image_has_a_higher_blur_radius() {
        let sharp = blocks(128, 4);
        let blurred = box_blur(&box_blur(&sharp));
        assert!(blurring(&blurred) > blurring(&sharp), "sharp={} blurred={}", blurring(&sharp), blurring(&blurred));
    }

    #[test]
    fn small_images_return_zero_quality() {
        assert_eq!(image_quality(&checker(32)), super::ImageQuality::default());
    }
}
