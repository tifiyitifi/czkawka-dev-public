use std::collections::BTreeMap;
use std::path::Path;

use crate::common::normalize_windows_path;
use crate::tools::similar_images_antidupl::{AntiDuplFolderRule, AntiDuplGroupScope, AntiDuplPathGroup, AntiDuplPathRule};

/// A rule with the group scope already resolved and the path normalized for prefix matching.
#[derive(Clone, Debug)]
pub(crate) struct ResolvedPathRule {
    pub(crate) key: String,
    pub(crate) group: Option<u32>,
    pub(crate) group_scope: AntiDuplGroupScope,
    pub(crate) folder_rule: AntiDuplFolderRule,
    pub(crate) recursive: bool,
}

/// The comparison-relevant state of a single scanned file.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct EntryScope {
    pub(crate) folder: u32,
    pub(crate) group: Option<u32>,
    pub(crate) group_scope: AntiDuplGroupScope,
    pub(crate) folder_rule: AntiDuplFolderRule,
}

pub(crate) fn path_key(path: &Path) -> String {
    #[cfg(target_family = "windows")]
    {
        normalize_windows_path(path).to_string_lossy().to_string()
    }
    #[cfg(not(target_family = "windows"))]
    {
        path.to_string_lossy().to_string()
    }
}

/// Drops a trailing separator so `photos\` and `photos` match the same files. A root path
/// keeps its separator, because the bare drive prefix would also match a sibling directory.
fn trim_rule_key(key: &str) -> String {
    let trimmed = key.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() || trimmed.ends_with(':') {
        key.to_string()
    } else {
        trimmed.to_string()
    }
}

fn is_rule_prefix(key: &str, rule: &str) -> bool {
    let Some(rest) = key.strip_prefix(rule) else {
        return false;
    };
    rest.is_empty() || rule.ends_with(['\\', '/']) || rest.starts_with(['\\', '/'])
}

pub(crate) fn build_rules(groups: &[AntiDuplPathGroup], rules: &[AntiDuplPathRule]) -> Vec<ResolvedPathRule> {
    let scopes: BTreeMap<u32, AntiDuplGroupScope> = groups.iter().map(|group| (group.id, group.scope)).collect();
    let mut by_key: BTreeMap<String, ResolvedPathRule> = BTreeMap::new();
    for rule in rules {
        let key = trim_rule_key(&path_key(&rule.path));
        let group_scope = rule.group.and_then(|group| scopes.get(&group).copied()).unwrap_or(AntiDuplGroupScope::Any);
        by_key.insert(
            key.clone(),
            ResolvedPathRule {
                key,
                group: rule.group,
                group_scope,
                folder_rule: rule.folder_rule,
                recursive: rule.recursive,
            },
        );
    }

    let mut rules: Vec<ResolvedPathRule> = by_key.into_values().collect();
    rules.sort_by(|first, second| second.key.len().cmp(&first.key.len()).then_with(|| first.key.cmp(&second.key)));
    rules
}

/// Returns the most specific rule that owns `key`, if any.
pub(crate) fn resolve_rule<'a>(rules: &'a [ResolvedPathRule], key: &str) -> Option<&'a ResolvedPathRule> {
    rules.iter().find(|rule| is_rule_prefix(key, &rule.key))
}

pub(crate) fn entry_scope(rules: &[ResolvedPathRule], key: &str, folder: u32) -> EntryScope {
    match resolve_rule(rules, key) {
        Some(rule) => EntryScope {
            folder,
            group: rule.group,
            group_scope: rule.group_scope,
            folder_rule: rule.folder_rule,
        },
        None => EntryScope { folder, ..EntryScope::default() },
    }
}

pub(crate) fn pair_allowed(first: EntryScope, second: EntryScope) -> bool {
    let same_group = first.group.is_some() && first.group == second.group;
    if same_group {
        if first.group_scope == AntiDuplGroupScope::InterOnly {
            return false;
        }
    } else if first.group_scope == AntiDuplGroupScope::IntraOnly || second.group_scope == AntiDuplGroupScope::IntraOnly {
        return false;
    }

    if first.folder == second.folder {
        first.folder_rule.permits_same_folder() && second.folder_rule.permits_same_folder()
    } else {
        first.folder_rule.permits_different_folder() && second.folder_rule.permits_different_folder()
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{EntryScope, build_rules, is_rule_prefix, pair_allowed, trim_rule_key};
    use crate::tools::similar_images_antidupl::{AntiDuplFolderRule, AntiDuplGroupScope, AntiDuplPathGroup, AntiDuplPathRule};

    fn rule(path: &str, group: Option<u32>, folder_rule: AntiDuplFolderRule) -> AntiDuplPathRule {
        AntiDuplPathRule {
            path: PathBuf::from(path),
            group,
            folder_rule,
            recursive: true,
        }
    }

    fn scope(group: Option<u32>, group_scope: AntiDuplGroupScope, folder: u32, folder_rule: AntiDuplFolderRule) -> EntryScope {
        EntryScope {
            folder,
            group,
            group_scope,
            folder_rule,
        }
    }

    #[test]
    fn a_prefix_must_stop_at_a_separator() {
        assert!(is_rule_prefix("photos/a.jpg", "photos"));
        assert!(is_rule_prefix("photos", "photos"));
        assert!(!is_rule_prefix("photos2/a.jpg", "photos"));
        assert!(is_rule_prefix("a/b/c.jpg", "a/b"));
        assert!(!is_rule_prefix("a/bc/c.jpg", "a/b"));
        assert!(is_rule_prefix("c:\\users\\u\\photos\\a.jpg", "c:\\users\\u\\photos"));
    }

    #[test]
    fn trailing_separators_are_trimmed_but_roots_keep_them() {
        assert_eq!(trim_rule_key("c:\\users\\u\\photos\\"), "c:\\users\\u\\photos");
        assert_eq!(trim_rule_key("c:"), "c:");
        assert_eq!(trim_rule_key("/"), "/");
        assert_eq!(trim_rule_key("/home/user/"), "/home/user");
    }

    #[test]
    fn a_nested_path_uses_its_own_rule() {
        let groups = [
            AntiDuplPathGroup {
                id: 1,
                scope: AntiDuplGroupScope::Any,
            },
            AntiDuplPathGroup {
                id: 2,
                scope: AntiDuplGroupScope::IntraOnly,
            },
        ];
        let rules = [
            rule("/photos", Some(1), AntiDuplFolderRule::Any),
            rule("/photos/private", Some(2), AntiDuplFolderRule::SameFolderOnly),
        ];
        let resolved = build_rules(&groups, &rules);
        let outer = super::resolve_rule(&resolved, &super::path_key(Path::new("/photos/a.jpg"))).expect("outer rule");
        assert_eq!(outer.group, Some(1));
        let inner = super::resolve_rule(&resolved, &super::path_key(Path::new("/photos/private/a.jpg"))).expect("inner rule");
        assert_eq!(inner.group, Some(2));
        assert_eq!(inner.folder_rule, AntiDuplFolderRule::SameFolderOnly);
    }

    #[test]
    fn an_unknown_group_falls_back_to_any_scope() {
        let resolved = build_rules(&[], &[rule("/photos", Some(7), AntiDuplFolderRule::Any)]);
        assert_eq!(resolved[0].group_scope, AntiDuplGroupScope::Any);
    }

    #[test]
    fn an_intra_only_group_never_compares_outside() {
        let first = scope(Some(1), AntiDuplGroupScope::IntraOnly, 1, AntiDuplFolderRule::Any);
        let second = scope(Some(2), AntiDuplGroupScope::Any, 2, AntiDuplFolderRule::Any);
        assert!(!pair_allowed(first, second));

        let inner = scope(Some(1), AntiDuplGroupScope::IntraOnly, 3, AntiDuplFolderRule::Any);
        assert!(pair_allowed(first, inner));
    }

    #[test]
    fn an_inter_only_group_never_compares_inside() {
        let first = scope(Some(1), AntiDuplGroupScope::InterOnly, 1, AntiDuplFolderRule::Any);
        let inner = scope(Some(1), AntiDuplGroupScope::InterOnly, 2, AntiDuplFolderRule::Any);
        let outside = scope(None, AntiDuplGroupScope::Any, 3, AntiDuplFolderRule::Any);
        assert!(!pair_allowed(first, inner));
        assert!(pair_allowed(first, outside));
    }

    #[test]
    fn the_folder_rule_applies_to_both_sides() {
        let same_folder_only = scope(None, AntiDuplGroupScope::Any, 1, AntiDuplFolderRule::SameFolderOnly);
        let other_folder = scope(None, AntiDuplGroupScope::Any, 2, AntiDuplFolderRule::Any);
        assert!(!pair_allowed(same_folder_only, other_folder));

        let no_same_folder = scope(None, AntiDuplGroupScope::Any, 1, AntiDuplFolderRule::NoSameFolder);
        let same_folder = scope(None, AntiDuplGroupScope::Any, 1, AntiDuplFolderRule::Any);
        assert!(!pair_allowed(no_same_folder, same_folder));
        assert!(pair_allowed(no_same_folder, other_folder));
    }

    #[test]
    fn ungrouped_paths_stay_fully_comparable() {
        let first = scope(None, AntiDuplGroupScope::Any, 1, AntiDuplFolderRule::Any);
        let second = scope(None, AntiDuplGroupScope::Any, 2, AntiDuplFolderRule::Any);
        assert!(pair_allowed(first, second));
    }
}
