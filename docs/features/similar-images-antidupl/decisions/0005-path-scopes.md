# 0005 - Path groups and folder rules as per-path comparison constraints

- Status: accepted
- Date: 2026-11-29
- Supersedes: none

## Context

AntiDupl can skip pairs inside one folder and pairs of one search path. This fork needs those two
directions plus their inverses (only inside one folder, only inside one input path), and users
want to merge several included paths into one group without changing which folders are scanned.
The bottom included-paths panel is shared by every tool and its Ref checkbox already means
"protect originals", so it cannot carry a second, tool-specific role.

## Decision

The AntiDupl tab owns a path editor over the included paths. The scan still traverses exactly the
paths from the bottom panel; the editor only attaches rules:

```text
group      : Any | IntraOnly | InterOnly
folder rule: Any | SameFolderOnly | NoSameFolder
recursive  : bool per path
```

A pair is compared only when both sides agree on both axes:

- same group: the group must not be `InterOnly`;
- different groups: neither side may be `IntraOnly`;
- same direct folder: neither side may use `NoSameFolder`;
- different folders: neither side may use `SameFolderOnly`.

Groups and assignments are keyed by the exact path string and stored with the preset
(`similar_images_antidupl_path_config`). The editor writes them on Apply only. A per-path
recursion flag overrides the global setting through a root-to-flag map in `DirTraversalBuilder`;
when the configuration is not empty, `optimize_directories` keeps nested included paths so the
inner path's rule survives.

Each scan also records the included, excluded and referenced paths with the configuration in
`antidupl_path_configs.json` in the config folder. The id is an FNV-1a hash of the serialized
payload, identical content refreshes the timestamps and the list is capped by a tool setting.

## Consequences

- The comparison filter is O(1) per candidate and does not touch the signature cache.
- An empty configuration keeps the previous behaviour exactly.
- Ungrouped paths stay fully comparable, which makes the feature opt-in per path.
- The recursion flag needs the traversal seam; it is the only shared-code change beyond the
  nested-path preservation flag.
- Saved configurations survive scan-history pruning, but loading one overwrites the current
  included and excluded paths, so it is confirmed first.

## Alternatives rejected

- A group column in the bottom panel: shared by every tool, changes the settings schema and the
  CLI, and has no meaning for non-grouping tools.
- Reusing the Ref checkbox: it protects originals and affects selection, deletion and link
  actions in four upstream tools.
- A single five-value comparison dropdown: cannot express two paths merged into one group, and
  users asked for per-path folder rules and recursion.
