# Result selection

Status: shipped
Tier: T2
Platforms: all

## What the user sees

The results list and the thumbnail grid now share one selection model. Clicking a group header
selects the whole group, Ctrl and Shift extend or toggle the selection, and dragging with the left
button draws a band that selects every row or tile it covers. Right-clicking keeps an existing
multi-row selection and offers group actions: preselect the whole group, clear that preselection,
mark the group while leaving one file, or mark the whole group after a confirmation. A highlighted
row and a checked row stay different things: the mouse only moves the highlight, while the checkboxes, Space and the mark
entries build the delete set. Every checked or highlighted row and tile draws a two-pixel blue
outline, with a darker blue wash for checked items, so the delete set stays visible while a
highlight is moved around. The bottom entry of the menu, "What do these actions do?", opens the
Help popup on the Right-click actions page.

## Scope

In scope:

- Plain, Ctrl, Shift and Ctrl+Shift clicks in the results list and the thumbnail grid.
- Group header clicks in both views.
- Marquees in the results list (fixed row height) and in the thumbnail grid (tile rectangles).
- A context menu that is also available on group headers and in the grid.
- Group selection and group marking, including the reference-folder exception.
- Keyboard navigation of the result list: Home/End, PageUp/PageDown and one-row arrow moves.
- Shift+click on a grid mark checkbox marks every highlighted tile, with a first-time explanation
  that can be turned off and re-enabled in the settings.
- Escape clears the highlight, never the checkboxes.
- Resetting the shift anchor after a scan and after sorting.

Out of scope:

- Auto-scrolling while a marquee is dragged past the viewport edge.
- Making a plain click check a row; clicking stays non-destructive.

## Code map

- `krokiet/src/features/result_selection/` - group ranges, click rules, marquee geometry,
  selection application and the new callback handlers
- `krokiet/src/connect_row_selection/selection.rs` - the shared selection cache and anchor seams
- `krokiet/src/features/thumbnail_grid/grid.rs` - grid rows with header indices and the marquee hit test
- `krokiet/ui/components/selectable_tree_view.slint` - list gestures and the marquee overlay
- `krokiet/ui/features/thumbnail_grid/grid.slint` - tile focus ring, header hit area, marquee
- `krokiet/ui/components/popup_context_menu.slint` - the group entries and the confirmation popup

## Reading order

`rules.md` is the contract. `spec.md` holds the requirements and examples. `design.md` explains the
mechanism. `testing.md` lists the gates and manual steps. `decisions/` explains why highlighting and
checking stay separate.
