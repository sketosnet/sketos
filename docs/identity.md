# Household identity and permissions

See [Family files and identities](family.md) for shared Files and Notes, optional Debian accounts and the limits of disk ownership. The versioned Files and Notes catalog described below applies to Personal.

[Project overview](../README.md) · [Threat model](security.md) · [Solid](solid.md)

**Requirements** · R2, R4, R7. Local sign-in and recovery must work without an external identity provider. The same grant must have the same practical effect in every supported app.

## Current local account boundary

Core owns usernames, password verification, sessions and the [Space directory](spaces.md). [People](apps.md) owns the optional contact directory. A name or email match never establishes that a contact controls an account.

The test build accepts one short-lived local claim link, then authenticates username and password against salted Argon2id hashes. It keeps up to 128 sessions in memory. Auto-logout defaults to 12 hours of inactivity. Administrators can select 10 minutes, 30 minutes, 2 hours, 12 hours or Never in Users & Spaces. People can opt their current local session out in the profile popover. Sign-out invalidates one session. Resetting or suspending a member invalidates all that member’s sessions. Apps can require membership in a Space. Membership never confers administrator rights. The administrator can reset member credentials, so use disposable accounts. The prototype has one administrator, no external token issuer and no federated sign-in.

[Remote administration](cloudflare.md#optional-remote-administration) requires a dedicated admin passkey and the administrator password. The 15-minute maximum applies even when local auto-logout is off. A member session cannot become an administrator session.

The [recovery reader](updates.md) restores directory structure, strips credentials, binds the next claim to the prior administrator name and suspends members. Account IDs are fixed usernames in the trial. The [preview](preview.md) binds app scopes to the current session and fixed usernames. Introduce immutable principal IDs before allowing account renaming or deletion.

## Proposed account model

Give each person a stable internal ID. Display names, email addresses, device registrations and verified external identities can change. Give applications their own IDs. A device session identifies where a person signed in. It does not own the person's files.

| Role or actor | Ordinary authority | Boundary |
| --- | --- | --- |
| System administrator | Set up storage, install updates, invite people and inspect service health | No automatic private-content browsing in the application. A host administrator with disk access has stronger powers. |
| Resource owner | Read, edit, share, export and manage the item | Account transfer and shared household ownership need explicit rules. |
| Household member | Use personal space and resources shared with them | Membership alone grants no access to another person's private space. |
| Guest | Use the exact resource and actions granted until expiry or revocation | No implied directory listing or access to adjacent attachments. |
| Extension | Exercise its approved rights within the acting person's current rights | Unattended jobs need an explicit service grant with its own limits and revocation. |

An owner can grant a group access. Show whether a person has access directly, through a group, or both. Removing one path must immediately reveal any that remain. Defer public links until expiration, revocation, logging and preview behavior are specified.

## Proposed lifecycle

1. **Claim a fresh host.** Require evidence of local control, such as a short-lived code shown on the host. Only one simultaneous claim may succeed. Disable the initial flow immediately afterward.
2. **Enroll the owner.** Set up a local sign-in method and an independent recovery method. Verify recovery before relying on the server. Consider passkeys once the local origin and domain migration plan are proven.
3. **Invite a member.** Bind an expiring, single-use invitation to its intended role. Require confirmation before joining. Start with a private space and no implicit shares.
4. **Link another identity.** Require fresh local authentication and proof of control of the external identity. Reject an identity already linked elsewhere. Email equality is insufficient.
5. **Lose a phone.** Revoke that session and its device credentials from another trusted session. Invalidate pending access and record the event. Leave unrelated devices intact.
6. **Remove a member.** Suspend sign-in, withdraw grants and stop delegated jobs. Resolve privately owned and jointly used data before deletion. Display retention and backup consequences.

## Effective access at an operation boundary

Authenticate the actor and identify the app. Deny a suspended person, revoked session, expired grant or unapproved app before reading a protected resource. Resolve the union of current ownership, direct and group permissions for the requested action. Intersect that set with the app's delegated scope, session restrictions and the resource's current state. No applicable permission means denial. Keep system administration separate from resource ownership.

Use the same evaluation for individual reads, lists, counts, thumbnails, exports and background work. A list containing a note conveys no independent permission to its linked photo. Invalidate cached decisions on every change to memberships, grants, sessions or app authority. For the first design, favor a fresh authoritative check over caching permissions. Serialize the final check on a change with its [publication](resource-contract.md).

When revocation succeeds, reject subsequent requests and stop new work immediately. Cancel active transfers where possible and check again before sending another range or resuming a stream. Bytes already delivered or in transit cannot be recalled. Withhold a feature if its cache or proxy can continue to serve new requests after revocation.

Full recovery uses the [custodian and re-enrollment process](storage.md). The custodian's ability to unlock a backup is a distinct power and must be disclosed during enrollment.

## Permission test

Alex shares a note with Bea as a reader. The note links to a separate photo. A calendar extension also runs as Bea.

| Attempt | Expected outcome |
| --- | --- |
| Bea opens the note in Files or through an authorized Solid client | Same readable revision |
| Bea edits the note or lists Alex's other notes | Denied |
| Bea follows the photo link | Denied unless the photo has its own grant |
| The calendar extension opens the note | Denied because it lacks a note grant |
| Alex removes the share while a preview is queued | No new preview, search result or download is delivered to Bea |

Copies already downloaded are beyond the server's ability to recall. Make that clear before sharing.

**Open questions.** Can an owner delegate emergency access to another person? What happens to joint resources after an account is retired? Which sign-in methods survive a hostname change? Resolve these before recommending a recovery design.

Design references include [NIST SP 800-63B-4](https://pages.nist.gov/800-63-4/sp800-63b.html) and the OWASP guides to [authorization](https://cheatsheetseries.owasp.org/cheatsheets/Authorization_Cheat_Sheet.html) and [session management](https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html).
