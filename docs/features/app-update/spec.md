# App update requirements

## Requirements

- WHEN the user presses `Check for updates`, THE SYSTEM SHALL query the configured public GitHub
  repository's latest release without contacting the upstream repository.
- WHEN no update repository was compiled in, THE SYSTEM SHALL report that update checks are not
  configured and SHALL NOT make a network request.
- WHEN the latest release tag does not carry the `-upstream-` marker, THE SYSTEM SHALL reject it
  instead of offering it as an update.
- WHEN the release version and the running fork version differ only in the `-upstream-` marker,
  THE SYSTEM SHALL treat the running build as up to date.
- WHEN a newer release is found, THE SYSTEM SHALL select the exact
  `czkawka-imgplus-windows-<display-version>-portable.zip` asset and reject a release without it.
- WHEN the user downloads an update, THE SYSTEM SHALL verify the downloaded byte count and the
  SHA-256 listed in `SHA256SUMS.txt` before making the package available.
- WHEN the download is cancelled or fails verification, THE SYSTEM SHALL delete the temporary
  package.
- WHEN automatic installation is requested, THE SYSTEM SHALL require the portable Windows
  executable, a writable install and parent folder, sufficient free space, no other running
  instance from the install folder and a valid package.
- WHEN the update is applied, THE SYSTEM SHALL swap directories, preserve `history\` and keep the
  old build until the next launch confirms the new version.
- WHEN the new version does not start after a hand-off, THE SYSTEM SHALL report the failure on the
  next launch and keep the package and old backup for a manual retry.

## Examples

```text
running 12.1.0-upstream-12.0.2, release 12.1.0-upstream-12.0.3 -> up to date
running 12.1.0-upstream-12.0.2, release 12.2.0-upstream-12.0.2 -> update available
running 12.1.0, release 12.0.3 (upstream tag) -> rejected as upstream tag
asset list without czkawka-imgplus-windows-12.2.0-upstream-12.0.2-portable.zip -> no asset
```

## Invariants

- The updater never replaces the installation folder without a package entry containing
  `czkawka-imgplus.exe` and no unsafe, symlink, duplicate or reserved `history` entry.
- No user file outside the package is deleted before the replacement succeeds.
- The pending record is consumed once and only paths inside the updates folder or a matching
  backup folder are cleaned up.
- The update check compares only the fork version; the upstream marker is informational.

## Non-goals

- Automatic startup checks and prerelease channels.
- Updating non-Windows platforms or installer-based builds.

## Failure shapes

- A blocked network is reported as an update failure, not as up to date.
- A modified package fails size or checksum verification and is removed.
- A zip-slip or symlink entry is rejected before any file is moved.
- A failed directory rename rolls back to the old build and keeps `history\`.
- A second application instance blocks the install before the app closes.
