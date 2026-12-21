# Similar Images (AntiDupl) - specification

## Purpose

Provide an AntiDupl-style similarity scan without replacing the existing perceptual-hash
Similar Images tool. The result list stays familiar, the comparison overlay stays shared, and
the new capability is isolated in its own core tool and Krokiet feature slice.

## Requirements

1. The scan accepts the same image extensions as Similar Images, including RAW and HEIC.
2. Each image is reduced to a square grayscale signature. The default side is 32 pixels.
3. A 4x4 block prefilter narrows candidates before the full signature difference is computed.
4. The default maximum difference is 5 percent. The threshold is configurable from 0 to 50.
5. Rotation and mirror detection is optional and defaults to off.
6. Aspect-ratio control defaults to on.
7. Matching images are merged into connected-component groups and shown under a synthetic
   header row.
8. The result table columns, sorting, preview and save actions match Similar Images.
9. Double-clicking a row opens the shared comparison overlay on the All groups view with that
   row's group highlighted.
10. The overlay exposes `1` to `6` and `Ctrl+Z` while the AntiDupl tab is active.
11. Deletes are staged, undoable and finalized to trash. They are never permanent deletes.
12. A dry-run mode renders the plan without touching files.
13. The results can be shown as the text list or as a grouped thumbnail grid; the choice is
    persisted.
14. Grid thumbnails are decoded by the core image loader, including WebP, AVIF, JXL and HEIC,
    and the tile size is configurable from 64 to 256 pixels.
15. Completed scans are archived next to the executable, keeping the newest 10 by default with
    a configurable limit and a visible disk-use estimate.
16. A saved scan can be loaded (missing files are skipped), deleted, or re-run with its stored
    settings and paths.
17. The AntiDupl comparison page opens in a horizontal layout: toolbar, two large images with
    captions, a compact one-row 1-6 action bar and the pair table below. Undo and the load status
    sit in a bottom strip. The split between images and the bottom pane is draggable and its ratio
    is persisted.
18. The pair table lists every two-image combination of the current group, sorted by
    difference. Clicking a row loads that pair and highlights the row. The bottom pane can switch
    to a list of every scanned group; clicking a group loads its first pair.
19. A vertical mode stacks the two images in a left preview and shows a two-row-per-pair table
    on the right. The chosen mode is persisted.
20. `4` and `6` follow AntiDupl's replace order: `4` replaces the right image by the left, `6`
    replaces the left image by the right.
21. Delete, rename and ignore keep the comparison page open on the same group when at least two
    files remain, or move to the next group when the group disappears. `5` ignores the current
    pair, not the whole group.
22. The pair difference column is derived from the stored per-file differences of the two
    images, so it also works for history-loaded scans without re-reading pixels.
23. The 1-6 action bar, Undo and the previous/next pair buttons carry tooltips; a Keys button
    opens the keyboard map.
24. The comparison page is keyboard driven: arrow keys move one pair (or one group in the All
    groups view), PageUp/PageDown move ten, Home/End jump to the first/last entry, Ctrl+arrow
    keys jump groups from either view, Enter opens the current image (Pairs) or reloads the
    current group (All groups), and Esc closes the page.
25. The All groups list shows the common folder of each group and keeps the current group in
    view when it changes or when the view is opened.
26. The bottom strip shows the current position as `Group X / Y, pair N / M`.
27. The larger file size and resolution of a pair are green, the smaller are red, in the image
    captions and in the pair table.
28. Double-clicking an image opens it in the system viewer; the strip can open both images,
    both folders or copy both paths.
29. Loading a group or a pair is guarded by a generation counter, so rapid keyboard navigation
    never applies an older result over a newer one; pair images load off the UI thread through
    one latest-request-wins decoder, and a stale decode is dropped before it touches the UI.
50. Switching a group or pair updates only the two image panes. It does not show the full-page
    loading overlay or clear the toolbar, grouped thumbnail list and pair table.
51. Group positions, sizes and per-file comparison metadata are prepared after a scan by default.
    The tool setting can defer that preparation to the first comparison open. The cache does not
    keep every pair combination in memory.
30. `Ctrl+Y` and the Redo button repeat the last undone action. A new undoable action clears the
    redo stack, and the redo stack is not persisted across restarts.
31. The six action keys are configurable from the Keys card. The setting is persisted with the
    preset. Duplicate chords and reserved keys (navigation, `Esc`, `Enter`, `Tab`, `Ctrl+Z`,
    `Ctrl+Y`, `Ctrl+A`, `Ctrl+C`, `0`, Backspace and Delete) are rejected with a visible reason.
32. The image panes zoom with the mouse wheel from 1x to 8x and pan with the left-button drag.
    Both panes share one zoom and one normalized pan position. `0` or the percentage button resets
    the view, and a pair, group, layout or visual-mode change also resets it.
33. Blockiness and blurring are computed from the full grayscale image during the scan with
    AntiDupl's algorithms, stored in the signature cache and in the history snapshot, and shown
    in the image captions.
34. The Details card shows difference, size, dimensions, pixels, blockiness, blurring and
    modified time for the current pair. It recommends the file to keep when one side is at least
    as good on size, resolution and blockiness, and says so when no clear choice exists.
35. An ignored pair is stored in `antidupl_ignored.json` in the config folder. A stored entry is
    valid only while both paths keep the recorded size and modification time. Undo removes the
    entry and restores the group; redo writes it again. A group whose every pair is ignored is
    hidden, and a larger group keeps its other pairs. The settings panel can clear the whole list
    without a rescan.
36. Checking result rows and pressing Delete or Trash stages every checked file as a `*.czkdel`
    sibling in one batch with one undo entry. The generic permanent-delete path is not used for
    the AntiDupl tab.
37. While the Action keys card is open, no key may execute a file action. A click inside the card
    never closes it, and only Esc or Close leaves the editor.
38. When the selected pair is hidden by an ignore entry, the comparison page selects the first
    visible pair of the group and shows it as selected.
39. The tool settings expose a path-group editor over the included paths. Every included path is
    listed exactly once, under a group or under the ungrouped section. The editor is opened from
    a summary button and applied as a whole.
40. A group has a name and one of three scopes: compare anywhere, compare only inside the group,
    or compare only with other groups. The scope is shown by a distinct icon, a highlighted
    selector and a tooltip.
41. A path has two mutually exclusive folder rules, only the same direct folder and not the same
    direct folder, plus a recursion flag. Every constraint is intersected when a pair is checked,
    so an intra-only group never matches the outside and a no-same-folder path never compares
    files of its own folder.
42. The recursion flag of a path overrides the global recursive search for that path. Nested
    included paths are preserved when the path configuration is not empty, and the default for a
    path without an assignment is the global setting.
43. A path can be moved into a group by dragging its row onto the group header or by selecting
    it and using the move control. The groups and rules are persisted with the preset.
44. Every scan records the current included and excluded paths with the path configuration in a
    separate saved-configuration store in the config folder. Identical configurations are
    deduplicated, the newest are kept up to the configured limit (default 50), and a saved
    configuration can be loaded, renamed or deleted from the editor without starting a scan.
45. The editor selects path rows with a plain click, toggles them with Ctrl+click and selects a
    range with Shift+click; Ctrl+A selects all paths and Esc clears the selection. Group headers
    are never selected themselves.
46. Clicking a group header selects all paths in that group. Right-clicking a path or header opens
    a menu with select-group, select-all and clear actions, folder rules and recursion for paths,
    and move-to-group, move-out and delete actions where applicable.
47. A left-button drag starting on a path row draws a selection rectangle; every path it touches
    becomes selected and Ctrl adds to the existing selection. The grip at the left edge of a row
    is the drag-to-group handle, so moving a path and drawing a box never compete for the same
    gesture.
48. Folder rules and recursion apply to every selected path. Moving paths applies to all selected
    paths in one step and keeps them selected after the rows are rebuilt.
49. The Save confirmation names the three files written for the active tab and states that the
    complete scan result is exported, independent of which rows are checked.
50. Show in file manager selects the row's image in the file manager, or opens its folder when
    the file is gone.

## Examples

- Two copies of the same JPEG form one group with a 0.00 percent difference.
- A 90 degree rotated copy forms a group only when rotation detection is enabled.
- Pressing `1` moves the left image to `image.jpg.czkdel`; `Ctrl+Z` restores it byte for byte.
- Pressing `1` while the original path has been recreated fails the undo and keeps the staged
  file.
- Killing the process after `1` restores the staged file on the next start.
- Holding `Down` on a 741-pair group walks the images without freezing the window; the pair
  table scrolls with the selection.
- In All groups, `Ctrl+Down` loads the next group while the pair table stays the active view.
- Pressing `1` and then `Ctrl+Y` stages the restored file again; pressing `1` after a new action
  clears the redo entry.
- Rebinding `1` to `Ctrl+Alt+1`, pressing `Ctrl+Alt+1` and confirming the delete still works;
  trying to assign `2` or `Ctrl+Z` shows a conflict.
- Wheel-zooming to 4x and dragging shows the same relative region in both images; pressing `0`
  returns to the fitted view.
- A JPEG with visible 8-pixel blocks shows a higher blockiness value than a clean PNG of the same
  content, and a blurred copy shows a higher blur radius.
- Pressing `5` on a pair hides it from later scans, and `Ctrl+Z` makes it reappear.
- Checking three rows and pressing Delete moves three files to the `*.czkdel` staging names and
  one `Ctrl+Z` restores all three.
- Show in file manager on a row for `a.jpg` selects `a.jpg` in Explorer; a deleted image opens
  its folder instead.

## Non-goals

- Bit-identical parity with AntiDupl results.
- Defect categories beyond blockiness and blurring.
- AntiDupl Deep/ONNX verification.
- Native JP2/PSD/EMF/WMF decoders.
- External two-image comparison tools. The specification is deferred until a tool and its
  argument template are chosen.
- Persistent ignored paths. Only ignored pairs are persisted.
- CLI, GTK or Android UI.
