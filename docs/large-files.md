# Large files and existing originals

Files supports originals up to **1 TiB per file**, without base64 encoding or
loading the whole original into memory. Small existing Files records (up to
4 MiB) still use their original compatible format. Photos now has private metadata/EXIF, viewing/previews, native video playback, ordered albums and Live Photo/sidecar relationships (see [parity ledger](photos-parity.md)); The [Music draft](music.md) also uses this catalog. These file APIs contain no Vault-specific migration code.

## Use Files

Drop files or folders into an upload form, then add more or remove individual
items before confirming. Shared Files keeps the folder hierarchy and accepts
files up to 4 MiB each. Personal Files imports folder contents into a flat list
and supports larger files. Check the destination before uploading.

- **Import file** uploads large files in 4 MiB chunks. **Transfers** resumes a
  paused upload after selecting the same source file (matching its original name, size and timestamp, independently of its display name), retries verification, or
  cancels an unfinished operation. Server restarts preserve committed offsets.
  Sign in again after a restart; credentials are never persisted with a transfer.
- **Register existing file** adds an original already on the server or a mounted
  share. Choose an approved folder and enter its relative path. An administrator
  on the server computer can approve additional folders (for example,
  `/mnt/synology/Music` or `/Volumes/Media/Music`). Approve the smallest suitable
  folder. Approval writes one small `.hearth-source-*` identity marker there;
  it never changes the original. Symlinks and private Core/Library folders are
  rejected. The network share must already be mounted by the operating system.
- Registration reads the file to calculate SHA-256. An optional expected SHA-256
  must match before publication. Registering the same unchanged path again for
  the same owner returns the existing file instead of creating a duplicate.
- Downloads use native browser transfers. Audio/video sources support byte-range
  seeking. Playback formats depend on the browser; Sketos does not transcode.
  Downloads use short-lived HttpOnly cookies scoped to that file, with no bearer
  secret in the URL. They still require the live parent session and file grant.

Uploaded originals use server-generated paths within the Files Originals
subfolder. Existing-file registrations keep their original relative paths.
A registered original is treated as immutable: edits outside Sketos invalidate
its saved size/timestamp check. Reverification with the same bytes can refresh
that timestamp. Keep changed bytes at a new path to preserve older versions.
Registration is not a continuous integrity monitor or a malware scanner.

## Metadata and storage changes

`hearth.sqlite` contains independent `file_roots`, `file_entries`, `file_blobs`,
`file_versions`, `file_readers`, and `file_jobs` tables. Original bytes stay in
files. A blob stores a root ID, relative path, byte length, SHA-256, timestamp,
and whether it was uploaded or registered in place. Archiving withdraws read grants; restoring keeps the file private. The catalog loads pages of
100 entries instead of eagerly hydrating media bodies. Saving a note does not
rewrite these tables.

Originals-root moves relocate tracked files rooted in **Originals**, using the
existing journal and OS rename/mv operations. Changing the Files subfolder moves
uploaded originals. Additional approved folders stay at their configured paths;
Sketos never reorganizes those folders merely because the main Originals root
changes. Library relocation carries the SQLite catalog. Finish or cancel pending
file operations before moving/resetting storage. Metadata reset forgets file
records and shares, keeping the original files.

Only private unfinished upload files can be deleted by Cancel. Completed or
registered originals are never deleted by this endpoint. Upload publication uses
exclusive rename when supported; SMB servers without that operation use ordinary
OS rename into the job's private, unpredictable destination directory.

Uploads reserve their remaining lengths against reported available space and
leave 1 GiB free. Other programs can consume space independently; a full disk
leaves a retryable operation rather than a published partial file. The reservation
is not an operating-system quota or preallocation. At most eight unfinished jobs
per owner, eight simultaneous file operations and 32 open download streams are
accepted. Hashing uses a 128 KiB buffer on blocking workers outside the main
service lock. Downloads also use bounded buffers. Session/app revocation ends
access; unfinished verification can be retried after signing in again.

**Backups:** household JSON/base64 bundles intentionally refuse catalogs with
large-file records rather than silently omit them. **Download Library backup**
in Files creates a consistent SQLite snapshot for administrators. That snapshot
contains private metadata, roots and grants and must be protected. Back up the
originals separately, together with Core and its keys. A metadata snapshot alone
is not a complete household backup or a tested media-restore workflow. Generic
bulk app import/restore and coordinated media backups remain migration-plan work.

## HTTP contract

Use a live server session or an unrestricted Files app token in
`Authorization: Bearer …`. All JSON calls are POST under `/file-api/`, with an
8 KiB JSON limit. The protocol is an offset-based resumable API, **not a claim
of full tus protocol compliance**.

| Operation | Request / behavior |
| --- | --- |
| `upload` | `{ "begin": { "operation": "unique-client-operation-id", "name": "movie.mp4", "size": 21523253234, "sha256": "optional hex digest" } }` → persistent job |
| `register` | `{ "begin": { "operation": "unique-client-operation-id", "name": "song.flac", "root": "approved-root-id", "path": "Artist/song.flac", "sha256": "optional hex digest" } }` → persistent job; no copy |
| `finish` | `{ "job": "job-id" }` → 202; starts/retries background verification and catalog publication |
| `job`, `jobs` | `{ "job": "job-id" }` or `{}` → owner-only progress, state, completed file ID and error |
| `list` | `{ "after": "optional-last-file-id" }` → `items`, `next` cursor |
| `info` | `{ "file": "file-id" }` → permitted versions and file information |
| `edit` | File ID, action `rename`, `archive` or `grant`, plus `name`, `enabled` or `person` as appropriate; owner only |
| `roots` | `{}` → administrator's approved roots, including `originals` |
| `approve-root` | `{ "path": "/mnt/synology/Music", "label": "Music share" }`; local administrator only |
| `ticket` | `{ "file": "file-id", "revision": 0 }` → scoped download cookie and URL; `library` is an admin-only SQLite snapshot |

`HEAD /file-api/uploads/{job}` returns `Upload-Offset`, `Upload-Length` and
`Upload-State`. PATCH the same URL using `application/offset+octet-stream` and
`Upload-Offset`, with at most 4 MiB of binary body. Each acknowledged chunk is
synced before the offset commits. After a lost response, HEAD gives the committed
offset. A wrong offset returns 409. DELETE cancels an unfinished operation.
The same operation ID/intent returns its original job; changing the intent with
that ID returns 409. A new version can specify `target` and current `revision`.

`GET`/`HEAD /file-api/content/{file}` supports a single HTTP byte range, suffix
ranges, ETag/If-Range and 416 for invalid or multiple ranges. Older revisions need
owner access. Without an Authorization header, a scoped download cookie is
required. Query `inline=true` allows supported audio/video and safe image types;
other content remains an attachment with `nosniff`.

## Verification

Use disposable fixtures; do not register or hash a real media library as a test.

```
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
python3 scripts/test-large-files.py target/debug/hearth-server
HEARTH_TEST_SMB_ROOT=/path/to/test-share cargo test --locked --lib mounted_smb_large_originals_and_registration
```

The HTTP test registers a sparse original larger than 4 GiB, checks unchanged
inode/size/timestamp/allocated blocks, seeks beyond 4 GiB, checks bounded memory,
resumes across a server restart, and tests permissions and Library snapshots.
`test-large-files-ui.py` uses the existing UI venv and `--browser` argument for
real uploads, approved-folder registration, native downloads and narrow layouts.
