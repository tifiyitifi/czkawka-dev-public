# 0003 - Configurable action keys with a reserved navigation set

- Status: accepted
- Date: 2026-11-28
- Supersedes: none

## Context

AntiDupl lets the user rebind the six preview-panel actions, marks conflicting assignments in
red and reserves the navigation, undo and redo keys. This feature needs the same behaviour
without moving the whole comparison page into Rust.

## Decision

Only the six file actions are configurable: delete left, delete right, delete both, replace
right by left, ignore pair and replace left by right. The map is stored as one preset string
with stable ids:

```text
delete_left=1;delete_right=2;delete_both=3;replace_right=4;ignore_pair=5;replace_left=6
```

An empty value unbinds an action. Invalid entries fall back to the default map. Duplicate chords
and the reserved set are rejected: arrows, PageUp/PageDown, Home/End, Enter, Esc, Tab, `Ctrl+Z`,
`Ctrl+Y`, `Ctrl+A`, `Ctrl+C`, `0`, Backspace and Delete. Letters need at least one of Ctrl, Shift
or Alt; digits and F-keys may be bare.

The fixed navigation chain stays in `compare_keys.slint`. It calls a Rust `action_key` resolver
before falling through, so a future Slint version cannot silently change the navigation.

## Consequences

- Rebinding is available from the Keys card and persists with the preset.
- The key map is layout-dependent because Slint exposes text plus modifiers, not scan codes.
  Shifted digit symbols are normalized for the common layouts. Control-character events are
  accepted only for plain Ctrl chords, so AltGr combinations that arrive as a control character
  are rejected rather than silently bound to a letter.
- Adding a new configurable action requires a stable id and a default entry.
