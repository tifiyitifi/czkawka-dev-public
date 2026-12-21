# 0004 - Persist ignored pairs, not whole groups

- Status: accepted
- Date: 2026-11-28
- Supersedes: none

## Context

`5` originally ignored the whole current group for the session. AntiDupl's action marks the
current result as a mistake, which is a pair-level decision. A group-level rule would hide good
files together with one false positive and would be surprising after a rescan.

## Decision

`5` ignores the current pair and writes it to `antidupl_ignored.json` in the config folder. Each
entry stores both paths, sizes and modification times; a pair is active only while both files
still match. Paths are compared case-insensitively on Windows.

After the file is written, the in-memory groups are filtered with `has_visible_pair`. A two-file
group and a larger group whose every pair is ignored are removed from the result; a larger group
with at least one visible pair stays and `build_pairs` hides only the ignored combination. Undo
removes the entry, saves the file and restores the removed groups. Redo writes the entry again
and re-applies the filter.

## Consequences

- A false positive does not hide the other files of its group.
- Moving or replacing a file invalidates the entry instead of hiding an unrelated image.
- The file is user data in the config folder and is not removed by cache cleaning.
- Ignored paths (as opposed to pairs) remain out of scope.
