# <Feature> design

## Mechanism

Explain the pipeline, the data model and the ownership of state. Keep it short enough
to be read in one sitting.

```text
discover -> filter -> hash -> group -> plan -> execute
```

## Data model

Name the types and the invariants they hold. Do not repeat the rule register here.

- `Group` owns `Vec<FileEntry>` and guarantees at least two entries.
- `Plan` owns ordered `Action`s and guarantees every action is inside a scan root.

## Invariants

- ...
- ...

## Anti-patterns

- Do not rediscover paths while executing a plan; the plan is the source of truth.
- Do not delete inside a rayon worker; collection and mutation are separate stages.
- Do not follow a symlink when the rule says the link itself is the subject.

## Performance

State the expected complexity and the hot path. Put measured local baselines in
`.ai_tmp/build-knowledge/`, not in this tracked file.
