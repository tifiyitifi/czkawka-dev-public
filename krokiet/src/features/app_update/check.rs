use std::time::Duration;

use super::http::{GetRequest, HttpError, HttpTransport};
use super::release::{CheckFailure, FailureReason, ReleaseAsset, ReleaseInfo, asset_name_for, latest_release_url, parse_release_json, update_repo};
use super::version::{ForkVersion, compare_fork, current_fork_version, display_version};

const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_RELEASE_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AvailableUpdate {
    pub(crate) release: ReleaseInfo,
    pub(crate) asset: ReleaseAsset,
    pub(crate) checksum_asset: Option<ReleaseAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CheckOutcome {
    NotConfigured,
    NoRelease,
    UpToDate { version: String },
    Ahead { current: String, latest: String },
    Available(AvailableUpdate),
    Failed(CheckFailure),
}

fn failure_from_http(error: HttpError) -> CheckFailure {
    match error {
        HttpError::Timeout => CheckFailure::plain(FailureReason::Timeout),
        HttpError::Network(message) | HttpError::Storage(message) => CheckFailure::new(FailureReason::Network, message),
        HttpError::Cancelled => CheckFailure::new(FailureReason::Network, "cancelled"),
        HttpError::Status(status) => classify_http_status(status),
        HttpError::TooLarge => CheckFailure::new(FailureReason::MalformedRelease, "response body is too large"),
        HttpError::SizeMismatch(received) => CheckFailure::new(FailureReason::MalformedRelease, format!("unexpected response size {received}")),
    }
}

fn classify_http_status(status: u16) -> CheckFailure {
    if matches!(status, 403 | 429) {
        CheckFailure::new(FailureReason::RateLimited, status.to_string())
    } else {
        CheckFailure::new(FailureReason::Http(status), status.to_string())
    }
}

pub(crate) fn classify_release(current: ForkVersion, release: ReleaseInfo) -> CheckOutcome {
    match compare_fork(current, release.fork_version) {
        std::cmp::Ordering::Equal => CheckOutcome::UpToDate { version: release.display_version },
        std::cmp::Ordering::Greater => CheckOutcome::Ahead {
            current: display_version(),
            latest: release.display_version,
        },
        std::cmp::Ordering::Less => {
            let Some(asset) = release.update_asset() else {
                return CheckOutcome::Failed(CheckFailure::new(FailureReason::NoAsset, asset_name_for(&release.display_version)));
            };
            let checksum_asset = release.checksum_asset();
            CheckOutcome::Available(AvailableUpdate { release, asset, checksum_asset })
        }
    }
}

pub(crate) fn check_for_update_with_transport(transport: &dyn HttpTransport, current: Option<ForkVersion>, repo: Option<&str>) -> CheckOutcome {
    let Some(repo) = repo else {
        return CheckOutcome::NotConfigured;
    };
    let Some(current) = current else {
        return CheckOutcome::Failed(CheckFailure::new(FailureReason::MalformedTag, env!("CARGO_PKG_VERSION")));
    };
    let url = latest_release_url(repo);
    let response = match transport.get_text(GetRequest {
        url: &url,
        accept: "application/vnd.github+json",
        max_bytes: MAX_RELEASE_BYTES,
        timeout: CHECK_TIMEOUT,
    }) {
        Ok(response) => response,
        Err(error) => return CheckOutcome::Failed(failure_from_http(error)),
    };
    match response.status {
        404 => return CheckOutcome::NoRelease,
        403 | 429 => return CheckOutcome::Failed(classify_http_status(response.status)),
        200 => {}
        status => return CheckOutcome::Failed(CheckFailure::new(FailureReason::Http(status), status.to_string())),
    }
    let release = match parse_release_json(&response.body, repo) {
        Ok(release) => release,
        Err(failure) => return CheckOutcome::Failed(failure),
    };
    classify_release(current, release)
}

pub(crate) fn check_for_update(transport: &dyn HttpTransport) -> CheckOutcome {
    check_for_update_with_transport(transport, current_fork_version(), update_repo())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::super::http::{HttpText, StreamRequest};
    use super::*;

    struct FakeHttp {
        status: u16,
        body: String,
        error: Option<HttpError>,
    }

    impl FakeHttp {
        fn ok(body: impl Into<String>) -> Self {
            Self {
                status: 200,
                body: body.into(),
                error: None,
            }
        }

        fn status(status: u16) -> Self {
            Self {
                status,
                body: String::new(),
                error: None,
            }
        }

        fn error(error: HttpError) -> Self {
            Self {
                status: 0,
                body: String::new(),
                error: Some(error),
            }
        }
    }

    impl HttpTransport for FakeHttp {
        fn get_text(&self, _request: GetRequest<'_>) -> Result<HttpText, HttpError> {
            if let Some(error) = &self.error {
                return Err(error.clone());
            }
            Ok(HttpText {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn stream_to(&self, _request: StreamRequest<'_>, _sink: &mut dyn std::io::Write, _progress: &mut dyn FnMut(u64, u64), _cancel: &AtomicBool) -> Result<u64, HttpError> {
            Err(HttpError::Network("unused".to_string()))
        }
    }

    fn release_json(tag: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","body":"notes","assets":[{{"name":"czkawka-imgplus-windows-{tag}-portable.zip","browser_download_url":"https://github.com/example/repo/releases/download/{tag}/czkawka-imgplus-windows-{tag}-portable.zip","size":100}},{{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/example/repo/releases/download/{tag}/SHA256SUMS.txt","size":70}}]}}"#
        )
    }

    fn current(minor: u32) -> ForkVersion {
        ForkVersion { major: 12, minor, patch: 0 }
    }

    #[test]
    fn reports_available_update_with_exact_assets() {
        let transport = FakeHttp::ok(release_json("12.2.0-upstream-12.0.2"));
        let outcome = check_for_update_with_transport(&transport, Some(current(1)), Some("example/repo"));
        let CheckOutcome::Available(update) = outcome else {
            panic!("expected available update, got {outcome:?}");
        };
        assert_eq!(update.release.display_version, "12.2.0-upstream-12.0.2");
        assert_eq!(update.asset.size, 100);
        assert!(update.checksum_asset.is_some());
    }

    #[test]
    fn compares_only_the_fork_version() {
        let transport = FakeHttp::ok(release_json("12.1.0-upstream-12.0.2"));
        let outcome = check_for_update_with_transport(&transport, Some(current(1)), Some("example/repo"));
        assert_eq!(
            outcome,
            CheckOutcome::UpToDate {
                version: "12.1.0-upstream-12.0.2".to_string()
            }
        );
        let outcome = check_for_update_with_transport(&transport, Some(current(2)), Some("example/repo"));
        assert!(matches!(outcome, CheckOutcome::Ahead { .. }));
    }

    #[test]
    fn reports_missing_assets_for_a_newer_release() {
        let transport = FakeHttp::ok(r#"{"tag_name":"12.2.0-upstream-12.0.2","assets":[]}"#);
        let outcome = check_for_update_with_transport(&transport, Some(current(1)), Some("example/repo"));
        assert!(matches!(
            outcome,
            CheckOutcome::Failed(CheckFailure {
                reason: FailureReason::NoAsset,
                ..
            })
        ));
    }

    #[test]
    fn distinguishes_missing_release_from_network_failures() {
        let outcome = check_for_update_with_transport(&FakeHttp::status(404), Some(current(1)), Some("example/repo"));
        assert_eq!(outcome, CheckOutcome::NoRelease);

        let outcome = check_for_update_with_transport(&FakeHttp::status(429), Some(current(1)), Some("example/repo"));
        assert!(matches!(
            outcome,
            CheckOutcome::Failed(CheckFailure {
                reason: FailureReason::RateLimited,
                ..
            })
        ));

        let outcome = check_for_update_with_transport(&FakeHttp::error(HttpError::Timeout), Some(current(1)), Some("example/repo"));
        assert!(matches!(
            outcome,
            CheckOutcome::Failed(CheckFailure {
                reason: FailureReason::Timeout,
                ..
            })
        ));
    }

    #[test]
    fn reports_not_configured_without_a_repository() {
        let outcome = check_for_update_with_transport(&FakeHttp::ok(""), Some(current(1)), None);
        assert_eq!(outcome, CheckOutcome::NotConfigured);
    }

    #[test]
    fn rejects_upstream_release_tags() {
        let transport = FakeHttp::ok(r#"{"tag_name":"12.0.3","assets":[]}"#);
        let outcome = check_for_update_with_transport(&transport, Some(current(1)), Some("example/repo"));
        assert!(matches!(
            outcome,
            CheckOutcome::Failed(CheckFailure {
                reason: FailureReason::UpstreamTag,
                ..
            })
        ));
    }
}
