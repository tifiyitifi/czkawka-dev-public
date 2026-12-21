use std::collections::BTreeMap;

/// Parses `SHA256SUMS.txt` in `sha256sum` output form.
pub(crate) fn parse_sha256sums(text: &str) -> BTreeMap<String, String> {
    let mut sums = BTreeMap::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(digest) = parts.next() else { continue };
        let Some(first_name) = parts.next() else { continue };
        let digest = digest.to_ascii_lowercase();
        if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            continue;
        }
        let mut name = first_name.trim_start_matches('*').to_string();
        for extra in parts {
            name.push(' ');
            name.push_str(extra);
        }
        let name = name.trim_start_matches("./").to_string();
        if !name.is_empty() {
            sums.insert(name, digest);
        }
    }
    sums
}

pub(crate) fn checksum_for(text: &str, asset_name: &str) -> Option<String> {
    let sums = parse_sha256sums(text);
    sums.iter().find(|(name, _)| name.eq_ignore_ascii_case(asset_name)).map(|(_, digest)| digest.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_sha256sum_formats_and_ignores_comments() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let other = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
        let text = format!("# checksums\n{digest}  czkawka-imgplus-windows-12.1.0-upstream-12.0.2-portable.zip\n{other} *other.zip\r\n");
        assert_eq!(checksum_for(&text, "czkawka-imgplus-windows-12.1.0-upstream-12.0.2-portable.zip"), Some(digest.to_string()));
        assert_eq!(checksum_for(&text, "OTHER.ZIP"), Some(other.to_string()));
        assert_eq!(checksum_for(&text, "missing.zip"), None);
    }

    #[test]
    fn rejects_malformed_lines() {
        let text = "not-a-digest  package.zip\n./\n";
        assert!(parse_sha256sums(text).is_empty());
    }

    #[test]
    fn accepts_leading_dot_slash_and_star_prefix() {
        let digest = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let text = format!("{digest}  ./package.zip\n{digest} *star.zip\n");
        assert_eq!(checksum_for(&text, "package.zip"), Some(digest.to_string()));
        assert_eq!(checksum_for(&text, "star.zip"), Some(digest.to_string()));
    }
}
