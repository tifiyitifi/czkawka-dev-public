# Thumbnail grid - requirements

## Purpose

Give the grouped image tabs the same browsable thumbnail view without copying the AntiDupl cache
or projection code into each tab.

## Behaviour

- The grid shows one group header per result group and a wrapped row of tiles per group.
- Tiles fit the visible width: the last column is never clipped by the pane edge.
- A tile is a checkbox, the thumbnail and the file name of the active tool, not a fixed string
  column.
- In Images with QR Codes the group header shows the decoded payload on a second line.
- A details strip below the grid shows the hovered or clicked tile: name, path, metadata and, in
  QR mode, the payload. Rebuilding the rows clears it or follows the focused row.
- The grid is keyboard navigable: Home/End select the first/last tile, PageUp/PageDown move by one
  viewport, arrows move one tile row vertically or one tile horizontally, and group headers are
  skipped. With no highlight the first tile is the starting point. The focused tile is scrolled
  into view and its preview and details follow, without changing checkboxes.
- A hidden or empty grid ignores navigation keys.
- Thumbnails are requested per visible tile, decoded by two worker threads and kept in a bounded
  LRU cache. Failed decodes are remembered so they are not retried in a loop.
- Changing the thumbnail size clears the cache and rebuilds the tile rows.
- Removing marked files keeps the reader at the nearest surviving row: the first visible tile
  row keeps its viewport offset while any of its images survives, otherwise the nearest surviving
  row before the viewport is shown at the top, with the nearest row after it as the last fallback.
  The view is never repositioned by group ordinal.
- The list view follows the same rule: its first visible row keeps its row offset, or the list
  scrolls to the nearest surviving row before the viewport instead of keeping a stale pixel offset.
- The anchor keeps at most 4096 keys before and after the viewport (`ANCHOR_FALLBACK_KEYS`). If one
  removal deletes the anchored row and more than 4096 rows above the viewport, the view falls back
  to the nearest surviving row after the viewport instead of searching older rows farther up.
- A refresh that keeps most rows (an archive removal) updates the live model by row identity:
  removed rows raise one remove event, kept rows are only rewritten when their content changed and
  their decoded thumbnails stay in place. The focused tile survives while its row exists.
- Each tab keeps its own list and grid scroll offset; a hidden or inactive view never changes the
  visible view's offset.
- A rebuild that keeps the same results (list/grid switch, thumbnail size, pane width or language)
  keeps the focused tile at the same viewport position, or the first visible tile row when no tile
  is focused or visible.
- With the preview visible on the three image tabs, a locate button scrolls the list or grid back
  to the previewed row and leaves it as the keyboard position, without changing checkboxes or the
  preview.
- Each tab remembers its own list/grid choice and exposes the shared thumbnail size slider in its
  tool settings.
- Switching tabs or finishing a scan rebuilds the rows for the newly active tool.
- The hidden view (list or grid) takes no layout space, so the visible view fills the result pane.

## Non-goals

- Pagination of the projected rows. The projection is one linear pass; if a scan exceeds roughly
  20k files the projection moves to a background pass before paging is considered.
- Video frame thumbnails and mixed-type duplicate groups.
- Persistent failures as user-visible errors; a failed tile simply stays blank.
