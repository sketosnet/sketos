# Household access, security and recovery

[Roadmap](README.md) · [Sketos trust boundaries](../preview.md#resource-and-trust-boundaries) · [Plaid](connections.md) · [Storage](../storage.md)

**One household book. The server administrator can see and manage everything.** Reuse existing Sketos access controls. Do not introduce per-account grants, hidden personal books, a finance password, custom roles or an approval workflow. The protections below address unauthorized access, loss, mistakes and unsafe bank connections. They do not promise secrecy from the machine owner.

## Two levels of access

| Action | Server admin | Restricted viewer |
| --- | --- | --- |
| Read all accounts, amounts, payees, memos, statements, reports, valuations, activity and history | Yes | Yes |
| Filter, search, inspect the journal or preview report dates locally | Yes | Yes |
| Configure accounts, add entries, categorize, match, reconcile, manage rules, approve values or adjust envelopes | Yes | No |
| Connect, reauthorize, manually sync, import, export files, restore, remove or manage setup | Yes | No |

The install, enable and existing app audience settings govern availability. Make the audience explicit at setup. Default to admin only until the admin enables household viewers through the existing mechanism. Every other enabled account is read-only. No individual transaction grants. Warn that authorizing viewers shares the entire book and that someone who can read a screen can copy it. Current [app policy](../../src/core.rs) may allow all active users when unrestricted. Do not silently enable the entire household on upgrade. If no existing group can represent admin-only, keep viewer access off until one is chosen.

Enforce decisions on the server. For every request verify the parent session, current user status, app scope, installation, enabled flag, current app policy and allowed operation. Derive admin from Core. Reject requests with an object grant from another app. Recheck before commit and before sending a long response. On sign-out, suspension, removal or disablement, withdraw scopes and clear visible data. A live sync is a separately authorized server job, never a viewer action. Its authority ends at disablement or disconnect. The admin sees all data and can rotate credentials without rendering secret values back into a page.

## F1 decisions

[Sketos currently documents](../preview.md#resource-and-trust-boundaries) a shared first-party origin and no built-in live storage encryption. Treat all trusted console code and the host operator as privileged. Preserve local usability. No new cloud service or public listener is required.

1. **Network.** Start on loopback and authenticated trusted LAN HTTPS. Exclude guest shares, public tunnel routes, remote administration routes, static paths and generic Files or Solid access. Explicitly review any future remote access. Use existing session protections, check origin and request forgery defenses, enforce request size limits and prevent private responses entering browser or intermediary caches. Escape imported strings as text. Never load external markup or untrusted scripts into the console.
2. **At rest.** Proposed dedicated SQLite store in an admin-controlled server data directory. Use established encrypted storage covering the database, temporary files, rollback journals and WAL. A verified encrypted volume is a simple Debian option. Alternatively evaluate a maintained encrypted SQLite implementation for compatibility with bundled SQLite, packaging and backups. Pick and document one supported configuration before live use. Never design a new cipher. Restrict directories and files to the service user, verify ownership, refuse redirected paths and fail closed on missing volumes or keys. Test a restart after the host unlocks. No blank replacement database.
3. **Keys.** Keep Plaid application secrets and access tokens server-side behind a small secret-store interface. Use OS-backed protection or a service-owned encrypted vault with separate key custody. Document startup, rotation, machine replacement and loss of the key. Never put production secrets in source, client bundles, ordinary settings, command lines, logs, diagnostic exports, household backups or ledger exports. Persist opaque handles and status only. Separate Sandbox and Production. A development build must default to synthetic input.
4. **Exposure.** Restrict outbound requests to configured official Plaid environments with certificate validation, deadlines, response limits and no arbitrary redirect destinations. No bank usernames or passwords pass through Sketos. Protect temporary Link URLs and callback tokens. Keep secrets out of the DOM except the short-lived handoff the admin needs. Use a separate hosted authorization context. Keep provider data to the selected accounts and necessary fields. Rotate or revoke credentials on compromise and document responsibility for any stranded connection after host loss.
5. **Diagnostics.** Allow operational state, counts, timestamps and safe error codes. Never include merchant descriptions, account identifiers, balances, raw requests, credentials or documents in global activity, browser telemetry, search, notifications, crash reports or support bundles. Keep readable transaction history inside Finances. Hide data on session loss and clear in-memory drafts. No plaintext browser persistence. Review dependencies and import parsers. [OWASP secrets guidance](https://cheatsheetseries.owasp.org/cheatsheets/Secrets_Management_Cheat_Sheet.html)

## Recovery is part of the first release

A Core settings backup or current workspace bundle must not imply it contains the new database. Show the latest **verified Finances backup**, storage destination, timestamp, coverage, warnings and whether another disk is used. Distinguish an export from a recoverable backup.

- **Snapshot.** Take a transactionally consistent snapshot with SQLite's supported backup mechanism or an equivalent consistent logical export. Capture all accounts, lines, statements, reasons, source links and decisions, valuations, history, preferences and version information. Exclude credentials, live jobs, Link attempts, sessions and transient pages. Protect staging, authenticate and encrypt the archive using maintained libraries. Include manifest, instance identity, schema, counts, hashes, last sequence and creation time. Reopen and verify before publishing atomically. Keep an independent copy with its recovery key stored separately.
- **Verify.** Offline verifier rejects tampering, missing records, broken references, unbalanced entries, duplicate identities and unsupported versions. Compare statement receipts, report totals and entry counts. Make failures legible without leaking amounts into global logs. A failed scheduled run retains the last good backup. Document what data cannot be recreated from bank history.
- **Restore.** Restore to an isolated directory with the network disabled. Check correct server or explicit admin-approved replacement. Migrate a copy, then verify integrity and balances before switching. Keep the previous store for rollback. Start with admin access, viewers disabled, bank links paused and no active provider secrets. Reconfirm the audience and reconnect explicitly. Review source overlaps before posting. A restore must not reactivate a previously removed connection or undo a disconnect upstream.
- **Export.** Admin can produce a portable, versioned machine-readable journal with exact cents and IDs plus spreadsheet-safe CSV for accounts, entries, lines, reports and valuations. Preserve raw text in the machine-readable format. Escape formula-like spreadsheet cells and warn that downloaded exports contain financial data. A different reader must reconstruct the example balances without Sketos or Plaid.
- **Upgrade and removal.** Snapshot before schema migrations and validate after. Missing storage blocks just Finances. Disable or uninstall preserves data. Explain separate choices to disconnect providers and permanently erase local data. Erasure is an explicitly confirmed admin action with an export option and a list of surviving independent copies.

## Release drills

Use a disposable host and synthetic canary strings. Record platform, version, commands, outcome and remaining limitations. No personal accounts, live connections or real transaction histories.

| Drill | Pass condition |
| --- | --- |
| Access | Admin can read and manage every account. Viewer can read reports and details. Replay every mutation and file export as viewer, unauthorized user, expired session, unrelated app and public route. All denied with no side effects. Disable during an open page and sync. |
| Leaks | Put a canary in a fake token, account suffix, payee and memo. Inspect logs, history outside Finances, activity, local caches, diagnostic package, exported data and restored files. Secrets never travel. Business data appears only where explicitly intended. |
| Crash and replay | Interrupt posting, matching, cursor publication, backup, migration and restore. Simulate full disk, unwritable directory and absent mount. Recover one acknowledged result or no change. Restore never replaces good state on failure. |
| Provider | Use wrong environment, expired consent, duplicate callback, missing grant, malformed input, changed account and delayed disconnect. No unreviewed postings, leaked data, orphan worker or false success. |
| Recovery | On Debian with the original disk unavailable, use the separate key and copy on a replacement host. Reproduce both January reports, business-free household totals, valuations, statement history and links offline. Reject wrong key, tampered archive and newer format. Re-enable viewers and relink only by admin choice. |
| Usability | A household admin can identify who sees the book, what was backed up, where the recovery key lives and the difference between pausing sync and removing access. A viewer can explain why a correction needs the admin. |
