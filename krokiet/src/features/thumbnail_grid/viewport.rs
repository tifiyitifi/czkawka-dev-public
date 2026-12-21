use std::sync::Mutex;

use slint::{ComponentHandle, Model};

use super::{GridTool, columns as tool_columns, grid_enabled, tool_model};
use crate::{GuiState, MainWindow, SingleMainListModel, ThumbnailGridRow, ThumbnailGridState};

const LOCATE_MARGIN: f32 = 10.0;

#[derive(Clone, Debug, PartialEq)]
struct ItemAnchor {
    key: String,
    /// Row top minus viewport top, so the item keeps this screen position across a rebuild.
    screen_offset: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct GroupAnchor {
    key: String,
    ordinal: usize,
    offset: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ViewAnchor {
    item: Option<ItemAnchor>,
    group: Option<GroupAnchor>,
}

static PENDING_ANCHOR: Mutex<Option<ViewAnchor>> = Mutex::new(None);

pub(crate) fn capture(app: &MainWindow) {
    let tab = app.global::<GuiState>().get_active_tab();
    if !grid_enabled(app, tab) {
        *PENDING_ANCHOR.lock().expect("viewport anchor mutex poisoned") = None;
        return;
    }
    let Some((tool, model)) = tool_model(app) else {
        return;
    };
    let rows: Vec<ThumbnailGridRow> = app.global::<ThumbnailGridState>().get_grid_rows().iter().collect();
    let viewport_top = (-content_y(app, tool)).max(0.0);
    let anchor = anchor_from_rows(&rows, viewport_top, viewport_height(app), super::grid::pinned_index(), |index| {
        row_identity(&model, tool, index)
    });
    *PENDING_ANCHOR.lock().expect("viewport anchor mutex poisoned") = anchor;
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

pub(crate) fn restore(app: &MainWindow) {
    let anchor = PENDING_ANCHOR.lock().expect("viewport anchor mutex poisoned").take();
    let Some(anchor) = anchor else {
        return;
    };
    let rows: Vec<ThumbnailGridRow> = app.global::<ThumbnailGridState>().get_grid_rows().iter().collect();
    let Some((tool, model)) = tool_model(app) else {
        return;
    };
    let top = top_for_anchor(&rows, &anchor, viewport_height(app), |index| row_identity(&model, tool, index));
    set_content_y(app, tool, -top);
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

fn row_identity(model: &slint::ModelRc<SingleMainListModel>, tool: GridTool, index: i32) -> Option<String> {
    let row = model.row_data(index.max(0) as usize)?;
    if row.header_row {
        return None;
    }
    let columns = tool_columns(tool);
    let path = row.val_str.row_data(columns.path)?;
    let name = row.val_str.row_data(columns.name)?;
    Some(format!("{path}\u{0}{name}"))
}

fn row_of_item(rows: &[ThumbnailGridRow], index: i32) -> Option<&ThumbnailGridRow> {
    rows.iter().find(|row| !row.header && row.items.iter().any(|item| item == index))
}

fn row_of_key<'a>(rows: &'a [ThumbnailGridRow], key: &str, key_of_item: &impl Fn(i32) -> Option<String>) -> Option<&'a ThumbnailGridRow> {
    rows.iter()
        .filter(|row| !row.header)
        .find(|row| row.items.iter().any(|item| key_of_item(item).as_deref() == Some(key)))
}

fn is_visible(row: &ThumbnailGridRow, viewport_top: f32, viewport_height: f32) -> bool {
    row.top + row.height > viewport_top && row.top < viewport_top + viewport_height
}

fn item_anchor(rows: &[ThumbnailGridRow], viewport_top: f32, viewport_height: f32, preferred: Option<i32>, key_of_item: &impl Fn(i32) -> Option<String>) -> Option<ItemAnchor> {
    let preferred_row = preferred.and_then(|index| {
        row_of_item(rows, index)
            .filter(|row| is_visible(row, viewport_top, viewport_height))
            .map(|row| (index, row))
    });
    let (item, row) = preferred_row.or_else(|| {
        rows.iter()
            .find(|row| !row.header && row.items.row_count() > 0 && is_visible(row, viewport_top, viewport_height))
            .and_then(|row| Some((row.items.iter().next()?, row)))
    })?;
    Some(ItemAnchor {
        key: key_of_item(item)?,
        screen_offset: row.top - viewport_top,
    })
}

fn group_anchor(rows: &[ThumbnailGridRow], viewport_top: f32, key_of_item: &impl Fn(i32) -> Option<String>) -> Option<GroupAnchor> {
    let visible = rows.iter().position(|row| row.top + row.height > viewport_top).unwrap_or(rows.len() - 1);
    let header_index = (0..=visible).rev().find(|&index| rows[index].header)?;
    let ordinal = rows[..header_index].iter().filter(|row| row.header).count();
    let first_tile = rows[header_index + 1..].iter().find(|row| !row.header && row.items.row_count() > 0)?;
    Some(GroupAnchor {
        key: key_of_item(first_tile.items.iter().next()?)?,
        ordinal,
        offset: (viewport_top - rows[header_index].top).max(0.0),
    })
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
    let item = item_anchor(rows, viewport_top, viewport_height, preferred, &key_of_item);
    let group = group_anchor(rows, viewport_top, &key_of_item);
    (item.is_some() || group.is_some()).then_some(ViewAnchor { item, group })
}

pub(crate) fn top_for_anchor(rows: &[ThumbnailGridRow], anchor: &ViewAnchor, viewport_height: f32, key_of_item: impl Fn(i32) -> Option<String>) -> f32 {
    let top = anchor
        .item
        .as_ref()
        .and_then(|item| row_of_key(rows, &item.key, &key_of_item).map(|row| row.top - item.screen_offset))
        .or_else(|| anchor.group.as_ref().map(|group| group_top(rows, group, &key_of_item)))
        .unwrap_or(0.0);
    clamp_top(top, rows, viewport_height)
}

fn group_top(rows: &[ThumbnailGridRow], group: &GroupAnchor, key_of_item: &impl Fn(i32) -> Option<String>) -> f32 {
    let headers: Vec<(usize, Option<String>)> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.header)
        .map(|(index, _)| {
            let key = rows[index + 1..]
                .iter()
                .find(|row| !row.header && row.items.row_count() > 0)
                .and_then(|row| row.items.iter().next())
                .and_then(key_of_item);
            (index, key)
        })
        .collect();
    let Some(&(header_index, _)) = headers
        .iter()
        .find(|(_, key)| key.as_deref() == Some(group.key.as_str()))
        .or_else(|| headers.get(group.ordinal.min(headers.len().saturating_sub(1))))
    else {
        return 0.0;
    };
    (rows[header_index].top + group.offset).max(0.0)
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
    fn an_anchor_keeps_the_same_group_at_the_same_offset() {
        let before = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10, 11]), header(228.0, 28.0), tiles(256.0, 100.0, &[20])];
        let anchor = anchor_from_rows(&before, 60.0, 100.0, None, key).expect("anchor");
        assert_eq!(anchor.group.as_ref().expect("group").key, "k10");
        assert_eq!(anchor.group.as_ref().expect("group").ordinal, 0);
        assert!((anchor.group.as_ref().expect("group").offset - 60.0).abs() < f32::EPSILON);

        let after = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10]), header(128.0, 28.0), tiles(156.0, 100.0, &[20])];
        assert!((top_for_anchor(&after, &anchor, 100.0, key) - 60.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_removed_group_gives_its_slot_to_the_next_group() {
        let before = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10, 11]), header(228.0, 28.0), tiles(256.0, 100.0, &[20])];
        let anchor = anchor_from_rows(&before, 40.0, 100.0, None, key).expect("anchor");

        let after = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[20]), header(128.0, 28.0), tiles(156.0, 100.0, &[30])];
        assert!((top_for_anchor(&after, &anchor, 100.0, key) - 40.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_missing_group_at_the_end_clamps_to_the_last_group() {
        let before = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10]), header(128.0, 28.0), tiles(156.0, 100.0, &[20])];
        let anchor = anchor_from_rows(&before, 200.0, 50.0, None, key).expect("anchor");
        let after = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10])];
        assert!((top_for_anchor(&after, &anchor, 50.0, key) - 72.0).abs() < f32::EPSILON);
    }

    #[test]
    fn an_empty_projection_returns_the_top() {
        let before = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10])];
        let anchor = anchor_from_rows(&before, 30.0, 100.0, None, key).expect("anchor");
        assert!((top_for_anchor(&[], &anchor, 100.0, key) - 0.0).abs() < f32::EPSILON);
        assert_eq!(anchor_from_rows(&[], 0.0, 100.0, None, key), None);
    }

    #[test]
    fn a_header_at_the_viewport_top_keeps_zero_offset() {
        let rows = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10])];
        let anchor = anchor_from_rows(&rows, 0.0, 100.0, None, key).expect("anchor");
        assert!((anchor.group.as_ref().expect("group").offset - 0.0).abs() < f32::EPSILON);
        assert!((top_for_anchor(&rows, &anchor, 100.0, key) - 0.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_reflow_keeps_the_focused_tile_at_the_same_screen_offset() {
        let before = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10, 11]), header(128.0, 28.0), tiles(156.0, 100.0, &[20])];
        let anchor = anchor_from_rows(&before, 40.0, 100.0, Some(11), key).expect("anchor");
        assert_eq!(anchor.item.as_ref().expect("item").key, "k11");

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
    fn a_deleted_focused_tile_falls_back_to_its_group() {
        let before = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10, 11]), header(128.0, 28.0), tiles(156.0, 100.0, &[20])];
        let anchor = anchor_from_rows(&before, 40.0, 100.0, Some(11), key).expect("anchor");

        let after = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10]), header(128.0, 28.0), tiles(156.0, 100.0, &[20])];
        assert!((top_for_anchor(&after, &anchor, 100.0, key) - 40.0).abs() < f32::EPSILON);
    }

    #[test]
    fn an_offscreen_focused_tile_does_not_pull_the_viewport() {
        let rows = vec![header(0.0, 28.0), tiles(28.0, 100.0, &[10]), header(128.0, 28.0), tiles(156.0, 100.0, &[20])];
        let anchor = anchor_from_rows(&rows, 200.0, 50.0, Some(10), key).expect("anchor");
        assert_eq!(anchor.item.as_ref().expect("item").key, "k20");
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
