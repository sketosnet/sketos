# Music port and parity ledger

Draft for isolated fixture testing. Mobile Vault remains authoritative. No
catalog was opened or transferred. This app has no legacy database reader,
migration command, provider credentials or automatic submissions. Do not
point the test programs at a real library.

## Using the draft

Enable Files and Music. Family is selected on launch. Existing households
first enable Family sharing under Users & groups. A pre-existing group alone
does not activate sharing. Explicit membership
in the **Family** group is required even for the administrator. Both app
policies must permit the account. Family members with access can edit the
shared library, see history, undo and download. Choose **Personal** to work
privately. Enabling Music does not expose any existing Files entries.

**Files integration.** Treat the whole Music subtree as read-only shared
originals in the Family explorer. Even a recording in Music trash, a rejected
version or an upload that failed metadata extraction can still be readable
there. Restricting the Music app protects catalog access only. A future
per-item media policy must also gate the explorer before placing restricted
originals in that directory. Personal uploads, temporary transfers, analysis,
the database and app state stay outside the shared tree.

Import music accepts multiple browser files. An administrator can also
register a relative path under an approved folder. Alternatively choose a
verified revision from your Files. Choosing a personal original for Family
makes that revision available to the group. Files ownership stays with
the uploader. After an interrupted transfer, resume in Transfers and select
the completed file from Files. Music skips an already imported digest,
including a trashed version. The Files upload may still have stored another
copy. Registration does not copy bytes. Error imports remain in Files.

Use Songs or Albums for playback. Queue positions distinguish repeats.
Save the queue as an ordered playlist. Edit album to change credits, upload
a cover or define an edition and its expected positions. Missing positions
can reference a song on another album without copying bytes. Review shows
pending alternatives. Only explicitly selected versions are trashed.
History shows changes and offers undo for the latest eligible operation.
Imports are receipts and cannot be undone. A later conflicting change
blocks undo. An explicit restore returns a song to its current placement.

Install FFprobe for tag and technical metadata extraction. Without it,
the filename supplies a provisional title. FFmpeg with seekable fd input
is needed for local comparison. Review → Analyze unscanned songs processes
one recording at a time while the view is open. Completed samples are
cached. Comparisons are local. No audio is submitted to external services.
Playback depends on browser codec support.

## Integration and data model

- The [shared Family foundation](family.md) checks sharing, account status
  and membership with `family::allowed`. Family upload setup also checks
  `Workspace::family_root`. App permissions are additional. Portable storage
  uses the service writer, without per-account OS ownership.
- Family uploads publish to `Shared/Family/Music` relative to Originals.
  Personal uploads use the private Files workflow. Music job IDs are marked
  at creation by the server. Completion checks current membership and app
  access. The file catalog remains responsible for roots, verification,
  resumable writes, range responses, moves and backups.
- `POST /music-api` takes a Music launch token and JSON. The default library
  is Family. Only `personal: true` selects the signed-in person's catalog.
  `browse` accepts a section and offset, returns 100 rows at a time and the
  library version. The UI currently collects pages before filtering.
  `upload` starts a Files transfer to the selected collection. `import` takes file, revision,
  batch and operation. Each edit needs a unique operation and current version.
  Repeating an identical request returns its receipt. A stale write or reused
  operation with changed content conflicts. `batch` accepts up to 500 changes.
  `scan` takes an audio ID. `ticket` limits Family reads to a published revision.
- Schema v1 lives in the shared Library SQLite file. Audio references immutable
  file versions. Songs are independent placements. Slot expectations can be
  empty. The delta journal stores native before/after values for changed rows.
  Originals are never rewritten by metadata edits. Library snapshots include
  the tables. Back up originals separately. A coordinated restore, bulk
  historical import contract and reconciliation remain prerequisites for a pilot.

## Source inventory

Reviewed the source tree's Music routes, settings, import, playback and
processing paths plus server and browser modules. Numbers in parentheses
count top-level test declarations in each source suite, omitting the
`.test.js` suffix. These are inventory counts, not Sketos test results.
Mixed-domain suites include non-Music cases. The original service and tests
were not started.

| Area and source suites | Implemented in Sketos | Remaining parity work |
| --- | --- | --- |
| Import, storage, catalog, playback — music (3), unified-import (1), move-source (1), processing-view (3) | Resumable transfers, in-place registration, owner-scoped file selection, exact digest skips, per-item batch receipts, errors, tags, originals, seek | Mixed recursive ingestion, source cleanup policy, processing estimates, retry queue, compatible playback derivatives and catalog export |
| Albums, artists and grid — library-grid (9), music-album-filters (9), music-artists (1), artist-merge (1) | Search, grouped albums, disc order, status filters, aliases and undo | Incremental card refresh, provider status chips, full artist suggestions and filter combinations |
| Queue — music-queue (7) | Adapted insertion, reordering and restore helpers and all seven tests. Added persistent named playlists with repeats | Cross-browser autoplay checks. No named playlist implementation found in source |
| Organization — music-management (5), album-trash-http (1), music-album-membership (3), music-album-membership-http (1) | Selective bulk edits and trash, atomic batches, song/album edits, moves, independent shared placements, trash, restore and guarded undo | Destination preview and original-scale batch tests |
| Identification and editions — album-identification (9), album-workbench (34), album-release (3), album-release-http (2), music-review (25) | Manual edition, multiple discs, expected slots, missing song search, proposed mappings, cross-album fill, homemade mode, artist merge, edit history | Provider release discovery, staged multi-album comparison, complete ranking, contradiction handling and edition export |
| Audio evidence — music-features (2), music-fingerprint-status (3), recording-duplicates (4), review-duplicates (4), release-fingerprints (5) | Five spectral windows, cache per physical audio, recording IDs, title/artist and manual candidates, local comparison and protected decisions | Chromaprint, reference matching, mastering and offset variants, priority indexing, compatible analysis import |
| Review — music-group-review (23), music-album-confirm (1), music-alternatives (1), music-review-inbox (4) | Quality hints, manual preference, keep both, different, pending, direct group review, selective tag inheritance and provenance, history/undo | Album-wide staged confirmation, protected automatic choices, inbox dismissal and reopening on new evidence |
| Artwork — album-artwork (3), public-image (1) | Versioned local image, embedded artwork display and undo | Crop and validation, remote artwork |
| Scan workers — music-album-scan (7), music-lookup-activity (3) | Explicit local scan, progress, stop between songs, retry and cached results | Persistent worker queue, restart, provider activity and coverage tracking |
| External identification — music-identification (6), musicbrainz-queue (7), acoustid-transport (7), music-contributions (2) | Local proposed matches and recording edits, no external requests | Provider settings, rate limits, lookup and submission previews, consent, status and retries |
| Audio CD — audio-cd (2) | Import already extracted audio | Drive discovery, TOC and selected track extraction |

## Disposable verification

Run from this checkout. The browser fixture needs Node with Playwright and
Chromium available. The analysis fixture uses FFmpeg, FFprobe and libmp3lame.
HTTP and browser tests create their own disposable Core and bind port 0.

```sh
cargo build --locked --target-dir target/music --bin hearth-server
cargo test --locked --target-dir target/music --all-targets
cargo clippy --locked --target-dir target/music --all-targets -- -D warnings
node --test scripts/test-music-tools.mjs
python3 -B scripts/test-music.py target/music/debug/hearth-server
node scripts/test-music-ui.cjs target/music/debug/hearth-server
python3 -B scripts/test-large-files.py target/music/debug/hearth-server
```

The HTTP fixtures exercise sibling-account isolation, revocation, immutable
registration, range tickets, duplicate choices, provenance, rollback, undo,
playlist ordering, restarts, re-encodes and unrelated audio. The browser test
uses generated tagged audio and checks import, playback, editing, playlist
save, undo and a narrow viewport. Matching and queue tests are adapted from
the source's pure helpers. No live media, deployment or migration is involved.

## Backlog

- MusicBrainz release discovery from the album view with an AcoustID-assisted
  matching workflow similar to the Discogs picker. Validate and reuse the
  Vault import's local Chromaprint fingerprints, reference fingerprints,
  cached AcoustID recording lookups and comparison evidence. Generate missing
  fingerprints when requested, obey provider rate limits and preview proposed
  recording and release matches before applying album and track metadata.
