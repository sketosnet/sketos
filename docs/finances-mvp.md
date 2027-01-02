# Sketos Finances preview

Finances is an optional Sketos app for one household and one currency (USD). The administrator runs the book. It starts disabled and private to the administrator. This is a development preview for synthetic records. It implements the first working version of the [design in #46](https://github.com/sketosnet/sketos/pull/46). The full release checklist still applies before using real data.

## Try a disposable household

Run from this checkout on macOS or Debian.

```sh
cargo build --locked --bin hearth-server
python3 scripts/demo-finances.py
```

The script starts a new server on loopback, prints its URL and the path to a private login file, and disables Plaid configuration for that process. It uses only the public server APIs. Stop with Ctrl+C to discard the demo book. To work with a separate, persistent development household, use [the normal dev server](../README.md#develop-locally), claim it, then enable **Finances** under **Applications**. Visit `/apps/finances`.

1. In **Checking**, open **Card payment**. Follow the link to **Everyday card**. The $200 payment reduced both checking and the amount owed. **All transactions** shows one payment.
2. In **Classify**, click **Groceries** under the $38.75 Green Market transaction. In **Income & spending**, choose **All time**. The sample has $2,180 income, $1,549.65 spending and $630.35 left. Open Groceries to see which lines contributed.
3. In **Net worth**, click **Latest entry**. Expect $210,610.35 of net worth including $146,000 of home equity and $59,000 in retirement. Changes in market value appear separately from income.
4. Add a Venmo wallet with a zero starting balance. Record a $25 transfer from checking. The wallet register gains $25, checking falls $25 and neither report total changes.

## Keep the books

- Create one account for each balance you track. Open with the amount just before the first activity on the starting date. Enter debts as positive amounts owed. Give a stored wallet such as Apple Cash or Vinted a register. A card used through Apple Pay uses the underlying card register.
- Open **Accounts** and use the add row under Accounts, Income categories or Spending categories. Press Enter to save and prepare the next row, or Escape to cancel. A new account starts at zero today unless you expand the starting balance and date. Use **Edit** on a row to rename, regroup, reorder, link a debt or archive. An account holds a balance. A category explains income or spending. Archiving keeps past transactions. Disabling or removing the app preserves the book. Disconnect banks separately before removal.
- For a card charge, record spending on that card. To pay the bill, transfer from checking to the card. Use **Split a loan payment** to separate principal, interest and escrow. To correct a posting, reverse with a reason, then enter the replacement. Use **Record refund** to reduce spending on a purchase.
- Under **Connections & data**, import UTF-8 bank CSVs with a header, date (YYYY-MM-DD), description and one signed dollar amount. Select the columns and sign direction and check the preview. Limit each file to 2 MiB and 2,000 rows. Identical rows use their occurrence count within a file. Overlapping files with indistinguishable purchases require a manual count check.
- In **Classify**, click a category or transfer account to post immediately. **Undo** reverses the latest one-click posting and returns it to Classify. Use **Split or edit** for details and **Exclude** for a duplicate. Compare dates and names before accepting **Match existing**. Both sides of a transfer can match the same entry. When a matching transfer within seven days is offered, its other account is omitted from the new transfer shortcuts. For a genuinely separate payment, use **Split or edit**. Pending items and unreviewed imports stay out of posted balances. A changed source leaves the original journal intact for review.
- In the account register, choose **Reconcile** and select cleared entries through the statement date. Include the opening entry the first time. A zero difference and resolved review items let you close the period. Reopen the latest statement with a reason if necessary.
- Create a mortgage and link it from the home account. Update the home's value from a dated estimate. For investments, record contributions and withdrawals before confirming the new total. Only the difference posts to value changes. Confirmations with no change retain the date and source. The provider's holdings and activity are reference information. They do not add another asset or automatically post a trade.

## Optional Plaid setup

Manual entry, CSV, reports and recovery work offline. The provider adapter uses [Plaid Hosted Link](https://plaid.com/docs/link/hosted-link/), [Transactions Sync](https://plaid.com/docs/api/products/transactions/#transactionssync) and [Investments](https://plaid.com/docs/api/products/investments/). The test suite uses simulated responses. No external Sandbox or production session has been verified in this preview.

1. Use an isolated development household and Sandbox data. Install `/usr/bin/curl` with system CA certificates. Keep a small JSON file outside the repository, shared folders, exports and the web root. Give the server user sole read access (mode 0600).

   ```json
   {"environment":"sandbox","client_id":"YOUR_SANDBOX_CLIENT_ID","secret":"YOUR_SANDBOX_SECRET"}
   ```

2. Set the server process environment variable `SKETOS_PLAID_CONFIG` to the absolute path of that file. Restart the dev server. A missing, unreadable, symlinked or group-readable configuration leaves the app in manual mode. There is no public webhook listener.
3. Create the registers you want. Choose **Connections & data → Connect institution**. Give the connection a nickname and choose bank/card transactions or retirement/investments. Complete the separate Plaid tab with test credentials. Return to the same admin session and use **I finished connecting** within 30 minutes. Complete one connection before beginning another.
4. Map each desired account to a compatible open USD register. Choose **Sync now**. Repeat when later history is ready. Additional mappings restart history discovery for that connection. Per-connection transaction IDs prevent replay. History begins at each register's starting date. **Reconnect** renews authorization. **Disconnect** calls Plaid for the entire connection and keeps posted records.
5. Sync is manual. Investment availability varies. A connection shows holdings and up to 100 activity records across its accounts over the previous 90 days when available. Missing amounts display as unavailable. Check the provider balance and dates before accepting a value.

The server also recognizes the production environment. Keep that off during development. Use separate households for separate environments. A missing or changed mapped account stops the sync. If reconnecting fails, verify the account at the provider before disconnecting and creating a new connection. After a fresh connection or a restore, match overlapping history to the existing journal. Provider identifiers may have changed. If a host or token is lost, check for outstanding access directly at the provider.

## Access and recovery

The private listener accepts a short-lived Finances scope from an active Sketos session. The public route, generic records and other apps' scopes cannot open the book. To allow viewers, select a Space under Finances settings. Every member can see the entire household including notes, balances and imports. Only the administrator can post, manage connections, import or request recovery files. Read access allows someone to copy visible information.

**Make a separate backup in Finances.** Core and household backups exclude this book. Use **Connections & data → Back up**, save the encrypted file on separate media and keep the recovery passphrase separately. Use **Check backup** and rehearse **Restore to empty book** in a new admin-only household. Verify the statements, journal and totals before enabling viewers or reconnecting. A recovery file includes the book and review history, excluding provider credentials, live balances and positions. CSV and JSON exports are readable and cannot restore the book.

The server stores a versioned snapshot under `<core>/finances` outside shared app storage. SQLite holds authenticated ciphertext encrypted through Orion. A private local server key lives beside the database. Anyone with both files can read it. Use host disk encryption and protect the whole server and its backups. A missing database, key, or previously initialized directory fails closed. Avoid copying the active database or moving its key. The portable recovery format uses a random salt, Orion's Argon2id profile and authenticated encryption.

## Implementation and tests

The Rust [journal](../src/workspace/finances.rs) owns integer cents, balanced posting, replay checks, statement locks and corrections. The [HTTP handler](../src/bin/server/finances_api.rs) checks access before processing and again before publication. One Finances writer works on a private copy. Bank calls occur outside the shared service lock. The [store](../src/workspace/finances/store.rs) publishes one snapshot or discards all changes on failure. The [UI](../web/finances.js) computes each register and dated report from those signed lines. The book is bounded to 12 MiB including connection data, 1,000 accounts, 50,000 entries and 50,000 source rows, whichever comes first.

```sh
cargo test --locked
cargo build --locked --bin hearth-server
python3 scripts/test-finances.py -v
python3 scripts/test-browser-sessions.py -k restart
node --check web/finances.js
```

Before live use, exercise Plaid Sandbox end to end, validate target-host key protection and recovery on Debian, and check provider consent, failure handling and retention. Future work includes scheduled sync, focused marketplace imports, envelope budgeting, amortization and lease comparisons, and a read-only business view. The current app has no money movement, payroll, tax calculations, trading, automatic valuations or cross-currency bookkeeping.
