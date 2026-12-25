//! Exercise the actual loopback listener with independent owner and reader tokens.
use anyhow::{Context, Result};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

struct Server {
    child: Child,
    host: String,
    token: String,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Server {
    fn start(data: &Path, fresh: bool) -> Result<Self> {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_hearth-server"));
        cmd.arg("--data").arg(data).args(["--port", "0"]);
        if fresh {
            cmd.arg("--init");
        }
        let mut s = Self {
            child: cmd.stdout(Stdio::piped()).spawn()?,
            host: String::new(),
            token: String::new(),
        };
        let mut lines = BufReader::new(s.child.stdout.take().unwrap()).lines();
        let notice = lines.next().context("server did not start")??;
        let link = lines.next().context("missing local link")??;
        let (host, token) = link
            .strip_prefix("http://127.0.0.1:")
            .and_then(|v| v.split_once('/'))
            .context("bad local link")?;
        s.host = format!("127.0.0.1:{host}");
        assert!(token.is_empty());
        let path = data.join("setup-link");
        if path.try_exists()? {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
            }
            let private = std::fs::read_to_string(path)?;
            s.token = private
                .trim()
                .strip_prefix(&format!("{link}#"))
                .context("invalid setup file")?
                .to_owned();
            assert_eq!(s.token.len(), 43);
            assert!(!notice.contains(&s.token));
        }
        Ok(s)
    }

    fn send(
        &self,
        host: &str,
        token: &str,
        origin: &str,
        path: &str,
        body: &str,
        status: u16,
    ) -> Result<String> {
        let mut tcp = TcpStream::connect(&self.host)?;
        tcp.set_read_timeout(Some(Duration::from_secs(10)))?;
        let method = if path.starts_with("/api/") || path.starts_with("/photos-api/") {
            "POST"
        } else {
            "GET"
        };
        write!(
            tcp,
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{origin}\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )?;
        let mut reply = String::new();
        tcp.read_to_string(&mut reply)?;
        let (headers, data) = reply.split_once("\r\n\r\n").context("invalid response")?;
        assert!(
            headers.starts_with(&format!("HTTP/1.1 {status} ")),
            "{path}: {headers}"
        );
        if status == 200 {
            assert!(headers.contains("cache-control: no-store"));
            assert!(headers.contains("frame-ancestors 'none'"));
        }
        Ok(data.to_string())
    }
    fn api(&self, token: &str, action: &str, data: &str, status: u16) -> Result<String> {
        self.send(
            &self.host,
            token,
            &self.host,
            &format!("/api/{action}"),
            data,
            status,
        )
    }
    fn json(&self, token: &str, action: &str) -> Result<Value> {
        Ok(serde_json::from_str(&self.api(token, action, "", 200)?)?)
    }
}

const CLAIM: &str = r#"{"name":"Oak Hill","user":"owner","password":"long test phrase"}"#;
const MEMBER: &str = r#"{"user":"taylor","password":"second test phrase"}"#;
fn sign(s: &Server, action: &str, input: &str) -> Result<String> {
    let response = s.api(&s.token, action, input, 200)?;
    Ok(serde_json::from_str::<Value>(&response)?["token"]
        .as_str()
        .unwrap()
        .into())
}

#[test]
fn diagnostics_are_admin_only_and_survive_restart_until_cleared() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let data = temp.path().join("core");
    let server = Server::start(&data, true)?;
    let admin = sign(&server, "claim", CLAIM)?;
    server.api(&admin, "add-user", MEMBER, 200)?;
    let member = sign(&server, "login", MEMBER)?;
    server.api(&member, "logs", "", 403)?;
    server.api(&member, "clear-logs", "", 403)?;
    server.api("", "logs", "", 401)?;
    server.api(&member, "logout", "", 200)?;
    let log = server.json(&admin, "logs")?;
    assert_eq!(log["sections"].as_array().unwrap().len(), 3);
    let entries = log["sections"][0]["entries"].as_array().unwrap();
    assert!(
        entries
            .iter()
            .any(|entry| entry["message"] == "INFO taylor signed in")
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry["message"] == "INFO taylor signed out")
    );
    assert!(
        log["sections"][2]["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["message"]
                .as_str()
                .unwrap()
                .contains("monitoring started"))
    );
    assert!(
        log["sections"][0]["entries"][0]["message"]
            .as_str()
            .unwrap()
            .contains("Sketos Core started")
    );
    assert_eq!(
        log["bytes"].as_u64(),
        Some(data.join("server-diagnostics.jsonl").metadata()?.len())
    );
    let previous = log["sections"][0]["entries"][0].clone();
    drop(server);
    let server = Server::start(&data, false)?;
    let admin = sign(&server, "login", CLAIM)?;
    let log = server.json(&admin, "logs")?;
    assert!(
        log["sections"][0]["entries"]
            .as_array()
            .unwrap()
            .contains(&previous)
    );
    server.api(&admin, "clear-logs", "", 200)?;
    let cleared = server.json(&admin, "logs")?;
    assert_eq!(cleared["bytes"], 0);
    assert!(!cleared["events"].as_array().unwrap().is_empty());
    assert_eq!(data.join("server-diagnostics.jsonl").metadata()?.len(), 0);
    Ok(())
}

#[test]
fn service_initialization_is_explicit_and_readiness_identifies_the_process() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let data = temp.path().join("core");
    let initialize = || {
        Command::new(env!("CARGO_BIN_EXE_hearth-server"))
            .arg("--data")
            .arg(&data)
            .arg("--init-only")
            .output()
    };
    let first = initialize()?;
    assert!(first.status.success());
    assert!(first.stdout.is_empty());
    let original = std::fs::read(data.join("state.json"))?;
    assert!(!initialize()?.status.success());
    assert_eq!(std::fs::read(data.join("state.json"))?, original);
    let server = Server::start(&data, false)?;
    let health: Value =
        serde_json::from_str(&server.send(&server.host, "", &server.host, "/health", "", 200)?)?;
    assert_eq!(health["status"], "ready");
    assert_eq!(health["pid"], server.child.id());
    server.send("another.example", "", &server.host, "/health", "", 403)?;
    #[cfg(unix)]
    {
        let mut server = server;
        assert!(
            Command::new("kill")
                .arg("-TERM")
                .arg(server.child.id().to_string())
                .status()?
                .success()
        );
        assert!(server.child.wait()?.success());
    }
    Ok(())
}

#[test]
fn only_the_local_setup_link_can_claim_an_empty_core() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path().join("core");
    let s = Server::start(&dir, true)?;
    let html = s.send(&s.host, "", &s.host, "/", "", 200)?;
    assert!(html.contains("/admin.js") && !html.contains(&s.token));
    assert!(
        !s.send(&s.host, "", &s.host, "/admin.js", "", 200)?
            .contains("Weekend plans")
    );
    s.send("another.example", &s.token, &s.host, "/api/setup", "", 403)?;
    s.send(&s.host, &s.token, "another.example", "/api/setup", "", 403)?;
    s.api("invalid", "claim", CLAIM, 401)?;
    s.api(&s.token, "status", "", 401)?;
    s.api(
        &s.token,
        "claim",
        r#"{"user":"owner","name":"Home","password":"short"}"#,
        400,
    )?;
    let session = sign(&s, "claim", CLAIM)?;
    assert!(!dir.join("setup-link").exists());
    s.api(&s.token, "claim", CLAIM, 401)?;
    s.api(&s.token, "setup", "", 401)?;
    let status = s.json(&session, "status")?;
    assert_eq!(status["name"], "Oak Hill");
    assert_eq!(status["accounts"].as_array().unwrap().len(), 1);
    assert_eq!(status["apps"], serde_json::json!([]));
    assert!(!dir.join("hearth.sqlite").exists());
    assert!(!std::fs::read_to_string(dir.join("state.json"))?.contains("long test phrase"));
    for route in [
        "library", "content", "save", "access", "reader", "install", "update",
    ] {
        s.api(&session, route, "", 404)?;
    }
    assert!(hearth::core::Core::open(&dir).is_err());
    assert!(hearth::core::Core::initialize(&dir).is_err());
    s.api(&session, "logout", "", 200)?;
    s.api(&session, "status", "", 401)?;
    Ok(())
}

#[test]
fn member_access_is_limited_and_suspension_invalidates_existing_sessions() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("server");
    let s = Server::start(&dir, true)?;
    let admin = sign(&s, "claim", CLAIM)?;
    s.api(&admin, "add-user", MEMBER, 200)?;
    s.api(&admin, "add-user", MEMBER, 400)?;
    s.api(
        &admin,
        "set-access",
        r#"{"user":"owner","enabled":false}"#,
        400,
    )?;
    let space = s.op(
        &admin,
        "space-directory",
        json!({"spaces":{"op":"create","name":"Home"}}),
    )?["id"]
        .clone();
    s.op(
        &admin,
        "space-directory",
        json!({"spaces":{"op":"member","space":space,"user":"taylor","enabled":true}}),
    )?;
    s.api("", "login", r#"{"user":"taylor","password":"wrong"}"#, 401)?;
    let member = sign(&s, "login", MEMBER)?;
    let view = s.json(&member, "status")?;
    assert!(view.get("groups").is_none());
    assert_eq!(
        view["spaces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["Everyone", "Taylor", "Home"]
    );
    for key in [
        "volume",
        "events",
        "accounts",
        "spaceDirectory",
        "backups",
        "bundles",
        "release",
    ] {
        assert!(view.get(key).is_none());
    }
    for route in [
        "performance",
        "storage",
        "rescan",
        "configure",
        "backup",
        "bundle",
        "verify-bundle",
        "set-app",
        "set-access",
        "add-group",
        "check-storage",
        "verify",
        "reset-password",
    ] {
        s.api(&member, route, "", 403)?;
    }
    s.api(
        &admin,
        "set-access",
        r#"{"user":"taylor","enabled":false}"#,
        200,
    )?;
    s.api(&member, "status", "", 401)?;
    s.api("", "login", MEMBER, 401)?;
    s.api(
        &admin,
        "set-access",
        r#"{"user":"taylor","enabled":true}"#,
        200,
    )?;
    s.api(&member, "status", "", 401)?;
    let second = sign(&s, "login", MEMBER)?;
    s.api(
        &admin,
        "reset-password",
        r#"{"user":"taylor","password":"the new password","current_password":"long test phrase"}"#,
        200,
    )?;
    s.api(&second, "status", "", 401)?;
    s.api("", "login", MEMBER, 401)?;
    drop(s);
    let s = Server::start(&dir, false)?;
    assert!(s.token.is_empty());
    s.api(&admin, "status", "", 200)?;
    s.api(&member, "status", "", 401)?;
    s.api(&second, "status", "", 401)?;
    s.api("", "claim", CLAIM, 401)?;
    let admin = sign(&s, "login", CLAIM)?;
    assert!(
        s.json(&admin, "status")?["spaceDirectory"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["name"] == "Home" && s["members"] == json!(["owner", "taylor"]))
    );
    Ok(())
}

#[test]
fn core_backup_restores_the_directory_without_live_credentials_or_apps() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("core");
    let s = Server::start(&dir, true)?;
    let admin = sign(&s, "claim", CLAIM)?;
    s.api(&admin, "add-user", MEMBER, 200)?;
    let space = s.op(
        &admin,
        "space-directory",
        json!({"spaces":{"op":"create","name":"Household"}}),
    )?["id"]
        .clone();
    s.op(
        &admin,
        "space-directory",
        json!({"spaces":{"op":"member","space":space,"user":"taylor","enabled":true}}),
    )?;
    s.api(&admin, "configure", r#"{"name":"Ridge","warning":15}"#, 200)?;
    s.api(&admin, "check-storage", "", 200)?;
    let backup = s.json(&admin, "backup")?;
    let id = backup["id"].as_u64().unwrap();
    s.api(&admin, "verify", &backup.to_string(), 200)?;
    let archive = dir.join(format!("backups/{id}.hearth"));
    let key = dir.join(format!("recovery-keys/{id}.key"));
    let fresh = tmp.path().join("new");
    assert!(hearth::core::restore(&archive, &key, &dir).is_err());
    drop(s);
    let recovery = Command::new(env!("CARGO_BIN_EXE_hearth-recover"))
        .arg("restore-core")
        .args([&archive, &key, &fresh])
        .output()?;
    assert!(recovery.status.success());
    let s = Server::start(&fresh, false)?;
    s.api("", "login", CLAIM, 401)?;
    s.api("", "login", MEMBER, 401)?;
    assert_eq!(s.json(&s.token, "setup")?["admin"], "owner");
    let token = sign(
        &s,
        "claim",
        r#"{"user":"outsider","password":"a new password"}"#,
    )?;
    let view = s.json(&token, "status")?;
    assert_eq!(view["user"], "owner");
    assert_eq!(view["name"], "Ridge");
    assert_eq!(view["volume"]["warning"], 15);
    assert!(
        view["spaceDirectory"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["name"] == "Household" && s["members"] == json!(["owner", "taylor"]))
    );
    assert_eq!(view["accounts"][1]["suspended"], true);
    s.api(
        &token,
        "set-access",
        r#"{"user":"taylor","enabled":true}"#,
        400,
    )?;
    std::fs::write(&archive, b"damaged")?;
    let dest = tmp.path().join("unsafe");
    assert!(hearth::core::restore(&archive, &key, &dest).is_err());
    assert!(!dest.exists());
    Ok(())
}

#[test]
fn a_missing_or_replaced_store_cannot_trigger_new_setup() -> Result<()> {
    use hearth::core::Core;
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("core");
    assert!(Core::open(&dir).is_err());
    assert!(!dir.exists());
    Core::initialize(&dir)?;
    let mut first = Core::open(&dir)?;
    std::fs::rename(&dir, tmp.path().join("old"))?;
    Core::initialize(&dir)?;
    assert!(first.check_storage().is_err());
    assert!(first.event("must not write".into()).is_err());
    std::fs::remove_file(dir.join("state.json"))?;
    assert!(Core::open(&dir).is_err());
    assert!(!dir.join("state.json").exists());
    Ok(())
}

#[test]
fn monitoring_is_private_and_survives_an_unwritable_cache() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path().join("core");
    let initial = Server::start(&dir, true)?;
    sign(&initial, "claim", CLAIM)?;
    drop(initial);
    let path = dir.join("metrics.sqlite");
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    std::fs::create_dir(&path)?;
    let s = Server::start(&dir, false)?;
    for action in ["performance", "storage", "rescan"] {
        s.api("invalid", action, "", 401)?;
    }
    let key = sign(&s, "login", CLAIM)?;
    s.api(&key, "performance", r#"{"period":"forever"}"#, 400)?;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    loop {
        let data = s.json(&key, "performance")?;
        let storage = s.json(&key, "storage")?;
        if data["sample"]["at"].is_number() && storage["at"].is_number() {
            assert_eq!(data["step"], 5000);
            assert_eq!(data["persistent"], false);
            assert_eq!(data["sample"]["values"].as_array().unwrap().len(), 10);
            assert!(data["points"][0][0].is_number());
            assert!(storage["mounts"].is_array());
            assert!(storage["mountsAvailable"].is_boolean());
            assert!(s.json(&key, "rescan")?["at"].is_number());
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "probes did not finish"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    for (period, step) in [("hour", 60000), ("day", 600000), ("month", 14400000)] {
        let query = serde_json::json!({"period":period}).to_string();
        let data: Value = serde_json::from_str(&s.api(&key, "performance", &query, 200)?)?;
        assert_eq!(data["step"], step);
        assert!(data["points"][0][1].is_array());
    }
    assert_eq!(s.json(&key, "status")?["name"], "Oak Hill");
    Ok(())
}

use serde_json::json;
impl Server {
    fn op(&self, key: &str, action: &str, body: Value) -> Result<Value> {
        Ok(serde_json::from_str(&self.api(
            key,
            action,
            &body.to_string(),
            200,
        )?)?)
    }
    fn launch(&self, session: &str, app: &str) -> Result<String> {
        Ok(self.op(session, "launch", json!({"app":app}))?["token"]
            .as_str()
            .unwrap()
            .to_owned())
    }
    fn note(
        &self,
        grant: &str,
        id: &str,
        method: &str,
        condition: &str,
        body: &str,
        status: u16,
    ) -> Result<String> {
        let mut tcp = TcpStream::connect(&self.host)?;
        tcp.set_read_timeout(Some(Duration::from_secs(10)))?;
        write!(
            tcp,
            "{method} /resources/{id} HTTP/1.1\r\nHost: {}\r\nContent-Type: text/markdown\r\nIf-Match: {condition}\r\nContent-Length: {}\r\nAuthorization: Bearer {grant}\r\nConnection: close\r\n\r\n{body}",
            self.host,
            body.len()
        )?;
        let mut reply = String::new();
        tcp.read_to_string(&mut reply)?;
        assert!(
            reply.starts_with(&format!("HTTP/1.1 {status} ")),
            "expected {status}, got {:?}",
            reply.lines().next()
        );
        Ok(reply)
    }
}
fn new_item(title: &str, body: &str) -> Value {
    json!({"change":{"op":hearth::core::token().unwrap(),"data":{"title":title,"body":body}}})
}
#[test]
fn scopes_revisions_revocation_and_independent_client_share_one_note() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let s = Server::start(&tmp.path().join("core"), true)?;
    let alice = sign(&s, "claim", CLAIM)?;
    s.api(&alice, "add-user", MEMBER, 200)?;
    let bob = sign(&s, "login", MEMBER)?;
    s.api(&bob, "launch", r#"{"app":"notes"}"#, 403)?;
    for app in ["files", "notes"] {
        s.op(&alice, "set-app", json!({"app":app,"enabled":true}))?;
    }
    let own = s.launch(&alice, "notes")?;
    let files = s.launch(&alice, "files")?;
    let other = s.launch(&bob, "notes")?;
    s.api(&own, "backup", "", 401)?;
    s.api(&alice, "items", "", 401)?;
    let payload = new_item("Our plans", "# test");
    let saved = s.op(&own, "save-item", payload.clone())?;
    let id = saved["id"].as_str().unwrap();
    let read = json!({"change":{"target":id}});
    s.api(&other, "read", &read.to_string(), 403)?;
    assert_eq!(
        s.op(&files, "read", read.clone())?["data"]["body"],
        "# test"
    );
    s.op(
        &own,
        "grant",
        json!({"change":{"target":id,"revision":1,"person":"taylor","enabled":true}}),
    )?;
    assert_eq!(s.json(&other, "items")?["items"][0]["id"], id);
    s.api(&other, "link", &read.to_string(), 403)?;
    let ro = s.op(&own, "link", read.clone())?;
    let key = ro["token"].as_str().unwrap();
    let reply = s.note(key, id, "GET", "", "", 200)?;
    assert!(reply.contains("etag: \"1\"") && reply.ends_with("# test"));
    assert!(reply.contains("describedby"));
    let meta = s.note(key, &format!("{id}/meta"), "GET", "", "", 200)?;
    assert!(meta.contains("text/turtle") && meta.contains("Our plans") && !meta.contains("# test"));
    s.note(key, id, "PUT", "\"1\"", "alter", 403)?;
    let grant = s.op(&own, "link", json!({"change":{"target":id,"enabled":true}}))?;
    s.note(key, id, "GET", "", "", 401)?;
    let key = grant["token"].as_str().unwrap();
    s.note(key, "wrong", "GET", "", "", 401)?;
    s.note(key, id, "PUT", "", "new", 428)?;
    s.note(key, id, "PUT", "\"1\"", "new", 204)?;
    s.note(key, id, "PUT", "\"1\"", "stale", 412)?;
    assert_eq!(s.op(&own, "save-item", payload)?, saved);
    let stale = json!({"change":{"target":id,"op":"abcdefghijk123","revision":1,"data":{"title":"edited","body":"stale"}}});
    s.api(&own, "save-item", &stale.to_string(), 409)?;
    s.api(&other, "save-item", &stale.to_string(), 403)?;
    s.api(&files, "save-item", &stale.to_string(), 403)?;
    assert_eq!(s.op(&other, "read", read.clone())?["data"]["body"], "new");
    let prior = json!({"change":{"target":id,"revision":1}});
    s.api(&other, "read", &prior.to_string(), 403)?;
    assert_eq!(s.op(&own, "read", prior)?["data"]["body"], "# test");
    s.op(
        &own,
        "grant",
        json!({"change":{"target":id,"revision":2,"person":"taylor","enabled":false}}),
    )?;
    s.api(&other, "read", &read.to_string(), 403)?;
    s.op(&alice, "set-app", json!({"app":"notes","enabled":false}))?;
    s.note(key, id, "GET", "", "", 401)?;
    s.api(&files, "read", &read.to_string(), 403)?;
    s.op(&alice, "set-app", json!({"app":"notes","enabled":true}))?;
    s.api(&own, "items", "", 401)?;
    assert_eq!(s.op(&files, "read", read)?["data"]["body"], "new");
    Ok(())
}

#[test]
fn bundle_recovers_versions_and_owner_but_never_grants_credentials_or_enabled_apps() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("source");
    let s = Server::start(&root, true)?;
    let admin = sign(&s, "claim", CLAIM)?;
    s.api(&admin, "add-user", MEMBER, 200)?;
    s.op(&admin, "set-app", json!({"app":"files","enabled":true}))?;
    let app = s.launch(&admin, "files")?;
    let id = s.op(&app, "save-item", new_item("photo.jpg", "/9j/2Q=="))?["id"].clone();
    s.op(
        &app,
        "grant",
        json!({"change":{"target":id,"revision":1,"person":"taylor","enabled":true}}),
    )?;
    let created = s.json(&admin, "bundle")?;
    assert_eq!(s.op(&admin, "verify-bundle", created.clone())?["count"], 1);
    let stamp = created["id"].as_u64().unwrap();
    let file = root.join(format!("backups/{stamp}.bundle"));
    let key = root.join(format!("recovery-keys/{stamp}.bundle.key"));
    let copy = tmp.path().join("offsite.bundle");
    let fresh = tmp.path().join("restore");
    assert_eq!(hearth::core::replicate(&file, &key, &copy)?, 1);
    assert!(hearth::core::replicate(&file, &key, &copy).is_err());
    drop(s);
    std::fs::write(&file, b"damaged")?;
    assert!(hearth::core::restore_bundle(&file, &key, &fresh).is_err());
    assert!(!fresh.exists());
    assert_eq!(hearth::core::restore_bundle(&copy, &key, &fresh)?, 1);
    assert!(hearth::core::restore_bundle(&copy, &key, &fresh).is_err());
    let s = Server::start(&fresh, false)?;
    s.api("", "login", CLAIM, 401)?;
    let admin = sign(&s, "claim", CLAIM)?;
    assert_eq!(s.json(&admin, "status")?["apps"], json!([]));
    s.api(&admin, "reset-password", MEMBER, 403)?;
    s.api(&admin,"reset-password",r#"{"user":"taylor","password":"second test phrase","current_password":"long test phrase"}"#,200)?;
    s.op(&admin, "set-app", json!({"app":"files","enabled":true}))?;
    let user = sign(&s, "login", MEMBER)?;
    let reader = s.launch(&user, "files")?;
    assert_eq!(s.json(&reader, "items")?["items"], json!([]));
    let owner = s.launch(&admin, "files")?;
    assert_eq!(
        s.op(&owner, "read", json!({"change":{"target":id}}))?["data"]["body"],
        "/9j/2Q=="
    );
    Ok(())
}
#[test]
fn tasks_can_be_completed_by_the_assignee_and_workspace_damage_spares_core() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("core");
    let s = Server::start(&dir, true)?;
    let admin = sign(&s, "claim", CLAIM)?;
    s.api(&admin, "add-user", MEMBER, 200)?;
    let member = sign(&s, "login", MEMBER)?;
    s.op(&admin, "set-app", json!({"app":"tasks","enabled":true}))?;
    let key = s.launch(&admin, "tasks")?;
    let mut data = new_item("Collect eggs", "");
    data["change"]["data"]["fields"] = json!({"assignee":"taylor","due":"2026-02-30"});
    s.api(&key, "save-item", &data.to_string(), 400)?;
    data["change"]["data"]["fields"]["due"] = json!("2026-02-28");
    let id = s.op(&key, "save-item", data)?["id"].clone();
    let t = s.launch(&member, "tasks")?;
    let toggle = json!({"change":{"target":id,"revision":1,"enabled":true}});
    s.api(&t, "archive", &toggle.to_string(), 403)?;
    s.op(&t, "complete", toggle)?;
    assert_eq!(s.json(&key, "items")?["items"][0]["fields"]["done"], "yes");
    s.op(
        &admin,
        "set-access",
        json!({"user":"taylor","enabled":false}),
    )?;
    s.api(&t, "items", "", 401)?;
    drop(s);
    let held = tmp.path().join("removed");
    std::fs::rename(dir.join("Meta"), &held)?;
    let s = Server::start(&dir, false)?;
    let admin = sign(&s, "login", CLAIM)?;
    s.api(&admin, "set-app", r#"{"app":"notes","enabled":true}"#, 500)?;
    assert!(!dir.join("Meta").exists());
    drop(s);
    std::fs::rename(held, dir.join("Meta"))?;
    std::fs::write(dir.join("Meta/hearth.sqlite"), "invalid")?;
    let s = Server::start(&dir, false)?;
    let admin = sign(&s, "login", CLAIM)?;
    assert_eq!(s.json(&admin, "status")?["appError"], true);
    s.api(&admin, "bundle", "", 500)?;
    assert!(s.json(&admin, "backup")?["id"].is_number());
    Ok(())
}

#[test]
fn private_enrollment_rotation_and_session_retirement() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("store");
    let original = Server::start(&dir, true)?;
    let stale = original.token.clone();
    drop(original);
    let s = Server::start(&dir, false)?;
    s.api(&stale, "setup", "", 401)?;
    let owner = sign(&s, "claim", CLAIM)?;
    let other = sign(&s, "login", CLAIM)?;
    s.op(&owner, "set-app", json!({"app":"notes","enabled":true}))?;
    let notes = s.launch(&other, "notes")?;
    let saved = s.op(&notes, "save-item", new_item("Test", "Keep me"))?;
    let id = saved["id"].as_str().unwrap();
    let link = s.op(&notes, "link", json!({"change":{"target":id}}))?;
    let grant = link["token"].as_str().unwrap();
    s.api(
        &owner,
        "revoke-others",
        r#"{"current_password":"incorrect"}"#,
        403,
    )?;
    s.note(grant, id, "GET", "", "", 200)?;
    s.op(
        &owner,
        "revoke-others",
        json!({"current_password":"long test phrase"}),
    )?;
    s.api(&other, "status", "", 401)?;
    s.api(&notes, "items", "", 401)?;
    s.note(grant, id, "GET", "", "", 401)?;
    let active = s.launch(&owner, "notes")?;
    let second = sign(&s, "login", CLAIM)?;
    let snapshot = s.json(&owner, "bundle")?;
    s.api(
        &owner,
        "change-password",
        r#"{"password":"another test phrase"}"#,
        403,
    )?;
    s.op(
        &owner,
        "change-password",
        json!({"current_password":"long test phrase","password":"another test phrase"}),
    )?;
    for key in [&owner, &second] {
        s.api(key, "status", "", 401)?;
    }
    s.api(&active, "items", "", 401)?;
    s.api("", "login", CLAIM, 401)?;
    let new = sign(
        &s,
        "login",
        r#"{"user":"owner","password":"another test phrase"}"#,
    )?;
    assert_eq!(s.op(&new, "verify-bundle", snapshot)?["count"], 1);
    let active = s.launch(&new, "notes")?;
    assert_eq!(s.json(&active, "items")?["items"][0]["id"], id);
    Ok(())
}

#[test]
fn one_member_can_never_see_restricted_notes_through_files() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("store");
    let s = Server::start(&dir, true)?;
    let owner = sign(&s, "claim", CLAIM)?;
    s.api(&owner, "add-user", MEMBER, 200)?;
    let member = sign(&s, "login", MEMBER)?;
    for action in ["app-access", "install-app", "remove-app", "schedule-backup"] {
        s.api(&member, action, "", 403)?;
    }
    let adults = s.op(
        &owner,
        "space-directory",
        json!({"spaces":{"op":"create","name":"Adults"}}),
    )?["id"]
        .clone();
    s.op(&owner, "install-app", json!({"app":"notes"}))?;
    assert_eq!(s.json(&owner, "status")?["disabled"], json!(["notes"]));
    s.api(&owner, "launch", r#"{"app":"notes"}"#, 403)?;
    for app in ["files", "notes"] {
        s.op(&owner, "set-app", json!({"app":app,"enabled":true}))?;
    }
    s.api(&owner, "remove-app", r#"{"app":"notes"}"#, 400)?;
    let files = s.launch(&member, "files")?;
    let note = s.launch(&member, "notes")?;
    let data = s.op(&note, "save-item", new_item("Private", "Test"))?;
    let id = data["id"].as_str().unwrap();
    let read = json!({"change":{"target":id}});
    let link = s.op(&note, "link", read.clone())?;
    let client = link["token"].as_str().unwrap();
    s.note(client, id, "GET", "", "", 200)?;
    s.op(&owner, "app-access", json!({"app":"notes","space":adults}))?;
    assert_eq!(s.json(&member, "status")?["apps"], json!(["files"]));
    s.api(&files, "read", &read.to_string(), 403)?;
    assert_eq!(s.json(&files, "items")?["items"], json!([]));
    s.api(&note, "items", "", 401)?;
    s.note(client, id, "GET", "", "", 401)?;
    s.op(
        &owner,
        "space-directory",
        json!({"spaces":{"op":"member","user":"taylor","space":adults,"enabled":true}}),
    )?;
    let allowed = s.launch(&member, "notes")?;
    assert_eq!(s.json(&allowed, "items")?["items"][0]["id"], id);
    let link = s.op(&allowed, "link", read.clone())?;
    s.op(
        &owner,
        "space-directory",
        json!({"spaces":{"op":"member","user":"taylor","space":adults,"enabled":false}}),
    )?;
    s.api(&allowed, "items", "", 401)?;
    s.note(link["token"].as_str().unwrap(), id, "GET", "", "", 401)?;
    s.op(&owner, "set-app", json!({"app":"notes","enabled":false}))?;
    s.op(&owner, "remove-app", json!({"app":"notes"}))?;
    assert_eq!(s.json(&owner, "status")?["disabled"], json!([]));
    drop(s);
    let s = Server::start(&dir, false)?;
    let owner = sign(&s, "login", CLAIM)?;
    let member = sign(&s, "login", MEMBER)?;
    s.op(&owner, "set-app", json!({"app":"notes","enabled":true}))?;
    s.api(&member, "launch", r#"{"app":"notes"}"#, 403)?;
    s.op(&owner, "app-access", json!({"app":"notes","space":""}))?;
    let allowed = s.launch(&member, "notes")?;
    assert_eq!(s.op(&allowed, "read", read)?["data"]["body"], "Test");
    Ok(())
}

#[test]
fn address_and_automatic_copy_survive_restart_without_network_exposure() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("store");
    let s = Server::start(&dir, true)?;
    let owner = sign(&s, "claim", CLAIM)?;
    assert_eq!(s.json(&owner, "status")?["hostname"], "oakhill");
    for label in [
        "",
        "-a",
        "a-",
        "@",
        "local",
        "localhost",
        "here.local",
        "a_b",
        "123",
        "a/b",
    ] {
        let input = json!({"name":"Cabin","hostname":label,"warning":1});
        s.api(&owner, "configure", &input.to_string(), 400)?;
    }
    s.op(
        &owner,
        "configure",
        json!({"name":"Cabin","hostname":"cabin-west","warning":1}),
    )?;
    s.send("cabin-west.local", &owner, &s.host, "/api/status", "", 403)?;
    assert_eq!(s.json(&owner, "status")?["dailyBackup"], false);
    s.op(&owner, "schedule-backup", json!({"enabled":true}))?;
    let status = s.json(&owner, "status")?;
    assert_eq!(status["schedule"]["error"], Value::Null);
    let ids = status["bundles"].as_array().unwrap();
    assert_eq!(ids.len(), 1);
    let id = ids[0].as_u64().unwrap();
    drop(s);
    let s = Server::start(&dir, false)?;
    let owner = sign(&s, "login", CLAIM)?;
    let status = s.json(&owner, "status")?;
    assert_eq!(status["hostname"], "cabin-west");
    assert_eq!(status["bundles"], json!([id]));
    assert_eq!(status["dailyBackup"], true);
    s.op(&owner, "schedule-backup", json!({"enabled":false}))?;
    let fresh = tmp.path().join("restore");
    hearth::core::restore_bundle(
        &dir.join(format!("backups/{id}.bundle")),
        &dir.join(format!("recovery-keys/{id}.bundle.key")),
        &fresh,
    )?;
    let recovery = Server::start(&fresh, false)?;
    let restored = sign(&recovery, "claim", CLAIM)?;
    assert_eq!(recovery.json(&restored, "status")?["dailyBackup"], false);
    Ok(())
}

#[test]
fn restore_an_old_task_version_keeps_the_current_assignee() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let s = Server::start(&tmp.path().join("core"), true)?;
    let owner = sign(&s, "claim", CLAIM)?;
    s.api(&owner, "add-user", MEMBER, 200)?;
    s.op(&owner, "set-app", json!({"app":"tasks","enabled":true}))?;
    let key = s.launch(&owner, "tasks")?;
    let mut original = new_item("Old", "test");
    original["change"]["data"]["fields"] = json!({"assignee":"taylor"});
    let id = s.op(&key, "save-item", original)?["id"].clone();
    let mut edit = new_item("Second", "test");
    edit["change"]["target"] = id.clone();
    edit["change"]["revision"] = json!(1);
    s.op(&key, "save-item", edit)?;
    let restore =
        |n| json!({"change":{"restore":1,"target":id,"op":"task-restore-1","revision":n}});
    s.api(&key, "save-item", &restore(1).to_string(), 409)?;
    s.op(&key, "save-item", restore(2))?;
    let read = json!({"change":{"target":id}});
    let latest = s.op(&key, "read", read.clone())?;
    assert_eq!(latest["data"]["title"], "Old");
    assert!(latest["data"]["fields"].get("assignee").is_none());
    let member = sign(&s, "login", MEMBER)?;
    let tasks = s.launch(&member, "tasks")?;
    s.api(&tasks, "read", &read.to_string(), 403)?;
    let mut updated = new_item("Now", "test");
    updated["change"]["target"] = id.clone();
    updated["change"]["revision"] = json!(3);
    updated["change"]["data"]["fields"] = json!({"assignee":"owner"});
    s.op(&key, "save-item", updated)?;
    let mut newer = restore(4);
    newer["change"]["op"] = json!("task-restore-2");
    s.op(&key, "save-item", newer)?;
    assert_eq!(s.op(&key, "read", read)?["fields"]["assignee"], "owner");
    Ok(())
}

#[test]
fn task_access_distinguishes_each_grant_without_disclosing_other_readers() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let s = Server::start(&tmp.path().join("core"), true)?;
    let owner = sign(&s, "claim", CLAIM)?;
    s.api(&owner, "add-user", MEMBER, 200)?;
    s.op(
        &owner,
        "add-user",
        json!({"user":"zoe","password":"another long phrase"}),
    )?;
    s.op(&owner, "set-app", json!({"app":"tasks","enabled":true}))?;
    let mine = s.launch(&owner, "tasks")?;
    let other = s.launch(&sign(&s, "login", MEMBER)?, "tasks")?;
    let mut task = new_item("Chores", "Feed chickens");
    task["change"]["data"]["fields"] = json!({"assignee":"taylor"});
    let id = s.op(&mine, "save-item", task)?["id"].clone();
    let read = json!({"change":{"target":id}});
    let grant = |person: &str, revision, enabled| {
        s.op(
            &mine,
            "grant",
            json!({"change":{"target":id,"revision":revision,"person":person,"enabled":enabled}}),
        )
    };
    let check = |assigned: bool, direct: bool| -> Result<()> {
        let expected =
            json!({"user":"taylor","assigned":assigned,"direct":direct,"available":true});
        let o = s.op(&mine, "read", read.clone())?;
        assert_eq!(o["taskAccess"][0], expected);
        assert_eq!(o["taskAccess"][1]["user"], "zoe");
        let m = s.op(&other, "read", read.clone())?;
        assert!(m.get("readers").is_none());
        assert_eq!(m["taskAccess"], json!([expected]));
        Ok(())
    };
    grant("zoe", 1, true)?;
    check(true, false)?;
    grant("taylor", 1, true)?;
    check(true, true)?;
    grant("taylor", 1, false)?;
    check(true, false)?;
    let complete = json!({"change":{"target":id,"revision":1,"enabled":true}});
    s.op(&other, "complete", complete)?;
    grant("taylor", 2, true)?;
    let mut edit = new_item("Chores", "Feed chickens");
    edit["change"]["target"] = id.clone();
    edit["change"]["revision"] = json!(2);
    s.op(&mine, "save-item", edit)?;
    check(false, true)?;
    s.api(
        &other,
        "complete",
        &json!({"change":{"target":id,"revision":3,"enabled":true}}).to_string(),
        403,
    )?;
    grant("taylor", 3, false)?;
    s.api(&other, "read", &read.to_string(), 403)?;
    let adults = s.op(
        &owner,
        "space-directory",
        json!({"spaces":{"op":"create","name":"Adults"}}),
    )?["id"]
        .clone();
    s.op(&owner, "app-access", json!({"app":"tasks","space":adults}))?;
    let mine = s.launch(&owner, "tasks")?;
    let view = s.op(&mine, "read", read)?;
    assert_eq!(
        view["taskAccess"],
        json!([{"user":"zoe","assigned":false,"direct":true,"available":false}])
    );
    Ok(())
}

#[test]
fn private_appearance_is_per_account_and_survives_restart() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("core");
    let s = Server::start(&dir, true)?;
    let admin = sign(&s, "claim", CLAIM)?;
    s.api(&admin, "add-user", MEMBER, 200)?;
    let a = sign(&s, "login", MEMBER)?;
    let b = sign(&s, "login", MEMBER)?;
    let defaults = json!({"accent":"cobalt","density":"normal"});
    let choice = json!({"accent":"purple","density":"comfy"});
    let save = json!({"appearance":choice});
    assert_eq!(s.json(&a, "status")?["appearance"], defaults);
    s.api("", "appearance", &save.to_string(), 401)?;
    s.api(
        &a,
        "appearance",
        &json!({"appearance":choice,"user":"owner"}).to_string(),
        403,
    )?;
    s.api(
        &a,
        "appearance",
        r#"{"appearance":{"accent":"unknown","density":"comfy"}}"#,
        400,
    )?;
    let green = json!({"accent":"green","density":"normal"});
    s.op(&a, "appearance", json!({"appearance":green}))?;
    assert_eq!(s.json(&b, "status")?["appearance"], green);
    s.op(&a, "appearance", json!({"appearance":defaults}))?;
    assert_eq!(s.json(&b, "status")?["appearance"], defaults);
    s.op(&a, "appearance", save)?;
    assert_eq!(s.json(&b, "status")?["appearance"], choice);
    assert_eq!(s.json(&admin, "status")?["appearance"], defaults);
    drop(s);
    let s = Server::start(&dir, false)?;
    let a = sign(&s, "login", MEMBER)?;
    assert_eq!(s.json(&a, "status")?["appearance"], choice);
    let prefs = dir.join("appearance-taylor.json");
    std::fs::write(&prefs, r#"{"accent":"new","density":"tight"}"#)?;
    assert_eq!(
        s.json(&a, "status")?["appearance"],
        json!({"accent":"cobalt","density":"tight"})
    );
    std::fs::write(&prefs, r#"{"accent":"purple"}"#)?;
    assert_eq!(
        s.json(&a, "status")?["appearance"],
        json!({"accent":"purple","density":"normal"})
    );
    std::fs::remove_file(&prefs)?;
    std::fs::create_dir(&prefs)?;
    s.api(
        &a,
        "appearance",
        &json!({"appearance":choice}).to_string(),
        500,
    )?;
    assert_eq!(s.json(&a, "status")?["appearanceError"], true);
    Ok(())
}
#[test]
fn bookmarks_serve_only_recognized_app_shells_without_a_session() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let s = Server::start(&tmp.path().join("core"), true)?;
    let get = |path: &str, status| s.send(&s.host, "", &s.host, path, "", status);
    for app in [
        "files", "notes", "people", "events", "tasks", "mail", "music", "photos",
    ] {
        let path = format!("/apps/{app}");
        let html = get(&path, 200)?;
        assert!(!html.contains(&s.token));
        assert!(html.contains(&format!("{path}/icon.png")));
        let manifest: Value =
            serde_json::from_str(&get(&format!("{path}/manifest.webmanifest"), 200)?)?;
        for k in ["id", "start_url", "scope"] {
            assert_eq!(manifest[k], path);
        }
        assert_eq!(manifest["icons"][0]["src"], format!("{path}/icon.png"));
    }
    get("/apps/admin", 404)?;
    get("/apps/unknown/manifest.webmanifest", 404)?;
    s.api("", "status", "", 401)?;
    Ok(())
}

#[test]
fn sessions_are_private_and_can_be_revoked_individually() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let s = Server::start(&tmp.path().join("core"), true)?;
    let owner = sign(&s, "claim", CLAIM)?;
    let other = sign(&s, "login", CLAIM)?;
    let retained = sign(&s, "login", CLAIM)?;
    s.api(&owner, "add-user", MEMBER, 200)?;
    let member = sign(&s, "login", MEMBER)?;
    s.op(&owner, "set-app", json!({"app":"notes","enabled":true}))?;
    let scope = s.launch(&other, "notes")?;
    let list = s.json(&owner, "sessions")?;
    let rows = list["sessions"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.iter().filter(|v| v["current"] == true).count(), 1);
    assert!(
        rows.iter()
            .all(|v| v["ip"] == "127.0.0.1" && v["signed_in"].as_u64().unwrap() > 0)
    );
    let encoded = serde_json::to_string(&list)?;
    for token in [&owner, &other, &retained, &member, &scope] {
        assert!(!encoded.contains(token));
    }
    let own_id = rows.iter().find(|v| v["current"] == true).unwrap()["id"].clone();
    let other_list = s.json(&other, "sessions")?;
    let other_id = other_list["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["current"] == true)
        .unwrap()["id"]
        .clone();
    assert_eq!(
        s.json(&member, "sessions")?["sessions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let revoke = json!({"session_id":other_id}).to_string();
    s.api(&member, "revoke-session", &revoke, 404)?;
    s.api(
        &owner,
        "revoke-session",
        &json!({"session_id":own_id}).to_string(),
        400,
    )?;
    s.api(&owner, "revoke-session", &revoke, 200)?;
    s.api(&other, "status", "", 401)?;
    s.api(&scope, "items", "", 401)?;
    s.api(&retained, "status", "", 200)?;
    s.api(&member, "status", "", 200)?;
    assert_eq!(
        s.json(&owner, "sessions")?["sessions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    Ok(())
}

#[test]
fn shared_sqlite_library_and_app_subfolders_are_admin_managed() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("core");
    let s = Server::start(&root, true)?;
    let owner = sign(&s, "claim", CLAIM)?;
    s.api(&owner, "add-user", MEMBER, 200)?;
    let member = sign(&s, "login", MEMBER)?;
    s.api(&member, "storage-plan", "", 403)?;
    s.api(
        &member,
        "configure-storage",
        r#"{"data_folder":"/tmp"}"#,
        403,
    )?;
    s.op(&owner, "set-app", json!({"app":"notes","enabled":true}))?;
    let token = s.launch(&owner, "notes")?;
    let saved = s.op(
        &token,
        "save-item",
        new_item("Location", "My original note"),
    )?;
    let data = tmp.path().join("Originals");
    let meta = tmp.path().join("Library");
    s.op(
        &owner,
        "configure-storage",
        json!({"data_folder":data,"meta_folder":meta,"subfolders":{"notes":"Journal"}}),
    )?;
    let report = s.json(&owner, "storage-plan")?;
    assert_eq!(report["apps"].as_array().unwrap().len(), 8);
    let notes = report["apps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["app"] == "notes")
        .unwrap();
    assert_eq!(
        notes["path"],
        json!(std::fs::canonicalize(&data)?.join("Journal"))
    );
    let database = std::fs::read(meta.join("hearth.sqlite"))?;
    assert!(database.starts_with(b"SQLite format 3"));
    let file = std::fs::read_dir(data.join("Journal"))?
        .next()
        .unwrap()?
        .path();
    assert_eq!(std::fs::read_to_string(file)?, "My original note");
    let id = saved["id"].as_str().unwrap();
    s.api(
        &owner,
        "configure-storage",
        r#"{"subfolders":{"notes":"../escape"}}"#,
        400,
    )?;
    assert_eq!(
        s.op(&token, "read", json!({"change":{"target":id}}))?["data"]["body"],
        "My original note"
    );
    drop(s);
    let s = Server::start(&root, false)?;
    let owner = sign(&s, "login", CLAIM)?;
    assert_eq!(
        s.json(&owner, "storage-plan")?["meta"],
        json!(std::fs::canonicalize(meta)?)
    );
    let token = s.launch(&owner, "notes")?;
    assert_eq!(
        s.op(&token, "read", json!({"change":{"target":id}}))?["data"]["body"],
        "My original note"
    );
    Ok(())
}

#[test]
fn resetting_library_keeps_original_files_and_app_installation() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("core");
    let s = Server::start(&root, true)?;
    let owner = sign(&s, "claim", CLAIM)?;
    s.op(&owner, "set-app", json!({"app":"notes","enabled":true}))?;
    let token = s.launch(&owner, "notes")?;
    s.op(
        &token,
        "save-item",
        new_item("Kept original", "Keep these bytes"),
    )?;
    let file = std::fs::read_dir(root.join("Data/Notes"))?
        .next()
        .unwrap()?
        .path();
    s.api(&owner, "add-user", MEMBER, 200)?;
    let member = sign(&s, "login", MEMBER)?;
    s.api(
        &member,
        "configure-storage",
        r#"{"reset_library":true}"#,
        403,
    )?;
    s.op(&owner, "configure-storage", json!({"reset_library":true}))?;
    assert!(
        s.json(&token, "items")?["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(std::fs::read_to_string(file)?, "Keep these bytes");
    assert_eq!(s.json(&owner, "status")?["apps"], json!(["notes"]));
    Ok(())
}

// Opt-in integration against an already mounted SMB share. All writes are scoped
// to a disposable directory; no existing files or server settings are changed.
#[test]
fn mounted_smb_originals_round_trip() -> Result<()> {
    let Some(base) = std::env::var_os("HEARTH_TEST_SMB_ROOT") else {
        return Ok(());
    };
    let share = tempfile::Builder::new()
        .prefix(".hearth-integration-")
        .tempdir_in(base)?;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("core");
    let s = Server::start(&root, true)?;
    let owner = sign(&s, "claim", CLAIM)?;
    s.op(
        &owner,
        "configure-storage",
        json!({"data_folder":share.path()}),
    )?;
    s.op(&owner, "set-app", json!({"app":"notes","enabled":true}))?;
    let token = s.launch(&owner, "notes")?;
    let saved = s.op(
        &token,
        "save-item",
        new_item("Network note", "Written over SMB"),
    )?;
    let id = saved["id"].as_str().unwrap();
    assert_eq!(
        s.op(&token, "read", json!({"change":{"target":id}}))?["data"]["body"],
        "Written over SMB"
    );
    let original = std::fs::read_dir(share.path().join("Notes"))?
        .next()
        .unwrap()?
        .path();
    assert_eq!(std::fs::read_to_string(&original)?, "Written over SMB");
    let local = tmp.path().join("Local Originals");
    s.op(&owner, "configure-storage", json!({"data_folder":local}))?;
    assert!(!original.try_exists()?);
    let moved = local.join("Notes").join(original.file_name().unwrap());
    assert_eq!(std::fs::read_to_string(&moved)?, "Written over SMB");
    s.op(
        &owner,
        "configure-storage",
        json!({"data_folder":share.path()}),
    )?;
    assert!(!moved.try_exists()?);
    assert_eq!(std::fs::read_to_string(&original)?, "Written over SMB");
    drop(s);
    let s = Server::start(&root, false)?;
    let owner = sign(&s, "login", CLAIM)?;
    let token = s.launch(&owner, "notes")?;
    assert_eq!(
        s.op(&token, "read", json!({"change":{"target":id}}))?["data"]["body"],
        "Written over SMB"
    );
    drop(s);
    share.close()?;
    Ok(())
}

#[test]
fn photos_routes_require_live_app_access() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let s = Server::start(&tmp.path().join("core"), true)?;
    let owner = sign(&s, "claim", CLAIM)?;
    s.op(&owner, "set-app", json!({"app":"photos","enabled":true}))?;
    let key = s.launch(&owner, "photos")?;
    let family: Value = serde_json::from_str(&s.send(
        &s.host,
        &key,
        &s.host,
        "/photos-api/family-library",
        "{}",
        200,
    )?)?;
    assert_eq!(family["relative_path"], "Shared/Family/Photos");
    assert_eq!(family["imports_available"], false);
    s.api(&owner, "add-user", MEMBER, 200)?;
    let member = sign(&s, "login", MEMBER)?;
    s.op(&owner, "set-sharing", json!({"enabled":false}))?;
    let key = s.launch(&owner, "photos")?;
    let member_key = s.launch(&member, "photos")?;
    s.send(
        &s.host,
        &member_key,
        &s.host,
        "/photos-api/family-library",
        "{}",
        403,
    )?;
    for action in ["list", "files"] {
        let result = s.send(
            &s.host,
            &key,
            &s.host,
            &format!("/photos-api/{action}"),
            "{}",
            200,
        )?;
        assert_eq!(serde_json::from_str::<Value>(&result)?["items"], json!([]));
    }
    s.send(&s.host, "", &s.host, "/photos-api/list", "{}", 401)?;
    s.op(&owner, "set-app", json!({"app":"photos","enabled":false}))?;
    s.send(&s.host, &owner, &s.host, "/photos-api/list", "{}", 403)?;
    Ok(())
}

#[test]
#[cfg(debug_assertions)]
fn debug_assets_refresh_from_an_explicit_read_only_service_directory() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let core = temp.path().join("core");
    let assets = temp.path().join("assets");
    std::fs::create_dir(&assets)?;
    std::fs::write(assets.join("apps.js"), "first development assets")?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_hearth-server"))
        .args(["--init", "--port", "0", "--data"])
        .arg(&core)
        .env("HEARTH_DEV_ASSETS", "1")
        .env("HEARTH_DEV_ASSET_ROOT", &assets)
        .stdout(Stdio::piped())
        .spawn()?;
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    lines.next().context("missing notice")??;
    let url = lines.next().context("missing URL")??;
    let host = url
        .trim()
        .strip_prefix("http://")
        .context("bad URL")?
        .trim_end_matches('/')
        .to_owned();
    let server = Server {
        child,
        host,
        token: String::new(),
    };
    let process = server.child.id();
    assert_eq!(
        server.send(&server.host, "", &server.host, "/apps.js", "", 200)?,
        "first development assets"
    );
    std::fs::write(assets.join("apps.js"), "updated without a restart")?;
    assert_eq!(
        server.send(&server.host, "", &server.host, "/apps.js", "", 200)?,
        "updated without a restart"
    );
    assert_eq!(server.child.id(), process);
    Ok(())
}

#[test]
fn family_documents_round_trip_without_resource_rows() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("core");
    let s = Server::start(&root, true)?;
    let admin = sign(&s, "claim", CLAIM)?;
    s.api(&admin, "add-user", MEMBER, 200)?;
    let member = sign(&s, "login", MEMBER)?;
    for app in ["notes", "files"] {
        s.op(&admin, "set-app", json!({"app":app,"enabled":true}))?;
    }
    let notes = s.launch(&admin, "notes")?;
    let files = s.launch(&member, "files")?;
    let list = json!({"family":{"op":"list"}});
    let shared = root.join("Data/Shared/Family/Files");
    s.op(
        &notes,
        "family",
        json!({"family":{"op":"save","name":"Shopping.md","body":"bWlsaw=="}}),
    )?;
    assert_eq!(std::fs::read(shared.join("Shopping.md"))?, b"milk");
    assert_eq!(
        s.op(
            &files,
            "family",
            json!({"family":{"op":"list","folder":"Files"}})
        )?["items"][0]["name"],
        "Shopping.md"
    );
    let get = json!({"family":{"op":"read","name":"Shopping.md"}});
    let old = s.op(&notes, "family", get.clone())?;
    std::fs::write(shared.join("Shopping.md"), "eggs")?;
    std::fs::write(shared.join("Photo.jpg"), "image")?;
    assert_eq!(s.op(&notes, "family", get)?["body"], "ZWdncw==");
    assert_eq!(
        s.op(&notes, "family", list.clone())?["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    s.api(&notes,"family",&json!({"family":{"op":"save","name":"Shopping.md","body":"bWlsaw==","version":old["version"]}}).to_string(),400)?;
    s.op(
        &files,
        "family",
        json!({"family":{"op":"rename","folder":"Files","name":"Shopping.md","to":"List.md"}}),
    )?;
    assert_eq!(std::fs::read(shared.join("List.md"))?, b"eggs");
    let family = shared.parent().unwrap();
    std::fs::create_dir(family.join("Music"))?;
    std::fs::write(family.join("Music/test.mp3"), b"audio")?;
    s.op(
        &files,
        "family",
        json!({"family":{"op":"mkdir","name":"Trips"}}),
    )?;
    let root_items = s.op(&files, "family", list.clone())?;
    assert_eq!(root_items["items"].as_array().unwrap().len(), 3);
    assert!(family.join("Trips").is_dir());
    let music = s.op(
        &files,
        "family",
        json!({"family":{"op":"list","folder":"Music"}}),
    )?;
    assert_eq!(music["readOnly"], true);
    assert_eq!(music["items"][0]["name"], "test.mp3");
    for folder in ["Music", "../", "Files/..", "/tmp"] {
        s.api(
            &files,
            "family",
            &json!({"family":{"op":"mkdir","folder":folder,"name":"Invalid"}}).to_string(),
            400,
        )?;
    }
    std::os::unix::fs::symlink(root.join("state.json"), shared.join("Escape.md"))?;
    for name in ["Escape.md", "../state.json", "Photo.jpg"] {
        s.api(
            &notes,
            "family",
            &json!({"family":{"op":"read","name":name}}).to_string(),
            400,
        )?;
    }
    assert_eq!(s.op(&notes, "items", json!({}))?["items"], json!([]));
    s.op(&admin, "set-sharing", json!({"enabled":false}))?;
    let renewed = s.launch(&member, "files")?;
    s.api(&renewed, "family", &list.to_string(), 403)?;
    Ok(())
}

#[test]
fn notes_library_discovers_existing_markdown_without_rewriting_it() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("core");
    let s = Server::start(&root, true)?;
    let admin = sign(&s, "claim", CLAIM)?;
    s.op(&admin, "set-app", json!({"app":"notes","enabled":true}))?;
    let notes = s.launch(&admin, "notes")?;
    s.op(
        &notes,
        "save-item",
        new_item("Private note", "private revision body"),
    )?;
    let library = root.join("Data/Notes");
    let managed = std::fs::read_dir(&library)?
        .next()
        .unwrap()?
        .file_name()
        .into_string()
        .unwrap();
    let folder = library.join("Projects/2026");
    std::fs::create_dir_all(&folder)?;
    let note = folder.join("Trip Ideas.md");
    let original = b"---\ntags: [travel]\n---\n# Trip ideas\n[[Other note]]\n";
    std::fs::write(&note, original)?;
    std::fs::write(folder.join("Attachment.txt"), b"attachment")?;
    std::fs::write(folder.join("Reference.pdf"), b"pdf attachment")?;
    std::os::unix::fs::symlink(root.join("state.json"), folder.join("Escape.md"))?;
    let request = |op: &str, folder: &str, name: &str| json!({"family":{"op":op,"notes_library":true,"folder":folder,"name":name}});
    let listing = s.op(&notes, "family", request("list", "", ""))?;
    assert_eq!(listing["items"].as_array().unwrap().len(), 1);
    assert_eq!(listing["items"][0]["name"], "Projects");
    let listing = s.op(&notes, "family", request("list", "Projects/2026", ""))?;
    assert_eq!(listing["items"].as_array().unwrap().len(), 3);
    assert!(
        listing["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["name"] == "Trip Ideas.md")
    );
    let read = s.op(
        &notes,
        "family",
        request("read", "Projects/2026", "Trip Ideas.md"),
    )?;
    use base64::{Engine, prelude::BASE64_STANDARD};
    assert_eq!(
        BASE64_STANDARD.decode(read["body"].as_str().unwrap())?,
        original
    );
    for (folder, name) in [
        ("", managed.as_str()),
        ("Projects/2026", "Escape.md"),
        ("..", "state.json"),
    ] {
        s.api(
            &notes,
            "family",
            &request("read", folder, name).to_string(),
            400,
        )?;
    }
    // Missing legacy note bodies must not prevent the new Notes library or other apps from opening.
    std::fs::remove_file(library.join(&managed))?;
    assert_ne!(s.json(&admin, "status")?["appError"], true);
    s.op(&admin, "set-app", json!({"app":"music","enabled":true}))?;
    let _music = s.launch(&admin, "music")?;
    assert_eq!(
        s.op(
            &notes,
            "family",
            request("read", "Projects/2026", "Reference.pdf")
        )?["body"],
        BASE64_STANDARD.encode(b"pdf attachment")
    );
    assert_eq!(std::fs::read(&note)?, original);
    let save = |version: Value| json!({"family":{"op":"save","notes_library":true,"folder":"Projects/2026","name":"Trip Ideas.md","version":version,"body":"Y2hhbmdlZA=="}});
    s.api(&notes, "family", &save(json!("")).to_string(), 400)?;
    std::fs::write(&note, b"outside edit")?;
    s.api(
        &notes,
        "family",
        &save(read["version"].clone()).to_string(),
        400,
    )?;
    assert_eq!(std::fs::read(&note)?, b"outside edit");
    let latest = s.op(
        &notes,
        "family",
        request("read", "Projects/2026", "Trip Ideas.md"),
    )?;
    s.op(&notes, "family", save(latest["version"].clone()))?;
    assert_eq!(std::fs::read(&note)?, b"changed");
    s.op(
        &notes,
        "family",
        request("mkdir", "Projects", "Other notes"),
    )?;
    assert!(library.join("Projects/Other notes").is_dir());
    std::fs::write(folder.join("New note.md"), b"added externally")?;
    assert_eq!(
        s.op(&notes, "family", request("list", "Projects/2026", ""))?["items"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    drop(s);
    let s = Server::start(&root, false)?;
    let notes = s.launch(&admin, "notes")?;
    assert_eq!(
        s.op(&notes, "family", request("list", "Projects/2026", ""))?["items"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(std::fs::read(&note)?, b"changed");
    Ok(())
}

#[test]
fn spaces_follow_files_and_recheck_membership() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("core");
    let s = Server::start(&root, true)?;
    let admin = sign(&s, "claim", CLAIM)?;
    s.api(&admin, "add-user", MEMBER, 200)?;
    let member = sign(&s, "login", MEMBER)?;
    let directory = |session: &str, p: Value| s.op(session, "space-directory", json!({"spaces":p}));
    assert_eq!(
        directory(&member, json!({"op":"list"}))?["spaces"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    s.api(
        &member,
        "space-directory",
        &json!({"spaces":{"op":"member","space":"home:owner","user":"taylor","enabled":true}})
            .to_string(),
        400,
    )?;
    s.op(&admin, "set-app", json!({"app":"files","enabled":true}))?;
    let a = s.launch(&admin, "files")?;
    let m = s.launch(&member, "files")?;
    let call = |key: &str, p: Value| s.op(key, "spaces", json!({"spaces":p}));
    let list = |key: &str| call(key, json!({"op":"list"}));
    let first = list(&m)?;
    assert_eq!(first["spaces"].as_array().unwrap().len(), 2);
    call(&a, json!({"op":"mkdir","name":"Taxes","space":"Family"}))?;
    let dir = root.join("Data/Documents");
    let source = dir.join("Taxes/Return.pdf");
    std::fs::write(&source, b"milk")?;
    std::os::unix::fs::symlink(&source, dir.join("Taxes/link"))?;
    let rows = list(&m)?;
    let items = rows["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let id = items
        .iter()
        .find(|i| i["path"] == "Taxes/Return.pdf")
        .unwrap()["id"]
        .clone();
    let read = json!({"op":"read","id":id});
    assert_eq!(call(&m, read.clone())?["body"], "bWlsaw==");
    call(
        &a,
        json!({"op":"tag","space":"home:owner","id":id,"enabled":true}),
    )?;
    let dest = dir.join("Renamed.pdf");
    std::fs::rename(&source, &dest)?;
    let after = list(&a)?;
    let moved = after["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["path"] == "Renamed.pdf")
        .unwrap();
    assert_eq!(moved["id"], id);
    assert_eq!(moved["direct"], json!(["home:owner"]));
    assert_eq!(moved["inherited"], json!([]));
    s.api(&m, "spaces", &json!({"spaces":read}).to_string(), 400)?;
    directory(
        &admin,
        json!({"op":"member","space":"home:owner","user":"taylor","enabled":true}),
    )?;
    let m = s.launch(&member, "files")?;
    assert_eq!(call(&m, read.clone())?["body"], "bWlsaw==");
    directory(
        &admin,
        json!({"op":"member","space":"home:owner","user":"taylor","enabled":false}),
    )?;
    s.api(&m, "spaces", &json!({"spaces":read}).to_string(), 401)?;
    let m = s.launch(&member, "files")?;
    s.api(&m, "spaces", &json!({"spaces":read}).to_string(), 400)?;
    std::fs::copy(&dest, dir.join("Copy.pdf"))?;
    assert_eq!(list(&m)?["items"].as_array().unwrap().len(), 1);
    std::fs::remove_file(dest)?;
    assert_eq!(list(&a)?["missing"], json!(["Renamed.pdf"]));
    let space = directory(&member, json!({"op":"create","name":"Trips"}))?["id"].clone();
    call(
        &m,
        json!({"op":"upload","name":"Route.txt","space":space,"body":"bWlsaw=="}),
    )?;
    assert_eq!(std::fs::read(dir.join("Route.txt"))?, b"milk");
    Ok(())
}

#[test]
fn system_space_and_deletion_preserve_originals() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("core");
    let s = Server::start(&root, true)?;
    let a = sign(&s, "claim", CLAIM)?;
    s.api(&a, "add-user", MEMBER, 200)?;
    let m = sign(&s, "login", MEMBER)?;
    let directory = |session: &str, p: Value| s.op(session, "space-directory", json!({"spaces":p}));
    let denied = |session: &str, p: Value| {
        s.api(
            session,
            "space-directory",
            &json!({"spaces":p}).to_string(),
            400,
        )
    };
    let status = s.json(&m, "status")?;
    assert_eq!(status["spaces"][0]["name"], "Everyone");
    assert_eq!(status["spaces"][0]["system"], true);
    denied(&m, json!({"op":"rename","space":"Family","name":"Shared"}))?;
    denied(
        &a,
        json!({"op":"member","space":"Family","user":"taylor","enabled":false}),
    )?;
    denied(&a, json!({"op":"delete","space":"Family"}))?;
    s.api(&m, "set-sharing", r#"{"enabled":false}"#, 403)?;
    directory(
        &a,
        json!({"op":"rename","space":"Family","name":"Household"}),
    )?;
    s.op(&a, "set-app", json!({"app":"files","enabled":true}))?;
    let file =
        |user: &str, p: Value| s.op(&s.launch(user, "files")?, "spaces", json!({"spaces":p}));
    file(
        &m,
        json!({"op":"upload","space":"Family","name":"Shared.txt","body":"bWlsaw=="}),
    )?;
    s.op(&a, "set-sharing", json!({"enabled":false}))?;
    assert_eq!(file(&m, json!({"op":"list"}))?["items"], json!([]));
    drop(s);
    let s = Server::start(&root, false)?;
    let a = sign(&s, "login", CLAIM)?;
    let m = sign(&s, "login", MEMBER)?;
    assert_eq!(s.json(&m, "status")?["familySharing"], false);
    s.op(&a, "set-sharing", json!({"enabled":true}))?;
    assert_eq!(s.json(&m, "status")?["spaces"][0]["name"], "Household");
    let directory = |session: &str, p: Value| s.op(session, "space-directory", json!({"spaces":p}));
    let id = directory(&m, json!({"op":"create","name":"Trips"}))?["id"].clone();
    let file =
        |user: &str, p: Value| s.op(&s.launch(user, "files")?, "spaces", json!({"spaces":p}));
    let shared = file(&m, json!({"op":"list"}))?["items"][0]["id"].clone();
    file(
        &m,
        json!({"op":"tag","space":id,"enabled":true,"id":shared}),
    )?;
    file(
        &m,
        json!({"op":"upload","space":id,"name":"Ticket.txt","body":"bWlsaw=="}),
    )?;
    s.op(&a, "app-access", json!({"app":"files","space":id}))?;
    s.api(
        &m,
        "space-directory",
        &json!({"spaces":{"op":"delete","space":id}}).to_string(),
        400,
    )?;
    s.op(&a, "app-access", json!({"app":"files","space":""}))?;
    directory(&m, json!({"op":"delete","space":id}))?;
    let list = file(&m, json!({"op":"list"}))?;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["direct"], json!(["Family"]));
    assert_eq!(
        file(&a, json!({"op":"list"}))?["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        std::fs::read(root.join("Data/Documents/Ticket.txt"))?,
        b"milk"
    );
    directory(&m, json!({"op":"delete","space":"home:taylor"}))?;
    assert_eq!(s.json(&m, "status")?["spaces"].as_array().unwrap().len(), 1);
    Ok(())
}
