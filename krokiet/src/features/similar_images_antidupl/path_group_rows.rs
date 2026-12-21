use slint::SharedString;

use crate::features::similar_images_antidupl::path_config::{AntiDuplGroupConfig, AntiDuplPathAssignment, AntiDuplPathConfig};
use crate::features::similar_images_antidupl::path_groups::{GroupData, PathData};
use crate::{AntiDuplPathRow, flk};

pub(crate) fn ungrouped_name() -> SharedString {
    flk!("antidupl_path_groups_ungrouped").into()
}

pub(crate) fn default_group_name(number: usize) -> String {
    format!("{} {number}", flk!("antidupl_path_group_default_name_prefix"))
}

pub(crate) fn rows_to_model(rows: &[AntiDuplPathRow]) -> (Vec<GroupData>, Vec<Vec<PathData>>) {
    let mut groups: Vec<GroupData> = Vec::new();
    let mut paths: Vec<Vec<PathData>> = Vec::new();
    for row in rows {
        if row.kind == 0 {
            groups.push(GroupData {
                id: row.id,
                name: row.name.to_string(),
                scope: row.scope,
            });
            paths.push(Vec::new());
        } else if let Some(current) = paths.last_mut() {
            current.push(PathData {
                path: row.path.to_string(),
                same_folder_only: row.same_folder_only,
                no_same_folder: row.no_same_folder,
                recursive: row.recursive,
            });
        }
    }

    if let Some(index) = groups.iter().position(|group| group.id == -1) {
        let group = groups.remove(index);
        let group_paths = paths.remove(index);
        groups.push(group);
        paths.push(group_paths);
    } else {
        groups.push(GroupData {
            id: -1,
            name: String::new(),
            scope: 0,
        });
        paths.push(Vec::new());
    }

    (groups, paths)
}

pub(crate) fn model_to_rows(groups: &[GroupData], paths: &[Vec<PathData>]) -> Vec<AntiDuplPathRow> {
    let mut rows = Vec::new();
    for (group, group_paths) in groups.iter().zip(paths.iter()) {
        rows.push(AntiDuplPathRow {
            kind: 0,
            id: group.id,
            name: if group.id == -1 { ungrouped_name() } else { group.name.clone().into() },
            scope: group.scope,
            path: SharedString::default(),
            same_folder_only: false,
            no_same_folder: false,
            recursive: false,
            selected: false,
        });
        for path in group_paths {
            rows.push(AntiDuplPathRow {
                kind: 1,
                id: -1,
                name: SharedString::default(),
                scope: 0,
                path: path.path.clone().into(),
                same_folder_only: path.same_folder_only,
                no_same_folder: path.no_same_folder,
                recursive: path.recursive,
                selected: false,
            });
        }
    }
    rows
}

pub(crate) fn next_group_id(groups: &[GroupData]) -> i32 {
    groups.iter().map(|group| group.id).filter(|id| *id >= 0).max().unwrap_or(0) + 1
}

pub(crate) fn rows_from_config(config: &AntiDuplPathConfig, included: &[String], default_recursive: bool) -> Vec<AntiDuplPathRow> {
    let mut groups: Vec<GroupData> = config
        .groups
        .iter()
        .map(|group| GroupData {
            id: i32::try_from(group.id).unwrap_or(-1),
            name: group.name.clone(),
            scope: group.scope,
        })
        .collect();
    groups.push(GroupData {
        id: -1,
        name: String::new(),
        scope: 0,
    });

    let mut paths: Vec<Vec<PathData>> = vec![Vec::new(); groups.len()];
    for path in included {
        let assignment = config.assignments.get(path);
        let target = assignment
            .and_then(|assignment| assignment.group)
            .and_then(|group| groups.iter().position(|candidate| candidate.id == i32::try_from(group).unwrap_or(-1)))
            .unwrap_or_else(|| groups.len() - 1);
        paths[target].push(PathData {
            path: path.clone(),
            same_folder_only: assignment.is_some_and(|assignment| assignment.folder_rule == 1),
            no_same_folder: assignment.is_some_and(|assignment| assignment.folder_rule == 2),
            recursive: assignment.map_or(default_recursive, |assignment| assignment.recursive),
        });
    }

    model_to_rows(&groups, &paths)
}

pub(crate) fn config_from_rows(rows: &[AntiDuplPathRow]) -> AntiDuplPathConfig {
    let (groups, paths) = rows_to_model(rows);
    let mut config = AntiDuplPathConfig::default();
    for (index, group) in groups.iter().enumerate() {
        if group.id >= 0 {
            config.groups.push(AntiDuplGroupConfig {
                id: u32::try_from(group.id).unwrap_or(0),
                name: group.name.clone(),
                scope: group.scope,
            });
        }
        for path in &paths[index] {
            config.assignments.insert(
                path.path.clone(),
                AntiDuplPathAssignment {
                    group: (group.id >= 0).then(|| u32::try_from(group.id).unwrap_or(0)),
                    folder_rule: if path.no_same_folder { 2 } else { i32::from(path.same_folder_only) },
                    recursive: path.recursive,
                },
            );
        }
    }
    config.redraw_next_id();
    config
}

#[cfg(test)]
mod tests {
    use czkawka_core::tools::similar_images_antidupl::AntiDuplGroupScope;

    use super::{GroupData, PathData, config_from_rows, model_to_rows, rows_from_config, rows_to_model};
    use crate::features::similar_images_antidupl::path_config::{AntiDuplGroupConfig, AntiDuplPathAssignment, AntiDuplPathConfig};

    fn group(id: i32) -> GroupData {
        GroupData {
            id,
            name: format!("Group {id}"),
            scope: 0,
        }
    }

    fn path(name: &str) -> PathData {
        PathData {
            path: name.to_string(),
            same_folder_only: false,
            no_same_folder: false,
            recursive: true,
        }
    }

    #[test]
    fn rows_keep_paths_under_their_group() {
        let groups = [group(1), group(-1)];
        let paths = [vec![path("/a")], vec![path("/b")]];
        let rows = model_to_rows(&groups, &paths);
        let config = config_from_rows(&rows);
        assert_eq!(config.assignments["/a"].group, Some(1));
        assert_eq!(config.assignments["/b"].group, None);
    }

    #[test]
    fn a_missing_ungrouped_group_is_added_at_the_end() {
        let groups = [group(1)];
        let paths = [vec![path("/a")]];
        let rows = model_to_rows(&groups, &paths);
        let (rebuilt_groups, _) = rows_to_model(&rows);
        assert_eq!(rebuilt_groups.last().unwrap().id, -1);
    }

    #[test]
    fn the_default_config_has_only_the_ungrouped_group() {
        let config = AntiDuplPathConfig::default();
        assert!(config.groups.is_empty());
    }

    #[test]
    fn a_saved_config_builds_rows_with_rules_and_defaults() {
        let mut config = AntiDuplPathConfig::default();
        config.groups.push(AntiDuplGroupConfig {
            id: 4,
            name: "A".to_string(),
            scope: AntiDuplGroupScope::IntraOnly.index(),
        });
        config.assignments.insert(
            "/a".to_string(),
            AntiDuplPathAssignment {
                group: Some(4),
                folder_rule: 1,
                recursive: false,
            },
        );

        let rows = rows_from_config(&config, &["/a".to_string(), "/b".to_string()], true);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].kind, 0);
        assert_eq!(rows[0].id, 4);
        assert_eq!(rows[1].kind, 1);
        assert!(rows[1].same_folder_only);
        assert!(!rows[1].recursive);
        assert_eq!(rows[2].id, -1, "the ungrouped group is always last");
        assert!(rows[3].recursive, "a path without an assignment inherits the global recursion");
    }

    #[test]
    fn the_editor_round_trips_folder_rules_and_recursion() {
        let groups = [group(1), group(-1)];
        let mut first = path("/a");
        first.same_folder_only = true;
        first.recursive = false;
        let mut second = path("/b");
        second.no_same_folder = true;
        let paths = [vec![first], vec![second]];
        let rows = model_to_rows(&groups, &paths);

        let config = config_from_rows(&rows);
        assert_eq!(config.assignments["/a"].folder_rule, 1);
        assert!(!config.assignments["/a"].recursive);
        assert_eq!(config.assignments["/b"].folder_rule, 2);
        assert!(config.assignments["/b"].recursive);
    }
}
