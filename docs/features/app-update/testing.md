# App update - testing

## Automated

```powershell
cargo test -p krokiet features::app_update
cargo check -p krokiet
```

The tests cover version parsing and comparison, GitHub release parsing, trusted asset URLs,
checksum parsing, check failure states, streamed download verification and cleanup, package
inspection and extraction, install preflight planning, pending report cleanup, install flow and
helper swap/rollback.

## Manual Windows pass

Use a portable copy of the release build and a test public release, never the source checkout.

1. Build a development binary without `CZKAWKA_UPDATE_REPO` and confirm the About page says no
   update repository is configured and makes no request.
2. Build with `CZKAWKA_UPDATE_REPO` pointing at the empty public repository and press
   `Check for updates`; confirm the popup reports no published release.
3. Publish a test release containing the exact portable ZIP and `SHA256SUMS.txt`, start the
   portable copy and confirm the update version, notes and download button appear.
4. Cancel a download and confirm no `.part` file or package remains in the updates folder.
5. Download an update, confirm the verified state, choose `Restart and install`, and confirm the
   application restarts with the new version while `history\` is preserved.
6. After the restart confirm the previous-update report appears once and the old backup folder is
   removed.
7. Corrupt a downloaded package before choosing restart and confirm the install is refused without
   replacing the application.
8. Run a second instance from the same folder and confirm the update is blocked until it closes.

## Public release verification

After a real public release is published by `.github/workflows/release-windows.yml`, verify the
update path from a portable copy of the previous release rather than from the source checkout:

1. Confirm the public release tag is `<fork>-upstream-<upstream>`, for example
   `12.1.0-upstream-12.0.2`, and that it includes the exact portable ZIP, the `.7z` archive and
   `SHA256SUMS.txt`.
2. Confirm the release binary reports the same display version in the About page.
3. Start a portable copy of the previous release built with the same public update repository,
   press `Check for updates` and confirm the new release is offered with its notes.
4. Download the update and confirm the checksum verifies against the published
   `SHA256SUMS.txt`.
5. Choose `Restart and install`, confirm the new version starts, `history\` is preserved, and the
   old backup and package are removed after the next-launch report.
