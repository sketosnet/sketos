# Security model and review plan

[Project overview](../README.md) · [Identity](identity.md) · [Restore drill](storage.md) · [Connectivity](connectivity.md)

**Requirements** · R2, R4, R7–R9. Protect household data and private metadata, limit the effect of a compromised component, and make recovery possible without the service operator.

**Status** · Proposed controls and tests. No assurance of implementation, audit or certification.

## Current development controls

The [loopback trial](preview.md) uses single-use enrollment. Source builds write an owner-only setup link. Installed Mac services use the separate administrator handoff below. Both expire the code after 30 minutes and rotate it on restart. Closing the browser alone does not invalidate a session. Current-password checks protect password changes, member resets and signing out other sessions.

The [sign-in guard](../src/bin/server/auth.rs) counts failures over a rolling minute, ten per username and one hundred across the service. Denials log a generic rate-limit notice. A large burst can still delay other accounts. These counters are local to the running process. They are insufficient evidence for network deployment.

If Core replaces settings but cannot confirm the directory sync, it reports the error and invalidates affected live credentials. A failed save before replacement retains the previous state. After uncertain durability, check the effective settings again after restarting. The [server tests](../tests/web.rs) cover account and resource boundaries. No independent audit or physical power-loss qualification has been completed.

## Trust boundaries

A home network can include guests and compromised devices. Authenticate every sensitive operation, including LAN requests. Treat browsers, native clients, third-party apps and remote relays as separate actors. A process with full host control may read mounted content and alter software. Ordinary application permissions cannot guarantee secrecy from that administrator.

Prioritize original files, private communications, credentials, recovery material, access policies and update authority. Filenames, search suggestions and thumbnails can disclose sensitive information even if the original is protected.

### macOS package preview

A one-time administrator installation provisions a non-login machine account. The menu client has read access to the temporary enrollment code for Mac administrators. The server has no reason to inherit the installing user's home directory, login session or access to personal files. Machine configuration and recovery material stay in the mode-0700 service store. The [Mac guide](mac.md) details the paths, limits and remaining release gates.

The dedicated service account and filesystem permissions are the baseline. A separate, deprecated macOS process policy limits writes to the service data and enrollment folders. Core checks the identity and a denied write at startup. Missing enforcement must prevent startup. Neither check establishes safety against a compromised installer or a host administrator. The bundled server omits host storage operations. Privileged storage integration requires a separate design and review before distribution.

## Review matrix

| Failure or abuse case | Proposed protection | Evidence before enabling the feature |
| --- | --- | --- |
| A neighbor claims an unconfigured server | Prove physical control, expire setup credentials and serialize enrollment | Two concurrent claims produce one owner. Reusing the setup secret fails. |
| A lost phone retains an active session | Per-device revocation, bounded sessions, fresh verification for sensitive changes | A revoked device cannot retrieve the next protected response, including from a cache. |
| A member learns another person's resource ID | Deny by default and recheck rights on each operation, including previews, listings and exports | Run the same access matrix through the UI, API, background tasks and Solid. |
| A web page attempts an unwanted state change | Validate origin and request intent, protect cookies and isolate extension content | A cross-origin test page cannot change membership or start an export. |
| A parser or app mishandles untrusted media | Restrict filesystem, network, CPU, memory and execution time. Keep privileged tools separate. | A failing worker cannot overwrite originals, read secrets or exhaust resources needed for sign-in. |
| A bad update reaches the catalog | Verify provenance, signatures, version and freshness. Separate publisher and platform trust. | Reject modified artifacts and unauthorized downgrades. Rehearse signing-key replacement. |
| Backup credentials or the primary host are lost | Independently protected versions, offline recovery material and restore rehearsal | Recover onto a clean machine with no cloud login. Identify missing data and quarantine stale grants. |
| A provider fails or a domain changes hands | Independent local access, scoped credentials and explicit identity rebinding | Disable the service and prove the replacement hostname inherits no sessions or grants. |

## Operational rules to evaluate

- Prefer maintained identity and cryptographic libraries. Rate-limit authentication and recovery attempts. Keep recovery paths independent of an inbox hosted on the same failed server.
- Separate transport encryption, disk encryption, backup encryption and end-to-end encryption in product claims. Server-side search and thumbnail generation ordinarily need access to content. Define key custody and what each mode protects before choosing one.
- Record actor, action, time, resource ID and outcome for access changes, exports, recovery and privileged operations. Limit retention and restrict who can read logs. Exclude content, passwords, bearer tokens and recovery codes. Preview support bundles before sharing.
- Require a documented update path, security maintenance window, private reporting channel and rollback exercise before inviting public deployment. Keep remote exposure disabled on unmaintained hosts.
- If compromise is suspected, isolate remote entry points, preserve diagnostic evidence, revoke affected credentials from a trusted device and recover verified data on a clean host. Re-enable routes only after review.

## Open decisions

Can households accept the proposed [recovery custodian](storage.md) model, and how will that custodian rotate keys? Which metadata remains visible under encryption? How will isolated clients verify update freshness without a reliable clock? Can each proposed OS enforce extension limits? Keep risky features off until the relevant answer has a test.

Review against [OWASP authorization guidance](https://cheatsheetseries.owasp.org/cheatsheets/Authorization_Cheat_Sheet.html), [session management guidance](https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html) and [The Update Framework](https://theupdateframework.io/docs/overview/).
