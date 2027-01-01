//! Session and authorization boundary for the administration API.
#[path = "activity.rs"]
mod activity;
#[cfg(all(target_os="macos",feature="homebrew-mac"))]
#[path = "imports.rs"]
mod imports;
#[path = "auth.rs"]
mod auth;
#[path = "passkeys.rs"]
mod passkeys;
#[path = "schedule.rs"]
mod schedule;
#[path = "sessions.rs"]
mod sessions;
use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use hearth::core::{self, Core};
use hearth::system_accounts as native;
use hearth::workspace::{App, Change, Workspace};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

const SETUP: Duration = Duration::from_secs(30 * 60);

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    #[serde(skip)]
    pub(super) origin: Option<String>,
    #[serde(skip)]
    pub(super) public: bool,
    ticket: String,
    invitation: String,
    credential: Value,
    pub(super) authorization: Option<super::remote::OAuth>,
    spaces: Option<hearth::workspace::spaces::Request>,
    family: Option<hearth::workspace::family::Request>,
    reset_library: bool,
    subfolder: Option<String>,
    data_folder: Option<String>,
    meta_folder: Option<String>,
    subfolders: Option<std::collections::BTreeMap<App, String>>,
    pub(super) operation: String,
    session_id: String,
    minutes: Option<u32>,
    appearance: Option<hearth::appearance::Appearance>,
    user: String,
    password: String,
    current_password: String,
    hostname: Option<String>,
    space: Option<String>,
    name: String,
    enabled: Option<bool>,
    period: String,
    app: Option<App>,
    change: Option<Change>,
    warning: Option<u8>,
    id: Option<u64>,
}

pub enum Failure {
    Denied,
    Forbidden,
    Missing,
    Conflict,
    Precondition,
    Busy,
    Invalid(&'static str),
    #[cfg(target_os = "macos")]
    LibrarySetup(String),
    #[cfg(all(debug_assertions, target_os = "macos"))]
    DevNetwork {
        hostname: String,
        enabled: bool,
    },
    Uncertain,
    Internal,
}

impl From<anyhow::Error> for Failure {
    fn from(err: anyhow::Error) -> Self {
        hearth::diagnostics::write(
            "server",
            "WARN",
            format_args!("Core operation failed: {err:#}"),
        );
        if err.is::<core::Published>() {
            Self::Uncertain
        } else {
            Self::Internal
        }
    }
}
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        use Failure::*;
        match self {
            #[cfg(target_os="macos")]
            LibrarySetup(_) => (StatusCode::PRECONDITION_REQUIRED,"System permission is required for the Library folder."),
            #[cfg(all(debug_assertions, target_os = "macos"))]
            DevNetwork { .. } => (StatusCode::PRECONDITION_REQUIRED,"macOS authorization is required for LAN access."),
            Denied => (
                StatusCode::UNAUTHORIZED,
                "Check your credentials or reopen Sketos for a fresh setup link.",
            ),
            Forbidden => (StatusCode::FORBIDDEN, "Access denied."),
            Conflict => (
                StatusCode::CONFLICT,
                "This item changed. Keep your draft and reopen the latest revision.",
            ),
            Precondition => (
                StatusCode::PRECONDITION_FAILED,
                "This revision is out of date.",
            ),
            Missing => (StatusCode::NOT_FOUND, "Unknown Core operation."),
            Busy => (
                StatusCode::TOO_MANY_REQUESTS,
                "Too many sign-in attempts. Try again in a minute.",
            ),
            Invalid(msg) => (StatusCode::BAD_REQUEST, msg),
            Uncertain => (StatusCode::INTERNAL_SERVER_ERROR,
                "Change applied, but storage did not confirm it. Check the current state and verify again after restart."),
            Internal => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Operation failed. Check the server and available storage.",
            ),
        }
        .into_response()
    }
}

type Result<T> = std::result::Result<T, Failure>;
const REMOTE_ADMIN_LIMIT: Duration = Duration::from_secs(15 * 60);
struct Session {
    id: String,
    ip: Option<std::net::IpAddr>,
    user_agent: String,
    signed_in: u64,
    user: String,
    started: Instant,
    last_active: Instant,
    last_active_at: u64,
    public_rp: Option<String>,
    remote_admin: bool,
    keep_signed_in: bool,
    binding: Option<String>,
}
impl Session {
    fn touch(&mut self) {
        self.last_active = Instant::now();
        self.last_active_at = sessions::seconds();
    }
    fn add_admin_status(&self, result: &mut Value) {
        if self.remote_admin {
            result["remoteAdmin"] = json!(true);
            result["adminSecondsLeft"] = json!(REMOTE_ADMIN_LIMIT.as_secs().saturating_sub(self.started.elapsed().as_secs()));
        }
    }
    fn expired(&self, minutes: u32) -> bool {
        if self.remote_admin && self.started.elapsed() >= REMOTE_ADMIN_LIMIT {
            return true;
        }
        !self.keep_signed_in
            && minutes != 0
            && self.last_active.elapsed() >= Duration::from_secs(u64::from(minutes) * 60)
    }
}

struct Scope {
    session: String,
    app: App,
    object: Option<String>,
    write: bool,
    started: Instant,
}

fn resource_error(err: hearth::workspace::Error) -> Failure {
    use hearth::workspace::Error::*;
    match err {
        Denied => Failure::Forbidden,
        Conflict => Failure::Conflict,
        Invalid => Failure::Invalid("Check the item fields, size or selected action."),
        Full => Failure::Invalid("The preview resource limit has been reached."),
    }
}

pub struct Service {
    keys: passkeys::Keys,
    pub(super) remote: super::remote::Remote,
    pub(super) lan:super::lan_https::Setup,
    usage: hearth::workspace::StorageUsage,
    pub(super) cancel_work: std::collections::HashSet<String>,
    pub(super) photo_transfers: HashMap<String, Value>,
    pub(super) file_touch: HashMap<String, Instant>,
    pub(super) file_busy: std::collections::HashSet<String>,
    pub(super) file_streams: usize,
    pub(super) file_epoch: u64,
    pub(super) file_tickets: HashMap<String, super::file_api::Ticket>,
    pub(super) photo_pending: bool,
    pub(super) photo_policy: u64,
    pub(super) audiobook_import: Option<(usize, usize)>,
    pub(super) vault_progress: Option<(usize, usize)>,
    pub(super) photo_coverage: Value,
    pub(super) photo_scan: Value,
    pub(super) photo_scan_rate: activity::RateWindow,
    pub(super) photo_cleanup: Value,
    pub(super) photo_purge: Value,
    pub(super) photo_ticket_key: orion::aead::SecretKey,
    scopes: HashMap<String, Scope>,
    monitor: super::monitor::Monitor,
    pub(super) core: Core,
    setup: Option<String>,
    setup_issued: Instant,
    system: bool,
    sessions: sessions::Sessions,
    failures: auth::Throttle,
    schedule: schedule::Scheduler,
    pub(super) start: Instant,
    release: Value,
}

fn build_info() -> Option<Value> {
    let binary = std::env::current_exe().ok()?;
    let meta = std::fs::read(binary.parent()?.join("release.json")).ok()?;
    let data: Value = serde_json::from_slice(&meta).ok()?;
    Some(
        json!({"commit":data["commit"].as_str()?,"channel":data["channel"].as_str()?,
        "rollback":data["previous"].is_string()}),
    )
}

impl Service {
    pub fn new(core: Core, system: bool) -> anyhow::Result<Self> {
        anyhow::ensure!(
            core.system_accounts() == native::configured()
                || (core.admin().is_empty() && core.needs_claim()),
            "Server account mode must match the enrolled Core"
        );
        let setup = if core.needs_claim() {
            Some(core::token()?)
        } else {
            None
        };
        let sessions = sessions::Sessions::open(&core);
        Ok(Self {
            keys: Default::default(),
            remote: Default::default(),
            lan: Default::default(),
            monitor: super::monitor::Monitor::start(core.root().to_owned(), system),
            core,
            setup,
            setup_issued: Instant::now(),
            system,
            sessions,
            scopes: HashMap::new(),
            cancel_work: Default::default(),
            photo_transfers: HashMap::new(),
            file_touch: Default::default(),
            usage: Default::default(),
            file_busy: Default::default(),
            file_streams: 0,
            file_epoch: 0,
            file_tickets: Default::default(),
            photo_pending: true,
            photo_policy: 0,
            audiobook_import: None,
            vault_progress: None,
            photo_coverage: Value::Null,
            photo_scan: json!({"state":"idle"}),
            photo_scan_rate: Default::default(),
            photo_cleanup: json!({"state":"idle"}),
            photo_purge: json!({"state":"idle"}),
            photo_ticket_key: orion::aead::SecretKey::generate()?,
            failures: auth::Throttle::default(),
            schedule: schedule::Scheduler::default(),
            start: Instant::now(),
            release: if cfg!(all(target_os = "macos", feature = "homebrew-mac")) {
                json!({"channel":"Homebrew", "commit":option_env!("HEARTH_BUILD_COMMIT").unwrap_or("Local build")})
            } else if system {
                json!({"channel":"Mac app", "commit":option_env!("HEARTH_BUILD_COMMIT").unwrap_or("Local build")})
            } else {
                build_info().unwrap_or(Value::Null)
            },
        })
    }
    /// Source builds use a private file. Only the ordinary console URL may
    /// appear in logs, shell arguments or the automated browser launch.
    pub fn prepare_link(&self, url: &str) -> anyhow::Result<bool> {
        use std::io::Write;
        let Some(secret) = &self.setup else {
            self.clear_link()?;
            return Ok(false);
        };
        let dir = self.core.root();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let m = dir.symlink_metadata()?;
            anyhow::ensure!(
                m.uid() == rustix::process::geteuid().as_raw() && m.mode() & 0o077 == 0,
                "enrollment requires an owner-only Core directory"
            );
        }
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        writeln!(file, "{url}#{secret}")?;
        file.as_file().sync_all()?;
        file.persist(dir.join("setup-link"))?;
        Ok(true)
    }

    fn refresh_label(&self) {
        #[cfg(target_os = "macos")]
        if self.system && super::machine::label(self.core.name()).is_err() {
            hearth::diagnostics::write(
                "server",
                "WARN",
                format_args!("Could not refresh menu label"),
            );
        }
    }
    fn clear_link(&self) -> anyhow::Result<()> {
        if self.system {
            #[cfg(target_os = "macos")]
            super::machine::clear()?;
            return Ok(());
        }
        match std::fs::remove_file(self.core.root().join("setup-link")) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    pub(super) fn sync_accounts(&mut self) -> Result<()> {
        if self.core.system_accounts() {
            let result =
                native::request("directory", "", "").and_then(|d| self.core.sync_system(d, None));
            if result.is_err() {
                self.sessions.clear();
                self.scopes.clear();
                return Err(Failure::Denied);
            }
            self.sessions.retain(|_, s| self.core.active(&s.user));
            self.expire();
        }
        Ok(())
    }
    pub fn maintenance(&mut self) {
        let _ = self.sync_accounts();
        self.expire();
        let _ = self.sessions.persist();
        if !self.system && self.setup.is_some() && self.setup_issued.elapsed() >= SETUP {
            self.setup = None;
            let _ = self.clear_link();
        }
        if let Err(error) = Workspace::retry_storage_cleanup(&self.core) {
            hearth::diagnostics::write(
                "storage",
                "WARN",
                format_args!("Source folder cleanup deferred: {error:#}"),
            );
        }
        self.schedule.tick(&mut self.core, core::now());
    }

    fn verify(&mut self, user: &str, password: &str, reauth: bool) -> Result<()> {
        let id = if core::valid_id(user) { user } else { "" };
        let now = Instant::now();
        if !self.failures.permit(id, now) {
            return Err(Failure::Busy);
        }
        let accepted = !id.is_empty()
            && !password.is_empty()
            && password.len() <= 128
            && if native::configured() {
                native::request("login", id, password).is_ok_and(|d| {
                    self.core
                        .system_uid(id)
                        .is_some_and(|uid| d.users.get(id) == Some(&uid))
                })
            } else {
                self.core.authenticate(id, password).is_ok()
            };
        if !accepted {
            self.failures.failed(id, now);
            return Err(if reauth {
                Failure::Forbidden
            } else {
                Failure::Denied
            });
        }
        self.failures.clear(id);
        Ok(())
    }

    fn revoke(&mut self, user: &str, keep: Option<&str>) {
        let keep = keep.map(sessions::digest);
        self.sessions
            .retain(|key, s| s.user != user || Some(key.as_str()) == keep.as_deref());
        self.expire();
    }

    fn account_result(&mut self, user: &str, result: anyhow::Result<()>) -> Result<()> {
        if published(&result) {
            self.revoke(user, None);
            self.failures.clear(user);
        }
        result.map_err(directory_error)
    }

    fn setup_allowed(&self, bearer: &str) -> bool {
        self.setup_issued.elapsed() < SETUP && self.setup.as_deref() == Some(bearer)
    }

    #[cfg(target_os = "macos")]
    pub fn publish_setup(&mut self, initial: bool) -> anyhow::Result<bool> {
        if initial {
            self.refresh_label();
        }
        if self.setup.is_none() {
            super::machine::clear()?;
            return Ok(false);
        }
        // A machine might boot hours before anyone opens the menu. Never
        // extend the life of an old key, replace it with fresh randomness.
        if initial || self.setup_issued.elapsed() >= SETUP {
            let next = core::token()?;
            super::machine::publish(&next)?;
            self.setup = Some(next);
            self.setup_issued = Instant::now();
        }
        Ok(true)
    }

    fn issue(&mut self, user: String) -> Result<Value> {
        self.issue_for(user, None)
    }
    fn issue_for(&mut self, user: String, public_rp: Option<String>) -> Result<Value> {
        self.issue_session(user, public_rp, false)
    }

    fn issue_session(&mut self, user: String, public_rp: Option<String>, remote_admin: bool) -> Result<Value> {
        if remote_admin != (user == self.core.admin() && public_rp.is_some()) {
            return Err(Failure::Forbidden);
        }
        let key = core::token()?;
        if self.sessions.len() >= 128
            && let Some(oldest) = self
                .sessions
                .iter()
                .min_by_key(|(_, s)| s.started)
                .map(|(key, _)| key.clone())
        {
            self.sessions.remove_digest(&oldest);
        }
        self.sessions.insert(
            key.clone(),
            Session {
                id: core::token()?,
                ip: None,
                user_agent: String::new(),
                signed_in: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs(),
                binding: self.core.session_binding(&user),
                user,
                started: Instant::now(),
                last_active: Instant::now(),
                last_active_at: sessions::seconds(),
                public_rp,
                remote_admin,
                keep_signed_in: false,
            },
        );
        self.sessions.persist()?;
        let mut result = json!({"token":key});
        self.sessions.get(&key).ok_or(Failure::Denied)?.add_admin_status(&mut result);
        Ok(result)
    }

    fn revoke_app(&mut self, app: App) {
        self.scopes.retain(|_, s| s.app != app);
    }

    fn expire(&mut self) {
        let minutes = self.core.logout_minutes();
        self.sessions.retain(|_, s| !s.expired(minutes));
        self.scopes.retain(|_, s| {
            self.sessions.contains_key(&s.session)
                && s.started.elapsed() < Duration::from_secs(1800)
        });
    }
    fn launch(
        &mut self,
        session: &str,
        app: App,
        object: Option<String>,
        write: bool,
    ) -> Result<Value> {
        if self.scopes.len() >= 512 {
            return Err(Failure::Busy);
        }
        let key = core::token()?;
        self.scopes.insert(
            key.clone(),
            Scope {
                app,
                session: session.to_owned(),
                object,
                write,
                started: Instant::now(),
            },
        );
        Ok(json!({"token":key}))
    }
    fn access(&self, key: &str, object: Option<&str>) -> Result<(String, App, bool, String)> {
        let s = self
            .scopes
            .get(key)
            .filter(|s| s.object.as_deref() == object)
            .ok_or(Failure::Denied)?;
        let owner = self
            .sessions
            .get(&s.session)
            .filter(|v| self.core.active(&v.user) && !v.expired(self.core.logout_minutes()))
            .ok_or(Failure::Denied)?;
        Ok((owner.user.clone(), s.app, s.write, s.session.clone()))
    }
    pub(super) fn finance_user(&mut self, key: &str) -> Result<(String, bool, String)> {
        self.expire();
        let (user, app, _, session) = self.access(key, None)?;
        if app != App::Finances
            || self.sessions.get(&session).is_none_or(|s| s.public_rp.is_some())
            || !self.core.app_allowed(&user, app)
            || !Workspace::app_enabled(&self.core, app)?
        {
            return Err(Failure::Forbidden);
        }
        Ok((user.clone(), user == self.core.admin(), sessions::digest(&session)))
    }
    fn app_call(&mut self, action: &str, key: &str, p: Change) -> Result<Value> {
        use Failure::*;
        let (user, app, _, session) = self.access(key, None)?;
        let mut db = Workspace::open(&self.core)?;
        if matches!(app, App::Music | App::Photos | App::Audiobooks | App::Finances)
            || !db.enabled.contains(&app)
            || !self.core.app_allowed(&user, app)
        {
            return Err(Forbidden);
        }
        // Files may also surface Notes. Limit only this read view, never persist it.
        if app == App::Files
            && matches!(action, "items" | "read")
            && !self.core.app_allowed(&user, App::Notes)
        {
            db.enabled.remove(&App::Notes);
        }
        match action {
            "items" => Ok(db.list(app, &user)),
            "read" => db
                .read(&self.core, app, &user, &p.target, p.revision)
                .map_err(resource_error),
            "link" | "unlink" => {
                if app != App::Notes || db.note(&user, &p.target).is_err() {
                    return Err(Forbidden);
                }
                self.scopes
                    .retain(|_, s| s.object.as_deref() != Some(&p.target));
                if action == "unlink" {
                    return Ok(json!({}));
                }
                self.launch(&session, app, Some(p.target), p.enabled)
            }
            "save" | "archive" | "grant" | "complete" => {
                if action == "grant" && p.enabled && !self.core.active(&p.person) {
                    return Err(Invalid("Choose an active household username."));
                }
                if let Some(data) = &p.data
                    && app == App::Tasks
                    && !data.field("assignee").is_empty()
                    && !self.core.active(data.field("assignee"))
                {
                    return Err(Invalid("Choose an active assignee."));
                }
                let id = p.target.clone();
                let result = db.change(app, &user, action, p).map_err(resource_error)?;
                let saved = db.save(&self.core);
                if action == "archive" && published(&saved) {
                    self.scopes.retain(|_, s| s.object.as_deref() != Some(&id));
                }
                saved?;
                Ok(result)
            }
            _ => Err(Missing),
        }
    }

    /// A short-lived, single-resource grant for an independent local HTTP client.
    pub fn note_http(
        &mut self,
        key: &str,
        id: &str,
        metadata: bool,
        write: Option<(&str, String)>,
    ) -> Result<(String, usize)> {
        use Failure::*;
        self.core.check_identity()?;
        self.expire();
        self.sync_accounts()?;
        let (user, app, can_write, _) = self.access(key, Some(id))?;
        if app != App::Notes || !self.core.app_allowed(&user, app) {
            return Err(Forbidden);
        }
        let mut db = Workspace::open(&self.core)?;
        let (old, revision) = db.note(&user, id).map_err(|_| Forbidden)?;
        let Some((etag, body)) = write else {
            if metadata {
                // Title has no control characters. JSON string quoting is also
                // valid for this restricted Turtle literal.
                let title = serde_json::to_string(&old.title).map_err(|_| Internal)?;
                let rdf = format!(
                    "<{}{id}> a <http://www.w3.org/ns/ldp#NonRDFSource> ;\n    <http://purl.org/dc/terms/title> {title} ;\n    <http://purl.org/dc/terms/format> \"text/markdown\" .\n",
                    "/resources/"
                );
                return Ok((rdf, revision));
            }
            return Ok((old.body.clone(), revision));
        };
        if !can_write {
            return Err(Forbidden);
        }
        if etag != format!("\"{revision}\"") {
            return Err(Precondition);
        }
        let mut data = old.clone();
        data.body = body;
        let change = Change {
            target: id.into(),
            op: core::token()?,
            revision,
            data: Some(data),
            ..Default::default()
        };
        db.change(app, &user, "save", change)
            .map_err(resource_error)?;
        db.save(&self.core)?;
        Ok((String::new(), revision + 1))
    }

    pub fn record_client(&mut self, token: &str, ip: std::net::IpAddr, agent: &str) {
        if let Some(session) = self.sessions.get_mut(token) {
            session.ip = Some(ip);
            session.user_agent = agent.chars().take(256).collect();
        }
        if self.sessions.persist().is_err() {
            hearth::diagnostics::write(
                "server",
                "WARN",
                format_args!("Could not update session details."),
            );
        }
    }
    pub(super) fn file_recipient(&self, person: &str) -> bool {
        self.core.active(person)
    }
    pub(super) fn prepare_music_folder(&self, user: &str) -> Result<()> {
        Workspace::open_filesystem(&self.core)?.family_root(&self.core, user)?;
        Ok(())
    }
    pub(super) fn family_upload_allowed(&self, user: &str) -> bool {
        self.core.app_allowed(user, App::Music)
            && self.core.space_applies("Family", App::Music)
            && hearth::workspace::family::allowed(&self.core, user)
    }
    pub(super) fn audiobooks_allowed(&self, key: &str) -> bool {
        self.access(key, None).is_ok_and(|(user, app, _, _)| {
            app == App::Audiobooks
                && self.core.app_allowed(&user, app)
                && self.core.space_applies("Family", app)
                && hearth::workspace::family::allowed(&self.core, &user)
                && Workspace::app_enabled(&self.core, app).unwrap_or(false)
                && self
                    .scopes
                    .get(key)
                    .is_some_and(|s| s.started.elapsed() < Duration::from_secs(1800))
        })
    }
    pub(super) fn audiobooks_catalog(
        &mut self,
        key: &str,
    ) -> Result<(
        hearth::workspace::large_files::Catalog,
        hearth::workspace::large_files::Actor,
    )> {
        self.expire();
        let (user, _, _, _) = self.access(key, None)?;
        if !self.audiobooks_allowed(key) {
            return Err(Failure::Forbidden);
        }
        let admin = self.core.admin() == user;
        Ok((
            hearth::workspace::large_files::Catalog::open(&self.core)?,
            hearth::workspace::large_files::Actor { user, admin },
        ))
    }
    pub(super) fn music_allowed(&self, key: &str, personal: bool) -> bool {
        self.access(key, None).is_ok_and(|(user, app, _, session)| {
            app == App::Music
                && self.core.app_allowed(&user, app)
                && (personal
                    || (self.core.space_applies("Family", app)
                        && hearth::workspace::family::allowed(&self.core, &user)))
                && self.file_actor(&session).is_ok()
                && self
                    .scopes
                    .get(key)
                    .is_some_and(|s| s.started.elapsed() < Duration::from_secs(1800))
        })
    }
    pub(super) fn music_catalog(
        &mut self,
        key: &str,
        personal: bool,
        metadata_only: bool,
    ) -> Result<(
        hearth::workspace::large_files::Catalog,
        hearth::workspace::large_files::Actor,
    )> {
        self.expire();
        let (_, _, _, session) = self.access(key, None)?;
        if !self.music_allowed(key, personal) {
            return Err(Failure::Forbidden);
        }
        if metadata_only {
            let actor = self.file_actor(&session)?;
            let catalog = hearth::workspace::large_files::Catalog::open_metadata(&self.core)?;
            if !catalog.enabled()? {
                return Err(Failure::Forbidden);
            }
            return Ok((catalog, actor));
        }
        self.file_catalog(&session)
    }
    pub(super) fn file_actor(&self, bearer: &str) -> Result<hearth::workspace::large_files::Actor> {
        let user = if let Some(session) = self.sessions.get(bearer) {
            if session.expired(self.core.logout_minutes()) {
                return Err(Failure::Denied);
            }
            session.user.clone()
        } else {
            let scope = self.scopes.get(bearer).ok_or(Failure::Denied)?;
            if scope.app != App::Files
                || scope.object.is_some()
                || scope.started.elapsed() >= Duration::from_secs(1800)
            {
                return Err(Failure::Forbidden);
            }
            let session = self.sessions.get(&scope.session).ok_or(Failure::Denied)?;
            if session.expired(self.core.logout_minutes()) {
                return Err(Failure::Denied);
            }
            session.user.clone()
        };
        if !self.core.active(&user) || !self.core.app_allowed(&user, App::Files) {
            return Err(Failure::Forbidden);
        }
        Ok(hearth::workspace::large_files::Actor {
            admin: self.core.admin() == user,
            user,
        })
    }
    pub(super) fn family_access(&self, token: &str) -> bool {
        self.core.space_applies("Family", App::Files)
            && self
                .file_actor(token)
                .is_ok_and(|a| hearth::workspace::family::allowed(&self.core, &a.user))
    }
    pub(super) fn family_file(
        &self,
        user: &str,
        folder: &str,
        name: &str,
    ) -> anyhow::Result<std::fs::File> {
        Workspace::open_filesystem(&self.core)?.family_file(&self.core, user, folder, name)
    }
    pub(super) fn prepare_family_photos(&self, user: &str) -> anyhow::Result<Value> {
        let _folder = hearth::workspace::photos::Catalog::family_library_root(&self.core, user)?;
        Ok(
            json!({"scope":"family","relative_path":hearth::workspace::photos::Catalog::family_library_path(),"imports_available":false}),
        )
    }
    pub(super) fn shared_photos(&self, user: &str) -> bool {
        hearth::workspace::family::allowed(&self.core, user)
            && self.core.space_applies("Family", App::Photos)
            && self.core.app_allowed(user, App::Photos)
    }
    pub(super) fn photo_jobs_allowed(&self, owner: Option<&str>) -> bool {
        let admin = self.core.admin();
        !admin.is_empty()
            && owner.is_none_or(|user| user == admin)
            && self.core.active(admin)
            && self.shared_photos(admin)
            && Workspace::app_enabled(&self.core, App::Photos).unwrap_or(false)
    }
    pub(super) fn photo_purge_allowed(&self, owner: &str, shared: bool) -> bool {
        self.core.active(owner) && self.core.app_allowed(owner,App::Photos)
            && Workspace::app_enabled(&self.core,App::Photos).unwrap_or(false)
            && (!shared || (owner==self.core.admin() && self.shared_photos(owner)))
    }
    pub(super) fn photos_catalog(&self) -> anyhow::Result<hearth::workspace::photos::Catalog> {
        hearth::workspace::photos::Catalog::open(&self.core)
    }
    pub(super) fn photos_identity(
        &self,
        bearer: &str,
    ) -> Result<hearth::workspace::large_files::Actor> {
        self.core.check_identity()?;
        let user = if let Some(session) = self.sessions.get(bearer) {
            if session.expired(self.core.logout_minutes()) {
                return Err(Failure::Denied);
            }
            session.user.clone()
        } else {
            let scope = self.scopes.get(bearer).ok_or(Failure::Denied)?;
            if scope.app != App::Photos
                || scope.object.is_some()
                || scope.started.elapsed() >= Duration::from_secs(1800)
            {
                return Err(Failure::Forbidden);
            }
            let session = self.sessions.get(&scope.session).ok_or(Failure::Denied)?;
            if session.expired(self.core.logout_minutes()) {
                return Err(Failure::Denied);
            }
            session.user.clone()
        };
        if !self.core.active(&user) || !self.core.app_allowed(&user, App::Photos) {
            return Err(Failure::Forbidden);
        }
        Ok(hearth::workspace::large_files::Actor {
            admin: self.core.admin() == user,
            user,
        })
    }
    pub(super) fn photos_actor(
        &self,
        bearer: &str,
    ) -> Result<hearth::workspace::large_files::Actor> {
        let actor = self.photos_identity(bearer)?;
        if !Workspace::app_enabled(&self.core, App::Photos)? {
            return Err(Failure::Forbidden);
        }
        Ok(actor)
    }
    pub(super) fn file_catalog(
        &mut self,
        bearer: &str,
    ) -> Result<(
        hearth::workspace::large_files::Catalog,
        hearth::workspace::large_files::Actor,
    )> {
        self.core.check_identity()?;
        self.expire();
        let actor = self.file_actor(bearer)?;
        let catalog = hearth::workspace::large_files::Catalog::open(&self.core)?;
        if !catalog.enabled()? {
            return Err(Failure::Forbidden);
        }
        Ok((catalog, actor))
    }
    fn credential_session(&self, key: &str) -> Option<&Session> {
        self.sessions.get(key).or_else(|| {
            self.scopes.get(key).and_then(|scope| self.sessions.get(&scope.session))
        })
    }
    pub(super) fn remote_admin_credential(&self, key: &str) -> bool {
        self.credential_session(key).is_some_and(|s| s.remote_admin)
    }
    pub(super) fn public_admin(&self, key: &str) -> bool {
        self.sessions.get(key).is_some_and(|s| s.remote_admin) && self.public_session(key)
    }
    pub(super) fn public_session(&self, key: &str) -> bool {
        self.credential_session(key).is_some_and(|s| {
            s.public_rp.as_deref() == Some(self.remote.hostname())
                && !s.expired(self.core.logout_minutes()) && self.core.active(&s.user)
                && s.remote_admin == (s.user == self.core.admin())
                && (!s.remote_admin || (s.binding.is_some() && s.binding == self.core.session_binding(&s.user)))
        })
    }

    pub(super) fn member_request(&self, action: &str, key: &str, p: &Input) -> bool {
        if self.core.needs_claim() || self.core.system_accounts() { return false; }
        match action {
            "passkey-login" | "passkey-finish" | "passkey-unlock" => true,
            "passkey-register" => !p.invitation.is_empty(),
            "browser-session" => true, // 401 for stale or local cookies
            "login" | "account-mode" | "claim" | "setup" | "dev-network" | "remote"
            | "local-https" | "change-password" => false,
            _ => !action.starts_with("passkey-") && self.public_session(key),
        }
    }

    pub fn call(&mut self, action: &str, bearer: &str, p: Input) -> Result<Value> {
        let result = self.call_inner(action, bearer, p);
        self.sessions.persist()?;
        result
    }
    fn call_inner(&mut self, action: &str, bearer: &str, p: Input) -> Result<Value> {
        use Failure::*;
        self.core.check_identity()?;
        self.expire();
        if !p.public && self.remote_admin_credential(bearer) {return Err(Forbidden);}
        if action.starts_with("passkey-"){return self.passkey(action,bearer,p)}
        if action == "account-mode" {
            return Ok(json!({"system":native::configured()}));
        }
        if self.core.system_accounts()
            && (action == "login"
                || self.sessions.contains_key(bearer)
                || self.scopes.contains_key(bearer))
        {
            self.sync_accounts()?;
            if matches!(action, "change-password" | "reset-password" | "set-access") {
                return Err(Forbidden);
            }
        }
        if action == "spaces" {
            let (user, app, _, _) = self.access(bearer, None)?;
            if app != App::Files || !self.core.app_allowed(&user, app) {
                return Err(Forbidden);
            }
            let req = p.spaces.ok_or(Invalid("Choose a Space operation."))?;
            return req.run(&Workspace::open_filesystem(&self.core)?, &self.core, &user)
                .map_err(|_| Invalid("Could not complete the Space operation. Check access, refresh Files and verify Originals is available."));
        }
        if action == "family" {
            let (user, app, _, _) = self.access(bearer, None)?;
            if !self.core.space_applies("Family", app)
                || !hearth::workspace::family::allowed(&self.core, &user)
            {
                return Err(Forbidden);
            }
            let request = p.family.ok_or(Invalid("Choose a file operation."))?;
            let workspace = Workspace::open_filesystem(&self.core)?;
            return request.run(&workspace,&self.core,&user,app)
                .map_err(|_| Invalid("Could not access this file. Refresh to check for changes, name conflicts or unavailable storage."));
        }
        if matches!(
            action,
            "items" | "read" | "save-item" | "archive" | "grant" | "complete" | "link" | "unlink"
        ) {
            let op = if action == "save-item" {
                "save"
            } else {
                action
            };
            return self.app_call(op, bearer, p.change.unwrap_or_default());
        }
        if action == "setup" || action == "claim" {
            if !self.setup_allowed(bearer) {
                return Err(Denied);
            }
            if action == "setup" {
                return Ok(json!({"admin":self.core.admin(),"system":native::configured()}));
            }
            if self.core.admin().is_empty()
                && (!core::valid_id(&p.user) || !core::valid_label(&p.name))
            {
                return Err(Invalid(
                    "Choose a server name and a lowercase username beginning with a letter.",
                ));
            }
            validate_hostname(p.hostname.as_deref())?;
            let saved = if native::configured() {
                let now = Instant::now();
                if !self.failures.permit(&p.user, now) {
                    return Err(Busy);
                }
                let directory = native::request("login", &p.user, &p.password).map_err(|_| {
                    self.failures.failed(&p.user, now);
                    Denied
                })?;
                self.core
                    .sync_system(directory, Some((&p.name, &p.user, p.hostname.as_deref())))
            } else {
                password_length(&p.password)?;
                self.core
                    .claim_with_host(&p.name, &p.user, &p.password, p.hostname.as_deref())
            };
            if published(&saved) {
                self.setup = None;
                self.refresh_label();
                if self.clear_link().is_err() {
                    hearth::diagnostics::write(
                        "server",
                        "WARN",
                        format_args!("Could not remove invalidated enrollment file"),
                    );
                }
            }
            saved?;
            return self.issue(self.core.admin().into());
        }
        if action == "login" {
            if let Err(error) = self.verify(&p.user, &p.password, false) {
                hearth::diagnostics::write("server", "WARN", format_args!("Sign-in rejected"));
                return Err(error);
            }
            let user = p.user.clone();
            let issued = self.issue(p.user)?;
            hearth::diagnostics::write("server", "INFO", format_args!("{user} signed in"));
            return Ok(issued);
        }
        let user = self.sessions.get(bearer).ok_or(Denied)?.user.clone();
        if !self.core.active(&user) {
            return Err(Denied);
        }
        let session = self.sessions.get(bearer).ok_or(Denied)?;
        if action == "browser-session" {
            let mut result = json!({"token":bearer});
            session.add_admin_status(&mut result);
            return Ok(result);
        }
        if session.remote_admin && matches!(action, "keep-session" | "change-password"
            | "revoke-others" | "revoke-session" | "sessions") {
            return Err(Forbidden);
        }
        if matches!(action, "session-activity" | "keep-session") {
            let current = self.sessions.get_mut(bearer).ok_or(Denied)?;
            if action == "keep-session" {
                current.keep_signed_in = p.enabled.ok_or(Invalid("Choose a session setting."))?;
            }
            current.touch();
            return Ok(json!({"keepSignedIn":current.keep_signed_in}));
        }
        if action == "space-directory" {
            let req = p.spaces.ok_or(Invalid("Choose a Space operation."))?;
            let affected = req.affected_user().map(str::to_owned);
            let result = req.account(&mut self.core, &user);
            if result.is_ok() {
                self.photo_policy = self.photo_policy.wrapping_add(1);
            }
            if let Some(target) = affected
                && result.is_ok()
            {
                self.scopes.retain(|_, scope| {
                    self.sessions
                        .get(&scope.session)
                        .is_some_and(|s| s.user != target)
                });
            }
            return result
                .map_err(|_| Invalid("Check the Space name, username and manager access."));
        }
        if action == "sessions" {
            let mut sessions: Vec<Value> = self
                .sessions
                .iter()
                .filter(|(_, session)| session.user == user)
                .map(|(token, session)| {
                    json!({
                        "id":session.id,"current":token == &sessions::digest(bearer),"ip":session.ip,
                        "user_agent":session.user_agent,"signed_in":session.signed_in
                    })
                })
                .collect();
            sessions.sort_by_key(|session| {
                (
                    !session["current"].as_bool().unwrap_or(false),
                    session["signed_in"].as_u64(),
                )
            });
            return Ok(json!({"sessions":sessions}));
        }
        if action == "revoke-session" {
            let token = self
                .sessions
                .iter()
                .find(|(_, session)| session.user == user && session.id == p.session_id)
                .map(|(token, _)| token.clone())
                .ok_or(Missing)?;
            if token == sessions::digest(bearer) {
                return Err(Invalid("Use Sign out to end this session."));
            }
            self.core.event(format!("Session ended for {user}"))?;
            self.sessions.remove_digest(&token);
            self.expire();
            return Ok(json!({}));
        }
        if action == "appearance" {
            if !p.user.is_empty() {
                return Err(Forbidden);
            }
            let settings = p
                .appearance
                .ok_or(Invalid("Select a color and a density."))?;
            self.core.save_appearance(&user, settings)?;
            return Ok(json!(settings));
        }
        if action == "logout" {
            self.sessions.remove(bearer);
            self.expire();
            hearth::diagnostics::write("server", "INFO", format_args!("{user} signed out"));
            return Ok(json!({}));
        }
        if action == "revoke-others" {
            self.verify(&user, &p.current_password, true)?;
            self.revoke(&user, Some(bearer));
            self.core
                .event(format!("Other sessions ended for {user}"))?;
            return Ok(json!({}));
        }
        if action == "change-password" {
            password_length(&p.password)?;
            self.verify(&user, &p.current_password, true)?;
            if p.current_password == p.password {
                return Err(Invalid("Choose a different password."));
            }
            let saved = self.core.rotate(&user, &p.current_password, &p.password);
            self.account_result(&user, saved)?;
            return Ok(json!({}));
        }
        if action == "launch" {
            let app = p.app.ok_or(Invalid("Choose an application."))?;
            if (p.public && app == App::Finances) || !self.core.app_allowed(&user, app) || !Workspace::app_enabled(&self.core, app)? {
                return Err(Forbidden);
            }
            let opened = self.launch(bearer, app, None, false)?;
            hearth::diagnostics::write("server", "INFO", format_args!("{user} opened {app:?}"));
            return Ok(opened);
        }
        if action == "status" {
            let mut result = self.core.status(&user)?;
            session.add_admin_status(&mut result);
            result["systemAccounts"] = json!(self.core.system_accounts());
            result["logoutMinutes"] = json!(self.core.logout_minutes());
            result["keepSignedIn"] = json!(self.sessions.get(bearer).ok_or(Denied)?.keep_signed_in);
            result["familySharing"] = json!(self.core.family_sharing());
            result["family"] = json!(hearth::workspace::family::allowed(&self.core, &user));
            result["notesLibrary"] = json!(!hearth::workspace::family::individual_owners());
            match self.core.appearance(&user) {
                Ok(prefs) => result["appearance"] = json!(prefs),
                Err(_) => result["appearanceError"] = json!(true),
            }
            match Workspace::open_filesystem(&self.core) {
                Ok(workspace) => {
                    result["apps"] = json!(
                        workspace
                            .enabled
                            .iter()
                            .filter(|a| !(p.public && **a == App::Finances) && self.core.app_allowed(&user, **a))
                            .collect::<Vec<_>>()
                    );
                    if user == self.core.admin() {
                        result["disabled"] = json!(workspace.disabled);
                    }
                }
                Err(error) => {
                    hearth::diagnostics::write(
                        "storage",
                        "WARN",
                        format_args!("Workspace unavailable: {error:#}"),
                    );
                    result["appError"] = json!(true)
                }
            }
            result["sessions"] = json!(self.sessions.values().filter(|s| s.user == user).count());
            if user == self.core.admin() {
                if !session.remote_admin {
                    result["remote"] = self.remote.status();
                    result["httpsSetup"] = self.lan.status();
                    result["schedule"] = self.schedule.status(&self.core);
                    result["bundles"] = json!(self.core.bundles().ok());
                }
                result["uptime"] = json!(self.start.elapsed().as_secs());
                result["os"] = json!(std::env::consts::OS);
                result["arch"] = json!(std::env::consts::ARCH);
                result["version"] = json!(option_env!("HEARTH_FORMULA_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")));
                result["release"] = self.release.clone();
            }
            return Ok(result);
        }
        if user != self.core.admin() {
            return Err(Forbidden);
        }
        // Remote administration is for routine monitoring and media management.
        // New privileged server operations stay private unless explicitly enabled.
        if session.remote_admin && !matches!(action, "performance" | "storage" | "rescan"
            | "storage-usage" | "measure-storage" | "operations" | "logs"
            | "set-photo-background" | "cancel-operation" | "resume-operation") {
            return Err(Forbidden);
        }
        if action == "local-https" {
            if (self.system || cfg!(all(target_os = "macos", feature = "homebrew-mac"))) && !matches!(p.operation.as_str(), "local" | "stop" | "status") {
                return Err(Forbidden);
            }
            if p.operation=="strict"{
                self.verify(&user,&p.current_password,true)?;
                let result=self.lan.configure_only(p.enabled.ok_or(Forbidden)?)?;
                self.sessions.retain(|key,_|key==&sessions::digest(bearer));
                self.scopes.clear();
                self.keys=Default::default();
                return Ok(result)
            }
            if matches!(p.operation.as_str(),"choose"|"begin") && p.hostname.as_deref().is_some_and(|h| h.trim().eq_ignore_ascii_case(self.remote.status()["hostname"].as_str().unwrap_or(""))) {
                return Err(Invalid("Use a separate name for the private setup page."));
            }
            return self.lan.command(&p.operation,p.hostname,p.enabled);
        }
        if action == "remote" {
            if p.operation=="configure" && p.hostname.as_deref().is_some_and(|h|h.trim().eq_ignore_ascii_case(self.lan.status()["name"].as_str().unwrap_or(""))){
                return Err(Invalid("Use a different name for the public tunnel."));
            }
            if p.operation == "status" { return Ok(self.remote.status()); }
            self.verify(&user, &p.current_password, true)?;
            if p.operation=="authorize" {return self.remote.authorize(p.hostname.as_deref());}
            if p.operation=="stop" {
                self.keys=Default::default();
                self.sessions.retain(|_, session| !session.remote_admin);
                self.expire();
            }
            if p.operation=="provision" {return Ok(json!({}));}
            return self.remote.change(&p.operation, p.hostname.as_deref().unwrap_or_default(), &p.name);
        }
        if matches!(p.app, Some(App::Files | App::Photos))
            && matches!(action, "set-app" | "remove-app" | "app-access")
        {
            self.file_epoch = self.file_epoch.wrapping_add(1);
        }
        #[cfg(all(debug_assertions, target_os = "macos"))]
        if action == "dev-network"
            && !self.system
            && std::env::var_os("HEARTH_DEV_ASSETS").as_deref() == Some(std::ffi::OsStr::new("1"))
        {
            validate_hostname(p.hostname.as_deref())?;
            return Err(DevNetwork {
                hostname: p.hostname.unwrap_or_else(|| "sketos".into()),
                enabled: p
                    .enabled
                    .ok_or(Invalid("Choose whether to enable LAN access."))?,
            });
        }
        match action {
            #[cfg(all(target_os="macos",feature="homebrew-mac"))]
            "drive-import" if !self.system => return self.drive_action(p),
            "storage-usage" => return Ok(self.usage.status()),
            "measure-storage" => return Ok(self.usage.start(&self.core)?),
            "operations" => return self.operations(),
            "set-photo-background" => {
                self.core.set_photo_background(p.enabled.ok_or(Invalid("Choose whether to run background photo generation."))?)?;
                return Ok(json!({"paused":self.core.photo_background_paused()}));
            }
            "logs" => {
                let mut result = hearth::diagnostics::snapshot();
                result["events"] = self.core.recent_events();
                return Ok(result);
            }
            "clear-logs" => {
                hearth::diagnostics::clear()?;
                return Ok(hearth::diagnostics::snapshot());
            }
            "cancel-operation" => return self.cancel_operation(&p.operation),
            "resume-operation" if p.operation.starts_with("drive-import:")=>{
                let id=p.operation.strip_prefix("drive-import:").ok_or(Failure::Missing)?;
                hearth::workspace::large_files::Catalog::open(&self.core)?.drive_import_resume(id)?;
                return Ok(json!({}));
            }
            "storage-plan" => {
                let mut report = Workspace::stored_storage_report(&self.core)?;
                report["individualOwners"] = json!(hearth::workspace::family::individual_owners());
                report["editable"] = json!(!self.system);
                return Ok(report);
            }
            "app-storage" | "configure-storage" if self.usage.running() => {
                return Err(Invalid(
                    "Wait for the storage measurement to finish or cancel it in Activity.",
                ));
            }
            "app-storage" => {
                self.usage = Default::default();
                if !self.file_busy.is_empty() || self.file_streams > 0 {
                    return Err(Invalid(
                        "Wait for active file transfers to finish before moving storage.",
                    ));
                }
                if self.system {
                    return Err(Invalid(
                        "The installed service uses its provisioned storage folder.",
                    ));
                }
                let app = p.app.ok_or(Invalid("Choose an application."))?;
                let folder = p
                    .subfolder
                    .as_deref()
                    .ok_or(Invalid("Choose a subfolder."))?;
                Workspace::open(&self.core)?.configure_app_folder(&self.core, app, folder)
                    .map_err(|error|{hearth::diagnostics::write("storage", "WARN", format_args!("App storage configuration failed: {error:#}"));Invalid("Could not confirm the app folder change. Check the relative folder and Originals storage.")})?;
                return Ok(json!({}));
            }
            "configure-storage" => {
                self.usage = Default::default();
                if !self.file_busy.is_empty() || self.file_streams > 0 {
                    return Err(Invalid(
                        "Wait for active file transfers to finish before moving storage.",
                    ));
                }
                if self.system {
                    return Err(Invalid(
                        "The installed service uses its provisioned storage folder.",
                    ));
                }
                let mut workspace = if p.reset_library {
                    Workspace::open_for_storage_reset(&self.core)?
                } else {
                    Workspace::open(&self.core)?
                };
                (if p.reset_library {workspace.reset_storage_plan(&self.core,p.data_folder.as_deref(),p.meta_folder.as_deref(),p.subfolders)} else {workspace.configure_storage_plan(&self.core,p.data_folder.as_deref(),p.meta_folder.as_deref(),p.subfolders)})
                    .map_err(|error| {hearth::diagnostics::write("server", "WARN", format_args!("Storage configuration failed: {error:#}"));
                        if error.chain().any(|cause|cause.downcast_ref::<std::io::Error>().is_some_and(|e|e.kind()==std::io::ErrorKind::PermissionDenied)) {
                            #[cfg(target_os="macos")]
                            if error.chain().any(|cause|cause.to_string()=="Library folder") {
                                return LibrarySetup(p.meta_folder.clone().unwrap_or_default());
                            }
                            Invalid("Folder access denied. Choose a folder writable by the server account.")
                        } else {Invalid("Could not confirm the storage change. Check the selected folders and reconnect any missing storage.")}})?;
                return Ok(json!({}));
            }
            "set-app" | "remove-app" | "install-app" => {
                let app = p.app.ok_or(Invalid("Choose an application."))?;
                let mut db = Workspace::open_filesystem(&self.core)?;
                let event = match action {
                    "remove-app" => {
                        if db.enabled.contains(&app) || !db.disabled.remove(&app) {
                            return Err(Invalid("Disable the installed app before removing it."));
                        }
                        "Removed"
                    }
                    "install-app" => {
                        if db.enabled.contains(&app) || !db.disabled.insert(app) {
                            return Err(Invalid("App is already installed."));
                        }
                        "Installed"
                    }
                    _ if p.enabled.ok_or(Invalid("Choose enable or disable."))? => {
                        db.disabled.remove(&app);
                        db.enabled.insert(app);
                        "Enabled"
                    }
                    _ => {
                        if !db.enabled.remove(&app) {
                            return Err(Invalid("App is not enabled."));
                        }
                        db.disabled.insert(app);
                        "Disabled"
                    }
                };
                let saved = db.save_app_states(&self.core);
                if published(&saved) {
                    self.revoke_app(app);
                }
                saved?;
                self.core
                    .event(format!("{event} {app:?}"))
                    .map_err(|_| Uncertain)?;
            }
            "app-access" => {
                let app = p.app.ok_or(Invalid("Choose an application."))?;
                let space = p.space.ok_or(Invalid("Choose a Space or all members."))?;
                let saved = self.core.restrict_app(app, &space);
                if published(&saved) {
                    self.revoke_app(app);
                }
                saved.map_err(directory_error)?;
            }
            "schedule-backup" => {
                self.core
                    .set_daily(p.enabled.ok_or(Invalid("Choose a schedule."))?)?;
                self.maintenance();
            }
            "bundle" => {
                if hearth::workspace::large_files::Catalog::stored_count(&self.core)? > 0 {
                    return Err(Invalid(
                        "Large files need a separate backup of the Library database and originals. Household archives do not include this catalog.",
                    ));
                }
                return Ok(json!({"id":self.core.bundle()?}));
            }
            "verify-bundle" => {
                return Ok(
                    json!({"count":self.core.check_bundle(p.id.ok_or(Invalid("Choose a backup."))?)?}),
                );
            }
            "performance" => {
                return self
                    .monitor
                    .view(&p.period)
                    .ok_or(Invalid("Unknown time range."));
            }
            "storage" | "rescan" => return Ok(self.monitor.inventory(action == "rescan")),
            "add-user" | "reset-password" => {
                password_length(&p.password)?;
                if !core::valid_id(&p.user) || p.user == self.core.admin() {
                    return Err(Invalid("Use a different lowercase username."));
                }
                if self.core.system_accounts() {
                    if action != "add-user" {
                        return Err(Forbidden);
                    }
                    self.verify(&user, &p.current_password, true)?;
                    let d = native::request("create", &p.user, &p.password).map_err(|_| {
                        Invalid("Could not create this server account. Check the server directory.")
                    })?;
                    self.core.sync_system(d, None)?;
                    return Ok(json!({}));
                }
                let reset = action == "reset-password";
                if reset {
                    self.verify(&user, &p.current_password, true)?;
                }
                let saved = self.core.member(&p.user, &p.password, reset);
                self.account_result(&p.user, saved)?;
            }
            "set-access" => {
                let enabled = p.enabled.ok_or(Invalid("Choose an access state."))?;
                let saved = self.core.suspend(&p.user, !enabled);
                self.account_result(&p.user, saved)?;
            }
            "set-auto-logout" => {
                let minutes = p
                    .minutes
                    .filter(|m| matches!(m, 0 | 10 | 30 | 120 | 720))
                    .ok_or(Invalid("Choose an auto-logout interval."))?;
                self.core.set_logout_minutes(minutes)?;
                self.sessions.get_mut(bearer).ok_or(Denied)?.touch();
            }
            "set-sharing" => {
                let saved = self
                    .core
                    .set_sharing(p.enabled.ok_or(Invalid("Choose a sharing setting."))?);
                if published(&saved) {
                    self.file_epoch = self.file_epoch.wrapping_add(1);
                    self.scopes.clear();
                }
                saved?;
            }
            "configure" => {
                let warning = p
                    .warning
                    .filter(|n| (1..=50).contains(n))
                    .ok_or(Invalid("Use a warning level of 1–50%."))?;
                if !core::valid_label(&p.name) {
                    return Err(Invalid("Enter a server name up to 64 bytes."));
                }
                validate_hostname(p.hostname.as_deref())?;
                let saved = self
                    .core
                    .configure_host(&p.name, warning, p.hostname.as_deref());
                if published(&saved) {
                    self.refresh_label();
                }
                saved?;
            }
            "check-storage" => self.core.check_storage()?,
            "backup" => return Ok(json!({"id":self.core.backup()?})),
            "verify" => self.core.verify(p.id.ok_or(Invalid("Choose a backup."))?)?,
            _ => return Err(Missing),
        }
        Ok(json!({}))
    }
}

fn published(result: &anyhow::Result<()>) -> bool {
    result.is_ok()
        || result
            .as_ref()
            .is_err_and(|err| err.is::<core::Published>())
}
fn validate_hostname(name: Option<&str>) -> Result<()> {
    if name.is_some_and(|s| !core::valid_hostname(s)) {
        return Err(Failure::Invalid(
            "Use a host label with lowercase letters, digits and interior hyphens, up to 63 characters.",
        ));
    }
    Ok(())
}

fn directory_error(err: anyhow::Error) -> Failure {
    match err.to_string().as_str() {
        "administrator protected"
        | "invalid member"
        | "unknown account"
        | "invalid or duplicate space"
        | "unknown space"
        | "unknown user"
        | "member needs a new password"
        | "directory limit reached" => Failure::Invalid(
            "Check the name, current access and directory limits. The administrator is protected.",
        ),
        _ => err.into(),
    }
}
fn password_length(value: &str) -> Result<()> {
    if !(12..=128).contains(&value.len()) {
        return Err(Failure::Invalid("Use a password of 12 to 128 bytes."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_admin_has_absolute_expiry_and_never_persists() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Home", "admin", &core::token()?)?;
        let mut svc = Service::new(core, false)?;
        let rp = Some("photos.example.org".to_owned());
        assert!(svc.issue_for("admin".into(), rp.clone()).is_err());
        let result = svc.issue_session("admin".into(), rp, true).ok().unwrap();
        let token = result["token"].as_str().unwrap();
        assert_eq!(result["remoteAdmin"], true);
        assert!(!sessions::Sessions::open(&svc.core).contains_key(token));
        assert!(svc.call("status", token, Input::default()).is_err());
        let session = svc.sessions.get_mut(token).unwrap();
        assert!(!session.expired(0));
        session.started -= REMOTE_ADMIN_LIMIT;
        session.touch();
        assert!(session.expired(0));
        svc.expire();
        assert!(!svc.sessions.contains_key(token));
        Ok(())
    }

    #[test]
    fn session_idle_default_activity_and_override() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Home", "admin", &core::token()?)?;
        core.member("sam", &core::token()?, false)?;
        assert_eq!(core.logout_minutes(), 720);
        let mut svc = Service::new(core, false)?;
        let admin = svc.issue("admin".into()).ok().unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let other = svc.issue("sam".into()).ok().unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let limit = |minutes| Input {
            minutes: Some(minutes),
            ..Default::default()
        };
        assert!(svc.call("set-auto-logout", &other, limit(0)).is_err());
        assert!(svc.call("set-auto-logout", &admin, limit(7)).is_err());
        for m in [30, 120, 720, 0, 10] {
            assert!(svc.call("set-auto-logout", &admin, limit(m)).is_ok());
        }
        assert!(
            svc.call(
                "keep-session",
                &admin,
                Input {
                    enabled: Some(true),
                    ..Default::default()
                }
            )
            .is_ok()
        );
        for s in svc.sessions.values_mut() {
            s.last_active -= Duration::from_secs(601);
        }
        svc.expire();
        assert!(svc.sessions.contains_key(&admin));
        assert!(!svc.sessions.contains_key(&other));
        assert!(
            svc.call(
                "keep-session",
                &admin,
                Input {
                    enabled: Some(false),
                    ..Default::default()
                }
            )
            .is_ok()
        );
        svc.sessions.get_mut(&admin).unwrap().last_active -= Duration::from_secs(550);
        assert!(
            svc.call("session-activity", &admin, Input::default())
                .is_ok()
        );
        assert!(!svc.sessions[&admin].expired(10));
        drop(svc);
        assert_eq!(Core::open(&root)?.logout_minutes(), 10);
        Ok(())
    }
    #[test]
    fn photos_scopes_follow_session_lifecycle_and_space_access() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Server", "owner", &core::token()?)?;
        core.member("alex", &core::token()?, false)?;
        let space = core.create_space("owner", "Restricted")?;
        core.space_member("owner", &space, "alex", true)?;
        core.restrict_app(App::Photos, &space)?;
        let mut workspace = Workspace::open(&core)?;
        workspace.enabled.insert(App::Photos);
        workspace.enabled.insert(App::Notes);
        workspace.save(&core)?;
        let mut service = Service::new(core, true)?;
        let session = service.issue("alex".into()).ok().unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let photos = service
            .launch(&session, App::Photos, None, false)
            .ok()
            .unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let notes = service
            .launch(&session, App::Notes, None, false)
            .ok()
            .unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(service.photos_actor(&session).ok().unwrap().user, "alex");
        assert_eq!(service.photos_actor(&photos).ok().unwrap().user, "alex");
        assert!(service.photos_actor(&notes).is_err());
        service.core.space_member("owner", &space, "alex", false)?;
        assert!(service.photos_actor(&session).is_err());
        assert!(service.photos_actor(&photos).is_err());
        service.core.space_member("owner", &space, "alex", true)?;
        let mut workspace = Workspace::open(&service.core)?;
        workspace.enabled.remove(&App::Photos);
        workspace.save(&service.core)?;
        assert!(service.photos_actor(&photos).is_err());
        workspace.enabled.insert(App::Photos);
        workspace.save(&service.core)?;
        service.sessions.remove(&session);
        assert!(service.photos_actor(&photos).is_err());
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn protected_library_requests_native_authorization_without_a_password() -> anyhow::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        if rustix::process::geteuid().as_raw() == 0 {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Server", "owner", &core::token()?)?;
        let mut service = Service::new(core, false)?;
        let token = service.issue("owner".into()).ok().unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let parent = tmp.path().join("protected");
        std::fs::create_dir(&parent)?;
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o500))?;
        let target = parent.join("Library");
        let result = service.call(
            "configure-storage",
            &token,
            Input {
                meta_folder: Some(target.to_string_lossy().into()),
                ..Default::default()
            },
        );
        std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        assert!(
            matches!(result,Err(Failure::LibrarySetup(path)) if path==target.to_string_lossy())
        );
        Ok(())
    }
    #[test]
    fn network_changes_require_the_administrator_and_exclude_installed_service()
    -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Server", "owner", &core::token()?)?;
        core.member("alex", &core::token()?, false)?;
        let mut service = Service::new(core, true)?;
        let owner = service.issue("owner".into()).ok().unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let member = service.issue("alex".into()).ok().unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(matches!(
            service.call("dev-network", "", Input::default()),
            Err(Failure::Denied)
        ));
        assert!(matches!(
            service.call("dev-network", &member, Input::default()),
            Err(Failure::Forbidden)
        ));
        assert!(matches!(
            service.call("dev-network", &owner, Input::default()),
            Err(Failure::Missing)
        ));
        Ok(())
    }
    #[test]
    fn uncertain_reset_revokes_session_and_derived_keys() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let store = tmp.path().join("core");
        Core::initialize(&store)?;
        let mut c = Core::open(&store)?;
        c.claim("Server", "owner", &core::token()?)?;
        c.member("alex", &core::token()?, false)?;
        let mut service = Service::new(c, true)?;
        let session = service.issue("alex".into()).ok().unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let app = service
            .launch(&session, App::Notes, None, false)
            .ok()
            .unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let client = service
            .launch(&session, App::Notes, Some("id".into()), false)
            .ok()
            .unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let pre = anyhow::anyhow!("staging failed");
        assert!(matches!(
            service.account_result("alex", Err(pre)),
            Err(Failure::Internal)
        ));
        assert!(service.access(&app, None).is_ok());
        assert!(service.access(&client, Some("id")).is_ok());
        let post = anyhow::anyhow!("sync failed").context(core::Published);
        assert!(matches!(
            service.account_result("alex", Err(post)),
            Err(Failure::Uncertain)
        ));
        assert!(!service.sessions.contains_key(&session));
        assert!(!service.scopes.contains_key(&app) && !service.scopes.contains_key(&client));
        Ok(())
    }
}
