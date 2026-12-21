use std::collections::BTreeSet;
use std::ops::Range;

use slint::Model;

use crate::SingleMainListModel;

/// A results group: the optional header row plus the member rows it owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Group {
    pub header: Option<usize>,
    pub members: Range<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RowContextInfo {
    pub is_header: bool,
    pub has_group: bool,
    pub group_is_reference: bool,
}

impl RowContextInfo {
    pub(crate) fn flat(is_header: bool) -> Self {
        Self {
            is_header,
            has_group: false,
            group_is_reference: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MarkPlan {
    pub members: Vec<usize>,
    pub group_is_reference: bool,
}

pub(crate) fn is_header(model: &impl Model<Data = SingleMainListModel>, index: usize) -> bool {
    model.row_data(index).is_some_and(|row| row.header_row)
}

fn header_at_or_before(model: &impl Model<Data = SingleMainListModel>, index: usize) -> Option<usize> {
    (0..=index.min(model.row_count().saturating_sub(1))).rev().find(|&idx| is_header(model, idx))
}

pub(crate) fn group_of(model: &impl Model<Data = SingleMainListModel>, header_mode: bool, index: usize) -> Option<Group> {
    if index >= model.row_count() {
        return None;
    }
    if !header_mode {
        return Some(Group {
            header: None,
            members: index..index + 1,
        });
    }
    let Some(header) = header_at_or_before(model, index) else {
        return Some(Group {
            header: None,
            members: index..index + 1,
        });
    };
    let members_end = (header + 1..model.row_count()).find(|&idx| is_header(model, idx)).unwrap_or(model.row_count());
    Some(Group {
        header: Some(header),
        members: header + 1..members_end,
    })
}

pub(crate) fn group_is_reference(model: &impl Model<Data = SingleMainListModel>, group: &Group) -> bool {
    group.header.is_some_and(|header| model.row_data(header).is_some_and(|row| row.filled_header_row))
}

pub(crate) fn row_context(model: &impl Model<Data = SingleMainListModel>, header_mode: bool, index: usize) -> RowContextInfo {
    let Some(row) = model.row_data(index) else {
        return RowContextInfo::flat(false);
    };
    if !header_mode {
        return RowContextInfo::flat(row.header_row);
    }
    let group = group_of(model, header_mode, index);
    RowContextInfo {
        is_header: row.header_row,
        has_group: group.is_some(),
        group_is_reference: group.as_ref().is_some_and(|group| group_is_reference(model, group)),
    }
}

/// Every non-header row between two model indices, in either direction.
pub(crate) fn range_members(model: &impl Model<Data = SingleMainListModel>, header_mode: bool, first: usize, second: usize) -> BTreeSet<usize> {
    if model.row_count() == 0 {
        return BTreeSet::new();
    }
    let last_index = model.row_count().saturating_sub(1);
    let (from, to) = if first <= second { (first, second) } else { (second, first) };
    let from = from.min(last_index);
    let to = to.min(last_index);
    (from..=to).filter(|&idx| !header_mode || !is_header(model, idx)).collect::<BTreeSet<_>>()
}

/// Final focus set and anchor for a plain, Ctrl or Shift click on a row.
pub(crate) fn click_indices(
    model: &impl Model<Data = SingleMainListModel>,
    header_mode: bool,
    current: &BTreeSet<usize>,
    anchor: Option<usize>,
    index: usize,
    control: bool,
    shift: bool,
) -> (BTreeSet<usize>, usize) {
    if index >= model.row_count() {
        return (current.clone(), anchor.unwrap_or(0));
    }
    let group = group_of(model, header_mode, index);
    let target: BTreeSet<usize> = if header_mode && is_header(model, index) {
        group.as_ref().map_or_else(BTreeSet::new, |group| group.members.clone().collect())
    } else {
        std::iter::once(index).collect()
    };

    if shift {
        let base = anchor.filter(|&base| base < model.row_count()).unwrap_or(index);
        let (range_start, range_end) = if header_mode && is_header(model, index) {
            // Extending to a group header covers the whole group, in either direction.
            let last_member = group.as_ref().map_or(index, |group| group.members.end.saturating_sub(1).max(index));
            if index <= base { (index, base) } else { (base, last_member) }
        } else {
            (base, index)
        };
        let range = range_members(model, header_mode, range_start, range_end);
        let focus = if control { current.union(&range).copied().collect() } else { range };
        (focus, base)
    } else if control {
        let mut focus = current.clone();
        if !target.is_empty() && target.iter().all(|idx| focus.contains(idx)) {
            for idx in &target {
                focus.remove(idx);
            }
        } else {
            focus.extend(target);
        }
        (focus, index)
    } else {
        (target, index)
    }
}

/// Rows to check for the "mark group" menu entries.
pub(crate) fn mark_group(model: &impl Model<Data = SingleMainListModel>, header_mode: bool, index: usize, keep_one: bool) -> MarkPlan {
    let Some(group) = group_of(model, header_mode, index) else {
        return MarkPlan {
            members: Vec::new(),
            group_is_reference: false,
        };
    };
    let group_is_reference = group_is_reference(model, &group);
    let members: Vec<usize> = group.members.collect();
    let members = if keep_one && !group_is_reference && header_mode {
        members.into_iter().skip(1).collect()
    } else {
        members
    };
    MarkPlan { members, group_is_reference }
}

/// The highlight set after removing every member of the group at `index`.
pub(crate) fn unselect_group(model: &impl Model<Data = SingleMainListModel>, header_mode: bool, index: usize, current: &BTreeSet<usize>) -> BTreeSet<usize> {
    let Some(group) = group_of(model, header_mode, index) else {
        return current.clone();
    };
    let mut focus = current.clone();
    for member in group.members {
        focus.remove(&member);
    }
    focus
}

#[cfg(test)]
mod tests {
    use slint::{ModelRc, VecModel};

    use super::*;

    fn row(header: bool, reference: bool) -> SingleMainListModel {
        SingleMainListModel {
            checked: false,
            header_row: header,
            filled_header_row: reference,
            focused_row: false,
            val_str: ModelRc::new(VecModel::default()),
            val_int: ModelRc::new(VecModel::default()),
        }
    }

    fn model(kinds: &[(bool, bool)]) -> VecModel<SingleMainListModel> {
        VecModel::from(kinds.iter().map(|&(header, reference)| row(header, reference)).collect::<Vec<_>>())
    }

    fn set(indices: &[usize]) -> BTreeSet<usize> {
        indices.iter().copied().collect()
    }

    fn groups() -> VecModel<SingleMainListModel> {
        // h0 a b | h1 c | h2 d e
        model(&[
            (true, false),
            (false, false),
            (false, false),
            (true, false),
            (false, false),
            (true, true),
            (false, false),
            (false, false),
        ])
    }

    #[test]
    fn a_group_runs_from_its_header_to_the_next_header() {
        let model = groups();
        let group = group_of(&model, true, 4).unwrap();
        assert_eq!(group.header, Some(3));
        assert_eq!(group.members, 4..5);

        let group = group_of(&model, true, 0).unwrap();
        assert_eq!(group.header, Some(0));
        assert_eq!(group.members, 1..3);
    }

    #[test]
    fn a_flat_list_has_no_group_header() {
        let model = groups();
        let group = group_of(&model, false, 4).unwrap();
        assert_eq!(group.header, None);
        assert_eq!(group.members, 4..5);
    }

    #[test]
    fn a_plain_click_replaces_the_focus() {
        let model = groups();
        let (focus, anchor) = click_indices(&model, true, &set(&[1, 2]), Some(1), 4, false, false);
        assert_eq!(focus, set(&[4]));
        assert_eq!(anchor, 4);
    }

    #[test]
    fn a_plain_header_click_focuses_every_member() {
        let model = groups();
        let (focus, anchor) = click_indices(&model, true, &BTreeSet::new(), None, 0, false, false);
        assert_eq!(focus, set(&[1, 2]));
        assert_eq!(anchor, 0);
    }

    #[test]
    fn a_control_click_toggles_one_member() {
        let model = groups();
        let (focus, anchor) = click_indices(&model, true, &set(&[1]), Some(1), 2, true, false);
        assert_eq!(focus, set(&[1, 2]));
        assert_eq!(anchor, 2);

        let (focus, _) = click_indices(&model, true, &focus, Some(2), 1, true, false);
        assert_eq!(focus, set(&[2]));
    }

    #[test]
    fn a_control_header_click_toggles_the_whole_group() {
        let model = groups();
        let (focus, anchor) = click_indices(&model, true, &set(&[1, 2]), Some(1), 0, true, false);
        assert!(focus.is_empty());
        assert_eq!(anchor, 0);

        let (focus, _) = click_indices(&model, true, &focus, Some(0), 0, true, false);
        assert_eq!(focus, set(&[1, 2]));
    }

    #[test]
    fn a_shift_click_selects_a_range_and_skips_headers() {
        let model = groups();
        let (focus, anchor) = click_indices(&model, true, &set(&[1]), Some(1), 4, false, true);
        assert_eq!(focus, set(&[1, 2, 4]));
        assert_eq!(anchor, 1);
    }

    #[test]
    fn a_shift_header_click_extends_through_the_whole_target_group() {
        let model = groups();
        let (focus, anchor) = click_indices(&model, true, &set(&[1]), Some(1), 3, false, true);
        assert_eq!(focus, set(&[1, 2, 4]));
        assert_eq!(anchor, 1);
    }

    #[test]
    fn a_shift_click_on_an_earlier_group_header_includes_that_group() {
        let model = groups();
        let (focus, anchor) = click_indices(&model, true, &set(&[7]), Some(7), 3, false, true);
        assert_eq!(focus, set(&[4, 6, 7]));
        assert_eq!(anchor, 7);
    }

    #[test]
    fn a_control_shift_click_adds_a_range() {
        let model = groups();
        let (focus, _) = click_indices(&model, true, &set(&[1]), Some(1), 6, true, true);
        assert_eq!(focus, set(&[1, 2, 4, 6]));
    }

    #[test]
    fn a_shift_click_without_an_anchor_starts_at_the_clicked_row() {
        let model = groups();
        let (focus, anchor) = click_indices(&model, true, &BTreeSet::new(), None, 4, false, true);
        assert_eq!(focus, set(&[4]));
        assert_eq!(anchor, 4);
    }

    #[test]
    fn marking_a_group_keeps_the_first_member() {
        let model = groups();
        let plan = mark_group(&model, true, 0, true);
        assert_eq!(plan.members, vec![2]);
        assert!(!plan.group_is_reference);
    }

    #[test]
    fn a_qr_group_header_marks_the_group_like_a_normal_header() {
        let model = model(&[(true, false), (false, false), (false, false), (false, false)]);
        let plan = mark_group(&model, true, 0, true);
        assert_eq!(plan.members, vec![2, 3]);
        assert!(!plan.group_is_reference);
    }

    #[test]
    fn marking_a_reference_group_checks_every_member() {
        let model = groups();
        let plan = mark_group(&model, true, 5, true);
        assert_eq!(plan.members, vec![6, 7]);
        assert!(plan.group_is_reference);
    }

    #[test]
    fn marking_a_group_of_one_with_keep_one_marks_nothing() {
        let model = groups();
        let plan = mark_group(&model, true, 3, true);
        assert!(plan.members.is_empty());
    }

    #[test]
    fn marking_a_whole_group_checks_every_member() {
        let model = groups();
        let plan = mark_group(&model, true, 1, false);
        assert_eq!(plan.members, vec![1, 2]);
    }

    #[test]
    fn unselecting_a_group_keeps_the_other_groups() {
        let model = groups();
        assert_eq!(unselect_group(&model, true, 0, &set(&[1, 2, 4, 6])), set(&[4, 6]));
        assert_eq!(unselect_group(&model, true, 4, &set(&[1, 2, 4])), set(&[1, 2]));
        assert_eq!(unselect_group(&model, false, 4, &set(&[1, 4])), set(&[1]));
        assert_eq!(unselect_group(&model, true, 100, &set(&[1])), set(&[1]));
    }

    #[test]
    fn row_context_reports_the_enclosing_group() {
        let model = groups();
        let context = row_context(&model, true, 6);
        assert!(!context.is_header);
        assert!(context.has_group);
        assert!(context.group_is_reference);

        let context = row_context(&model, false, 6);
        assert!(!context.has_group);
    }

    #[test]
    fn range_members_clamps_stale_indices() {
        let model = groups();
        let range = range_members(&model, true, 1, 100);
        assert_eq!(range, set(&[1, 2, 4, 6, 7]));
    }

    #[test]
    fn an_empty_model_has_no_members() {
        let model = model(&[]);
        assert!(range_members(&model, true, 0, 0).is_empty());
        assert!(mark_group(&model, true, 0, false).members.is_empty());
        assert_eq!(group_of(&model, true, 0), None);
    }
}
