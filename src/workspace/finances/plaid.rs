//! Hosted Link and pull-based connections. Only the server handles Item tokens.
use super::*;
use std::{
    io::Write,
    process::{Command, Stdio},
};

const CONFIG: &str = "Set SKETOS_PLAID_CONFIG to a private Plaid configuration file on the server.";
const UPSTREAM: &str = "Plaid is unavailable or returned incomplete data. Try again later.";
const ACCOUNT: &str = "The connected account changed. Review its mapping before syncing.";

#[derive(Deserialize)]
struct Config {
    environment: String,
    client_id: String,
    secret: String,
}
pub(super) fn environment() -> Option<String> {
    Config::read().ok().map(|c| c.environment)
}
impl Config {
    fn read() -> Result<Self> {
        let path = std::env::var_os("SKETOS_PLAID_CONFIG").ok_or(CONFIG)?;
        let info = std::fs::symlink_metadata(&path).map_err(|_| CONFIG)?;
        if info.len() > 4096 || !info.is_file() {
            return Err(CONFIG);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if info.permissions().mode() & 0o077 != 0 {
                return Err(CONFIG);
            }
        }
        let c: Self = serde_json::from_slice(&std::fs::read(path).map_err(|_| CONFIG)?)
            .map_err(|_| CONFIG)?;
        if !matches!(c.environment.as_str(), "sandbox" | "production")
            || c.client_id.is_empty()
            || c.secret.is_empty()
        {
            return Err(CONFIG);
        }
        Ok(c)
    }
    // Use the platform curl, without a user config, redirects, temp files,
    // command-line secrets or provider errors in diagnostics.
    fn call(&self, path: &'static str, mut data: Value) -> Result<Value> {
        data["client_id"] = json!(self.client_id);
        data["secret"] = json!(self.secret);
        let mut child = Command::new("/usr/bin/curl")
            .args([
                "--disable",
                "--silent",
                "--proto",
                "=https",
                "--max-time",
                "35",
                "--connect-timeout",
                "8",
                "--max-filesize",
                "8388608",
                "--header",
                "Content-Type: application/json",
                "--data-binary",
                "@-",
            ])
            .arg(format!("https://{}.plaid.com{path}", self.environment))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| UPSTREAM)?;
        let wrote = child
            .stdin
            .take()
            .ok_or(UPSTREAM)?
            .write_all(data.to_string().as_bytes());
        let output = child.wait_with_output().map_err(|_| UPSTREAM)?;
        if !output.status.success() || wrote.is_err() || output.stdout.len() > 8388608 {
            return Err(UPSTREAM);
        }
        let v: Value = serde_json::from_slice(&output.stdout).map_err(|_| UPSTREAM)?;
        match v["error_code"].as_str() {
            None => Ok(v),
            Some("ITEM_LOGIN_REQUIRED" | "ACCESS_NOT_GRANTED") => {
                Err("This connection needs permission. Choose Reconnect.")
            }
            Some("PRODUCT_NOT_READY") => Err("Plaid is preparing this account. Sync again later."),
            Some("TRANSACTIONS_SYNC_MUTATION_DURING_PAGINATION") => Err(
                "The bank feed changed during sync. Sync again to restart from the last complete update.",
            ),
            _ => Err(UPSTREAM),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Vault {
    user: String,
    linking: Option<Attempt>,
    items: Vec<Item>,
}
#[derive(Serialize, Deserialize)]
struct Attempt {
    token: String,
    session: String,
    expires: u64,
    env: String,
    product: String,
    label: String,
    reconnect: String,
}
#[derive(Serialize, Deserialize)]
struct Item {
    id: String,
    label: String,
    environment: String,
    product: String,
    access: String,
    cursor: String,
    updated: u64,
    accounts: Vec<Remote>,
    history: String,
}
#[derive(Serialize, Deserialize)]
struct Remote {
    key: String,
    external: String,
    name: String,
    kind: String,
    mask: String,
    currency: String,
    local: String,
    balance: Option<i64>,
    holdings: Vec<Value>,
    activity: Vec<Value>,
}
impl Remote {
    fn summary(&self) -> Value {
        json!({"key":self.key,"name":self.name,"mask":self.mask,"kind":self.kind,"currency":self.currency,
        "local":self.local,"balance":self.balance,"holdings":self.holdings,"activity":self.activity})
    }
    fn compatible(&self, a: &Account) -> bool {
        self.currency == "USD"
            && !a.archived
            && match self.kind.as_str() {
                "depository" => {
                    matches!(a.kind.as_str(), "savings" | "checking" | "cash" | "wallet")
                }
                "credit" => a.kind == "card",
                "investment" => matches!(a.kind.as_str(), "retirement" | "investment"),
                _ => false,
            }
    }
}
fn amount(v: &Value) -> Result<i64> {
    let raw = v.as_number().ok_or(UPSTREAM)?.to_string();
    let n = raw.strip_prefix('-').unwrap_or(&raw);
    let (whole, frac) = n.split_once('.').unwrap_or((n, ""));
    if frac.len() > 2 || whole.len() > 13 || !frac.bytes().all(|x| x.is_ascii_digit()) {
        return Err("Unsupported bank amount. Verify currency and decimal places.");
    }
    let cents = format!("{whole}{frac:0<2}")
        .parse::<i64>()
        .map_err(|_| UPSTREAM)?;
    if cents > LIMIT {
        return Err(UPSTREAM);
    }
    Ok(if raw.starts_with('-') { -cents } else { cents })
}
fn array<'a>(v: &'a Value, k: &str) -> Result<&'a [Value]> {
    v[k].as_array().map(Vec::as_slice).ok_or(UPSTREAM)
}
fn string(v: &Value, k: &str) -> Result<String> {
    text(v, k).map_err(|_| UPSTREAM)
}
fn label(v: &Value, k: &str) -> String {
    v[k].as_str()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(100)
        .collect()
}
impl Vault {
    pub(super) fn empty(&self) -> bool {
        self.items.is_empty() && self.linking.is_none()
    }
    pub(super) fn bound(&self, key: &str) -> bool {
        self.items
            .iter()
            .any(|i| i.accounts.iter().any(|a| a.local == key))
    }
    pub(super) fn summary(&self, admin: bool) -> Value {
        Value::Array(self.items.iter().filter(|i|admin||i.accounts.iter().any(|a|!a.local.is_empty())).map(|i|{
            json!({"id":i.id,"label":i.label,"product":i.product,"environment":i.environment,"updated":i.updated,"history":i.history,
                "accounts":i.accounts.iter().filter(|a|admin||!a.local.is_empty()).map(Remote::summary).collect::<Vec<_>>()})
        }).collect())
    }
    pub(super) fn run(&mut self, book: &mut Book, p: &Value, session: &str) -> Result<Value> {
        let c = Config::read()?;
        self.run_with(book, p, session, &c.environment, &mut |path, v| {
            c.call(path, v)
        })
    }
    fn run_with(
        &mut self,
        book: &mut Book,
        p: &Value,
        session: &str,
        env: &str,
        call: &mut impl FnMut(&'static str, Value) -> Result<Value>,
    ) -> Result<Value> {
        let action = p["action"].as_str().ok_or(INVALID)?;
        let now = core::now();
        let item = p["item"].as_str().unwrap_or("");
        let index = self
            .items
            .iter()
            .position(|v| v.id == item && v.environment == env);
        match action {
            "connect" | "reconnect" => {
                if self.user.is_empty() {
                    self.user = id();
                }
                let mut body = json!({"user":{"client_user_id":self.user},"client_name":"Sketos Finances","language":"en","country_codes":["US"],"hosted_link":{}});
                let (label, product, reconnect) = if action == "connect" {
                    let product = text(p, "product")?;
                    if !matches!(product.as_str(), "transactions" | "investments") {
                        return Err(INVALID);
                    }
                    let name = text(p, "name")?;
                    if self
                        .items
                        .iter()
                        .any(|i| i.label.eq_ignore_ascii_case(&name))
                    {
                        return Err("Use Reconnect or choose another connection name.");
                    }
                    body["products"] = json!([product]);
                    (name, product, String::new())
                } else {
                    let i = &self.items[index.ok_or(ACCOUNT)?];
                    body["access_token"] = json!(i.access);
                    (i.label.clone(), i.product.clone(), i.id.clone())
                };
                let link = call("/link/token/create", body)?;
                let url = link["hosted_link_url"]
                    .as_str()
                    .filter(|v| v.starts_with("https://secure.plaid.com/"))
                    .ok_or(UPSTREAM)?;
                self.linking = Some(Attempt {
                    token: string(&link, "link_token")?,
                    session: session.into(),
                    expires: now + 1_800_000,
                    env: env.to_owned(),
                    product,
                    label,
                    reconnect,
                });
                Ok(json!({"url":url}))
            }
            "finish" => {
                let attempt = self
                    .linking
                    .take()
                    .filter(|t| t.session == session && t.env == env && t.expires > now)
                    .ok_or("Start a new connection on this device.")?;
                let link = call("/link/token/get", json!({"link_token":attempt.token}))?;
                let sessions = array(&link, "link_sessions")?;
                if !attempt.reconnect.is_empty() {
                    let i = self
                        .items
                        .iter_mut()
                        .find(|i| i.id == attempt.reconnect)
                        .ok_or(ACCOUNT)?;
                    if !sessions.iter().any(|s| {
                        !s["finished_at"].is_null()
                            && s["exit"].is_null()
                            && s["on_exit"].is_null()
                            && s["error"].is_null()
                    }) {
                        return Ok(json!({"waiting":true}));
                    }
                    i.refresh_accounts(call)?;
                    return Ok(Value::Null);
                }
                let Some(public) = sessions
                    .iter()
                    .filter_map(|s| s["results"]["item_add_results"].as_array())
                    .flatten()
                    .find_map(|r| r["public_token"].as_str())
                else {
                    return Ok(json!({"waiting":true}));
                };
                let exchange = call(
                    "/item/public_token/exchange",
                    json!({"public_token":public}),
                )?;
                let access = exchange["access_token"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or(UPSTREAM)?
                    .to_owned();
                // Retain the connection even if the initial account list is not ready.
                let mut i = Item {
                    id: id(),
                    label: attempt.label,
                    environment: env.to_owned(),
                    product: attempt.product,
                    access,
                    cursor: String::new(),
                    updated: 0,
                    accounts: vec![],
                    history: String::new(),
                };
                let ready = i.refresh_accounts(call).is_ok();
                self.items.push(i);
                Ok(json!({"ready":ready}))
            }
            "disconnect" => {
                let n = index.ok_or(ACCOUNT)?;
                let response = call("/item/remove", json!({"access_token":self.items[n].access}))?;
                if response["request_id"].as_str().is_none() && response["removed"] != true {
                    return Err(UPSTREAM);
                }
                self.items.remove(n);
                Ok(Value::Null)
            }
            "map" => {
                let key = text(p, "remote")?;
                let local = text(p, "account")?;
                if self.bound(&local) {
                    return Err("That register is already connected.");
                }
                let i = &mut self.items[index.ok_or(ACCOUNT)?];
                let a = i
                    .accounts
                    .iter_mut()
                    .find(|a| a.key == key && a.local.is_empty())
                    .ok_or(ACCOUNT)?;
                if !a.compatible(book.account(&local)?) {
                    return Err("Choose a compatible open USD register.");
                }
                a.local = local;
                i.cursor.clear();
                i.updated = 0;
                Ok(Value::Null)
            }
            "sync" => {
                let i = &mut self.items[index.ok_or(ACCOUNT)?];
                i.refresh_accounts(call)?;
                if i.accounts.iter().any(|a| !a.local.is_empty()) {
                    if i.product == "investments" {
                        i.investments(call)?
                    } else {
                        i.sync(book, |v| call("/transactions/sync", v))?
                    }
                    i.updated = now;
                }
                Ok(Value::Null)
            }
            _ => Err(INVALID),
        }
    }
}
impl Item {
    fn refresh_accounts(
        &mut self,
        call: &mut impl FnMut(&'static str, Value) -> Result<Value>,
    ) -> Result<()> {
        let r = call("/accounts/get", json!({"access_token":self.access}))?;
        let mut current = BTreeSet::new();
        for a in array(&r, "accounts")? {
            let external = string(a, "account_id")?;
            let kind = string(a, "type")?;
            if (self.product == "investments") != (kind == "investment") {
                continue;
            }
            let currency = label(&a["balances"], "iso_currency_code");
            let balance = if currency == "USD" {
                amount(&a["balances"]["current"]).ok()
            } else {
                None
            };
            current.insert(external.clone());
            if let Some(old) = self.accounts.iter_mut().find(|v| v.external == external) {
                if !old.local.is_empty() && (old.currency != currency || old.kind != kind) {
                    return Err(ACCOUNT);
                }
                old.currency = currency;
                old.kind = kind;
                old.balance = balance;
            } else {
                self.accounts.push(Remote {
                    key: id(),
                    external,
                    name: label(a, "name"),
                    mask: label(a, "mask"),
                    kind,
                    currency,
                    balance,
                    local: String::new(),
                    holdings: vec![],
                    activity: vec![],
                });
            }
        }
        if self
            .accounts
            .iter()
            .any(|a| !a.local.is_empty() && !current.contains(&a.external))
        {
            return Err(ACCOUNT);
        }
        self.accounts.retain(|a| current.contains(&a.external));
        Ok(())
    }
    fn sync(
        &mut self,
        book: &mut Book,
        mut call: impl FnMut(Value) -> Result<Value>,
    ) -> Result<()> {
        let mut cursor = self.cursor.clone();
        for _ in 0..60 {
            let mut req = json!({"access_token":self.access,"count":500});
            if !cursor.is_empty() {
                req["cursor"] = json!(cursor);
            }
            let page = call(req)?;
            for r in array(&page, "removed")? {
                if let Some(f) = book.feed.get_mut(&self.feed_key(r)?) {
                    f.status = if f.entry.is_empty() {
                        "withdrawn"
                    } else {
                        "changed"
                    }
                    .into();
                    f.reason = "Removed by institution".into();
                }
            }
            for r in array(&page, "added")?
                .iter()
                .chain(array(&page, "modified")?)
            {
                let Some(a) = self
                    .accounts
                    .iter()
                    .find(|a| !a.local.is_empty() && r["account_id"] == a.external)
                else {
                    continue;
                };
                let day = date(&string(r, "date")?)?;
                if day < book.account(&a.local)?.opened {
                    continue;
                }
                if r["iso_currency_code"] != "USD" {
                    return Err("Only USD bank activity is supported.");
                }
                let id = self.feed_key(r)?;
                let n = -amount(&r["amount"])?;
                if n == 0 {
                    continue;
                }
                let name = label(r, "name");
                let pending = r["pending"].as_bool().ok_or(UPSTREAM)?;
                if let Some(old) = r["pending_transaction_id"].as_str()
                    && let Some(prev) = book.feed.get_mut(&self.key(old))
                    && prev.entry.is_empty()
                {
                    prev.status = "withdrawn".into();
                }
                let mut event = Feed {
                    id: id.clone(),
                    account: a.local.clone(),
                    date: day,
                    name,
                    amount: n,
                    status: if pending { "pending" } else { "review" }.into(),
                    entry: String::new(),
                    source: self.label.clone(),
                    reason: String::new(),
                };
                if let Some(old) = book.feed.get(&id) {
                    if old.account != a.local {
                        return Err(ACCOUNT);
                    }
                    if old.amount == n
                        && old.date == event.date
                        && old.name == event.name
                        && (old.status == "pending") == pending
                        && old.status != "withdrawn"
                    {
                        continue;
                    }
                    if !old.entry.is_empty() {
                        event.entry = old.entry.clone();
                        event.status = "changed".into();
                        event.reason = "Changed by institution".into();
                    }
                }
                book.feed.insert(id, event);
            }
            // Opaque cursors can be longer than a label, or empty while
            // historical data is being prepared.
            cursor = page["next_cursor"]
                .as_str()
                .filter(|s| s.len() <= 16384)
                .ok_or(UPSTREAM)?
                .to_owned();
            if page["has_more"] == false {
                self.cursor = cursor;
                self.history = label(&page, "transactions_update_status");
                return Ok(());
            }
            if page["has_more"] != true {
                return Err(UPSTREAM);
            }
        }
        Err("The initial bank history is too large for this preview.")
    }
    fn key(&self, k: &str) -> String {
        format!("plaid-{}", hash(format!("{}:{k}", self.id).as_bytes()))
    }
    fn feed_key(&self, r: &Value) -> Result<String> {
        Ok(self.key(&string(r, "transaction_id")?))
    }
    fn investments(
        &mut self,
        call: &mut impl FnMut(&'static str, Value) -> Result<Value>,
    ) -> Result<()> {
        let ids: Vec<_> = self
            .accounts
            .iter()
            .filter(|a| !a.local.is_empty())
            .map(|a| a.external.clone())
            .collect();
        let positions = call(
            "/investments/holdings/get",
            json!({"access_token":self.access,"options":{"account_ids":ids}}),
        )?;
        let securities = array(&positions, "securities")?;
        let today = time::OffsetDateTime::now_utc().date();
        let recent = call(
            "/investments/transactions/get",
            json!({"access_token":self.access,"start_date":(today-time::Duration::days(90)).to_string(),"end_date":today.to_string(),"options":{"account_ids":ids,"count":100}}),
        );
        for a in self.accounts.iter_mut().filter(|a| !a.local.is_empty()) {
            a.holdings.clear();
            for h in array(&positions, "holdings")?
                .iter()
                .filter(|h| h["account_id"] == a.external)
            {
                let sec = securities
                    .iter()
                    .find(|v| v["security_id"] == h["security_id"]);
                a.holdings.push(json!({"name":sec.map(|v|label(v,"name")).unwrap_or_default(),"symbol":sec.map(|v|label(v,"ticker_symbol")),
                    "units":h["quantity"].as_number(),"amount":if h["iso_currency_code"]=="USD"{amount(&h["institution_value"]).ok()}else{None},"date":label(h,"institution_price_as_of")}));
            }
            a.activity.clear();
            if let Ok(v) = &recent {
                for r in array(v, "investment_transactions")?
                    .iter()
                    .filter(|r| r["account_id"] == a.external)
                {
                    a.activity.push(json!({"date":label(r,"date"),"name":label(r,"name"),"kind":label(r,"type"),"amount":if r["iso_currency_code"]=="USD"{amount(&r["amount"]).ok()}else{None}}));
                }
            }
        }
        self.history = if recent.is_ok() {
            "Recent activity · up to 100 records across this connection"
        } else {
            "Investment activity unavailable"
        }
        .into();
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn bank(path: &str, p: Value) -> Result<Value> {
        Ok(match path {
            "/link/token/create" => {
                assert!(p["hosted_link"].is_object());
                json!({"hosted_link_url":"https://secure.plaid.com/hl/example","link_token":"test-link-secret"})
            }
            "/link/token/get" => {
                assert_eq!(p["link_token"], "test-link-secret");
                json!({"link_sessions":[{"finished_at":"2027-01-01T00:00:00Z","results":{"item_add_results":[{"public_token":"test-public-secret"}]}}]})
            }
            "/item/public_token/exchange" => {
                assert_eq!(p["public_token"], "test-public-secret");
                json!({"access_token":"test-access-secret"})
            }
            "/accounts/get" => {
                assert_eq!(p["access_token"], "test-access-secret");
                json!({"accounts":[
                    {"account_id":"one","name":"Checking","type":"depository","balances":{"current":55.90,"iso_currency_code":"USD"}},
                    {"account_id":"two","name":"Other card","type":"credit","balances":{"current":null,"iso_currency_code":"USD"}},
                    {"account_id":"three","name":"IRA","type":"investment","balances":{"current":800.25,"iso_currency_code":"USD"}}
                ]})
            }
            "/investments/holdings/get" => {
                assert_eq!(p["options"]["account_ids"], json!(["three"]));
                json!({"securities":[{"security_id":"security","name":"Fund"}],"holdings":[{"account_id":"three","security_id":"security","quantity":1.25,"institution_value":700.01,"iso_currency_code":"USD"}]})
            }
            "/investments/transactions/get" => return Err(UPSTREAM),
            "/item/remove" => json!({"removed":true}),
            _ => panic!("unexpected endpoint {path}"),
        })
    }
    fn command(l: &mut Ledger, p: Value) -> Value {
        l.bank
            .run_with(&mut l.book, &p, "session", "sandbox", &mut |path, v| {
                bank(path, v)
            })
            .unwrap()
    }
    fn connect(l: &mut Ledger, product: &str, kind: &str) -> String {
        let local = l
            .book
            .account_change(
                &json!({"name":kind,"kind":kind,"date":"2027-01-01","amount":0}),
                true,
                "owner",
            )
            .unwrap();
        command(
            l,
            json!({"action":"connect","product":product,"name":product}),
        );
        assert!(!l.view(true).to_string().contains("test-link-secret"));
        command(l, json!({"action":"finish"}));
        let item = l.bank.items.last().unwrap();
        let id = item.id.clone();
        let remote = item.accounts[0].key.clone();
        command(
            l,
            json!({"action":"map","item":id,"remote":remote,"account":local}),
        );
        id
    }
    fn row(id: &str, pending: bool) -> Value {
        json!({"transaction_id":id,"date":"2027-01-03","name":"Cafe","account_id":"one","iso_currency_code":"USD","amount":3.25,"pending":pending})
    }
    fn page(cursor: &str) -> Value {
        json!({"added":[],"removed":[],"modified":[],"next_cursor":cursor,"has_more":false})
    }
    #[test]
    fn bank_pages_replay_pending_replacement_and_corrections() {
        let mut l = Ledger::default();
        connect(&mut l, "transactions", "checking");
        let item = &mut l.bank.items[0];
        let book = &mut l.book;
        let mut omitted = row("skipped", false);
        omitted["account_id"] = json!("two");
        let long = "x".repeat(512);
        let mut first = page(&long);
        first["added"] = json!([row("hold", true), omitted]);
        first["has_more"] = json!(true);
        let mut final_page = page("after");
        let mut posted = row("posted", false);
        posted["pending_transaction_id"] = json!("hold");
        final_page["added"] = json!([posted]);
        item.sync(book, |p| {
            if p["cursor"].is_null() {
                return Ok(first.clone());
            }
            assert_eq!(p["cursor"], long);
            Ok(final_page.clone())
        })
        .unwrap();
        item.sync(book, |_| Ok(final_page.clone())).unwrap();
        let source = item.key("posted");
        assert_eq!(book.feed.len(), 2);
        assert_eq!(book.feed[&item.key("hold")].status, "withdrawn");
        assert_eq!(book.feed[&source].amount, -325);
        assert_eq!(book.feed[&source].status, "review");
        assert!(book.entries.is_empty());
        let tx = json!({"kind":"expense","date":"2027-01-03","name":"Cafe","account":item.accounts[0].local,"amount":325,"split":[{"account":"dining","amount":325}]});
        l.resolve(
            &json!({"decision":"post","source":source,"transaction":tx}),
            "owner",
        )
        .unwrap();
        let item = &mut l.bank.items[0];
        let book = &mut l.book;
        let mut changed = page("corrected");
        posted["amount"] = json!(4.05);
        changed["modified"] = json!([posted]);
        item.sync(book, |_| Ok(changed.clone())).unwrap();
        assert_eq!(book.feed[&source].status, "changed");
        assert_eq!(book.feed[&source].amount, -405);
        let mut removed = page("removed");
        removed["removed"] = json!([{"transaction_id":"posted"}]);
        item.sync(book, |_| Ok(removed.clone())).unwrap();
        assert_eq!(book.feed[&source].reason, "Removed by institution");
        assert_eq!(book.entries.len(), 1);
        assert_eq!(book.balance("dining"), 325);
        // An incomplete sync must never publish a cursor. The request
        // boundary discards the entire working copy on an error.
        first["added"] = json!([]);
        assert!(
            item.sync(book, |q| if q["cursor"] == "removed" {
                Ok(first.clone())
            } else {
                Err(UPSTREAM)
            })
            .is_err()
        );
        assert_eq!(item.cursor, "removed");
    }
    #[test]
    fn separate_products_and_sessions_without_token_disclosure() {
        let mut l = Ledger::default();
        let bank_id = connect(&mut l, "transactions", "checking");
        let plan = connect(&mut l, "investments", "retirement");
        command(&mut l, json!({"action":"sync","item":plan}));
        let viewer = l.view(false);
        assert_eq!(
            viewer["connections"][0]["accounts"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            viewer["connections"][1]["accounts"][0]["holdings"][0]["amount"],
            70001
        );
        assert_eq!(viewer["connections"][1]["accounts"][0]["balance"], 80025);
        assert_eq!(
            viewer["connections"][1]["history"],
            "Investment activity unavailable"
        );
        assert!(l.book.entries.is_empty());
        assert!(!viewer.to_string().contains("test-access-secret"));
        assert!(!l.view(true).to_string().contains("test-access-secret"));
        assert!(
            !serde_json::to_string(&l.book)
                .unwrap()
                .contains("test-access-secret")
        );
        command(&mut l, json!({"action":"reconnect","item":bank_id}));
        command(&mut l, json!({"action":"finish"}));
        assert_eq!(l.bank.items.len(), 2);
        command(&mut l, json!({"action":"disconnect","item":bank_id}));
        assert_eq!(l.bank.items.len(), 1);
        command(&mut l, json!({"action":"reconnect","item":plan}));
        assert!(
            l.bank
                .run_with(
                    &mut l.book,
                    &json!({"action":"finish"}),
                    "wrong",
                    "sandbox",
                    &mut |_, _| panic!("wrong session reached the bank")
                )
                .is_err()
        );
    }
    #[test]
    fn dollars_preserve_cents_and_direction() {
        for (n, cents) in [(0.01, 1), (-22.10, -2210), (0.29, 29), (13.0, 1300)] {
            assert_eq!(amount(&json!(n)), Ok(cents));
        }
        assert!(amount(&json!(0.001)).is_err());
        assert!(amount(&Value::Null).is_err());
    }
}
