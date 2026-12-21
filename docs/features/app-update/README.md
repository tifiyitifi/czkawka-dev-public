# App update

Status: implemented for the Windows Krokiet desktop build.

The About page can check the fork's public GitHub repository for a newer release, download the
portable ZIP, verify it and replace the running portable folder. The check is manual and the
update source is compiled in, so an unconfigured development build never contacts GitHub.

## Scope

- One manual `Check for updates` button on the About page. No startup check, telemetry or
  background polling.
- GitHub Releases are read from the repository embedded at build time with
  `CZKAWKA_UPDATE_REPO=owner/repo`. The upstream repository is never used as a fallback.
- The release version is the fork's Cargo version with an `-upstream-<base>` suffix
  (`12.1.0-upstream-12.0.2`). Only the fork version prefix participates in comparison.
- Only the exact `czkawka-imgplus-windows-<version>-portable.zip` asset is downloaded, together
  with `SHA256SUMS.txt`; a missing checksum blocks the install.
- Downloads stream into a `.part` file while hashing, check byte count and SHA-256, and publish
  atomically. Failed or cancelled transfers delete the partial file.
- Verified packages are installed in place by a hidden helper launched from a copy of the running
  executable: it waits for the application to exit, extracts to a sibling folder, checks archive
  safety, swaps directories, preserves `history\`, rolls back on failure and restarts the app.
- Automatic installation is limited to the portable Windows executable `czkawka-imgplus.exe`.
  Development builds and other platforms can still check and open the release page.
- A `pending.json` record reports the previous update outcome on the next launch and keeps the
  package and old backup when the update did not apply.

## Non-goals

- Android, Linux or macOS installation.
- 7z packages, installers or registry changes.
- Automatic startup checks, prerelease channels or arbitrary update URLs.
- Signed binaries.

## Code map

```text
krokiet/src/features/app_update/
  mod.rs        helper entry point and feature wiring
  ui.rs         Slint state, callbacks and user-facing strings
  flow.rs       download/install orchestration and helper launch
  check.rs      check state machine and outcome classification
  version.rs    fork/upstream version parsing and display
  release.rs    GitHub release JSON, repository config and asset selection
  checksum.rs   SHA256SUMS.txt parsing
  http.rs       HTTP transport trait and ureq implementation
  download.rs   streaming download, hashing and package re-verification
  plan.rs       preflight/plan for writable folders and free space
  package.rs    ZIP inspection and safe extraction
  pending.rs    pending record, next-launch report and safe cleanup
  helper.rs     hidden replacement process
  job.rs        helper job file and argument parsing
  process.rs    running-process and free-space probes
krokiet/ui/features/app_update/panel.slint
upstream-version.txt
```

## Reading order

`rules.md` is the contract. `spec.md` holds the requirements. `design.md` explains the replace
mechanism. `decisions/0001-portable-directory-swap-and-pending.md` records the data-safety
decision.
