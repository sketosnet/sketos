//! Durable, application-independent control state for one private host.
//! One process holds the lock. Requests are serialized around small, atomic snapshots.
use crate::{files, workspace::App};
use anyhow::{Context, Result, ensure};
use base64::prelude::{BASE64_URL_SAFE_NO_PAD as B64, Engine};
use orion::{aead, pwhash};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

pub const FORMAT: &str = include_str!("core-format.txt").trim_ascii();
const LIMIT: usize = 512 * 1024;
const STATE_FILE: &str = "state.json";
const LOCK: &str = "instance";
const PASSWORD_COST: pwhash::CostParams = pwhash::OWASP_ARGON2ID_2ND;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn token() -> Result<String> {
    Ok(B64.encode(aead::SecretKey::generate()?.unprotected_as_ref()))
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EnrolledKey {
    pub rp: String,
    pub handle: String,
    pub credential: serde_json::Value,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Account {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keys: Vec<EnrolledKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    uid: Option<u32>,
    hash: Option<String>,
    suspended: bool,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Event {
    time: u64,
    message: String,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Settings {
    format: String,
    instance: String,
    name: String,
    admin: String,
    accounts: BTreeMap<String, Account>,
    #[serde(alias = "groups")]
    spaces: BTreeMap<String, BTreeSet<String>>,
    #[serde(default)]
    space_managers: BTreeMap<String, String>,
    #[serde(default)]
    space_names: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    space_descriptions: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    space_apps: BTreeMap<String, BTreeSet<App>>,
    warning: u8,
    #[serde(default)]
    hostname: String,
    #[serde(default)]
    daily_backup: bool,
    #[serde(default = "sharing_default")]
    family_sharing: bool,
    #[serde(default = "default_logout")]
    logout_minutes: u32,
    #[serde(default)]
    photo_background_paused: bool,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    retired_homes: BTreeSet<String>,
    #[serde(default, alias = "app_groups")]
    app_spaces: BTreeMap<App, String>,
    events: Vec<Event>,
}

fn default_logout() -> u32 {
    720
}

fn sharing_default() -> bool {
    true
}

pub fn valid_id(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"-_".contains(&c))
}

pub fn valid_hostname(s: &str) -> bool {
    (1..=63).contains(&s.len())
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        && s.bytes().any(|c| c.is_ascii_lowercase())
        && !matches!(s, "localhost" | "local" | "broadcasthost")
}
fn suggest_hostname(name: &str) -> String {
    let label: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .take(63)
        .collect();
    if valid_hostname(&label) {
        label
    } else {
        "sketos".into()
    }
}

/// The new state is already visible. Callers must apply access withdrawals
/// even when the final directory sync could not confirm durability.
#[derive(Debug)]
pub struct Published;
impl std::fmt::Display for Published {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("change visible, directory sync failed")
    }
}

pub(crate) fn sync_published(dir: &Path) -> Result<()> {
    #[cfg(test)]
    crate::files::fault(true).context(Published)?;
    #[cfg(unix)]
    File::open(dir)
        .and_then(|f| f.sync_all())
        .context(Published)?;
    Ok(())
}

pub fn valid_label(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.trim() == s && !s.chars().any(char::is_control)
}

fn hash(password: &str) -> Result<String> {
    ensure!(
        (12..=128).contains(&password.len()),
        "invalid password length"
    );
    let secret = pwhash::Password::try_from(password.as_bytes())?;
    Ok(pwhash::hash_password(&secret, &PASSWORD_COST)?
        .unprotected_as_ref::<str>()
        .to_owned())
}

impl Settings {
    fn empty() -> Result<Self> {
        Ok(Self {
            format: FORMAT.into(),
            instance: token()?,
            name: String::new(),
            admin: String::new(),
            accounts: BTreeMap::new(),
            spaces: BTreeMap::new(),
            space_managers: BTreeMap::new(),
            space_names: BTreeMap::new(),
            space_descriptions: BTreeMap::new(),
            space_apps: BTreeMap::new(),
            warning: 10,
            hostname: String::new(),
            daily_backup: false,
            family_sharing: true,
            logout_minutes: default_logout(),
            photo_background_paused: false,
            retired_homes: BTreeSet::new(),
            app_spaces: BTreeMap::new(),
            events: Vec::new(),
        })
    }
    fn ensure_spaces(&mut self) {
        if self.admin.is_empty() {
            return;
        }
        // Keep the original storage ID across renames and opt-out cycles.
        self.spaces.insert(
            "Family".into(),
            self.accounts
                .iter()
                .filter(|(_, a)| !a.suspended)
                .map(|(id, _)| id.clone())
                .collect(),
        );
        for user in self.accounts.keys() {
            let id = format!("home:{user}");
            if self.retired_homes.contains(user) || self.spaces.contains_key(&id) {
                continue;
            }
            self.spaces
                .insert(id.clone(), BTreeSet::from([user.clone()]));
            self.space_managers.insert(id.clone(), user.clone());
            let mut name = user.clone();
            name[..1].make_ascii_uppercase();
            let base = name.clone();
            let mut n = 1;
            while self.spaces.keys().any(|k| {
                k != &id
                    && self
                        .space_names
                        .get(k)
                        .map_or(
                            if k == "Family" {
                                "Everyone"
                            } else {
                                k.as_str()
                            },
                            String::as_str,
                        )
                        .to_lowercase()
                        == name.to_lowercase()
            }) {
                n += 1;
                name = format!("{base} ({n})");
            }
            self.space_names.insert(id, name);
        }
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            matches!(self.format.as_str(), FORMAT | "hearth-core-1")
                && B64.decode(&self.instance)?.len() == 32,
            "unknown Core format"
        );
        ensure!(
            (1..=50).contains(&self.warning)
                && self.events.len() <= 50
                && matches!(self.logout_minutes, 0 | 10 | 30 | 120 | 720),
            "invalid settings"
        );
        ensure!(
            self.hostname.is_empty() || valid_hostname(&self.hostname),
            "invalid host label"
        );
        if self.admin.is_empty() {
            ensure!(
                self.accounts.is_empty() && self.spaces.is_empty() && self.name.is_empty(),
                "invalid unclaimed host"
            );
            return Ok(());
        }
        ensure!(
            valid_label(&self.name) && self.accounts.get(&self.admin).is_some_and(|a| !a.suspended),
            "invalid administrator"
        );
        ensure!(
            self.accounts.len() <= 64 && self.spaces.len() <= 256,
            "directory limit reached"
        );
        for (id, a) in &self.accounts {
            ensure!(valid_id(id), "invalid account");
            if let Some(uid) = a.uid {
                ensure!(uid >= 1000 && a.hash.is_none(), "invalid system account");
            } else if let Some(h) = &a.hash {
                ensure!(
                    h.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"),
                    "unsupported password parameters"
                );
                pwhash::PasswordHash::try_from(h.as_str())?;
            } else {
                ensure!(id == &self.admin || a.suspended || !a.keys.is_empty(), "missing password");
            }
        }
        ensure!(
            self.app_spaces
                .values()
                .all(|g| self.spaces.contains_key(g)),
            "unknown app space"
        );
        ensure!(
            self.space_managers
                .iter()
                .all(|(id, user)| self.accounts.contains_key(user) && self.spaces.contains_key(id))
                && self
                    .space_names
                    .iter()
                    .all(|(id, name)| self.spaces.contains_key(id) && valid_label(name)),
            "invalid Space settings"
        );
        for (name, members) in &self.spaces {
            ensure!(
                valid_label(name) && members.iter().all(|id| self.accounts.contains_key(id)),
                "invalid space"
            );
        }
        Ok(())
    }
    fn log(&mut self, message: String) {
        self.events.insert(
            0,
            Event {
                time: now(),
                message,
            },
        );
        self.events.truncate(50);
    }
    fn snapshot(&self) -> Self {
        let mut result = self.clone();
        // A restored household must opt in on its new machine.
        result.daily_backup = false;
        result.family_sharing = false;
        for (id, account) in &mut result.accounts {
            account.keys.clear();
            account.hash = None;
            account.uid = None;
            account.suspended = id != &result.admin;
        }
        result
    }
}

pub struct Core {
    root: PathBuf,
    _lock: File,
    state: Settings,
}

fn private_dir(dir: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(dir)
        .context("Core requires a new directory for setup or recovery")?;
    Ok(())
}

fn create(dir: &Path, state: Settings) -> Result<()> {
    state.validate()?;
    private_dir(dir)?;
    private_dir(&dir.join("backups"))?;
    private_dir(&dir.join("recovery-keys"))?;
    files::write(&dir.join(LOCK), state.instance.as_bytes())?;
    files::write(&dir.join(STATE_FILE), &serde_json::to_vec(&state)?)
}

#[derive(Serialize)]
pub struct Volume {
    path: PathBuf,
    available: u64,
    capacity: u64,
    warning: u8,
    low: bool,
}

impl Core {
    pub fn initialize(dir: &Path) -> Result<()> {
        create(dir, Settings::empty()?)
    }

    pub fn open(dir: &Path) -> Result<Self> {
        ensure!(
            dir.symlink_metadata()?.is_dir(),
            "expected private Core directory"
        );
        let root = dir.canonicalize()?;
        let lock = root.join(LOCK);
        ensure!(
            lock.symlink_metadata()
                .context("missing Core instance, see docs/updates.md")?
                .is_file(),
            "expected regular lock file"
        );
        let lock = File::options().read(true).write(true).open(lock)?;
        lock.try_lock()
            .context("another Sketos Core is running or locking is unavailable")?;
        let state: Settings = serde_json::from_slice(&files::read(&root.join(STATE_FILE), LIMIT)?)?;
        state.validate()?;
        let mut core = Self {
            root,
            state,
            _lock: lock,
        };
        core.check_identity()?;
        core.event("Core started".into())?;
        Ok(core)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn check_identity(&self) -> Result<()> {
        let path = self.root.join(LOCK);
        ensure!(
            files::read(&path, 128)? == self.state.instance.as_bytes(),
            "instance marker changed"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let held = self._lock.metadata()?;
            let live = path.metadata()?;
            ensure!(
                (held.dev(), held.ino()) == (live.dev(), live.ino()),
                "Core directory replaced"
            );
        }
        ensure!(
            self.root.join(STATE_FILE).symlink_metadata()?.is_file(),
            "missing Core settings"
        );
        Ok(())
    }

    fn publish(&mut self, mut next: Settings, message: String) -> Result<()> {
        self.check_identity()?;
        next.ensure_spaces();
        next.format = FORMAT.into();
        next.log(message);
        next.validate()?;
        let bytes = serde_json::to_vec(&next)?;
        ensure!(bytes.len() <= LIMIT, "state too large");
        let mut stage = NamedTempFile::new_in(&self.root)?;
        stage.write_all(&bytes)?;
        stage.as_file().sync_all()?;
        #[cfg(test)]
        if CRASH_BEFORE_RENAME.get() {
            // Terminate the test child without running any destructors.
            std::process::exit(86);
        }
        #[cfg(test)]
        crate::files::fault(false)?;
        stage.persist(self.root.join(STATE_FILE))?;
        self.state = next;
        sync_published(&self.root)?;
        Ok(())
    }

    pub fn recent_events(&self) -> serde_json::Value {
        serde_json::json!(self.state.events)
    }

    pub fn event(&mut self, message: String) -> Result<()> {
        self.publish(self.state.clone(), message)
    }

    pub fn system_accounts(&self) -> bool {
        self.state
            .accounts
            .get(self.admin())
            .is_some_and(|a| a.uid.is_some())
    }
    pub fn system_uid(&self, user: &str) -> Option<u32> {
        self.state.accounts.get(user).filter(|a| !a.suspended)?.uid
    }

    pub fn sync_system(
        &mut self,
        directory: crate::system_accounts::Directory,
        claim: Option<(&str, &str, Option<&str>)>,
    ) -> Result<()> {
        let mut next = self.state.clone();
        if let Some((name, user, host)) = claim {
            ensure!(
                self.needs_claim()
                    && next.accounts.is_empty()
                    && valid_id(user)
                    && valid_label(name),
                "fresh Core required"
            );
            next.admin = user.into();
            next.family_sharing = true;
            next.name = name.into();
            next.hostname = host
                .map(str::to_owned)
                .unwrap_or_else(|| suggest_hostname(name));
        } else {
            ensure!(self.system_accounts(), "not a system directory");
        }
        ensure!(
            directory.users.contains_key(&next.admin),
            "administrator unavailable"
        );
        let mut changed = claim.is_some();
        for (id, a) in &mut next.accounts {
            let absent = !directory.users.contains_key(id);
            changed |= a.suspended != absent;
            a.suspended = absent;
        }
        ensure!(
            directory
                .groups
                .get("Family")
                .is_some_and(|g| g.iter().eq(directory.users.keys())),
            "inconsistent Family membership"
        );
        let mut seen = BTreeSet::new();
        for (id, uid) in directory.users {
            ensure!(
                uid >= 1000
                    && seen.insert(uid)
                    && valid_id(&id)
                    && !next
                        .accounts
                        .iter()
                        .any(|(name, old)| name != &id && old.uid == Some(uid)),
                "invalid directory entry"
            );
            if let Some(existing) = next.accounts.get(&id) {
                ensure!(existing.uid == Some(uid), "account identity changed");
            } else {
                next.accounts.insert(
                    id,
                    Account {
                        keys: vec![],
                        uid: Some(uid),
                        hash: None,
                        suspended: false,
                    },
                );
                changed = true;
            }
        }
        let mut spaces = directory.groups;
        for id in next.space_managers.keys() {
            if let Some(members) = next.spaces.get(id) {
                spaces.insert(id.clone(), members.clone());
            }
        }
        for space in next.app_spaces.values() {
            spaces.entry(space.clone()).or_default();
        }
        if changed || next.spaces != spaces {
            next.spaces = spaces;
            self.publish(next, "Server accounts synchronized".into())?;
        }
        Ok(())
    }

    pub fn needs_claim(&self) -> bool {
        self.state
            .accounts
            .get(&self.state.admin)
            .is_none_or(|a| a.hash.is_none() && a.uid.is_none())
    }

    pub fn name(&self) -> &str {
        &self.state.name
    }

    pub fn admin(&self) -> &str {
        &self.state.admin
    }

    pub fn claim(&mut self, name: &str, user: &str, password: &str) -> Result<()> {
        ensure!(self.needs_claim(), "already claimed");
        self.claim_with_host(name, user, password, None)
    }

    pub fn claim_with_host(
        &mut self,
        name: &str,
        user: &str,
        password: &str,
        hostname: Option<&str>,
    ) -> Result<()> {
        ensure!(self.needs_claim(), "already claimed");
        let mut next = self.state.clone();
        if next.admin.is_empty() {
            next.hostname = hostname
                .map(str::to_owned)
                .unwrap_or_else(|| suggest_hostname(name));
            ensure!(valid_label(name) && valid_id(user), "invalid names");
            next.name = name.into();
            next.admin = user.into();
            next.family_sharing = true;
            next.spaces
                .insert("Family".into(), BTreeSet::from([user.into()]));
        }
        next.accounts.insert(
            next.admin.clone(),
            Account {
                keys: vec![],
                uid: None,
                hash: Some(hash(password)?),
                suspended: false,
            },
        );
        self.publish(next, "Administrator enrolled".into())
    }

    pub fn active(&self, user: &str) -> bool {
        self.state
            .accounts
            .get(user)
            .is_some_and(|a| !a.suspended && (a.hash.is_some() || a.uid.is_some() || !a.keys.is_empty()))
    }

    /// Fingerprint the current enrolled credential without exposing its verifier.
    /// Native OS accounts have no locally observable password revision.
    pub fn session_binding(&self, user: &str) -> Option<String> {
        use sha2::{Digest, Sha256};
        let account = self.state.accounts.get(user)?;
        if account.suspended || account.uid.is_some() {
            return None;
        }
        let verifier = account.hash.as_ref().or_else(||account.keys.first().map(|k|&k.handle))?;
        let mut hash = Sha256::new();
        hash.update(self.state.instance.as_bytes());
        hash.update([0]);
        hash.update(user.as_bytes());
        hash.update([0]);
        hash.update(verifier.as_bytes());
        Some(format!("{:x}", hash.finalize()))
    }

    pub fn enrolled_keys(&self,user:&str)->Option<&[EnrolledKey]> {
        self.state.accounts.get(user).map(|a|a.keys.as_slice())
    }

    pub fn key_owner(&self,rp:&str,handle:&str)->Option<&str>{
        self.state.accounts.iter().find(|(_,a)|a.keys.iter().any(|k|k.rp==rp && k.handle==handle)).map(|(name,_)|name.as_str())
    }

    pub fn enroll_key(&mut self,user:&str,key:EnrolledKey,new:bool)->Result<()>{
        let mut next=self.state.clone();
        ensure!(valid_id(user) && !self.system_accounts() && !self.needs_claim(),"invalid account");
        if new {
            ensure!(!next.accounts.contains_key(user) && user!=self.admin(),"account exists");
            next.accounts.insert(user.into(),Account{keys:vec![key],hash:None,uid:None,suspended:false});
            if let Some(family)=next.spaces.get_mut("Family"){family.insert(user.into());}
        }else{
            ensure!(self.active(user),"inactive");
            let a=next.accounts.get_mut(user).context("missing account")?;
            ensure!(a.keys.len()<12,"passkey limit");
            a.keys.push(key);
        }
        self.publish(next,format!("Passkey enrolled for {user}"))
    }

    pub fn add_password(&mut self,user:&str,password:&str)->Result<()>{
        let mut next=self.state.clone();
        let a=next.accounts.get_mut(user).context("missing account")?;
        ensure!(a.hash.is_none() && !a.keys.is_empty() && self.active(user),"passkey required");
        a.hash=Some(hash(password)?);
        self.publish(next,format!("Password added for {user}"))
    }

    pub fn clear_keys(&mut self,user:&str)->Result<()>{
        let mut next=self.state.clone();
        let a=next.accounts.get_mut(user).context("missing account")?;
        ensure!(a.hash.is_some(),"password required");
        a.keys.clear();
        self.publish(next,format!("Passkeys removed for {user}"))
    }

    pub fn update_key(&mut self,user:&str,key:EnrolledKey)->Result<()>{
        let mut next=self.state.clone();
        let a=next.accounts.get_mut(user).context("missing account")?;
        let slot=a.keys.iter_mut().find(|k|k.handle==key.handle).context("unknown key")?; *slot=key;
        self.publish(next,format!("Passkey updated for {user}"))
    }

    pub fn authenticate(&self, user: &str, password: &str) -> Result<()> {
        // Use an existing verifier for the same work on missing and inactive
        // users. Only the requested, active identity can ever authenticate.
        let active = self.active(user);
        let candidate = if active { user } else { self.admin() };
        let encoded = self
            .state
            .accounts
            .get(candidate)
            .and_then(|a| a.hash.as_deref())
            .context("access denied")?;
        let expected = pwhash::PasswordHash::try_from(encoded)?;
        pwhash::hash_password_verify(&expected, &pwhash::Password::try_from(password.as_bytes())?)?;
        ensure!(active, "access denied");
        Ok(())
    }

    pub fn rotate(&mut self, user: &str, current: &str, password: &str) -> Result<()> {
        self.authenticate(user, current)?;
        ensure!(current != password, "reuse");
        let mut next = self.state.clone();
        let account=next.accounts.get_mut(user).context("unknown account")?;
        account.keys.clear();
        account.hash=Some(hash(password)?);
        self.publish(next, format!("Password changed for {user}"))
    }

    pub fn app_allowed(&self, user: &str, app: App) -> bool {
        self.active(user)
            && (user == self.admin()
                || self
                    .state
                    .app_spaces
                    .get(&app)
                    .map_or(app != App::Finances, |space| self.member_of(user, space)))
    }

    pub fn restrict_app(&mut self, app: App, space: &str) -> Result<()> {
        let mut next = self.state.clone();
        if space.is_empty() {
            next.app_spaces.remove(&app);
        } else {
            ensure!(self.has_space(space), "unknown space");
            next.app_spaces.insert(app, space.to_owned());
        }
        self.publish(next, format!("Changed {app:?} access"))
    }

    pub fn logout_minutes(&self) -> u32 {
        self.state.logout_minutes
    }
    pub fn set_logout_minutes(&mut self, minutes: u32) -> Result<()> {
        ensure!(
            matches!(minutes, 0 | 10 | 30 | 120 | 720),
            "Unsupported auto-logout interval"
        );
        let mut next = self.state.clone();
        next.logout_minutes = minutes;
        self.publish(next, "Changed automatic sign-out".into())
    }
    pub fn photo_background_paused(&self) -> bool {
        self.state.photo_background_paused
    }
    pub fn set_photo_background(&mut self, enabled: bool) -> Result<()> {
        let mut next = self.state.clone();
        next.photo_background_paused = !enabled;
        self.publish(next, if enabled { "Photo background generation resumed" } else { "Photo background generation paused" }.into())
    }
    pub fn family_sharing(&self) -> bool {
        self.state.family_sharing
    }
    pub fn set_sharing(&mut self, enabled: bool) -> Result<()> {
        let mut next = self.state.clone();
        next.family_sharing = enabled;
        self.publish(
            next,
            if enabled {
                "Shared Space enabled"
            } else {
                "Shared Space disabled"
            }
            .into(),
        )
    }
    pub fn member_of(&self, user: &str, space: &str) -> bool {
        if space == "Family" {
            return self.family_sharing() && self.active(user);
        }
        self.state
            .spaces
            .get(space)
            .is_some_and(|members| members.contains(user))
    }

    pub fn space_applies(&self, id: &str, app: App) -> bool {
        self.has_space(id)
            && self
                .state
                .space_apps
                .get(id)
                .is_none_or(|apps| apps.contains(&app))
    }
    pub fn app_directory(&self, user: &str, all: bool, app: App) -> Vec<serde_json::Value> {
        self.spaces(user, all)
            .into_iter()
            .filter(|row| self.space_applies(row["id"].as_str().unwrap(), app))
            .collect()
    }
    pub fn has_space(&self, space: &str) -> bool {
        self.state.spaces.contains_key(space)
    }

    pub fn set_daily(&mut self, enabled: bool) -> Result<()> {
        let mut next = self.state.clone();
        next.daily_backup = enabled;
        self.publish(
            next,
            if enabled {
                "Daily household copies enabled"
            } else {
                "Daily household copies paused"
            }
            .into(),
        )
    }

    pub fn daily(&self) -> bool {
        self.state.daily_backup && !self.needs_claim()
    }

    pub fn member(&mut self, user: &str, password: &str, reset: bool) -> Result<()> {
        let mut next = self.state.clone();
        ensure!(
            valid_id(user) && user != next.admin && next.accounts.contains_key(user) == reset,
            "invalid member"
        );
        next.accounts.insert(
            user.into(),
            Account {
                keys: vec![],
                uid: None,
                hash: Some(hash(password)?),
                suspended: false,
            },
        );
        if !reset && let Some(family) = next.spaces.get_mut("Family") {
            family.insert(user.into());
        }
        let action = if reset {
            "Reset access for"
        } else {
            "Added member"
        };
        self.publish(next, format!("{action} {user}"))
    }

    pub fn suspend(&mut self, user: &str, suspended: bool) -> Result<()> {
        ensure!(user != self.admin(), "administrator protected");
        let mut next = self.state.clone();
        let account = next.accounts.get_mut(user).context("unknown account")?;
        ensure!(account.hash.is_some() || !account.keys.is_empty(), "member needs a new password");
        account.suspended = suspended;
        let action = if suspended {
            "Suspended"
        } else {
            "Reactivated"
        };
        self.publish(next, format!("{action} {user}"))
    }

    fn space_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.state
            .space_names
            .get(id)
            .map_or(if id == "Family" { "Everyone" } else { id }, String::as_str)
    }
    fn manages_space(&self, user: &str, id: &str) -> bool {
        self.has_space(id)
            && (user == self.admin()
                || self
                    .state
                    .space_managers
                    .get(id)
                    .is_some_and(|owner| owner == user))
    }
    pub fn spaces(&self, user: &str, all: bool) -> Vec<serde_json::Value> {
        use serde_json::json;
        let mut result = vec![];
        for (id, members) in &self.state.spaces {
            if id == "Family" && !self.family_sharing() {
                continue;
            }
            if !(members.contains(user) || all && user == self.admin()) {
                continue;
            }
            let manage = self.manages_space(user, id);
            let manager = self
                .state
                .space_managers
                .get(id)
                .map_or(self.admin(), String::as_str);
            result.push(
                json!({"id":id,"name":self.space_name(id),"apps":self.state.space_apps.get(id),"manage":manage,"manager":manager,
                "description":self.state.space_descriptions.get(id).map_or("",String::as_str),
                "system":id=="Family","protected":self.system_accounts()&&!self.state.space_managers.contains_key(id),
                "requiredBy":if manage {self.state.app_spaces.iter().filter_map(|(app,s)|(s==id).then_some(app)).collect::<Vec<_>>()}else{vec![]},
                "members":if manage{Some(members)}else{None}}),
            );
        }
        result.sort_by_key(|s| {
            (
                s["id"] != "Family",
                s["id"] != format!("home:{user}"),
                s["name"].as_str().unwrap_or_default().to_lowercase(),
            )
        });
        result
    }
    pub fn create_space(&mut self, user: &str, name: &str) -> Result<String> {
        self.new_space(user, name, "")
    }
    fn describe(next: &mut Settings, id: &str, value: &str) -> Result<()> {
        let text = value.trim();
        ensure!(
            text.chars().count() <= 500
                && !text
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')),
            "invalid description"
        );
        if text.is_empty() {
            next.space_descriptions.remove(id);
        } else {
            next.space_descriptions.insert(id.into(), text.into());
        }
        Ok(())
    }
    pub fn new_space(&mut self, user: &str, name: &str, description: &str) -> Result<String> {
        self.create_for_apps(user, name, description, None)
    }
    pub fn create_for_apps(
        &mut self,
        user: &str,
        name: &str,
        description: &str,
        apps: Option<BTreeSet<App>>,
    ) -> Result<String> {
        let name = name.trim();
        ensure!(
            self.active(user)
                && valid_label(name)
                && !name.eq_ignore_ascii_case("Unassigned")
                && !self
                    .state
                    .spaces
                    .keys()
                    .any(|id| self.space_name(id).to_lowercase() == name.to_lowercase()),
            "invalid or duplicate space"
        );
        let id = token()?;
        let mut next = self.state.clone();
        next.spaces
            .insert(id.clone(), BTreeSet::from([user.to_string()]));
        next.space_managers.insert(id.clone(), user.to_string());
        next.space_names.insert(id.clone(), name.to_string());
        if let Some(apps) = apps {
            next.space_apps.insert(id.clone(), apps);
        }
        Self::describe(&mut next, &id, description)?;
        self.publish(next, format!("Created Space {name}"))?;
        Ok(id)
    }
    pub fn edit_space(
        &mut self,
        user: &str,
        id: &str,
        name: &str,
        description: Option<&str>,
    ) -> Result<()> {
        self.edit_for_apps(user, id, name, description, None)
    }
    pub fn edit_for_apps(
        &mut self,
        user: &str,
        id: &str,
        name: &str,
        description: Option<&str>,
        apps: Option<BTreeSet<App>>,
    ) -> Result<()> {
        let name = name.trim();
        ensure!(
            self.active(user)
                && self.manages_space(user, id)
                && valid_label(name)
                && !name.eq_ignore_ascii_case("Unassigned")
                && !self.state.spaces.keys().any(|other| other != id
                    && self.space_name(other).to_lowercase() == name.to_lowercase()),
            "invalid or duplicate space"
        );
        let mut next = self.state.clone();
        next.space_names.insert(id.into(), name.into());
        if let Some(apps) = apps {
            next.space_apps.insert(id.to_owned(), apps);
        }
        if let Some(value) = description {
            Self::describe(&mut next, id, value)?;
        }
        self.publish(next, format!("Updated Space {name}"))
    }
    // Preserve the original placement key. A retry after Core publication is idempotent.
    pub(crate) fn migrate_photo_space(&mut self, id: &str, owner: &str, title: &str) -> Result<()> {
        ensure!(
            id.len() == 32
                && id.bytes().all(|c| c.is_ascii_hexdigit())
                && self.state.accounts.contains_key(owner),
            "invalid album owner or id"
        );
        if self.has_space(id) {
            ensure!(
                self.state
                    .space_managers
                    .get(id)
                    .is_some_and(|m| m == owner),
                "Space id collision"
            );
            return Ok(());
        }
        let base = title
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(13)
            .collect::<String>();
        let mut name = if valid_label(title.trim()) {
            title.trim().to_owned()
        } else {
            base.trim().to_owned()
        };
        let mut n = 1;
        while !valid_label(&name)
            || name.eq_ignore_ascii_case("Unassigned")
            || self
                .state
                .spaces
                .keys()
                .any(|k| self.space_name(k).to_lowercase() == name.to_lowercase())
        {
            n += 1;
            name = format!(
                "{} ({n})",
                if base.trim().is_empty() {
                    "Photos"
                } else {
                    base.trim()
                }
            );
        }
        let mut next = self.state.clone();
        next.spaces
            .insert(id.into(), BTreeSet::from([owner.into()]));
        next.space_managers.insert(id.into(), owner.into());
        next.space_names.insert(id.into(), name.clone());
        next.space_apps
            .insert(id.into(), BTreeSet::from([App::Photos]));
        self.publish(next, format!("Converted Photos album to Space {name}"))
    }
    pub fn enable_space_app(&mut self, user: &str, id: &str, app: App) -> Result<()> {
        ensure!(
            self.active(user) && self.manages_space(user, id),
            "cannot manage Space"
        );
        if self.space_applies(id, app) {
            return Ok(());
        }
        let mut next = self.state.clone();
        next.space_apps.entry(id.into()).or_default().insert(app);
        self.publish(next, format!("Enabled {app:?} in {}", self.space_name(id)))
    }
    pub fn delete_space(&mut self, actor: &str, id: &str) -> Result<()> {
        ensure!(
            self.active(actor) && self.manages_space(actor, id) && id != "Family",
            "cannot delete this Space"
        );
        ensure!(
            !self.system_accounts() || self.state.space_managers.contains_key(id),
            "managed by host"
        );
        ensure!(
            !self.state.app_spaces.values().any(|s| s == id),
            "Space controls app access"
        );
        let mut next = self.state.clone();
        if let Some(user) = id.strip_prefix("home:") {
            next.retired_homes.insert(user.to_owned());
        }
        next.spaces.remove(id);
        next.space_names.remove(id);
        next.space_apps.remove(id);
        next.space_descriptions.remove(id);
        next.space_managers.remove(id);
        self.publish(next, format!("Deleted Space {}", self.space_name(id)))
    }
    pub fn space_member(&mut self, actor: &str, id: &str, user: &str, enabled: bool) -> Result<()> {
        ensure!(
            id != "Family"
                && self.active(actor)
                && self.manages_space(actor, id)
                && self.state.accounts.contains_key(user),
            "invalid membership"
        );
        ensure!(
            !self.system_accounts() || self.state.space_managers.contains_key(id),
            "managed by host"
        );
        let mut next = self.state.clone();
        let members = next.spaces.get_mut(id).context("unknown space")?;
        if enabled {
            members.insert(user.to_string());
        } else {
            ensure!(
                next.space_managers.get(id).is_none_or(|m| m != user),
                "cannot remove manager"
            );
            members.remove(user);
        }
        self.publish(next, format!("Updated Space {}", self.space_name(id)))
    }
    pub fn configure(&mut self, name: &str, warning: u8) -> Result<()> {
        self.configure_host(name, warning, None)
    }

    pub fn configure_host(
        &mut self,
        name: &str,
        warning: u8,
        hostname: Option<&str>,
    ) -> Result<()> {
        if let Some(h) = hostname {
            ensure!(valid_hostname(h), "invalid host label");
        }
        ensure!(
            valid_label(name) && (1..=50).contains(&warning),
            "invalid settings"
        );
        let mut next = self.state.clone();
        next.name = name.into();
        if let Some(h) = hostname {
            next.hostname = h.into();
        }
        next.warning = warning;
        self.publish(next, "Server settings saved".into())
    }

    #[allow(clippy::unnecessary_cast)] // statvfs field widths differ by host.
    pub fn volume(&self) -> Result<Volume> {
        self.check_identity()?;
        let stat = rustix::fs::statvfs(&self.root)?;
        let capacity = stat.f_blocks as u64 * stat.f_frsize as u64;
        let available = stat.f_bavail as u64 * stat.f_frsize as u64;
        ensure!(capacity > 0, "volume capacity unavailable");
        Ok(Volume {
            path: self.root.clone(),
            capacity,
            available,
            warning: self.state.warning,
            low: available as f64 / capacity as f64 * 100.0 < self.state.warning as f64,
        })
    }

    pub fn backup_space_available(&self) -> bool {
        self.volume()
            .is_ok_and(|v| !v.low && v.available >= 2 * BUNDLE_LIMIT as u64)
    }

    pub fn check_storage(&mut self) -> Result<()> {
        self.volume()?;
        let disk: Settings =
            serde_json::from_slice(&files::read(&self.root.join(STATE_FILE), LIMIT)?)?;
        ensure!(self.state == disk, "unexpected settings change");
        let mut stage = NamedTempFile::new_in(&self.root)?;
        let bytes = token()?;
        stage.write_all(bytes.as_bytes())?;
        stage.as_file().sync_all()?;
        stage.rewind()?;
        let mut check = String::new();
        stage.read_to_string(&mut check)?;
        ensure!(check == bytes, "storage check failed");
        stage.close()?;
        self.event("Storage read and write check passed".into())
    }

    fn backup_paths(&self, id: u64) -> Result<(PathBuf, PathBuf)> {
        self.check_identity()?;
        let dir = self.root.join("backups");
        let keys = self.root.join("recovery-keys");
        ensure!(
            dir.symlink_metadata()?.is_dir() && keys.symlink_metadata()?.is_dir(),
            "missing backup directory"
        );
        Ok((
            dir.join(format!("{id}.hearth")),
            keys.join(format!("{id}.key")),
        ))
    }

    pub fn backup(&mut self) -> Result<u64> {
        ensure!(!self.needs_claim(), "finish setup first");
        let id = now();
        let (archive, key) = self.backup_paths(id)?;
        let state = self.state.snapshot();
        let secret = files::new_key(&key)?;
        let bytes = aead::seal(&secret, &serde_json::to_vec(&state)?)?;
        let mut stage = files::stage(&archive)?;
        stage.write_all(&bytes)?;
        stage.as_file().sync_all()?;
        ensure!(
            read_backup(stage.path(), &key)? == state,
            "archive verification failed"
        );
        files::publish(stage, &archive)?;
        self.event("Core backup created and verified".into())?;
        Ok(id)
    }

    pub fn verify(&mut self, id: u64) -> Result<()> {
        let (archive, key) = self.backup_paths(id)?;
        let snapshot = read_backup(&archive, &key)?;
        ensure!(snapshot.instance == self.state.instance, "different server");
        self.event("Core backup verified".into())
    }

    pub fn status(&self, user: &str) -> Result<serde_json::Value> {
        use serde_json::json;
        let mut view = json!({"name":self.state.name,"user":user,"admin":user==self.admin(),
            "passkeyCount":self.state.accounts[user].keys.len(),"passwordless":self.state.accounts[user].hash.is_none() && !self.state.accounts[user].keys.is_empty(),
            "sharedName":self.space_name("Family"),"apps":[],"spaces":self.spaces(user,false)});
        if user == self.admin() {
            let members:Vec<_> = self.state.accounts.iter().map(|(id,a)|json!({
                "id":id,"admin":id==self.admin(),"suspended":a.suspended,"passwordless":a.hash.is_none() && !a.keys.is_empty(),"needsPassword":a.hash.is_none() && a.uid.is_none() && a.keys.is_empty()
            })).collect();
            let backups = self.backup_paths(0).and_then(|(path, _)| {
                let mut ids = vec![];
                for entry in fs::read_dir(path.parent().context("backup directory")?)? {
                    let entry = entry?;
                    if entry.file_type()?.is_file()
                        && let Some(id) = entry
                            .file_name()
                            .to_str()
                            .and_then(|name| name.strip_suffix(".hearth"))
                            .and_then(|s| s.parse::<u64>().ok())
                    {
                        ids.push(id);
                    }
                }
                ids.sort_unstable_by(|a, b| b.cmp(a));
                Ok(ids)
            });
            view["warning"] = json!(self.state.warning);
            view["hostname"] = json!(if self.state.hostname.is_empty() {
                suggest_hostname(&self.state.name)
            } else {
                self.state.hostname.clone()
            });
            view["dailyBackup"] = json!(self.daily());
            view["appSpaces"] = json!(self.state.app_spaces);
            view["accounts"] = json!(members);
            view["spaceDirectory"] = json!(self.spaces(user, true));
            view["events"] = self.recent_events();
            view["volume"] = json!(self.volume().ok());
            view["backups"] = json!(backups.ok());
        }
        Ok(view)
    }
}

fn read_backup(path: &Path, key: &Path) -> Result<Settings> {
    let secret = files::read_key(key)?;
    let plaintext = aead::open(&secret, &files::read(path, LIMIT + 1024)?)?;
    let settings: Settings = serde_json::from_slice(&plaintext)?;
    settings.validate()?;
    ensure!(
        !settings.admin.is_empty() && settings == settings.snapshot(),
        "invalid recovery state"
    );
    Ok(settings)
}

pub fn verify_backup(path: &Path, key: &Path) -> Result<()> {
    read_backup(path, key)?;
    Ok(())
}

pub fn restore(path: &Path, key: &Path, new_dir: &Path) -> Result<()> {
    let mut state = read_backup(path, key)?;
    state.instance = token()?;
    state.log("Restored Core settings. Member access suspended".into());
    create(new_dir, state)
}
// The larger household snapshot is explicit. A broken workspace never disables
// independent Core-only backups, setup or recovery.
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Bundle {
    format: String,
    created: u64,
    settings: Settings,
    workspace: crate::workspace::Workspace,
}
const BUNDLE_LIMIT: usize = crate::workspace::MAX_SNAPSHOT + LIMIT + 8192;
fn open_bundle(path: &Path, key: &Path) -> Result<Bundle> {
    let secret = files::read_key(key)?;
    let bytes = aead::open(&secret, &files::read(path, BUNDLE_LIMIT)?)?;
    let b: Bundle = serde_json::from_slice(&bytes)?;
    ensure!(
        b.format == "hearth-household-1"
            && !b.settings.admin.is_empty()
            && b.settings == b.settings.snapshot(),
        "invalid household snapshot"
    );
    b.settings.validate()?;
    b.workspace.check(&b.settings.instance)?;
    Ok(b)
}
impl Core {
    pub(crate) fn instance(&self) -> &str {
        &self.state.instance
    }
    fn bundle_paths(&self, id: u64) -> Result<(PathBuf, PathBuf)> {
        let (file, key) = self.backup_paths(id)?;
        Ok((
            file.with_extension("bundle"),
            key.with_extension("bundle.key"),
        ))
    }
    pub fn bundle(&mut self) -> Result<u64> {
        ensure!(!self.needs_claim(), "setup required");
        let id = now();
        let (file, key) = self.bundle_paths(id)?;
        let mut workspace = crate::workspace::Workspace::open(self)?;
        ensure!(
            crate::workspace::large_files::Catalog::stored_count(self)? == 0,
            "Large-file originals are outside household bundles. Back up the Library database and approved originals separately."
        );
        workspace.suspend();
        let data = Bundle {
            format: "hearth-household-1".into(),
            created: id,
            settings: self.state.snapshot(),
            workspace,
        };
        let mut stage = files::stage(&file)?;
        let secret = files::new_key(&key)?;
        stage.write_all(&aead::seal(&secret, &serde_json::to_vec(&data)?)?)?;
        stage.as_file().sync_all()?;
        ensure!(
            open_bundle(stage.path(), &key)? == data,
            "household archive mismatch"
        );
        files::publish(stage, &file)?;
        self.event("Household backup created and verified".into())?;
        Ok(id)
    }
    pub fn check_bundle(&mut self, id: u64) -> Result<usize> {
        let (file, key) = self.bundle_paths(id)?;
        let b = open_bundle(&file, &key)?;
        ensure!(
            b.settings.instance == self.state.instance && b.created == id,
            "different snapshot"
        );
        self.event("Household backup verified".into())?;
        Ok(b.workspace.count())
    }
    pub fn bundles(&self) -> Result<Vec<u64>> {
        let (file, _) = self.bundle_paths(0)?;
        let mut ids: Vec<u64> = Vec::new();
        for e in fs::read_dir(file.parent().context("backup directory")?)? {
            let e = e?;
            if e.file_type()?.is_file()
                && let Some(id) = e
                    .file_name()
                    .to_str()
                    .and_then(|v| v.strip_suffix(".bundle"))
                    .and_then(|v| v.parse().ok())
            {
                ids.push(id)
            }
        }
        ids.sort_unstable_by(|a, b| b.cmp(a));
        Ok(ids)
    }
}
pub fn verify_bundle(path: &Path, key: &Path) -> Result<usize> {
    Ok(open_bundle(path, key)?.workspace.count())
}

pub fn replicate(path: &Path, key: &Path, destination: &Path) -> Result<usize> {
    let b = open_bundle(path, key)?;
    let mut stage = files::stage(destination)?;
    let src = files::read(path, BUNDLE_LIMIT)?;
    stage.write_all(&src)?;
    stage.as_file().sync_all()?;
    ensure!(
        open_bundle(stage.path(), key)? == b,
        "replica verification failed"
    );
    files::publish(stage, destination)?;
    Ok(b.workspace.count())
}

pub fn restore_bundle(path: &Path, key: &Path, dir: &Path) -> Result<usize> {
    let mut b = open_bundle(path, key)?;
    b.settings.instance = token()?;
    b.settings
        .log("Restored household. Applications disabled and shares withdrawn".into());
    // Publish state.json last. An interrupted restore cannot enroll an incomplete household.
    b.settings.validate()?;
    private_dir(dir)?;
    private_dir(&dir.join("backups"))?;
    private_dir(&dir.join("recovery-keys"))?;
    b.workspace.restore(&b.settings.instance, dir)?;
    files::write(&dir.join(LOCK), b.settings.instance.as_bytes())?;
    files::write(&dir.join(STATE_FILE), &serde_json::to_vec(&b.settings)?)?;
    Ok(b.workspace.count())
}

#[cfg(test)]
thread_local! {
    static CRASH_BEFORE_RENAME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[test]
fn interrupted_settings_commit() -> Result<()> {
    const CHILD: &str = "HEARTH_INTERRUPTED_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let dir = Path::new("new-test-core");
        Core::initialize(dir)?;
        let mut core = Core::open(dir)?;
        core.claim("Committed", "alex", &token()?)?;
        files::write(Path::new("expected"), &fs::read(dir.join(STATE_FILE))?)?;
        CRASH_BEFORE_RENAME.set(true);
        core.configure("Interrupted", 15)?;
        panic!("expected a forced exit");
    }

    let dir = tempfile::tempdir()?;
    let exit = std::process::Command::new(std::env::current_exe()?)
        .args(["--exact", "core::interrupted_settings_commit"])
        .env(CHILD, "1")
        .current_dir(dir.path())
        .status()?;
    assert_eq!(exit.code(), Some(86));
    let store = dir.path().join("new-test-core");
    assert_eq!(
        fs::read(store.join(STATE_FILE))?,
        fs::read(dir.path().join("expected"))?
    );
    let mut core = Core::open(&store)?;
    assert_eq!(core.state.name, "Committed");
    core.configure("Retried", 15)?;
    drop(core);
    assert_eq!(Core::open(&store)?.state.name, "Retried");
    Ok(())
}

#[cfg(test)]
mod access_tests {
    use super::*;
    use crate::{
        files::FAIL_AFTER_RENAME,
        workspace::{Change, Workspace},
    };
    use serde_json::json;

    #[test]
    fn pre_and_post_publication_access_faults() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Test", "alex", &token()?)?;
        let first = token()?;
        let second = token()?;
        core.member("bea", &first, false)?;
        for after in [false, true] {
            FAIL_AFTER_RENAME.set(Some(after));
            let error = core.member("bea", &second, true).unwrap_err();
            assert_eq!(error.is::<Published>(), after);
            assert_eq!(core.authenticate("bea", &first).is_err(), after);
            assert_eq!(core.authenticate("bea", &second).is_ok(), after);
        }
        let mut db = Workspace::open(&core)?;
        db.enabled.insert(App::Notes);
        let id = db
            .change(
                App::Notes,
                "alex",
                "save",
                serde_json::from_value(json!({
                    "op":token()?, "data":{"title":"Only this"}
                }))?,
            )
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let grant = |enabled| Change {
            target: id.clone(),
            revision: 1,
            person: "bea".into(),
            enabled,
            ..Default::default()
        };
        db.change(App::Notes, "alex", "grant", grant(true)).unwrap();
        db.save(&core)?;
        for after in [false, true] {
            let mut db = Workspace::open(&core)?;
            db.change(App::Notes, "alex", "grant", grant(false))
                .unwrap();
            FAIL_AFTER_RENAME.set(Some(after));
            let error = db.save(&core).unwrap_err();
            assert_eq!(error.is::<Published>(), after);
            assert_eq!(
                Workspace::open(&core)?
                    .read(&core, App::Notes, "bea", &id, 0)
                    .is_err(),
                after
            );
            FAIL_AFTER_RENAME.set(Some(after));
            let error = core.suspend("bea", true).unwrap_err();
            assert_eq!(error.is::<Published>(), after);
            assert_eq!(core.active("bea"), !after);
        }
        drop(core);
        assert!(!Core::open(&root)?.active("bea"));
        Ok(())
    }

    #[test]
    fn legacy_membership_upgrades_to_spaces_without_opening_restricted_apps() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("House", "jamie", &token()?)?;
        core.member("alex", &token()?, false)?;
        drop(core);
        let path = root.join(STATE_FILE);
        let mut state: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        for field in ["spaces", "app_spaces", "space_names", "space_managers"] {
            state.as_object_mut().unwrap().remove(field);
        }
        state["groups"] = json!({"Family":["jamie","alex"],"Parents":["jamie"]});
        state["app_groups"] = json!({"photos":"Parents"});
        fs::write(&path, serde_json::to_vec(&state)?)?;
        let mut core = Core::open(&root)?;
        assert!(!core.app_allowed("alex", App::Photos));
        assert_eq!(core.spaces("jamie", false)[1]["name"], "Jamie");
        core.edit_space("jamie", "Parents", "Adults", Some("Household bills"))?;
        core.space_member("jamie", "Parents", "alex", true)?;
        drop(core);
        let core = Core::open(&root)?;
        assert!(core.app_allowed("alex", App::Photos));
        assert_eq!(core.spaces("alex", false)[2]["name"], "Adults");
        assert_eq!(
            core.spaces("alex", false)[2]["description"],
            "Household bills"
        );
        Ok(())
    }

    #[test]
    fn existing_preview_uses_new_reader_and_keeps_accounts() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("store");
        Core::initialize(&root)?;
        let mut c = Core::open(&root)?;
        let pass = token()?;
        c.claim("Oak Hill", "alex", &pass)?;
        drop(c);
        let path = root.join(STATE_FILE);
        let mut state: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        for name in ["hostname", "daily_backup", "app_spaces"] {
            state.as_object_mut().unwrap().remove(name);
        }
        state["format"] = json!("hearth-core-1");
        fs::write(&path, serde_json::to_vec(&state)?)?;
        let c = Core::open(&root)?;
        c.authenticate("alex", &pass)?;
        assert_eq!(c.status("alex")?["hostname"], "oakhill");
        assert!(!c.daily());
        assert_eq!(c.state.format, FORMAT);
        Ok(())
    }
}
