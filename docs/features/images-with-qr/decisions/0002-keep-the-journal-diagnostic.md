# 0002 - Keep the journal diagnostic and never invent a second recovery source

- Status: accepted
- Date: 2026-11-30
- Supersedes: none

## Context

The rewrite writes a small JSON journal beside the archive and moves through `Planned`,
`TempWritten`, `Verified`, `Swapped` and `BackupTrashed`. The recovery routine has to decide what
to do after a crash or a failed swap without trusting a state that may have been written before
the last filesystem operation completed.

A separate edge exists when neither the swapped archive nor its backup opens. Both files are then
unreadable, so there is no second copy the application could restore.

## Decision

1. Recovery branches on the files that exist and on whether the archive opens, not on the recorded
   `state`. The state stays in the journal for diagnosis and logs.
2. The temporary file is always removed first.
3. If the original is missing, the backup is renamed back.
4. If the original opens and a backup remains, the new archive is kept and the backup goes to the
   recycle bin.
5. If the original does not open and a backup remains, the backup is put back at the original path.
6. A failing recycle-bin move keeps `Swapped` and the backup. Later removals retry the trash and
   skip the archive while it still fails; the backup is never deleted as a fallback.
7. When neither file opens, the backup is put back, the journal is removed and the removal reports
   a failure. The journal cannot restore data in that state and is not kept as a promise it cannot
   keep; a manual recovery outside the application is the only remaining option.

## Consequences

- The journal format can gain diagnostic fields without changing the recovery rules.
- A leftover backup blocks later rewrites of that archive until it can be trashed or removed by
  the user; that is deliberate, because continuing would leave two references to one archive.
- A corrupted archive and a corrupted backup are reported, not silently repaired.
