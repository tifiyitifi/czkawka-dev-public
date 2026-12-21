# 0001 - Rewrite the archive and swap it, never edit members in place

- Status: accepted
- Date: 2026-11-28
- Supersedes: none

## Context

A ZIP member cannot be removed in place. The central directory is variable length, every later
entry moves, and the local headers and the data descriptor are not designed for rewriting from
the middle of a file. Updating a single file in place would require shifting the compressed
payload and rebuilding the directory, which is exactly a full rewrite with extra write
amplification and no simpler failure model.

The QR slice scans archive members and keeps only `(archive_path, member_index, crc32,
uncompressed_size)` plus the decoded payloads. Removing a marked page changes every later member
index, so the old result rows are invalid the moment the archive changes.

The operation touches user data. A half-written archive is worse than a failed operation: a
reader cannot open it, and the original pages may be gone.

## Decision

1. One rewrite per archive, regardless of how many members are selected.
2. Kept entries are copied with `ZipArchive::by_index_raw` and `ZipWriter::raw_copy_file`, so
   compressed bytes, names and timestamps are not recompressed.
3. The archive comment and every non-selected entry, including `ComicInfo.xml`, are preserved.
4. The new archive is written to a sibling temporary file, verified (entry count, kept names,
   CRCs, sizes and comment), and only then swapped in.
5. The swap renames the original to a backup and the temporary file to the original path. A
   small JSON journal beside the archive records the state; a later removal attempt recovers
   from it.
6. The backup goes to the system recycle bin. If the recycle bin fails, the backup is kept and
   its path is reported. It is never deleted as a fallback.
7. Selecting every entry moves the whole archive to the recycle bin instead of writing an
   empty archive.
8. The plan is a dry run: it verifies the archive, the member identities and the remaining
   entry count without writing anything.

## Consequences

- Peak free space in the archive directory temporarily doubles for the affected archive.
- A rewrite changes the archive modification time and shifts every later member index, so the
  QR result rows are refreshed in place after a successful removal (see 0003).
- Crash recovery is best effort between the journal states; every intermediate state has a
  defined restore or keep rule.
- The operation is Windows-first because that is the only Krokiet target in this fork. The core
  code stays portable, but the manual verification is Windows only.
- RAR and 7z stay unsupported: their containers cannot be rewritten with the same guarantees.
