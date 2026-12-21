# 0001 - Portable directory swap with a pending record

- Status: accepted
- Date: 2026-12-21

## Context

The Windows product is a portable folder with no installer and no registry entry. The running
executable cannot replace itself while the process is alive. LosslessCut and IRIS both show the
safe shape: verify the package before closing, hand the replacement to a process outside the
install folder, and report the outcome on the next start. Copying files over the running folder
cannot be rolled back, and moving user data into the new folder before the swap leaves user data
stranded when the swap fails.

## Decision

1. Keep settings and cache in the user profile. The only install-folder user data is `history\`,
   which is moved into the new folder after the directory rename succeeds.
2. Download and verify the ZIP while the app is running. Write `pending.json` before launching a
   detached helper copied from the current executable.
3. The helper starts outside the install folder, waits for the application to exit, extracts into
   a sibling staging folder, renames the install folder to a backup, renames the new folder into
   place and restores the old folder on any failure. The old folder stays until the next start
   confirms the version.
4. Limit automatic installation to the published portable executable and check folders, free
   space, running instances and archive entries in a plan before closing. Clean only paths that
   are inside the updates folder or a matching backup folder.

## Consequences

- A failed swap leaves the old build running and keeps the package for a manual retry.
- `history\` survives a successful update and is not moved before the swap, so rollback keeps it.
- Extra disk space is needed for the downloaded ZIP, the extracted build and the retained backup.
- Development builds and non-Windows platforms can check for updates but cannot replace
  themselves.
