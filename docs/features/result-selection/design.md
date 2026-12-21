# Result selection - design

## Data model

`SelectionData` keeps the highlight cache for each tool tab: the sorted highlighted indices, their
count and an `exceeded_limit` flag used above 1000 rows. It does not store checked rows; those live
in `SingleMainListModel.checked` and drive the delete set.

A group is positional: one `header_row` plus the contiguous non-header rows until the next header.
`groups::group_of` resolves a row or header to its group. `filled_header_row` marks a reference
group whose header file is kept, so the leave-one rule does not apply there.

## Click pipeline

Both the list and the grid call `Callabler.row_pointer_clicked(index, ctrl, shift)`. The handler
reads the current highlight cache, asks `groups::click_indices` for the final set and anchor, then
`apply_focus` writes only the rows whose flag actually changes. A range larger than 100 rows
replaces the whole model instead of touching rows one by one; the thresholds mirror the existing
`SELECTED_ROWS_LIMIT` fast and slow paths.

The anchor lives in `result_selection::anchor`, keyed by `ActiveTab`. It is reset by
`reset_selection` (new scan, removed rows) and by `recalculate_small_selection_if_needed` (sorting,
because indices moved). Keyboard navigation keeps the Slint-side anchor and also feeds the Rust
anchor through `row_select_items_with_shift`.

## Marking

`groups::mark_group(model, header_mode, index, keep_one)` returns the member indices to check.
`selection_ops::mark_indices` sets `checked` only on rows that are still unchecked, then recomputes
the absolute count with `set_number_of_enabled_items`. Space keeps its existing toggle behaviour;
the menu entries only check.

## Shift+mark

`CheckBox.toggled` has no modifier argument, so the grid puts a transparent `TouchArea` over the
checkbox and reads `event.modifiers.shift` before calling `toggle_checked` or
`toggle_checked_shift`. A Shift click with fewer than two highlighted items falls back to the normal
toggle.

`shift_mark::request` copies the current highlight set, not the clicked tile, into the deferred mark
list. The first request opens `PopupShiftMark`; its Continue callback marks the captured list and
stores the "don't show again" answer in `BasicSettings.show_shift_mark_confirmation`. Cancel only
closes the popup, so nothing is checked.

## Highlight paint

`ColorPalette.selection_outline_color` is the single accent used by the list and the grid. A
checked row or tile takes a 20-22% blue wash, a highlighted one a 12% wash, and both draw a two-pixel
outline. The list paints the outline as an overlay inside the row, so the checkbox and the text do
not move; the tile sets its border directly because its content already has an eight-pixel inset.
The marquee band uses the same accent.

## Marquee

The list uses the fixed 23 px row height: the pointer's absolute Y is converted to a row index
against the viewport top and `content-y`, and the release calls `row_marquee_select(from, to, ctrl)`.
The grid passes content-space coordinates to `marquee_select_rect`; `marquee::grid_indices_in_rect`
tests every tile rectangle against the band, so partial rows and reversed drags work without a
second copy of the geometry in Slint.

The gesture does not start until the pointer moved four pixels, so a click keeps its preview and
double-click behaviour. The band is drawn as an overlay and is discarded on cancel.

## Menu

`PopupContextMenu` receives three properties before it opens: `row_is_header`, `has_group` and
`group_is_reference`, all computed by the pure `Callabler.row_context(index)`. Header rows hide
everything except group actions and "Mark Preselected Items". The menu height is derived from the
visible entry counts, not a hardcoded item count.

"Mark Whole Group..." opens a `PopupBase` confirmation for groups without a reference row. The
confirmation is hosted by the same component that owns the menu, so the grid and every list get it
without extra wiring.

## Anti-patterns

- Do not write both `focused_row` and `checked` from a mouse gesture; the two states are the safety
  boundary between navigating and deleting.
- Do not keep a second group scan in Slint; headers can be empty rows and only the model knows the
  boundaries.
- Do not update the model per pointer move; commit the marquee on release.
