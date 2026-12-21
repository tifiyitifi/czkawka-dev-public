# 0006: Path group selection gestures

Status: accepted

The path group editor keeps one selection layer. A path row's `selected` flag is the target of
bulk moving, folder rules and recursion; it is not a mark for a later destructive action. The
result table keeps its existing `focused_row` and `checked` layers, and this change does not
touch them.

Selection supports plain click, Ctrl+click, Shift+click, click on a group header, Ctrl+A and Esc.
A left-button drag on a path row draws a rectangle around the rows it touches, matching the
Duplicate Cleaner habit of selecting a range by framing it. The 24px grip placed in the row's
former left padding owns the drag-to-group gesture, so framing and moving never compete for the
same pointer gesture. Rows share a 34px height, which maps a pointer delta to a row index without
tracking the list's scroll offset.

A right-click menu gives access to whole-group selection, select all, clear, bulk rules,
recursion, moving a selection or a whole group, moving out of a group and deleting a group.
Group names are shown in a second stage of the same menu.

## Alternatives rejected

- Copying Duplicate Cleaner's separate mark layer into the editor. The three per-path checkboxes
  are rules, so a second checkbox layer would be ambiguous and add no action that needs it.
- Keeping drag-to-group on the whole row and starting the rectangle only in blank space. The rows
  fill the list, so the blank entry point is too narrow to be discoverable.
- Using a modifier for the rectangle. It breaks the unmodified framing gesture expected from a
  file manager.
