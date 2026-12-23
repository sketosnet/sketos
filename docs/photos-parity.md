# Photos feature parity ledger

Inspected Vault source commit `32eb4c3b6e1813a671889799917eb5dd0ecadd95` on 19 December 2026. No real catalogs or media were opened. Boxes describe required native Sketos behavior; source tests are evidence, not proof of Sketos parity. Source route names below are evidence only, not proposed Sketos API contracts.

## Shared Photos status, 21 December 2026

Everyday shared browsing, uploads, server folder scans, playback of
browser-compatible originals and album tags are available. See
[Photos imports](photos-import.md) for coverage of import history, manual
recovery, shared Live Photos and sidecars, exact cleanup and visual review.
The checklist below describes the full Vault reference, including features
outside the current scope. Its unchecked entries can include partial work.

Current priorities are preserving the family library and improving the
existing shared workflows. Portable exports are deferred. Visual review
uses counts on the wall and up/down navigation in the viewer. The Vault
comparison screen and metadata-combining workflow are reference material.
Video fingerprinting, automatic recovery of interrupted jobs, rendered
edits, video conversion, named places and slideshow remain separate work.

## Browsing performance requirements

Use a generated library of at least 100,000 photos to measure responsiveness, including a mix of Live Photos, Spaces, videos and undated files. The Debian Mini is the initial reference server.

- Show the Photos grid placeholders within 200 ms of navigation on a typical browser, without waiting for authorization or media queries. Placeholders contain no library information.
- Target first-page catalog metadata within 1 second when idle and 2 seconds while ordinary background jobs run on the reference server. Measure before claiming either target is met.
- Deliver a bounded first page of 100 items using indexed date ordering, and continue with keyset pagination on scroll. Preserve loaded cards during pagination and defer counts, filters and thumbnails until the first page is visible.
- Load nearby thumbnails progressively, with at most three active thumbnail requests per browser. Cached thumbnails should appear within 1 second under idle reference conditions. Show the thumbnail immediately when opening the viewer and load the higher resolution preview asynchronously.
- Keep navigation, photo viewing and media playback responsive during scans, imports and derivative generation. Foreground requests have priority over background work.

## Foundation

- [ ] Source-neutral Photos app with app permissions/private ownership and typed, versioned Photos tables in shared local `hearth.sqlite`; unrelated app saves preserve media rows.
- [ ] Reuse generic streamed file catalog, resumable uploads and approved-root registration. Keep original bytes outside database; avoid extra copies, eager full-library loads and Vault-specific identity/schema/routes.
- [ ] Honor storage moves, root availability, backups and restore boundaries. Fixture reconciliation and second-account isolation precede any real-library pilot.

## Shared and personal libraries

See [Photos imports](photos-import.md) for current behavior and limits.
The shared importer uses the configured Photos subfolder, with audience
controlled by the system Space. The earlier family-library provisioning
endpoint is separate and keeps its Shared/Family/Photos path. The personal
attachment workflow continues to reference owner-private Files originals.

## Import and original preservation

- [ ] Browser uploads, recursive server folders, relative paths, batch labels and album destination/subfolder options.
- [ ] Preserve photos, videos, unsupported/other originals and sidecars; names, exact bytes, checksum, size, dates, EXIF, timezone/offset and provenance survive.
- [ ] Durable batches/items/sightings with errors/retry, stages/byte progress, transfer-mode history, handled-outcome totals and searchable paginated item history.
- [ ] Exact duplicate sightings retain import-to-album membership; explicit keep-existing/keep-both and reviewed states survive restart. Separate logical items need not require copied payloads.
- [ ] Deleted-hash exclusions prevent resurrection; restore clears the exclusion explicitly.
- [ ] Mixed-media dispatch keeps each outcome visible and routes other app media safely.

Evidence: `server/library.js` createImport/scanFolder/upload/processItem/importDetails/duplicates/decideDuplicate; `server/index.js` `/api/imports`, `/:id/upload|finish|retry|errors|duplicates`, `/api/duplicates/:id/decision`, `/api/folders`. Tests: `uploads`, `unified-import`, `import-progress`, `folders`, `move-source`, `server`. Source-moving import demonstrates preservation/recovery requirements; real moves are outside this task.

## Browse and view

- [ ] Bounded paginated chronological library; year/unknown-year, photo/video/Live-companion, ready/pending/error and place filters.
- [ ] Detail view: original download, dimensions/duration/format, full metadata, recorded local capture time, import sources and processing errors.
- [x] Orientation-aware thumbnails/previews and HEIC support through established libraries/tools, with derivatives separate from originals.
- [ ] Video metadata/posters/browser playback and range seeking; prioritized on-demand conversion, progress and retry preserve originals on failure.
- [ ] Lightbox navigation and slideshow spanning pages: optional video, loop/previous, broken-file skip, cancellation and empty/stalled queue handling.
- [ ] Search/filter behavior covers albums, imports, review and processing jobs. Source `/api/assets` itself has no general free-text search; do not overclaim it.

Evidence: `server/library.js` assets/asset/requestVideo/videoWork, `processor.js`, `metadata.js`, `video.js`; `/api/assets` and `/:id/thumbnail|preview|original|playback|request-playback|retry-video`; `public/app.js`, `library-grid.js`, `media-label.js`, `slideshow.js`. Tests: `processor`, `metadata`, `video`, `video-priority`, `library-grid`, `slideshow`, `live-photos`.

## Albums and portable exports

- [ ] Create/rename/delete albums and descriptions; deleting albums/memberships preserves originals.
- [x] Multiple memberships, per-placement captions and order; stale or invalid reorder rejects atomically.
- [ ] Import into album or assign a completed import retrospectively; optional subfolder albums; history retains originally chosen album name after rename/deletion.
- [ ] Album covers/counts/list, paginated ordered members, selection add/remove and caption editing.
- [ ] Original exports preserve checksum/metadata/order/captions, motion companions and sidecars; child collections and child-only members retain placements with one payload copy.
- [ ] Shareable JPEG/video copies strip EXIF/GPS; sidecar instructions are not falsely presented as rendered edits.
- [ ] Portable offline gallery and source-neutral manifest with browser previews/posters and explicit missing-file issues.
- [ ] Durable export queue/progress/issues/download/cancel/delete and explicit interrupted/error states; bounded active work.

Evidence: `server/photo-albums.js`, `offline-gallery.js`, `public/photo-albums.js`; `/api/photo-albums`, `/:id/items|export`, `/api/imports/:id/album`, `/api/photo-exports`, `/:id/download|cancel`. Tests: `photo-albums`, `offline-gallery`, `import-progress`.

## Live Photos and sidecars

- [x] Embedded Apple content-identifier pairing preserves both originals; default library hides motion companions; explicit standalone/re-pair choice survives.
- [x] Paired date repair retains original metadata; malformed maker notes and timestamps fail safely.
- [ ] Preserve AAE bytes and parsed edits plus original/edited-export relationships, including sidecars arriving before photos and duplicate sightings.
- [ ] Link only within source-folder/import context; ambiguous or unmatched sidecars remain preserved and visible rather than globally guessing by basename.
- [x] Bounded worker supports binary plists, malformed/oversized errors and recovery; detail shows related downloads and states that edits are not applied to preview.

Evidence: `library.js` reconcileLivePhotos/showAsStandalone, `metadata.js`, `photo-sidecars.js`, `photo-sidecar-worker.js`; `/api/assets/:id/live-photo` and detail/import responses. Tests: `live-photos`, `photo-sidecars`, `photo-albums`.

## Places and maps

- [ ] Read EXIF GPS and QuickTime ISO6709; validate coordinates and preserve selected GPS provenance.
- [ ] Create/edit named places/radii, nearest-center overlap resolution and same-name place grouping for existing/future media.
- [ ] Place covers/counts/library filters and coordinate/map links with correct longitude/latitude order and capture-time formatting.

Evidence: `server/locations.js`, `library.js` saveCoordinates/placeLibraries/savePlace, `public/media-label.js`, `app.js`; `/api/places`, `/:id`, `/api/place-libraries`. Tests: `locations`.

## Trash and recovery

- [x] Soft trash retains originals/metadata/memberships/decisions. Motion/sidecars follow only when no other active media depends on them.
- [ ] Restore whole trash group, recover placement/order/captions and clear remembered hashes; paginated trash survives restart.
- [ ] Export/review work explicitly handles media trashed while in flight.

Evidence: `server/trash.js`, `/api/trash`, `/api/assets/:id/trash|restore`; tests `trash`, `photo-sidecars`, `photo-albums`. No permanent original deletion workflow was identified; parity does not authorize introducing one.

## Visual duplicates and metadata choices

- [ ] Background photo fingerprints and seven-frame video comparisons/duration checks produce manual-review suggestions.
- [ ] Paginated pending/not-duplicates/keep-both/combined states, kind filters, downloadable comparison evidence and failed-index retry.
- [ ] Side-by-side original quality/metadata/provenance; independent preferred-file, metadata/date/GPS sources and fill-missing option.
- [ ] Catalog overrides retain original metadata/bytes, field-level provenance and before/after history; combine preserves both originals.
- [ ] Optimistic review tokens reject stale choices; guarded undo avoids overwriting later edits; reviewed decisions survive reindex/restart.

Evidence: `server/visual-duplicates.js`, `perceptual.js`, `metadata-choices.js`, `public/visual-library.js`; `/api/visual-duplicates`, `/retry-index`, `/:id` GET/POST. Tests: `visual-duplicates`, `perceptual`, `metadata`. `review-duplicates.test.js` covers Music, not Photos.

## Background jobs and operations

- [ ] Import, preview, metadata, video, sidecar, fingerprint and export work survives restart, retries errors, stops cleanly and never publishes partial originals.
- [ ] Processing list filters working/waiting/error by type/status/source/search, paginates beyond first page, reports stages and recent-progress estimates.
- [ ] Unavailable originals pause clearly; bounded workers/buffers and paginated queries suit large libraries.

Evidence: `processing-jobs.js`, `library.js` work/metadataWork/videoWork/prepareShutdown/close, `photo-sidecars.js`, `visual-duplicates.js`, `photo-albums.js`, `public/processing-estimates.js`; `/api/processing`, `/api/processing/jobs`. Tests: `processing-view`, `video-priority`, `processor`, `import-progress`.

## Sketos delivery evidence

Initial slice implemented: normal Photos lifecycle and group/session authorization; version-1 typed items/albums/placements in shared SQLite; immutable existing-file version references; owner-only paginated picker/library/trash; caption/date edits and restore. Native UI uses shared controls. Albums now have private paginated lists and ordered members, create/rename/delete, per-placement captions/positions, removal, and atomic reorder guarded by the complete active membership snapshot. Deletion affects album metadata only; trash preserves placements for restoration. Album descriptions, covers and exports remain pending. Legacy bounded resource writes reject Photos.

Fixture evidence: `workspace::photos::tests` covers ownership including administrator isolation, idempotent attachment, pinned revisions, metadata persistence across unrelated Notes writes/reopen, trash/restore, placements, picker isolation, unsupported schema refusal and empty-album backup refusal. `photos_scopes_follow_session_lifecycle_and_group_access` covers token scope, parent-session revocation, group access and disabled Photos. Full boxes above remain pending until each complete workflow is delivered.

Viewer slice: lazy thumbnail grid (two active thumbnail requests), orientation-aware JPEG previews at 320/1600 pixel edges, native browser video controls/posters, exact original downloads, previous/next and keyboard navigation across pages. Scoped HttpOnly cookies contain no URL secrets and recheck the live Photos session, app/group policy, ownership and trash. Range/HEAD/If-Range handling uses the shared streamed-file implementation; active streams end on revocation or trash. Files may be disabled while Photos serves its already attached originals.

Installed `ffmpeg` is required for previews/posters. It receives a seekable original descriptor, allowlisted media formats/protocols, one decoder thread, a 30-second deadline and an 8 MiB JPEG output limit. At most four preview workers run. The private Library `photos-cache` stores JPEGs by digest. A background worker inventories cached images after restart, generates missing thumbnails and previews and retries failed conversions after 30 minutes. It reserves 5% of volume capacity, with a minimum reserve of 1 GiB and maximum of 10 GiB. Below that threshold, on-demand previews are temporary. Generated images need no backup. A video still can display even when the browser cannot play the original codec.

Validation: `scripts/test-photos.py` exercises generated JPG/MP4 files, exact range downloads, pinned versions, unsupported/altered originals, cache symlink handling and account/app/session/group/trash revocation. `scripts/test-photos-ui.py` exercises actual Edge image decoding, video playback, downloads, navigation, dirty-edit guard, album lifecycle/ordering/captions, trash membership restoration and a 360px layout. Library tests include the documented synthetic HEIC fixture and cache reuse.

Earlier Personal implementation limitations: upload/registration starts in Files; Photos references completed originals without copies. Video playback uses browser-supported original codecs; on-demand transcoding and durable processing jobs remain pending. Bulk automatic indexing/import extraction, complete album metadata/exports, import provenance, locations/maps and duplicate decisions remain pending. Household bundles refuse nonempty file/Photos catalogs; use Library snapshots plus separate originals backup. No real-media migration or deployment is included.


## EXIF, Live Photo and sidecar delivery evidence

Migrations 2–4 add typed original metadata, companion links, remembered unlink decisions, parsed sidecar summaries, companion trash groups and retained standalone-video preferences. ExifTool extracts camera/lens, dimensions/duration/format/codec, original capture date/offset, orientation, GPS and Apple content identifiers through an already-open immutable original descriptor. Extraction runs outside the service lock with four indexed workers at most, a 30-second deadline and 1 MiB JSON limit; host ExifTool configuration is disabled. Full bounded, namespace-qualified tags remain separate from manual dates/captions. Host paths and filesystem timestamps are excluded. Unsupported/missing-tool errors are persisted for retry; ready pinned metadata is reused. Zero/malformed capture timestamps and out-of-range typed coordinates are rejected while raw tags remain preserved.

Unique exact embedded identities pair still/motion originals regardless of filenames; ambiguity requires an explicit selection. Manual linking/unlinking and the separate-video preference survive reopen/reconciliation. Unlink exclusions prevent automatic re-pairing. An undated motion clip can display a capture date inherited from one active paired still with explicit provenance; its own original metadata stays unchanged. Default browsing hides paired motion originals unless the owner enables separate-video display. All originals and Motion companions expose them explicitly. Browse supports text, media/Live, capture-year and unknown-year filters with bounded pages. Chronological ordering, places and processing-state filters remain pending.

Sidecars are independently preserved originals. Manual links retain original/edited roles. XML/binary AAE parsing records editor/version, adjustment byte count and editing timestamp; XMP parsing retains tags. Editing timestamps never become capture timestamps. Unknown sidecars remain opaque; malformed/oversized/entity-declaration errors preserve raw downloads. The UI states `not-applied`: these instructions have not been rendered into previews. No basename-only automatic sidecar matching is attempted without trusted import/source-folder provenance. Automatic sidecar reconciliation and import/duplicate sightings remain pending.

Trash recursively follows exclusively needed companions, retains shared companions with another active parent, records recovery groups and preserves explicit child recovery decisions. Relations and manual choices survive restart. No original deletion is introduced.

Validation adds synthetic Apple-ID still/movie fixtures, camera/GPS/timezone metadata, XML/binary AAE/XMP/opaque/error fixtures, private-owner denial, remembered unlink decisions, exact original downloads and nonempty v1→v4 migration preservation across unrelated Notes writes. The Edge suite checks EXIF display, sidecar interpretation/linking, actual Live Photo playback, browsing filters and retained standalone visibility. No real catalogs/media are inspected or imported; no deployment is included.
