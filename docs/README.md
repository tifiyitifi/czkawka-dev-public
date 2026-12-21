# Feature documentation

Tracked documentation for the fork's own behaviour. One directory per feature under
`docs/features/<feature>/`. Upstream-owned code has no counterpart here, and this
directory is not a second copy of the code.

## Why this exists

A behaviour that lives only in code gets re-decided by the next change: a fix lands in
one place and silently breaks another reader of the same input. This directory is the
register that makes the next change say what it touches before it lands.

The shape is spec-driven, the evidence is test-driven, and the acceptance criteria are
written as behaviour. The documentation is **spec-anchored**: it stays in the
repository and is updated with the behaviour, but the tests and the code remain the
source of truth for details. It is not **spec-as-source**: no file here generates the
code.

There is no Gherkin parser and no BDD runner. Rust's `#[test]`, `rstest` and `proptest`
stay the executor; `rules.md` is the link between a sentence and a test.

## Process tiers

The process is proportional to risk. A one-line fix must not pay for a full
specification.

| Tier | Trigger | Minimum artefact | Gate |
| --- | --- | --- | --- |
| T0 | comments, formatting, dependency patch, behaviour-neutral refactor | none | `just fix` + affected tests |
| T1 | bug fix, small behaviour change | one `rules.md` row + one failing regression test | affected crate tests |
| T2 | new feature, algorithm, cache format, public API | `README.md`, `spec.md`, `rules.md`, tests, benchmark when hot | `just fix` + crate tests + benchmark |
| T3 | delete/move, data format, concurrency, platform semantics | T2 + ADR + property/model tests + failure injection | full suite + targeted mutation/fuzz |

## Layout

```text
docs/features/<feature>/
  README.md        status, scope, platforms, code map, reading order
  spec.md          requirements: EARS sentences, examples, invariants, non-goals
  design.md        mechanism, data model, invariants, anti-patterns (when needed)
  rules.md         the case register: one observable behaviour per row
  testing.md       gates, fixtures, manual steps, platform matrix (when needed)
  recurrences.md   symptoms and couplings that return (when they exist)
  decisions/       append-only numbered decision records (when a decision is hard to reverse)
```

A shipped T2 feature has at least `README.md`, `spec.md` and `rules.md`. A T3 feature
also has an ADR and a `testing.md`. `tasks.md` is optional until there is open work.
`_template/` is the starting point; it is not a feature and the checker skips it.

## Writing rules

- One behaviour per sentence; no "and also".
- Requirements use EARS: `WHEN <trigger>, THE SYSTEM SHALL <response>`. For a
  requirement with no trigger, use `THE SYSTEM SHALL <response>`.
- EARS is for observable behaviour. An algorithm also needs an `Invariant:` and a
  concrete `Example:`; a rule that cannot say how it fails is not a rule yet.
- A rule row carries a concrete input and expected output, not a description of the
  UI or the implementation.
- A rule that stops being true is **superseded**, not deleted: keep the row and point
  at the row or decision that replaced it.
- A decision record is append-only; a reversed decision keeps its text and gains a
  `Superseded by` line.
- Cite commits as a short SHA. A claim that cannot cite one is either a task or not a
  claim.
- Code paths are repo-relative (`czkawka_core/src/tools/...`), never absolute.
- Do not write "the system should handle all edge cases". Name the edge and the
  expected result.

## Rule register

`rules.md` uses one Markdown table per domain:

| Id | Tier | Requirement | Example | Failure shape | Platform | Source | Coverage |
| --- | --- | --- | --- | --- | --- | --- | --- |

- `Id` is unique inside one register file and never reused. Ids are uppercase and end with a
  digit (`DUP12`, `FO-3`).
- `Tier` is `T0`, `T1`, `T2` or `T3`.
- `Requirement` is the EARS sentence.
- `Example` is a concrete input and expected output, or a table reference.
- `Failure shape` says what goes wrong when the rule is broken.
- `Platform` names `all`, `windows`, `linux`, `macos`, `android`, or a combination.
- `Source` is an issue, PR, short SHA, decision id or `-` for a project rule.
- `Coverage` is one or more `;`-separated backticked tokens.

An id is unique inside its own register file, not across the tree. A reference always
names its document (`duplicate/rules.md#DUP12`) or directory.

## Coverage tokens

| Token | Means | Checked by |
| --- | --- | --- |
| `F:<path>#<test>` | an example test with that name exists in that file and fails when the rule breaks | the checker |
| `P:<path>#<property>` | a property test (`proptest`) with that name exists in that file | the checker |
| `S:<snapshot>` | an `insta` snapshot with that name is the output contract | the checker |
| `B:<path>#<bench>` | a benchmark with that name covers the rule | the checker |
| `D:<nnnn>` | the decision record that governs the row, in this feature's `decisions/` | the checker |
| `M` | a manual step only a person or a real device can verify; listed in `testing.md` | not machined |
| `-:<reason>` | deliberately unfalsifiable, with the reason stated | not machined |

Do not invent coverage. A rule with no truthful token gets `-:<reason>` and the reason
is reviewed, or the rule waits until a test exists.

## Which document owns which sentence

One behaviour, one home. A second telling drifts.

| Document | Holds | Does not hold |
| --- | --- | --- |
| `README.md` | what the user sees and can do, scope, platforms, code map | mechanism, ids, thresholds |
| `spec.md` | requirements, examples, invariants, non-goals | how it is implemented |
| `rules.md` | the normative case register with failure shapes and coverage | a second copy of `spec.md` |
| `design.md` | the mechanism, data flow, invariants, anti-patterns | a second copy of a rule |
| `testing.md` | suites, commands, fixtures, manual/platform steps | a list of case names |
| `recurrences.md` | symptoms that came back, couplings that spread a change | a rule or a decision |
| `decisions/` | why the shape is what it is, the options rejected | a rule statement |

When a sentence moves, it moves; it is not copied. If two documents need it, one links
to the other.

## The order a change is made in

1. **A row in the register.** Id, tier, sentence, example, failure shape, platform,
   source. If the row cannot be written, the behaviour is not understood yet.
2. **A failing test.** Write the example or property named by the row and watch it fail
   for the reason the row gives. If the seam is not reachable, add the minimal
   declaration the test needs, still see it fail, then implement.
3. **The implementation** until the test passes.
4. **The surfaces in the same commit:** `README.md` if the user sees it, `design.md` if
   the mechanism moved, Fluent keys in all four projects that need them, and
   `testing.md` when a manual step appears.
5. **The gates:** `just fix`, the affected crate tests, and the feature checks below.

A change with no reader-visible behaviour still gets a unit test for its pure seam, or
a stated reason why none can hold it.

## TDD layers

| Layer | Use it for | Tool |
| --- | --- | --- |
| Unit | pure functions: filters, grouping, hashing, path normalization, layout geometry | `#[test]`, `rstest` |
| Property | invariants over generated input: partition, idempotence, round-trip, order and thread independence | `proptest` |
| Model | cache and incremental state: implementation against a simple reference model | `proptest-state-machine` or a hand-written model |
| Integration | real file systems: temp dirs, symlinks, hardlinks, permissions, Unicode, long paths | `tempfile`, `assert_fs`, `predicates` |
| Snapshot | CLI CSV/JSON, error text, formatted output | `insta` |
| Fuzz | parsers and byte input: image headers, EXIF, archive lists | `cargo-fuzz` |
| Mutation | whether a test actually fails when the rule breaks | `cargo-mutants` |
| Benchmark | hot paths and regression against a local baseline | `criterion` or `divan` |
| UI | Krokiet and Cedinia journeys and visual contracts | `i-slint-backend-testing`, screenshots, `M` |

Example tests are the minimum, not the goal. File-system code uses a real temporary
directory, never a mocked file system. Parallel code asserts the same result with one
worker and with many. Destructive code follows the plan/validate/execute split and
tests every partial-failure shape.

## BDD style

A test name is the behaviour sentence: `a_group_keeps_the_hardlink_target`, not
`test_group_2`. `rstest` case tables are the example table. One leading Given/When/Then
comment is allowed when the setup or the expected result is not clear from the name.
There is no Gherkin, no cucumber, no step definitions and no second copy of the
scenarios in a non-code file.

For a user journey in Krokiet or Cedinia, the scenario is a scripted end-to-end run and
a screenshot contract; interaction details that need a human stay `M` and are listed in
`testing.md`.

## Checks

```powershell
python3 misc/check_feature_docs.py --self-test
python3 misc/check_feature_docs.py
pwsh -NoProfile -File script/check-local-paths.ps1 -All
```

`misc/check_feature_docs.py` runs from `misc/run_checks.sh`, so `just fix` is the
normal gate. It resolves every `F:`, `P:`, `S:`, `B:` and `D:` token, rejects a
duplicate id in one register, checks the index and warns about an ignored test. It is a
documentation check, not a compiler: a green run means the links resolve, not that the
sentence is right.

Run the checker after an `upstream/master` merge. Upstream may delete or rename a test
that a fork rule names; the merge must not leave a dead reference.

## Privacy

This repository may be published; the machine it is built on is not.

- Use stand-in paths (`C:\work\library`, `C:/tmp/a.png`) and stand-in names
  (`a.mp4`, `book-a`).
- Never write a real local path, media title, account name or machine name into a doc.
- A real path or title that explains a bug belongs in `.ai_tmp/local_text/`, never in a
  tracked file, test, comment or commit message.
- `script/check-local-paths.ps1` runs on commit; run it with `-All` after editing docs.

## Documented features

| Feature | Tier | Status |
| --- | --- | --- |
| [app-update/](features/app-update/README.md) | T2/T3 | implemented |
| [fork-branding/](features/fork-branding/README.md) | T1 | implemented |
| [images-with-qr/](features/images-with-qr/README.md) | T2 | implemented |
| [result-selection/](features/result-selection/README.md) | T2 | implemented |
| [similar-images-antidupl/](features/similar-images-antidupl/README.md) | T2/T3 | implemented |
| [thumbnail-grid/](features/thumbnail-grid/README.md) | T2 | implemented |
| [window-layout/](features/window-layout/README.md) | T1 | implemented |

The checker requires every documented feature directory to appear in this section as a
`features/<name>/` link, and every such link to point at an existing directory.

## Reading order

`README.md` first, for what the feature is. Then `rules.md`, which is the contract.
`spec.md` explains the requirements and examples. `design.md` explains how the contract
is met. `decisions/` explains why, and is only needed when a row surprises you.
`testing.md` is for running and for the manual pass. `recurrences.md` is the part worth
reading before changing a rule, because it says which fix has already failed.
