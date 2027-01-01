# Sketos Finances

[Built-in applications](../apps.md) · [Sketos roadmap](../roadmap.md) · [Review the screens](design.md) · [Ledger](ledger.md) · [Retirement, assets, v2 and v3](assets.md) · [Plaid and imports](connections.md) · [Security and recovery](security.md)

**Proposal for review · no implementation authorized.** Start with the [register and account design](design.md). The owner wants to review how people organize accounts, enter transactions and learn from the reports before work begins. Publishing or merging these notes does not approve the design. Record decisions against D1–D7 in the review, carry them into these documents and wait for an explicit go-ahead before F1. All examples are synthetic.

## Product promise

A person who has never made a journal entry should be able to answer four questions after their first statement.

- **What do I have, and what do I owe?** See the balance sheet on a date.
- **Where did my money go?** See income and expenses over a period, with a separate explanation of cash movements.
- **How much is tied up in retirement and property?** Show values, dates and debt alongside spendable money. Explain estimates and missing data.
- **Can I trust these numbers?** Trace any total to a register, a balanced entry and the source or person who supplied it. See any outstanding review work before relying on the result.

Finances is an optional first-party app. Sketos owns the household ledger. Plaid supplies read-only bank activity across institutions and accounts. No second household ledger, Odoo dependency, bank credential migration or separate institution feasibility test is needed. Existing local records, manual entry, reconciliation, reports, exports and restore must work offline. Disable the app without erasing its books.

**Proposed first release.** One household book, full access for the server administrator and read-only access for viewers, USD cents, one time zone, personal checking, savings, cash, cards, wallets and manually tracked loans. Several bank logins and accounts per login, [retirement balances and holdings where Plaid supports them, property estimates and home equity](assets.md). A small starter chart, manual and split entries, transfers, refunds, import review, statement reconciliation, two linked reports, export, tested recovery and Plaid. Keep book IDs for data integrity and restore. No money movement, investing lots, foreign exchange, payroll, tax filing, invoice lifecycle or public sharing. An unsupported account is visible at connection setup with an explanation.

## Work in order

Each row is a reviewable change or a small series. Ship behind a disabled-by-default app. Use synthetic data through F6, including a fake provider and Plaid Sandbox. Treat security issues as blockers at the stage where they appear. The last column gives the evidence to attach to each change.

| Step | Deliverable and starting point | Evidence required to move on |
| --- | --- | --- |
| F0 · Owner review | Walk through [D1–D7](design.md#decisions-for-the-owner) at desktop and phone sizes. Record amendments and approval. | Reviewer can predict what a card payment, refund and split will do to both reports. Capture any confusing labels. Stop here for now. |
| F1 · Household foundation | After approval, decide [custody and isolation](security.md) in a short ADR. Register the app, provision one household book, version its store and authorize each request. Define the backup format before storing entries. | App disabled on upgrade. Admin can do everything. Viewer writes, wrong scopes, suspended accounts, public routes and missing keys fail closed. Core still opens with a damaged book. |
| F2 · Journal | Implement [account rules, posting, replay protection and reversals](ledger.md). Load the [worked month](january.csv) into a temporary store. Build balance and period queries before UI summaries. | Property tests prove zero-sum entries, exact cents, report identities, one result on retry and no partial posting on failure. Cross-book, stale and invalid commands fail. |
| F3 · Everyday register | Guided chart setup, signed running balances, entry editor, transfer matching, category splits, source detail, correction history, Balance sheet and Income & spending. Implement the [screen contract](design.md) using F2 queries. | Keyboard and touch walkthrough. Post the same purchase from a form and a staged example in separate test books. Both yield identical lines and drill-down totals. Repeat at 320 px and 200% zoom. |
| F4 · Statement and portability | Add [statement reconciliation](ledger.md#statement-reconciliation), a reusable review queue, CSV mapping, safe exports, encrypted snapshots and offline restore. Add bounded OFX/QFX parsing in a follow-up if reliable fixtures are available. | Re-import twice, match transfers across dates, fail a statement by one cent, finish at zero, restore elsewhere without a network, reproduce reports and history. Wrong key and interrupted restore leave original intact. |
| F4b · Asset values | Implement [dated valuations and linked debts](assets.md) from manual input first. Use the same valuation process for the investment feed. | Add a home and mortgage, change the estimate, correct a stale value and check the historical balance sheet. Keep cash, net worth, equity changes and P&L distinct. |
| F5 · Plaid | Implement [connection, mapping, sync and disconnect](connections.md) against fixtures, then Sandbox. Use the same review actions as F4. Include reconnect and changed-account review in this milestone. | Two Items, multiple accounts, one omitted account, overlapping manual data, event replay, paginated mutation, pending replacement, changed posted source and token loss. Zero unapproved postings or duplicate transfers. |
| F5b · Retirement | Add a consented Plaid Investments connection, account totals, holding detail and available investment activity. Use [the retirement acceptance cases](assets.md#retirement-checks). | Partial history, absent cost basis, a rollover and conflicting holdings all have explicit states. Posting a contribution and accepting a mark cannot count it twice. |
| F6 · Household release gate | Run the [release drills](security.md#release-drills) on supported hosts including Debian. Record known limits, support matrix, consent, privacy, backup and disconnect instructions. Review licenses, provider access and secret handling per deployment. | Publish test results with synthetic data. Require owner opt-in and a working recovery kit before allowing real inputs. No live account needed for CI or design review. |
| F7 · After the core | Add marketplace detail and optional envelopes as separate slices. Reuse the journal, report queries and reconciliation. Each slice gets its own small design review and example file. | Every slice can be disabled without altering existing entries. Compare before and after reports against the cases below. |
| V2 · Financing and leases | Design [commitments and comparisons](assets.md#v2-financing-and-leases) for devices, vehicles and homes. Include the amortization work below. | Reproduce payment schedules, early payoff quotes and equal-horizon cost comparisons including a real 0% case. No automatic journal entries from what-if calculations. |
| V3 · Business visibility | Add [business detail alongside the household](assets.md#v3-business-details) from an existing system. Start with read-only imports. | Repeated imports, a revised statement, partial ownership and a matched owner transfer leave personal activity free of duplicate income and assets. |

**Handoff.** Start each change by reading the affected contract and the current branch. Name the milestone, list the invariants and include failing cases before adding a feature. Keep review evidence beside the relevant milestone. Run `cargo test --locked` plus the affected existing session, console and recovery tests and new Finances tests. Record actual commands and results. Use a temporary household with no production credentials. Do not mark a feature complete on UI screenshots alone.

## Where to work in Sketos

Baseline inspected on `develop` at `80cdfa7`. Paths below are landmarks. Proposed files do not yet exist. Resolve any binary or package renames on the implementation branch.

| Area | Existing boundary and proposed change |
| --- | --- |
| Optional app | Add `App::Finances` and slug `finances` in [workspace.rs](../../src/workspace.rs), update exhaustive matches, labels in [storage.rs](../../src/workspace/storage.rs), catalog, launch, lifecycle and migration tests. Exercise old serialized households and app count limits. Exclude generic resource writes, shares, Originals browsing and automatic Family access. |
| Backend | Put typed commands, money, posting, queries, migrations, imports and statements in a proposed `src/workspace/finances/` module. Use a dedicated encrypted SQLite store per book, outside the bounded JSON workspace, shared Library and Originals. This is a proposed exception to the [default storage model](../apps.md). Justify and test it in F1. No change to encryption for unrelated apps. |
| Server | Follow the routing pattern in [photos_api.rs](../../src/bin/server/photos_api.rs) with separate `finances_api.rs`. Extend [service.rs](../../src/bin/server/service.rs) and [session checks](../../src/bin/server/sessions.rs). Verify router registration, app scope, current admin or view-only role and local access on every operation. No provider I/O under the global service lock. |
| Web | Register in [apps.js](../../web/apps.js) and [admin.js](../../web/admin.js). Use a dedicated `web/finances.js`, scoped styles, the asset allowlist and existing navigation, appearance and density controls. No personal totals on the launcher or management screens. |
| Recovery and jobs | Review [Core snapshots](../../src/core.rs), [backup schedule](../../src/bin/server/schedule.rs) and [storage policy](../storage.md). Add explicit Finances coverage and independent offline verification. Give provider jobs their own bounded queue, permissions, cancellation and retry policy. Keep backup scheduling independent. |
| Tests | Propose `tests/finances.rs`, module tests, `scripts/test-finances.py` for isolated HTTP and recovery drills and browser tests following the existing scripts. Include app removal and older backups. Add CI coverage without production keys. |

## After the core

### Marketplace and Vinted

Start with a **wallet** asset account. Support order reference, dates, sale, purchase, return, fees, shipping and payout. First map a user-supplied file or enter an order manually. Preview mappings and deduplicate by source and order/event ID. Hold pending proceeds outside available funds. For a completed sale record the gross amount, costs borne by the seller and net wallet proceeds. On payout, debit checking and credit the wallet. Match the bank deposit to that entry. Spending the balance works without touching checking.

Use the [worked month](ledger.md#worked-month) as a minimum. Then test a $50 sale less $3 seller fee, $47 received, one partial refund and a combined payout. A returned order references the original. Show proceeds separately from profit. If acquisition cost is unknown, label profit unknown. For resale inventory, review cost method separately and post cost of goods sold against inventory at sale. Never infer taxable profit from wallet deposits. Do not require scraping or assume general access to the [restricted Vinted Pro API](https://pro-docs.svc.vinted.com/).

### V2 loan schedules and amortization

Keep **schedule**, **what-if scenario** and **posted payment** separate. Start with fixed-rate, monthly loans. Capture outstanding principal as of a date, interest rate, next due date, term or contractual payment, rounding convention and optional escrow. Import the lender's schedule if provided. Show opening principal, interest, principal paid, extra principal, escrow, payment and ending principal each period. Use decimal arithmetic, handle zero interest, adjust the last payment to the remaining cents and flag a payment that cannot cover interest. Unsupported daily accrual, variable rates or fees require a lender schedule or a manual split.

Match an actual withdrawal to a proposed split, confirm any variance, then recalculate future projections from the actual principal. A $1,000 payment with $700 principal, $250 interest and $50 escrow credits checking $1,000 and debits the loan $700, interest expense $250 and an escrow asset $50. Later escrow disbursements reduce that asset. Compare a one-off or monthly extra amount with the baseline for payoff date and estimated interest saved. Preview never posts. Test $1,200 at 0% over 12 months, a final cent adjustment, early payoff, missed payment and reversal. [CFPB explanation of amortization](https://www.consumerfinance.gov/ask-cfpb/how-does-paying-down-a-mortgage-work-en-1943/)

### Envelopes

Start with an optional plan over selected cash accounts. An envelope answers “What is this money for?” A category answers “What did I spend it on?” Assigning dollars changes the plan only. Keep a separate allocation history with month, envelope, signed cents, source, actor and reversal link. Link spending to posting lines so splits and refunds work. Rebuild projections from these records.

- Begin with $1,000 cash, no card debt, $300 assigned to Groceries and $700 unassigned. A $40 cash grocery purchase leaves $260, $700 unassigned and $960 cash. Moving $20 from Groceries to Travel leaves $240 and $20. The transfer between envelopes has zero effect on income and net worth.
- For a funded $40 card purchase, reduce Groceries by $40 and reserve $40 for the card payment. Cash remains $1,000 until payment. Paying reduces cash and the reserve together. Refunds undo the linked allocation. Keep existing unfunded card debt visible and require explicit funding.
- Enforce **unassigned + available envelopes + reserved card payments = included posted cash** with signed shortfalls visible. Transfers inside the pool are neutral. Outside transfers adjust the pool once. Carry positive balances forward, surface overspending and require an explicit cover or carry choice. Test corrections to closed months and no duplicate reservations on sync.
- Start with one plan per book. Formal restricted funds, donor restrictions and separate fund statements need another design. Do not multiply ledger accounts for every envelope.
