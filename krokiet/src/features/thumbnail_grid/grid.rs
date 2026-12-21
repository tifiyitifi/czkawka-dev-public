use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};

use humansize::{BINARY, format_size};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::common::{IntDataSimilarImages, connect_i32_into_u64};
use crate::connect_row_selection::checker::change_number_of_enabled_items;
use crate::features::result_selection::marquee::{GRID_PADDING, MarqueeRect, TILE_EXTRA_WIDTH, TILE_SPACING};
use crate::features::thumbnail_grid::details::{details_for_row, header_subtext};
use crate::features::thumbnail_grid::keyboard::{self as grid_keyboard, GridRow};
use crate::features::thumbnail_grid::{GridTool, active_tool, columns as tool_columns, row_path, thumbnails, tool_model, viewport};
use crate::settings::model::{MAX_ANTIDUPL_THUMBNAIL_SIZE, MIN_ANTIDUPL_THUMBNAIL_SIZE};
use crate::{
    Callabler, GridKeyTarget, GridNavigationKey, LoadImagePreviewRequest, MainWindow, Settings, SingleMainListModel, ThumbnailGridCallabler, ThumbnailGridDetails,
    ThumbnailGridRow, ThumbnailGridState, flk,
};

const HEADER_HEIGHT: f32 = 28.0;
const HEADER_SUBTEXT_HEIGHT: f32 = 20.0;
const TILE_EXTRA_HEIGHT: f32 = 46.0;

static GRID_WIDTH: AtomicU32 = AtomicU32::new(1000);
static HOVERED_INDEX: AtomicI32 = AtomicI32::new(-1);
static PINNED_INDEX: AtomicI32 = AtomicI32::new(-1);

pub(crate) fn connect(app: &MainWindow) {
    let weak = app.as_weak();
    app.global::<ThumbnailGridCallabler>().on_grid_width_changed(move |width| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        set_width(&app, width);
    });

    let weak = app.as_weak();
    app.global::<ThumbnailGridCallabler>().on_tile_clicked(move |index, control, shift| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        tile_clicked(&app, index, control, shift);
    });

    let weak = app.as_weak();
    app.global::<ThumbnailGridCallabler>().on_marquee_select_rect(move |x1, y1, x2, y2, additive| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let rows: Vec<ThumbnailGridRow> = app.global::<ThumbnailGridState>().get_grid_rows().iter().collect();
        let size = thumbnail_size(&app);
        let indices = crate::features::result_selection::marquee::grid_indices_in_rect(&rows, size, MarqueeRect { x1, y1, x2, y2 });
        crate::features::result_selection::set_focus_indices(&app, indices, additive);
    });

    let weak = app.as_weak();
    app.global::<ThumbnailGridCallabler>().on_toggle_checked(move |index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        toggle_checked(&app, index);
    });

    let weak = app.as_weak();
    app.global::<ThumbnailGridCallabler>().on_toggle_checked_shift(move |index| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if index < 0 {
            return;
        }
        if !crate::features::result_selection::shift_mark::request(&app) {
            toggle_checked(&app, index);
        }
    });

    let weak = app.as_weak();
    app.global::<ThumbnailGridCallabler>().on_view_changed(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        thumbnails::reset_for_model(&app);
        rebuild_keep_view(&app);
    });

    let weak = app.as_weak();
    app.global::<ThumbnailGridCallabler>().on_thumbnail_size_changed(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let size = app.global::<Settings>().get_similar_images_antidupl_thumbnail_size().round() as i32;
        thumbnails::set_size(&app, size);
        thumbnails::reset_for_model(&app);
        rebuild_keep_view(&app);
    });

    let weak = app.as_weak();
    app.global::<ThumbnailGridCallabler>().on_item_hovered(move |index, entered| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if entered {
            HOVERED_INDEX.store(index, Ordering::Relaxed);
            if index >= 0 {
                show_details(&app, index as usize);
            }
        } else if HOVERED_INDEX.load(Ordering::Relaxed) == index {
            HOVERED_INDEX.store(-1, Ordering::Relaxed);
            show_pinned_details(&app);
        }
    });

    let weak = app.as_weak();
    app.global::<ThumbnailGridCallabler>().on_grid_key(move |key, viewport_height, shift| {
        let Some(app) = weak.upgrade() else {
            return no_target();
        };
        navigate(&app, key, viewport_height, shift)
    });
}

fn navigate(app: &MainWindow, key: GridNavigationKey, viewport_height: f32, shift: bool) -> GridKeyTarget {
    let rows: Vec<GridRow> = app
        .global::<ThumbnailGridState>()
        .get_grid_rows()
        .iter()
        .map(|row| GridRow {
            header: row.header,
            items: row.items.iter().collect(),
            top: row.top,
            height: row.height,
        })
        .collect();
    let pinned = PINNED_INDEX.load(Ordering::Relaxed);
    let Some(target) = grid_keyboard::target(&rows, (pinned >= 0).then_some(pinned), key, viewport_height) else {
        return no_target();
    };
    tile_clicked(app, target.index, false, shift);
    GridKeyTarget {
        index: target.index,
        top: target.top,
        height: target.height,
    }
}

fn no_target() -> GridKeyTarget {
    GridKeyTarget { index: -1, top: 0.0, height: 0.0 }
}

fn show_pinned_details(app: &MainWindow) {
    let pinned = PINNED_INDEX.load(Ordering::Relaxed);
    if pinned >= 0 {
        show_details(app, pinned as usize);
    } else {
        clear_details(app);
    }
}

fn set_width(app: &MainWindow, width: i32) {
    if width <= 0 {
        return;
    }
    let old_width = GRID_WIDTH.swap(width as u32, Ordering::Relaxed);
    // A hidden grid must not rebuild or re-anchor while its tab shows the list view.
    if !super::grid_enabled(app, app.global::<crate::GuiState>().get_active_tab()) {
        return;
    }
    if columns(old_width, thumbnail_size(app)) != columns(width as u32, thumbnail_size(app)) {
        rebuild_keep_view(app);
    }
}

pub(crate) fn pinned_index() -> Option<i32> {
    let index = PINNED_INDEX.load(Ordering::Relaxed);
    (index >= 0).then_some(index)
}

fn tile_clicked(app: &MainWindow, index: i32, control: bool, shift: bool) {
    if index < 0 {
        return;
    }
    let index = index as usize;
    let Some((tool, model)) = tool_model(app) else {
        return;
    };
    let Some(row) = model.row_data(index) else {
        return;
    };
    if row.header_row {
        return;
    }

    crate::features::result_selection::click_at(app, index, control, shift);
    PINNED_INDEX.store(index as i32, Ordering::Relaxed);
    set_details(app, tool, &model, index);

    if let Some(path) = row_path(&model, tool, index) {
        app.global::<Callabler>().invoke_load_image_preview(LoadImagePreviewRequest {
            path: path.to_string_lossy().to_string().into(),
            crop_left: -1,
            crop_top: -1,
            crop_right: -1,
            crop_bottom: -1,
            original_width: -1,
            original_height: -1,
        });
    }
}

fn toggle_checked(app: &MainWindow, index: i32) {
    if index < 0 {
        return;
    }
    let Some(tool) = active_tool(app) else {
        return;
    };
    let Some((_, model)) = tool_model(app) else {
        return;
    };
    let Some(mut row) = model.row_data(index as usize) else {
        return;
    };
    if row.header_row {
        return;
    }
    row.checked = !row.checked;
    let checked = row.checked;
    model.set_row_data(index as usize, row);
    change_number_of_enabled_items(app, tool.active_tab(), if checked { 1 } else { -1 });
}

pub(crate) fn rebuild_keep_view(app: &MainWindow) {
    viewport::capture(app);
    rebuild(app);
}

pub(crate) fn rebuild(app: &MainWindow) {
    let Some((tool, model)) = tool_model(app) else {
        return;
    };
    let tool_columns = tool_columns(tool);
    {
        let state = app.global::<ThumbnailGridState>();
        state.set_caption_name_idx(tool_columns.name as i32);
        state.set_caption_path_idx(tool_columns.path as i32);
        state.set_caption_payload_idx(tool_columns.payload.map_or(-1, |index| index as i32));
    }
    let count = model.row_count();
    let size = thumbnail_size(app);
    let columns = columns(GRID_WIDTH.load(Ordering::Relaxed), size) as usize;
    let tile_height = size as f32 + TILE_EXTRA_HEIGHT;

    let mut rows: Vec<ThumbnailGridRow> = Vec::new();
    let mut top = 0.0f32;
    let mut group_number = 0usize;
    let mut cursor = 0usize;

    while cursor < count {
        let header_at_cursor = model.row_data(cursor).is_some_and(|row| row.header_row);
        let start = if header_at_cursor { cursor + 1 } else { cursor };
        let mut end = start;
        while end < count && !model.row_data(end).is_some_and(|row| row.header_row) {
            end += 1;
        }
        if start == end {
            cursor = end.max(cursor + 1);
            continue;
        }

        let items: Vec<i32> = (start..end).map(|index| index as i32).collect();
        group_number += 1;
        let total_size = (start..end).filter_map(|index| model.row_data(index)).map(|row| row_size(&row)).sum::<u64>();
        let header_text = flk!("antidupl_group_header", group = group_number, files = items.len(), size = format_size(total_size, BINARY));
        let header_row = model.row_data(cursor).filter(|_| header_at_cursor);
        let subtext = header_subtext(tool, header_row.as_ref());
        let header_height = if subtext.is_empty() { HEADER_HEIGHT } else { HEADER_HEIGHT + HEADER_SUBTEXT_HEIGHT };

        rows.push(ThumbnailGridRow {
            header: true,
            text: SharedString::from(header_text),
            subtext: subtext.into(),
            items: ModelRc::new(VecModel::from(Vec::<i32>::new())),
            top,
            height: header_height,
            header_index: if header_at_cursor { cursor as i32 } else { -1 },
        });
        top += header_height;

        for chunk in chunk_indices(&items, columns as u32) {
            rows.push(ThumbnailGridRow {
                header: false,
                text: SharedString::new(),
                subtext: SharedString::new(),
                items: ModelRc::new(VecModel::from(chunk)),
                top,
                height: tile_height,
                header_index: -1,
            });
            top += tile_height;
        }

        cursor = end;
    }

    app.global::<ThumbnailGridState>().set_grid_rows(ModelRc::new(VecModel::from(rows)));
    viewport::restore(app);

    let focused = (0..count).find(|&index| model.row_data(index).is_some_and(|row| row.focused_row && !row.header_row));
    PINNED_INDEX.store(focused.map_or(-1, |index| index as i32), Ordering::Relaxed);
    HOVERED_INDEX.store(-1, Ordering::Relaxed);
    match focused {
        Some(index) => set_details(app, tool, &model, index),
        None => clear_details(app),
    }
}

fn show_details(app: &MainWindow, index: usize) {
    let Some((tool, model)) = tool_model(app) else {
        return;
    };
    set_details(app, tool, &model, index);
}

fn set_details(app: &MainWindow, tool: GridTool, model: &ModelRc<SingleMainListModel>, index: usize) {
    let Some(row) = model.row_data(index) else {
        clear_details(app);
        return;
    };
    let details = details_for_row(tool, &row);
    app.global::<ThumbnailGridState>().set_details(ThumbnailGridDetails {
        valid: details.valid,
        title: details.title.into(),
        path: details.path.into(),
        payload: details.payload.into(),
        meta: details.meta.into(),
    });
}

fn clear_details(app: &MainWindow) {
    app.global::<ThumbnailGridState>().set_details(ThumbnailGridDetails::default());
}

fn thumbnail_size(app: &MainWindow) -> u32 {
    (app.global::<Settings>().get_similar_images_antidupl_thumbnail_size().round() as i32).clamp(MIN_ANTIDUPL_THUMBNAIL_SIZE, MAX_ANTIDUPL_THUMBNAIL_SIZE) as u32
}

fn columns(width: u32, size: u32) -> u32 {
    let cell = (size + TILE_EXTRA_WIDTH + TILE_SPACING).max(1);
    (width.saturating_sub(GRID_PADDING) / cell).max(1)
}

#[cfg(test)]
fn row_width(columns: u32, size: u32) -> u32 {
    columns * (size + TILE_EXTRA_WIDTH) + columns.saturating_sub(1) * TILE_SPACING + 2 * GRID_PADDING
}

pub(crate) fn row_size(row: &SingleMainListModel) -> u64 {
    if row.val_int.row_count() <= IntDataSimilarImages::SizePart2 as usize {
        return 0;
    }
    let part1 = row.val_int.row_data(IntDataSimilarImages::SizePart1 as usize).unwrap_or(0);
    let part2 = row.val_int.row_data(IntDataSimilarImages::SizePart2 as usize).unwrap_or(0);
    connect_i32_into_u64(part1, part2)
}

fn chunk_indices(items: &[i32], columns: u32) -> Vec<Vec<i32>> {
    items.chunks(columns.max(1) as usize).map(<[i32]>::to_vec).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_keep_order_and_fill_rows() {
        assert_eq!(chunk_indices(&[], 4), Vec::<Vec<i32>>::new());
        assert_eq!(chunk_indices(&[1, 2, 3, 4, 5], 4), vec![vec![1, 2, 3, 4], vec![5]]);
    }

    #[test]
    fn zero_columns_falls_back_to_one() {
        assert_eq!(chunk_indices(&[1, 2, 3], 0), vec![vec![1], vec![2], vec![3]]);
    }

    #[test]
    fn columns_keep_the_last_tile_inside_the_pane() {
        for width in [400u32, 905, 1175, 1400, 2000, 3840] {
            for size in [64u32, 96, 128, 192, 256] {
                let count = columns(width, size);
                assert!(
                    row_width(count, size) <= width,
                    "width {width}, size {size}: {count} columns need {} px",
                    row_width(count, size)
                );
            }
        }
        assert_eq!(columns(1175, 128), 7);
        assert_eq!(columns(10, 128), 1);
    }
}
