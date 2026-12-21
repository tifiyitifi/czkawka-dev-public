use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::version::display_version;

pub(crate) struct GetRequest<'a> {
    pub(crate) url: &'a str,
    pub(crate) accept: &'a str,
    pub(crate) max_bytes: usize,
    pub(crate) timeout: Duration,
}

pub(crate) struct HttpText {
    pub(crate) status: u16,
    pub(crate) body: String,
}

pub(crate) struct StreamRequest<'a> {
    pub(crate) url: &'a str,
    pub(crate) accept: &'a str,
    pub(crate) timeout: Duration,
    pub(crate) expected_size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HttpError {
    Timeout,
    Network(String),
    Cancelled,
    Status(u16),
    TooLarge,
    SizeMismatch(u64),
    Storage(String),
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout => write!(f, "request timed out"),
            Self::Network(message) => write!(f, "network error: {message}"),
            Self::Cancelled => write!(f, "transfer cancelled"),
            Self::Status(status) => write!(f, "HTTP {status}"),
            Self::TooLarge => write!(f, "response body is too large"),
            Self::SizeMismatch(received) => write!(f, "unexpected byte count {received}"),
            Self::Storage(message) => write!(f, "write failed: {message}"),
        }
    }
}

pub(crate) trait HttpTransport: Send + Sync {
    fn get_text(&self, request: GetRequest<'_>) -> Result<HttpText, HttpError>;
    fn stream_to(&self, request: StreamRequest<'_>, sink: &mut dyn Write, progress: &mut dyn FnMut(u64, u64), cancel: &AtomicBool) -> Result<u64, HttpError>;
}

pub(crate) struct UreqTransport;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(5);

fn build_agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .https_only(true)
        .max_redirects(5)
        .timeout_connect(Some(CONNECT_TIMEOUT.min(timeout)))
        .timeout_recv_response(Some(RESPONSE_TIMEOUT.min(timeout)))
        .timeout_per_read(Some(READ_TIMEOUT.min(timeout)))
        .timeout_global(Some(timeout))
        .build()
        .into()
}

fn user_agent() -> String {
    format!("Czkawka-ImgPlus/{}", display_version())
}

fn map_io_error(error: &std::io::Error) -> HttpError {
    let kind = error.kind();
    let text = error.to_string();
    if kind == std::io::ErrorKind::TimedOut || kind == std::io::ErrorKind::WouldBlock || text.to_ascii_lowercase().contains("timed out") {
        HttpError::Timeout
    } else {
        HttpError::Network(text)
    }
}

fn map_ureq_error(error: ureq::Error) -> HttpError {
    match error {
        ureq::Error::Timeout(_) => HttpError::Timeout,
        ureq::Error::StatusCode(status) => HttpError::Status(status),
        ureq::Error::Io(error) => map_io_error(&error),
        ureq::Error::HostNotFound => HttpError::Network("host not found".to_string()),
        other => HttpError::Network(other.to_string()),
    }
}

impl HttpTransport for UreqTransport {
    fn get_text(&self, request: GetRequest<'_>) -> Result<HttpText, HttpError> {
        let agent = build_agent(request.timeout);
        let response = agent
            .get(request.url)
            .header("Accept", request.accept)
            .header("User-Agent", &user_agent())
            .header("X-GitHub-Api-Version", "2022-11-28")
            .call()
            .map_err(map_ureq_error)?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Ok(HttpText { status, body: String::new() });
        }
        let body = response.into_body();
        let mut reader = body.into_reader();
        let mut bytes = Vec::new();
        let mut buffer = [0_u8; 16 * 1024];
        loop {
            let count = reader.read(&mut buffer).map_err(|error| map_io_error(&error))?;
            if count == 0 {
                break;
            }
            if bytes.len().saturating_add(count) > request.max_bytes {
                return Err(HttpError::TooLarge);
            }
            bytes.extend_from_slice(&buffer[..count]);
        }
        Ok(HttpText {
            status,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        })
    }

    fn stream_to(&self, request: StreamRequest<'_>, sink: &mut dyn Write, progress: &mut dyn FnMut(u64, u64), cancel: &AtomicBool) -> Result<u64, HttpError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(HttpError::Cancelled);
        }
        let agent = build_agent(request.timeout);
        let response = agent
            .get(request.url)
            .header("Accept", request.accept)
            .header("User-Agent", &user_agent())
            .call()
            .map_err(map_ureq_error)?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(HttpError::Status(status));
        }
        let body = response.into_body();
        let mut reader = body.into_reader();
        let mut buffer = vec![0_u8; 64 * 1024];
        let mut received = 0_u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(HttpError::Cancelled);
            }
            let count = match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => count,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(map_io_error(&error)),
            };
            received = received.saturating_add(count as u64);
            if request.expected_size > 0 && received > request.expected_size {
                return Err(HttpError::SizeMismatch(received));
            }
            sink.write_all(&buffer[..count]).map_err(|error| HttpError::Storage(error.to_string()))?;
            progress(received, request.expected_size);
        }
        Ok(received)
    }
}
