# Server activity

Administrators can open Activity from the top bar or choose Admin → Activity in the app picker. The address `/admin/activity` works on reload and can be bookmarked. While visible, the operations list refreshes every two seconds. Leaving the page stops polling. Running work appears first, followed by queued and paused jobs. Server events, shared photo imports and other job results appear together in time order.

Photos shows separate thumbnail and preview counts against all indexed photos and videos, including private files and both parts of Live Photos. Trash and sidecars are excluded. Counts are aggregate and can lag new imports briefly. The background worker checks the cache, generates both missing sizes in one decode, handles thumbnail gaps before preview-only gaps, and can run alongside scans and uploads. It yields to foreground preview requests and playback. Opening a photo can request its preview immediately. Storage shows the disk usage.

Photo scans use the same progress bar as Photos → Scan and Import history. Hover over a segment or focus its legend entry for counts and percentages.

The feed includes 50 recent Core events and up to 100 recent outcomes for file transfers, Music analysis and imports, exact duplicate cleanup and storage measurement. **Older imports** loads more of the photo import history, 20 at a time. Shared photo imports and file transfers use their start time. Newly recorded cleanup, Music and storage results use their finish time. Older cleanup results may have no timestamp.

After six seconds without another request, a partial Files transfer may appear paused. Resume it from Files → Transfers. Storage retries run independently of the Photos queue.

Cancel asks the worker to stop at a safe point. Queued Photos jobs are removed immediately. A running job may finish its current step. Completed imports, moves and deletions stand. Canceling a file upload discards its partial copy. Canceling registration leaves the source file alone.

Activity shows other accounts’ transfer owners and byte counts without private filenames or paths. Short requests, artwork, previews, scheduled backups and storage maintenance are informational. Browser-side work that has not reached Sketos is invisible here.

## Storage measurement

Admin → Storage measures Originals and Library on the first visit after startup or changing folders. Refresh usage starts another pass. The in-memory result includes its measurement time. A single worker serves all administrators. You can leave Storage and cancel Measure storage from Activity. A stopped pass shows partial results.

The Originals chart sums logical lengths of visible regular files under Originals. It includes pending imports and retained versions. Hard links count once. Hidden paths, symlinks, the separate Library database, caches and external file registrations outside Originals are excluded. A changing tree or unreadable folders can make totals approximate. The Library chart measures database files, thumbnails, larger previews and other visible Library files.

Gray represents available space at measurement time. Unclassified is the gap between disk usage and measured files. It may include other folders, filesystem overhead and reserved space. If the folders share a filesystem, each chart shows the other folder as a single slice and both report the same free space. Where logical file sizes exceed used capacity, the chart scales the occupied slices proportionally. Hover, tap or focus a label to see exact bytes. Other groups nonzero slices below 1% and lists the individual amounts and percentages. Connected volumes shows a separate free and used chart for each volume that reports capacity.

Top-level Movies and Audiobooks folders disambiguate media types. M4B also counts as Audiobooks. The Music collection includes album artwork. Contacts, events, tasks and mail count as Misc. Remaining files are grouped by extension and app folder, with Files as the fallback.

## Browsing during background work

Shared Photos scans and exact cleanup still run sequentially. On Linux the queue, preview worker and storage measurement threads request lower CPU priority. Photo tools launched by those workers inherit their priority. Disk contention can still affect throughput.

The photo wall reads its timeline outside the household lock and rechecks access before returning results. Opening media also releases the lock during file reads. Players keep their per-chunk access checks. A scan checks current app status without loading unrelated resource bodies and rechecks authorization before each folder removal.
