# Window layout - manual checks

These rules are verified by hand because the behaviour lives in Slint layout code.

## WL1 / WL2 - bottom panel height

1. Open any tool tab with the paths panel visible.
2. Drag the 8 px splitter above the panel up and down; the panel follows the cursor.
3. Drag above 60% of the window height; the panel stops there.
4. Close the application and start it again; the last height is restored.
5. Double-click the splitter; the panel returns to 180 px.

## WL3 - divider alignment

1. Drag the preview splitter to about the middle of the window.
2. The included/excluded divider in the bottom panel moves with it.
3. Hide the preview; the divider falls back to the middle of the content area.

## WL4 - hidden view collapse

1. In Similar Images (AntiDupl), switch from List to Grid and back.
2. The visible view fills the whole result pane in both modes.
3. In Grid mode the first group header sits directly below the List/Grid bar, with no blank band above it.

## WL5 - close preview button

1. Open a tool with image previews (Similar Images, AntiDupl or QR codes), enable the preview and click a result row.
2. The preview appears on the right with a "Close preview" button above the image.
3. Click the button; the preview hides but the row stays highlighted.
4. Click the same row again; the preview reopens.
