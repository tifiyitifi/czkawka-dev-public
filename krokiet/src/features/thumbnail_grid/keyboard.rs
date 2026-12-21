use crate::GridNavigationKey;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GridRow {
    pub(crate) header: bool,
    pub(crate) items: Vec<i32>,
    pub(crate) top: f32,
    pub(crate) height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GridTarget {
    pub(crate) index: i32,
    pub(crate) top: f32,
    pub(crate) height: f32,
}

pub(crate) fn target(rows: &[GridRow], current: Option<i32>, key: GridNavigationKey, viewport_height: f32) -> Option<GridTarget> {
    let tile_rows: Vec<&GridRow> = rows.iter().filter(|row| !row.header && !row.items.is_empty()).collect();
    let first = *tile_rows.first()?.items.first()?;
    let last_row = tile_rows.len() - 1;
    let current = current.filter(|index| position(&tile_rows, *index).is_some()).unwrap_or(first);

    match key {
        GridNavigationKey::Unknown => None,
        GridNavigationKey::Home => target_for(&tile_rows, 0, 0),
        GridNavigationKey::End => target_for(&tile_rows, last_row, tile_rows[last_row].items.len() - 1),
        GridNavigationKey::Up => {
            let (row, column) = position(&tile_rows, current)?;
            target_for(&tile_rows, row.saturating_sub(1), column)
        }
        GridNavigationKey::Down => {
            let (row, column) = position(&tile_rows, current)?;
            target_for(&tile_rows, (row + 1).min(last_row), column)
        }
        GridNavigationKey::Left => {
            let flat: Vec<i32> = tile_rows.iter().flat_map(|row| row.items.iter().copied()).collect();
            let flat_position = flat.iter().position(|item| *item == current)?;
            target_at_flat(&tile_rows, &flat, flat_position.saturating_sub(1))
        }
        GridNavigationKey::Right => {
            let flat: Vec<i32> = tile_rows.iter().flat_map(|row| row.items.iter().copied()).collect();
            let flat_position = flat.iter().position(|item| *item == current)?;
            target_at_flat(&tile_rows, &flat, (flat_position + 1).min(flat.len() - 1))
        }
        GridNavigationKey::PageUp | GridNavigationKey::PageDown => {
            let (row, column) = position(&tile_rows, current)?;
            let delta = viewport_height.max(tile_rows[row].height);
            let target_top = if matches!(key, GridNavigationKey::PageUp) {
                tile_rows[row].top - delta
            } else {
                tile_rows[row].top + delta
            };
            let target_row = if matches!(key, GridNavigationKey::PageUp) {
                tile_rows.iter().rposition(|row| row.top <= target_top).unwrap_or(0)
            } else {
                tile_rows.iter().position(|row| row.top >= target_top).unwrap_or(last_row)
            };
            target_for(&tile_rows, target_row, column)
        }
    }
}

fn position(rows: &[&GridRow], index: i32) -> Option<(usize, usize)> {
    rows.iter()
        .enumerate()
        .find_map(|(row, info)| info.items.iter().position(|item| *item == index).map(|column| (row, column)))
}

fn target_for(rows: &[&GridRow], row: usize, column: usize) -> Option<GridTarget> {
    let info = rows.get(row)?;
    let index = info.items.get(column).or_else(|| info.items.last()).copied()?;
    Some(GridTarget {
        index,
        top: info.top,
        height: info.height,
    })
}

fn target_at_flat(rows: &[&GridRow], flat: &[i32], flat_position: usize) -> Option<GridTarget> {
    let index = *flat.get(flat_position)?;
    let (row, _) = position(rows, index)?;
    Some(GridTarget {
        index,
        top: rows[row].top,
        height: rows[row].height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GridNavigationKey;

    fn row(top: f32, height: f32, items: &[i32]) -> GridRow {
        GridRow {
            header: false,
            items: items.to_vec(),
            top,
            height,
        }
    }

    fn header(top: f32, height: f32) -> GridRow {
        GridRow {
            header: true,
            items: Vec::new(),
            top,
            height,
        }
    }

    fn grid() -> Vec<GridRow> {
        vec![
            header(0.0, 28.0),
            row(28.0, 100.0, &[1, 2, 3]),
            row(128.0, 100.0, &[4, 5]),
            header(228.0, 28.0),
            row(256.0, 100.0, &[6, 7, 8]),
            row(356.0, 100.0, &[9]),
        ]
    }

    fn index(rows: &[GridRow], current: Option<i32>, key: GridNavigationKey, viewport_height: f32) -> Option<i32> {
        target(rows, current, key, viewport_height).map(|target| target.index)
    }

    #[test]
    fn home_and_end_select_the_first_and_last_tile() {
        let rows = grid();
        assert_eq!(index(&rows, Some(5), GridNavigationKey::Home, 200.0), Some(1));
        assert_eq!(index(&rows, Some(5), GridNavigationKey::End, 200.0), Some(9));
    }

    #[test]
    fn a_move_without_focus_starts_from_the_first_tile() {
        let rows = grid();
        assert_eq!(index(&rows, None, GridNavigationKey::Home, 200.0), Some(1));
        assert_eq!(index(&rows, None, GridNavigationKey::End, 200.0), Some(9));
        assert_eq!(index(&rows, None, GridNavigationKey::Up, 200.0), Some(1));
        assert_eq!(index(&rows, None, GridNavigationKey::Left, 200.0), Some(1));
        assert_eq!(index(&rows, None, GridNavigationKey::Down, 200.0), Some(4));
        assert_eq!(index(&rows, None, GridNavigationKey::Right, 200.0), Some(2));
        assert_eq!(index(&rows, None, GridNavigationKey::PageUp, 200.0), Some(1));
        assert_eq!(index(&rows, None, GridNavigationKey::PageDown, 200.0), Some(6));
    }

    #[test]
    fn vertical_moves_keep_the_column_and_clamp_to_shorter_rows() {
        let rows = grid();
        assert_eq!(index(&rows, Some(2), GridNavigationKey::Down, 200.0), Some(5));
        assert_eq!(index(&rows, Some(3), GridNavigationKey::Down, 200.0), Some(5));
        assert_eq!(index(&rows, Some(5), GridNavigationKey::Up, 200.0), Some(2));
        assert_eq!(index(&rows, Some(6), GridNavigationKey::Down, 200.0), Some(9));
        assert_eq!(index(&rows, Some(9), GridNavigationKey::Down, 200.0), Some(9));
    }

    #[test]
    fn horizontal_moves_cross_group_headers() {
        let rows = grid();
        assert_eq!(index(&rows, Some(3), GridNavigationKey::Right, 200.0), Some(4));
        assert_eq!(index(&rows, Some(5), GridNavigationKey::Right, 200.0), Some(6));
        assert_eq!(index(&rows, Some(6), GridNavigationKey::Left, 200.0), Some(5));
        assert_eq!(index(&rows, Some(1), GridNavigationKey::Left, 200.0), Some(1));
        assert_eq!(index(&rows, Some(9), GridNavigationKey::Right, 200.0), Some(9));
    }

    #[test]
    fn page_moves_follow_the_viewport_height() {
        let rows = grid();
        assert_eq!(index(&rows, Some(1), GridNavigationKey::PageDown, 200.0), Some(6));
        assert_eq!(index(&rows, Some(6), GridNavigationKey::PageUp, 200.0), Some(1));
        assert_eq!(index(&rows, Some(6), GridNavigationKey::PageDown, 200.0), Some(9));
        assert_eq!(index(&rows, Some(9), GridNavigationKey::PageUp, 200.0), Some(4));
    }

    #[test]
    fn target_reports_the_focused_row_geometry() {
        let rows = grid();
        let target = target(&rows, Some(1), GridNavigationKey::PageDown, 200.0).expect("target");
        assert_eq!(target.index, 6);
        assert!((target.top - 256.0).abs() < f32::EPSILON);
        assert!((target.height - 100.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_stale_current_index_falls_back_to_the_first_tile() {
        let rows = grid();
        assert_eq!(index(&rows, Some(999), GridNavigationKey::Right, 200.0), Some(2));
    }

    #[test]
    fn an_empty_grid_has_no_target() {
        assert_eq!(index(&[], None, GridNavigationKey::Home, 200.0), None);
        assert_eq!(index(&[header(0.0, 28.0)], None, GridNavigationKey::End, 200.0), None);
    }
}
