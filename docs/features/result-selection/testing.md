# Result selection - testing

## Automated gates

```powershell
cargo test -p krokiet result_selection
just fix
python3 misc/check_feature_docs.py
```

`result_selection` covers the pure rules in `groups.rs`, the grid geometry in `marquee.rs` and the
per-tab anchors in `anchor.rs`. The Slint gesture code itself is not unit tested; the rules that
decide what a click means are.

## Manual pass

Use a scan with at least three groups, one group with more than three members, and a second scan
with reference folders enabled.

1. List view: click a file row, Ctrl-click another, Shift-click a third. The highlight follows the
   click and the checkboxes do not change.
2. Click a group header. Every member of that group is highlighted, the header is not.
3. Shift-click a header above the anchor. The whole target group joins the range.
4. Drag a band across several groups. Header rows are skipped on release. Hold Ctrl and drag again
   to add to the highlight.
5. Press Escape. The highlight clears, the checked count stays.
6. Right-click inside the highlight. The selection stays and the menu opens. Right-click outside it
   and the clicked row becomes the single highlight.
7. Right-click a group header with no reference row: only group actions and "Mark Preselected Items"
   are visible. "Mark Whole Group..." asks for confirmation, "Mark Group (leave one)" leaves the
   first member unchecked. Preselect two groups, then choose "Unpreselect Whole Group" on one:
   only that group's highlight clears and the checked rows stay.
8. Enable reference folders and repeat the mark entries on a reference group: every member is
   checked and no confirmation appears.
9. Grid view: repeat steps 1 to 6 on tiles. A highlighted tile draws a 2px blue outline over a
   light blue wash; a checked tile keeps the outline over a stronger blue wash. Drag a band across
   tile rows and confirm partial rows select only the tiles the band crosses. Switch the theme and
   check that both washes stay readable.
10. Sort by a column, then Shift-click. The range starts at the clicked row, not at a stale index.
11. Open Big Files. No group entries are shown in the context menu.
12. Open Images with QR Codes in archive mode. The menu still opens on rows and group headers.
13. Choose "What do these actions do?" at the bottom of the menu. The Help popup opens on the
    Selection section's Right-click actions tab, for a normal row, a group header and an archive
    member. Change the language and repeat: the entry text follows the language and still lands on
    the same page.
14. List view without clicking a row: press Down, Up, Left and Right; the highlight moves one row
    and never checks it. Press Home/End and PageUp/PageDown; the first/last row and one-page moves
    scroll into view. The checked count stays unchanged.
15. Grid view: highlight at least two tiles, hold Shift and click one tile's mark checkbox. The
    explanation appears with "Don't show this explanation again" checked. Cancel leaves every
    checkbox unchanged; repeat and choose Continue: every highlighted tile is checked. Repeat once
    more and confirm the explanation no longer appears. Re-enable it in Settings and confirm it
    returns.

## Platform notes

The gesture uses the same pointer events on Windows, Linux and macOS. The `control` modifier is used
for additive selection on every platform, matching the rest of Krokiet.
