use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use slint::{ComponentHandle, Model};

use super::{ANCHOR_FALLBACK_KEYS, GridTool, grid_enabled, list_anchor, tool_model};
use crate::features::thumbnail_grid::rows_diff;
use crate::{GuiState, MainWindow, SingleMainListModel, ThumbnailGridRow, ThumbnailGridState};

const LOCATE_MARGIN: f32 = 10.0;

#[derive(Clone, Debug, PartialEq)]
struct ItemAnchor {
    key: String,
    /// Row top minus viewport top, so the item keeps this screen position across a rebuild.
    screen_offset: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct RowAnchor {
    /// Any surviving key keeps the row; one tile row holds several images.
    keys: Vec<String>,
    screen_offset: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ViewAnchor {
    focus: Option<ItemAnchor>,
    top: Option<RowAnchor>,
    /// Nearest-first identities around the viewport top, used when both anchors are gone.
    preceding: Vec<String>,
    following: Vec<String>,
}

static PENDING_ANCHOR: Mutex<Option<ViewAnchor>> = Mutex::new(None);

fn take_grid_anchor() -> Option<ViewAnchor> {
    PENDING_ANCHOR.lock().expect("viewport anchor mutex poisoned").take()
}

fn set_grid_anchor(anchor: Option<ViewAnchor>) {
    *PENDING_ANCHOR.lock().expect("viewport anchor mutex poisoned") = anchor;
}

/// Captures the viewport before a rebuild that keeps the same results (view switch, size, width).
pub(crate) fn capture(app: &MainWindow) {
    capture_impl(app, true);
}

/// Captures the viewport before rows are removed; the top row wins over the focused tile.
pub(crate) fn capture_removal(app: &MainWindow) {
    capture_impl(app, false);
}

fn capture_impl(app: &MainWindow, keep_focus: bool) {
    let tab = app.global::<GuiState>().get_active_tab();
    if grid_enabled(app, tab) {
        list_anchor::clear();
        capture_grid(app, keep_focus);
    } else {
        set_grid_anchor(None);
        list_anchor::capture(app, tab);
    }
}

/// Restores the viewport after the rows were replaced or patched.
pub(crate) fn restore(app: &MainWindow) {
    let tab = app.global::<GuiState>().get_active_tab();
    if grid_enabled(app, tab) {
        restore_grid(app);
    } else {
        list_anchor::restore(app, tab);
    }
}

fn capture_grid(app: &MainWindow, keep_focus: bool) {
    let Some((tool, model)) = tool_model(app) else {
        return;
    };
    let rows: Vec<ThumbnailGridRow> = app.global::<ThumbnailGridState>().get_grid_rows().iter().collect();
    let viewport_top = (-content_y(app, tool)).max(0.0);
    let preferred = if keep_focus { super::grid::pinned_index() } else { None };
    let anchor = anchor_from_rows(&rows, viewport_top, viewport_height(app), preferred, |index| item_key(&model, tool, index));
    set_grid_anchor(anchor);
}

fn restore_grid(app: &MainWindow) {
    let Some(anchor) = take_grid_anchor() else {
        return;
    };
    let rows: Vec<ThumbnailGridRow> = app.global::<ThumbnailGridState>().get_grid_rows().iter().collect();
    let Some((tool, model)) = tool_model(app) else {
        return;
    };
    let top = top_for_anchor(&rows, &anchor, viewport_height(app), |index| item_key(&model, tool, index));
    set_content_y(app, tool, -top);
}

fn content_y(app: &MainWindow, tool: GridTool) -> f32 {
    let state = app.global::<ThumbnailGridState>();
    match tool {
        GridTool::SimilarImages => state.get_similar_images_content_y(),
        GridTool::SimilarImagesAntiDupl => state.get_similar_images_antidupl_content_y(),
        GridTool::ImagesWithQr => state.get_images_with_qr_content_y(),
    }
}

fn set_content_y(app: &MainWindow, tool: GridTool, value: f32) {
    let state = app.global::<ThumbnailGridState>();
    match tool {
        GridTool::SimilarImages => state.set_similar_images_content_y(value),
        GridTool::SimilarImagesAntiDupl => state.set_similar_images_antidupl_content_y(value),
        GridTool::ImagesWithQr => state.set_images_with_qr_content_y(value),
    }
}

fn viewport_height(app: &MainWindow) -> f32 {
    app.global::<ThumbnailGridState>().get_viewport_height()
}

/// Scrolls the grid so the tile row holding `index` is visible, moving as little as possible.
pub(crate) fn scroll_to_item(app: &MainWindow, tool: GridTool, index: i32) -> bool {
    let rows: Vec<ThumbnailGridRow> = app.global::<ThumbnailGridState>().get_grid_rows().iter().collect();
    let Some(row) = row_of_item(&rows, index) else {
        return false;
    };
    let height = viewport_height(app);
    let viewport_top = (-content_y(app, tool)).max(0.0);
    let top = clamp_top(minimal_top(row.top, row.height, viewport_top, height), &rows, height);
    set_content_y(app, tool, -top);
    true
}

fn item_key(model: &slint::ModelRc<SingleMainListModel>, tool: GridTool, index: i32) -> Option<String> {
    let row = model.row_data(index.max(0) as usize)?;
    rows_diff::row_key(tool.active_tab(), &row)
}

fn row_of_item(rows: &[ThumbnailGridRow], index: i32) -> Option<&ThumbnailGridRow> {
    rows.iter().find(|row| !row.header && row.items.iter().any(|item| item == index))
}

fn is_visible(row: &ThumbnailGridRow, viewport_top: f32, viewport_height: f32) -> bool {
    row.top + row.height > viewport_top && row.top < viewport_top + viewport_height
}

fn focused_anchor(rows: &[ThumbnailGridRow], viewport_top: f32, viewport_height: f32, preferred: Option<i32>, key_of_item: &impl Fn(i32) -> Option<String>) -> Option<ItemAnchor> {
    let index = preferred?;
    let row = row_of_item(rows, index).filter(|row| is_visible(row, viewport_top, viewport_height))?;
    Some(ItemAnchor {
        key: key_of_item(index)?,
        screen_offset: row.top - viewport_top,
    })
}

fn first_visible_row(rows: &[ThumbnailGridRow], viewport_top: f32, viewport_height: f32) -> Option<usize> {
    rows.iter()
        .position(|row| !row.header && row.items.row_count() > 0 && is_visible(row, viewport_top, viewport_height))
}

fn row_anchor(rows: &[ThumbnailGridRow], index: usize, viewport_top: f32, key_of_item: &impl Fn(i32) -> Option<String>) -> Option<RowAnchor> {
    let row = rows.get(index)?;
    let keys: Vec<String> = row.items.iter().filter_map(key_of_item).collect();
    (!keys.is_empty()).then_some(RowAnchor {
        keys,
        screen_offset: row.top - viewport_top,
    })
}

fn neighbor_keys(rows: &[ThumbnailGridRow], viewport_top: f32, key_of_item: &impl Fn(i32) -> Option<String>) -> (Vec<String>, Vec<String>) {
    let split = rows.iter().position(|row| row.top + row.height > viewport_top).unwrap_or(rows.len());
    let mut preceding = Vec::new();
    if split < rows.len() {
        collect_keys(&rows[split], true, &mut preceding, key_of_item);
    }
    for row in rows[..split.min(rows.len())].iter().rev() {
        if preceding.len() >= ANCHOR_FALLBACK_KEYS {
            break;
        }
        collect_keys(row, true, &mut preceding, key_of_item);
    }
    let mut following = Vec::new();
    for row in &rows[split.min(rows.len())..] {
        if following.len() >= ANCHOR_FALLBACK_KEYS {
            break;
        }
        collect_keys(row, false, &mut following, key_of_item);
    }
    (preceding, following)
}

fn collect_keys(row: &ThumbnailGridRow, reverse: bool, out: &mut Vec<String>, key_of_item: &impl Fn(i32) -> Option<String>) {
    if row.header {
        return;
    }
    let items: Vec<i32> = row.items.iter().collect();
    if reverse {
        for item in items.into_iter().rev() {
            if out.len() >= ANCHOR_FALLBACK_KEYS {
                return;
            }
            if let Some(key) = key_of_item(item) {
                out.push(key);
            }
        }
    } else {
        for item in items {
            if out.len() >= ANCHOR_FALLBACK_KEYS {
                return;
            }
            if let Some(key) = key_of_item(item) {
                out.push(key);
            }
        }
    }
}

pub(crate) fn anchor_from_rows(
    rows: &[ThumbnailGridRow],
    viewport_top: f32,
    viewport_height: f32,
    preferred: Option<i32>,
    key_of_item: impl Fn(i32) -> Option<String>,
) -> Option<ViewAnchor> {
    if rows.is_empty() {
        return None;
    }
    let focus = focused_anchor(rows, viewport_top, viewport_height, preferred, &key_of_item);
    let top = first_visible_row(rows, viewport_top, viewport_height).and_then(|index| row_anchor(rows, index, viewport_top, &key_of_item));
    let (preceding, following) = neighbor_keys(rows, viewport_top, &key_of_item);
    (focus.is_some() || top.is_some() || !preceding.is_empty() || !following.is_empty()).then_some(ViewAnchor { focus, top, preceding, following })
}

fn wanted_keys(anchor: &ViewAnchor) -> HashSet<&str> {
    let mut wanted = HashSet::new();
    if let Some(focus) = &anchor.focus {
        wanted.insert(focus.key.as_str());
    }
    if let Some(top) = &anchor.top {
        wanted.extend(top.keys.iter().map(String::as_str));
    }
    wanted.extend(anchor.preceding.iter().map(String::as_str));
    wanted.extend(anchor.following.iter().map(String::as_str));
    wanted
}

// The first priority key stops the scan as soon as it survives, so a refresh does not key every row.
fn row_tops<'a>(rows: &[ThumbnailGridRow], anchor: &'a ViewAnchor, wanted: &HashSet<&'a str>, key_of_item: impl Fn(i32) -> Option<String>) -> HashMap<&'a str, f32> {
    let mut tops = HashMap::with_capacity(wanted.len());
    let stop_key = anchor
        .focus
        .as_ref()
        .map(|focus| focus.key.as_str())
        .or_else(|| anchor.top.as_ref().and_then(|top| top.keys.first().map(String::as_str)));
    if wanted.is_empty() {
        return tops;
    }
    'rows: for row in rows.iter().filter(|row| !row.header) {
        for item in row.items.iter() {
            let Some(key) = key_of_item(item) else {
                continue;
            };
            if tops.contains_key(key.as_str()) {
                continue;
            }
            if let Some(&wanted_key) = wanted.get(key.as_str()) {
                tops.insert(wanted_key, row.top);
                if Some(wanted_key) == stop_key || tops.len() == wanted.len() {
                    break 'rows;
                }
            }
        }
    }
    tops
}

pub(crate) fn top_for_anchor(rows: &[ThumbnailGridRow], anchor: &ViewAnchor, viewport_height: f32, key_of_item: impl Fn(i32) -> Option<String>) -> f32 {
    let wanted = wanted_keys(anchor);
    let tops = row_tops(rows, anchor, &wanted, key_of_item);
    let top = anchor
        .focus
        .as_ref()
        .and_then(|focus| tops.get(focus.key.as_str()).map(|&row_top| row_top - focus.screen_offset))
        .or_else(|| {
            anchor
                .top
                .as_ref()
                .and_then(|row| row.keys.iter().find_map(|key| tops.get(key.as_str())).map(|&row_top| row_top - row.screen_offset))
        })
        .or_else(|| anchor.preceding.iter().find_map(|key| tops.get(key.as_str()).copied()))
        .or_else(|| anchor.following.iter().find_map(|key| tops.get(key.as_str()).copied()))
        .unwrap_or(0.0);
    clamp_top(top, rows, viewport_height)
}

fn clamp_top(top: f32, rows: &[ThumbnailGridRow], viewport_height: f32) -> f32 {
    let total = rows.last().map_or(0.0, |row| row.top + row.height);
    let max_top = if viewport_height > 0.0 { (total - viewport_height).max(0.0) } else { total.max(0.0) };
    top.max(0.0).min(max_top)
}

fn minimal_top(row_top: f32, row_height: f32, viewport_top: f32, viewport_height: f32) -> f32 {
    if viewport_height <= 0.0 {
        return row_top.max(0.0);
    }
    if row_top < viewport_top {
        row_top - LOCATE_MARGIN
    } else if row_top + row_height > viewport_top + viewport_height {
        row_top + row_height - viewport_height + LOCATE_MARGIN
    } else {
        viewport_top
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use slint::{ModelRc, SharedString, VecModel};

    use super::*;

    fn header(top: f32, height: f32) -> ThumbnailGridRow {
        ThumbnailGridRow {
            header: true,
            text: SharedString::default(),
            subtext: SharedString::default(),
            items: ModelRc::new(VecModel::from(Vec::<i32>::new())),
            top,
            height,
            header_index: -1,
        }
    }

    fn tiles(top: f32, height: f32, items: &[i32]) -> ThumbnailGridRow {
        ThumbnailGridRow {
            header: false,
            text: SharedString::default(),
            subtext: SharedString::default(),
            items: ModelRc::new(VecModel::from(items.to_vec())),
            top,
            height,
            header_index: -1,
        }
    }

    // Production keys can be missing; keep the same Option shape in the tests.
    #[allow(clippy::unnecessary_wraps)]
    fn key(index: i32) -> Option<String> {
        Some(format!("k{index}"))
    }

    #[test]
    fn an_anchor_keeps_the_same_row_at_the_same_offset() {
        let before = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10, 11]), header(228.0, 28.0), tiles(256.0, 100.0, &[20])];
        let anchor = anchor_from_rows(&before, 60.0, 100.0, None, key).expect("anchor");
        assert_eq!(anchor.top.as_ref().expect("top").keys, vec!["k10", "k11"]);
        assert!((anchor.top.as_ref().expect("top").screen_offset - (-32.0)).abs() < f32::EPSILON);

        let after = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10]), header(128.0, 28.0), tiles(156.0, 100.0, &[20])];
        assert!((top_for_anchor(&after, &anchor, 100.0, key) - 60.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_mass_removal_keeps_the_nearest_row_before_the_viewport() {
        let before = vec![
            header(0.0, 28.0),
            tiles(28.0, 100.0, &[10, 11]),
            header(128.0, 28.0),
            tiles(156.0, 100.0, &[20]),
            header(256.0, 28.0),
            tiles(284.0, 100.0, &[30]),
        ];
        let anchor = anchor_from_rows(&before, 270.0, 100.0, None, key).expect("anchor");

        // Groups 20 and 30 are gone; the old group ordinal would land in group 40.
        let after = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10, 11]), header(128.0, 28.0), tiles(156.0, 100.0, &[40])];
        assert!((top_for_anchor(&after, &anchor, 100.0, key) - 28.0).abs() < f32::EPSILON);
    }

    #[test]
    fn removing_one_tile_from_the_top_row_keeps_the_row() {
        let before = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10, 11]), header(128.0, 28.0), tiles(156.0, 100.0, &[20])];
        let anchor = anchor_from_rows(&before, 30.0, 100.0, None, key).expect("anchor");

        let after = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10]), header(128.0, 28.0), tiles(156.0, 100.0, &[20])];
        assert!((top_for_anchor(&after, &anchor, 100.0, key) - 30.0).abs() < f32::EPSILON);
    }

    #[test]
    fn when_every_row_before_is_gone_the_nearest_following_row_is_used() {
        let before = vec![
            header(0.0, 28.0),
            tiles(28.0, 100.0, &[10]),
            header(128.0, 28.0),
            tiles(156.0, 100.0, &[20]),
            tiles(256.0, 100.0, &[21]),
        ];
        let anchor = anchor_from_rows(&before, 160.0, 100.0, None, key).expect("anchor");

        let after = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[21])];
        assert!((top_for_anchor(&after, &anchor, 100.0, key) - 28.0).abs() < f32::EPSILON);
    }

    #[test]
    fn an_empty_projection_returns_the_top() {
        let before = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10])];
        let anchor = anchor_from_rows(&before, 30.0, 100.0, None, key).expect("anchor");
        assert!((top_for_anchor(&[], &anchor, 100.0, key) - 0.0).abs() < f32::EPSILON);
        assert_eq!(anchor_from_rows(&[], 0.0, 100.0, None, key), None);
    }

    #[test]
    fn a_removal_past_the_fallback_window_uses_the_nearest_following_row() {
        let before: Vec<_> = (0..10_000).map(|index| tiles(index as f32 * 100.0, 100.0, &[index])).collect();
        let anchor = anchor_from_rows(&before, 600_000.0, 100.0, None, key).expect("anchor");
        let mut after: Vec<_> = (0..1905).map(|index| tiles(index as f32 * 100.0, 100.0, &[index])).collect();
        after.extend((6001..10_000).enumerate().map(|(offset, index)| tiles((1905 + offset) as f32 * 100.0, 100.0, &[index])));

        assert!((top_for_anchor(&after, &anchor, 100.0, key) - 190_500.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_surviving_top_key_stops_the_scan_before_the_later_rows() {
        let before = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10, 11])];
        let anchor = anchor_from_rows(&before, 20.0, 100.0, None, key).expect("anchor");
        let mut after = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10])];
        after.extend((0..5_000).map(|index| tiles(128.0 + index as f32 * 100.0, 100.0, &[100 + index])));
        let calls = Cell::new(0);
        let top = top_for_anchor(&after, &anchor, 100.0, |index| {
            calls.set(calls.get() + 1);
            key(index)
        });

        assert!((top - 20.0).abs() < f32::EPSILON);
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn a_header_at_the_viewport_top_keeps_zero_offset() {
        let rows = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10])];
        let anchor = anchor_from_rows(&rows, 0.0, 100.0, None, key).expect("anchor");
        assert!((top_for_anchor(&rows, &anchor, 100.0, key) - 0.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_reflow_keeps_the_focused_tile_at_the_same_screen_offset() {
        let before = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10, 11]), header(128.0, 28.0), tiles(156.0, 100.0, &[20])];
        let anchor = anchor_from_rows(&before, 40.0, 100.0, Some(11), key).expect("anchor");
        assert_eq!(anchor.focus.as_ref().expect("focus").key, "k11");

        // Fewer columns wrap the group into more rows, so tile 11 moves down.
        let after = vec![
            header(0.0, 28.0),
            tiles(28.0, 100.0, &[10]),
            tiles(128.0, 100.0, &[11]),
            header(228.0, 28.0),
            tiles(256.0, 100.0, &[20]),
        ];
        assert!((top_for_anchor(&after, &anchor, 100.0, key) - 140.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_removal_ignores_the_focused_tile() {
        let before = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10, 11]), tiles(128.0, 100.0, &[12, 13])];
        let anchor = anchor_from_rows(&before, 20.0, 100.0, None, key).expect("anchor");
        assert!(anchor.focus.is_none());
        assert_eq!(anchor.top.as_ref().expect("top").keys, vec!["k10", "k11"]);

        let after = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10]), tiles(128.0, 100.0, &[12])];
        assert!((top_for_anchor(&after, &anchor, 100.0, key) - 20.0).abs() < f32::EPSILON);
    }

    #[test]
    fn an_offscreen_focused_tile_does_not_pull_the_viewport() {
        let rows = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10]), header(128.0, 28.0), tiles(156.0, 100.0, &[20])];
        let anchor = anchor_from_rows(&rows, 200.0, 50.0, Some(10), key).expect("anchor");
        assert!(anchor.focus.is_none());
        assert_eq!(anchor.top.as_ref().expect("top").keys, vec!["k20"]);
    }

    #[test]
    fn locate_scrolls_only_when_the_row_is_out_of_view() {
        assert!((minimal_top(100.0, 50.0, 80.0, 100.0) - 80.0).abs() < f32::EPSILON);
        assert!((minimal_top(20.0, 50.0, 80.0, 100.0) - 10.0).abs() < f32::EPSILON);
        assert!((minimal_top(190.0, 50.0, 80.0, 100.0) - 150.0).abs() < f32::EPSILON);
        assert!((minimal_top(42.0, 50.0, 0.0, 0.0) - 42.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_restored_offset_stays_inside_the_scrollable_range() {
        let rows = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10]), header(128.0, 28.0), tiles(156.0, 100.0, &[20])];
        assert!((clamp_top(500.0, &rows, 100.0) - 156.0).abs() < f32::EPSILON);
        assert!((clamp_top(-20.0, &rows, 100.0) - 0.0).abs() < f32::EPSILON);
        assert!((clamp_top(500.0, &rows, 400.0) - 0.0).abs() < f32::EPSILON);
    }
}
