# Photos imports

Open Photos → ☰ → Photos settings or Admin → Applications → Photos → Settings.
Both open the same pane. Import and naming applies to shared imports.
Save each section separately. The Photos subfolder
under Originals defaults to Photos. Existing shared photos and new server scans belong to Everyone.
Browser uploads default to Only me. Choose a Space to share them.
Use Select Photos with clicks, Shift-click ranges or dragging, then Add to Space.
Adding a Space keeps the original in place. Removing a tag leaves other
Spaces intact. Photos from server scans remain in Everyone.

## Uploading from your device

Open **Photos → ☰ → Upload**. Drag photos, videos or folders onto the form.
Drop more items one at a time or use the picker to add to the same list.
Review the destination and remove any unwanted items before choosing **Upload**.
Sketos reads subfolders and groups companion files with media in their source
folder. The list shows skipped items. Use **Files** for documents and other
unsupported formats. Sketos does not send skipped items there automatically.

## Finding albums

Open **Photos → ☰ → Albums**. This list includes your private albums and
albums shared with you. Search by name or choose an album to open it.
**New album** creates a private album with no guest links. To add pictures
from your library, select them, choose **Add to Space**, then choose the album.
You can use the guest links button beside an album you manage to collect or
share pictures. Guest links are available for Photos-only Spaces.

## Collecting photos without accounts

1. In **Photos → ☰ → Guest links**, choose a Photos-only Space you manage or
   create an album such as *Christmas*. A new album starts with just you.
2. Choose **Create upload link**. Copy or share it privately with contributors.
   Anyone who receives this link can add pictures without signing in. The link
   does not let them browse the album, download files or manage other links.
3. Guests open the link in a browser, choose pictures and tap **Send**. Keep
   the page open until each picture shows **Sent**. Retry any failed pictures.
   Sketos sends JPEG, PNG, HEIC/HEIF and DNG originals in 8 MiB parts and
   retries interrupted parts. If the transfer expires or the server restarts,
   choose the file again. For DNG, choose the original in Files. Sketos uses
   an embedded camera JPEG or a decodable raw image to generate previews.
   If neither works, export a JPEG copy. Images must decode safely within
   64 megapixels and 16,384 pixels on either edge.
4. **Review album** in Photos. Remove any pictures you want to keep out of the
   gallery. Return to **Guest links** and choose **Create view link** to share
   previews of all current photos. Videos and future uploads stay out.
   **Refresh gallery** replaces the link, so send the new one to viewers.

There is no file-size, photo-count or total upload quota on the guest page.
Anyone with the upload link can use server storage. Share it privately, check
remaining disk space and revoke it after the event. Sketos stops accepting
new data when the temporary or originals drive runs low on space.

The guest sees a random label for this upload session. In **Guest links**,
refresh **Contributors** to see the labels and upload counts for the current
link. For new files, look for the code in **Info → Original Name**. Ask the
sender for their code if you need to identify them. Opening the link again
can create a different label. The label does not authenticate a person.
Replacing or revoking an upload link clears its contributor list.

Sketos keeps the original file the browser sends. The organizer and album
members can see embedded locations and camera details. If a photo picker strips
them, choose the original file from Files. Sketos does not request the phone’s
current location. The separate guest gallery strips embedded metadata and
provides JPEG previews only. People can still save or forward previews.

If an upload fails with a reference code, the organizer can match that code
under **Admin → Logs → Media jobs**. The upload diagnostic includes the stage
and a short cause. It omits guest links, file names, camera details and
locations. A request that never reaches Sketos will have no reference code.

Start the [public tunnel](cloudflare.md) before creating links for people
outside your network. The Homebrew preview supports local access only.
A local link stays local when a tunnel starts. Replace it to get a public link.
Both link types expire after 30 days. Revoke either at any time without
deleting the album or its pictures. Treat each link like a private invitation.
Anyone it is forwarded to can use it until it expires or you revoke it.

## Adding photos

- Start a **Scan** as an administrator on the private console. Finish copying first. Choose All Photos
  or any folder below it. Review the naming preview and duplicate switch.
  **Scan this folder** saves these settings for future imports. The picker loads one
  directory at a time and remembers the last selection in this browser.
  While processing a file, the scanner can read metadata for the next new item.
  For files up to 8 MiB the scanner also computes the next digest in advance
  and reuses it only if the file stamp still matches. On Linux, lookahead reads reuse one ExifTool process per scan. A failed read
  falls back to a separate invocation. Duplicate checks and file moves remain ordered. The scan includes nested folders. It moves new media into the configured
  layout under Photos. Unchanged records skip metadata extraction and hashing.
- **Upload** copies files from the device. The source remains untouched.
  Photos sends up to 8 MiB per request, with the same 1 TiB per-file ceiling as Files.
  The server has three upload slots. The browser sends up to three originals
  concurrently, followed by sidecars. Keep the tab open until verification finishes. Activity shows cumulative bytes
  and lets an administrator cancel. After two minutes without another chunk,
  the running server discards the unfinished upload. If the tab closes or the
  server restarts during transfer, select the unfinished file again.
  Only complete files enter the normal import and duplicate checks.

## Scan progress and restart recovery

Open **Photos → ☰ → Scan** to start a scan. During a scan, this opens **Import history** with live progress and **Stop scan** at the top. The counter beside the menu also opens the history.
When duplicate cleanup is running, **Queue scan** saves the chosen folder.
One scan and one exact cleanup can be outstanding at once. They run in the
order requested. Transfers can run alongside scans. Once received, files wait for exclusive
access to check duplicates, assign names and publish the originals. Stop cancels a waiting request or stops
running work between files. Completed changes remain in effect.

After moving media or removing incoming exact copies, Sketos removes
empty source folders from the bottom up, including the selected folder.
It leaves the configured Photos root, unrelated empty directories and
directories containing any other files intact. There is no special inbox.

Queued jobs belong to the initiating administrator. They continue after
sign-out. On restart the server checks the library, permissions and saved
import settings before resuming. No login token is stored in the queue.
A changed configuration can interrupt work. Check the status before retrying.
The server stores the list of scan paths, records committed moves and
removals, and can recheck unchanged or failed files after a restart.
Files added after discovery need another scan.

**Import history** shows your uploads, including private and Space uploads, once they reach import. Administrators with sharing access also see shared scans and Everyone uploads. Private uploads made before history tracking began have no recorded import event.
Scan and Activity use the same bar. Each bar covers all files in the job. Hover over a segment or focus its legend entry
for a count and percentage. Added includes newly indexed files even if they
also moved. Moved only counts existing items reorganized on disk. Skipped
includes unchanged files and files Sketos leaves alone. Errors are separate.
Active scans use live progress when available. Saved snapshots can lag by 20 files. To retry, open Scan and select the folder again. Partial browser uploads are outside the
queue and must be sent again.

## Video playback

Open a picture or video, choose **Slideshow**, and select **Start slideshow**. It follows the current Space, year and media filter from the open item onward. Photos display for five seconds by default. Set **Seconds per photo**, turn on **Repeat slideshow** to wrap back to the first matching item, or turn off **Play videos in full** to show their still previews. Settings are saved for this account in the current browser. Closing the viewer stops the slideshow. If the browser blocks autoplay, use **Play video**. Left and Right move between items, even with the player focused.

## Live Photos and sidecars

Open a paired photo and choose Still, Play once, Loop or Bounce. Play once and Loop use the clip’s audio by default. Bounce
replays up to 60 sampled frames in reverse and forward without sound.
Playback requires browser support for the motion clip. Info stays open
as you navigate and shows available capture metadata.


A still and a movie with the same embedded Apple identifier appear on one Live tile.
Sketos groups exact copies of either component by stored SHA-256 digest for display.
All originals and Space placements remain intact. Different edits sharing an identifier
stay separate. Select **Play Live Photo** in the viewer to see the motion file and
**Back to photo** to return to the still. Video playback depends on browser codec support.

Import .AAE or .XMP files in the same camera folder or upload selection as
their originals. An XMP sidecar such as IMG_001.JPG.xmp can match the full
name. IMG_001.AAE matches a unique photo stem. Scans process photos first.
New matched sidecars follow the photo's destination and use collision-safe
names. Unmatched scanned sidecars stay in place. Unmatched uploads go in
Sidecars. The shared library’s **Sidecars** pane lists both and offers original downloads.
Photos → Info shows related sidecars. Metadata is read when possible.
Apple adjustments and XMP instructions are preserved without applying edits.

A manual scan backfills visual samples and motion identifiers on earlier
imports. Their prior source directories are unknown. Sketos uses the
current folder and name for these files. A sidecar left in a different
folder after an older scan may remain unmatched.

## Reviewing similar photos

The number in the upper right counts all photos in the suggested set,
including the displayed image. Click the photo or its number to open the same
viewer. Use ← and → for the library and ↑ and ↓ to cycle through matches. Administrators can mark several photos to keep, keep just the
current one or keep all separately. Reviewed photos stop participating
in suggestions. Suggestions use small RGB samples of still images and
can miss matches or group different images. Review each version first.

Removed suggestions go to **Trash**. Originals stay on disk, with
Space memberships retained for restore. This does not free disk space.
The exact duplicate tool below is a separate, permanent action.

## Naming

Folder path defaults to YYYY/MM. Rename files on import starts off. The default
file pattern is YYYY-MM-DD HH-mm-SS-X. YYYY is year, MMMM month name, MM month
number, DD day, HH hour, mm minutes and SS seconds. The optional -X suffix
appears only for collisions. Names keep their extension. Existing destinations
are never overwritten. Sketos retains the original filename in the Library.

Sketos uses the clock recorded in embedded capture metadata. It does not
derive a date from the filename or filesystem. Readable undated originals
go into Undated and keep their names with a collision number if needed.
Unreadable files are skipped. New naming rules apply to incoming files. Previously imported originals keep their paths.
A manual scan discovers new files. No folder has a special inbox role.

## Exact duplicates

In **Photos → ☰ → Scan**, check **Delete exact duplicates** before starting.
Switch **Delete exact duplicates** on or off and select
**Scan this folder**. The same setting appears under **Photos settings → Import and naming**.
It starts off. Finish a running scan before changing import rules.
When enabled, scans permanently remove
incoming copies only after verifying a byte-for-byte match with a current
shared original. Uploads discard the server-side copy and leave the device
alone. A changed file, including a metadata edit, is a separate original.
Existing library entries remain in place. Finish copying before scanning and keep a backup.

For previously scanned files, an administrator can choose **Photos → ☰ →
Delete all exact duplicates**. One confirmation covers the entire shared
library across all pages and filters. Cleanup runs on the server. Close the pane or leave Photos and
return to **Photos → ☰ → Cleanup status** to see totals or stop before
the next deletion. The latest cleanup status survives restart. Completed deletions are
permanent. Running it again checks the remaining copies.

To choose individual copies, an administrator can open **Photos → ☰ →
Review duplicates**. Each page checks up to 20 candidate copies across the
shared library, regardless of the current year or Space filter. Sketos
prefers the shortest path, breaking ties by path name. Check the Keep and
Delete paths and clear any boxes you want to skip before confirming.
Sketos compares each pair again, merges Space tags and permanently deletes
each confirmed extra file. Closing the pane stops after the current pair.
Personal items are excluded. Avoid editing files on the drive during cleanup.
Selecting individual copies still requires keeping the review pane open.

## Development limits

Scans skip hidden entries and symlinks, stop
at depth 64 or 100,000 candidate files, and require exclusive rename support
for moves. Scan progress continues after closing the pane. A journal records the pending rename before each server-side scan move or duplicate removal. Recovery restores uncommitted moves and verifies the remaining original before finishing committed deletions. Back up the Library database and Originals
together. Changing the Photos root or resetting storage after imports is
blocked until shared catalog relocation is implemented.

**Possible duplicates** in the media filter shows unreviewed visual matches. The count badge opens comparison. Filtering alone leaves every file intact.

## Places

Under Photos → ☰ → Places, an administrator can add, edit or remove a circle.
From a geotagged photo, Info → Name this place fills in the coordinates.
The closest matching center wins. A smaller radius breaks a tie, then the
place ID. Circles with identical names appear together. Filters combine with
Space, year, media type and slideshow. Each person sees names, covers and
counts for accessible items. Admins can manage all circles, including empty ones.
Opening a map sends the coordinates to Apple Maps. Matching runs locally.

Imports index embedded GPS coordinates. After the first place is defined,
older files are checked in the background alongside previews. Opening Info
also indexes that item. Missing GPS stays unassigned. Removing a place
leaves the files, coordinates and Space memberships intact.
