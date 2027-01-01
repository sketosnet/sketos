# Finances · design review

[Roadmap](README.md) · [Worked entries](ledger.md#worked-month) · [Retirement and home equity](assets.md) · [Connection guide](connections.md)

**Review before implementation.** This is a proposal for the household app. Try the examples with a first-time bookkeeper. Ask them to predict the effect of each choice before revealing the accounting. Capture the answers under D1–D7. Keep the words that help and remove explanations that get in the way.

## Register

![Proposed checking register. A card payment is selected. The detail shows why it is a transfer. A separate bank purchase needs review.](register.svg)

Use the Sketos app header, personal accent and density. On a wide screen keep the account list beside the register. Selecting a row opens detail directly under it, so the person can still see the payment and running balance. One tap on another row moves the detail. A compact option may hide the explanations until requested. Never require an accounting mode switch to finish ordinary work.

1. **Choose an account.** Group by Everyday money, Cards & loans, Retirement and Property. Show balances with “owed” on debts. Show zero-balance wallets until hidden. Group order, nicknames and favorites are presentation choices. They cannot change financial meaning. Provide a separate All activity view with one row per entry and both sides of a transfer, no cross-account running balance.
2. **Read recent activity.** The header shows the posted book balance and the last bank observation with its timestamp and type. A difference opens its explanation. Keep pending holds and bank-posted items awaiting review in a distinct area above the register, outside all running balances. Show the count even on a filtered register. “Posted by bank” and “In your books” mean different things.
3. **Pick a row.** Show date, merchant or purpose, category or other account, signed change, running balance and a textual status. Default newest first. Balance means **after this entry** in chronological order. Show cash in/out and, on a card, **More owed / Less owed**. Use “$20 credit” for an overpaid card. Offer two separate amount columns at wide sizes if preferred. Never communicate debt using color alone.
4. **Open details.** Show original description separately from the editable payee, dates, source, splits, matching status per side, memo and history. Put a plain-language effect first, then a disclosure named **Show the journal entry** with account, debit and credit columns and equal totals. A linked account opens the same entry in that register. Returning keeps selection, scroll and filter.
5. **Find an item.** Offer date range, payee text, category, amount and status. A filtered list preserves real running balances, labels gaps and shows a separate sum of matching changes. Alternative sorts hide running balances. Keyset pagination must preserve ordering across pages and invalidate the view after a backdated change.
6. **Use a phone.** Replace the rail with an account picker. Stack payee over date and category, put change over balance on the right and keep status in text. Open a full-height detail page with Back. In a split editor keep the amount left to assign visible. Never force sideways scrolling through debit and credit columns. Respect large type, reduced motion, focus return and Sketos density. Provide visible labels, keyboard navigation, 44 px touch targets and text announcements for balance changes and errors.

### Try checking

The following is the cash register from [January](january.csv). At the start the bank shows $2,671.25 posted through Jan 17. The book has $2,710.00. A $38.75 Green Market purchase needs review. An additional $12.60 café hold is pending and excluded from both posted totals.

| Date | Activity | Other account or category | Change | Balance after |
| --- | --- | --- | ---: | ---: |
| Jan 16 | Card payment | Everyday card | −$200.00 | $2,710.00 |
| Jan 15 | Vinted payout | Vinted wallet | +$60.00 | $2,910.00 |
| Jan 8 | Move to savings | Savings | −$300.00 | $2,850.00 |
| Jan 4 | January rent | Rent | −$1,350.00 | $3,150.00 |
| Jan 3 | Payday | Pay | +$2,100.00 | $4,500.00 |
| Jan 1 | Opening | Starting balance | +$2,400.00 | $2,400.00 |

Select **Card payment**. The detail should say “Checking fell by $200 and you owe $200 less. You already counted the purchases when you used the card.” Its journal debits Everyday card and credits Checking. From the card side, the same entry takes the amount owed from $560.90 to $360.90. Its spending effect is $0. If both feeds arrive separately, the second side offers **Match payment**.

Select **Green Market → Review**. Show the bank description, $38.75 out of Checking, Jan 17, the suggested category and why. Offer **Match existing**, **Categorize**, **Transfer** and **Split**. Default to a suggestion with an explicit **Add to books** button. Keep **Skip for now** easy to find. An existing match attaches the source and leaves all balances alone. A new grocery purchase takes checking to $2,671.25 and increases spending by $38.75. Explain this before confirmation. Do not suppress future same-price purchases. A dismissed duplicate needs a reason and can be reopened.

### Try a split and a refund

Open Everyday card → Corner store, Jan 10. Show “$64.50 more owed” and a $570.90 resulting balance. Open Split. With $49.50 Groceries, display “$15.00 left to assign.” At $15.01 Household, disable save and say “Reduce a line by $0.01.” At $15.00, show **$64.50 assigned**. Debit those expenses and credit the card once. A posted split is inspected read-only until **Correct entry** starts a replacement.

Jan 12 brings a $10 refund. Suggest the original purchase, let the person choose Household and show the remaining amount eligible for a refund. The card balance falls and Household spending becomes $5. Decline an accidental over-refund with a clear route to review a separate credit. A refund received next month reduces that month's expenses without rewriting the earlier statement.

## Set up the household

Start with **Connect with Plaid**, **Add manually** or **Import a file**. Show a short data-use summary before any connection. One book on this server. Admin manages it. Anyone allowed to view Finances sees the whole book, including amounts and memos. State that before enabling a viewer. A viewer sees no setup, posting, sync, export or correction actions. There is no account-by-account permission screen.

**What would you like to track?** Ask for a common object, a nickname, a date and an amount. Show the destination on a simple Balance sheet or Income & spending preview while the person chooses. Offer a small set of editable names. Never ask for account numbers, normal balances or debits on this path.

| Choice | Helpful question | Underlying account | Where it appears |
| --- | --- | --- | --- |
| Checking, savings, cash, wallet | How much was in it? | Asset | What you own |
| Card, mortgage, loan | How much did you owe? | Liability | What you owe |
| Retirement plan or IRA | What was the account worth on that date? | Asset, retirement group | Retirement and net worth |
| House or car | What is your share worth, before debt? | Asset, estimate | Property and net worth |
| Pay or sales | How do you earn money? | Income category | Income for a period |
| Rent, groceries, interest | What do you spend money on? | Expense category | Spending for a period |

**Starting balances** are calculated against opening equity. “This is what you started with. It won’t count as this month’s pay.” Allow a negative cash balance or a card credit through an explicit choice. A zero amount needs no entry. Show a confirmation for date and coverage, including any earlier excluded imports. Keep an unknown value labeled unknown and totals incomplete. Never fill it with zero.

**Organize** separates Accounts from Categories. Start with Pay, Other income, Housing, Groceries, Transport, Household, Clothing and Interest. Allow a new category from the editor with “Income” or “Spending” and an optional group. Allow group rename, reorder and safe move within the same class. Show which reports regroup historically. Keep stable IDs, reject cycles and duplicate sibling names, and disallow class changes after use. A mistaken class opens correction help. Archive unused choices, retaining history, links and report totals. Require zero balance and resolution of pending matches before closing an account. Closing, hiding and disconnecting are separate actions.

## New entry and recovery

| Action | Visible fields and behavior |
| --- | --- |
| Spend or earn | Positive amount, account, date, payee, category and optional note. Default from the selected register. Suggest a previous choice and show its basis. Preview cash or debt change and spending or income. |
| Move money or pay a card | From, To, amount and date. Exclude the same account. Prefer this action when the user picks another owned account. Preview both balances. Add a separate fee line if needed. |
| Pay a loan | Allow a manual split among principal, interest and escrow in v1. Show “Only interest counts as spending here.” Link to the debt. V2 adds schedules. |
| Split | Set the total once. Each row takes a category or supported account and amount. Support fill remainder, remove and undo before saving. Save one entry when all cents are assigned. |
| Correct a mistake | Show the old and proposed effects, impacted statements and reason. Correct a posted entry with linked reversal and replacement. Cancel a draft freely. Never offer silent deletion. |
| Bank or network unavailable | Show last success and outstanding items. Keep local work usable when Plaid is offline. On lost server response, preserve the operation ID, check its result and retry safely. No optimistic final balance. |
| Someone else saved | Preserve unsaved values in memory. Show the changed fields and ask for review before resubmitting. On expiry, lock sensitive views. Do not keep drafts in browser storage. |

## Two reports, one set of books

Use the **same date control** with an explicit difference in meaning. “What you own and owe · Balance sheet” shows **as of** a date. “Income & spending · Profit and loss” shows **from and through** dates. Show both names to teach vocabulary. Keep expert detail available without making it a prerequisite. Display the book time zone and how many items await review.

For the [base month](ledger.md#worked-month) after Green Market, show $5,971.25 owned less $360.90 owed, leaving $5,610.35. Alongside that, show $2,180 earned less $1,549.65 spent, leaving $630.35. Selecting Groceries opens the three underlying lines, including only $49.50 of the split. Selecting a line opens its full entry. Offer a bridge explaining opening value + current surplus + other changes = ending net worth. Show property and retirement changes outside spending with links to valuation history. [The expanded example](assets.md#review-example) reconciles to $210,610.35.

**Why did my bank balance change by a different amount?** Checking rose $271.25 after opening. The surplus was $630.35. Savings rose $300 and card debt fell $59.10. A $300 transfer changes the accounts in which money sits. A card payment affects cash and debt. This explanation should be available from both reports, even when a person dismisses tips. The [SEC guide to financial statements](https://www.sec.gov/about/reports-publications/investorpubsbegfinstmtguide) explains the distinction between balances and periods.

## Match a statement

Show statement end date, previous reconciled balance, ending balance, checked activity, remaining difference and the list of candidate lines. Present debt balances as amounts owed. Let the admin save progress. A difference opens potential missing entries, duplicates, late settlements and fees. Never plug it with a balancing amount. Preview the statement lock and show a receipt at zero. [Exact reconciliation rules](ledger.md#statement-reconciliation)

## Decisions for the owner

These are proposals. Record accept or revise, the new behavior if changed, and the review reference. Approval of a picture alone does not authorize implementation.

| ID | Proposed default | Review exercise |
| --- | --- | --- |
| D1 | Grouped account rail, signed change and running balance, inline details on desktop, separate detail page on phone | Compare checking and the card. Would two amount columns help? |
| D2 | Separate review queue and pending area. Explicit approval before posting. | Match a payment and categorize Green Market. Is it clear why the book and bank differ? |
| D3 | Guided account types, editable category groups and hidden opening equity | Add a card with debt. Can you predict where it appears? |
| D4 | Plain-language effects first, optional journal detail, both report names visible | Explain the split, refund and why the card payment is absent from spending. |
| D5 | Save statement progress, zero difference to finish, corrections visible | Resolve a missing fee and inspect the locked statement. |
| D6 | Retirement and home values beside cash with separate freshness and review of changed values | Distinguish spendable cash, total assets, debt and equity. Decide if the proposed valuation confirmation is convenient. |
| D7 | One household book, USD initially. Admin manages everything. Enabled viewers see the full book read-only. | Check the viewer screen and release boundaries. Record any changes to the proposed defaults. |
