use std::cmp::Ordering;

/// The upstream release this fork is based on, kept next to the fork's own Cargo version.
pub(crate) fn upstream_version() -> &'static str {
    include_str!("../../../../upstream-version.txt").trim()
}

/// The version shown, tagged and packaged: `<fork>-upstream-<upstream base>`.
pub(crate) fn display_version() -> String {
    format!("{}-upstream-{}", env!("CARGO_PKG_VERSION"), upstream_version())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ForkVersion {
    pub(crate) major: u32,
    pub(crate) minor: u32,
    pub(crate) patch: u32,
}

impl std::fmt::Display for ForkVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

pub(crate) fn parse_fork_version(raw: &str) -> Option<ForkVersion> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    let parts: Vec<&str> = text.split('.').collect();
    if parts.len() != 3 || parts.iter().any(|part| part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit())) {
        return None;
    }
    Some(ForkVersion {
        major: parts[0].parse().ok()?,
        minor: parts[1].parse().ok()?,
        patch: parts[2].parse().ok()?,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TagParse {
    Our {
        fork: ForkVersion,
        upstream: ForkVersion,
        display: String,
    },
    /// A plain `X.Y.Z` tag such as an upstream release, never one of our updates.
    UpstreamOnly,
    Malformed,
}

pub(crate) fn parse_release_tag(raw: &str) -> TagParse {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix(['v', 'V']).unwrap_or(trimmed);
    if stripped.is_empty() {
        return TagParse::Malformed;
    }
    let Some((fork_part, upstream_part)) = stripped.split_once("-upstream-") else {
        return if parse_fork_version(stripped).is_some() {
            TagParse::UpstreamOnly
        } else {
            TagParse::Malformed
        };
    };
    let (Some(fork), Some(upstream)) = (parse_fork_version(fork_part), parse_fork_version(upstream_part)) else {
        return TagParse::Malformed;
    };
    TagParse::Our {
        fork,
        upstream,
        display: format!("{fork}-upstream-{upstream}"),
    }
}

pub(crate) fn current_fork_version() -> Option<ForkVersion> {
    parse_fork_version(env!("CARGO_PKG_VERSION"))
}

pub(crate) fn pending_fork_version(text: &str) -> Option<ForkVersion> {
    let trimmed = text.trim();
    let stripped = trimmed.strip_prefix(['v', 'V']).unwrap_or(trimmed);
    let fork_part = stripped.split_once("-upstream-").map_or(stripped, |(fork, _)| fork);
    parse_fork_version(fork_part)
}

pub(crate) fn compare_fork(left: ForkVersion, right: ForkVersion) -> Ordering {
    left.cmp(&right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_three_part_fork_versions() {
        assert_eq!(parse_fork_version("12.0.2"), Some(ForkVersion { major: 12, minor: 0, patch: 2 }));
        assert_eq!(parse_fork_version("v12.1.0"), Some(ForkVersion { major: 12, minor: 1, patch: 0 }));
        assert_eq!(parse_fork_version("12.0"), None);
        assert_eq!(parse_fork_version("nightly"), None);
        assert_eq!(parse_fork_version("12.0.2.local"), None);
    }

    #[test]
    fn parses_our_release_tags_and_rejects_upstream_tags() {
        assert_eq!(
            parse_release_tag("12.1.0-upstream-12.0.2"),
            TagParse::Our {
                fork: ForkVersion { major: 12, minor: 1, patch: 0 },
                upstream: ForkVersion { major: 12, minor: 0, patch: 2 },
                display: "12.1.0-upstream-12.0.2".to_string(),
            }
        );
        assert_eq!(
            parse_release_tag("v12.1.0-upstream-12.0.2"),
            TagParse::Our {
                fork: ForkVersion { major: 12, minor: 1, patch: 0 },
                upstream: ForkVersion { major: 12, minor: 0, patch: 2 },
                display: "12.1.0-upstream-12.0.2".to_string(),
            }
        );
        assert_eq!(parse_release_tag("12.0.3"), TagParse::UpstreamOnly);
        assert_eq!(parse_release_tag("nightly"), TagParse::Malformed);
        assert_eq!(parse_release_tag("12.1.0-upstream-12.0"), TagParse::Malformed);
    }

    #[test]
    fn compares_fork_versions_only() {
        let left = parse_fork_version("12.1.0").expect("valid test version");
        let right = parse_fork_version("12.0.2").expect("valid test version");
        assert_eq!(compare_fork(left, right), Ordering::Greater);
        assert_eq!(pending_fork_version("12.1.0-upstream-12.0.2"), Some(left));
        assert_eq!(pending_fork_version("12.0.2"), Some(right));
    }

    #[test]
    fn display_version_appends_the_upstream_marker() {
        assert_eq!(display_version(), format!("{}-upstream-{}", env!("CARGO_PKG_VERSION"), upstream_version()));
        assert!(parse_fork_version(upstream_version()).is_some());
    }
}
