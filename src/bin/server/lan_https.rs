//! Browser-driven DNS-01 enrollment. No DNS credentials or private keys go through the LAN UI.
use super::{Host, service::Failure};
use anyhow::{Context, Result, ensure};
use axum::Router;
use axum_server::tls_rustls::RustlsConfig;
use instant_acme::{
    Account, AuthorizationStatus, ChallengeType, Identifier, LetsEncrypt, NewAccount, NewOrder,
    OrderStatus, RetryPolicy,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::mpsc;

const PORT: u16 = 8443;
type Status = Arc<Mutex<Value>>;
#[derive(Default)]
pub struct Setup {
    pub folder: Option<PathBuf>,
    pub strict: Arc<std::sync::atomic::AtomicBool>,
    pub(super) state: Status,
    tx: Option<mpsc::Sender<Command>>,
}
enum Command {
    Local,
    Choose(String),
    Begin(String, bool),
    Verify,
    Cancel,
    Stop,
}
#[derive(Serialize, Deserialize)]
struct Identity {
    name: String,
    cert: String,
    key: String,
    #[serde(default)]
    ca: Vec<u8>,
    #[serde(default)]
    expires: i64,
}
// Sign exactly one server identity, never save the signing key.
fn local_identity(name: &str) -> Result<Identity> {
    use rcgen::{
        BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer,
        KeyPair, KeyUsagePurpose,
    };
    use time::{Duration as Days, OffsetDateTime};
    let now = OffsetDateTime::now_utc();
    let mut root = CertificateParams::new(Vec::<String>::new())?;
    root.distinguished_name
        .push(DnType::CommonName, "Sketos private home CA");
    root.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    root.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    root.not_before = now - Days::days(1);
    root.not_after = now + Days::days(400);
    let signing = KeyPair::generate()?;
    let ca = root.self_signed(&signing)?;
    let mut leaf = CertificateParams::new(vec![name.to_owned()])?;
    leaf.distinguished_name
        .push(DnType::CommonName, name);
    leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    leaf.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    leaf.use_authority_key_identifier_extension = true;
    leaf.not_before = now - Days::hours(1);
    leaf.not_after = now + Days::days(364);
    let expires = leaf.not_after.unix_timestamp();
    let key = KeyPair::generate()?;
    let cert = leaf.signed_by(&key, &Issuer::new(root, signing))?;
    Ok(Identity {
        name: name.into(),
        cert: cert.pem(),
        key: key.serialize_pem(),
        ca: ca.der().to_vec(),
        expires,
    })
}

fn save(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut f = tempfile::NamedTempFile::new_in(path.parent().context("parent")?)?;
    serde_json::to_writer(&mut f, value)?;
    f.as_file().sync_all()?;
    f.persist(path)?;
    Ok(())
}
fn address() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    // Route selection only. A UDP connect does not send a datagram.
    s.connect("192.0.2.1:443").ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if ip.is_private() => Some(ip),
        _ => None,
    }
}
pub fn local(ip: Ipv4Addr, peer: SocketAddr) -> bool {
    matches!(peer.ip(),std::net::IpAddr::V4(p) if p.is_private() && p.octets()[..3]==ip.octets()[..3])
}
fn update(state: &Status, phase: &str, name: &str, txt: &str) {
    if let Ok(mut s) = state.lock() {
        s["approval"] = Value::Null;
        s["phase"] = phase.into();
        s["name"] = name.into();
        s["txt"] = txt.into();
    }
}
impl Setup {
    pub fn configure_only(&self, enabled: bool) -> Result<Value, Failure> {
        let dir = self.folder.as_ref().ok_or(Failure::Forbidden)?;
        let status = self.status();
        if status["phase"] != "ready" || !matches!(status["name"].as_str(), Some("sketos.local" | "hearth.local")) {
            return Err(Failure::Forbidden);
        }
        save(&dir.join("https-only.json"), &enabled).map_err(|_| Failure::Internal)?;
        self.strict
            .store(enabled, std::sync::atomic::Ordering::Release);
        self.state.lock().unwrap()["strict"] = json!(enabled);
        Ok(self.status())
    }
    pub fn status(&self) -> Value {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }
    pub fn command(
        &self,
        op: &str,
        h: Option<String>,
        consent: Option<bool>,
    ) -> Result<Value, Failure> {
        if op == "status" {
            return Ok(self.status());
        }
        let current = self.status();
        let cmd = match op {
            "domain" => {
                let domain = h.unwrap_or_default().trim().to_ascii_lowercase();
                if !super::remote::valid_host(&format!("sketos.{domain}")) {
                    return Err(Failure::Invalid("Enter a domain without a scheme or path."));
                }
                let dir = self.folder.as_ref().ok_or(Failure::Forbidden)?;
                save(&dir.join("domain.json"), &domain).map_err(|_| Failure::Internal)?;
                self.state.lock().unwrap()["domain"] = json!(domain);
                return Ok(self.status());
            }
            "local"
                if matches!(
                    current["phase"].as_str(),
                    Some("off" | "address" | "retry-a" | "error")
                ) && current["strict"] != true =>
            {
                Command::Local
            }
            "choose"
                if matches!(
                    current["phase"].as_str(),
                    Some("off" | "error" | "address" | "retry-a")
                ) =>
            {
                let name = h.unwrap_or_default().trim().to_ascii_lowercase();
                if !super::remote::valid_host(&name)
                    || name.ends_with(".example.com")
                    || name.ends_with(".test")
                {
                    return Err(Failure::Invalid(
                        "Enter a dedicated hostname on a domain you own.",
                    ));
                }
                Command::Choose(name)
            }
            "begin" | "automatic"
                if consent == Some(true)
                    && matches!(current["phase"].as_str(), Some("address" | "retry-a"))
                    && h.as_deref() == current["name"].as_str() =>
            {
                Command::Begin(h.ok_or(Failure::Conflict)?, op == "automatic")
            }
            "verify" if matches!(current["phase"].as_str(), Some("dns" | "retry-txt")) => {
                Command::Verify
            }
            "cancel"
                if matches!(
                    current["phase"].as_str(),
                    Some("dns" | "retry-txt" | "checking-a" | "checking-txt")
                ) =>
            {
                Command::Cancel
            }
            "stop" if (current["phase"] == "ready" || current["phase"] == "error") && current["strict"] != true => Command::Stop,
            _ => return Err(Failure::Conflict),
        };
        self.tx
            .as_ref()
            .ok_or(Failure::Forbidden)?
            .try_send(cmd)
            .map_err(|_| Failure::Busy)?;
        Ok(json!({"queued":true}))
    }
    pub fn spawn(&mut self, app: Router<Host>, host: Host) {
        let Some(dir) = self.folder.clone() else {
            return;
        };
        let strict = std::fs::read(dir.join("https-only.json"))
            .ok()
            .is_some_and(|b| b != b"false");
        self.strict
            .store(strict, std::sync::atomic::Ordering::Release);
        let domain = std::fs::read(dir.join("domain.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<String>(&b).ok())
            .unwrap_or_default();
        self.spawn_at(app, host, dir, strict, domain, address());
    }
    fn spawn_at(&mut self, app: Router<Host>, host: Host, dir: PathBuf, strict: bool, domain: String, address: Option<Ipv4Addr>) {
        let Some(ip) = address else {
            return;
        };
        let (tx, rx) = mpsc::channel(1);
        self.tx = Some(tx);
        *self.state.lock().unwrap() =
            json!({"ip":ip.to_string(),"port":PORT,"phase":"off","strict":strict,"domain":domain});
        tokio::spawn(worker(dir, ip, self.state.clone(), app, host, rx));
    }

    #[cfg(target_os = "macos")]
    pub fn mac_home(&mut self, app: Router<Host>, host: Host, dir: PathBuf, ip: Ipv4Addr) {
        self.spawn_at(app, host, dir, false, String::new(), Some(ip));
    }
}
async fn approve(a: &mut super::remote::Approval, state: &Status, until: &str) -> Result<()> {
    loop {
        let v = a.next().await?;
        if v["phase"] == until {
            return Ok(());
        }
        ensure!(v["phase"] != "failed");
        state.lock().unwrap()["approval"] = v;
    }
}
async fn issue(
    helper: &mut Option<super::remote::Approval>,
    dir: &Path,
    name: &str,
    state: &Status,
    rx: &mut mpsc::Receiver<Command>,
) -> Result<Option<Identity>> {
    let path = dir.join("acme-account.json");
    let account = if path.try_exists()? {
        Account::builder()?
            .from_credentials(serde_json::from_slice(&std::fs::read(path)?)?)
            .await?
    } else {
        let (acct, cred) = Account::builder()?
            .create(
                &NewAccount {
                    contact: &[],
                    terms_of_service_agreed: true,
                    only_return_existing: false,
                },
                LetsEncrypt::Production.url().to_owned(),
                None,
            )
            .await?;
        save(&path, &cred)?;
        acct
    };
    let ids = [Identifier::Dns(name.to_owned())];
    let mut order = account.new_order(&NewOrder::new(&ids)).await?;
    {
        let mut auths = order.authorizations();
        while let Some(item) = auths.next().await {
            let mut auth = item?;
            if auth.status == AuthorizationStatus::Valid {
                continue;
            }
            ensure!(auth.status == AuthorizationStatus::Pending);
            let mut challenge = auth
                .challenge(ChallengeType::Dns01)
                .context("DNS challenge")?;
            if let Some(a) = helper.as_mut() {
                let value = challenge.key_authorization().dns_value();
                update(state,"writing-txt",name,"");
                a.send(&value).await?;
                approve(a, state, "txt-written").await?;
                if !wait_dns(state, name, &value, true, rx).await {
                    return Ok(None);
                }
            } else {
                update(
                    state,
                    "dns",
                    name,
                    &challenge.key_authorization().dns_value(),
                );
                loop {
                    match rx.recv().await {
                        Some(Command::Verify) => {
                            if wait_dns(
                                state,
                                name,
                                &challenge.key_authorization().dns_value(),
                                true,
                                rx,
                            )
                            .await
                            {
                                break;
                            }
                            if state.lock().unwrap()["phase"] == "off" {
                                return Ok(None);
                            }
                        }
                        Some(Command::Cancel) | None => return Ok(None),
                        _ => continue,
                    }
                }
            }
            update(state, "verifying", name, "");
            challenge.set_ready().await?;
        }
    }
    ensure!(order.poll_ready(&RetryPolicy::default()).await? == OrderStatus::Ready);
    let key = order.finalize().await?;
    let cert = order.poll_certificate(&RetryPolicy::default()).await?;
    Ok(Some(Identity {
        name: name.into(),
        cert,
        key,
        ca: vec![],
        expires: 0,
    }))
}
async fn listen(
    dir: &Path,
    ip: Ipv4Addr,
    id: Identity,
    app: Router<Host>,
    mut host: Host,
) -> Result<axum_server::Handle<SocketAddr>> {
    ensure!(
        if host.mac_home {
            id.name == ip.to_string() && ip.is_private() && !id.ca.is_empty()
        } else {
            super::remote::valid_host(&id.name) || (matches!(id.name.as_str(), "sketos.local" | "hearth.local") && !id.ca.is_empty())
        }
    );
    let tls =
        RustlsConfig::from_pem(id.cert.as_bytes().to_vec(), id.key.as_bytes().to_vec()).await?;
    let listener = std::net::TcpListener::bind((ip, PORT))?;
    listener.set_nonblocking(true)?;
    let handle = axum_server::Handle::new();
    let server = axum_server::from_tcp_rustls(listener, tls)?.handle(handle.clone());
    host.lan = Some(ip);
    host.addr = format!("{}:{PORT}", id.name);
    let routes = app
        .layer(axum::middleware::from_fn_with_state(
            host.clone(),
            super::guard,
        ))
        .with_state(host);
    save(&dir.join("setup-https.json"), &id)?;
    tokio::spawn(async move {
        let _ = server
            .serve(routes.into_make_service_with_connect_info::<SocketAddr>())
            .await;
    });
    Ok(handle)
}
async fn worker(
    dir: PathBuf,
    ip: Ipv4Addr,
    state: Status,
    app: Router<Host>,
    host: Host,
    mut rx: mpsc::Receiver<Command>,
) {
    let path = dir.join("setup-https.json");
    let mut server = None;
    let mut pending = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Identity>(&b).ok());
    loop {
        if let Some(id) = pending.take() {
            let name = id.name.clone();
            let ca = id.ca.clone();
            let expires = id.expires;
            match listen(&dir, ip, id, app.clone(), host.clone()).await {
                Ok(handle) => {
                    server = Some(handle);
                    if !ca.is_empty() {
                        use base64::Engine;
                        use sha2::Digest;
                        let mut v = state.lock().unwrap();
                        v["ca"] = json!(base64::prelude::BASE64_STANDARD.encode(&ca));
                        v["fingerprint"] = json!(format!("{:x}", sha2::Sha256::digest(&ca)));
                        v["expires"] = json!(expires);
                    }
                    update(&state, "ready", &name, "");
                }
                Err(_) => update(&state, "error", &name, ""),
            }
        }
        match rx.recv().await {
            Some(Command::Local) if server.is_none() => {
                let name = if host.mac_home { ip.to_string() } else { "sketos.local".into() };
                pending = local_identity(&name).ok();
                if pending.is_none() {
                    update(&state, "error", &name, "")
                }
            }
            Some(Command::Choose(name)) if server.is_none() => update(&state, "address", &name, ""),
            Some(Command::Begin(name, auto)) if server.is_none() => {
                let mut helper = None;
                if auto {
                    update(&state, "authorizing", &name, "");
                    match super::remote::Approval::start(
                        json!({"directory":dir,"hostname":name,"ip":ip.to_string()}),
                    )
                    .await
                    {
                        Ok(mut a) => {
                            if approve(&mut a, &state, "address-written").await.is_err() {
                                update(&state, "error", &name, "");
                                a.finish().await;
                                continue;
                            }
                            helper = Some(a);
                        }
                        Err(_) => {
                            update(&state, "error", &name, "");
                            continue;
                        }
                    }
                }
                if wait_dns(&state, &name, &ip.to_string(), false, &mut rx).await {
                    update(&state, "ordering", &name, "");
                    match tokio::time::timeout(
                        Duration::from_secs(if auto { 180 } else { 3600 }),
                        issue(&mut helper, &dir, &name, &state, &mut rx),
                    )
                    .await
                    {
                        Ok(Ok(Some(id))) => pending = Some(id),
                        Ok(Ok(None)) => update(&state, "off", &name, ""),
                        _ => update(&state, "error", &name, ""),
                    }
                }
                if let Some(a) = helper {
                    a.finish().await
                }
            }
            Some(Command::Stop) if state.lock().unwrap()["strict"] != true => {
                if std::fs::remove_file(&path).is_ok() {
                    if let Some(handle) = server.take() {
                        handle.shutdown()
                    }
                    for k in ["ca", "fingerprint", "expires"] {
                        state.lock().unwrap()[k] = Value::Null;
                    }
                    update(&state, "off", "", "");
                }
            }
            None => break,
            _ => {}
        }
    }
}
#[test]
fn wifi_scope() {
    let home = Ipv4Addr::new(192, 168, 1, 5);
    assert!(local(home, "192.168.1.9:51000".parse().unwrap()));
    for a in [
        "192.168.2.5:90",
        "198.51.100.8:8080",
        "127.0.0.1:10",
        "[::1]:100",
    ] {
        assert!(!local(home, a.parse().unwrap()));
    }
}

fn answer(reply: &Value, name: &str, kind: u64, expected: &str) -> bool {
    if reply["Status"] != 0 || reply["TC"] == true {
        return false;
    }
    let mut matched = false;
    for a in reply["Answer"].as_array().into_iter().flatten() {
        if a["type"] != kind {
            continue;
        }
        if !a["name"]
            .as_str()
            .is_some_and(|n| n.trim_end_matches('.').eq_ignore_ascii_case(name))
        {
            return false;
        }
        let Some(data) = a["data"].as_str() else {
            return false;
        };
        if data.trim_matches('"') == expected {
            matched = true
        } else if kind == 1 {
            return false;
        }
    }
    matched
}
async fn check_dns(name: &str, expected: &str, txt: bool) -> bool {
    let query = if txt {
        format!("_acme-challenge.{name}")
    } else {
        name.into()
    };
    let kind = if txt { "TXT" } else { "A" };
    let url = format!("https://cloudflare-dns.com/dns-query?name={query}&type={kind}");
    let response=tokio::task::spawn_blocking(move||{
        std::process::Command::new("/usr/bin/python3").env_clear().args(["-I","-c",
        "import urllib.request as u,sys,signal;signal.alarm(12);sys.stdout.buffer.write(u.urlopen(u.Request(sys.argv[1],headers={'Accept':'application/dns-json'}),timeout=8).read(65536))",&url]).output()
    }).await;
    if let Ok(Ok(out)) = response
        && out.status.success()
        && let Ok(v) = serde_json::from_slice(&out.stdout)
    {
        return answer(&v, &query, if txt { 16 } else { 1 }, expected);
    }
    false
}
async fn wait_dns(
    state: &Status,
    name: &str,
    expected: &str,
    txt: bool,
    rx: &mut mpsc::Receiver<Command>,
) -> bool {
    let phase = if txt { "checking-txt" } else { "checking-a" };
    update(state, phase, name, if txt { expected } else { "" });
    for attempt in 1..=8 {
        if let Ok(mut s) = state.lock() {
            s["attempt"] = attempt.into();
        }
        let run = async {
            if attempt > 1 {
                tokio::time::sleep(Duration::from_secs(12)).await;
            }
            check_dns(name, expected, txt).await
        };
        tokio::select! {
            valid=run=>if valid{return true},
            cmd=rx.recv()=>if matches!(cmd,None|Some(Command::Cancel)){update(state,"off",name,"");return false}
        }
    }
    update(
        state,
        if txt { "retry-txt" } else { "retry-a" },
        name,
        if txt { expected } else { "" },
    );
    false
}
#[test]
fn records_must_match() {
    let host = "setup.example.org";
    let mut r =
        json!({"Status":0,"Answer":[{"name":"setup.example.org.","type":1,"data":"192.168.1.3"}]});
    assert!(answer(&r, host, 1, "192.168.1.3"));
    assert!(!answer(&r, host, 1, "192.168.1.2"));
    assert!(!answer(&r, "other.example.org", 1, "192.168.1.3"));
    r["Answer"][0]["type"] = 16.into();
    r["Answer"][0]["data"] = json!("\"live-value\"");
    assert!(answer(&r, host, 16, "live-value"));
    assert!(!answer(&r, host, 16, "stale-value"));
    r["Status"] = 3.into();
    assert!(!answer(&r, host, 16, "live-value"));
}

#[tokio::test]
async fn home_certificate_is_usable() -> Result<()> {
    let id = local_identity("hearth.local")?;
    let _tls =
        RustlsConfig::from_pem(id.cert.as_bytes().to_vec(), id.key.as_bytes().to_vec()).await?;
    assert_ne!(id.ca, local_identity("hearth.local")?.ca);
    assert_eq!(id.name, "hearth.local");
    assert!(!id.ca.is_empty());
    let dir = tempfile::tempdir()?;
    let setup = Setup {
        folder: Some(dir.path().into()),
        ..Default::default()
    };
    assert!(setup.configure_only(true).is_err());
    update(&setup.state, "ready", &id.name, "");
    assert!(setup.configure_only(true).is_ok());
    update(&setup.state, "ready", "sketos.local", "");
    assert!(setup.configure_only(true).is_ok());
    assert!(setup.strict.load(std::sync::atomic::Ordering::Acquire));
    Ok(())
}

#[test]
fn home_login_uses_public_rp_only_for_the_active_private_origin() -> Result<()> {
    use super::service::{Input, Service};
    use hearth::core::{Core, token};
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("core");
    Core::initialize(&root)?;
    let mut core = Core::open(&root)?;
    core.claim("Home", "owner", &token()?)?;
    let mut service = Service::new(core, false)?;
    let folder = tempfile::tempdir()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(folder.path(),std::fs::Permissions::from_mode(0o700))?;
    }
    service.remote = super::remote::Remote::open(folder.path().into(), 1)?;
    service.remote.change("configure","hearth.example.org","").ok().unwrap();
    *service.lan.state.lock().unwrap()=json!({"phase":"ready","name":"setup.example.org","port":8443});
    let login = |origin:&str| {
        let mut input:Input=serde_json::from_value(json!({"operation":"home"})).unwrap();
        input.origin=Some(origin.into());
        input
    };
    assert!(service.call("passkey-login","",login("https://setup.example.org")).is_err());
    let options=service.call("passkey-login","",login("https://setup.example.org:8443")).ok().unwrap();
    assert_eq!(options["options"]["rpId"],"hearth.example.org");
    service.lan.state.lock().unwrap()["name"]=json!("setup.unrelated.org");
    assert!(service.related_origin().is_none());
    Ok(())
}

#[tokio::test]
async fn mac_lan_certificate_and_boundary() -> Result<()> {
    let ip = Ipv4Addr::new(192,168,20,9);
    let id = local_identity(&ip.to_string())?;
    assert_eq!(id.name, "192.168.20.9");
    assert!(!id.ca.is_empty());
    RustlsConfig::from_pem(id.cert.into_bytes(), id.key.into_bytes()).await?;
    assert!(local(ip, "192.168.20.15:55555".parse()?));
    for peer in ["192.168.21.15:55555", "203.0.113.5:55555", "[::1]:55555"] {
        assert!(!local(ip, peer.parse()?));
    }
    assert!(Setup::default().command("local", None, None).is_err());
    Ok(())
}
