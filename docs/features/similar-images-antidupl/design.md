# Similar Images (AntiDupl) - design

## Pipeline

1. `DirTraversalBuilder` collects supported images with the shared extension, size, exclusion
   and hard-link filters.
2. `scan_images` loads the cache and computes a signature for every new or changed file:
   grayscale, resize to 256x256, repeated 2x2 reduction to 32x32, then a 4x4 block average.
3. `find_similar_images` queries a BK-tree of 4x4 signatures with a true Euclidean distance.
   Each candidate is verified against the full 32x32 signature.
4. A disjoint-set union builds connected components. Empty groups and groups with one member
   are dropped.
5. Krokiet converts each group into the same synthetic header plus item rows used by Similar
   Images.

## Data model

```text
SimilarImagesAntiDuplEntry
  path, size, width, height, modified_date
  side, pixels (side*side), fast (16 bytes)
  pixel_hash
  difference (basis points)

SimilarImagesAntiDupl
  common_data, information, params
  images_to_check, entries, groups
```

The cache stores the signature bytes and is keyed by path, size and modification date. A
separate cache filename includes the reduced side and resize filter.

## Comparison

`difference_percent` computes `sqrt(sum((a-b)^2) / (255^2 * n)) * 100`. Identical pixels return
zero. The 4x4 prefilter uses `floor(sqrt(16 * threshold_per_pixel))` as the BK-tree radius, a
safe upper bound for the full-signature threshold. Aspect ratios use AntiDupl's 32-step ratio
code and a one-step tolerance.

Rotation and mirror variants are generated from the 32x32 pixels before computing their 4x4
signature. The BV-tree stores canonical signatures only, so a transformed query still finds
the canonical candidate.

## Path groups

The editor assigns every included path to a group or to the ungrouped section. The core receives
the groups and the per-path rules through `set_path_config`; it resolves each file with the
longest matching path prefix and then checks a pair with two independent axes:

| Axis | Same side | Condition |
| --- | --- | --- |
| group | same group | the group must not be `InterOnly` |
| group | different groups | neither side may be `IntraOnly` |
| folder | same direct folder | neither side may use `NoSameFolder` |
| folder | different folders | neither side may use `SameFolderOnly` |

A pair is compared only when both axes allow it. Ungrouped paths have no group constraint, so
without a configuration the result is the previous behaviour.

The recursion flag is resolved per root before the traversal starts. `DirTraversalBuilder`
accepts a root-to-flag map (`// fork: similar-images-antidupl`); a non-recursive root is read
one level deep and its subfolders are not queued. `optimize_directories` keeps nested included
paths when the feature has a configuration, because collapsing them would lose the inner path's
own rule.

The editor keeps its rows in `AntiDuplState.path_rows` while it is open and writes the
configuration only on Apply, so Cancel is free. Drag and drop uses `DragArea`/`DropArea`; the
winit backend has no native drag, so Slint uses its in-window drag. The move control is the
keyboard- and fallback-friendly equivalent.

Selection in the editor is a single layer: the `selected` flag on a path row is the target of
every bulk action, and the three per-path checkboxes stay rules rather than marks. The pure
functions in `path_selection.rs` implement plain/Ctrl/Shift clicks, group clicks and marquee
selection; the anchor is the selected path string so row reordering cannot invalidate it.
Rows share a 34px height (`PATH_ROW_HEIGHT_PX`), which lets the marquee map pointer pixels to a
row index without reading the list scroll offset. A 24px grip in the former left padding owns
the `DragArea`, so dragging elsewhere on a row can draw the rectangle. The right-click menu is a
separate component with a second stage for the group list.

Saved configurations live in `antidupl_path_configs.json` in the config folder and store the
included, excluded and referenced paths plus the group configuration. The id is an FNV-1a hash
of the serialized payload, so an identical scan only refreshes its timestamps. The list is kept
in most-recently-used order and capped by the tool setting.

## Grid and thumbnails

The grid lives in `features/thumbnail_grid` and is shared with Similar Images and Images with QR
Codes; see `docs/features/thumbnail-grid/`. The active tab selects the result model and the
path/name columns, so the AntiDupl tab keeps the same tile behaviour without owning the cache.

The result model stays a flat list of header and item rows; the list table and the grid both
read it, so selection, the comparison page and the `1-6` actions need no second code path.

`grid::rebuild` projects the flat rows into `ThumbnailGridRow` entries:

- one header row per result group with `Group N - X files (Y)`;
- tile rows chunked by the column count derived from the viewport width and the thumbnail size.

`thumbnails::request` is called from each tile's `init`. Two worker threads decode through
`czkawka_core::common::image::get_dynamic_image_from_path`, which is the same path the large
preview uses and therefore supports WebP, AVIF, JXL, HEIC and RAW. Results are converted to
`slint::Image` on the UI thread and stored in an image model aligned with the flat rows.

The cache is keyed by path, size and modification time, keeps at most 400 images and 64 MB, and
remembers failed decodes so a corrupt file is not retried on every scroll. A generation counter
drops results that belong to an older scan, and the path is re-checked before an image is
written into a row.

## Comparison page

The AntiDupl tab replaces the shared overlay's normal layout with a feature-owned full-size
page (`compare.slint`). The shared overlay still owns the loading state, cancellation, full
image loading and the group-navigation callbacks.

The horizontal layout is the default: a toolbar, two image panes with a caption line each, a
single-row 1-6 action bar and the bottom pane. Undo and the load status live in a 24 px strip at
the bottom. A row splitter between the image block and the bottom pane changes
`similar_images_antidupl_compare_image_share` (default 0.65), so the table can grow and the action
bar moves up. The vertical layout keeps the same toolbar, stacks the two image panes in a 38
percent left column and puts the table on the right.

`compare::cache` builds the group list from the display groups after a scan, history load or
result-changing action. It stores each group's header row, size, folder and per-file comparison
metadata; the current group's `C(n,2)` rows are still generated on open. The
`similar_images_antidupl_prepare_compare_groups` setting (default on) decides whether the scan
prepares this cache immediately or the first comparison open builds it. The group list is a
projection of that cache, so switching groups never scans the whole result model.

A double-click from the result list sets the bottom view to All groups before opening the page.
Each group switch replaces `compare_images` and the pair rows without touching
`GuiState.compare_loading`, so only the two image panes show a loading state. The page keeps its
toolbar, group list and pair table interactive while the pair decoder runs.

The bottom pane has two views. Pairs is the current group's `C(n,2)` table; All groups is a list of
every group in the scan. `compare::rebuild_groups` scans the flat model once and records the group
index, header row index, file count, common folder and total size; clicking a row calls
`connect_compare::open_compare_group`, which reuses `open_group`.

`compare::rebuild_pairs` runs after `open_group` fills `GuiState.compare_images`. It takes the
per-file difference from the table's formatted percentage, the pixel count from the dimensions
column and the byte size from the file metadata, builds every `C(n,2)` combination, sorts by the
larger of the two stored differences, and writes `AntiDuplPairRow` entries. The larger size and
resolution of a pair are flagged and rendered green, the smaller red. The pair table is a
`ListView`, so a 39-file group renders 741 rows without instantiating them all.

Clicking a row calls `connect_compare::set_compare_pair`, which sets both indices and starts a
background load of the two full images. The selected row is tracked by matching the left/right
indices, so swapping the pair keeps the highlight on the same combination. Previous/next pair
buttons and the arrow keys move through the same model.

The vertical table renders each pair as two rows inside one list item, matching AntiDupl's
"table of vertical pairs". The mode toggle writes
`similar_images_antidupl_compare_vertical`, which is persisted with the preset settings.

## Keyboard, tooltips and loading

The page owns a `FocusScope` around its whole content, so a focused toolbar button still lets
unhandled keys bubble to the page handler. `1` to `6`, `Ctrl+Z` and `Esc` keep the AntiDupl
meaning. Arrows move one pair, or one group while All groups is shown; PageUp/PageDown move ten,
Home/End jump to the first/last entry, and Ctrl+arrow keys jump groups from either view. Enter
opens the current image in Pairs and reloads the current group in All groups. The pair table and
the group list write `content-y` to keep the selected row visible, the same technique as the
upstream selectable table.

The 1-6 buttons, the previous/next pair buttons, Undo, the image panes and the position line
carry tooltips; a Keys button opens an in-page card with the whole key map. The bottom strip shows the current
`Group X / Y, pair N / M` and offers open-both-images, open-both-folders and copy-paths actions.

`open_group` keeps a per-load generation counter and cancels the previous token before starting.
Every event-loop update compares the generation first, so a slow older group cannot replace a
newer one. Pair image decoding runs through `compare::loader`, one worker thread with a
latest-request-wins channel. The worker drains queued requests, checks the shared generation
before and after each decode, and verifies the current left/right indices before applying the
images. It rejects images above 80 megapixels and logs the decode failure instead of terminating
the process. Rapidly switching groups therefore never starts one decoder per switch.

Diff, split and overlay are reimplemented in the feature page because the shared layout is
covered. They reuse `GuiState.compare_diff_image`, the shared image properties and the existing
`compare_compute_diff` callback. The `Info` button is dropped: each image pane always shows its
name, folder, dimensions, size and difference.

After a delete, rename or ignore, the action service calls
`connect_compare::reopen_after_action`. It looks for the surviving path's group, falls back to
the first group at or after the old header index, and closes the overlay only when no group is
left. This keeps the page open while a group is being worked through.

The action icons are copied from AntiDupl.NET (MIT) and live under `krokiet/icons/antidupl/`
with their licence notice. The 48x32 horizontal and 32x32 vertical variants are selected by the
layout mode.

## Result refresh after an action

A staged delete, undo, redo, rename or ignore mutates the tool's groups and then calls
`actions::helpers::rebuild_model`. It rebuilds the rows exactly as a scan would, keeps the
checkbox and focus of a surviving row by identity (directory plus file name) and diffs the old
and new key sequences with `rows_diff`. Removals, insertions and content changes are replayed on
the live `VecModel`, and the shared thumbnail model is spliced with the same operations, so an
untouched tile keeps its decoded image instead of reloading. The visible group is captured and
restored around the patch. When a column sort ordered the live model differently, the diff would
move every row; that case replaces the model and resets the thumbnails as before. The same
replacement runs when the live model is not a `VecModel`.

## History

A completed scan writes `history/similar_images_antidupl/<timestamp>.json` next to the
executable (cache folder fallback when the executable folder is read-only). The file stores the
scan settings, the result info and the groups, but not the `pixels`/`fast` signature byte arrays:
display, delete, rename, ignore and undo only need the path, size, dimensions, modification date
and difference.

`index.json` keeps the list metadata. It is rewritten atomically with each history file and is
rebuilt from the history files if it is missing or invalid. The retention count (default 10) is
configurable; the oldest files are deleted when the limit is lowered or a new scan is written.

Loading validates the schema, drops paths that no longer exist and groups with fewer than two
surviving files, then calls `SimilarImagesAntiDupl::set_loaded_groups` so the normal actions keep
working. Deleting, renaming or ignoring files rewrites the current history entry.

The Re-run action restores the stored scan settings and included/excluded paths into the UI and
starts a normal scan. Loading or re-running asks for confirmation when the undo stack still has
staged deletes, and finalizes them before the current result is replaced.

## Undo and data safety

The compare actions never call the permanent delete path.

- A delete plans the affected paths, writes a journal entry, renames the original to a unique
  `*.czkdel` sibling, then removes the rows from the in-memory result.
- The undo entry stores the staged files and the touched groups. `Ctrl+Z` renames the files back
  and restores the groups.
- The journal is written before each rename. On startup, staged files are restored before the
  UI is shown.
- The undo stack keeps the last 20 entries. When it overflows, the oldest entry is finalized by
  renaming it back to its original name when possible and moving it to the system trash.
- Normal shutdown finalizes the remaining entries. A failed finalization stays in the journal
  and is restored on the next start.
- A partial undo keeps the failed staged files in the undo stack and reports the errors.
- `5` ignores the current group in memory only. It is undoable through the same stack.
- `4` and `6` only rename in the same folder. Cross-folder move-and-rename is deliberately
  rejected in the first version.

The staging file is visible in the source folder. This is the price of a same-volume atomic
rename and in-application undo.

## Redo

`UndoState` keeps an `undo` and a `redo` stack. A successful new action clears `redo`; a complete
undo moves its entry to `redo`; a complete redo moves it back. A partial undo stays on the undo
stack and never enters redo. A partial redo keeps the failed paths on the redo stack, records the
successful subset as a new undo entry and reports every error. The redo stack is session-only:
the journal stores staged files, and a restart therefore starts with an empty redo stack.
`finalize_pending`, history load and re-run clear the redo stack because they finalize the undo
entries.

Redo reuses the same staging and rename helpers as the original action. A delete redo stages the
restored original paths again, a rename redo checks that the old name exists and the new one does
not, and an ignore redo writes the stored pair back to the ignore file and re-applies the group
filter.

## Action hotkeys

Only the six file action keys are configurable. Navigation, `Esc`, `Enter`, `Tab`, `Ctrl+Z`,
`Ctrl+Y`, `Ctrl+A`, `Ctrl+C`, `0`, Backspace and Delete stay reserved, matching AntiDupl's
reserved-key row. The map is serialized into one preset string with stable action ids:

```text
delete_left=1;delete_right=2;delete_both=3;replace_right=4;ignore_pair=5;replace_left=6
```

An empty value unbinds an action. Invalid or duplicate entries fall back to defaults instead of
breaking the map. The editor is the `AntiDuplHotkeys` card: clicking a row captures the next
chord, Delete clears it, Esc cancels, and Reset restores the defaults. A conflict is shown on the
row and in the card footer, and the map is not changed. `compare_keys.slint` still owns the fixed
navigation chain; it asks the Rust resolver for an action before falling through to that chain.
While the editor is open the page only calls `hotkey_key`, so action dispatch is unreachable. The
editor backdrop ignores clicks inside the card and waits one timer tick before accepting a
backdrop click, so opening the card or clicking a row cannot close it.

Slint exposes the event as text plus modifier flags, so a configured key is layout-dependent.
Shifted digit symbols are normalized back to the digit for the common layouts.

## Zoom and pan

`AntiDuplState` carries `compare_zoom`, `compare_pan_x` and `compare_pan_y`. The pan is
normalized by the drawn image size, so both panes can read the same value even when their
resolutions differ. Each pane computes the fitted rectangle from the decoded image size, scales
it by the zoom, centers it and adds the clamped pan.

The wheel zooms from 1x to 8x in 1.15 steps. A left-button drag moves the image by the pointer
delta divided by the drawn size. A pane accepts drags only while zoom is above 1x. `0` and the
percentage button reset the view. A pair, group, layout or diff/split/overlay change resets it
too, so a new pair never opens cropped at the previous zoom.

## Quality metrics and details

Blockiness and blurring are computed inside `signature::build_signature` from the full grayscale
buffer that is already needed for the pixel hash. The cache version moved from 100 to 101, so old
entries miss instead of deserializing into the new fields. `SimilarImagesAntiDuplEntry` stores
both values as `Option<f32>`; an old history snapshot loads them as `None` and the UI shows `-`.

- Blockiness folds the absolute row and column gradients into eight lanes and compares the two
  strongest lanes. The smaller of the vertical and horizontal result is used, as in AntiDupl.
- Blurring builds a 2x2 pyramid, histograms the absolute second derivative at each level and
  finds the radius where the quantile crosses the range-dependent threshold.

When the pair selected by the initial `0/1` indices is hidden, `open_group` calls
`set_compare_pair` with the first row of the filtered pair model, so the page never shows an
ignored pair as the current selection.

Krokiet keeps a path-keyed quality map filled from the scan groups or a loaded history. Path keys
normalize `/` and `\` and lowercase the result on Windows. A lookup checks the file size and
modification time, so a replaced file does not inherit stale values.
The image captions show `Block` and `Blur`; the Details card shows difference, size, dimensions,
pixels, blockiness, blurring and modified time. The recommendation follows AntiDupl's order:
identical difference keeps the larger file (then the newer one); otherwise a side that is at
least as large, at least as many pixels and no more blocky is recommended. Conflicting metrics
produce no recommendation.

## Persistent ignored pairs

`ignore.rs` writes `antidupl_ignored.json` to the config folder. The file has a version, a list of
pairs sorted by normalized path, and each side stores the path, size and modification time. On
Windows path keys are lowercased. A stored entry is active only while both files still match the
recorded metadata; otherwise it is ignored until the user removes it.

`5` now ignores the current pair instead of the whole group. The action writes the file and then
rebuilds the result rows. The tool keeps every scanned group; `rows_from_groups` filters for
display with `has_visible_pair`, so a two-file group or a larger group whose every pair is
ignored disappears from the list, while a larger group with a remaining pair stays. Groups above
128 files are kept without the all-pairs check to avoid an O(n^2) filter. `build_pairs` filters
the ignored combination out of the pair table. Undo removes the file entry, saves and
rebuilds the rows. Redo writes the entry again. Because the tool still has the original groups,
the Clear ignored pairs button restores everything without a rescan.

## Checked-row batch delete

The generic toolbar Delete/Trash used to call the permanent `ModelProcessor` path. For the
AntiDupl tab, `connect_delete.rs` now routes both buttons to `actions::delete_checked`. It reads
the checked, non-header rows, resolves the path and name columns, deduplicates the paths, stages
them all in one `stage_delete_paths` call and records one `UndoEntry::Delete`. The dry-run
setting is honoured and the status reports partial failures. The generic path remains unchanged
for every other tab.

## UI slice

- `krokiet/src/features/similar_images_antidupl/` owns scanning, row conversion, the comparison
  pair model, the action service and the undo journal.
- `krokiet/ui/features/similar_images_antidupl/` owns the result list toolbar, the comparison
  page, its pair table and action bar, and the feature globals.
- The upstream comparison overlay gains one import and one conditional full-size page. The page
  owns its FocusScope, so the upstream overlay keeps its original keyboard handling for Similar
  Images.

## Invariants

- A staged file is always in the same directory as its original.
- The journal contains every staged file before the rename that could orphan it.
- Undo never overwrites an existing original path.
- Stopping a scan never stages or deletes a file.
- The AntiDupl tab never writes into the Similar Images result model.
