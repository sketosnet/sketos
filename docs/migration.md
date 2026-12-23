# Bringing a library over from The Vault

[Storage](storage.md) · [Applications](apps.md) · [Validation plan](verification.md)


The Vault remains independently usable. Planning does not authorize moving, renaming, deleting or upgrading a live collection.

## Start from a recoverable copy

A predecessor library can contain originals, music stored separately, edited metadata, SQLite state, generated previews, playback copies, external configuration and credentials. A metadata export can omit the media itself. Measure what is actually present instead of assuming a fixed layout or treating the total library size as the import size.

1. **Preserve.** Back up the source independently and verify that it can be read. Work from a quiescent copy or a coordinated snapshot. A live SQLite database in [WAL mode](https://www.sqlite.org/wal.html) can have committed state outside the main file. A [database backup](https://www.sqlite.org/backup.html) alone cannot coordinate the corresponding media tree.
2. **Inventory.** Record the source library ID, export or schema version, roots, external paths, item counts, byte totals, relationships and unreadable entries. Identify orphaned originals and records without files. Treat settings and databases as sensitive. Do not carry over service credentials, old login state or absolute paths automatically.
3. **Preview.** Show planned ownership, required space for a copy, staging, the new database and a separate backup. Flag duplicate candidates, unsupported formats, missing sidecars, names that collide by case or normalization and files outside approved roots. An existing open library provides no evidence that every household member should have access.
4. **Reuse and reorganize privately.** Map source IDs to stable destination IDs. Verify reusable NAS originals, relocate them within the same filesystem where possible, and transfer only missing content with established tools. Keep Mobile Vault as the independent source/fallback copy. Record verified files and source→destination paths in the Vault-side ledger. Begin with a private collection assigned to an explicitly chosen owner. Resolve disputed ownership before publishing.
5. **Reconcile.** Compare each expected byte length and digest against the destination. Compare dates, manual captions, playlists, album order, ratings, motion pairs and edits independently. Keep unknown originals and opaque sidecars. Label only reproducible derivatives as disposable. Report every exception for review.
6. **Prove the result.** Back up the new library and restore it to a different machine. Open representative items with independent software. Verify that a second household account cannot discover private media. Preserve the previous installation through cutover.

## A fixture that can catch silent loss

| Input | Expected result |
| --- | --- |
| Still photo, paired motion clip and edit sidecar | All three retain original bytes. The relationship survives import, backup and export. Ambiguous pairings require review. |
| Two different files both named `IMG_0001.HEIC` | Distinct logical items survive. Neither overwrites the other. |
| Same audio bytes in two playlists with different order | Each playlist and position survives even if the payload is stored once. |
| Caption containing a family member's name | Private until shared. Logs and diagnostics omit the caption. |
| Missing external music root halfway through import | Pause that root and show incomplete coverage. On return, verify volume identity and resume without duplicates. |
| Source updated after the inventory | Identify changed items, preserve both versions and require another reconciliation before switching. |

## Cutover and fallback

Keep one writable source during the trial. Freeze changes briefly for the last comparison or repeat an explicit delta import. Require zero unexplained omissions before switching. If the new installation fails before accepting edits, resume the preserved source. If it has already accepted edits, preserve both and reconcile the differences before returning to the previous app. Automatic bidirectional synchronization is outside this plan.

An import and a backup solve different problems. Decommissioning the old library is a separate owner decision.
