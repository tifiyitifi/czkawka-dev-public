# Similar Images (AntiDupl)

Status: implemented for the Windows Krokiet desktop build.

The tool scans the selected image files with an AntiDupl-style reduced-grayscale comparison,
shows the result as Similar Images groups, and opens the existing comparison overlay with
AntiDupl-style action keys. File removals are staged in a temporary file next to the original
and can be undone in the application.

## Scope

- A separate `Similar Images (AntiDupl)` tab with the same result columns as Similar Images.
- A list/grid toggle. The grid shows DPC-style group headers and wrapped thumbnails with a
  checkbox and the file name under each tile.
- Thumbnails are decoded by `czkawka_core`, so WebP, AVIF, JXL and HEIC files render like any
  other image; the table stays text-only.
- Configurable thumbnail size (64-256 px) and an LRU thumbnail cache whose memory use is shown
  in the settings panel.
- 32x32 grayscale signatures, a 4x4 block prefilter and a squared-difference threshold.
- Optional rotation and mirror detection.
- Double-click on a result row opens the AntiDupl comparison page on the All groups list, with
  the double-clicked group highlighted. The Compare button keeps the current bottom view.
- The pair table lists every two-image combination of the current group, sorted by difference.
  Clicking a row loads that pair; previous/next pair buttons and the arrow keys move through the
  same list. PageUp/PageDown, Home/End and automatic row scrolling match the main result table.
- The bottom pane also lists every scanned group with its folder. Arrow keys load the adjacent
  group immediately, Ctrl+arrow keys jump groups from either view, and the current group stays
  visible.
- Switching groups or pairs refreshes only the two image panes; the page keeps its toolbar, group
  list and pair table visible, and one background worker decodes the newest requested pair. A
  stale request is dropped before it can upload an image or replace a newer one.
- Group data is prepared after a scan by default. The tool setting can defer that work to the
  first comparison open. The cache stores group positions, sizes and per-file metadata, not every
  pair combination.
- The strip below the table shows `Group X / Y, pair N / M`, offers open-both-images,
  open-both-folders and copy-paths actions, and a Keys button opens the key map. Every 1-6 button
  has a tooltip with its action and key.
- The larger file size and resolution are green, the smaller are red, in both the image captions
  and the pair table. Double-clicking an image opens it in the system viewer.
- A vertical mode stacks the images in a left preview and shows a two-row-per-pair table on the
  right. The chosen mode is persisted.
- Keys `1` to `6` act on the current pair, using AntiDupl's order:
  - `1` delete left, `2` delete right, `3` delete both;
  - `4` replace the right image by the left, `6` replace the left image by the right;
  - `5` ignore the current pair and persist the decision.
- The six action keys are configurable from the Keys card. Duplicate and reserved keys are
  rejected, and the choice is saved with the preset.
- `Esc` closes the comparison page. Delete, rename and ignore keep the page open while the group
  has at least two files, then move to the next group.
- `Ctrl+Z` and the Undo button undo the last action; `Ctrl+Y` and Redo repeat it. A new action
  clears the redo stack, and redo is session-only.
- Deletes are staged as `*.czkdel` files and finalized into the system trash on exit or when
  the undo history overflows.
- Checking result rows and pressing Delete or Trash uses the same staged path for all checked
  files, with one undo entry for the whole batch.
- The image panes zoom with the mouse wheel and pan with drag. Both panes share one zoom and one
  pan position; `0` or the percentage button resets them. Pair, group and layout changes reset
  the view.
- Blockiness and blurring are computed during the scan with AntiDupl's algorithms, stored in the
  cache and the history snapshot, and shown in the image captions.
- The Details card lists difference, size, dimensions, pixels, blockiness, blurring and modified
  time for the current pair, and recommends the file to keep when one side is at least as good on
  size, resolution and blockiness.
- Ignored pairs are stored in `antidupl_ignored.json` in the config folder. Matching validates
  the file size and modification time, undo removes the entry again, and the settings panel can
  clear the whole list.
- A path-group editor configures how included paths are compared. Each path belongs to a group or
  to the ungrouped section, and a group is either unrestricted, only compared inside itself or
  only compared with other groups. Path rows also carry two mutually exclusive folder rules
  (only the same direct folder, or not the same direct folder) and a per-path recursion flag.
  Path rows can be selected with click, Ctrl+click, Shift+click or a drag rectangle, moved by
  their grip or the selected-row control, and edited in bulk through the right-click menu.
- Every scan records the included and excluded paths together with the group rules in
  `antidupl_path_configs.json` in the config folder. Identical configurations are deduplicated,
  the newest 50 are kept by default (configurable in the tool settings), and a saved
  configuration can be loaded, renamed or deleted without starting a scan.
- Completed scans are saved under `<exe>/history/similar_images_antidupl/` (falling back to the
  cache folder when the executable folder is not writable). The last 10 scans are kept by
  default, the count is configurable, and the settings panel shows the current and projected
  disk use.
- The History popup lists each scan with its time, groups, files, duration, disk size, roots and
  settings summary. A scan can be loaded, deleted or re-run with its stored settings.
- Show in file manager locates a result in the file manager: Windows selects the image and other
  platforms open its folder; a missing image falls back to its folder.

## Non-goals

- A GTK, CLI or Android entry point.
- AntiDupl defect categories beyond blockiness and blurring, such as a missing JPEG end marker.
- AntiDupl Deep/ONNX verification.
- External two-image comparison tools. The feature is documented but not implemented yet.
- JP2, PSD, EMF and WMF decoding, which need native libraries not present in this build.
- Cross-folder move-and-rename in the first version.
- Persistent ignored paths. Only ignored pairs are persisted.

## Code map

```text
czkawka_core/src/tools/similar_images_antidupl/
krokiet/src/features/similar_images_antidupl/
  actions.rs      staged actions, undo/redo journal
  hotkeys.rs      configurable action keys and conflict checks
  ignore.rs       persistent ignored pairs
  quality.rs      quality map used by the captions and Details card
  scan.rs         scan thread and row conversion
  path_config.rs  persisted groups, assignments and folder rules
  path_configs_store.rs  saved path configurations, dedupe and retention
  path_groups.rs  path-group editor state, selection sync, moves, drag payload and apply
  path_group_connect.rs  editor callbacks and menu actions
  path_group_rows.rs  editor rows, config conversion and row tests
  path_selection.rs  pure click, shift, marquee and bulk-edit selection rules
  path_configs_ui.rs  saved-configuration list and load/save/delete actions
  compare.rs      group combinations, pair selection, navigation and details
  compare/cache.rs  group positions and per-file metadata prepared after a scan
  compare/loader.rs latest-request-wins pair image decoder
  history.rs      history popup, load/delete/re-run
  history_store.rs history files, index, retention and snapshots
krokiet/src/features/result_reveal/
  mod.rs          result row -> file manager target, Windows Explorer selection and fallback
  tests.rs        target resolution and fallback decisions
krokiet/src/features/thumbnail_grid/
  thumbnails.rs   lazy thumbnail decode, LRU and negative cache for image tabs
  grid.rs         flat rows -> grouped grid rows, tile clicks
krokiet/ui/features/similar_images_antidupl/
  list.slint      toolbar, list/grid switch
  compare.slint   horizontal/vertical compare page, diff/split/overlay
  compare_keys.slint   the page FocusScope and its keyboard map
  compare_help.slint   in-page key map card
  compare_hotkeys.slint action key editor
  compare_details.slint pair details and recommendation card
  compare_panes.slint  image panes, zoom/pan and the diff/split/overlay visuals
  compare_table.slint  pair table, group list and view switch
  compare_actions.slint action bar, status strip and tooltips
  history.slint   history popup
  path_groups.slint  path-group editor and saved path configurations
  path_group_menu.slint  right-click menu and its move-to-group stage
  saved_config_row.slint  saved configuration list row
  actions.slint   feature globals and structs
krokiet/ui/features/thumbnail_grid/
  grid.slint      grouped thumbnail grid shared by the image tabs
  similar_images_list.slint  list/grid switch for Similar Images
krokiet/icons/antidupl/  AntiDupl action icons (MIT, see LICENSE.md) and the fork's group-type icons
docs/features/similar-images-antidupl/
```

## Upstream seams

All seams carry a `// fork: similar-images-antidupl` marker where the language allows a
comment:

- `czkawka_core/src/tools/mod.rs`
- `czkawka_core/src/common/model.rs`
- `czkawka_core/src/common/progress_data.rs`
- `czkawka_core/src/common/cache/cleaning.rs`
- `czkawka_core/src/lib.rs`
- `czkawka_core/src/common/basic_gui_cli.rs`
- `czkawka_core/src/common/dir_traversal.rs` (per-root recursion)
- `czkawka_core/src/common/tool_data.rs` (nested-path preservation)
- `czkawka_core/src/common/directories.rs` (nested-path preservation)
- `krokiet/src/main.rs`
- `krokiet/src/features/mod.rs`
- `krokiet/src/features/result_selection/selection_ops.rs`
- `krokiet/src/connect_scan.rs`
- `krokiet/src/connect_compare.rs`
- `krokiet/src/connect_row_selection/mod.rs`
- `krokiet/src/file_actions/connect_delete.rs`
- `krokiet/src/connect_row_selection/opener.rs`
- `krokiet/src/connect_row_selection/checker.rs`
- `krokiet/src/connect_row_selection/selection.rs`
- `krokiet/src/connect_select/mod.rs`
- `krokiet/src/connect_select/custom_select.rs`
- `krokiet/src/connect_show_preview.rs`
- `krokiet/src/connect_translation.rs`
- `krokiet/src/common.rs`
- `krokiet/src/shared_models.rs`
- `krokiet/src/set_initial_scroll_list_data_indexes.rs`
- `krokiet/src/settings/mod.rs`
- `krokiet/src/settings/model.rs`
- `krokiet/ui/globals/common.slint`
- `krokiet/ui/globals/callabler.slint`
- `krokiet/ui/components/popup_context_menu.slint`
- `krokiet/ui/components/selectable_tree_view.slint`
- `krokiet/ui/features/thumbnail_grid/grid.slint`
- `krokiet/ui/globals/gui_state.slint`
- `krokiet/ui/globals/settings.slint`
- `krokiet/ui/globals/translations.slint`
- `krokiet/ui/main_window.slint`
- `krokiet/ui/popups/popup_tool_settings.slint`
- `krokiet/ui/screens/image_compare.slint`
- `krokiet/ui/screens/left_side_panel.slint`
- `krokiet/ui/screens/main_lists.slint`
- `krokiet/ui/screens/action_buttons.slint`
- `krokiet/ui/screens/tool_settings.slint`
- `krokiet/i18n/en/krokiet.ftl`

The comparison overlay itself stays upstream-owned. The feature adds a full-size page that is
mounted only for the AntiDupl tab, a FocusScope key branch and two helpers in
`connect_compare.rs` (`set_compare_pair`, `reopen_after_action`), so later upstream overlay
improvements still apply to the Similar Images tab.

## Reading order

`rules.md` first for the behaviour contract, then `spec.md`, then `design.md` and
`testing.md`.
