use crate::AntiDuplPathRow;

/// Row height shared with `path_groups.slint`; the marquee uses it to map pixels to rows.
pub(crate) const PATH_ROW_HEIGHT_PX: f32 = 34.0;

pub(crate) fn selected_count(rows: &[AntiDuplPathRow]) -> usize {
    rows.iter().filter(|row| row.kind == 1 && row.selected).count()
}

pub(crate) fn selected_paths(rows: &[AntiDuplPathRow]) -> Vec<String> {
    rows.iter().filter(|row| row.kind == 1 && row.selected).map(|row| row.path.to_string()).collect()
}

pub(crate) fn clear(rows: &mut [AntiDuplPathRow]) {
    for row in rows.iter_mut().filter(|row| row.kind == 1) {
        row.selected = false;
    }
}

pub(crate) fn select_all(rows: &mut [AntiDuplPathRow]) {
    for row in rows.iter_mut().filter(|row| row.kind == 1) {
        row.selected = true;
    }
}

pub(crate) fn restore(rows: &mut [AntiDuplPathRow], paths: &[String]) {
    for row in rows.iter_mut().filter(|row| row.kind == 1) {
        row.selected = paths.iter().any(|path| path == row.path.as_str());
    }
}

pub(crate) fn group_path_indices(rows: &[AntiDuplPathRow], header: usize) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .skip(header.saturating_add(1))
        .take_while(|(_, row)| row.kind == 1)
        .map(|(index, _)| index)
        .collect()
}

pub(crate) fn header_of_row(rows: &[AntiDuplPathRow], index: usize) -> usize {
    if rows.is_empty() {
        return 0;
    }
    rows[..=index.min(rows.len().saturating_sub(1))].iter().rposition(|row| row.kind == 0).unwrap_or(0)
}

fn anchor_index(rows: &[AntiDuplPathRow], anchor: &Option<String>) -> Option<usize> {
    anchor.as_ref().and_then(|path| rows.iter().position(|row| row.kind == 1 && row.path == path.as_str()))
}

fn set_selection(rows: &mut [AntiDuplPathRow], indices: &[usize]) {
    for (index, row) in rows.iter_mut().enumerate() {
        if row.kind == 1 {
            row.selected = indices.contains(&index);
        }
    }
}

fn toggle(rows: &mut [AntiDuplPathRow], indices: &[usize]) {
    for (index, row) in rows.iter_mut().enumerate() {
        if row.kind == 1 && indices.contains(&index) {
            row.selected = !row.selected;
        }
    }
}

fn select_range(rows: &mut [AntiDuplPathRow], start: usize, end: usize, additive: bool) {
    let (first, last) = if start <= end { (start, end) } else { (end, start) };
    if !additive {
        clear(rows);
    }
    for (index, row) in rows.iter_mut().enumerate() {
        if row.kind == 1 && (first..=last).contains(&index) {
            row.selected = true;
        }
    }
}

pub(crate) fn select_group(rows: &mut [AntiDuplPathRow], header: usize, additive: bool) {
    let targets = group_path_indices(rows, header);
    if additive {
        toggle(rows, &targets);
    } else {
        set_selection(rows, &targets);
    }
}

pub(crate) fn click(rows: &mut [AntiDuplPathRow], anchor: &mut Option<String>, index: usize, control: bool, shift: bool) {
    if index >= rows.len() {
        return;
    }
    if rows[index].kind == 0 {
        let targets = group_path_indices(rows, index);
        if shift {
            let start = anchor_index(rows, anchor).unwrap_or_else(|| targets.first().copied().unwrap_or(index));
            let end = targets.last().copied().unwrap_or(start);
            select_range(rows, start, end, control);
        } else if control {
            toggle(rows, &targets);
        } else {
            set_selection(rows, &targets);
        }
        *anchor = targets.first().map(|i| rows[*i].path.to_string()).or_else(|| anchor.clone());
        return;
    }

    if shift {
        let start = anchor_index(rows, anchor).unwrap_or(index);
        select_range(rows, start, index, control);
    } else if control {
        toggle(rows, &[index]);
    } else {
        set_selection(rows, &[index]);
    }
    *anchor = Some(rows[index].path.to_string());
}

pub(crate) fn range_end(start: usize, delta_y: f32) -> usize {
    let steps = (delta_y / PATH_ROW_HEIGHT_PX).round() as i32;
    (start as i32 + steps).max(0) as usize
}

pub(crate) fn marquee(rows: &mut [AntiDuplPathRow], anchor: &mut Option<String>, start: usize, end: usize, additive: bool) {
    let last = rows.len().saturating_sub(1);
    select_range(rows, start.min(last), end.min(last), additive);
    *anchor = rows
        .iter()
        .find(|row| row.kind == 1 && row.selected)
        .map(|row| row.path.to_string())
        .or_else(|| anchor.clone());
}

pub(crate) fn set_folder_rule(rows: &mut [AntiDuplPathRow], rule: i32) {
    for row in rows.iter_mut().filter(|row| row.kind == 1 && row.selected) {
        row.same_folder_only = rule == 1;
        row.no_same_folder = rule == 2;
    }
}

pub(crate) fn set_recursion(rows: &mut [AntiDuplPathRow], recursive: bool) {
    for row in rows.iter_mut().filter(|row| row.kind == 1 && row.selected) {
        row.recursive = recursive;
    }
}

pub(crate) fn folder_state(rows: &[AntiDuplPathRow]) -> i32 {
    let selected: Vec<_> = rows.iter().filter(|row| row.kind == 1 && row.selected).collect();
    if selected.is_empty() {
        return 0;
    }
    let same = selected.iter().all(|row| row.same_folder_only && !row.no_same_folder);
    let other = selected.iter().all(|row| row.no_same_folder && !row.same_folder_only);
    let none = selected.iter().all(|row| !row.same_folder_only && !row.no_same_folder);
    if same {
        1
    } else if other {
        2
    } else if none {
        0
    } else {
        -1
    }
}

pub(crate) fn recursion_state(rows: &[AntiDuplPathRow]) -> i32 {
    let selected: Vec<_> = rows.iter().filter(|row| row.kind == 1 && row.selected).collect();
    if selected.is_empty() {
        return 0;
    }
    if selected.iter().all(|row| row.recursive) {
        1
    } else if selected.iter().all(|row| !row.recursive) {
        0
    } else {
        -1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(id: i32) -> AntiDuplPathRow {
        AntiDuplPathRow {
            kind: 0,
            id,
            name: "Group".into(),
            scope: 0,
            path: "".into(),
            same_folder_only: false,
            no_same_folder: false,
            recursive: false,
            selected: false,
        }
    }

    fn path(name: &str) -> AntiDuplPathRow {
        AntiDuplPathRow {
            kind: 1,
            id: -1,
            name: "".into(),
            scope: 0,
            path: name.into(),
            same_folder_only: false,
            no_same_folder: false,
            recursive: true,
            selected: false,
        }
    }

    #[test]
    fn a_plain_click_replaces_the_selection() {
        let mut rows = vec![header(1), path("/a"), path("/b")];
        let mut anchor = Some("/b".to_string());
        click(&mut rows, &mut anchor, 1, false, false);

        assert!(rows[1].selected);
        assert!(!rows[2].selected);
        assert_eq!(anchor.as_deref(), Some("/a"));
    }

    #[test]
    fn a_control_click_toggles_one_path() {
        let mut rows = vec![header(1), path("/a"), path("/b")];
        rows[1].selected = true;
        let mut anchor = Some("/a".to_string());
        click(&mut rows, &mut anchor, 2, true, false);

        assert!(rows[1].selected);
        assert!(rows[2].selected);
        assert_eq!(anchor.as_deref(), Some("/b"));

        click(&mut rows, &mut anchor, 1, true, false);
        assert!(!rows[1].selected);
    }

    #[test]
    fn a_shift_click_selects_a_range_and_skips_headers() {
        let mut rows = vec![header(1), path("/a"), header(2), path("/b"), path("/c")];
        let mut anchor = Some("/a".to_string());
        click(&mut rows, &mut anchor, 4, false, true);

        assert!(rows[1].selected);
        assert!(rows[3].selected);
        assert!(rows[4].selected);
        assert!(rows.iter().filter(|row| row.kind == 0).all(|row| !row.selected));
    }

    #[test]
    fn a_control_shift_click_adds_a_range() {
        let mut rows = vec![path("/a"), path("/b"), path("/c"), path("/d")];
        let mut anchor = Some("/a".to_string());
        rows[0].selected = true;
        click(&mut rows, &mut anchor, 2, true, true);

        assert!(rows[0].selected);
        assert!(rows[1].selected);
        assert!(rows[2].selected);
        assert!(!rows[3].selected);
    }

    #[test]
    fn clicking_a_group_header_selects_its_paths() {
        let mut rows = vec![header(1), path("/a"), path("/b"), header(-1), path("/c")];
        let mut anchor = None;
        click(&mut rows, &mut anchor, 0, false, false);

        assert!(rows[1].selected);
        assert!(rows[2].selected);
        assert!(!rows[4].selected);
        assert_eq!(anchor.as_deref(), Some("/a"));
    }

    #[test]
    fn a_marquee_selects_the_rows_between_its_ends() {
        let mut rows = vec![header(1), path("/a"), path("/b"), header(-1), path("/c")];
        let mut anchor = None;
        marquee(&mut rows, &mut anchor, 1, 4, false);

        assert!(rows[1].selected);
        assert!(rows[2].selected);
        assert!(rows[4].selected);
        assert_eq!(anchor.as_deref(), Some("/a"));
    }

    #[test]
    fn an_additive_marquee_keeps_the_previous_selection() {
        let mut rows = vec![path("/a"), path("/b"), path("/c"), path("/d")];
        let mut anchor = None;
        rows[0].selected = true;
        marquee(&mut rows, &mut anchor, 2, 3, true);

        assert!(rows[0].selected);
        assert!(!rows[1].selected);
        assert!(rows[2].selected);
        assert!(rows[3].selected);
    }

    #[test]
    fn a_pixel_delta_maps_to_the_row_under_the_pointer() {
        assert_eq!(range_end(1, 0.0), 1);
        assert_eq!(range_end(1, PATH_ROW_HEIGHT_PX), 2);
        assert_eq!(range_end(3, -2.0 * PATH_ROW_HEIGHT_PX), 1);
        assert_eq!(range_end(0, -PATH_ROW_HEIGHT_PX), 0);
    }

    #[test]
    fn bulk_rules_change_only_selected_paths() {
        let mut rows = vec![path("/a"), path("/b")];
        rows[0].selected = true;
        set_folder_rule(&mut rows, 1);
        set_recursion(&mut rows, false);

        assert!(rows[0].same_folder_only);
        assert!(!rows[0].recursive);
        assert!(!rows[1].same_folder_only);
        assert!(rows[1].recursive);
        set_folder_rule(&mut rows, 0);
        assert!(!rows[0].same_folder_only);
    }

    #[test]
    fn mixed_selection_reports_a_mixed_rule_state() {
        let mut rows = vec![path("/a"), path("/b")];
        rows[0].selected = true;
        rows[1].selected = true;
        rows[0].same_folder_only = true;
        assert_eq!(folder_state(&rows), -1);
        assert_eq!(recursion_state(&rows), 1);
        rows[1].same_folder_only = true;
        assert_eq!(folder_state(&rows), 1);
    }

    #[test]
    fn a_selection_survives_a_row_rebuild_by_path() {
        let selected = vec!["/b".to_string()];
        let mut rebuilt = vec![header(-1), path("/c"), header(1), path("/a"), path("/b")];
        restore(&mut rebuilt, &selected);

        assert!(rebuilt[4].selected);
        assert!(!rebuilt[2].selected);
        assert_eq!(selected_paths(&rebuilt), selected);
    }
}
