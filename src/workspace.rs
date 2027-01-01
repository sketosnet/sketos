//! Optional, bounded first-party resource store. The Core directory and its
//! recovery path can open even when this store is missing or damaged.
use crate::{
    core::{self, Core},
    files,
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub const LIMIT: usize = 24 * 1024 * 1024;
// One fixed withdrawal flag per item plus the eight app lifecycle entries. The
// allowance cannot be consumed by item data. Old max-sized snapshots still fit.
pub(crate) const MAX_SNAPSHOT: usize = LIMIT + 2048 * 13 + 256;
#[path = "workspace/write_queue.rs"]
pub mod write_queue;
#[path = "workspace/storage.rs"]
mod storage;
pub use storage::{StorageUsage, family, large_files, spaces};
#[path = "workspace/photos.rs"]
pub mod photos;
pub mod finances;

const FORMAT: &str = "hearth-workspace-1";

#[derive(Copy, Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum App {
    Files,
    Photos,
    Notes,
    People,
    Events,
    Tasks,
    Mail,
    Music,
    Audiobooks,
    Finances,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Content {
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
}
impl Content {
    pub fn field(&self, key: &str) -> &str {
        self.fields.get(key).map(String::as_str).unwrap_or("")
    }
    fn validate(&self, app: App) -> bool {
        if self.title.trim() != self.title
            || self.title.is_empty()
            || self.title.len() > 180
            || self.title.chars().any(char::is_control)
            || self
                .fields
                .values()
                .any(|s| s.len() > 512 || s.chars().any(char::is_control))
        {
            return false;
        }
        let allowed: &[&str] = match app {
            App::Music | App::Photos | App::Audiobooks | App::Finances => return false,
            App::Files | App::Notes => &[],
            App::People => &["email", "phone", "group"],
            App::Events => &["date", "time", "location", "zone"],
            App::Tasks => &["due", "assignee", "done"],
            App::Mail => &["to", "from", "format"],
        };
        if self.fields.keys().any(|k| !allowed.contains(&k.as_str())) {
            return false;
        }
        if app == App::Mail && !matches!(self.field("format"), "" | "eml") {
            return false;
        }
        if app == App::Files || (app == App::Mail && self.field("format") == "eml") {
            return BASE64_STANDARD
                .decode(&self.body)
                .is_ok_and(|b| b.len() <= crate::MAX_ITEM);
        }
        if self.body.len() > 1024 * 1024 {
            return false;
        }
        match app {
            App::Events => {
                valid_date(self.field("date"))
                    && (self.field("time").is_empty() || valid_time(self.field("time")))
            }
            App::Tasks => {
                matches!(self.field("done"), "" | "yes" | "no")
                    && (self.field("due").is_empty() || valid_date(self.field("due")))
                    && (self.field("assignee").is_empty() || core::valid_id(self.field("assignee")))
            }
            _ => true,
        }
    }
}
fn valid_date(s: &str) -> bool {
    if s.len() != 10 || !s.is_ascii() || &s[4..5] != "-" || &s[7..8] != "-" {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (
        s[..4].parse::<u32>(),
        s[5..7].parse::<usize>(),
        s[8..].parse::<u8>(),
    ) else {
        return false;
    };
    let leap = y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    let days = [
        0,
        31,
        28 + u8::from(leap),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    y > 0 && d > 0 && days.get(m).is_some_and(|&end| d <= end)
}
fn valid_time(s: &str) -> bool {
    s.len() == 5
        && s.is_ascii()
        && &s[2..3] == ":"
        && s[..2].parse::<u8>().is_ok_and(|h| h < 24)
        && s[3..].parse::<u8>().is_ok_and(|m| m < 60)
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Revision {
    at: u64,
    content: Content,
    op: String,
    actor: String,
}
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Item {
    app: App,
    owner: String,
    // Current authority is independent of historical task contents.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    readers: BTreeSet<String>,
    #[serde(default, rename = "clear", skip_serializing_if = "std::ops::Not::not")]
    assignment_cleared: bool,
    versions: Vec<Revision>,
    archived: bool,
}
impl Item {
    fn latest(&self) -> &Content {
        &self.versions.last().unwrap().content
    }
    fn assigned(&self, user: &str) -> bool {
        self.app == App::Tasks
            && !self.archived
            && !self.assignment_cleared
            && self.latest().field("assignee") == user
    }
    fn current(&self) -> Content {
        let mut content = self.latest().clone();
        if self.assignment_cleared {
            content.fields.remove("assignee");
        }
        content
    }
    fn visible(&self, app: App, user: &str) -> bool {
        (app == self.app || (app == App::Files && self.app == App::Notes))
            && (self.owner == user
                || (!self.archived && (self.readers.contains(user) || self.assigned(user))))
    }
    // Compute access from live grants, never from a historical revision.
    // Only the owner can inspect another person's direct read grant.
    fn task_access(&self, core: &Core, user: &str) -> Value {
        let mut people = BTreeSet::new();
        if user == self.owner {
            people.extend(self.readers.iter().map(String::as_str));
            let assignee = self.latest().field("assignee");
            if !assignee.is_empty() && self.assigned(assignee) {
                people.insert(assignee);
            }
        } else {
            people.insert(user);
        }
        Value::Array(
            people
                .into_iter()
                .map(|person| {
                    json!({
                        "user":person,
                        "assigned":self.assigned(person),
                        "direct":self.readers.contains(person),
                        "available":core.app_allowed(person,App::Tasks)
                    })
                })
                .collect(),
        )
    }
    fn summary(&self, id: &str, user: &str) -> Value {
        let v = self.versions.last().unwrap();
        let mut fields = v.content.fields.clone();
        if self.assignment_cleared {
            fields.remove("assignee");
        }
        json!({"id":id,"owner":self.owner,"mine":self.owner==user,"kind":self.app,
         "title":v.content.title,"at":v.at,"revision":self.versions.len(),"archived":self.archived,
         "assigned":self.assigned(user),"fields":fields})
    }
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    format: String,
    instance: String,
    pub enabled: BTreeSet<App>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub disabled: BTreeSet<App>,
    items: BTreeMap<String, Item>,
    #[serde(skip)]
    storage_plan: storage::Plan,
}

#[derive(Debug, PartialEq)]
pub enum Error {
    Denied,
    Conflict,
    Invalid,
    Full,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Change {
    pub target: String,
    pub revision: usize,
    pub op: String,
    pub data: Option<Content>,
    pub person: String,
    pub enabled: bool,
    pub restore: Option<usize>,
}
type Outcome = std::result::Result<Value, Error>;
fn valid_token(s: &str) -> bool {
    (12..=80).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

impl Workspace {
    pub fn open_for_storage_reset(core: &Core) -> Result<Self> {
        core.check_identity()?;
        let mut workspace = Self::open_sql(core.root(), core.instance(), false)?;
        workspace.items.clear();
        Ok(workspace)
    }
    pub fn open(core: &Core) -> Result<Self> {
        core.check_identity()?;
        Self::open_sql(core.root(), core.instance(), true)
    }
    pub(crate) fn check(&self, instance: &str) -> Result<()> {
        ensure!(
            self.format == FORMAT && self.instance == instance,
            "workspace identity mismatch"
        );
        ensure!(
            self.enabled.is_disjoint(&self.disabled),
            "inconsistent app state"
        );
        ensure!(self.items.len() <= 2048, "too many resources");
        for (id, item) in &self.items {
            ensure!(
                valid_token(id)
                    && core::valid_id(&item.owner)
                    && item.readers.iter().all(|r| core::valid_id(r))
                    && (1..=256).contains(&item.versions.len())
                    && item
                        .versions
                        .iter()
                        .all(|rev| rev.content.validate(item.app) && core::valid_id(&rev.actor)),
                "invalid resource"
            );
        }
        Ok(())
    }
    pub fn save(&self, core: &Core) -> Result<()> {
        core.check_identity()?;
        self.check(core.instance())?;
        self.publish(core.root())
    }
    fn allowance(&self) -> Result<usize> {
        let cleared = self.items.values().filter(|i| i.assignment_cleared).count();
        let lifecycle = serde_json::to_vec(&self.enabled)?.len() - 2
            + if self.disabled.is_empty() {
                0
            } else {
                r#","disabled":"#.len() + serde_json::to_vec(&self.disabled)?.len()
            };
        let allowance = cleared * r#","clear":true"#.len() + lifecycle;
        Ok(allowance)
    }
    pub(crate) fn publish(&self, root: &Path) -> Result<()> {
        let bytes = serde_json::to_vec(self)?;
        let allowance = self.allowance()?;
        ensure!(
            bytes.len() <= LIMIT + allowance && bytes.len() <= MAX_SNAPSHOT,
            "workspace capacity reached"
        );
        self.publish_sql(root)
    }
    pub(crate) fn suspend(&mut self) {
        self.storage_plan = storage::Plan::default();
        self.enabled.clear();
        self.disabled.clear();
        for item in self.items.values_mut() {
            item.readers.clear();
            for rev in &mut item.versions {
                rev.op.clear();
                if item.app == App::Tasks {
                    rev.content.fields.remove("assignee");
                }
            }
        }
    }
    pub(crate) fn restore(&mut self, id: &str, root: &Path) -> Result<()> {
        self.instance = id.into();
        self.storage_plan = storage::Plan::default();
        self.suspend();
        self.publish(root)
    }
    pub fn count(&self) -> usize {
        self.items.len()
    }
    fn item(&self, app: App, user: &str, id: &str) -> std::result::Result<&Item, Error> {
        self.items
            .get(id)
            .filter(|i| {
                self.enabled.contains(&app) && self.enabled.contains(&i.app) && i.visible(app, user)
            })
            .ok_or(Error::Denied)
    }
    pub fn list(&self, app: App, user: &str) -> Value {
        let mut rows: Vec<_> = self
            .items
            .iter()
            .filter(|(_, i)| {
                self.enabled.contains(&app) && self.enabled.contains(&i.app) && i.visible(app, user)
            })
            .map(|(id, i)| i.summary(id, user))
            .collect();
        rows.sort_by_key(|v| std::cmp::Reverse(v["at"].as_u64()));
        json!({"items":rows})
    }
    pub fn read(&self, core: &Core, app: App, user: &str, id: &str, revision: usize) -> Outcome {
        let i = self.item(app, user, id)?;
        if revision != 0 && i.owner != user {
            return Err(Error::Denied);
        }
        let number = if revision == 0 {
            i.versions.len()
        } else {
            revision
        };
        let v = i.versions.get(number - 1).ok_or(Error::Invalid)?;
        let mut result = i.summary(id, user);
        result["data"] = json!(v.content);
        if revision == 0 && i.assignment_cleared {
            result["data"]["fields"]
                .as_object_mut()
                .unwrap()
                .remove("assignee");
        }
        result["version"] = json!(number);
        if app == App::Tasks && !i.archived && number == i.versions.len() {
            result["taskAccess"] = i.task_access(core, user);
        }
        if i.owner == user {
            result["readers"] = json!(i.readers);
            result["history"] = json!(i.versions.iter().map(|v| v.at).collect::<Vec<_>>());
        }
        Ok(result)
    }
    pub fn change(&mut self, app: App, user: &str, action: &str, mut p: Change) -> Outcome {
        use Error::*;
        if matches!(app, App::Photos | App::Music | App::Audiobooks | App::Finances) || !self.enabled.contains(&app)
        {
            return Err(Denied);
        }
        if action == "save" {
            if !p.target.is_empty() {
                let item = self.item(app, user, &p.target)?;
                if item.owner != user || item.app != app || item.archived {
                    return Err(Denied);
                }
            }
            let data = if let Some(number) = p.restore {
                if p.data.is_some() {
                    return Err(Invalid);
                }
                let item = self.item(app, user, &p.target)?;
                let mut previous = item
                    .versions
                    .get(number.checked_sub(1).ok_or(Invalid)?)
                    .ok_or(Invalid)?
                    .content
                    .clone();
                if app == App::Tasks {
                    previous.fields.remove("assignee");
                    if let Some(who) = item.current().fields.get("assignee") {
                        previous.fields.insert("assignee".into(), who.clone());
                    }
                }
                previous
            } else {
                p.data.take().ok_or(Invalid)?
            };
            if !valid_token(&p.op) || !data.validate(app) {
                return Err(Invalid);
            }
            // A repeated operation returns the original receipt even after a later edit.
            for (id, item) in &self.items {
                if item.owner != user || item.app != app {
                    continue;
                }
                if let Some((k, v)) = item
                    .versions
                    .iter()
                    .enumerate()
                    .find(|(_, v)| v.actor == user && v.op == p.op)
                {
                    if (if k == 0 {
                        !p.target.is_empty()
                    } else {
                        id != &p.target
                    }) || k != p.revision
                        || v.content != data
                    {
                        return Err(Conflict);
                    }
                    return Ok(json!({"id":id,"revision":k+1}));
                }
            }
            if p.target.is_empty() {
                if p.revision != 0 {
                    return Err(Conflict);
                }
                if self.items.len() >= 2048 {
                    return Err(Full);
                }
                p.target = core::token().map_err(|_| Invalid)?;
                self.items.insert(
                    p.target.clone(),
                    Item {
                        app,
                        owner: user.into(),
                        versions: vec![],
                        readers: BTreeSet::new(),
                        archived: false,
                        assignment_cleared: false,
                    },
                );
            }
            let item = self.items.get_mut(&p.target).ok_or(Denied)?;
            if item.app != app || item.owner != user || item.archived {
                return Err(Denied);
            }
            if item.versions.len() != p.revision {
                return Err(Conflict);
            }
            if item.versions.len() >= 256 {
                return Err(Full);
            }
            item.assignment_cleared = false;
            item.versions.push(Revision {
                op: p.op,
                actor: user.into(),
                at: core::now(),
                content: data,
            });
            return Ok(json!({"id":p.target,"revision":item.versions.len()}));
        }
        self.item(app, user, &p.target)?;
        let i = self.items.get_mut(&p.target).ok_or(Denied)?;
        if i.app != app || (i.owner != user && !(action == "complete" && i.assigned(user))) {
            return Err(Denied);
        }
        if p.revision != i.versions.len() {
            return Err(Conflict);
        }
        match action {
            "grant"
                if !i.archived
                    && i.app != App::Mail
                    && core::valid_id(&p.person)
                    && p.person != user =>
            {
                if p.enabled {
                    i.readers.insert(p.person);
                } else {
                    i.readers.remove(&p.person);
                }
            }
            "archive" => {
                i.archived = p.enabled;
                if p.enabled {
                    i.readers.clear();
                    if i.app == App::Tasks && !i.latest().field("assignee").is_empty() {
                        i.assignment_cleared = true;
                    }
                }
            }
            "complete" if !i.archived && i.app == App::Tasks => {
                if i.versions.len() >= 256 {
                    return Err(Full);
                }
                let mut content = i.current();
                i.assignment_cleared = false;
                content
                    .fields
                    .insert("done".into(), if p.enabled { "yes" } else { "no" }.into());
                i.versions.push(Revision {
                    content,
                    op: String::new(),
                    at: core::now(),
                    actor: user.into(),
                });
            }
            _ => return Err(Invalid),
        }
        Ok(json!({"id":p.target,"revision":i.versions.len()}))
    }
    pub fn note(&self, user: &str, id: &str) -> Result<(&Content, usize)> {
        let item = self
            .item(App::Notes, user, id)
            .ok()
            .context("access denied")?;
        ensure!(item.owner == user && !item.archived, "access denied");
        Ok((item.latest(), item.versions.len()))
    }
}

/// The Mini's unprivileged development deployment can carry Debian media
/// tools alongside its server. Only the child receives their library paths.
fn media_command(name: &str) -> std::process::Command {
    #[cfg(all(debug_assertions, target_os = "linux", target_arch = "x86_64"))]
    if std::env::var_os("HEARTH_DEV_ASSET_ROOT").as_deref()
        == Some(std::ffi::OsStr::new("/opt/hearth-development/web-current"))
    {
        let prefix = Path::new("/opt/hearth-development/media/usr");
        if name == "heif-dec" {
            let heif = Path::new("/opt/hearth-development/media/heif/usr");
            if heif.join("bin/heif-dec").is_file() {
                let mut cmd = std::process::Command::new(heif.join("bin/heif-dec"));
                let libs = heif.join("lib/x86_64-linux-gnu");
                cmd.env("LIBHEIF_PLUGIN_PATH", libs.join("libheif/plugins"))
                    .env(
                        "LD_LIBRARY_PATH",
                        std::env::join_paths([libs, prefix.join("lib/x86_64-linux-gnu")])
                            .expect("fixed paths"),
                    );
                return cmd;
            }
        }
        let executable = prefix.join("bin").join(name);
        if executable.is_file() {
            let mut cmd = std::process::Command::new(executable);
            let lib = prefix.join("lib/x86_64-linux-gnu");
            let paths = ["", "pulseaudio", "blas", "lapack"].map(|p| lib.join(p));
            cmd.env(
                "LD_LIBRARY_PATH",
                std::env::join_paths(paths).expect("fixed media paths"),
            )
            .env("PERL5LIB", prefix.join("share/perl5"));
            return cmd;
        }
    }
    std::process::Command::new(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn withdrawal_preserves_history_at_both_limits() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join("core");
        Core::initialize(&dir)?;
        let core = Core::open(&dir)?;
        let mut db = Workspace::open(&core)?;
        db.enabled.insert(App::Tasks);
        let mut id = String::new();
        for n in 0..256 {
            let data = Content {
                title: "Task".into(),
                body: String::new(),
                fields: BTreeMap::from([("assignee".into(), "bea".into())]),
            };
            let change = Change {
                data: Some(data),
                revision: n,
                target: id.clone(),
                op: core::token()?,
                ..Default::default()
            };
            id = db.change(App::Tasks, "alex", "save", change).unwrap()["id"]
                .as_str()
                .unwrap()
                .into();
        }
        let mut left = LIMIT + db.allowance()? - serde_json::to_vec(&db)?.len();
        for rev in &mut db.items.get_mut(&id).unwrap().versions {
            let bytes = left.min(1024 * 1024);
            rev.content.body = "a".repeat(bytes);
            left -= bytes;
        }
        assert_eq!(left, 0);
        assert_eq!(serde_json::to_vec(&db)?.len(), LIMIT + db.allowance()?);
        db.save(&core)?;
        let change = |enabled| Change {
            target: id.clone(),
            revision: 256,
            enabled,
            ..Default::default()
        };
        assert_eq!(
            db.change(App::Tasks, "bea", "complete", change(true)),
            Err(Error::Full)
        );
        assert!(db.read(&core, App::Tasks, "bea", &id, 0).is_ok());
        db.change(App::Tasks, "alex", "archive", change(true))
            .unwrap();
        db.save(&core)?;
        drop(db);
        let mut db = Workspace::open(&core)?;
        assert!(db.read(&core, App::Tasks, "bea", &id, 0).is_err());
        db.change(App::Tasks, "alex", "archive", change(false))
            .unwrap();
        db.save(&core)?;
        drop(db);
        drop(core);
        let core = Core::open(&dir)?;
        let mut db = Workspace::open(&core)?;
        assert_eq!(
            db.change(App::Tasks, "bea", "complete", change(true)),
            Err(Error::Denied)
        );
        let item = db.read(&core, App::Tasks, "alex", &id, 0).unwrap();
        assert_eq!(item["revision"], 256);
        assert!(item["fields"].get("assignee").is_none());
        assert_eq!(
            db.read(&core, App::Tasks, "alex", &id, 256).unwrap()["data"]["fields"]["assignee"],
            "bea"
        );
        Ok(())
    }
}
