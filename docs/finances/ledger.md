# Journal, registers and reconciliation

[Roadmap](README.md) · [Screens](design.md) · [Sources](connections.md) · [Valuations](assets.md) · [Worked CSV](january.csv)

The unit of truth is a **posted journal entry** containing two or more lines. The register is a view of those lines. A bank observation, a screen suggestion, a budget allocation and a projected payment are never posted entries on their own. One transfer has one entry, even with two bank sources.

## Proposed storage contract

Use typed Rust domain values and a versioned, transactional SQLite schema. Keep the book self-contained and rely on foreign keys, unique constraints, checks, a single journal writer and verification on restore. Enable foreign keys per connection. Use stable opaque IDs, unique within a book, and composite book-scoped references. The fields below are a minimum design, with more detail for provider records in [connections](connections.md).

| Record | Essential fields and constraints |
| --- | --- |
| Book | ID, name, ISO currency, time zone, version, monotonic posting sequence and schema version. One active household book. Reject mixed currency v1. |
| Account | ID, class, subtype, nickname, parent, group order, opened date, closed date, optional external binding, version. Class in asset, liability, equity, income, expense. A category is a named income or expense account. Group nodes cannot receive postings. Opening equity and valuation equity are system targets. |
| Entry | ID, kind, effective local date, payee, memo, actor ID, UTC creation time, posting sequence, originating command, optional reversal-of, replacement-of or refund-of. Unique posted sequence, at most one reversal per original. Keep drafts separate. |
| Line | Entry ID, ordinal, leaf account ID, signed integer minor units, optional split memo and reference to original line. Unique entry and ordinal. Separate matching and reconciliation records, so posted lines never mutate. |
| Receipt and history | Unique book and request ID, canonical request digest, result ID, actor, timestamp and change reason. Record administrative changes, source decisions, corrections, statement reopenings and before/after references. Keep secrets out of audit records. |
| Source | Provider or file, external identity and revision, status, local account, amount and dates, review decision and link to matched line. One active match per source event. Record manual supersession, no destructive cascade. |
| Statement | Account ID, previous certified closing, through date, target amount, included line IDs and clearing dates, revision, operator and completion time. One active certification per line. Reopen creates history. |
| Valuation | Asset ID, observation date, source, amount, quality, currency, accepted entry or reviewed zero change and supersession ID. Retain accepted history independently of feed availability. |

Index lines by book and account, entries by book, date and sequence, unmatched sources by account and status, and statement membership by line. Register order is effective date then sequence then ordinal. Aggregate same-account lines per entry for the displayed change. Use a consistent read snapshot for header, page and totals. Carry the revision in pagination cursors. Rebuild all cached balances from lines.

## Money and invariants

- Parse decimal strings exactly at the boundary. For USD require whole cents, checked signed 64-bit storage, checked wider sums and no binary floating point money. Use integer strings on the wire to avoid browser precision loss. Keep share quantities, prices and rates as separate exact decimals. Document rounding only where calculation requires it. Reject overflow or ambiguous precision.
- Internally **debit is positive** and **credit is negative**. Each entry has at least two nonzero lines, two distinct accounts, one currency, valid open targets and a sum of exactly zero. Disallow all-zero net movement. Validate complete entries together before marking posted. Use a database guard at finalization and block direct edits/deletes of posted entries and their lines. A failed command leaves no visible draft lines, match or receipt.
- Display assets and expenses as their signed sum, liabilities, equity and income as its negation. A positive card charge therefore increases the amount owed. Show negative balances honestly. The public entry editor uses direction and positive amounts. Never have the user choose the sign convention.
- A local date determines reporting. Keep bank authorization date, settlement date per side, value date and server timestamps separately. Use ISO dates, inclusive report boundaries and the book time zone. No implicit UTC-midnight shifts. Preserve bank-supplied date-only values. A future scheduled occurrence stays outside the journal until confirmed.
- Restrict opening and valuation equity to their explicit workflows. No automatic “miscellaneous” or suspense balancing line. Outside a true split, a transfer across owned accounts cannot hit income or expense. A fee can. A credit-card purchase records spending when purchased. Loan principal reduces debt. A later refund credits the original expense category.
- For each date, **assets − liabilities = directly posted equity + cumulative income − cumulative expenses**. Show accumulated results as part of equity without manual closing entries. P&L is income minus expenses over the selected period. Net worth change must equal that period's result plus direct equity movements. Separate opening corrections and valuations. Test over every fixture prefix, including prior periods and negative balances. Never count an opening or home revaluation as wages.

## Write path

1. Authorize and parse a typed intent. Check the server-derived role and scope again at commit. Reject client-supplied actors or roles. Keep provider calls outside database transactions.
2. In a write transaction, find the idempotency receipt first. Return the original authorized result on a matching retry even if the book has since changed. Reject reuse with a different payload. Check expected versions on affected records, statement locks, dates, account eligibility, split remainder and source ownership.
3. Generate postings on the server using the same function for preview and commit. Validate both domain rules and balance. Allocate sequence, write entry, lines, links, changes and receipt atomically, advance book version and commit before acknowledging. On busy, full disk, cancellation or crash roll back. An unknown response is retried with the same ID.
4. On a wrong entry show **Correct** or **Reverse** with a required reason. Post exact opposite lines and, for a correction, a replacement in one transaction. Keep the chain and original evidence. Transfer any active match only after rechecking date and amount. Exclude reversed pairs from ordinary display by grouping them, but include all lines in arithmetic. Make the full journal available. A closed statement requires the explicit process below.

### Proposed service surface

Names are illustrative. Follow the existing scoped server transport. Put sensitive parameters in request bodies. Return structured errors with field name, safe copy and next action. Never expose internal exceptions or credentials.

| Operation | Request → result |
| --- | --- |
| `accounts.list`, `register.page`, `entry.read` | Filters, account ID or entry ID and optional cursor → book version, rows, linked source status, totals and next cursor. |
| `reports.balance_sheet`, `reports.pnl`, `reports.lines` | As-of or inclusive bounds, optional account → subtotals, data coverage, dates and matching line references. The line sum reproduces the selected figure. |
| `accounts.create`, `accounts.organize`, `accounts.close` | Type, nickname, optional opening and date or hierarchy change → validated account, opening entry if any and new version. |
| `entry.preview`, `entry.post`, `entry.correct`, `entry.reverse` | Typed intent, dates, amounts, accounts and optional evidence → lines, before/after balances, result effect, warnings and committed ID on write. |
| `review.list`, `review.resolve` | Source version and decision → match, split, transfer, approval, exclusion with reason or unresolved conflict. Reuse journal writer. |
| `statement.start`, `statement.check`, `statement.finish`, `statement.reopen` | Account, date, checked lines and target → draft difference or immutable receipt. |
| `values.observe`, `values.accept`, `connections.*`, `backup.*` | Admin-only changes with separate tests for denied writes and replay. Viewer may read stored values and their history. |

Example intent for **J12** after setup, using readable fixture aliases. Production uses opaque IDs. All mutating intents carry request ID and relevant versions. Preview does not reserve a sequence.

```json
{
  "request_id": "jan-card-payment-1",
  "expected_version": 11,
  "kind": "transfer",
  "date": "2027-01-16",
  "from": "checking",
  "to": "card",
  "amount_minor": "20000",
  "currency": "USD"
}
```

Expected lines are card +20000 and checking −20000. A second source matches the existing opposite line. Retrying with 21000 and the same ID fails. Also test stale version, session expiry, missing scope, wrong class, same source and target, closed account, invalid date, unsupported currency and nonzero split remainder.

## Worked month

[january.csv](january.csv) is a **test vector**, one row per journal line. Group by entry ID in file order. Debit and credit columns are unsigned cents, exactly one nonzero per row. Account names are stable fixture keys. Load `base` first. Stage the bank observation for J13 separately and compare generated postings with its `review` lines only after approval. Add a pending $12.60 café hold in the test harness. The hold never enters the CSV.

| Case | Debit | Credit | Expected lesson |
| --- | --- | --- | --- |
| J01 opening | Checking $2,400 and Savings $3,000 | Card $420 and Opening equity $4,980 | The opening does not create income. |
| J02–J05 | Checking $2,100, Rent $1,350, Groceries $86.40, Savings $300 respectively | Pay, Checking, Card, Checking respectively | Transfers have no P&L effect. |
| J06 split | Groceries $49.50 and Household $15 | Card $64.50 | One purchase, two categories. |
| J07 refund | Card $10 | Household $10 | Net Household spending $5. |
| J08–J11 | Wallet $45 and $35, Clothing $20, Checking $60 | Sales $45 and $35, Wallet $20 and $60 | Wallet ends at $0. Payout is a transfer. |
| J12 payment | Card $200 | Checking $200 | Cash and debt fall equally. |
| J13 approval | Groceries $38.75 | Checking $38.75 | Review changes both reports once. |

| Checkpoint | Checking | Savings | Card owed | Income | Expenses | Surplus | Net worth |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| After J01 | $2,400 | $3,000 | $420 | $0 | $0 | $0 | $4,980 |
| After J12 | $2,710 | $3,300 | $360.90 | $2,180 | $1,510.90 | $669.10 | $5,649.10 |
| After J13 | $2,671.25 | $3,300 | $360.90 | $2,180 | $1,549.65 | $630.35 | $5,610.35 |

Groceries after J13 total $174.65. January 10–12 alone shows $54.50 in net spending. After J13, reverse J13 once to recover J12 totals, then replace it with two lines of $30 and $8.75 against Checking to recover J13 totals with a new category breakdown. A duplicate reversal must fail.

## Statement reconciliation

1. Use the previous certified ending amount as the starting point. For a first statement explicitly verify the opening line against its start and avoid counting it in activity again. Block overlapping active periods. Include previously outstanding entries that cleared this period.
2. Check individual account lines against the statement, independently of the opposite account. Store cleared dates separately. Bank match suggests a check. Pending and unresolved source rows remain outside checked activity. Show earlier outstanding checks and any feed gaps. A payment on Jan 16 may clear checking on Jan 16 and the card on Jan 18.
3. Compute **difference = statement ending − (starting + sum of checked changes)** using normal display signs for that account. For checking after J12 the Jan 17 statement gives −$38.75. Approve and check J13 to reach $0. For the card, $420 + $86.40 + $64.50 − $10 − $200 = $360.90 after all clear. Test a one-cent error. Disable finish until exact, with unresolved discrepancies addressed and outstanding items explicitly acknowledged.
4. Lock the certified line set and report snapshots against backdating. An outstanding line can clear later without changing a prior receipt. A correction affecting a locked period requires a dated adjustment in an open period with an explanation or an admin reopening that period and all dependent statements in order. For a multi-account entry check every affected lock. Preserve superseded receipts and reasons. Provider changes only raise a review case.
