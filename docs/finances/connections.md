# Plaid and file imports

[Roadmap](README.md) · [Review design](design.md) · [Ledger](ledger.md) · [Retirement](assets.md) · [Security](security.md)

**Required capability.** Let the household administrator connect several institutions, choose multiple accounts at each and see what arrived. No separate live bank trial. Use synthetic and Sandbox fixtures. Provider availability, entitlements, consent, cost and coverage belong to each deployment. Never bundle a shared production secret or assume a free plan is adequate for distribution.

## Connection choices

| Admin intent | Initial request | Data used |
| --- | --- | --- |
| Bank or credit card | Plaid Link with `transactions` | Account metadata, dated balance observations and `/transactions/sync`. Review spending, deposits, payments and transfers. |
| Retirement or brokerage | Link with `investments` | `/investments/holdings/get` for accounts, positions and securities. `/investments/transactions/get` for available activity. Separate ingestion from bank activity. |
| More details for existing connection | Check grants and available products. Request additional consent or use update mode as applicable. | Offer optional Liabilities data for supported debts where approved. Show manual debt entry otherwise. Never require this for ordinary checking. |

Do not require every product for every institution. Present the available data categories, purpose, third party, any ongoing access and removal behavior before Link. A single **Item** represents a login connection and can expose several accounts. Check for an existing Item before starting a new one. Support distinct legitimate logins at the same institution. Retain the masked name and local nickname separately. [Link parameters](https://plaid.com/docs/api/link/) · [Update mode](https://plaid.com/docs/link/update-mode/)

## Link with a home server

1. Admin chooses **Add account → Plaid** on an authenticated local session. Create a short-lived attempt bound to server instance, actor, session, environment, chosen products, nonce and expiry. Use opaque IDs. Allow one completion. Reject mismatched, replayed, expired or logged-out attempts.
2. Proposed first path is [Hosted Link](https://plaid.com/docs/link/hosted-link/) in a separate browser context so bank authorization can finish without a public Sketos listener or third-party code in the console. Verify product, OAuth, redirect and deployment constraints against current Sandbox behavior. Use a server-created `/link/token/create` with hosted flow enabled. Keep credentials and Link session lookup server-side. Expose only the short-lived launch URL to that admin. No analytics, referrer leakage or persistent browser storage.
3. On return to the local tab, check completion via `/link/token/get` with a bounded retry window. Confirm success and the corresponding session. Exchange the public token once via `/item/public_token/exchange`. Store the access token in the [server secret store](security.md) and persist only a reference in book records. Update mode for an existing connection ordinarily retains its token. Treat ambiguous exchange outcomes as recovery work, never a blind loop creating Items. Revoke abandoned new Items when an access token is available.
4. Fetch supported accounts. Offer **Create**, **Link existing** or **Skip** per account, showing type, masked suffix, currency, date and status. Validate type, currency and unique binding. Require confirmation for a replacement identity. No automatic mapping by nickname or last four digits. Request only needed accounts where supported. Discard unwanted records before storage. Do not publish unmapped account details to viewers.
5. Confirm opening date and initial history before importing. Prefer an actual statement closing immediately before the first included day. Example, Dec 31 close is the opening and Jan 1 starts activity. Or start at a confirmed current balance and exclude activity already contained in it. Where provider history depth must be chosen at Link, ask beforehand. Never combine today's balance with backfilled purchases without deriving and reviewing the true start. Flag incomplete dates. A manual account keeps its existing opening when linked.
6. If the hosted flow is unsupported in a target configuration, document the reason and separately review an isolated official Link flow. Do not widen network exposure or embed provider scripts into the shared administrative origin as a fallback. No public webhook or tunnel is necessary for the proposed polling path. Keep local entry available throughout.

## Source records and sync

| Record | Identity and durable state |
| --- | --- |
| Connection | Local ID, provider, environment, Item ID, product grants, consent deadline, secret reference, status, generation, last attempt, last success, error code and cursor. One serialized worker per Item. |
| Account binding | Connection, external account ID, local account ID, confirmed type and currency, inclusion window and generation. One active destination per source. Changing IDs pauses automatic matching. |
| Bank observation | Connection plus external transaction ID, source account, provider revision or normalized digest, bank and authorization dates, pending reference, exact amount, currency, sanitized description, active or removed state, review status. Keep revision history for decisions. |
| Investment observation | Plan, observation and price dates, fetched timestamp, partial flag, value and currency. Positions keyed by snapshot, account and security with lot/subposition identity when supplied. Activity keyed by connection and investment transaction ID. |
| Evidence link | Source revision, posting line or reviewed exclusion, reason and actor. Separate bank state, review status and reconciliation. Review actions carry the observed version. |

**Bank loop.** Start with a manual fetch and a modest scheduled check when enabled. Show last successful import separately from the provider's own data date. Coalesce overlapping runs and honor backoff. An ordinary sync reads available changes. Do not trigger chargeable refreshes as a side effect of opening a screen.

1. Acquire an Item lease and read generation plus committed cursor C. For an initial sync omit cursor. Stage bounded pages of added, modified and removed records until `has_more` is false. Use each `next_cursor` only for the next page. On failed pagination, including `TRANSACTIONS_SYNC_MUTATION_DURING_PAGINATION`, drop the temporary batch and restart from C. Do not persist a cursor per page.
2. In one transaction verify current connection generation, app enablement and cursor. Normalize and upsert the whole batch, resolve pending relationships across pages, enqueue reviews and advance the final cursor together. Replayed observations are harmless. A crash, full disk or concurrent disconnect cannot advance the cursor alone. Initial empty or partial history is a loading state until readiness is known. Retain the last good state.
3. For Transactions, a positive provider amount means outflow. A $25 charge produces a proposed −2500 signed ledger line for checking or the card and +2500 to expense. A −$25 refund reverses the signs. A card payment may appear as +$200 at checking and −$200 at the card. Keep one transfer, linking each source to its respective line. Use a separate normalizer for investment events and liability balances.
4. Keep pending observations display-only. A pending authorization may disappear, change amount or be replaced by a different posted ID. Use the provider's pending reference when present. A missing reference only supports a suggestion. No pending entry to reverse. Modifications before review replace the suggestion with a visible change. A removed unposted item exits the queue with history. Changes or removals after approval open a discrepancy. Never erase, recategorize or reverse a journal entry automatically.
5. A new account on an existing connection requires confirmation. If a previously skipped account is enabled after the Item cursor advanced, run a separate bounded history backfill or a full idempotent Item replay without losing current progress. Show any unavailable range. Keep old matches during reconnect. Never merge across Items solely by amount and date.

[Transactions API, signs and cursors](https://plaid.com/docs/api/products/transactions/) · [Pending and posted states](https://plaid.com/docs/transactions/transactions-data/)

### Retirement loop

Fetch plan balances and holdings independently of investment activity. Keep an atomic dated snapshot for each complete response and the last known good snapshot on error. Mark partial, missing or stale data explicitly. Preserve exact quantities and reported prices with their dates. Use the [valuation policy](assets.md#valuation-policy-for-review). The bank cursor does not apply to securities.

Read investment activity in explicit date windows with bounded count/offset pagination. Re-fetch an overlap for corrections, deduplicate by ID, handle cancellations and verify stable page coverage before advancing the window. Revisit older available windows periodically. A partial response cannot establish deletion. Mark `PRODUCT_NOT_READY` or limited initial history as loading with a delayed retry. Never infer that a returned month is lifetime history. A holding snapshot is still useful without trades. [Investments overview](https://plaid.com/docs/investments/) · [Investments fields](https://plaid.com/docs/api/products/investments/)

## One review queue

A source may be pending, ready, matched, posted, excluded, changed or withdrawn. Only matching to an entry or posting a reviewed entry affects the connection to the ledger. Pending, excluded and unresolved rows do not change posted balances. Count unresolved items on affected reports.

- Prefer an existing source identity, then an unmatched manual line in that account with exact signed amount and currency. Suggest when dates are within three days and merchant evidence helps. Flag ties. For transfers suggest opposite signs, equal amount, different owned accounts and plausible dates. Show both descriptions. Require confirmation. Preserve each clearing date.
- If the other side has not arrived, allow one transfer with an unmatched leg. When it arrives, match to the leg. If two independent posted entries exist, show the conflict and require an explicit correction. No silent deletions. Itemized fees require a split.
- Suggest a category with an explanation such as “You used Groceries here last time.” Rules are scoped by account and payee, previewable, reversible and suggestion-only in v1. Provider categories are hints. A change to an accepted entry goes through the normal correction process.
- Import CSV with encoding, header, date order, currency, decimal and direction preview. Require account selection and a checked sample. Preserve a batch digest, row identity and occurrence index for equal rows. Prefer stable bank IDs such as FITID scoped to account for OFX/QFX. Fall back to review across overlapping files and Plaid. Two identical coffees may be real. Limit size and row count, disable XML external entities, reject invalid rows explicitly and clean temporary data. Undo only unposted source decisions directly.

## Operational cases to test

| Event | Expected handling |
| --- | --- |
| WAN down, rate limit or provider outage | Retain local book, show last success and next retry. Bound retries with jitter. Never call a failing service in the page render path. |
| Consent expiring or login required | Show **Reconnect** to admin. Check Item status and expiry, use [OAuth update mode](https://plaid.com/docs/link/oauth/) and preserve mapping where verified. Viewers see stale data status. |
| Remove a single mapping | Stop importing that account and retain local history. Explain whether the provider still has access to that account. Never remove sibling accounts implicitly. |
| Disconnect institution | Stop jobs and invalidate in-flight commits immediately. Explain affected accounts. Use [Item removal](https://plaid.com/docs/api/items/) for remote revocation. If offline, show “Provider removal pending” and retain only the protected handle needed to retry. Confirm removal before destroying it. Retain approved books. |
| Disable app or restore backup | Stop all workers. Disabling is distinct from revoking provider access. Restored records have no active secrets or jobs. Relink with explicit admin action, review new identities and overlapping history. |
| Fixture sequence | Run two Items with checking, card, a skipped account and an IRA. Fail page two, replay, replace a pending charge across pages, change a reviewed amount, withdraw a reconciled source, disconnect mid-run, reconnect with changed IDs and re-import the same file. Assert exact cursor, review counts, one J12 and no unapproved changes. |
