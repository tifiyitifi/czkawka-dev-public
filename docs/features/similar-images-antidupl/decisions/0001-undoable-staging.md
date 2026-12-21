# 0001 - Undoable staging instead of immediate trash

- Status: accepted
- Date: 2026-11-26
- Supersedes: none

## Context

The comparison page needs AntiDupl-style fast delete keys. Sending a file straight to the
system trash cannot be undone reliably inside the application, because restoring from the
trash is platform-specific and not exposed by the current crate set. Permanent deletion is
not acceptable for a shortcut that is one key press away from the compare view.

## Decision

Deletes are staged with a same-directory rename to a unique `*.czkdel` sibling. The staged
file is recorded in a write-ahead journal before the rename. The in-memory undo stack keeps
the staged files and the affected result groups. `Ctrl+Z` renames the files back and restores
the groups.

The oldest entry is finalized into the system trash when the stack overflows. Normal shutdown
also finalizes pending entries. If finalization fails, the entry stays in the journal and is
restored on the next start. Undo never overwrites an existing original path.

## Consequences

- Fast deletes are reversible without a platform-specific trash restore API.
- Temporary files are visible in the source directory until finalization.
- Cloud-sync clients may upload the temporary file.
- A crash restores staged deletes instead of finalizing them, which is the safe direction.
- The undo stack is session-scoped, not persistent across restarts.
