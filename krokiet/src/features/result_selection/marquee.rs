use std::collections::BTreeSet;

use slint::Model;

use crate::ThumbnailGridRow;

pub(crate) const TILE_EXTRA_WIDTH: u32 = 16;
pub(crate) const TILE_SPACING: u32 = 8;
pub(crate) const GRID_PADDING: u32 = 8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MarqueeRect {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl MarqueeRect {
    fn bounds(self) -> (f32, f32, f32, f32) {
        (self.x1.min(self.x2), self.y1.min(self.y2), self.x1.max(self.x2), self.y1.max(self.y2))
    }
}

fn overlaps(first_start: f32, first_end: f32, second_start: f32, second_end: f32) -> bool {
    first_start < second_end && second_start < first_end
}

/// Model indices whose tile intersects the marquee rectangle.
pub(crate) fn grid_indices_in_rect(rows: &[ThumbnailGridRow], tile_size: u32, rect: MarqueeRect) -> BTreeSet<usize> {
    let (left, top, right, bottom) = rect.bounds();
    let tile_width = (tile_size + TILE_EXTRA_WIDTH) as f32;
    let cell_width = tile_width + TILE_SPACING as f32;
    let mut indices = BTreeSet::new();

    for row in rows.iter().filter(|row| !row.header) {
        let row_top = row.top;
        let row_bottom = row.top + row.height;
        if !overlaps(top, bottom, row_top, row_bottom) {
            continue;
        }
        for (slot, model_index) in row.items.iter().enumerate() {
            let tile_left = GRID_PADDING as f32 + slot as f32 * cell_width;
            let tile_right = tile_left + tile_width;
            if overlaps(left, right, tile_left, tile_right) && model_index >= 0 {
                indices.insert(model_index as usize);
            }
        }
    }

    indices
}

#[cfg(test)]
mod tests {
    use slint::{ModelRc, VecModel};

    use super::*;

    fn row(header: bool, items: &[i32], top: f32, height: f32) -> ThumbnailGridRow {
        ThumbnailGridRow {
            header,
            text: "".into(),
            subtext: "".into(),
            items: ModelRc::new(VecModel::from(items.to_vec())),
            top,
            height,
            header_index: -1,
        }
    }

    fn rows() -> Vec<ThumbnailGridRow> {
        vec![row(true, &[], 0.0, 28.0), row(false, &[1, 2, 3], 28.0, 174.0), row(false, &[4, 5], 202.0, 174.0)]
    }

    fn rect(x1: f32, y1: f32, x2: f32, y2: f32) -> MarqueeRect {
        MarqueeRect { x1, y1, x2, y2 }
    }

    #[test]
    fn a_full_width_band_selects_every_tile_in_the_covered_rows() {
        let indices = grid_indices_in_rect(&rows(), 128, rect(0.0, 30.0, 2000.0, 201.0));
        assert_eq!(indices, [1, 2, 3].into_iter().collect::<BTreeSet<_>>());
    }

    #[test]
    fn a_narrow_band_selects_only_the_intersecting_tiles() {
        // 128px tiles plus 16px extra width and 8px spacing: columns start at 8, 160, 312.
        let indices = grid_indices_in_rect(&rows(), 128, rect(160.0, 30.0, 170.0, 60.0));
        assert_eq!(indices, [2].into_iter().collect::<BTreeSet<_>>());
    }

    #[test]
    fn a_reversed_drag_selects_the_same_tiles() {
        let forward = grid_indices_in_rect(&rows(), 128, rect(0.0, 30.0, 2000.0, 205.0));
        let backward = grid_indices_in_rect(&rows(), 128, rect(2000.0, 205.0, 0.0, 30.0));
        assert_eq!(forward, backward);
    }

    #[test]
    fn an_empty_band_selects_nothing() {
        assert!(grid_indices_in_rect(&rows(), 128, rect(0.0, 0.0, 0.0, 0.0)).is_empty());
    }
}
