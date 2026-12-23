# 0004 - Update result rows by identity instead of replacing the model

- Status: accepted
- Date: 2026-12-11
- Amends: 0003 (the "rebuild the model and clear the selection" step)

## Context

Decision 0003 refreshes the QR rows after a removal without a rescan, but it still rebuilds the
whole result model: `set_images_with_qr_model` gets a fresh `ModelRc`, the thumbnail model is
reset to empty images and every tile is recreated. Slint compares `ModelRc` by pointer, so a new
model is indistinguishable from a different data set; the repeater drops all instances, every
tile fires `init`, and the grid has to reload what it already had. Because the thumbnail model was
cleared first, any tile whose image cannot be re-requested (negative cache, evicted entry,
unreadable preview) stays blank with no retry point, and the scroll anchor has to be guessed back.

A row is a stable entity across a removal: an archive member keeps its preview file and its name,
and a loose image keeps its path. Only the member index and the archive metadata move.

## Decision

1. Compute the new rows exactly as a rebuild would: same projection from the tool state, same
   current column sort, same empty-group cleanup.
2. Derive a row identity from the data the row already carries: for QR rows the extracted preview
   path, falling back to directory plus file name; two groups that share a payload are separated
   by their ordinal. The member index is never part of the identity because a rewrite shifts it.
3. Diff the old and the new key sequence with Myers and replay the result on the live `VecModel`:
   `remove`, `insert` and `set_row_data` instead of a new model.
4. Splice the thumbnail model with the same operations, so an image stays attached to its file.
   Only an inserted row starts with an empty image; the tiles request it as usual.
5. Keep the checkbox and the focus flag of a surviving row by identity, reset the index-based
   selection cache, and keep a row anchor across the rebuild of the grid rows: the first visible
   row keeps its offset while it survives, and a removed anchor falls back to the nearest
   surviving row before the viewport.
6. Fall back to the old replace-and-reset path when the live model is not a `VecModel` (a model
   restored or replaced by another code path).

## Consequences

- A removal produces one remove event per removed row; untouched groups keep their decoded images.
- The grid keeps the nearest surviving row under the pointer and the focused tile keeps its
  details strip.
- The diff is also the foundation for the same fix in the AntiDupl result list; that path still
  replaces its model and is handled separately.
- The identity is row data, not tool state, so a future projection change only has to keep the
  preview path (or path plus name) filled in.
