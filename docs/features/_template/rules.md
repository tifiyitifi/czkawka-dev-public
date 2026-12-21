# <Feature> rules

Replace `EX` with the feature's id prefix, and replace every example path and test name
below. An id is unique inside this file and never reused. Append new rows; supersede a
row instead of deleting it.

| Id | Tier | Requirement | Example | Failure shape | Platform | Source | Coverage |
| --- | --- | --- | --- | --- | --- | --- | --- |
| EX1 | T2 | WHEN two files have the same content and size, THE SYSTEM SHALL report one duplicate group. | `a.txt` and `b.txt` have equal bytes -> one group | the pair is split into two groups | all | #0000 | `F:czkawka_core/src/tools/duplicate/tests.rs#a_group_keeps_equal_files` |
| EX2 | T3 | WHEN a delete plan is executed, THE SYSTEM SHALL act on exactly the files the plan rendered. | dry-run prints `a.txt` -> execute removes only `a.txt` | an unlisted file is removed | all | #0000 | `P:czkawka_core/src/tools/duplicate/tests.rs#a_plan_is_a_subset_of_the_scan`; `M` |

## Notes

- `F:` is an example test, `P:` a property test, `S:` an `insta` snapshot, `B:` a
  benchmark, `D:` a decision record, `M` a manual step, `-:<reason>` deliberately
  unfalsifiable.
- Every token is backticked and multiple tokens are separated by `;`.
- `Source` is an issue/PR, a short SHA, a decision id or `-` for a project rule.
