use humansize::{BINARY, format_size};
use slint::ComponentHandle;

use super::download::DownloadError;
use super::release::{CheckFailure, FailureReason};
use crate::{MainWindow, UpdateTexts, flk};

const MAX_NOTES_CHARS: usize = 4000;

pub(crate) fn truncate_notes(notes: &str) -> String {
    let trimmed = notes.trim();
    let mut out: String = trimmed.chars().take(MAX_NOTES_CHARS).collect();
    if trimmed.chars().count() > MAX_NOTES_CHARS {
        out.push_str("\n...");
    }
    out
}

pub(crate) fn failure_text(failure: &CheckFailure) -> String {
    match failure.reason {
        FailureReason::Network => flk!("app_update_status_network"),
        FailureReason::Timeout => flk!("app_update_status_timeout"),
        FailureReason::RateLimited => flk!("app_update_status_rate_limited"),
        FailureReason::Http(status) => flk!("app_update_status_http", status = status),
        FailureReason::MalformedRelease => flk!("app_update_status_malformed_release"),
        FailureReason::MalformedTag => {
            let tag = failure.detail.clone().unwrap_or_default();
            flk!("app_update_status_malformed_tag", tag = tag)
        }
        FailureReason::UpstreamTag => {
            let tag = failure.detail.clone().unwrap_or_default();
            flk!("app_update_status_upstream_tag", tag = tag)
        }
        FailureReason::NoAsset => {
            let asset = failure.detail.clone().unwrap_or_default();
            flk!("app_update_status_no_asset", asset = asset)
        }
    }
}

pub(crate) fn download_error_text(error: &DownloadError) -> String {
    match error {
        DownloadError::Cancelled => flk!("app_update_status_cancelled"),
        DownloadError::Timeout => flk!("app_update_status_download_timeout"),
        DownloadError::Network(_) => flk!("app_update_status_download_network"),
        DownloadError::Http(status) => flk!("app_update_status_download_http", status = status),
        DownloadError::TooLarge | DownloadError::SizeMismatch => flk!("app_update_status_download_size"),
        DownloadError::Storage(_) => flk!("app_update_status_download_storage"),
        DownloadError::ChecksumMismatch => flk!("app_update_status_download_checksum"),
        DownloadError::MissingChecksum => flk!("app_update_status_download_missing_checksum"),
        DownloadError::InvalidName => flk!("app_update_status_download_invalid_name"),
    }
}

pub(crate) fn progress_text(received: u64, total: u64) -> String {
    let total = if total == 0 { received } else { total };
    flk!("app_update_status_progress", received = format_size(received, BINARY), total = format_size(total, BINARY))
}

pub(crate) fn refresh_texts(app: &MainWindow) {
    let texts = app.global::<UpdateTexts>();
    texts.set_check_button_text(flk!("app_update_check_button").into());
    texts.set_title_text(flk!("app_update_title").into());
    texts.set_current_version_text(flk!("app_update_current_version").into());
    texts.set_open_release_page_text(flk!("app_update_open_release_page").into());
    texts.set_download_button_text(flk!("app_update_download_button").into());
    texts.set_install_confirm_text(flk!("app_update_install_confirm").into());
    texts.set_install_now_text(flk!("app_update_install_now").into());
    texts.set_later_text(flk!("app_update_later").into());
    texts.set_close_text(flk!("app_update_close").into());
    texts.set_dismiss_report_text(flk!("app_update_dismiss_report").into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_long_release_notes() {
        let long = "a".repeat(MAX_NOTES_CHARS + 10);
        let truncated = truncate_notes(&long);
        assert!(truncated.ends_with("\n..."));
        assert_eq!(truncated.chars().count(), MAX_NOTES_CHARS + 4);
        assert_eq!(truncate_notes("  short  "), "short");
    }
}
