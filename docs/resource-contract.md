# What a successful save means

[Architecture](architecture.md) · [Household permissions](identity.md) · [Solid profile](solid.md) · [Acceptance tests](verification.md)

**Proposed contract** · R2, R4, R5 and R7. The names below describe behavior. Database tables, wire formats and endpoint paths remain open.

Files, Notes and a Solid client can show three views of one resource. When a person saves through any of them, the others should see the same current revision, subject to their own access. A successful save promises local durability on a supported storage profile. The backup indicator advances separately.

## Identities and boundaries

| Record | Minimum information | What must remain true |
| --- | --- | --- |
| Resource | Opaque ID, kind, owner ID, current revision, deletion state | Renaming a file keeps its ID. An ID conveys no authority. |
| Revision | Unique revision ID, resource ID, parent, payload reference, digest, byte length, media type | Published bytes are immutable. Reverting creates a new revision. A digest never serves as a permission or public identifier. |
| Grant | Subject, resource or collection, actions, issuer, expiry, revocation | Changing policy does not rewrite content. Every path to access is accounted for. |
| Mutation receipt | Store generation, principal, client, operation ID, intent fingerprint, outcome | The same request has one effect within its documented retry window. A different actor cannot use the receipt. |
| Work item | Job kind, resource, input revision, authorization context, lease and retry state | A restarted job can run again without publishing obsolete output or repeating an external action. |

Distinguish a resource's stable identity from the host's current **generation**, a fresh identifier allocated after a full restore. Preserve resource IDs and history. Reject outstanding write credentials, stale jobs and revision validators from the previous generation. Reconfirm external bindings separately.

## A lost response during a save

Alex opens revision 7 and submits a change. The server commits revision 8, then the Wi-Fi drops. On reconnect the editor sends the same operation ID and intent. If still authorized, Alex learns that revision 8 was saved. No revision 9 is created. If Bea has since saved another revision, the receipt still refers to 8 and the editor fetches the current state separately.

If Alex has since lost access, even a valid receipt reveals no content, revision or title. A different payload with the same operation ID is a conflict. Fingerprint the target, action, expected revision and canonical request including the payload digest. Check access and an existing receipt **before** testing the old precondition. Authorize again inside the commit.

Retain receipts for a documented retry window. On expiry the client must reconcile before retrying. Use a client-generated stable creation ID with a create-if-absent condition for new resources. Never silently retry a non-idempotent external action such as submitting mail. A client without operation IDs must refetch after an ambiguous result.

## Publication sequence

1. **Admit.** Authenticate, check current rights, enforce size and quota limits, validate the volume and reserve bounded staging space. Keep uploads private. Never hold a database transaction open for a network upload.
2. **Stage.** Stream to a fresh object on the intended volume. Verify length and digest. Persist the bytes and required directory changes using the storage adapter's tested durability procedure. No client-visible pointer exists yet.
3. **Commit.** Serialize with grant, group, session and resource changes. Recheck identity, generation, authorization, volume, quota, duplicate intent and expected revision. In one durable metadata transaction publish the revision, head, receipt, quota charge and work record. Abort on any failed condition.
4. **Acknowledge.** Return the committed result and new validator. A disconnected client can reconcile. On uncertain commit status, inspect the durable receipt before retrying.
5. **Derive.** A worker leases a job, receives only the input it needs and stages its result privately. Check live authority, source revision and generation again at publication. Query-time access checks also apply to search, previews and cached representations.

A single writer owns local metadata. Use transactions or an equivalent serialization rule for all changes, including revocations. Separate payload storage requires a verified volume adapter. If a device vanishes after the last check, fail closed on missing bytes and report the unavailable revision. Software cannot make failed hardware honor acknowledged writes. Independent backups cover that risk.

## Failure matrix

| Interruption | What the next startup must see |
| --- | --- |
| Upload stops or space runs out before commit | Last published head, no receipt of success and reclaimable staging after active leases expire |
| Payload persisted, metadata transaction aborts | Prior head plus an unreferenced object. Cleanup must check all retained revisions, backup pins and live writers first. |
| Metadata commits, acknowledgement is lost | New head or a later successor, one matching receipt and one logical work item |
| Worker dies after producing output | Expired lease permits retry. Only one result per input revision and transform version may become current. |
| Grant is revoked during upload | If revocation commits first, publication fails. If the save commits first, it remains in history. Subsequent access follows the new policy. |
| Store is missing or belongs to another host | No automatic initialization. Stop writes, report the mismatch and preserve the expected identity. |
| Two editors change the same revision | One wins. The other receives a conflict and keeps the unsent draft locally. No silent overwrite. |

## Deletion, history and export

A deletion hides the live entry and records a tombstone. Reject stale writes to that ID. Preserve prior bytes only under the declared retention policy and active backup pins. A restore of one revision checks today's permissions and creates a new head. It does not replay historical grants. A deleted item recovered as a separate copy begins private.

Share access to the current version by default. Old revisions and deleted content require explicit history rights. A new reader should never see text removed before sharing. Export checks each linked object independently, reports omissions without inventing names for inaccessible items and includes an integrity inventory. The Markdown itself may already contain a private filename or caption. Warn the author about literal text before sharing.

**Decisions still needed** · Retry duration, retention defaults, garbage collection grace period, crash guarantees for each filesystem, handling of long-lived offline clients and quota semantics for shared content.
