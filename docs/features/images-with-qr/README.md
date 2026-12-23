# Images with QR codes

Status: implemented for the Windows Krokiet desktop build.

The tool scans the selected image files, decodes the QR codes they contain, and lists the
pictures that carry at least one code. Pictures are grouped by QR content, by folder/archive
path, or by visual similarity when perceptual hashes are enabled. Different QR targets are
never mixed in one group, and a picture without a partner is shown as a one-file group.

## Scope

- One result row per image, under a synthetic group header that shows the decoded content
  summary.
- Normal and inverted QR codes are decoded. Rotated codes are handled by the decoder.
- Multiple codes in one image are sorted and deduplicated before they form the grouping key.
- Result grouping is a persisted radio choice: QR content, visual similarity (perceptual hash),
  or folder/archive path. The default choice is visual similarity, but perceptual hashes are
  calculated only when the separate opt-in checkbox is enabled (off by default) and the chosen
  mode actually uses them. Without hashes, visual similarity falls back to QR content grouping.
- In path mode, loose images are grouped by parent directory and archive members by archive
  path. Group headers show the directory or archive name and path.
- The same visual-similarity parameters as Similar Images are reused when hashes are enabled.
  Hashing is skipped entirely for content/path modes and for archive scans without a comparison
  scope.
- Existing preview, selection, delete, trash, move and save actions are reused for loose
  images.
- Show in file manager locates a result in the file manager: a loose image is selected, an
  archive member selects its archive, and a missing file opens its folder. Windows selects the
  item; other platforms open the folder.
- A source switch scans `.zip`, `.jar`, `.cbz`, `.7z`, `.cb7`, `.rar` and `.cbr` archives instead
  of loose images. The format is detected from the file content, not the extension. The scan
  itself is read-only: delete, move and trash stay hidden for archive rows.
- Archive results can be grouped by archive path (one group per archive), by QR content
  across archives, or by visual similarity inside or across archives. Visual comparison is off
  unless perceptual hashes are enabled and an archive comparison scope is selected; cross-archive
  and within-archive comparison are mutually exclusive. With comparison off, the Similarity
  column stays empty for rows and headers.
- Group-level sorting is available from any column header and from the group sort control in
  the tool toolbar: whole groups move together and keep each header before its rows. The in-place
  refresh after a removal replays the same sort state.
- Checked archive rows can be removed with an explicit action. It shows a dry-run plan with the
  estimated bytes to write and refuses the plan when the target volume lacks free space, then
  rewrites each ZIP archive once, verifies the new archive, swaps it in and moves the old
  archive to the recycle bin. RAR and 7z sources are converted to ZIP/CBZ instead, because those
  containers cannot be rewritten safely. The result rows are refreshed in place by a row diff;
  no scan is started and the grid keeps its thumbnails, scroll offset and focused tile. The
  confirmation popup and the collapsible note under the source switch explain the read/write
  cost, the free space needed, the recycle-bin retention, the endurance of SSDs, hard drives,
  SD cards and USB flash drives and advise selecting all pages at once so each archive is
  written only once.
- Archive members are listed from the central directory, filtered to images, natural-sorted and
  identified by archive path, member index and CRC32.
- Only QR hits are extracted to a temporary preview directory; every other member is decoded
  from memory and discarded. A scan keeps at most the current and previous folders, older ones
  are removed at startup and the current ones when the application exits.
- Corrupt, encrypted, oversized and unsupported archives are reported per archive and do not
  abort the rest of the scan.
- Decoded archive members are cached per archive (path, size, modification date and member
  identity) in `cache_images_with_qr_archives_*.bin`, including members without a QR code, so a
  repeated scan only decodes new or changed pages. Loose-image and archive cache file names carry
  whether perceptual hashes were calculated, so a no-hash cache is never reused by a hashing scan.
  A rewritten archive gets a new size and modification date, so its members are decoded again
  while the other archives keep hitting the cache. Solid RAR/7z archives still have to be
  decompressed up to the wanted page, so the cache only saves image decoding there.

## Non-goals

- Barcodes other than QR.
- Decoding QR codes from video frames or from a phone over MTP.
- A GTK, CLI or Android entry point.
- RAR, 7z and TAR archives beyond the formats above, encrypted archives and nested archives.
- Editing an archive in place. Removal always writes a new archive and swaps it in.
- The nHentai-specific page-position and URL allow-list heuristics from the local
  `qcoder.js` reference. Those are application policy, not a generic Czkawka feature.
- Logging decoded payloads. They stay in the result model only.

## Code map

```text
czkawka_core/src/tools/images_with_qr/
  archive.rs      format detection, shared identity/limits, ZIP listing and batched reads
  archive_7z.rs   7z/cb7 listing and one-pass member reads
  archive_rar.rs  RAR/CBR listing and one-session member reads
  archive_tests.rs  format, identity and limit tests
  archive_cache.rs  per-archive QR result cache, versioning, stale checks and eviction
  core.rs         loose-image and archive scanning pipelines
  decode.rs       QR decoding and opt-in perceptual hashing, from a path or member bytes
  grouping.rs     content buckets, path scopes and visual clusters
  rewrite.rs      plan/validate/execute archive member removal
  rewrite_journal.rs  journal state, atomic swap helpers and crash recovery
krokiet/src/features/images_with_qr/
  mod.rs          scan wiring, row conversion, preview extraction
  sort.rs         group-level result sorting shared by column headers and the toolbar
  remove.rs       row -> member identity, dry-run plan, removal worker and the in-place row diff
krokiet/src/features/result_reveal/
  mod.rs          result row -> file manager target, Windows Explorer selection and fallback
  tests.rs        target resolution and fallback decisions
krokiet/ui/features/images_with_qr/
  list.slint      result table
  grouping_radio.slint  radio row for the grouping mode
  remove.slint    dry-run confirmation popup
  archive_note.slint  collapsible format and conversion note under the source switch
docs/features/images-with-qr/
```

## Upstream seams

All seams carry a `// fork: images-with-qr` marker where the language allows a comment:

- `czkawka_core/src/tools/mod.rs`
- `czkawka_core/src/common/model.rs`
- `czkawka_core/src/common/progress_data.rs`
- `czkawka_core/src/lib.rs`
- `czkawka_core/src/common/basic_gui_cli.rs`
- `czkawka_gui/src/main.rs` (count adjustment only, no GTK UI)
- `krokiet/src/main.rs`
- `krokiet/src/features/mod.rs`
- `krokiet/src/features/result_selection/selection_ops.rs`
- `krokiet/src/connect_scan.rs`
- `krokiet/src/connect_sort.rs`
- `krokiet/src/connect_row_selection/mod.rs`
- `krokiet/src/common.rs`
- `krokiet/src/shared_models.rs`
- `krokiet/src/connect_translation.rs`
- `krokiet/src/connect_show_preview.rs`
- `krokiet/src/file_actions/connect_delete.rs`
- `krokiet/src/connect_row_selection/opener.rs`
- `krokiet/src/connect_row_selection/context_menu.rs`
- `krokiet/src/connect_row_selection/checker.rs`
- `krokiet/src/connect_row_selection/selection.rs`
- `krokiet/src/connect_select/mod.rs`
- `krokiet/src/connect_select/custom_select.rs`
- `krokiet/src/set_initial_scroll_list_data_indexes.rs`
- `krokiet/src/settings/model.rs`
- `krokiet/src/settings/mod.rs`
- `czkawka_core/i18n/en/czkawka_core.ftl`
- `krokiet/i18n/en/krokiet.ftl`
- `krokiet/ui/globals/common.slint`
- `krokiet/ui/globals/callabler.slint`
- `krokiet/ui/components/popup_context_menu.slint`
- `krokiet/ui/components/selectable_tree_view.slint`
- `krokiet/ui/features/thumbnail_grid/grid.slint`
- `krokiet/ui/globals/gui_state.slint`
- `krokiet/ui/globals/settings.slint`
- `krokiet/ui/globals/translations.slint`
- `krokiet/ui/main_window.slint`
- `krokiet/ui/screens/left_side_panel.slint`
- `krokiet/ui/screens/main_lists.slint`
- `krokiet/ui/screens/action_buttons.slint`
- `krokiet/ui/screens/tool_settings.slint`
- `krokiet/src/help/mod.rs`
- `krokiet/src/help/tools_media.rs`

## Reading order

`rules.md` first for the behaviour contract, then `spec.md`, then `design.md` and
`testing.md`.
