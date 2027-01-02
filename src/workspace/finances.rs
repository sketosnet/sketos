//! Finances has one household journal. Money is integer USD cents, debit positive.
//! Only the journal writer creates entries. Feed rows and valuations are proposals.
use crate::core;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

mod plaid;
mod store;
pub use store::Store;

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Check the account, date and amounts.";
const STALE: &str = "This book changed. Refresh and review your changes before saving.";
const CLOSED: &str = "That period is closed. Use a later adjustment or reopen the statement.";
const LIMIT: i64 = 100_000_000_000_000;
const SAFE: i64 = 9_007_199_254_740_991;

fn id() -> String {
    Uuid::new_v4().to_string()
}
fn text(v: &Value, key: &str) -> Result<String> {
    let val = v[key].as_str().unwrap_or("").trim();
    if val.is_empty() || val.len() > 200 || val.chars().any(char::is_control) {
        return Err("Enter a short, nonempty label.");
    }
    Ok(val.to_owned())
}
fn date(d: &str) -> Result<String> {
    if d.len() != 10 || !d.is_ascii() || &d[4..5] != "-" || &d[7..8] != "-" {
        return Err(INVALID);
    }
    let y: i32 = d[..4].parse().map_err(|_| INVALID)?;
    let m: u8 = d[5..7].parse().map_err(|_| INVALID)?;
    let day: u8 = d[8..].parse().map_err(|_| INVALID)?;
    let valid = time::Date::from_calendar_date(y, m.try_into().map_err(|_| INVALID)?, day)
        .map_err(|_| INVALID)?;
    if !(1000..=9999).contains(&y) || valid.to_string() != d {
        return Err(INVALID);
    }
    Ok(d.to_owned())
}
fn money(value: &Value) -> Result<i64> {
    value
        .as_i64()
        .filter(|n| (-LIMIT..=LIMIT).contains(n))
        .ok_or("Enter an amount in whole cents within the supported range.")
}
fn class(kind: &str) -> Result<&'static str> {
    match kind {
        "checking" | "savings" | "cash" | "wallet" | "retirement" | "investment" | "home"
        | "vehicle" | "asset" => Ok("asset"),
        "card" | "loan" | "mortgage" => Ok("liability"),
        "income" => Ok("income"),
        "expense" => Ok("expense"),
        "equity" => Ok("equity"),
        _ => Err(INVALID),
    }
}
fn valued(kind: &str) -> bool {
    matches!(
        kind,
        "retirement" | "investment" | "home" | "vehicle" | "asset"
    )
}

#[derive(Serialize, Deserialize, Clone)]
struct Account {
    id: String,
    name: String,
    kind: String,
    group: String,
    opened: String,
    debt: String,
    archived: bool,
}
impl Account {
    fn sign(&self) -> i64 {
        if matches!(class(&self.kind), Ok("liability" | "equity" | "income")) {
            -1
        } else {
            1
        }
    }
    fn register(&self) -> bool {
        matches!(class(&self.kind), Ok("asset" | "liability"))
    }
}
#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    id: String,
    date: String,
    name: String,
    note: String,
    kind: String,
    actor: String,
    at: u64,
    lines: Vec<(String, i64)>,
    related: String,
}
impl Entry {
    fn amount(&self, account: &str) -> i64 {
        self.lines
            .iter()
            .filter(|(a, _)| a == account)
            .map(|(_, n)| n)
            .sum()
    }
}
#[derive(Serialize, Deserialize)]
struct Statement {
    id: String,
    account: String,
    date: String,
    ending: i64,
    entries: Vec<String>,
    closed: bool,
    reason: String,
}
#[derive(Serialize, Deserialize, Clone)]
struct Feed {
    id: String,
    account: String,
    date: String,
    name: String,
    amount: i64,
    status: String,
    entry: String,
    source: String,
    reason: String,
}
#[derive(Serialize, Deserialize)]
struct Audit {
    at: u64,
    actor: String,
    action: String,
    request: String,
    digest: String,
}
#[derive(Serialize, Deserialize)]
struct Valuation {
    account: String,
    date: String,
    source: String,
    note: String,
    amount: i64,
    actor: String,
    entry: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Book {
    schema: u32,
    version: u64,
    accounts: Vec<Account>,
    entries: Vec<Entry>,
    statements: Vec<Statement>,
    #[serde(default)]
    values: Vec<Valuation>,
    feed: BTreeMap<String, Feed>,
    audit: Vec<Audit>,
}
/// Secrets never form part of the book response, journal export or recovery file.
#[derive(Serialize, Deserialize)]
pub struct Ledger {
    book: Book,
    bank: plaid::Vault,
}
impl Default for Ledger {
    fn default() -> Self {
        let accounts = [
            ("opening", "Starting balance", "equity"),
            ("valuation", "Value changes", "equity"),
            ("pay", "Pay", "income"),
            ("sales", "Sales", "income"),
            ("other", "Other income", "income"),
            ("rent", "Rent", "expense"),
            ("groceries", "Groceries", "expense"),
            ("transport", "Transport", "expense"),
            ("household", "Household", "expense"),
            ("clothing", "Clothing", "expense"),
            ("interest", "Interest", "expense"),
            ("dining", "Dining", "expense"),
            ("fees", "Fees", "expense"),
            ("utilities", "Utilities", "expense"),
        ]
        .into_iter()
        .map(|(k, n, t)| Account {
            id: k.into(),
            name: n.into(),
            kind: t.into(),
            group: String::new(),
            opened: String::new(),
            debt: String::new(),
            archived: false,
        })
        .collect();
        Self {
            book: Book {
                schema: 1,
                version: 0,
                accounts,
                entries: vec![],
                statements: vec![],
                values: vec![],
                feed: BTreeMap::new(),
                audit: vec![],
            },
            bank: plaid::Vault::default(),
        }
    }
}
impl Book {
    fn account(&self, k: &str) -> Result<&Account> {
        self.accounts
            .iter()
            .find(|a| a.id == k)
            .ok_or("Choose an existing account.")
    }
    fn balance(&self, k: &str) -> i64 {
        self.entries.iter().map(|e| e.amount(k)).sum()
    }
    fn entry(&self, k: &str) -> Result<&Entry> {
        self.entries
            .iter()
            .find(|a| a.id == k)
            .ok_or("Choose an existing entry.")
    }
    fn reversed(&self, k: &str) -> bool {
        self.entries
            .iter()
            .any(|e| e.kind == "reverse" && e.related == k)
    }
    fn validate(&self) -> Result<()> {
        let mut gross = 0i64;
        let mut keys = BTreeSet::new();
        if self.schema != 1
            || self.accounts.len() > 1000
            || self.entries.len() > 50000
            || self.feed.len() > 50000
        {
            return Err("Unsupported or full book.");
        }
        for a in &self.accounts {
            class(&a.kind)?;
            if !keys.insert(&a.id) || a.name.is_empty() {
                return Err(INVALID);
            }
            if !a.opened.is_empty() {
                date(&a.opened)?;
            }
        }
        if self.account("opening")?.kind != "equity"
            || self.account("valuation")?.kind != "equity"
            || self.version == u64::MAX
        {
            return Err(INVALID);
        }
        for a in &self.accounts {
            if !a.debt.is_empty()
                && (!valued(&a.kind) || class(&self.account(&a.debt)?.kind)? != "liability")
            {
                return Err(INVALID);
            }
            if a.register() && a.opened.is_empty() {
                return Err(INVALID);
            }
        }
        let mut seen = BTreeSet::new();
        for e in &self.entries {
            date(&e.date)?;
            if Uuid::parse_str(&e.id).is_err()
                || !seen.insert(&e.id)
                || !(2..=64).contains(&e.lines.len())
            {
                return Err(INVALID);
            }
            let mut sum = 0;
            let mut targets = BTreeSet::new();
            for (a, n) in &e.lines {
                if !keys.contains(a)
                    || !targets.insert(a)
                    || *n == 0
                    || !(-LIMIT..=LIMIT).contains(n)
                {
                    return Err(INVALID);
                }
                gross += n.abs();
                if gross > SAFE {
                    return Err("Book activity exceeds the safe amount limit.");
                }
                sum += n;
            }
            if sum != 0 {
                return Err("Debits and credits must balance.");
            }
        }
        for s in &self.statements {
            date(&s.date)?;
            if !(-LIMIT..=LIMIT).contains(&s.ending)
                || !keys.contains(&s.account)
                || s.entries.iter().any(|e| !seen.contains(e))
            {
                return Err(INVALID);
            }
        }
        for v in &self.values {
            date(&v.date)?;
            if !keys.contains(&v.account)
                || !(0..=LIMIT).contains(&v.amount)
                || v.entry.as_ref().is_some_and(|id| !seen.contains(id))
            {
                return Err(INVALID);
            }
        }
        for (k, f) in &self.feed {
            date(&f.date)?;
            if k != &f.id
                || !(-LIMIT..=LIMIT).contains(&f.amount)
                || !keys.contains(&f.account)
                || (!f.entry.is_empty() && !seen.contains(&f.entry))
            {
                return Err(INVALID);
            }
        }
        Ok(())
    }
    fn post(&mut self, mut e: Entry, user: &str) -> Result<String> {
        date(&e.date)?;
        for (k, _) in &e.lines {
            let a = self.account(k)?;
            if a.archived || a.opened > e.date {
                return Err("Use an active account and a date on or after its opening.");
            }
            if self
                .statements
                .iter()
                .any(|s| s.closed && s.account == *k && s.date >= e.date)
            {
                return Err(CLOSED);
            }
            if valued(&a.kind)
                && self
                    .values
                    .iter()
                    .any(|old| old.account == *k && old.date > e.date)
            {
                return Err("A later valuation exists. Use a current adjustment.");
            }
        }
        e.at = core::now();
        e.actor = user.into();
        let key = e.id.clone();
        self.entries.push(e);
        Ok(key)
    }
    fn account_change(&mut self, p: &Value, new: bool, user: &str) -> Result<String> {
        let name = text(p, "name")?;
        let key = if new { id() } else { text(p, "account")? };
        let kind = if new {
            text(p, "kind")?
        } else {
            self.account(&key)?.kind.clone()
        };
        if class(&kind)? == "equity" {
            return Err(INVALID);
        }
        if self
            .accounts
            .iter()
            .any(|a| a.id != key && a.name.to_lowercase() == name.to_lowercase())
        {
            return Err("Choose a unique account or category name.");
        }
        let group = p["group"].as_str().unwrap_or("").trim();
        if group.len() > 60 || group.chars().any(char::is_control) {
            return Err(INVALID);
        }
        let debt = p["debt"].as_str().unwrap_or("");
        if !debt.is_empty()
            && (!valued(&kind)
                || class(&self.account(debt)?.kind)? != "liability"
                || self.accounts.iter().any(|a| a.id != key && a.debt == debt))
        {
            return Err("Choose a loan that is not already assigned to an asset.");
        }
        let mut a = if new {
            Account {
                id: key.clone(),
                name: name.clone(),
                kind,
                group: String::new(),
                opened: String::new(),
                debt: String::new(),
                archived: false,
            }
        } else {
            self.account(&key)?.clone()
        };
        a.name = name;
        a.group = group.into();
        a.debt = debt.into();
        if !new {
            a.archived = p["archived"].as_bool().unwrap_or(a.archived);
            if a.archived
                && a.register()
                && (self.balance(&key) != 0
                    || self.feed.values().any(|f| {
                        f.account == key
                            && matches!(f.status.as_str(), "review" | "pending" | "changed")
                    }))
            {
                return Err("Clear the balance and review outstanding items before closing.");
            }
            let index = self
                .accounts
                .iter()
                .position(|v| v.id == key)
                .ok_or(INVALID)?;
            self.accounts.remove(index);
            let to = p["position"]
                .as_u64()
                .map(|i| i as usize)
                .unwrap_or(index)
                .min(self.accounts.len());
            self.accounts.insert(to, a);
        } else {
            let opening = if a.register() {
                a.opened = date(&text(p, "date")?)?;
                money(&p["amount"])? * a.sign()
            } else {
                0
            };
            self.accounts.push(a);
            if opening != 0 {
                self.post(
                    Entry::from(
                        p,
                        "opening",
                        "Starting balance",
                        vec![(key.clone(), opening), ("opening".into(), -opening)],
                    )?,
                    user,
                )?;
            }
        }
        Ok(key)
    }
    fn transaction(&mut self, p: &Value, user: &str) -> Result<String> {
        let key = text(p, "account")?;
        let acct = self.account(&key)?;
        if !acct.register() {
            return Err(INVALID);
        }
        let kind = text(p, "kind")?;
        let amount = money(&p["amount"])?;
        if amount <= 0 {
            return Err("Enter a positive amount.");
        }
        let name = text(p, "name")?;
        let mut related = String::new();
        let lines = match kind.as_str() {
            "transfer" => {
                let other = text(p, "other")?;
                if other == key || !self.account(&other)?.register() {
                    return Err("Choose two different accounts.");
                }
                vec![(key, -amount), (other, amount)]
            }
            "income" | "expense" | "refund" | "payment" => {
                let out = matches!(kind.as_str(), "expense" | "payment");
                let mut lines = vec![(key.clone(), if out { -amount } else { amount })];
                for part in p["split"].as_array().ok_or(INVALID)? {
                    let other = text(part, "account")?;
                    let dest = self.account(&other)?;
                    let n = money(&part["amount"])?;
                    let valid = match kind.as_str() {
                        "income" => dest.kind == "income",
                        "payment" => {
                            dest.kind == "expense"
                                || matches!(
                                    dest.kind.as_str(),
                                    "checking"
                                        | "savings"
                                        | "wallet"
                                        | "cash"
                                        | "asset"
                                        | "loan"
                                        | "mortgage"
                                        | "card"
                                )
                        }
                        _ => dest.kind == "expense",
                    };
                    if !valid || n <= 0 || key == other {
                        return Err(
                            "Choose a suitable category and positive amount for each line.",
                        );
                    }
                    lines.push((other, if out { n } else { -n }));
                }
                if lines.len() > 64 || lines.iter().map(|(_, n)| n).sum::<i64>() != 0 {
                    return Err("Assign the full amount before posting.");
                }
                if kind == "payment"
                    && !lines[1..].iter().any(|(id, _)| {
                        self.account(id)
                            .is_ok_and(|a| class(&a.kind) == Ok("liability"))
                    })
                {
                    return Err(
                        "Choose a debt account for the principal or record spending instead.",
                    );
                }
                if kind == "refund" && !p["related"].as_str().unwrap_or("").is_empty() {
                    related = text(p, "related")?;
                    let original = self.entry(&related)?;
                    if original.kind != "expense"
                        || self.reversed(&related)
                        || original.date > text(p, "date")?
                    {
                        return Err(INVALID);
                    }
                    for (k, n) in &lines[1..] {
                        let taken: i64 = self
                            .entries
                            .iter()
                            .filter(|e| {
                                e.kind == "refund" && e.related == related && !self.reversed(&e.id)
                            })
                            .map(|e| -e.amount(k))
                            .sum();
                        if taken - n > original.amount(k) {
                            return Err(
                                "The refund exceeds the remaining purchase in that category.",
                            );
                        }
                    }
                }
                lines
            }
            _ => return Err(INVALID),
        };
        let mut e = Entry::from(p, &kind, &name, lines)?;
        e.related = related;
        self.post(e, user)
    }
    fn reverse(&mut self, p: &Value, user: &str) -> Result<()> {
        let target = text(p, "entry")?;
        let old = self.entry(&target)?;
        if old.kind == "reverse"
            || self.reversed(&target)
            || self
                .entries
                .iter()
                .any(|e| e.kind == "refund" && e.related == target && !self.reversed(&e.id))
        {
            return Err("This entry is already reversed or still has a linked refund.");
        }
        let mut e = Entry::from(
            p,
            "reverse",
            &format!("Reverse · {}", old.name),
            old.lines.iter().map(|(k, n)| (k.clone(), -n)).collect(),
        )?;
        if e.date < old.date {
            return Err(INVALID);
        }
        e.note = text(p, "reason")?;
        e.related = target.clone();
        self.post(e, user)?;
        for f in self.feed.values_mut().filter(|f| f.entry == target) {
            f.entry.clear();
            f.status = "review".into();
        }
        Ok(())
    }
    fn statement(&mut self, p: &Value) -> Result<()> {
        let key = text(p, "account")?;
        let a = self.account(&key)?;
        if !a.register() {
            return Err(INVALID);
        }
        let date = date(&text(p, "date")?)?;
        if date < a.opened
            || self
                .statements
                .iter()
                .any(|s| s.account == key && s.closed && s.date >= date)
        {
            return Err(CLOSED);
        }
        let ending = money(&p["ending"])?;
        let ids: Vec<String> = serde_json::from_value(p["entries"].clone()).map_err(|_| INVALID)?;
        let previous: Vec<_> = self
            .statements
            .iter()
            .filter(|s| s.closed && s.account == key)
            .collect();
        let mut checked: BTreeSet<_> = previous.iter().flat_map(|s| s.entries.iter()).collect();
        let mut total = previous.last().map_or(0, |s| s.ending);
        let index: BTreeMap<_, _> = self.entries.iter().map(|e| (&e.id, e)).collect();
        for k in &ids {
            let entry = index.get(k).ok_or(INVALID)?;
            if !checked.insert(k) || entry.date > date || entry.amount(&key) == 0 {
                return Err(INVALID);
            }
            total += entry.amount(&key) * a.sign();
        }
        if total != ending {
            return Err("The remaining difference must be zero.");
        }
        if self.feed.values().any(|f| {
            f.account == key && f.date <= date && matches!(f.status.as_str(), "review" | "changed")
        }) {
            return Err("Review bank activity through the statement date first.");
        }
        self.statements.push(Statement {
            id: id(),
            account: key,
            date,
            ending,
            entries: ids,
            closed: true,
            reason: String::new(),
        });
        Ok(())
    }
}

impl Entry {
    fn from(p: &Value, kind: &str, name: &str, lines: Vec<(String, i64)>) -> Result<Self> {
        let note = p["note"].as_str().unwrap_or("").trim();
        if note.len() > 500 {
            return Err("Shorten your note.");
        }
        Ok(Self {
            id: id(),
            date: date(&text(p, "date")?)?,
            name: name.into(),
            note: note.into(),
            lines,
            kind: kind.into(),
            actor: String::new(),
            at: 0,
            related: String::new(),
        })
    }
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
impl Ledger {
    fn resolve(&mut self, p: &Value, user: &str) -> Result<()> {
        let k = text(p, "source")?;
        let f = self.book.feed.get(&k).ok_or(INVALID)?.clone();
        let decision = text(p, "decision")?;
        let mut state = f.clone();
        if decision == "reopen" && f.status == "excluded" {
            state.status = "review".into();
        } else if f.status == "changed" {
            if decision != "acknowledge" {
                return Err("Review the correction in the register before acknowledging it.");
            }
            state.reason = text(p, "reason")?;
            state.status = "acknowledged".into();
        } else if f.status != "review" {
            return Err(STALE);
        } else if decision == "exclude" {
            state.reason = text(p, "reason")?;
            state.status = "excluded".into();
        } else {
            let linked = match decision.as_str() {
                "match" => text(p, "entry")?,
                "post" => self.book.transaction(&p["transaction"], user)?,
                _ => return Err(INVALID),
            };
            let e = self.book.entry(&linked)?;
            if e.amount(&f.account) != f.amount
                || self.book.reversed(&linked)
                || matches!(e.kind.as_str(), "opening" | "reverse" | "valuation")
                || self
                    .book
                    .feed
                    .values()
                    .any(|other| other.entry == linked && other.account == f.account)
            {
                return Err(
                    "Select an unmatched entry with the same account, amount and direction.",
                );
            }
            state.entry = linked;
            state.status = "matched".into();
        }
        self.book.feed.insert(k, state);
        Ok(())
    }
    fn import(&mut self, p: &Value) -> Result<Value> {
        let key = text(p, "account")?;
        let a = self.book.account(&key)?.clone();
        if !a.register() || a.archived || valued(&a.kind) {
            return Err(INVALID);
        }
        let rows = p["rows"].as_array().ok_or(INVALID)?;
        if rows.is_empty() || rows.len() > 2000 {
            return Err("Choose a file with 1 to 2,000 rows.");
        }
        let mut counts = BTreeMap::new();
        let mut added = 0;
        for row in rows {
            let date = date(&text(row, "date")?)?;
            let name = text(row, "name")?;
            let amount = money(&row["amount"])?;
            if date < a.opened || amount == 0 {
                return Err("Check the opening date and remove zero amounts.");
            }
            let fingerprint =
                hash(&serde_json::to_vec(&(&key, &date, &name, amount)).map_err(|_| INVALID)?);
            let ordinal = counts.entry(fingerprint.clone()).or_insert(0);
            *ordinal += 1;
            let id = format!("csv-{fingerprint}-{ordinal}");
            if !self.book.feed.contains_key(&id) {
                self.book.feed.insert(
                    id.clone(),
                    Feed {
                        id,
                        account: key.clone(),
                        date,
                        name,
                        amount,
                        status: "review".into(),
                        entry: String::new(),
                        source: "CSV".into(),
                        reason: String::new(),
                    },
                );
                added += 1;
            }
        }
        Ok(json!({"added":added,"skipped":rows.len()-added}))
    }
    pub fn view(&self, admin: bool) -> Value {
        let mut b = json!(&self.book);
        b["admin"] = json!(admin);
        b["connections"] = self.bank.summary(admin);
        if admin {
            b["environment"] = json!(plaid::environment());
        }
        if let Some(audit) = b["audit"].as_array_mut() {
            for item in audit {
                if let Some(v) = item.as_object_mut() {
                    v.remove("digest");
                    v.remove("request");
                }
            }
        }
        b
    }
    // Mutate only a private working copy. The HTTP boundary discards the whole
    // copy on any error and checks the scope again before atomic publication.
    pub fn apply(&mut self, p: &Value, user: &str, session: &str) -> Result<(Value, bool)> {
        let action = text(p, "action")?;
        if action == "read" {
            return Ok((Value::Null, false));
        }
        if action == "backup" {
            return Ok((json!({"archive":store::archive(&self.book,p)?}), false));
        }
        if action == "verify" {
            let b = store::restore(p)?;
            return Ok((
                json!({"entries":b.entries.len(),"version":b.version}),
                false,
            ));
        }
        let request = text(p, "request")?;
        if Uuid::parse_str(&request).is_err() {
            return Err("A unique operation ID is required.");
        }
        let digest = if action == "restore" {
            hash(p["archive"].as_str().unwrap_or("").as_bytes())
        } else {
            hash(&serde_json::to_vec(p).map_err(|_| INVALID)?)
        };
        if let Some(r) = self.book.audit.iter().find(|v| v.request == request) {
            if r.actor != user || r.digest != digest {
                return Err(STALE);
            }
            return Ok((json!({"replayed":true}), false));
        }
        if p["version"].as_u64() != Some(self.book.version) {
            return Err(STALE);
        }
        let mut out = Value::Null;
        match action.as_str() {
            "account" | "edit" => {
                if p["archived"] == true && self.bank.bound(p["account"].as_str().unwrap_or("")) {
                    return Err("Disconnect this account first.");
                }
                out = json!({"id":self.book.account_change(p,action=="account",user)?});
            }
            "post" => out = json!({"id":self.book.transaction(p,user)?}),
            "reverse" | "correct" => {
                self.book.reverse(p, user)?;
                if action == "correct" {
                    out = json!({"id":self.book.transaction(&p["replacement"],user)?});
                }
            }
            "value" => {
                let k = text(p, "account")?;
                let a = self.book.account(&k)?;
                if !valued(&a.kind) || a.archived {
                    return Err(INVALID);
                }
                let d = date(&text(p, "date")?)?;
                if d < a.opened
                    || self
                        .book
                        .values
                        .iter()
                        .any(|v| v.account == k && v.date > d)
                    || self
                        .book
                        .entries
                        .iter()
                        .any(|e| e.date > d && e.amount(&k) != 0)
                {
                    return Err("Use a date on or after the last account activity.");
                }
                let v = money(&p["amount"])?;
                if v < 0 {
                    return Err(INVALID);
                }
                let diff = v - self.book.balance(&k);
                // A statement can confirm an unchanged balance. Keep the date
                // and provenance without creating zero-amount journal lines.
                let source = text(p, "name")?;
                let e = Entry::from(
                    p,
                    "valuation",
                    &source,
                    vec![(k.clone(), diff), ("valuation".into(), -diff)],
                )?;
                let note = e.note.clone();
                let entry = if diff == 0 {
                    None
                } else {
                    Some(self.book.post(e, user)?)
                };
                self.book.values.push(Valuation {
                    account: k,
                    date: d,
                    source,
                    note,
                    amount: v,
                    actor: user.into(),
                    entry,
                });
            }
            "statement" => self.book.statement(p)?,
            "reopen" => {
                let s = self
                    .book
                    .statements
                    .iter_mut()
                    .rev()
                    .find(|s| s.closed && p["account"] == s.account)
                    .ok_or(INVALID)?;
                s.reason = text(p, "reason")?;
                s.closed = false;
            }
            "import" => out = self.import(p)?,
            "resolve" => self.resolve(p, user)?,
            "restore" => {
                if self.book.version != 0 || !self.bank.empty() {
                    return Err("Restore requires a fresh, empty book.");
                }
                self.book = store::restore(p)?;
            }
            "connect" | "finish" | "sync" | "disconnect" | "map" | "reconnect" => {
                out = self.bank.run(&mut self.book, p, session)?;
                if out["waiting"] == true {
                    return Ok((out, false));
                }
            }
            _ => return Err("Unknown Finances operation."),
        }
        self.book.validate()?;
        self.book.version += 1;
        self.book.audit.push(Audit {
            at: core::now(),
            actor: user.into(),
            action,
            request,
            digest,
        });
        Ok((out, true))
    }
}
