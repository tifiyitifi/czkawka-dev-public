# Images with QR codes - testing

## Automated

```powershell
cargo test -p czkawka_core --lib images_with_qr
cargo check -p krokiet
cargo test -p krokiet
```

The core tests generate their QR fixtures at runtime with the `qrcode` dev-dependency, so no
binary fixture is stored in the repository. They cover normal, inverted, one-file,
same-content, different-content, broken-image, decoder-panic, archive-member, natural-order,
metadata, changed-member, corrupt-archive, content/path/hash grouping fallbacks, archive scope
selection, archive group sort order, hash/cache isolation, dry-run, rewrite, whole-archive,
changed-archive, read-only archive, archive limits, preview extraction, swap-failure,
journal-recovery, trash-failure and cancellation cases. The decoder-panic case uses the public
rqrr#59 reproduction input, which makes rqrr 0.11 panic on a 43x43 grayscale image. It is only
meaningful in an unwinding build; `panic = "abort"` cannot isolate the panic. Krokiet tests cover
the archive and folder header content, empty similarity when comparison is off, group sort
adjacency and column mapping, header identity in the row diff and grouping mode/hash migration
plus persistence.

## Manual Windows pass

1. Build and install the Windows release.
2. Open `Images with QR Codes` from the left panel.
3. Add a folder containing at least one QR image and press Scan.
4. Confirm the group header shows the decoded content and the preview works. Confirm the
   Similarity column is empty and no perceptual hashes are computed by default.
5. Add a second copy with the same content and confirm it joins the same group. Check
   `Calculate perceptual hashes`, confirm the grouping radio switches to visual similarity and
   same-content copies still group; switch to `By QR content` and confirm the radio changes while
   hashes are not calculated.
6. Add a different QR code and confirm it forms a separate group.
7. Confirm a one-file QR group remains visible. Choose `By folder or archive path` and confirm
   loose images from one folder form one group with the folder name in the header.
8. Enable `Scan images inside archives (ZIP/CBZ/7z/RAR)`, add a folder with two `.cbz` files
   containing QR pages. With `By folder or archive path` each archive is one group ordered by
   archive path and the header shows the archive name and path. With `Calculate perceptual
   hashes` off, archive results fall back to QR content grouping and the visual-hash radio is
   disabled with a fallback hint.
9. Confirm the preview shows the page, Similarity stays empty while comparison is off, and
   delete, move and trash are not available while archive mode is enabled.
10. Enable `Calculate perceptual hashes`, `Compare pages inside one archive`, and rescan an
    archive with visibly different pages sharing one QR payload: it splits into subgroups.
    Select `Compare pages across archives` and confirm `Compare pages inside one archive` is
    cleared; rescan identical pages from two archives and confirm they merge into one group.
    With neither comparison selected, archive pages fall back to a content group with no
    Similarity.
11. Sort groups by path/archive, page count and total size from the QR toolbar, then click the
    matching column headers: whole groups reorder and headers stay attached to their rows.
    Sort by page count and confirm pages inside each archive keep page order. Start a new scan
    and confirm the sort resets to path/archive ascending.
12. Add a corrupt `.cbz` next to a valid one and confirm the valid archive still produces a
    group and the corrupt one only produces a warning.
13. Scan a folder with many archives and press Stop: the run ends promptly and no further archive
    is opened. Start another scan immediately and confirm its previews appear while the stopped
    scan's previews are still readable.
14. Note the `czkawka-imgplus-qr-preview-*` folder under `%TEMP%` while two scans are visible, then
    close the app. Confirm the current and previous folders are gone; a day-old folder is removed
    on the next start.
15. Right-click a loose QR row and choose `Show in file manager`: Explorer opens with the image
    selected. Repeat on an archive row: it selects the `.cbz` file. Delete the file without
    rescanning, choose the action again and confirm its folder opens.

## Manual removal pass on Windows

Never run this on the source library. Copy one real `.cbz` into a scratch folder first.

1. Scan the scratch folder in archive mode.
2. Mark one QR page and click `Remove from archives...`.
3. Confirm the dry-run popup shows the archive count, the member count, the freed size and one
   line per archive. Confirm no new file appeared in the folder yet.
4. Confirm the removal; wait for the progress bar and the summary.
5. Open the rewritten archive in a ZIP reader and confirm the page is gone, the other pages and
   `ComicInfo.xml` open, and the page order is unchanged.
6. Confirm the old archive is in the recycle bin and no `.czknew`, `.czkold` or
   `.czkjournal.json` file remains.
7. After the automatic refresh, confirm the removed page no longer appears, no scan starts and
   the other pages keep their identity. In grid mode the untouched groups must keep their
   thumbnails without a reload flash, the scroll position must not jump and a focused tile that
   still exists must stay focused.
8. Repeat with every page of a copy selected: the whole archive goes to the recycle bin and no
   empty archive is written.
9. Change the `.cbz` after the scan (for example append a byte), then try removal: the plan must
   be rejected and the archive must stay untouched.
10. Make the `.cbz` read only and try removal: it must be skipped with a reason.
11. Simulate an interrupted swap by renaming the archive to its `.czkold-*` name next to a
    hand-written `.czkjournal.json` with state `Swapped`, then scan the folder in archive mode:
    the original must be restored and listed. Repeat with a removal on that archive: the
    original must be restored before the new plan runs.
12. Repeat on a copy of a `.cbr`: the popup must name the `.cbz` target, the converted `.cbz` must
    open with the kept pages, the source must be in the recycle bin, and the rows must point at
    the new file.
13. Put an existing `.cbz` next to a `.cbr` copy: planning must be refused and no file written.
14. Toggle `Scan images inside archives (ZIP/CBZ/7z/RAR)` and check the sub-settings: grouping
    defaults to visual similarity but hashes are off, so the visual-hash radio is disabled and
    the fallback hint says results are grouped by QR content; the archive comparison boxes are
    hidden until hashes are on and visual hash mode is selected; hash controls are disabled
    unless hashes are actually used. Expand the note under the options: it must start collapsed
    and explain the supported formats, path grouping, the conversion, the disk read/write
    cost, the storage endurance advice and that each archive is written once when all pages are
    removed together. Check that an explicit grouping radio and hash choice survive closing and
    reopening the app.
15. Confirm the removal popup states the estimated write size, the required free space, that the
    old archive stays in the recycle bin until it is emptied, and the storage advice.
16. Fill the target drive (or simulate a small volume) so the plan needs more space than is free:
    planning must fail with the needed and available sizes and leave the folder untouched.
17. Scan an archive folder with caching enabled, close and reopen the app, and scan the same
    folder again: the second scan must finish without decoding unchanged members (check the
    `cache_images_with_qr_archives_*.bin` file appears in the cache folder). Remove one page,
    scan again: only the rewritten archive is decoded again.

## Known environment limit

On Windows `just fix` dispatches to `script/fix-fork.ps1 -SkipTests`; the deprecated GTK frontend
is not a workspace default member, so the gate no longer compiles it. `cargo test --workspace`
still includes `czkawka_gui` and needs `pkg-config`/GLib on this host. Use the package-scoped
checks:

```powershell
just fix
just fix_fork
cargo clippy -p czkawka_core -p czkawka_cli -p krokiet --all-targets
```
