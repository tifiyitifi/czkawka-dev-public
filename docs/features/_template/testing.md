# <Feature> testing

## Commands

```powershell
just fix
cargo test -p czkawka_core <filter>
cargo nextest run -p czkawka_core <filter>   # when nextest is installed
cargo test --doc -p czkawka_core
```

Use `cargo nextest` for the local loop when it is installed; it runs each test in its
own process and gives a shorter failure loop. Keep `cargo test` for doctests and for a
machine without nextest.

## Layers

| Layer | What it covers here | Where |
| --- | --- | --- |
| Unit | ... | `czkawka_core/src/.../tests.rs` |
| Property | ... | `czkawka_core/src/.../tests.rs` |
| Model | ... | ... |
| Integration | real filesystem, symlinks, permissions | `czkawka_core/src/.../tests.rs` |
| Snapshot | CLI output | `czkawka_cli/...` |
| Fuzz | parsers | `fuzz/` |
| UI | user journey | `e2e/` or manual |

## Manual and platform steps

- [ ] Windows: ...
- [ ] Linux: ...
- [ ] Android: ...

## Flake policy

A flaky test is a defect. Do not hide it with a retry. Give it an issue link, make the
seed or the filesystem state deterministic, or mark it `#[ignore]` with the reason and
the issue. `M` steps are not flakes; they are manual gates.
