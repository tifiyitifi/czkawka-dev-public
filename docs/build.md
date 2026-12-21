# Local build, install and test

This page covers the private fork's desktop development loop on Windows. `docs/release.md`
owns the public artefact and publish procedure; this page owns the commands that run on the
machine.

The fork keeps the upstream Czkawka feature set. Only the desktop file identity changes; the
Krokiet user interface still uses its upstream name. Android is a completed one-off, not a
maintained target.

## Toolchain

Windows Krokiet and CLI need:

- Rust 1.99.0 with the MSVC target
- Visual Studio Build Tools with the C++ workload and the Windows SDK
- ffmpeg and ffprobe in `PATH` for the video tools

The legacy `czkawka_gui` GTK frontend also needs GTK 4 development libraries and `pkg-config`.
It is deprecated since 12.0 and is not part of the Windows release. Build `krokiet` and
`czkawka_cli` unless you are deliberately working on the GTK frontend.

The project quality gates also need:

- `just`
- `uv` with Python 3.13
- a POSIX shell (`bash`) and `perl` for `misc/run_checks.sh`
- the nightly toolchain with rustfmt and clippy for `cargo +nightly fmt`

Qt is not used by Czkawka. Krokiet uses Slint; the legacy GUI uses GTK 4.

## Windows build

```powershell
cargo build --release --bin krokiet --bin czkawka_cli
```

`cargo build` at the workspace root builds only the desktop crates (`czkawka_core`, `czkawka_cli`,
`krokiet`). Pass `--workspace` when the Android or deprecated GTK crates are needed. The release
profile strips symbols from the binaries.

The release packaging script builds one all-backends Krokiet executable plus the CLI, renames
them, writes PE metadata with rcedit, adds the renderer launchers and writes a `.7z` and `.zip`:

```powershell
pwsh -NoProfile -File script/build-fork-release.ps1 -Platform Windows
# or: just release_fork Windows
```

The output is both:

```text
dist/czkawka-imgplus-windows-<version>-portable.zip
dist/czkawka-imgplus-windows-<version>-portable.7z
```

Both contain a top-level `Czkawka ImgPlus/` folder, the direct executable, the CLI and the
optional renderer launchers. The staging directory under `.ai_tmp/release/windows` is for
inspection only; `dist/` and `.ai_tmp/` are gitignored.

Extract the folder to a writable location and run `czkawka-imgplus.exe` directly. Settings and
cache stay in `%APPDATA%\Qarmin\Czkawka ImgPlus\config` and `%LOCALAPPDATA%\Qarmin\Czkawka ImgPlus\cache`.
Explicit `CZKAWKA_CONFIG_PATH`/`CZKAWKA_CACHE_PATH` values keep priority; the launchers select
a renderer without touching the settings paths.

For a repeatable portable test, extract under `.ai_tmp/portable` and run the exe from there.

## Optional local install and shortcuts

`script/install-fork-windows.ps1` is an optional developer/deployment helper. It installs an
archive into a stable directory:

```text
<Root>/
  current/        active version
  previous/       previous version
  current.new/    staging during an install
  shortcuts.json  registered .lnk paths
```

The default `Root` is `%LOCALAPPDATA%\Czkawka ImgPlus`. Shortcuts point at
`current\czkawka-imgplus.exe`; replacing `current` therefore keeps them valid. Only shortcuts
listed in `shortcuts.json` are updated or removed.

```powershell
# Create a pair of temporary shortcuts and remove them again; no real desktop changes.
pwsh -NoProfile -File script/install-fork-windows.ps1 -SelfTest

# Install the newest archive from dist/.
pwsh -NoProfile -File script/install-fork-windows.ps1
# or: just install_fork_windows

# Install a specific archive into a specific root.
pwsh -NoProfile -File script/install-fork-windows.ps1 `
  -Source dist/czkawka-imgplus-windows-12.0.2-portable.7z `
  -Root "$env:LOCALAPPDATA\Czkawka ImgPlus"

# Rewrite the registered shortcuts after a package move.
pwsh -NoProfile -File script/install-fork-windows.ps1 -Sync

# Adopt an existing shortcut.
pwsh -NoProfile -File script/install-fork-windows.ps1 -Register "$env:USERPROFILE\Desktop\Czkawka ImgPlus.lnk"

# Remove only the registered shortcuts.
pwsh -NoProfile -File script/install-fork-windows.ps1 -Remove
```

Options:

- `-ShortcutScope Desktop|StartMenu|Both` controls which defaults are created.
- `-NoShortcuts` installs without touching any shortcut.
- `-Force` replaces a same-name shortcut that is not registered.
- `-DryRun` prints the plan without writing.

Close the application before replacing `current`; Windows refuses to rename a directory whose
files are open.

## Android historical note

On 2026-11-25 a profile APK was generated once from this tree, signed, and installed normally on
an arm64 Redmi K20 Pro. The resulting applicationId is `io.github.czkawka.imgplus` and its
versionName is `12.0.2`. No further Android maintenance, release or device workflow is planned;
desktop Windows is the only maintained target.

## Build cleanup

Old archives and stale staging are expired by a fork script. It never deletes files that a build
rewrites in place, such as `.pdb` or the current outputs: removing those only wears the disk
without saving space over time. The automatic path only touches `dist/` and stale staging under
`.ai_tmp/`; sources, build caches, `.ai_tmp/tools` and the privacy deny list are never touched.

The expiry runs automatically before `just build` and before the release build. Run it directly
when needed:

```powershell
pwsh -NoProfile -File script/clean-build.ps1 -DryRun   # print the plan
pwsh -NoProfile -File script/clean-build.ps1           # old archives and staging only
pwsh -NoProfile -File script/clean-build.ps1 -CleanIncremental
pwsh -NoProfile -File script/clean-build.ps1 -CleanProfiles
pwsh -NoProfile -File script/clean-build.ps1 -Aggressive
# or: just clean_build -DryRun
```

Stale portable test copies under `.ai_tmp/portable` are expired one directory at a time. A copy
that contains a non-empty `history/` folder is kept, because AntiDupl may store scan history next
to the executable; delete such a copy by hand after moving or discarding that history.

- `-CleanIncremental` (default off) drops incremental sessions idle for longer than `-MaxAgeDays`
  and keeps only the newest snapshot of a live session. The automatic path leaves the cache alone
  so the next debug build stays incremental.
- `-MaxAgeDays` (default 14) sets the age used by `-CleanIncremental` and the portable test copies.
- `-KeepDist` (default 2) keeps the newest release version groups under `dist/` as the rollback
  path; older archives are deleted.
- `-CleanProfiles` drops `fastest`, `rdebug`, `fastci` and `fast_release`.
- `-CleanPackages` removes `cedinia` and `czkawka_gui` artefacts if a `--workspace` build created
  them.
- `-Aggressive` removes `target/debug`, so the next debug build is a full rebuild.

## Test gates

Run the normal project gate after a code change:

```powershell
just fix
cargo test -p czkawka_core -p krokiet
```

On Windows `just fix` dispatches to the desktop-only gate because the upstream recipe needs POSIX
tools (`grep`, `xargs`, `perl`, `bash`). The workspace `default-members` are `czkawka_core`,
`czkawka_cli` and `krokiet`, so `just fix` no longer compiles the deprecated GTK frontend. A
`cargo test --workspace` still includes `czkawka_gui` and needs GTK development libraries plus
`pkg-config` on this host; prefer package-scoped tests. The desktop gate is:

```powershell
just fix_fork
# formatting, scoped clippy with -D warnings, crate tests, Python checks and the privacy audit
# skip the slow parts while iterating:
pwsh -NoProfile -File script/fix-fork.ps1 -SkipTests
```

The local privacy gate has its own test; it builds a throwaway repository and never touches the
real hooks or deny list:

```powershell
just verify_local_gate
```

Run the portable release checks after changing packaging:

```powershell
pwsh -NoProfile -File script/test-fork-release.ps1 -SelfTest
pwsh -NoProfile -File script/test-fork-release.ps1 -WindowsArchive dist/czkawka-imgplus-windows-12.0.2-portable.zip
# or: just verify_fork
```

The optional shortcut helper has its own self-test:

```powershell
pwsh -NoProfile -File script/test-fork-release.ps1 -ShortcutSelfTest -SelfTest
```

The focused checks are:

- `cargo build --release --bin krokiet --bin czkawka_cli`
- `czkawka-imgplus-cli.exe --version`
- PE `ProductName` and `OriginalFilename` through rcedit
- top-level `Czkawka ImgPlus` directory and the four renderer launchers
- launchers only set `SLINT_BACKEND` and do not redirect the settings folders
- the executable prints version information and creates no folders next to itself
- optional shortcut create, update and remove in a temporary directory

The documentation and privacy gates are separate:

```powershell
python misc/check_feature_docs.py --self-test
python misc/check_feature_docs.py
pwsh -NoProfile -File script/check-local-paths.ps1 -All
```

## Troubleshooting

- `link.exe` not found: run the build from the VS Build Tools developer shell, or call
  `VsDevCmd.bat -arch=x64` before `cargo`.
- `cargo fmt --check` reports an incorrect newline style: the checkout uses CRLF. Set
  `git config core.autocrlf input` and re-checkout, or run the formatter in a fresh LF clone.
  Do not run a whole-tree `cargo fmt` in a CRLF checkout; it rewrites every file.
- `7z` is missing: the Windows build falls back to a `.zip`, and the installer accepts it.
- A shortcut points at an old folder: run the installer with `-Sync`; it only rewrites paths
  recorded in `shortcuts.json`.
