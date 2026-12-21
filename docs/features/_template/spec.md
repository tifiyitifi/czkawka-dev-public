# <Feature> requirements

## Requirements

Use one EARS sentence per requirement. `WHEN <trigger>, THE SYSTEM SHALL <response>`.
For a requirement without a trigger, use `THE SYSTEM SHALL <response>`.

- WHEN a scan root contains two files with the same content and size,
  THE SYSTEM SHALL report them as one duplicate group.
- WHEN the user cancels a scan, THE SYSTEM SHALL stop before starting the next stage
  and report the partial state.
- THE SYSTEM SHALL never include an entry outside the configured scan roots.

## Examples

A concrete input and the expected output. One example per requirement is enough to
make the sentence falsifiable; the register carries the full set.

```text
input:  a.txt (10 bytes), b.txt (10 bytes, same bytes), c.txt (20 bytes)
output: one group [a.txt, b.txt]
```

## Invariants

Properties the implementation must keep for every input, not just the examples.

- A duplicate group is a partition of the scanned files: every file appears once.
- A delete plan is a subset of the scanned files and contains no duplicates.
- Results are independent of the number of worker threads.

## Non-goals

- ...

## Failure shapes

For each requirement, say what goes wrong when it is broken. A requirement with no
failure shape is not ready.

- Two hardlinks to the same inode are reported as duplicates and one is deleted.
- A cancelled scan still deletes the files it had already planned.
- A path outside the scan root appears in the plan.
