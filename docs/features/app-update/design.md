# App update - design

## Update source

`CZKAWKA_UPDATE_REPO=owner/repo` is read at compile time. Without it the update check reports
`NotConfigured` and makes no request. The latest release comes from
`https://api.github.com/repos/<repo>/releases/latest`; release assets and the page URL are trusted
only when they point at the same GitHub repository. The release tag must be
`<fork>-upstream-<base>`; a plain upstream tag is rejected. `upstream-version.txt` at the project
root is included into the binary and is the source of the `-upstream-` marker. The Cargo version
is the fork version and follows the upstream increment sequence. The release workflow builds
with `CZKAWKA_UPDATE_REPO` set to the current GitHub repository and publishes the portable ZIP,
the 7z archive and `SHA256SUMS.txt` under the matching display tag.

## Check and download

The check state machine classifies network, timeout, rate-limit, HTTP, malformed release,
malformed tag, upstream tag and missing asset failures separately. Download reads
`SHA256SUMS.txt`, streams the exact portable ZIP into `updates/<asset>.part`, hashes it while
writing, checks the advertised byte count and SHA-256, removes the `.part` on every failure and
renames it atomically after success. `updates/` lives next to the cache folder under the local
application data directory. An advisory file lock (`updates/update.lock`) prevents two update
transfers in the same profile.

## Install plan and execution

The plan/validate/execute split is:

1. `plan.rs` checks the portable executable name, running instances, writable install and parent
   folders, free space and ZIP structure before the app closes.
2. `flow.rs` re-verifies the downloaded file, builds a validated `UpdateJob`, copies the running
   executable to `updates/helper-<stamp>.exe`, writes `pending.json`, then starts the helper
   detached. The app requests a normal event-loop exit so settings are saved.
3. The helper starts in the updates folder, waits for the application processes under the install
   folder to exit, extracts the ZIP into a sibling `.update-<stamp>` folder, swaps the install
   folder to `.old-<stamp>` and the new folder into place, moves `history\` from the old folder to
   the new one, and starts the new executable. Any failure restores the old folder and restarts
   the old build. The backup stays until the next launch reports the applied version and removes
   it.

The package reader rejects absolute paths, drive prefixes, `..`, symlinks, duplicate names,
reserved `history` entries, too many entries, too large uncompressed data and a missing
`czkawka-imgplus.exe`. The pending cleanup accepts only packages inside `updates/` and backup
folders matching the install folder name and `.old-` prefix.
