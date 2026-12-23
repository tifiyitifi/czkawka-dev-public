# Thumbnail grid - manual checks

These rules are verified by hand because the behaviour lives in Slint layout code.

## TG8 / TG9 - names and QR content

1. Scan a folder with QR images and switch to Grid.
2. Every tile shows the image file name, not a file size.
3. Every group header shows the decoded content on a second line.
4. Switch to Similar Images; its headers stay one line and its tiles show image names.

## TG10 - details strip

1. Hover a tile; the strip shows its name, path, QR content and metadata.
2. Click a tile; the strip keeps the clicked tile after the pointer leaves.
3. Switch List and Grid, then start a new scan; the strip follows the focused row or clears.
4. In Similar Images the strip shows the path and metadata but no QR line.
5. Resize the window and scroll a large group; the strip does not overlap the last row.

## TG11-TG16 - keyboard navigation

1. Scan a folder with several groups and switch to Grid without clicking a tile. Press Home: the
   first tile is highlighted; press End: the last tile is highlighted.
2. Start from the first tile and press Down, Up, Right and Left. The highlight moves one tile row
   or one tile, group headers are skipped, and the details strip and preview follow the highlight.
3. Hold Shift and press Down. The range between the anchor and the new tile is highlighted; the
   checkboxes and the checked count do not change.
4. Press PageUp and PageDown on a result taller than the pane. The highlight moves by about one
   viewport and the target tile scrolls fully into view.
5. Move down from a full row onto a shorter last row. The highlight stays in the last tile of that
   row instead of leaving the group.
6. Switch to List, then back to Grid, and press the same keys. List mode does not react to keys
   meant for the grid; switching back restores grid navigation without another click.
7. Scan nothing or clear the results and press the keys. Nothing is highlighted and no error
   appears.
8. Use a large group; press End and confirm the last tile is visible and its preview loads.

## TG17-TG19 - viewport

1. Open AntiDupl in Grid mode with the preview panel open. Scroll down; the grid keeps scrolling
   instead of snapping back to the first group.
2. Switch to List and back to Grid. The first visible group stays under the pointer.
3. Drag the preview splitter and change the thumbnail size. The grid keeps the same group.
4. Mark and remove a tile in group 3. Group 3's tile row stays under the pointer. Now check many
   images spread across groups 3-8 and remove them: the grid lands on the nearest surviving row
   before the old viewport instead of jumping to a later group.
5. Delete the image shown in the preview. While its tile row survives, the top row stays under the
   pointer; when the whole row is gone, the nearest surviving row before it is shown at the top.
6. Repeat the scroll check on Similar Images and Images with QR. Each tab keeps its own offset and
   scrolling one tab does not move another.
7. On a result with more than 4096 rows above the viewport, remove the anchored row together with
   every row in that 4096-row window. The view lands on the nearest surviving row after the
   viewport; rows farther up are intentionally outside the fallback window (TG26).

## TG25 - list anchor

1. Switch Images with QR to List and scroll to the middle of a large result. Check images spread
   across the groups above and below, then delete: the first visible row stays at its row offset,
   or the nearest surviving row before it moves to the top. The list never shows a much later
   group.
2. Delete the previewed row. The row above it, not a later group, takes the top.
3. Switch to another tool and delete there. The QR list keeps its own offset and does not move.
4. On a list with more than 4096 rows above the viewport, remove the anchored row and the whole
   4096-row fallback window above it. The list lands on the nearest surviving row after the
   viewport (TG26).

## TG19 - rebuild keeps the tile position

1. In AntiDupl Grid mode, click a tile in the middle of a large group so its preview opens. The
   clicked tile stays under the pointer while the group wraps into more tile rows.
2. Close the preview. The same tile stays under the pointer.
3. Scroll away, then change the thumbnail size. The group under the pointer stays.

## TG24 - locate

1. Open the preview on a tile, scroll far away, then press Locate in the preview header. The grid
   scrolls back to the tile row with a small margin, and the other tabs keep their offsets.
2. Repeat in List mode. The row is scrolled into view and the arrow keys continue from it.
3. In Images with QR Codes, locate an archive member. The row with its extracted preview is found.
