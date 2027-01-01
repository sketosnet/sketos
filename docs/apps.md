# Built-in applications

[Project overview](../README.md) · [Shared experience](experience.md) · [Catalog](catalog.md)

**Requirements** · R3, R4, R6, R7. The household gets a cohesive set of everyday tools. Sketos owns the screens, permission prompts, upgrades, support and recovery experience even if a mature open-source project provides an underlying service.

See the [Music draft and parity ledger](music.md) for the additional Family and personal media application.

[Finances](finances/README.md) is a proposed household bookkeeping app. [Review the account and register designs](finances/design.md) before implementation.

## Relationship to Core

The [standalone server](decisions/0007-standalone-core.md) launches without any application installed. The [development preview](preview.md) includes limited versions of seven apps. The design targets below extend beyond this build. Owners can disable an individual application while preserving its data. Restoring Core must make administration available even if a package cannot be restored. An app receives grants through the same platform interfaces as an extension.

People owns address books and relationships. A contact requires no login and an account requires no contact card. Events owns calendars and recurrence rules. Core schedules work without interpreting events. Files and Notes present resources through different interfaces. Removing an editor must leave the original resource intact.

Originals use a server-wide [Originals folder](storage.md#originals-and-library) and per-app subfolders. One shared local Library database stores app metadata. Admin Storage configures the main locations; each app’s settings show its effective path and subfolder.

## Proposed product boundaries

| App | First useful action | Record to preserve | Failure case to test |
| --- | --- | --- | --- |
| Files | Import a copy, share a single item, retrieve an older version | Original bytes, relationships, names, owners, grants and revisions | A disconnected drive must not trigger mass deletion. |
| Photos | View an original photo or video and organize it in albums | Original bytes, dates, captions, ordered placements and companion relationships | Revoking access or trashing an item ends an open media stream. |
| Notes | Create, edit and export a plain UTF-8 `.md` file with relative attachments | Markdown bytes and attachment references, with optional metadata kept separable | A second editor saves after an external change. Both edits remain recoverable. |
| People | Create private and shared address books | Stable IDs, groups, labels, photos and an exportable vCard representation | Two people with the same name remain distinct. |
| Events | Share a household calendar with per-person rights | Event IDs, recurrence exceptions, timezone and organizer intent | Moving one occurrence across daylight saving time leaves the series intact. |
| Tasks | Assign, complete and reopen a task | Assignment, due date semantics, completion history and recurrence | A retry must not create two follow-up tasks. |
| Mail | Connect a mailbox, cache selected folders and compose a message | Account bindings, local drafts, folder mappings and explicitly archived messages | Ambiguous send status remains visible. Do not automatically send again after restore. |

## Where data lives

For a local note, Sketos owns the revision history. Access through Files, Notes and the [Solid interface](solid.md) must reach the same object. Editing a file outside Sketos is a possible additional write path. Until conflict handling is proven, expose managed data through controlled writes and offer a normal filesystem export.

For a connected mailbox, the provider remains authoritative for synchronized mail. Show which messages are cached and which are backed up as independent archives. A cache can disappear when an upstream provider deletes mail. Recovering a draft must never queue a delivery.

For contacts, calendars and tasks, start with local collections. Treat two-way external synchronization as a separate feature with stable IDs, conflict reporting and deletion rules. A shared calendar event that references a private note must respect the note's own permission check.

## The mail decision

A built-in mail experience is established. Running a public mail server is still open. **Recommendation** · Begin with existing accounts and optional archive import. Owning inbound and outbound delivery adds DNS setup, sender reputation, abuse handling, uptime, spam control and queue recovery. It also gives a home outage consequences outside the household.

Decide whether direct hosting belongs in the core, an optional package or an external service after testing deliverability and recovery. Document the choice before advertising mailbox hosting.

## Interoperability candidates

Evaluate [vCard](https://www.rfc-editor.org/info/rfc6350/), [iCalendar including VTODO](https://www.rfc-editor.org/info/rfc5545/), [IMAP](https://www.rfc-editor.org/info/rfc9051/), [message submission](https://www.rfc-editor.org/info/rfc6409/) and [Internet Message Format](https://www.rfc-editor.org/info/rfc5322/). Test round trips in independent clients and document losses such as groups, recurrence exceptions and provider labels. These references are evaluation inputs.

Photos now has a native private catalog, EXIF metadata, previews, browser video playback, ordered albums and Live Photo/sidecar relationships; see the [parity ledger](photos-parity.md) for implemented behavior and remaining workflows. Upload/registration currently begins in Files, and Photos references completed originals without copying them. Installed ffmpeg supplies previews and video posters; ExifTool supplies original metadata. Music and extended video processing remain candidates for first-party packages in the [catalog](catalog.md). Every built-in app must still pass the same access and recovery tests expected of an extension.
