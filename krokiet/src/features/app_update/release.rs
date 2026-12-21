use serde_json::Value;

use super::version::{ForkVersion, TagParse, parse_release_tag};

pub(crate) const CHECKSUM_ASSET_NAME: &str = "SHA256SUMS.txt";
pub(crate) const WINDOWS_ASSET_PREFIX: &str = "czkawka-imgplus-windows-";
pub(crate) const WINDOWS_ASSET_SUFFIX: &str = "-portable.zip";

/// Compile-time update repository (`owner/repo`). Unset in development builds.
pub(crate) fn update_repo() -> Option<&'static str> {
    let raw = option_env!("CZKAWKA_UPDATE_REPO")?.trim();
    is_valid_repo_slug(raw).then_some(raw)
}

pub(crate) fn is_valid_repo_slug(slug: &str) -> bool {
    let Some((owner, repo)) = slug.split_once('/') else {
        return false;
    };
    if owner.is_empty() || repo.is_empty() || repo.contains('/') {
        return false;
    }
    let valid = |part: &str| part.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    valid(owner) && valid(repo)
}

pub(crate) fn latest_release_url(repo: &str) -> String {
    format!("https://api.github.com/repos/{repo}/releases/latest")
}

pub(crate) fn release_page_url(repo: &str, tag: &str) -> String {
    format!("https://github.com/{repo}/releases/tag/{tag}")
}

pub(crate) fn repository_releases_url(repo: &str) -> String {
    format!("https://github.com/{repo}/releases")
}

pub(crate) fn asset_name_for(display_version: &str) -> String {
    format!("{WINDOWS_ASSET_PREFIX}{display_version}{WINDOWS_ASSET_SUFFIX}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FailureReason {
    Network,
    Timeout,
    RateLimited,
    Http(u16),
    MalformedRelease,
    MalformedTag,
    UpstreamTag,
    NoAsset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckFailure {
    pub(crate) reason: FailureReason,
    pub(crate) detail: Option<String>,
}

impl CheckFailure {
    pub(crate) fn new(reason: FailureReason, detail: impl Into<String>) -> Self {
        Self {
            reason,
            detail: Some(detail.into()),
        }
    }

    pub(crate) fn plain(reason: FailureReason) -> Self {
        Self { reason, detail: None }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReleaseAsset {
    pub(crate) name: String,
    pub(crate) url: String,
    pub(crate) size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReleaseInfo {
    pub(crate) fork_version: ForkVersion,
    pub(crate) display_version: String,
    pub(crate) page_url: String,
    pub(crate) notes: String,
    pub(crate) assets: Vec<ReleaseAsset>,
}

impl ReleaseInfo {
    pub(crate) fn update_asset(&self) -> Option<ReleaseAsset> {
        let expected = asset_name_for(&self.display_version);
        self.assets.iter().find(|asset| asset.name == expected).cloned()
    }

    pub(crate) fn checksum_asset(&self) -> Option<ReleaseAsset> {
        self.assets.iter().find(|asset| asset.name == CHECKSUM_ASSET_NAME).cloned()
    }
}

fn trusted_url(repo: &str, url: &str, prefix: &str) -> bool {
    let expected = format!("https://github.com/{repo}/{prefix}");
    url.starts_with(&expected)
}

pub(crate) fn parse_release_json(body: &str, repo: &str) -> Result<ReleaseInfo, CheckFailure> {
    let value: Value = serde_json::from_str(body).map_err(|error| CheckFailure::new(FailureReason::MalformedRelease, error.to_string()))?;
    let Some(object) = value.as_object() else {
        return Err(CheckFailure::plain(FailureReason::MalformedRelease));
    };
    let Some(tag) = object.get("tag_name").and_then(Value::as_str).map(str::trim).filter(|tag| !tag.is_empty()) else {
        return Err(CheckFailure::plain(FailureReason::MalformedRelease));
    };
    let tag = tag.to_string();

    let (fork_version, display_version) = match parse_release_tag(&tag) {
        TagParse::Our { fork, display, .. } => (fork, display),
        TagParse::UpstreamOnly => return Err(CheckFailure::new(FailureReason::UpstreamTag, tag)),
        TagParse::Malformed => return Err(CheckFailure::new(FailureReason::MalformedTag, tag)),
    };

    let page_url = object
        .get("html_url")
        .and_then(Value::as_str)
        .filter(|url| trusted_url(repo, url, "releases/"))
        .map_or_else(|| release_page_url(repo, &tag), str::to_string);

    let notes = object.get("body").and_then(Value::as_str).unwrap_or_default().to_string();

    let mut assets = Vec::new();
    if let Some(raw_assets) = object.get("assets").and_then(Value::as_array) {
        for raw in raw_assets {
            let Some(entry) = raw.as_object() else { continue };
            let Some(name) = entry.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()) else {
                continue;
            };
            let Some(url) = entry.get("browser_download_url").and_then(Value::as_str) else {
                continue;
            };
            if !trusted_url(repo, url, "releases/download/") {
                continue;
            }
            let size = entry.get("size").and_then(Value::as_u64).unwrap_or(0);
            assets.push(ReleaseAsset {
                name: name.to_string(),
                url: url.to_string(),
                size,
            });
        }
    }

    Ok(ReleaseInfo {
        fork_version,
        display_version,
        page_url,
        notes,
        assets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(tag: &str, assets: &str) -> String {
        format!(r#"{{"tag_name":"{tag}","html_url":"https://github.com/example/repo/releases/tag/{tag}","body":"Notes","assets":[{assets}]}}"#)
    }

    fn valid_asset_json() -> String {
        r#"{"name":"czkawka-imgplus-windows-12.1.0-upstream-12.0.2-portable.zip","browser_download_url":"https://github.com/example/repo/releases/download/12.1.0-upstream-12.0.2/czkawka-imgplus-windows-12.1.0-upstream-12.0.2-portable.zip","size":1234},{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/example/repo/releases/download/12.1.0-upstream-12.0.2/SHA256SUMS.txt","size":80}"#.to_string()
    }

    #[test]
    fn parses_our_release_and_exact_assets() {
        let body = payload("12.1.0-upstream-12.0.2", &valid_asset_json());
        let release = parse_release_json(&body, "example/repo").expect("valid release");
        assert_eq!(release.fork_version, ForkVersion { major: 12, minor: 1, patch: 0 });
        assert_eq!(release.display_version, "12.1.0-upstream-12.0.2");
        assert_eq!(release.notes, "Notes");
        let asset = release.update_asset().expect("zip asset");
        assert_eq!(asset.size, 1234);
        assert!(release.checksum_asset().is_some());
    }

    #[test]
    fn rejects_upstream_only_and_malformed_tags() {
        assert_eq!(parse_release_json(&payload("12.0.3", ""), "example/repo").unwrap_err().reason, FailureReason::UpstreamTag);
        assert_eq!(parse_release_json(&payload("nightly", ""), "example/repo").unwrap_err().reason, FailureReason::MalformedTag);
        assert_eq!(parse_release_json("not json", "example/repo").unwrap_err().reason, FailureReason::MalformedRelease);
        assert_eq!(parse_release_json(r#"{"assets":[]}"#, "example/repo").unwrap_err().reason, FailureReason::MalformedRelease);
    }

    #[test]
    fn ignores_untrusted_asset_urls_and_falls_back_to_release_page() {
        let body = r#"{"tag_name":"12.1.0-upstream-12.0.2","html_url":"https://evil.test/x","assets":[{"name":"czkawka-imgplus-windows-12.1.0-upstream-12.0.2-portable.zip","browser_download_url":"https://evil.test/file.zip","size":10}]}"#;
        let release = parse_release_json(body, "example/repo").expect("valid release");
        assert_eq!(release.page_url, "https://github.com/example/repo/releases/tag/12.1.0-upstream-12.0.2");
        assert!(release.assets.is_empty());
        assert!(release.update_asset().is_none());
    }

    #[test]
    fn selects_no_asset_when_only_a_different_version_is_published() {
        let body = payload(
            "12.1.0-upstream-12.0.2",
            r#"{"name":"czkawka-imgplus-windows-12.0.9-upstream-12.0.1-portable.zip","browser_download_url":"https://github.com/example/repo/releases/download/x/file.zip","size":1}"#,
        );
        let release = parse_release_json(&body, "example/repo").expect("valid release");
        assert!(release.update_asset().is_none());
    }

    #[test]
    fn validates_repo_slugs() {
        assert!(is_valid_repo_slug("example/repo"));
        assert!(!is_valid_repo_slug("example"));
        assert!(!is_valid_repo_slug("example/a/b"));
        assert!(!is_valid_repo_slug("example/"));
    }
}
