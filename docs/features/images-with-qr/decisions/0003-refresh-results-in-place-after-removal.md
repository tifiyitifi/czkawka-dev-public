# 0003 - Refresh the result rows in place after a removal

- Status: accepted
- Date: 2026-12-10
- Supersedes: none (amends the consequence of 0001)
- Amended by: 0004 (step 3 now updates rows by identity instead of rebuilding the model)

## Context

Decision 0001 re-scanned every archive after a successful removal because a rewrite shifts the
member indexes and changes the archive metadata. The rescan decodes and hashes every image
again, which costs far more than the rewrite itself, and it leaves the old rows on screen until
it finishes. A user removing one page from one archive sees a full scan instead of the removal.

The kept entries are copied raw, so their name, CRC32 and uncompressed size do not change. Only
the archive path, the member index and the archive size/modification time move. These are
exactly the fields the rows store for identity.

## Decision

1. After a successful removal, refresh the rows of the touched archives in place instead of
   scanning: drop the removed members, shift the kept indexes by the number of removed members
   below them, and write the new archive metadata.
2. Apply the same update to the in-memory tool state so preview, save and a later removal use the
   fresh identity.
3. Rebuild the model from the updated groups, clean empty group headers, clear the selection and
   replay the current column sort.
4. Rewrite the saved session so a restart does not restore stale identities.
5. If the archive metadata cannot be read after a successful rewrite, keep the rows and tell the
   user to run the scan again.

## Consequences

- The removal cost is the rewrite cost, not a second scan.
- The refreshed rows are valid for the next removal plan, which verifies the archive size,
  modification time, index, name, CRC32 and size.
- The tool keeps no stale state as long as every successful outcome produces a refresh.
