# 0001 - Highlight selection and checked rows stay separate

- Status: accepted

## Context

The results page already had two states: `focused_row` (the highlight and keyboard cursor) and
`checked` (the delete and move set). The context menu mixed them: folder selection changed
`checked`, while Ctrl and Shift changed `focused_row`.

## Decision

Mouse gestures only change the highlight. The checked set changes through the checkbox, Space,
"Mark Selected Items" and the two group mark entries. "Select Whole Group" is the highlight variant;
"Mark Group (leave one)" and "Mark Whole Group..." are the checked variants.

## Consequences

- A passing click can never put a file into the delete set.
- Users need one more action (Space or a menu entry) to turn a multi-row highlight into a delete
  set; the menu makes that action discoverable.
- Reference groups keep their header file, so marking every member is allowed without leaving one
  behind, but the whole-group confirmation is skipped there.
