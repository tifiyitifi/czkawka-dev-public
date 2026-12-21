# Result selection - requirements

## Selection and marking

- THE SYSTEM SHALL keep two independent states: a highlight set (`focused_row`) and a checked set
  (`checked`). Mouse gestures change only the highlight set.
- WHEN a row without modifiers is clicked, THE SYSTEM SHALL replace the highlight set with that row.
- WHEN a group header is clicked, THE SYSTEM SHALL replace the highlight set with the members of
  that group. Headers never become highlighted themselves.
- WHEN a row or group header is Ctrl-clicked, THE SYSTEM SHALL toggle its target set: if every target
  row is already highlighted, remove them; otherwise add them.
- WHEN a row or group header is Shift-clicked, THE SYSTEM SHALL highlight the range between the
  anchor and the click, skipping header rows and replacing the previous highlight unless Ctrl is
  held. Shift-clicking a group header includes every member of that group in the range.
- WHEN the left button is dragged more than four pixels, THE SYSTEM SHALL draw a selection band and
  replace the highlight with the covered rows on release. Holding Ctrl adds the covered rows to the
  existing highlight.

## Group actions

- WHEN the context menu is opened on a group header or a member row, THE SYSTEM SHALL offer group
  actions for the enclosing group, and SHALL hide file actions for a header row.
- WHEN "Preselect Whole Group" is chosen, THE SYSTEM SHALL highlight every member of the group.
- WHEN "Unpreselect Whole Group" is chosen, THE SYSTEM SHALL remove every member of the group from
  the highlight set and leave other rows and the checked set unchanged.
- WHEN "Mark Group (leave one)" is chosen, THE SYSTEM SHALL check every member except the first one,
  unless the group keeps a reference row, in which case every member is checked.
- WHEN "Mark Whole Group..." is chosen on a group without a reference row, THE SYSTEM SHALL ask for
  confirmation before checking every member.
- WHEN "Mark Preselected Items" is chosen, THE SYSTEM SHALL check every highlighted item.
- WHEN a mark checkbox is Shift-clicked while at least two items are highlighted, THE SYSTEM SHALL
  check every highlighted item and leave already checked items checked.
- The first Shift+mark SHALL explain the gesture with a default-checked "don't show again" box, and
  SHALL check nothing until Continue is chosen. Re-enabling the explanation in the settings brings
  it back on the next Shift+mark.
- Right-clicking a row that is already highlighted SHALL keep the highlight set intact.
- WHEN the context menu help entry is chosen, THE SYSTEM SHALL open the Help popup on the Right-click actions tab.

## Lifecycle

- WHEN the results list has focus, THE SYSTEM SHALL move the highlight one row with Up/Down/Left/Right,
  one page with PageUp/PageDown and to the first/last row with Home/End. With no highlight the first
  result is the starting point.
- WHEN Escape is pressed while the results list has focus, THE SYSTEM SHALL clear the highlight set
  without changing any checkboxes.
- WHEN a new scan finishes or the result order changes, THE SYSTEM SHALL clear the shift anchor.
- Flat tools without header rows SHALL not show group actions in the context menu.

## Examples

- Header at row 0 with members 1 and 2: clicking the header highlights `{1, 2}`; Ctrl-clicking the
  header again highlights nothing; Ctrl-clicking member 1 highlights `{1}`.
- Highlight `{1}` and Shift-click the header above a group that ends at row 4: rows `{1, 2, 4}` are
  highlighted and the anchor stays at 1.
- A group with three members and no reference row: "Mark Group (leave one)" checks members 2 and 3.
- Two groups are preselected; "Unpreselect Whole Group" on the first leaves the second highlighted
  and every checkbox unchanged.

## Non-goals

- Deleting or moving files. The mark actions only fill the existing checked set.
- Changing how the delete confirmation counts groups.
