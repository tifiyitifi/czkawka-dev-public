use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;

use slint::{ComponentHandle, Model, ModelRc};

use super::{ANCHOR_FALLBACK_KEYS, rows_diff};
use crate::{ActiveTab, GuiState, MainWindow, SingleMainListModel};

#[derive(Clone, Debug, PartialEq)]
struct ListAnchor {
    tab: ActiveTab,
    top_key: Option<String>,
    offset: f32,
    preceding: Vec<String>,
    following: Vec<String>,
}

static PENDING_LIST_ANCHOR: Mutex<Option<ListAnchor>> = Mutex::new(None);

fn take_list_anchor() -> Option<ListAnchor> {
    PENDING_LIST_ANCHOR.lock().expect("list anchor mutex poisoned").take()
}

fn set_list_anchor(anchor: Option<ListAnchor>) {
    *PENDING_LIST_ANCHOR.lock().expect("list anchor mutex poisoned") = anchor;
}

fn is_data_tab(tab: ActiveTab) -> bool {
    !matches!(tab, ActiveTab::Settings | ActiveTab::About | ActiveTab::DiskUsage)
}

pub(crate) fn clear() {
    set_list_anchor(None);
}

pub(crate) fn capture(app: &MainWindow, tab: ActiveTab) {
    if !is_data_tab(tab) {
        return;
    }
    let state = app.global::<GuiState>();
    let top = state.get_list_anchor_top();
    if top < 0 {
        return;
    }
    let model = tab.get_tool_model(app);
    let anchor = capture_anchor(tab, &model, top as usize, state.get_list_anchor_offset());
    set_list_anchor(anchor);
}

pub(crate) fn restore(app: &MainWindow, tab: ActiveTab) {
    let Some(anchor) = take_list_anchor() else {
        return;
    };
    if anchor.tab != tab || !is_data_tab(tab) {
        return;
    }
    let model = tab.get_tool_model(app);
    let Some((index, offset)) = list_anchor_target(&anchor, &model) else {
        return;
    };
    let state = app.global::<GuiState>();
    state.set_list_scroll_offset(offset);
    state.set_list_scroll_target(index as i32);
}

fn key_for_row(tab: ActiveTab, row: &SingleMainListModel, ordinals: &mut HashMap<String, usize>) -> Option<String> {
    if !row.header_row {
        return rows_diff::row_key(tab, row);
    }
    let base = row.val_str.iter().map(|value| value.to_string()).collect::<Vec<_>>().join("\u{0}");
    let ordinal = ordinals.entry(base.clone()).or_default();
    let key = format!("H|{base}|{ordinal}");
    *ordinal += 1;
    Some(key)
}

fn capture_anchor(tab: ActiveTab, model: &ModelRc<SingleMainListModel>, top: usize, offset: f32) -> Option<ListAnchor> {
    let count = model.row_count();
    if count == 0 {
        return None;
    }
    let top = top.min(count - 1);
    let mut ordinals = HashMap::new();
    let mut preceding = VecDeque::with_capacity(ANCHOR_FALLBACK_KEYS);
    let mut top_key = None;
    for index in 0..=top {
        let Some(row) = model.row_data(index) else { continue };
        let key = key_for_row(tab, &row, &mut ordinals);
        if index == top {
            top_key = key.clone();
        }
        if let Some(key) = key {
            if preceding.len() == ANCHOR_FALLBACK_KEYS {
                preceding.pop_front();
            }
            preceding.push_back(key);
        }
    }
    let preceding = preceding.into_iter().rev().collect();
    let mut following = Vec::with_capacity(ANCHOR_FALLBACK_KEYS);
    for index in (top + 1)..count {
        if following.len() >= ANCHOR_FALLBACK_KEYS {
            break;
        }
        let Some(row) = model.row_data(index) else { continue };
        if let Some(key) = key_for_row(tab, &row, &mut ordinals) {
            following.push(key);
        }
    }
    Some(ListAnchor {
        tab,
        top_key,
        offset,
        preceding,
        following,
    })
}

fn list_anchor_target(anchor: &ListAnchor, model: &ModelRc<SingleMainListModel>) -> Option<(usize, f32)> {
    let mut wanted: HashSet<&str> = HashSet::new();
    if let Some(key) = anchor.top_key.as_deref() {
        wanted.insert(key);
    }
    wanted.extend(anchor.preceding.iter().map(String::as_str));
    wanted.extend(anchor.following.iter().map(String::as_str));
    if wanted.is_empty() {
        return None;
    }
    let mut header_bases: HashSet<&str> = HashSet::new();
    for key in &wanted {
        if let Some(rest) = key.strip_prefix("H|")
            && let Some((base, ordinal)) = rest.rsplit_once('|')
            && ordinal.parse::<usize>().is_ok()
        {
            header_bases.insert(base);
        }
    }
    let stop_key = anchor
        .top_key
        .as_deref()
        .or_else(|| anchor.preceding.first().map(String::as_str))
        .or_else(|| anchor.following.first().map(String::as_str));
    let mut header_counts: HashMap<&str, usize> = HashMap::new();
    let mut found: HashMap<&str, usize> = HashMap::with_capacity(wanted.len());
    for index in 0..model.row_count() {
        let Some(row) = model.row_data(index) else { continue };
        let key = if row.header_row {
            let base = row.val_str.iter().map(|value| value.to_string()).collect::<Vec<_>>().join("\u{0}");
            header_bases.get(base.as_str()).copied().map(|wanted_base| {
                let ordinal = header_counts.get(wanted_base).copied().unwrap_or(0);
                header_counts.insert(wanted_base, ordinal + 1);
                format!("H|{base}|{ordinal}")
            })
        } else {
            rows_diff::row_key(anchor.tab, &row)
        };
        let Some(key) = key else { continue };
        if found.contains_key(key.as_str()) {
            continue;
        }
        if let Some(&wanted_key) = wanted.get(key.as_str()) {
            found.insert(wanted_key, index);
            if Some(wanted_key) == stop_key || found.len() == wanted.len() {
                break;
            }
        }
    }
    anchor
        .top_key
        .as_deref()
        .and_then(|key| found.get(key).map(|index| (*index, anchor.offset)))
        .or_else(|| anchor.preceding.iter().find_map(|key| found.get(key.as_str()).map(|index| (*index, 0.0))))
        .or_else(|| anchor.following.iter().find_map(|key| found.get(key.as_str()).map(|index| (*index, 0.0))))
}

#[cfg(test)]
mod tests {
    use slint::{SharedString, VecModel};

    use super::*;
    use crate::common::StrDataDuplicateFiles;

    fn row(label: &str) -> SingleMainListModel {
        let mut strings = vec![SharedString::default(); 4];
        strings[StrDataDuplicateFiles::Name as usize] = label.into();
        strings[StrDataDuplicateFiles::Path as usize] = label.into();
        SingleMainListModel {
            val_str: ModelRc::new(VecModel::from(strings)),
            ..Default::default()
        }
    }

    fn header_row(text: &str) -> SingleMainListModel {
        let mut strings = vec![SharedString::default(); 4];
        strings[0] = text.into();
        SingleMainListModel {
            header_row: true,
            val_str: ModelRc::new(VecModel::from(strings)),
            ..Default::default()
        }
    }

    fn model(rows: Vec<SingleMainListModel>) -> ModelRc<SingleMainListModel> {
        ModelRc::new(VecModel::from(rows))
    }

    fn key(label: &str) -> String {
        format!("I|{label}\u{0}{label}")
    }

    fn anchor(top_key: Option<&str>, offset: f32, preceding: &[&str], following: &[&str]) -> ListAnchor {
        ListAnchor {
            tab: ActiveTab::DuplicateFiles,
            top_key: top_key.map(str::to_string),
            offset,
            preceding: preceding.iter().map(|key| (*key).to_string()).collect(),
            following: following.iter().map(|key| (*key).to_string()).collect(),
        }
    }

    #[test]
    fn a_list_top_row_keeps_its_offset() {
        let model = model(vec![row("a"), row("b"), row("c")]);
        let anchor = anchor(Some(&key("b")), 7.0, &[&key("b"), &key("a")], &[&key("b"), &key("c")]);
        assert_eq!(list_anchor_target(&anchor, &model), Some((1, 7.0)));
    }

    #[test]
    fn a_list_removal_falls_back_to_the_nearest_row_before_the_viewport() {
        let model = model(vec![row("a"), header_row("group"), row("z")]);
        let anchor = anchor(Some("missing"), 3.0, &["missing", &key("a")], &["e"]);
        assert_eq!(list_anchor_target(&anchor, &model), Some((0, 0.0)));
    }

    #[test]
    fn a_list_with_nothing_before_uses_the_nearest_following_row() {
        let model = model(vec![row("d"), row("x")]);
        let anchor = anchor(Some("missing"), 3.0, &["missing"], &["missing", &key("d")]);
        assert_eq!(list_anchor_target(&anchor, &model), Some((0, 0.0)));
    }

    #[test]
    fn a_list_without_any_surviving_key_has_no_target() {
        let model = model(vec![row("x")]);
        let anchor = anchor(Some("missing"), 0.0, &["missing"], &["missing"]);
        assert_eq!(list_anchor_target(&anchor, &model), None);
    }

    #[test]
    fn list_keys_distinguish_equal_headers() {
        let mut model_rows = vec![header_row("same"), header_row("same")];
        model_rows.push(row("tail"));
        let model = model(model_rows);
        let anchor = capture_anchor(ActiveTab::DuplicateFiles, &model, 2, 0.0).expect("anchor");
        assert_eq!(anchor.top_key.as_deref(), Some(key("tail").as_str()));
        assert_eq!(anchor.preceding[0], key("tail"));
        assert_ne!(anchor.preceding[1], anchor.preceding[2]);
    }

    #[test]
    fn capture_keeps_only_the_bounded_window_around_a_large_model() {
        let rows = (0..10_000).map(|index| row(&format!("r{index}"))).collect();
        let anchor = capture_anchor(ActiveTab::DuplicateFiles, &model(rows), 5_000, 12.0).expect("anchor");
        assert_eq!(anchor.top_key.as_deref(), Some(key("r5000").as_str()));
        assert_eq!(anchor.preceding.len(), ANCHOR_FALLBACK_KEYS);
        assert_eq!(anchor.preceding[0], key("r5000"));
        assert_eq!(anchor.preceding[ANCHOR_FALLBACK_KEYS - 1], key("r905"));
        assert_eq!(anchor.following.len(), ANCHOR_FALLBACK_KEYS);
        assert_eq!(anchor.following[0], key("r5001"));
        assert_eq!(anchor.following[ANCHOR_FALLBACK_KEYS - 1], key("r9096"));
    }

    #[test]
    fn restore_finds_a_row_far_down_a_large_model() {
        let rows = (0..20_000).map(|index| row(&format!("r{index}"))).collect();
        let anchor = anchor(Some(&key("r15000")), 4.0, &[&key("r15000")], &[&key("r15001")]);
        assert_eq!(list_anchor_target(&anchor, &model(rows)), Some((15_000, 4.0)));
    }

    #[test]
    fn restore_keeps_equal_headers_apart() {
        let rows = vec![row("a"), header_row("same"), header_row("same"), row("b")];
        let model = model(rows);
        let captured = capture_anchor(ActiveTab::DuplicateFiles, &model, 2, 1.0).expect("anchor");
        assert_eq!(list_anchor_target(&captured, &model), Some((2, 1.0)));
    }

    #[test]
    fn a_removal_past_the_fallback_window_uses_the_nearest_following_row() {
        let rows = (0..10_000).map(|index| row(&format!("r{index}"))).collect();
        let anchor = capture_anchor(ActiveTab::DuplicateFiles, &model(rows), 6_000, 0.0).expect("anchor");
        let mut remaining: Vec<_> = (0..1905).map(|index| row(&format!("r{index}"))).collect();
        remaining.extend((6001..10_000).map(|index| row(&format!("r{index}"))));

        assert_eq!(list_anchor_target(&anchor, &model(remaining)), Some((1905, 0.0)));
    }
}
