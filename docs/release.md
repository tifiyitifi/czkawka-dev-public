# Czkawka ImgPlus releases

This is the fork's desktop release procedure. Windows portable archives are the only
maintained target. macOS and Linux release artefacts are out of scope.

The archive is the product: extract the top-level `Czkawka ImgPlus` folder and run
`czkawka-imgplus.exe` directly. No installer, registry entry or shortcut is required.

For the local build and test commands, see `docs/build.md`. This page owns the desktop identity,
the release branches, the GitHub Actions workflow and the published artefacts.

The fork keeps the upstream Czkawka feature set. Only the desktop file identity changes; the
Krokiet user interface still uses its upstream name. Do not describe this fork as image-only:
it is the full Czkawka suite with image comparison enhancements.

## Android historical note

On 2026-11-25 a profile APK was generated once from this tree, signed, and installed normally on
an arm64 Redmi K20 Pro. The resulting applicationId is `io.github.czkawka.imgplus`, its
versionName is `12.0.2`, and the APK was `czkawka-imgplus-android-12.0.2-profile.apk`.
Android is not maintained going forward; there is no Android build, test, install or release
procedure in this document.

## Identity

| Item | Value |
| --- | --- |
| Display name | `Czkawka ImgPlus` |
| Slug | `czkawka-imgplus` |
| Windows GUI | `czkawka-imgplus.exe` |
| Windows CLI | `czkawka-imgplus-cli.exe` |
| Display version | `<fork>-upstream-<upstream>` |
| Windows archive | `czkawka-imgplus-windows-<display>-portable.zip` and `.7z` |
| Release tag | `<display>` |
| Checksums | `SHA256SUMS.txt` |
| Settings folder | `%APPDATA%\Qarmin\Czkawka ImgPlus\config` |
| Cache folder | `%LOCALAPPDATA%\Qarmin\Czkawka ImgPlus\cache` |

Example: fork version `12.1.0` and upstream base `12.0.2` produce display version
`12.1.0-upstream-12.0.2`, archive
`czkawka-imgplus-windows-12.1.0-upstream-12.0.2-portable.zip` and release tag
`12.1.0-upstream-12.0.2`. Tags have no `v` prefix, matching the upstream tag style.

The Cargo package and binary names stay `krokiet` and `czkawka_cli`. Renaming them would break
the `justfile`, the CI workflows and `e2e/`. The release script copies and renames the built
artefacts instead.

The Windows GUI still uses `krokiet/icons/krokiet_logo_flag.ico` until a fork icon exists. The
PE metadata is what distinguishes the executables in Explorer.

## Versioning

- `czkawka_core/Cargo.toml` (and the other crate manifests) hold the fork version.
- `upstream-version.txt` holds the upstream Czkawka release the fork is based on.
- The display version, release tag and archive names are
  `<fork>-upstream-<upstream>`. The in-app update check compares only the fork prefix and
  treats the `-upstream-` part as informational.
- The PE file version and product version stay numeric: `<fork>.0` (for example `12.1.0.0`).
- The version bump and the `Changelog.md` entry belong to the release commit only. Feature
  commits and routine branch work leave the Cargo version and `Changelog.md` untouched.
- `just change-version X.Y.Z` updates the crate manifests, internal dependency versions,
  metainfo and `Cargo.lock`. The release publisher runs it during the release commit and then
  inserts the explicitly supplied release notes.
- The Changelog release heading is `## Version <display> - DD.MM.YYYY`.
- Do not touch the upstream `Nightly` tag or push `master` to the public repository. The
  upstream workflows publish to `Nightly` and are not a fork release path.

## Branches and remotes

Repository addresses live only in `.git/config`; tracked files and scripts use remote names.

| Branch | Where | Purpose |
| --- | --- | --- |
| `czkawka-dev` | private `origin` | normal private development |
| `squash-only` | private `origin` | one-commit release backup |
| `squash-release` | public `public` | release trigger branch, one squashed commit |
| `img-plus` | public `public` | public default branch, fast-forwarded to the same commit |
| `upstream/*` | public `public` | read-only mirror of upstream branches and tags |

`master` mirrors `upstream/master` and never takes a commit. The public default branch is
`img-plus`, never `main` or `master`, so the upstream workflows that trigger on those names do
not run for normal fork releases. `squash-release` is pushed only to the public repository; the
private backup branch is `origin/squash-only`.

## One-time public bootstrap

The public repository starts empty. Run the bootstrap once before the first release:

```powershell
pwsh -NoProfile -File script/bootstrap-public.ps1 -SelfTest
pwsh -NoProfile -File script/bootstrap-public.ps1 -DryRun
pwsh -NoProfile -File script/bootstrap-public.ps1
```

The script refuses a non-empty remote and never force-pushes. It:

1. Checks the `public` remote is empty, the `upstream` push URL is disabled and the privacy
   gate passes.
2. Fetches upstream and pushes `refs/remotes/upstream/master` to `refs/heads/img-plus` first,
   so GitHub makes `img-plus` the default branch. It verifies the default branch with `gh` and
   changes it if needed.
3. Mirrors upstream branches and tags under the `upstream/` namespace without deleting or
   forcing refs.
4. Verifies the public remote refs match the upstream baseline.

The bootstrap does not create a README, a private branch, a private tag or a `squash-release`
branch. The first release creates `squash-release`.

## Prerequisites

- Rust 1.99.0 with the MSVC target.
- Visual Studio Build Tools with the C++ workload and the Windows SDK.
- `7z` on `PATH` for the `.7z` archive. GitHub's Windows runner provides it; the CI workflow
  installs it through Chocolatey if it is missing. Locally, without `7z` the script falls back
  to writing the `.zip` only.
- `rcedit-x64.exe` v2.0.0. The script downloads it to `.ai_tmp/tools/` on first use and verifies
  its pinned SHA256 (`3E7801DB1A5EDBEC91B49A24A094AAD776CB4515488EA5A4CA2289C400EADE2A`) before it
  runs; a mismatch stops the build. If the network is blocked, place that exact file there
  manually.
- A 64-bit PowerShell 7 (`pwsh`). The scripts and `justfile` recipes call `pwsh` directly.
- For publishing: `git` remotes `origin`, `public` and `upstream`, plus an authenticated `gh`
  CLI for `-Watch`.
- For CI: GitHub Actions enabled on the repository. The workflow uses the built-in
  `GITHUB_TOKEN`; no repository secret is required.

## Windows build

```powershell
pwsh -NoProfile -File script/build-fork-release.ps1 -Platform Windows
# or: just release_fork Windows
pwsh -NoProfile -File script/build-fork-release.ps1 -Version 12.1.0 -Platform Windows
```

`-Version` is the fork version in `X.Y.Z` form and defaults to the Cargo version. The script
reads `upstream-version.txt` and derives the display version. It:

1. Builds one all-backends Krokiet executable plus the CLI, the same model as
   `misc/pack_all_backends.sh`.
2. Renames the artefacts to the identity table above.
3. Writes PE metadata with rcedit: `ProductName`, `FileDescription`, `CompanyName`,
   `InternalName`, `OriginalFilename`, `LegalCopyright`, and numeric file and product versions.
4. Writes the renderer launchers and a portable README containing the display version. Each
   launcher only sets `SLINT_BACKEND`.
5. Produces `dist/czkawka-imgplus-windows-<display>-portable.zip` and `.7z`, both with a
   top-level `Czkawka ImgPlus/` directory.
6. Writes `dist/SHA256SUMS.txt` with lowercase SHA-256 hashes, two spaces and the archive file
   names. The in-app updater reads this format.

`script/install-fork-windows.ps1` remains an optional local deployment helper for a stable
`current` directory and shortcuts. It is not part of the release target; see `docs/build.md`.

Run the direct executable:

```text
czkawka-imgplus.exe
```

The optional launchers select a specific renderer. The direct executable starts with the wgpu
renderer; the OpenGL launcher exists because femtovg can open a blank window on some Windows
GPU setups:

```text
czkawka-imgplus-femtovg-wgpu.bat
czkawka-imgplus-winit-femtovg.bat
czkawka-imgplus-vello.bat
czkawka-imgplus-winit-software.bat
```

## Release pipeline

The normal flow is:

```text
private czkawka-dev
  -> release commit (Cargo bump + Changelog)
  -> push origin/czkawka-dev
  -> one squashed commit on the public img-plus tip
  -> squash-only backup on origin
  -> public/img-plus fast-forward
  -> public/squash-release push, which triggers the release workflow
  -> tag + GitHub release with ZIP, 7z and SHA256SUMS.txt
```

### Prepare release notes

Write the section body in a local scratch file, for example `.ai_tmp/release-notes.md`:

```markdown
### Fork
- Added a manual update check with verified portable replacement.
- Updated the Windows portable packaging.

### Fixes
- Fixed an issue in the comparison tools.
```

Use `###` headings and bullets; do not add a top-level `## Version` heading. The release
publisher inserts the heading and the date into `Changelog.md` and commits it.

### Publish

Review the plan without writing or pushing:

```powershell
pwsh -NoProfile -File script/release-publish.ps1 `
  -Version 12.1.0 `
  -Headline "manual update check and portable packaging" `
  -NotesFile .ai_tmp/release-notes.md `
  -DryRun
```

Run the release, optionally waiting for CI and verifying the published release:

```powershell
pwsh -NoProfile -File script/release-publish.ps1 `
  -Version 12.1.0 `
  -Headline "manual update check and portable packaging" `
  -NotesFile .ai_tmp/release-notes.md `
  -Watch
```

The publisher:

1. Preflights the current branch, clean tree, remotes, public `img-plus` baseline, trigger
   branch state and tag collision. It refuses credentials in remote URLs and an enabled
   upstream push URL.
2. Runs `misc/change_version.py` for the fork version, inserts the release notes into
   `Changelog.md`, stages only release files and creates one `[AI] chore(release): ...` commit.
3. Runs `just fix`, `cargo test -p krokiet` and the privacy gate. Nothing is pushed before the
   gates pass.
4. Creates one squashed commit with the release tree and the public `img-plus` tip as parent,
   then verifies the parent, the tree and an empty diff against the release commit. Both local
   `squash-only` and `squash-release` point at that commit.
5. Runs the privacy gate on the public range. If the public baseline contains newer upstream
   commits than the fork base, the gate may flag local path lines inherited unchanged from the
   upstream merge-base. The publisher allows only exact `local path` lines that also exist in
   the same file at the upstream merge-base; private terms and new paths still stop the release.
6. Pushes `czkawka-dev` fast-forward to the private remote, updates the `squash-only` backup
   on the private remote, fast-forwards public `img-plus`, and pushes public `squash-release`.
   Public branches are never force-pushed.
7. Writes `.ai_tmp/release-<display>.json`. With `-Watch`, it waits for the public workflow,
   verifies the tag, release assets and latest release, and returns non-zero if verification
   fails.

Useful switches:

- `-NoPush` creates the release and squash commits locally, runs the gates and stops before
  any remote update.
- `-Message` overrides the squashed commit message; it must start with `[AI] `.
- `-SkipGate` or `-SkipTests` skips only that gate for an emergency manual run; do not use them
  for a normal release.
- `-Config` reads a gitignored JSON profile (default `.ai_tmp/release-profile.json`) with
  lower-camel keys for the branch, remote, path, report, retry and gate settings.
- `-SelfTest` runs pure helper tests without touching git or the network.

A release can resume after an interrupted local run when the last commit is the matching
release commit and the working tree is clean. The script refuses to overwrite a tag or to
force-move a public branch.

### Shared GitHub Actions workflow

`.github/workflows/release-windows.yml` is the same file in the public and private
repositories and contains no repository slug. It triggers on a push to `squash-release` and on
manual `workflow_dispatch` with an optional `publish` boolean.

- The `check` job derives the fork and upstream versions, builds the display version and tag,
  and skips the build when the tag already exists. Re-pushing the same version is a no-op.
- The `build-and-release` job sets `CZKAWKA_UPDATE_REPO` to the current repository, installs
  Rust 1.99.0, builds the Windows portable archives, verifies both archives and every
  `SHA256SUMS.txt` entry, and uploads the ZIP, 7z, checksums and generated notes as workflow
  artifacts.
- Release notes start with the unofficial-fork disclaimer and then include the matching
  `Changelog.md` section. If the section is missing, the workflow warns and uses a short
  default note.
- In a public repository, a push to `squash-release` creates the tag and release automatically.
- In a private repository, pushes and manual runs only build artifacts. A manual dispatch with
  `publish=true` creates a release in either repository.
- The workflow uses the built-in `GITHUB_TOKEN` with `contents: write` in the build job and a
  concurrency group that does not cancel an in-progress release.

### Failure recovery

- Tag already exists before preflight: stop and choose the next fork version.
- A gate fails: the release commit remains local and nothing was pushed. Fix the issue, amend
  the release commit if needed and rerun with the same version.
- A public push is rejected: do not force-push. Inspect the remote tip and resolve the
  divergence first.
- The trigger push fails after `img-plus` was updated: retry only the trigger push with
  `git push public squash-release:refs/heads/squash-release`, or dispatch the workflow manually
  on `squash-release`.
- CI fails before a release or tag exists: fix the workflow and rerun it with `workflow_dispatch`
  on the same `squash-release` commit; no new squash commit is needed.
- CI fails after a tag or release exists: inspect the release assets and handle it manually.
  The tag guard makes a normal rerun a no-op.
- Bootstrap is attempted on a non-empty public repository: refuse and do not touch refs.

## Settings and cache

The fork uses its own application name, so its settings do not mix with an installed upstream
Krokiet:

```text
%APPDATA%\Qarmin\Czkawka ImgPlus\config
%LOCALAPPDATA%\Qarmin\Czkawka ImgPlus\cache
```

Settings and cache are not written next to the extracted executable. AntiDupl scan history is
the exception: it is written under `<exe>/history/similar_images_antidupl/` when that folder is
writable, with the cache folder as fallback. Removing the archive leaves the settings in place;
delete those two profile folders for a clean reset. Explicit `CZKAWKA_CONFIG_PATH` and
`CZKAWKA_CACHE_PATH` values keep priority.

## Verification

```powershell
pwsh -NoProfile -File script/test-fork-release.ps1 -SelfTest
pwsh -NoProfile -File script/test-fork-release.ps1 `
  -WindowsArchive dist/czkawka-imgplus-windows-12.1.0-upstream-12.0.2-portable.zip
```

Expected: the archive has a top-level `Czkawka ImgPlus` folder, contains the
`czkawka-imgplus-*` names and four renderer launchers, the launchers do not redirect the
settings folder, no `krokiet.exe` or `czkawka_cli.exe` remains, and the executable prints
version information. The self-test checks composite naming, the numeric PE version mapping,
the checksum file format and a dry-run of the Windows build.

The first maintained Windows archive produced from this tree was `12.0.2`; the portable test
copy is extracted under `.ai_tmp` during developer verification.

After a public release, verify the update flow from a portable copy of the previous release as
described in `docs/features/app-update/testing.md`.

## Manual publishing fallback

The release workflow is the normal publishing path. `script/build-fork-release.ps1` still
supports direct publishing with an explicit repository and display tag:

```powershell
pwsh -NoProfile -File script/build-fork-release.ps1 `
  -Platform Windows `
  -Publish `
  -Repo <owner>/<repo> `
  -Tag <display>
```

- Never publish to the upstream repository and never overwrite its `Nightly` release.
- Release notes must start with a clear statement:
  `Czkawka ImgPlus is an unofficial fork of Czkawka. It is not affiliated with or endorsed by qarmin/czkawka.`
- Upload only the current release files from `dist/`: the portable `.zip`, `.7z` when built,
  and `SHA256SUMS.txt`. Do not upload `.ai_tmp`, keystores, build directories or local logs.
- Keep the previous release assets until the new build is verified; they are the rollback path.

## Privacy and licensing

- The release notes and artefacts must not contain a real local path, account name, machine
  name or media title.
- Never commit a keystore, a password, a `keystore_pass` file or a filled-in deny list.
- The fork remains under the upstream licences. The Windows archive should keep the upstream
  licence files.
- Do not present the fork as an official Czkawka build. The version banner shows `U` because
  the release script sets `CZKAWKA_OFFICIAL_BUILD=0` for the fork.
