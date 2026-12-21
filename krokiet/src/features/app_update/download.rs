use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::checksum::checksum_for;
use super::http::{GetRequest, HttpError, HttpTransport, StreamRequest};
use super::release::ReleaseAsset;

const CHECKSUM_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const MAX_CHECKSUM_BYTES: usize = 1024 * 1024;
const MAX_DOWNLOAD_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const PROGRESS_CHUNK_SIZE: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DownloadError {
    Cancelled,
    Timeout,
    Network(String),
    Http(u16),
    TooLarge,
    Storage(String),
    SizeMismatch,
    ChecksumMismatch,
    MissingChecksum,
    InvalidName,
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => write!(f, "download cancelled"),
            Self::Timeout => write!(f, "download timed out"),
            Self::Network(message) => write!(f, "network error: {message}"),
            Self::Http(status) => write!(f, "HTTP {status}"),
            Self::TooLarge => write!(f, "package is too large"),
            Self::Storage(message) => write!(f, "storage error: {message}"),
            Self::SizeMismatch => write!(f, "size does not match the release"),
            Self::ChecksumMismatch => write!(f, "checksum does not match the release"),
            Self::MissingChecksum => write!(f, "no published checksum for the package"),
            Self::InvalidName => write!(f, "invalid package file name"),
        }
    }
}

pub(crate) fn is_safe_asset_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\\') && !name.contains(':') && !name.chars().any(char::is_control)
}

fn map_http_error(error: HttpError) -> DownloadError {
    match error {
        HttpError::Timeout => DownloadError::Timeout,
        HttpError::Network(message) => DownloadError::Network(message),
        HttpError::Cancelled => DownloadError::Cancelled,
        HttpError::Status(status) => DownloadError::Http(status),
        HttpError::TooLarge => DownloadError::TooLarge,
        HttpError::SizeMismatch(_) => DownloadError::SizeMismatch,
        HttpError::Storage(message) => DownloadError::Storage(message),
    }
}

struct HashingWriter<W: Write> {
    inner: W,
    hasher: Sha256,
    bytes: u64,
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.hasher.update(&buf[..written]);
        self.bytes += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub(crate) fn fetch_expected_checksum(transport: &dyn HttpTransport, checksum_asset: &ReleaseAsset, package_name: &str) -> Result<String, DownloadError> {
    let response = transport
        .get_text(GetRequest {
            url: &checksum_asset.url,
            accept: "text/plain",
            max_bytes: MAX_CHECKSUM_BYTES,
            timeout: CHECKSUM_TIMEOUT,
        })
        .map_err(map_http_error)?;
    if response.status != 200 {
        return Err(DownloadError::Http(response.status));
    }
    checksum_for(&response.body, package_name).ok_or(DownloadError::MissingChecksum)
}

pub(crate) fn download_update(
    transport: &dyn HttpTransport,
    asset: &ReleaseAsset,
    expected_sha256: &str,
    target_dir: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<PathBuf, DownloadError> {
    if !is_safe_asset_file_name(&asset.name) {
        return Err(DownloadError::InvalidName);
    }
    if asset.size > MAX_DOWNLOAD_BYTES {
        return Err(DownloadError::TooLarge);
    }
    if expected_sha256.len() != 64 || !expected_sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(DownloadError::MissingChecksum);
    }
    fs::create_dir_all(target_dir).map_err(|error| DownloadError::Storage(error.to_string()))?;
    let final_path = target_dir.join(&asset.name);
    let part_path = target_dir.join(format!("{}.part", asset.name));
    let _ = fs::remove_file(&part_path);

    let result = (|| -> Result<PathBuf, DownloadError> {
        let file = File::create(&part_path).map_err(|error| DownloadError::Storage(error.to_string()))?;
        let mut writer = HashingWriter {
            inner: file,
            hasher: Sha256::new(),
            bytes: 0,
        };
        let received = transport
            .stream_to(
                StreamRequest {
                    url: &asset.url,
                    accept: "application/octet-stream",
                    timeout: DOWNLOAD_TIMEOUT,
                    expected_size: asset.size,
                },
                &mut writer,
                &mut |received, total| {
                    let total = if total == 0 { asset.size } else { total };
                    on_progress(received, total);
                },
                cancel,
            )
            .map_err(map_http_error)?;
        writer.flush().map_err(|error| DownloadError::Storage(error.to_string()))?;
        let written = writer.bytes;
        let HashingWriter { inner, hasher, .. } = writer;
        drop(inner);
        let digest = hex_encode(&hasher.finalize());

        if cancel.load(Ordering::Relaxed) {
            return Err(DownloadError::Cancelled);
        }
        if written == 0 || written != received || (asset.size > 0 && written != asset.size) {
            return Err(DownloadError::SizeMismatch);
        }
        if written > MAX_DOWNLOAD_BYTES {
            return Err(DownloadError::TooLarge);
        }
        if digest != expected_sha256.to_ascii_lowercase() {
            return Err(DownloadError::ChecksumMismatch);
        }
        if final_path.exists() {
            fs::remove_file(&final_path).map_err(|error| DownloadError::Storage(error.to_string()))?;
        }
        fs::rename(&part_path, &final_path).map_err(|error| DownloadError::Storage(error.to_string()))?;
        Ok(final_path)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&part_path);
    }
    result
}

pub(crate) fn file_sha256(path: &Path) -> Result<String, DownloadError> {
    let mut file = File::open(path).map_err(|error| DownloadError::Storage(error.to_string()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; PROGRESS_CHUNK_SIZE];
    loop {
        let count = file.read(&mut buffer).map_err(|error| DownloadError::Storage(error.to_string()))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(hex_encode(&hasher.finalize()))
}

/// Rechecks a package that was verified at download time and is about to be handed to the helper.
pub(crate) fn verify_existing_package(path: &Path, expected_size: u64, expected_sha256: &str) -> Result<(), DownloadError> {
    let metadata = fs::metadata(path).map_err(|error| DownloadError::Storage(error.to_string()))?;
    if !metadata.is_file() {
        return Err(DownloadError::Storage("package is not a file".to_string()));
    }
    if expected_size > 0 && metadata.len() != expected_size {
        return Err(DownloadError::SizeMismatch);
    }
    let digest = file_sha256(path)?;
    if digest != expected_sha256.to_ascii_lowercase() {
        return Err(DownloadError::ChecksumMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKAGE: &str = "czkawka-imgplus-windows-12.1.0-upstream-12.0.2-portable.zip";

    struct FakeStream {
        data: Vec<u8>,
        cancel_after: Option<usize>,
        status: u16,
    }

    impl HttpTransport for FakeStream {
        fn get_text(&self, _request: GetRequest<'_>) -> Result<super::super::http::HttpText, HttpError> {
            Err(HttpError::Network("unused".to_string()))
        }

        fn stream_to(&self, request: StreamRequest<'_>, sink: &mut dyn Write, progress: &mut dyn FnMut(u64, u64), cancel: &AtomicBool) -> Result<u64, HttpError> {
            if self.status != 200 {
                return Err(HttpError::Status(self.status));
            }
            let mut sent = 0_u64;
            for chunk in self.data.chunks(7) {
                if cancel.load(Ordering::Relaxed) || self.cancel_after.is_some_and(|limit| sent as usize >= limit) {
                    return Err(HttpError::Cancelled);
                }
                sent += chunk.len() as u64;
                if request.expected_size > 0 && sent > request.expected_size {
                    return Err(HttpError::SizeMismatch(sent));
                }
                sink.write_all(chunk).map_err(|error| HttpError::Storage(error.to_string()))?;
                progress(sent, request.expected_size);
            }
            Ok(sent)
        }
    }

    fn sha256_hex(data: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(data);
        hex_encode(&hasher.finalize())
    }

    fn asset(size: u64) -> ReleaseAsset {
        ReleaseAsset {
            name: PACKAGE.to_string(),
            url: "https://github.com/example/repo/releases/download/tag/file.zip".to_string(),
            size,
        }
    }

    #[test]
    fn downloads_a_verified_package_and_publishes_it_atomically() {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = b"PK\x03\x04 verified package bytes".to_vec();
        let transport = FakeStream {
            data: data.clone(),
            cancel_after: None,
            status: 200,
        };
        let mut progress_calls = 0;
        let path = download_update(&transport, &asset(data.len() as u64), &sha256_hex(&data), dir.path(), &AtomicBool::new(false), |_, _| {
            progress_calls += 1;
        })
        .expect("download succeeds");
        assert_eq!(fs::read(&path).expect("read package"), data);
        assert!(!dir.path().join(format!("{PACKAGE}.part")).exists());
        assert!(progress_calls > 0);
        verify_existing_package(&path, data.len() as u64, &sha256_hex(&data)).expect("verified");
    }

    #[test]
    fn rejects_wrong_size_and_removes_the_partial_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = b"short".to_vec();
        let transport = FakeStream {
            data: data.clone(),
            cancel_after: None,
            status: 200,
        };
        let result = download_update(&transport, &asset(99), &sha256_hex(&data), dir.path(), &AtomicBool::new(false), |_, _| {});
        assert_eq!(result, Err(DownloadError::SizeMismatch));
        assert!(!dir.path().join(format!("{PACKAGE}.part")).exists());
        assert!(!dir.path().join(PACKAGE).exists());
    }

    #[test]
    fn rejects_wrong_checksum_and_removes_the_partial_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = b"PK\x03\x04 tampered".to_vec();
        let transport = FakeStream {
            data: data.clone(),
            cancel_after: None,
            status: 200,
        };
        let result = download_update(&transport, &asset(data.len() as u64), &"0".repeat(64), dir.path(), &AtomicBool::new(false), |_, _| {});
        assert_eq!(result, Err(DownloadError::ChecksumMismatch));
        assert!(!dir.path().join(format!("{PACKAGE}.part")).exists());
        assert!(!dir.path().join(PACKAGE).exists());
    }

    #[test]
    fn cancellation_leaves_no_package_behind() {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = vec![b'x'; 100];
        let transport = FakeStream {
            data: data.clone(),
            cancel_after: Some(10),
            status: 200,
        };
        let result = download_update(&transport, &asset(data.len() as u64), &sha256_hex(&data), dir.path(), &AtomicBool::new(false), |_, _| {});
        assert_eq!(result, Err(DownloadError::Cancelled));
        assert!(!dir.path().join(format!("{PACKAGE}.part")).exists());
        assert!(!dir.path().join(PACKAGE).exists());
    }

    #[test]
    fn rejects_unsafe_or_oversized_asset_names() {
        assert!(is_safe_asset_file_name(PACKAGE));
        assert!(!is_safe_asset_file_name("../package.zip"));
        assert!(!is_safe_asset_file_name("dir/package.zip"));
        assert!(!is_safe_asset_file_name(".."));
    }

    #[test]
    fn verifies_an_existing_package_and_detects_changes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(PACKAGE);
        fs::write(&path, b"abc").expect("write");
        verify_existing_package(&path, 3, &sha256_hex(b"abc")).expect("matches");
        assert_eq!(verify_existing_package(&path, 4, &sha256_hex(b"abc")), Err(DownloadError::SizeMismatch));
        assert_eq!(verify_existing_package(&path, 3, &"0".repeat(64)), Err(DownloadError::ChecksumMismatch));
    }
}
