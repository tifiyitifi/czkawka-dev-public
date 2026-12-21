# Similar Images (AntiDupl) - testing

## Automated

```powershell
cargo test -p czkawka_core --lib similar_images_antidupl
cargo test -p krokiet similar_images_antidupl
cargo test -p krokiet connect_compare
cargo check -p krokiet
```

Core tests cover full scanning, identical copies, different images, optional rotation, the
4x4 prefilter, the signature maths, blockiness on aligned 8-pixel blocks and blurring on a
blurred synthetic image. Krokiet tests cover staged delete and undo, partial undo with a retry
entry, redo re-staging and partial redo, finalize trash success/failure, the undo limit, crash
journal recovery, overwrite refusal, temporary-name collisions, rename suffix generation,
checked-row deduplication, hotkey settings round-tripping and conflict checks, quality text,
group chunking, the history JSON round-trip, pair combination generation/sorting, difference
parsing, details recommendations and the compare reopen path helpers. Ignore tests cover
pair-key ordering and metadata matching. Compare cache tests cover header positions, group size
sums, per-file metadata and dropped one-file groups; settings tests cover the eager/lazy group
preparation flag and invalid combo-box indices.

The broader gates are:

```powershell
just fix
just docs_check
```

## Manual Windows pass

1. Build the portable Windows archive and extract it under `.ai_tmp/portable`.
2. Create a scratch folder with two copies of one image and one unrelated image.
3. Open `Similar Images (AntiDupl)`, add the folder, enable a preview and press Scan.
4. Confirm only the two copies form one group and the Difference column is near zero.
5. Double-click the row and confirm the comparison overlay opens on the group.
6. Press `1`, then `Ctrl+Z`. Confirm the file returns and the row reappears.
7. Press `1` and kill the process. Start the app again and confirm the file was restored.
8. Press `1` twice. Confirm the undo button reports the last action and restores in reverse
   order.
9. Lock the left image in another process, press `1` and confirm the app reports the failure
   without removing the row.
10. Press `4` when both images are in the same folder and confirm the numbered rename. Put the
    images in different folders and confirm the explicit rejection.
11. Press `5` and confirm the group disappears, then undo it.
12. Enable Dry run, press `1` and confirm the file does not move and the plan is shown.
13. Close the app with an undo entry and confirm the staged file is finalized into the system
    recycle bin.
14. Switch to Grid and confirm the DPC-style headers, wrapped thumbnails, checkboxes and file
    names appear; switch back to List and restart the app to confirm the choice persisted.
15. Scan a folder with `.webp`, `.avif`, `.jxl` and `.heic` files and confirm their thumbnails
    are visible (DPC 4 shows a placeholder for WebP).
16. Move the thumbnail size slider from 64 to 256 px and confirm the tiles resize and reload
    without stale images.
17. Scan twice, open History and confirm two entries with time, groups, files, duration, size,
    roots and settings details. Check the estimated size in the settings panel.
18. Load an older scan, confirm the missing-file count, then press `1` and `Ctrl+Z` to confirm
    actions still work on loaded history.
19. Delete a history entry and confirm its file disappears; lower the retention slider and
    confirm the oldest files are removed.
20. Press Re-run, confirm the stored settings are applied and a new scan starts.
21. Open a group with at least three files and confirm the compare page defaults to Horizontal:
    two large images, captions, centred 1-6 buttons and a pair table with `C(n,2)` rows.
22. Click a pair row and confirm both images, the captions and the selected-row highlight change.
    Use the previous/next pair arrows at the start and end of the list.
23. Switch to Vertical and confirm the images are stacked in a left preview, the table is on the
    right and each pair occupies two rows. Restart and confirm the mode is still Vertical.
24. Press `1`, `2`, `3`, `4`, `5`, `6` and `Ctrl+Z` and confirm the actions use AntiDupl's order
    (`4` replaces the right image by the left, `6` the other way round).
25. Delete one file from a three-file group and confirm the page stays open on the remaining pair.
    Delete again and confirm it moves to the next group or closes when none is left.
26. Rename, ignore and undo while the page is open and confirm the page reopens on the affected
    group instead of dropping back to the result list.
27. Check Diff, Split and Overlay on a pair and confirm the image area switches mode while the
    pair table stays usable.
28. Confirm the AntiDupl action icons render in both modes and that
    `krokiet/icons/antidupl/LICENSE.md` is present in the source tree.
29. Confirm the 1-6 bar is one compact row directly under the image captions, with Undo and the
    load status in the bottom strip.
30. Drag the splitter between the images and the bottom pane; confirm the pair table grows and the
    ratio survives a restart. Double-click it to return to the default split.
31. Switch the bottom pane to All groups; confirm the whole scan (all groups) is listed, the
    current group is highlighted and clicking another group loads its first pair.
32. Delete, rename and ignore a file while the group list is open and confirm the list shrinks and
    keeps the current group highlight.
33. Hover every 1-6 button, the previous/next pair buttons and Undo; confirm the tooltip shows the
    action and key. Click Keys and confirm the key map card appears; Esc closes it.
34. In Pairs, hold `Down`/`Up`, press PageDown/PageUp and Home/End; confirm the images and the
    selected row follow without freezing and the row stays visible.
35. In All groups, press `Down`/`Up` and confirm the next/previous group loads and its row stays
    visible. Press `Ctrl+Down` in Pairs and confirm the group changes without switching views.
36. Confirm the strip reads `Group X / Y, pair N / M` and updates after both pair and group
    navigation.
37. Confirm the larger file size and resolution are green and the smaller ones red in the image
    captions and in both table layouts.
38. Double-click an image and confirm the system viewer opens it; use `Open images`,
    `Open folders` and `Copy paths` and confirm both paths are opened or copied.
39. Rapidly press `Down` through several groups, then confirm the last requested group is the one
    left on screen (no older load replaces it).
40. Press `1`, `Ctrl+Z`, then `Ctrl+Y`. Confirm the file is staged again, and that a new rename
    clears Redo.
41. Open Keys, click the Action keys button and rebind Delete left to `Ctrl+Alt+1`. Try `2` and
    `Ctrl+Z` and confirm both are rejected with a reason. Press Delete to unbind, Reset to restore
    and restart to confirm the saved map.
42. Wheel-zoom one image to 4x and drag it; confirm the other pane shows the same relative region.
    Press `0` and the percentage button, then switch pair and layout and confirm the view resets.
43. Confirm the captions show `Block` and `Blur` and that Details shows the same values plus the
    recommendation. Check a pair with conflicting size and blockiness and confirm no
    recommendation is shown.
44. Press `5`, then restart and scan the same folder. Confirm the pair is still hidden. Press
    `Ctrl+Z` on the loaded group and confirm the pair returns and the ignore file shrinks. Ignore
    another pair and use Clear ignored pairs in the settings panel; confirm the group returns
    without a rescan.
45. Check three rows and press Delete. Confirm three `*.czkdel` siblings and that one `Ctrl+Z`
    restores all three. Repeat with Trash.
46. Confirm no AntiDupl action uses the generic permanent-delete path and that the external diff
    tool is not present (the specification defers it).
47. Open Keys, Action keys, click a row and press `2`. Confirm the conflict is shown and no file
    is deleted. Click inside the card outside a row and confirm it stays open.
48. Ignore the first pair of a group with more than two files and confirm the page highlights the
    next visible pair and the position line shows `pair 1 / N`.
49. Add two paths, open the tool settings and press the Path groups button. Confirm the settings
    popup closes and the editor lists both paths under Ungrouped. Add a group, drag one path onto
    its header (and repeat with the row selected plus Move), press Apply and confirm the summary
    shows the new counts.
50. Set the group to Inside and add an identical copy outside the group. Scan and confirm only the
    two group copies are listed. Repeat with With other groups and confirm the internal pair is
    skipped.
51. Enable Only same folder on one path with two copies in one folder and one copy in a subfolder.
    Confirm only the same-folder pair is grouped. Enable Not same folder instead and confirm the
    same-folder pair disappears while a cross-folder copy still matches.
52. Clear the global Recursive search checkbox, enable Recursive on one path only, scan and confirm
    the recursive path finds its subfolder while the other path stops at its first level.
53. Press Scan twice with the same paths and confirm the Saved path configs tab still has one row
    whose time and use count changed. Change a path rule, scan, and confirm a second row appears.
    Load the first row and confirm the paths and groups are restored without a scan. Delete and
    rename a row, then lower the Saved path configurations limit and confirm the oldest rows are
    dropped after the next scan.
54. Open History, re-run an older scan and confirm its groups come back before the new scan starts.
55. With three paths in two groups, click one path, Ctrl+click another and Shift+click a third.
    Confirm the header shows the selected count, Move is enabled and no group header is selected.
56. Drag on path rows across both groups to draw a rectangle; confirm only touched paths are
    selected. Ctrl+drag to add more, press Esc to clear, then Ctrl+A to select all.
57. Click a group header and confirm all of its paths are selected. Right-click the header and
    move the whole group to another group; confirm the paths moved and the selection survived.
58. Right-click a selected path, apply Only same folder and confirm every selected row shows it
    while other rows do not. Clear the rule from the menu and confirm all selected rows reset.
59. Drag the grip of a selected path onto a group header; confirm all selected paths move and stay
    selected. Draw a rectangle after the move and confirm it still selects paths, not group headers.
60. Click Save next to the trash button. Confirm the popup names the three result files for the
    AntiDupl tab and says the full scan result is exported even when no row is checked. Complete
    the export and confirm the three files exist in the chosen folder.
61. Stage two files in one group, re-create one of the original paths, then press `Ctrl+Z`.
    Confirm the other file returns, the warning names the blocked path, and the group stays
    recoverable. Remove the re-created file and press `Ctrl+Z` again: the remaining file returns
    and the two-file group reappears.
62. Delete more than 20 groups in one session. Confirm the oldest staged files leave for the
    recycle bin while the newest 20 stay undoable.
63. Close the app with a staged entry on a drive that cannot reach the recycle bin. Confirm the
    `.czkdel` file still exists and the next start restores it instead of losing the image.
64. Open Path groups, click a group name and press `Ctrl+A`. Confirm only the name text is selected
    and the path selection count does not change. Click a path row and press `Ctrl+A` again:
    confirm every path is selected.
65. Right-click a result row in List and in Grid and choose `Show in file manager`: Explorer opens
    with the image selected. Delete the image without rescanning, choose the action again and
    confirm its folder opens.
66. Ignore two pairs, switch the language to Simplified Chinese and open the AntiDupl tool
    settings: the ignored-pair summary reads `已忽略 2 个配对`, not `2 ignored pair(s)`.
67. Open Disk Usage, scan a folder, switch the language to Simplified Chinese and return to the tab:
    the chart title at the whole scan level reads `整个扫描`.
68. Double-click a result row and confirm the bottom pane opens on All groups with that row's group
    highlighted. Switch to Pairs and confirm the complete pair table for that group.
69. Switch groups and pairs ten times quickly with the mouse and keyboard. Confirm the toolbar,
    group list and pair table never disappear, the image panes alone show a loading state, the
    newest selection wins, and the application does not close.
70. Disable `Prepare comparison groups after scanning`, scan again, and confirm the first group
    opens correctly after the cache is built on demand. Re-enable it and confirm the first open is
    immediate.
71. Open a group with at least three files, switch to All groups and back to Pairs, then use the
    arrow keys through the group and pair lists. Confirm the page never flashes a full-page loading
    card.
72. In Grid, delete one file of a group and confirm the other tiles keep their images, the first
    visible group stays under the pointer and the checked and focused rows survive. Press `Ctrl+Z`
    and confirm the rows come back without a full grid reload. Sort the result by Size first and
    repeat: the delete must still target the right rows.

## Known environment limit

On Windows `just fix` dispatches to `script/fix-fork.ps1 -SkipTests`; the deprecated GTK frontend
is not a workspace default member, so the gate no longer compiles it. `cargo test --workspace`
still includes `czkawka_gui` and needs `pkg-config`/GLib on this host. Use the package-scoped
checks:

```powershell
just fix
just fix_fork
cargo clippy -p czkawka_core -p krokiet --all-targets -- -D warnings
```
