use std::collections::BTreeMap;
use std::path::PathBuf;

use czkawka_core::tools::similar_images_antidupl::{AntiDuplFolderRule, AntiDuplGroupScope, AntiDuplPathGroup, AntiDuplPathRule};

/// Per-path AntiDupl comparison configuration, persisted with the preset.
/// Paths are keyed by the exact string from the included-paths list, so adding, removing
/// or reordering entries in the bottom panel never desynchronizes the assignments.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct AntiDuplPathConfig {
    #[serde(default)]
    pub(crate) groups: Vec<AntiDuplGroupConfig>,
    #[serde(default)]
    pub(crate) assignments: BTreeMap<String, AntiDuplPathAssignment>,
    #[serde(default)]
    pub(crate) next_group_id: u32,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct AntiDuplGroupConfig {
    #[serde(default)]
    pub(crate) id: u32,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) scope: i32,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct AntiDuplPathAssignment {
    #[serde(default)]
    pub(crate) group: Option<u32>,
    #[serde(default)]
    pub(crate) folder_rule: i32,
    #[serde(default = "default_true")]
    pub(crate) recursive: bool,
}

fn default_true() -> bool {
    true
}

impl AntiDuplPathConfig {
    pub(crate) fn redraw_next_id(&mut self) {
        let max_id = self.groups.iter().map(|group| group.id).max().unwrap_or(0);
        self.next_group_id = self.next_group_id.max(max_id.saturating_add(1));
    }

    /// Drops assignments for paths that are no longer included.
    pub(crate) fn prune(&mut self, included_paths: &[String]) {
        self.assignments.retain(|path, _| included_paths.iter().any(|included| included == path));
        let known: Vec<u32> = self.groups.iter().map(|group| group.id).collect();
        for assignment in self.assignments.values_mut() {
            if assignment.group.is_some_and(|group| !known.contains(&group)) {
                assignment.group = None;
            }
        }
    }

    pub(crate) fn to_core(&self) -> (Vec<AntiDuplPathGroup>, Vec<AntiDuplPathRule>) {
        let groups = self
            .groups
            .iter()
            .map(|group| AntiDuplPathGroup {
                id: group.id,
                scope: AntiDuplGroupScope::from_index(group.scope),
            })
            .collect();
        let rules = self
            .assignments
            .iter()
            .map(|(path, assignment)| AntiDuplPathRule {
                path: PathBuf::from(path),
                group: assignment.group,
                folder_rule: AntiDuplFolderRule::from_index(assignment.folder_rule),
                recursive: assignment.recursive,
            })
            .collect();
        (groups, rules)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use czkawka_core::tools::similar_images_antidupl::{AntiDuplFolderRule, AntiDuplGroupScope};

    use super::{AntiDuplGroupConfig, AntiDuplPathAssignment, AntiDuplPathConfig};

    fn assignment(group: Option<u32>, folder_rule: i32) -> AntiDuplPathAssignment {
        AntiDuplPathAssignment {
            group,
            folder_rule,
            recursive: false,
        }
    }

    fn sample() -> AntiDuplPathConfig {
        let mut assignments = BTreeMap::new();
        assignments.insert("/photos".to_string(), assignment(Some(1), AntiDuplFolderRule::SameFolderOnly.index()));
        assignments.insert("/library".to_string(), assignment(None, AntiDuplFolderRule::Any.index()));
        AntiDuplPathConfig {
            groups: vec![AntiDuplGroupConfig {
                id: 1,
                name: "Photos".to_string(),
                scope: AntiDuplGroupScope::IntraOnly.index(),
            }],
            assignments,
            next_group_id: 2,
        }
    }

    #[test]
    fn the_config_survives_a_json_round_trip() {
        let json = serde_json::to_string(&sample()).unwrap();
        let decoded: AntiDuplPathConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, sample());
    }

    #[test]
    fn the_core_conversion_keeps_group_scope_and_folder_rule() {
        let (groups, rules) = sample().to_core();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].scope, AntiDuplGroupScope::IntraOnly);
        let photos = rules.iter().find(|rule| rule.path.to_string_lossy() == "/photos").unwrap();
        assert_eq!(photos.group, Some(1));
        assert_eq!(photos.folder_rule, AntiDuplFolderRule::SameFolderOnly);
        assert!(!photos.recursive);
    }

    #[test]
    fn pruning_drops_missing_paths_and_unknown_groups() {
        let mut config = sample();
        config.assignments.insert("/gone".to_string(), assignment(Some(9), 0));
        config.prune(&["/photos".to_string(), "/gone".to_string()]);
        assert!(config.assignments.contains_key("/gone"));
        assert_eq!(config.assignments["/gone"].group, None, "an unknown group falls back to ungrouped");

        config.prune(&["/photos".to_string()]);
        assert!(!config.assignments.contains_key("/gone"));
        assert!(config.assignments.contains_key("/photos"));
    }
}
