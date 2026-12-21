# Images with QR codes - design

## Pipeline

1. `DirTraversalBuilder` collects supported image files with the existing extension, size,
   exclusion and hard-link filters.
2. When archive mode is enabled, a second traversal collects `.zip`, `.jar`, `.cbz`, `.7z`,
   `.cb7`, `.rar` and `.cbr` files instead. Archive sizes are not filtered by the image size
   limits.
3. `archive.rs` opens each archive, lists its image members from the central directory, skips
   directories, symlinks and `__MACOSX` metadata, and sorts page names naturally. Every member
   records the archive path, archive size, archive modification date, member index, name, CRC32
   and uncompressed size.
4. A cache entry keyed by path, size and modification date skips unchanged files. In archive
   mode `archive_cache.rs` stores one record per archive (path, size, modification date, last
   seen) with every decoded member: index, name, CRC32, uncompressed size, dimensions, payloads
   and hashes. Empty-payload members are cached too. A scan reuses a member only when the
   archive metadata and the member identity match; a changed archive, changed member, corrupt
   file or other version is a miss. The cache file uses its own versioned name
   `cache_images_with_qr_archives_<params>_<version>.bin`, is capped by evicting the least
   recently seen archives and is recognized by the cache cleaner.
5. For a new or changed file, `decode.rs` loads it once, decodes QR codes from the luma image,
   retries with inverted luminance when the first pass finds nothing, and computes perceptual
   hashes only when at least one code was found. An archive member is read from the archive into
   memory and decoded from bytes; the bytes are dropped immediately.
6. `grouping.rs` picks a bucket key from `QrGroupingOptions`:

   | group_by_archive | compare_within | compare_across | Bucket key | Clustering |
   | --- | --- | --- | --- | --- |
   | on | off | ignored | Archive(path) | none |
   | on | on | ignored | ArchiveAndPayload(path, payloads) | inside bucket |
   | off | on | off | ArchiveAndPayload(path, payloads) | inside bucket |
   | off | off | off | Payload(payloads) | none |
   | off | any | on | Payload(payloads) | global |

   Loose images always use `Payload(payloads)` with global clustering. The defaults are
   `group_by_archive = true`, `compare_within_archive = false`,
   `compare_across_archives = false`, so an archive is one group and a removal rewrites only
   that archive. While archive grouping is on, cross-archive comparison is ignored.
7. Inside a clustered bucket, a BK-tree over the perceptual hashes and a disjoint-set union
   build visual clusters. A non-clustered bucket becomes one group with `compared = false` and
   every difference 0 in natural page order (`archive::natural_cmp` on the member name).
   The cluster anchor is the largest file; every other entry stores its minimum hash distance
   to the anchor and the cluster is sorted by that distance. Archive groups are ordered by
   archive path when the grouping is archive-scoped; otherwise groups stay sorted by total size
   descending.
8. Krokiet converts each group into a synthetic header row plus one row per file. The header
   carries the archive name and path, total size, modification date, distinct payload count and
   a payload summary (`N different QR content sets` when the group spans several sets). Rows
   and headers leave the Similarity column empty when `compared` is false. For an archive
   member it extracts only the QR hits to a temporary preview directory and points the hidden
   preview column at that copy. The extraction is its own progress stage
   (`ImagesWithQrStage::ExtractingPreviews`): it reads one archive at a time, sends one progress
   update per archive and stops between archives when a stop is requested. The preview path is
   written into the tool entry itself, not a
   throwaway copy, so the in-place refresh after a removal keeps the identity of every surviving
   row. The directory name includes a per-scan timestamp and counter, so a
   concurrent or restarted scan never deletes another scan's previews. The visible path and name
   stay `archive.zip > member.jpg`. The grid header subtext prefers the archive name followed
   by the payload summary.
9. The row keeps the member identity in hidden integer columns (`ArchiveMember`, index, CRC32,
   uncompressed size, archive size and modification date). Removal rebuilds the member from
   those columns, so sorting or filtering the table cannot change which member is removed.
   The row diff identifies a QR header by archive path, archive name, payload and payload
   count, so equal-payload headers from different archives stay distinct.
10. Group sorting lives in `krokiet/src/features/images_with_qr/sort.rs`. One `GroupSortKey`
    is selected either by a column header or by the group sort control in the QR toolbar.
    Whole groups move together and the rows inside a group are sorted by the matching column
    key (page count leaves the members in page order). The toolbar writes the same GuiState
    sort mode/column as the table header, and the in-place refresh replays the group sort
    state. A new scan resets the sort state to archive name ascending.

## Data model

```text
ImagesWithQrEntry
  path, size, width, height, modified_date
  payloads: Vec<String>
  hashes: Vec<Vec<u8>>
  difference: u32
  archive: Option<ArchiveMember>
  preview_path: Option<PathBuf>  // temporary UI copy, never serialized

ArchiveMember
  archive_path, archive_size, archive_modified_date
  index, name, crc32, uncompressed_size

QrImageGroup
  payloads: Vec<String>       // sorted union for an archive group without comparison
  files: Vec<ImagesWithQrEntry>
  compared: bool              // false leaves the similarity column blank
```

`SavedResults` also stores `QrGroupingOptions` with `serde(default)`, so a session saved before
the option existed restores with archive grouping on and comparison off. The restored tool uses
the saved grouping; the current preset applies to the next scan.

The loose-image cache stores empty-payload entries too, so a repeated scan does not decode the
same non-QR image again. Archive members use the separate per-archive cache above; the preview
path is never cached. A solid 7z or RAR archive can still be decompressed up to the wanted page
because reading any member needs the shared stream; the cache then only avoids image decoding.

Archive limits are deliberately defensive: 100,000 image members, 8 GiB of uncompressed image
data per archive and 500 MB per member. A corrupt, encrypted or oversized archive produces a
warning and does not abort the scan. The byte decoder does not apply EXIF orientation; QR
detection is rotation tolerant, and archive mode never mixes archive members with the
EXIF-rotated folder files.

## Removal pipeline

`rewrite.rs` owns plan and execute; `rewrite_journal.rs` owns the journal, the sibling file
names and crash recovery.

```text
plan_removals(members)
  group by archive path, reject an empty selection
  reject two different identities for the same member index
  compare archive size/mtime with the scan record
  open the archive, verify every selected member by index/name/CRC/size
  estimate the new archive size (ZIP: old size minus removed compressed payloads;
  RAR/7z conversion: uncompressed kept entries plus per-entry overhead)
  sum the estimates per volume and refuse the plan when the free space is smaller
  count all entries and the remaining entries, sum the selected bytes

execute_removals(plans, stop_flag, progress)
  recover_archive(archive) if a journal exists
  whole archive selected -> move it to the recycle bin
  otherwise rewrite:
    <archive>.czknew-<pid>-<n>   new archive, raw copy of the kept entries
    <archive>.czkold-<pid>-<n>   backup of the old archive during the swap
    <archive>.czkjournal.json    recovery state
```

The rewrite copies `0..archive.len()` and skips the selected indexes. Kept entries use
`by_index_raw` and `raw_copy_file`, so compressed payloads are not decompressed or recompressed.
The archive comment is copied with `comment()` and `set_raw_comment`. Directories, symlinks and
non-image entries are copied like any other kept entry.

Verification reopens both archives and compares entry count, every kept entry's name, CRC32 and
uncompressed size, and the comment. Only after that does the swap run: rename original to backup,
rename temporary to original. A failure in the second rename restores the backup.

The journal state is written for diagnosis only. Recovery branches on the files that exist and on
whether the archive opens, never on the recorded state:

| State | Written when |
| --- | --- |
| `Planned` | The journal is created before the rewrite starts |
| `TempWritten` | The new archive is complete |
| `Verified` | The new archive passed verification |
| `Swapped` | The original was replaced and the backup exists |
| `BackupTrashed` | The swap is complete and the backup is gone |

Recovery removes the temporary file, then:

- the original is missing: rename the backup back;
- the original opens and a backup remains: keep the new archive and trash the backup;
- the original does not open and a backup remains: restore the backup.

A failing recycle-bin move keeps the journal at `Swapped` and the backup beside the archive. Every
later removal attempt retries the trash first; while it still fails the archive is skipped with the
trash error, so the user has to restore the recycle bin or remove the leftover backup before that
archive can be rewritten again (decision 0002).

The journal is read before every later removal attempt on that archive, and an archive scan
recovers every journal it finds under its roots before listing the archives, so a crash between
the two swap renames is repaired by simply scanning the folder again. There is no startup
directory walk; the manual testing steps cover the removal and the scan variants.

The old archive goes to the system recycle bin. If the trash call fails, the operation still
returns `Removed` with `backup_left`, the journal stays at `Swapped`, and the UI reports the
backup path. The backup is never permanently deleted as a fallback.

## UI

- The archive-mode action button (`Remove from archives...`) is visible only while the runtime
  `GuiState.images_with_qr_archive_mode` is true, not while the settings checkbox is true.
- The button asks `Callabler.prepare_archive_removal()`. Rust builds the plan, fills the
  confirmation text with the archive count, member count, freed bytes, the estimated bytes to
  write, the storage endurance advice and a compact per-archive line, stores the plan and shows
  `PopupRemoveArchiveMembers`. The collapsible archive note under the settings checkbox states
  the same disk cost and advice.
- Confirming calls `Callabler.remove_archive_members()`. The plan is taken exactly once, the
  worker runs `execute_removals` with the existing progress channel and stop flag, and each
  archive produces one structured outcome.
- A successful run sets `processing = false`, reports the structured summary in the info panel
  and refreshes the QR rows in place: removed members disappear, kept members of a rewritten
  archive get their shifted index and new archive metadata, the saved session is rewritten and
  the current group sort state (column header or toolbar control) is replayed. No scan is
  started. A run that changed nothing only reports the result.
- The refresh never replaces the whole result model. It computes the new rows from the tool
  state, sorts them the same way the table is currently sorted, and replays a row diff on the
  live `VecModel`: removed rows raise a remove event, inserted rows are appended at their final
  index and a kept row is only rewritten when its content changed. The thumbnail model is spliced
  in lockstep, so an image never moves to another file and no thumbnail is cleared. Because
  Slint compares models by pointer, assigning a new model would rebuild every tile; the diff is
  what keeps the grid (and its scroll offset) still.
- A scan is read-only; only this explicit confirmed action writes.

## Decoder

`rqrr` is a pure-Rust QR reader, so the default build stays free of native dependencies. The
reference userscript used `qr-scanner` with `inversionMode = both`; the Rust slice reproduces
that behaviour by running the decoder on normal and inverted luma images.

`rqrr` 0.11 can panic on degenerate grids (rqrr#59). `process_entry` wraps each image in
`catch_unwind` and turns a panic into a per-image error, so one pathological file cannot abort
the scan or leave the UI waiting for a scan that never ends. This isolation exists only in a
`panic = "unwind"` build; the `fastest` profile sets `panic = "abort"`, so a decoder panic there
terminates the process instead of producing one error.

The reference's final-ten-pages scan, two-non-QR tolerance, gap filling and URL allow-list are
deliberately not ported. They describe a site-specific ad-page cleanup, not a reusable image
tool.

## UI slice

- `krokiet/src/features/images_with_qr/` owns scanning, row conversion, the payload preview and
  the temporary extraction of QR hits from archives. The process keeps the current and the
  previous preview directory, removes a previous one when the next scan starts, removes folders
  older than 24 hours at startup and removes the current ones at exit.
- `krokiet/ui/features/images_with_qr/list.slint` owns the table.
- The QR tab hides delete, move and trash while archive mode is enabled.
- The QR sub-settings are split into `Archive scan options` (scan archives, group by archive,
  compare within, compare across, collapsible format/cost note) and `Page comparison` (hash
  size, hash algorithm, resize algorithm, geometric invariance, max difference). The comparison
  controls are disabled while archive scanning is on and no comparison mode is enabled; they
  stay active for loose images. `Compare pages across archives` is enabled only when `Group
  results by archive` is off.
- The QR toolbar carries a group sort ComboBox and an ascending/descending button. Column headers
  and the toolbar share the same `GuiState` sort state; the table header arrows follow the
  toolbar and a column click updates the toolbar.
- Upstream Krokiet files only add the tab, model, actions, settings and translation seams.

## Invariants

- Payload grouping happens before visual grouping.
- Visual similarity never merges two payload buckets.
- A one-file cluster is kept.
- Decoded payloads are not written to a log.
- An archive member is identified by archive path, member index and CRC32, never by name alone.
- A scan is read only: no member is deleted or rewritten.
- A removal rewrites exactly the planned archives, once each.
- The original archive is replaced only after the new archive passes verification.
- The old archive is never permanently deleted by the removal; it goes to the recycle bin or is
  kept as a reported backup.
