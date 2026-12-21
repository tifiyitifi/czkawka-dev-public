# Images with QR codes - requirements

## Requirements

- WHEN a supported image contains a decodable QR code, THE SYSTEM SHALL include that image in
  the result.
- WHEN a QR code is inverted, THE SYSTEM SHALL detect it by retrying the image with inverted
  luminance.
- WHEN one image contains several QR codes, THE SYSTEM SHALL use the sorted, deduplicated set
  of decoded contents as its grouping key when payload grouping is active.
- WHEN payload grouping or page comparison is active, THE SYSTEM SHALL never place two
  different QR content sets in the same group.
- WHEN two loose images, or two archive pages with page comparison enabled, have the same QR
  content set and their perceptual hashes are within the configured maximum difference, THE
  SYSTEM SHALL place them in the same group.
- WHEN two loose images, or two archive pages with page comparison enabled, have the same QR
  content set but their hashes are farther apart than the configured maximum difference, THE
  SYSTEM SHALL place them in different groups.
- WHEN a loose image, or a page when archive comparison is enabled, has no same-content
  visually similar partner, THE SYSTEM SHALL show it as a one-file group.
- WHEN comparison is disabled for a group, THE SYSTEM SHALL leave its members at difference 0
  and show an empty Similarity column.
- WHEN an image cannot be decoded, THE SYSTEM SHALL report an error and continue the scan.
- THE SYSTEM SHALL never log decoded QR payloads.
- WHEN archive scanning is enabled, THE SYSTEM SHALL scan the image members of `.zip`, `.jar`,
  `.cbz`, `.7z`, `.cb7`, `.rar` and `.cbr` files in the selected paths and ignore loose image
  files.
- WHILE archive grouping is on and archive comparison is off, THE SYSTEM SHALL place every QR
  page of one archive in exactly one group and order the groups by archive path.
- WHEN within-archive comparison is on, THE SYSTEM SHALL split an archive group into visual
  similarity subgroups inside that archive.
- WHEN cross-archive comparison is on and archive grouping is off, THE SYSTEM SHALL allow
  similar pages from different archives to share a group; while archive grouping is on, it
  SHALL be ignored.
- WHEN archive grouping is off and both comparisons are off, THE SYSTEM SHALL keep payload
  groups without visual clustering.
- WHEN page comparison is off, the Similarity column SHALL be empty for rows and group headers.
- WHEN an archive group header is shown, THE SYSTEM SHALL show the archive file name and path in
  the table columns and prefer the archive name in the grid header subtext; a group with
  several QR content sets SHALL show their count instead of one payload.
- WHEN the user sorts QR results from a column header or the group sort control, THE SYSTEM
  SHALL reorder whole groups, keep each header directly before its rows and keep page order
  inside a group when sorting by page count. The in-place refresh after a removal SHALL replay
  the same group sort state.
- WHEN old presets or saved sessions lack the new grouping keys, THE SYSTEM SHALL load the
  defaults: group results by archive on, comparison within and across archives off.
- WHEN an archive is listed, THE SYSTEM SHALL filter its members to supported images, skip
  `__MACOSX` metadata and sort page names in natural order.
- WHEN an image member is decoded, THE SYSTEM SHALL keep its archive path, member index, CRC32,
  uncompressed size, dimensions, payloads and perceptual hashes, and SHALL NOT keep the image
  bytes.
- WHEN a member changes between listing and decoding, THE SYSTEM SHALL report an error for that
  member and continue.
- WHEN an archive is corrupt, encrypted or over the member or size limit, THE SYSTEM SHALL report
  a warning and continue with the remaining archives.
- WHILE archive scanning is enabled, THE SYSTEM SHALL NOT delete, move or rewrite archive
  members during the scan.
- WHEN the user marks archive rows and requests removal, THE SYSTEM SHALL build a plan from the
  recorded member identities and SHALL write nothing before confirmation.
- WHEN the plan is accepted, THE SYSTEM SHALL rewrite each affected archive once, remove
  exactly the selected members, keep every other entry and the archive comment unchanged, and
  verify the new archive before replacing the original.
- IF any selected archive or member changed after the scan, THEN THE SYSTEM SHALL reject the
  plan and leave the archives untouched.
- IF replacing the original archive fails, THEN THE SYSTEM SHALL leave the original archive
  readable and remove the temporary file.
- WHEN every entry of an archive is selected, THE SYSTEM SHALL move that archive to the recycle
  bin instead of writing an empty archive.
- WHEN the old archive cannot be moved to the recycle bin, THE SYSTEM SHALL keep the rewritten
  archive, keep the backup file and report its path.
- WHEN images are removed from a RAR or 7z archive, THE SYSTEM SHALL write a verified ZIP (CBZ
  for comic sources) next to it and SHALL move the source to the recycle bin only after the new
  archive opens.
- WHEN the conversion target already exists, THE SYSTEM SHALL refuse the plan and write nothing.
- WHEN a removal plan rewrites or converts archives, THE SYSTEM SHALL estimate the written
  size per archive, sum it per volume and refuse the plan before writing when the target volume
  has less free space.
- WHEN the free space of a target volume cannot be read, THE SYSTEM SHALL refuse the plan and
  report the reason.
- THE confirmation popup and the archive note SHALL state the disk read and write cost, the free
  space needed, that the old archive stays in the recycle bin until it is emptied, which storage
  types tolerate the writes and that all pages to remove should be selected in one operation so
  each archive is written only once.
- WHEN a removal is interrupted, THE SYSTEM SHALL recover the affected archive from its journal
  before the next removal attempt on that archive.
- WHEN a removal changes at least one archive, THE SYSTEM SHALL refresh the affected result rows
  in place (shifted member indexes, new archive metadata) and SHALL NOT start a scan.
- WHEN the in-place refresh runs, THE SYSTEM SHALL patch the live result model by row identity,
  SHALL keep the decoded thumbnails and the focus of the surviving rows and SHALL keep the first
  visible group at the same viewport position.
- WHEN the user asks to show a QR result in the file manager, THE SYSTEM SHALL select the loose
  image, or the archive file for an archive member, and SHALL open the parent folder when the
  file is gone.
- WHEN archive scanning finds an unchanged archive and member identity, and caching is enabled,
  THE SYSTEM SHALL reuse the cached QR result, dimensions and hashes for that member, including
  members without a QR code, instead of decoding the image again.
- WHEN a cached archive or member changes, or the cache file is corrupt or from another version,
  THE SYSTEM SHALL ignore that cache record and decode the member again.
- THE SYSTEM SHALL bound the archive cache by evicting the least recently seen archive records,
  and the cache cleaner SHALL recognize the archive cache file.

## Examples

| Input | Expected |
| --- | --- |
| One 320 px PNG with `https://example.test/single` | One group with one file |
| The same QR rendered with inverted luminance | One group with one file |
| Two loose PNGs with `https://example.test/shared` | One group with two files |
| One loose image with `a` and one with `b`, identical hashes | Two groups, one file each |
| One loose image with `a+b` and one with `b+a` | One group with two files |
| One valid loose QR file and one broken PNG | One group; one error entry |
| A `.cbz` with `pages/001.png` carrying a QR code | One group whose file shows the archive and member; the header shows `book.cbz` and the archive path |
| Two `.cbz` archives each with QR pages | Two groups ordered by archive path, all pages of one archive in its group |
| One `.cbz` with `pages/10.png` and `pages/2.png`, archive comparison off | One group with pages `2.png` then `10.png`; all differences 0; Similarity column empty |
| The same `.cbz` with within-archive comparison on and dissimilar pages | Two groups inside that archive |
| Identical pages in `a.cbz` and `b.cbz` | Two archive groups by default; one two-file group when archive grouping is off and cross-archive comparison is on |
| Sort groups by total size descending | Whole groups move; the bigger group is first and each header stays directly before its rows |
| Sort groups by page count | Groups reorder by page count and pages inside each group keep natural page order |
| A loose QR image and a `.cbz` in the same folder | Archive mode returns only the archive member |
| A `.cbz` with `pages/2.png` and `pages/10.jpg` | The member order is `2.png`, `10.jpg` |
| A corrupt `.cbz` and a valid `.cbz` with a QR code | One group; one archive warning |
| A `.cbz` with pages 1-3 and `ComicInfo.xml`, page 2 marked | Pages 1 and 3 and `ComicInfo.xml` remain; page 2 is gone |
| A `.cbz` with every page marked | The whole `.cbz` is in the recycle bin; no empty archive is written |
| The `.cbz` changed after the scan | The plan is rejected and the archive is not touched |
| The old archive cannot enter the recycle bin | The new archive stays, the backup stays, its path is reported |
| A plan that needs more free space than the target volume has | The plan is refused before writing; the error names the needed and available sizes |
| A second scan of the same unchanged archive | Every member hits the archive cache; no image is decoded again |
| A cached archive rewritten after a removal | Its size and modification date changed, so its members are decoded again; other cached archives still hit |
| Show in file manager on a `.cbz` member | The archive is selected in Explorer; other platforms open its folder |
| Show in file manager after the file was deleted | The parent folder opens |

## Invariants

- A file path appears in at most one group.
- An archive member appears in at most one group.
- A group contains only images with one common QR content set.
- A group is never empty.
- A one-file group is valid and visible.
- The group order is deterministic for the same input.
- Archive groups are ordered by archive path, and pages inside an archive group are in
  natural page order.
- A group sort never separates a header from its member rows.
- Archive mode never mixes loose files with archive members.
- A scan performs no write or delete on the archives.
- A removal plan writes nothing.
- The rewritten archive contains exactly the original entries minus the selected members, in the
  original order.
- The original archive is replaced only after the rewritten archive passes verification.
- An archive is never presented as successfully rewritten while it is only partially written.

## Non-goals

- Decoding non-QR barcodes.
- Selecting images by the semantic meaning of a URL.
- Reading page position or a site allow-list from the reference userscript.
- TAR archives.
- Password protected archives and nested archives.
- In-place editing of an archive. Removal always writes a new archive and swaps it in; a RAR
  or 7z source is converted to ZIP/CBZ, so its container and extension change.
- Automatic removal of QR pages. The user must mark rows and confirm the plan.
