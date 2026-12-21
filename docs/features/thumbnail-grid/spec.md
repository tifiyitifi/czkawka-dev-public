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
- Removing marked files keeps the first visible group at the same viewport position; a removed group
  leaves its slot to the next group instead of jumping to a later part of the result.
- A refresh that keeps most rows (an archive removal) updates the live model by row identity:
  removed rows raise one remove event, kept rows are only rewritten when their content changed and
  their decoded thumbnails stay in place. The focused tile survives while its row exists.
- Each tab keeps its own grid scroll offset; a hidden or inactive grid never changes the visible
  grid's offset.
- A rebuild that keeps the same results (list/grid switch, thumbnail size, pane width or language)
  keeps the focused tile at the same viewport position, or the first visible group when no tile is
  focused or visible.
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
