# Retirement, property and future comparisons

[Roadmap](README.md) · [Screens](design.md) · [Ledger](ledger.md) · [Plaid](connections.md)

## V1 · What we own

Give **Net worth** a prominent place beside **Accounts** and **Income & spending**. Show cash, retirement, other investments, property and debt separately. Make the basis visible on every total. A house or a retirement plan contributes value without increasing the amount available for groceries. Treat estimates, observed balances and approved book balances as different facts.

### Review example

Add these **Jan 1** opening lines to [January](january.csv) in a second test scenario. Keep the small base fixture usable on its own. Debit Home $380,000, Workplace 401(k) $46,200 and Roth IRA $12,800. Credit Mortgage $234,000 and Opening equity $205,000. These lines balance. There is no income.

| Section | Value after J13 | What opens when selected |
| --- | ---: | --- |
| Cash and wallets | $5,971.25 | Checking, Savings and Vinted wallet |
| Retirement | $59,000.00 | Workplace 401(k) $46,200 and Roth IRA $12,800 |
| Property | $380,000.00 | Estimated home value, date, source and linked mortgage |
| Total owned | $444,971.25 | Balance sheet assets |
| Total owed | $234,360.90 | Mortgage $234,000 and card $360.90 |
| **Net worth** | **$210,610.35** | $209,980 opening plus $630.35 January surplus |

The home detail reads **“Estimated equity $146,000”** with the subtraction visible. Do not add this $146,000 to assets a second time. On Jan 20 a $385,000 home estimate would raise net worth to $215,610.35 if approved. Jan 17 remains unchanged. P&L remains $630.35. Before J13 and that estimate, expanded net worth is $210,649.10.

## Retirement view

1. Offer **Connect retirement account** through Plaid Investments, or enter a statement value manually. Support several institutions and plans. Suggest retirement from recognized subtypes such as 401(k), 403(b), traditional and Roth IRA. Let the admin confirm ambiguous brokerage, pension or other types. Omit missing holdings gracefully. Do not turn a pension's monthly benefit into an asset value.
2. Show total retirement value and a list by plan with nickname, provider, account type, last supported balance, effective date, last fetch, change since a comparable observation and freshness. Open one account to see positions, cash when identified, source, reported fees and available activity. Keep provider owner labels optional. Show only masked identifiers.
3. Each holding can show name, symbol if present, units, institution price and price date, reported value and cost basis when supplied. Use provider account current value once for a supported account. Holdings explain that value. Never add cash or holdings on top. Show a difference if the breakdown is partial, differently dated or inconsistent. If account total is unavailable, show the breakdown with an incomplete label and offer a manual statement value.
4. Distinguish contributions, employer contributions, withdrawals, rollovers, distributions, fees, trades and unknown activity **only when supported by evidence**. An internal trade or reinvestment stays in the detail. It does not create personal spending. Do not treat all account growth as contributions or gains. Missing activity means “Breakdown unavailable.” Do not estimate cost basis, tax owed, vesting or spendable retirement money.
5. Give **Latest from provider** and **In your books** separate dates and amounts. Show total observed value on the retirement page with explicit missing accounts. The balance sheet uses approved entries. A proposed value shows the exact net worth adjustment before acceptance. Permit one review for a batch with each change visible. A viewer can inspect differences. Only the admin accepts them.

### Valuation policy for review

Treat each plan as one asset account denominated in the book currency. Store dated observations separately from postings. This first release uses a household net worth model. It does not produce brokerage tax records or calculate investment returns.

- **Start** with an approved statement value against opening equity. Agree on an as-of date. Exclude earlier activity from posting. Historical holding detail can still be displayed.
- **Move money** from checking to an IRA with one transfer. A rollover between tracked plans also nets to zero. A confirmed payroll contribution can be part of a split paycheck. Count an employer contribution only once with evidence and a confirmed counterpart. Avoid inventing a gross paycheck from a net deposit.
- **Review the difference** after confirmed transfers through the observation date. Proposed adjustment = observed total − carrying value through that date before this mark. A positive change debits the asset and credits valuation equity. Reverse signs for a loss. Zero records a confirmed observation only. Label the amount “Other value change” until explained. Include it in the equity bridge, outside everyday P&L. Block acceptance for known unresolved movements. If activity coverage is partial, show the limitation and require explicit acknowledgment, or let the admin defer.
- **Revisit history** if a contribution arrives late, a source corrects a value, or a user backdates a transaction. Identify all affected later marks, recompute chronologically with a preview and version check, then reverse and replace affected adjustments on approval. Gate any closed-period impact under [statement rules](ledger.md#statement-reconciliation). Never silently rewrite earlier reports.
- **Keep history honest.** Latest accepted mark on or before the requested date plus subsequent posted changes gives the carrying value. Never use a future observation to fill a gap. Preserve observations on disconnect with permission and label their age. Show unknown values as incomplete coverage and a known subtotal. Use a dated comparison only over the same included accounts. No return percentage without a separate return methodology.

### Retirement checks

Run these independently against the expanded example.

| Scenario | Required result |
| --- | --- |
| 401(k) contains $44,200 of fund shares and $2,000 cash | Plan remains $46,200. Retirement remains $59,000. No double count. |
| Move $500 from checking to Roth IRA and observe $13,450 | IRA carrying value becomes $13,300 before a $150 valuation. Retirement becomes $59,650 on approval. Net worth rises only $150. P&L unchanged. |
| $150 adjustment observed twice or an older feed arrives late | Exactly one approved change. Flag an older revision for explicit review. |
| Roll $5,000 between tracked retirement plans | No change to combined value, income or spending. Match both sides even on different settlement dates. |
| Plan total available but no positions, missing basis or stale quote | Keep the available total with date and warning. No invented allocation or gain. |
| Previously included plan stops syncing | Preserve its dated carrying value with a stale label. Missing data cannot turn the account into a loss. |

## Property and other assets

Add an asset by nickname, kind, valuation date, value and source such as owner estimate, appraisal or statement. Address and supporting note are optional. Start with manual values, history and reminders. Never send a home address to a third party by default. Distinguish acquisition cost if known from today's estimate. The amount entered represents the household's share. Show that basis clearly when there is a co-owner.

Link one or more separately recorded liabilities. Show gross value less the outstanding principal included for that property. Require explicit allocation for a shared debt and prevent allocating more than the outstanding balance. Negative equity is valid. A mortgage balance can be manually maintained or sourced with consent where available. Mortgage payments may reduce debt without changing the house estimate. A sale or payoff requires a transaction. Hiding, removing a link or marking an estimate stale cannot delete value. Test a second lien, underwater property, changed estimate, missing balance and no estimate yet.

## V2 financing and leases

Build **Payments & commitments** once the v1 register, reports and valuations are reliable. Start with a phone installment plan, then vehicle loans and leases, then mortgage and home leases. A commitment tracks terms and future obligations. An owned asset, liability, service contract and lease are different records. Link them where justified. Do not assume a leased item is owned or turn all future rent into present household debt.

| Step | What to build | Review case |
| --- | --- | --- |
| V2.1 · Inventory | Item, lender or lessor, start and end, ownership, due dates, cadence, upfront payment, outstanding amount, fees, linked accounts and source. Break bundled bills into device, service, insurance and credits. | A $75 phone bill contains $25 device principal and $50 service. Only $50 is current service expense if the device purchase was recorded earlier. |
| V2.2 · Schedule | [Fixed-rate amortization](README.md#v2-loan-schedules-and-amortization), zero-rate installment schedules and lease due dates. Compare expected with actual. Support overrides, missed and extra payments, payoff quote with expiry and last-payment rounding. | Principal and interest reconcile to the lender. Separate taxes, escrow, maintenance, annual fees, incentives and balloon payments. Show unexplained variance. |
| V2.3 · Choices | Compare cash purchase, finance to term, early buyout, lease and return, lease then purchase. Show due now, monthly obligation, total paid, amount still owed, ownership at the horizon and assumptions. | Include return fees, mileage, lost credits, refundable deposits, trade-in, buyout, taxes and early termination. Label missing inputs and prevent a definitive saving where terms are incomplete. |

Use a common date range, usage and end state. Show total **nominal payments** separately from **estimated net cost**. For each option, sum cash outflows through that horizon less refunds and credits, add the remaining payoff if still owed and subtract any retained asset value. Never include both a payoff and future payments it replaces, or both a sale credit and the value of the disposed item. Present alternative cost minus cash cost, including negative savings. For decisions today show only future amounts. Show historical paid-to-date separately. Make any discounted analysis optional with an explicit rate. No recommendation based solely on monthly payment.

**Acceptance examples**

- A $600 phone versus 24 × $25 with equal service terms and no fees saves $0 in nominal dollars. Add a $35 finance fee and the cash advantage is $35. If $5 monthly credits apply only for the full installment term, that plan costs $515 with the fee and beats $600 by $85. Recheck the credits on early payoff.
- A lease with $2,000 upfront excluding the first payment, 36 × $300 and a $400 return fee costs $13,200 to return. Compare buying for $25,000 and retaining a $13,000 vehicle after 36 months. Estimated net cost is $12,000 before other differences. Show the $1,200 estimate and the residual assumption. [CFPB lease considerations](https://www.consumerfinance.gov/ask-cfpb/what-should-i-know-about-leasing-versus-buying-a-car-en-815/)
- Editing a scenario never changes the loan balance, register or reports. Accepting a real payment reuses a matched posting. Track the scheduled versus actual split and future estimate.

## V3 business details

Keep the business's existing accounting system authoritative. Add an optional **Business** area inside Finances with read-only statement imports first, then source-specific read-only connectors. The personal ledger continues to work alone. No upstream edits or general ledger mirroring. Decide the first source and access method only at v3 design review.

1. Map a business by source, entity ID, currency, period, accounting basis, ownership share and reporting date. Import a dated balance sheet, P&L and available line detail with external IDs, revision and provenance. Store them in a separate reporting dataset. Show coverage, last successful import and “Open in source” only where authorized. Handle revised periods by superseding snapshots. Never treat absence from a partial import as a zero.
2. Default **Household** excludes business accounts. **Business** drills from entity → report → account → source transaction. **Side by side** aligns periods and shows household and business columns without a combined spending total. The admin sees all. Clarify that viewers see imported details under the same household policy before enabling this source.
3. Optionally recognize one reviewed, dated personal ownership value using an explicit method. Show its provenance and uncertainty. Book equity times ownership can be offered as a labeled proxy, never assumed market value. Never add underlying business cash, assets, debt or revenue again. Exclude already connected business-only bank accounts from personal feeds. Resolve any historical overlap before enabling a valuation.
4. Match real cross-boundary events such as pay, contributions, distributions, reimbursements or owner loans to existing personal entries with explicit classification. Keep links to the company side. Avoid classifying every transfer as wages. Never create personal postings merely because an imported report contains a line.

Test a business with $100,000 net assets and a reviewed 40% book-value proxy. The personal balance sheet includes $40,000 once, business detail shows $100,000 and the business's sales never inflate personal P&L. Re-import twice, revise the period, match a previously recorded owner payment, remove the connection and verify personal history. Formal consolidation, tax treatment and intercompany eliminations require a separate design.
