# 0002 - Session-scoped redo stack

- Status: accepted
- Date: 2026-11-28
- Supersedes: none

## Context

AntiDupl supports `Ctrl+Y` next to `Ctrl+Z`. The first version of this feature kept only the
undo stack. Redo must not weaken the staging guarantees: a redo delete is a real file operation
and can fail, while a new action invalidates any older redo path.

## Decision

`UndoState` keeps an `undo` and a `redo` stack. A complete undo moves its entry to `redo`; a
complete redo moves it back. A new undoable action clears `redo`. A partial undo stays on the
undo stack and does not enter `redo`. A partial redo records the successful subset as a new undo
entry, keeps the failed paths on the redo stack and reports every error.

The redo stack is not written to the journal. It is cleared by `finalize_pending`, history load,
history re-run and shutdown, because those operations finalize the undo entries and change the
file state they referred to.

## Consequences

- `Ctrl+Y` works for delete, rename and pair ignore.
- Redo is available only in the session that performed the undo.
- A failed redo can be retried after the user fixes the file state.
- The journal remains limited to staged files and stays small.
