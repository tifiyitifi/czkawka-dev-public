# Thumbnail grid

The shared grouped thumbnail grid used by every image result tab: Similar Images, Similar Images
(AntiDupl) and Images with QR Codes. It owns the thumbnail decoder, the LRU cache and the
flat-to-grouped row projection, so a tab only has to mount `ThumbnailGrid` and expose a
list/grid switch.

## Scope

- One visible grid at a time; the tab is selected from `GuiState.active_tab`.
- Grouped results only (a header row followed by its files).
- Keyboard navigation uses the same Home/End/Page/arrow keys as the result list.
- Thumbnails decode lazily, only for tiles the user sees.
- AntiDupl keeps its own compare page, actions and history; this feature only covers the result
  grid.

## Code map

```text
krokiet/src/features/thumbnail_grid/
  mod.rs          active tool, model and path column mapping, refresh hooks
  details.rs      tile details and QR group header text
  thumbnails.rs   worker threads, LRU byte cache, negative cache, generation guard, row splicing
  rows_diff.rs    row identity and the diff replayed on the result and thumbnail models
  grid.rs         flat rows -> grouped grid rows, tile clicks, column fit
  keyboard.rs     first/last, row/tile, page and no-focus navigation math
  viewport.rs     row/focus anchor across a rebuild for grid and list, plus locate scrolling
  list_anchor.rs  bounded list anchor capture and restore shared by the result tables
  locate.rs       preview path -> result row and the locate dispatch
krokiet/ui/features/thumbnail_grid/
  state.slint     ThumbnailGridState and ThumbnailGridCallabler globals
  grid.slint      the grouped grid component
  similar_images_list.slint  list/grid switch for Similar Images
krokiet/ui/features/images_with_qr/list.slint  list/grid switch for QR results
docs/features/thumbnail-grid/
```

## Upstream seams

- `krokiet/src/features/mod.rs`
- `krokiet/src/main.rs`
- `krokiet/src/connect_tab_changed.rs`
- `krokiet/src/connect_scan.rs`
- `krokiet/src/connect_translation.rs`
- `krokiet/src/connect_sort.rs`
- `krokiet/src/connect_row_selection/context_menu.rs`
- `krokiet/src/model_operations/model_processor.rs`
- `krokiet/ui/main_window.slint`
- `krokiet/ui/components/selectable_tree_view.slint`
- `krokiet/ui/globals/gui_state.slint`
- `krokiet/ui/screens/main_lists.slint`
- `krokiet/ui/screens/tool_settings.slint`
- `krokiet/src/settings/model.rs`
- `krokiet/ui/globals/settings.slint`

The grid reuses `antidupl_view_list_text` and `antidupl_view_grid_text` from the AntiDupl slice,
so `krokiet/i18n/en/krokiet.ftl` is not a separate thumbnail-grid seam.

## Reading order

`rules.md` first for the behaviour contract, then `spec.md`.
