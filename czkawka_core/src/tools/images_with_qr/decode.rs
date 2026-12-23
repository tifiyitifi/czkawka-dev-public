use std::collections::BTreeSet;
#[cfg(panic = "unwind")]
use std::panic::{self, AssertUnwindSafe};

use image::{DynamicImage, GenericImageView, GrayImage};
use image_hasher::HasherConfig;
use rqrr::PreparedImage;

use crate::common::image::load_image_from_path;
use crate::common::image_bridge::{from_gray, to_dynamic_image};
use crate::flc;
use crate::tools::images_with_qr::archive::{ArchiveMember, read_member};
use crate::tools::images_with_qr::{ImHash, ImagesWithQrEntry};
use crate::tools::similar_images::{GeometricInvariance, SimilarImagesParameters};

const MAXIMUM_IMAGE_FILE_SIZE: u64 = 500 * 1024 * 1024;
const MAXIMUM_IMAGE_FILE_SIZE_MB: u64 = MAXIMUM_IMAGE_FILE_SIZE / 1024 / 1024;
const MAXIMUM_IMAGE_PIXELS: u64 = 2_000_000_000;

/// Decodes one image. A `panic = "abort"` build cannot isolate an rqrr panic; the guard only
/// exists where unwinding is available.
#[cfg(panic = "unwind")]
pub(crate) fn process_entry(entry: ImagesWithQrEntry, params: &SimilarImagesParameters, compute_hashes: bool) -> Result<ImagesWithQrEntry, String> {
    let path = entry_display_path(&entry);
    // rqrr 0.11 panics on degenerate grids; isolate the failure to one image.
    match panic::catch_unwind(AssertUnwindSafe(|| process_entry_inner(entry, params, compute_hashes))) {
        Ok(result) => result,
        Err(_) => Err(flc!("core_qr_decoder_failed", path = path)),
    }
}

#[cfg(not(panic = "unwind"))]
pub(crate) fn process_entry(entry: ImagesWithQrEntry, params: &SimilarImagesParameters, compute_hashes: bool) -> Result<ImagesWithQrEntry, String> {
    process_entry_inner(entry, params, compute_hashes)
}

#[cfg(panic = "unwind")]
pub(crate) fn process_entry_with_bytes(entry: ImagesWithQrEntry, params: &SimilarImagesParameters, compute_hashes: bool, bytes: Vec<u8>) -> Result<ImagesWithQrEntry, String> {
    let path = entry_display_path(&entry);
    match panic::catch_unwind(AssertUnwindSafe(|| process_entry_with_optional_bytes(entry, params, compute_hashes, Some(bytes)))) {
        Ok(result) => result,
        Err(_) => Err(flc!("core_qr_decoder_failed", path = path)),
    }
}

#[cfg(not(panic = "unwind"))]
pub(crate) fn process_entry_with_bytes(entry: ImagesWithQrEntry, params: &SimilarImagesParameters, compute_hashes: bool, bytes: Vec<u8>) -> Result<ImagesWithQrEntry, String> {
    process_entry_with_optional_bytes(entry, params, compute_hashes, Some(bytes))
}

fn entry_display_path(entry: &ImagesWithQrEntry) -> String {
    entry
        .archive
        .as_ref()
        .map_or_else(|| entry.path.to_string_lossy().to_string(), |member| member.name.clone())
}

fn process_entry_inner(entry: ImagesWithQrEntry, params: &SimilarImagesParameters, compute_hashes: bool) -> Result<ImagesWithQrEntry, String> {
    process_entry_with_optional_bytes(entry, params, compute_hashes, None)
}

fn process_entry_with_optional_bytes(
    mut entry: ImagesWithQrEntry,
    params: &SimilarImagesParameters,
    compute_hashes: bool,
    member_bytes: Option<Vec<u8>>,
) -> Result<ImagesWithQrEntry, String> {
    let image = if let Some(member) = entry.archive.clone() {
        let bytes = match member_bytes {
            Some(bytes) => bytes,
            None => read_member(&member)?,
        };
        image_from_member_bytes(&member, &bytes)?
    } else {
        to_dynamic_image(load_image_from_path(&entry.path.to_string_lossy(), None)?.image)
    };

    let (width, height) = image.dimensions();
    entry.width = width;
    entry.height = height;

    let payloads = decode_qr_payloads(&image);
    if payloads.is_empty() {
        return Ok(entry);
    }

    entry.payloads = payloads;
    if compute_hashes {
        entry.hashes = compute_hashes_for_image(&image, params);
    }
    Ok(entry)
}

fn image_from_member_bytes(member: &ArchiveMember, bytes: &[u8]) -> Result<DynamicImage, String> {
    if bytes.len() as u64 > MAXIMUM_IMAGE_FILE_SIZE {
        return Err(flc!("core_image_file_too_large", size = bytes.len(), limit = MAXIMUM_IMAGE_FILE_SIZE_MB));
    }
    // The byte decoder does not apply EXIF orientation. QR detection is rotation tolerant and
    // archive mode never mixes archive members with the EXIF-rotated folder files.
    let image = to_dynamic_image(imagia::decode(bytes).map_err(|error| error.to_string())?);
    if image.width() == 0 || image.height() == 0 {
        return Err(flc!("core_image_zero_dimensions", path = member.name.clone()));
    }
    if u64::from(image.width()) * u64::from(image.height()) > MAXIMUM_IMAGE_PIXELS {
        return Err(flc!("core_image_too_large", width = image.width(), height = image.height(), max = MAXIMUM_IMAGE_PIXELS));
    }
    Ok(image)
}

fn decode_qr_payloads(image: &DynamicImage) -> Vec<String> {
    let gray = image.to_luma8();
    let mut payloads = decode_gray(&gray);

    let mut inverted = gray;
    for pixel in inverted.iter_mut() {
        *pixel = 255 - *pixel;
    }
    payloads.extend(decode_gray(&inverted));

    payloads.into_iter().collect()
}

fn decode_gray(gray: &GrayImage) -> BTreeSet<String> {
    let mut prepared = PreparedImage::prepare(gray.clone());
    prepared
        .detect_grids()
        .into_iter()
        .filter_map(|grid| grid.decode().ok())
        .map(|(_, content)| content)
        .filter(|content| !content.is_empty())
        .collect()
}

fn compute_hashes_for_image(image: &DynamicImage, params: &SimilarImagesParameters) -> Vec<ImHash> {
    let hasher = HasherConfig::new()
        .hash_size(params.hash_size as u32, params.hash_size as u32)
        .hash_alg(params.hash_alg)
        .resize_filter(params.image_filter)
        .to_hasher();

    let mut hashes: BTreeSet<ImHash> = BTreeSet::new();
    let mut push_hash = |img: &DynamicImage| {
        hashes.insert(hasher.hash_image(&from_gray(&img.to_luma8())).as_bytes().to_vec());
    };

    push_hash(image);

    match params.geometric_invariance {
        GeometricInvariance::Off => {}
        GeometricInvariance::MirrorFlip => {
            push_hash(&image.fliph());
            push_hash(&image.flipv());
        }
        GeometricInvariance::MirrorFlipRotate90 => {
            let flipped = image.fliph();
            push_hash(&flipped);
            push_hash(&image.flipv());
            push_hash(&image.rotate90());
            push_hash(&image.rotate180());
            push_hash(&image.rotate270());
            push_hash(&flipped.rotate90());
            push_hash(&flipped.rotate270());
        }
    }

    hashes.into_iter().collect()
}
