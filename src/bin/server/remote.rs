//! Optional Cloudflare connector. The HTTP listener is separate from the LAN router.
//! Only the local administrator can configure it. Device private keys stay outside Sketos.
use super::service::Failure::{self, Invalid};
use axum::http::{HeaderMap, Method, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::Write,
    path::PathBuf,
    process::{Child, Command, Stdio},
};
type Result<T> = std::result::Result<T, Failure>;
#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Config {
    hostname: String,
    #[serde(default, skip_serializing)]
    devices: Vec<Value>, // Legacy local config. No longer grants access.
    enabled: bool,
}
struct Connector {
    child: Child,
    _file: tempfile::NamedTempFile,
}
impl Drop for Connector {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
#[derive(Default)]
pub struct Remote {
    approval: std::sync::Arc<std::sync::Mutex<Value>>,
    provisioning: std::sync::Arc<std::sync::atomic::AtomicBool>,
    dir: Option<PathBuf>,
    port: u16,
    config: Config,
    gate: String,
    process: Option<Connector>,
}
fn label(s: &str) -> bool {
    (1..=63).contains(&s.len())
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
pub(super) fn valid_host(h: &str) -> bool {
    h.len() <= 253
        && h.split('.').count() >= 3
        && h.split('.').all(label)
        && h.rsplit('.').next().is_some_and(|s| {
            s.len() > 1
                && s.bytes().all(|b| b.is_ascii_lowercase())
                && !matches!(s, "localhost" | "local" | "internal")
        })
}
fn hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn one<'a>(headers: &'a HeaderMap, key: &str) -> Option<&'a str> {
    let mut values = headers.get_all(key).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}
fn permitted(c: &Config, gate: &str, h: &HeaderMap, m: &Method) -> bool {
    if !c.enabled
        || !hex(gate)
        || one(h, "host") != Some(c.hostname.as_str())
        || one(h, "x-hearth-edge") != Some(gate)
    {
        return false;
    }
    if (h.contains_key(header::ORIGIN) || !matches!(*m, Method::GET | Method::HEAD))
        && one(h, "origin") != Some(format!("https://{}", c.hostname).as_str())
    {
        return false;
    }
    !h.contains_key("x-hearth-device")
}
impl Remote {
    pub fn local_dir(core: &std::path::Path) -> Option<PathBuf> {
        if let Some(dir) = std::env::var_os("HEARTH_REMOTE_DIR") {
            return Some(dir.into());
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::DirBuilderExt;
            let path = core.join("remote-access");
            if path.is_dir() || std::fs::DirBuilder::new().mode(0o700).create(&path).is_ok() {
                return Some(path);
            }
        }
        let _ = core;
        None
    }
    pub fn open(dir: PathBuf, port: u16) -> anyhow::Result<Self> {
        anyhow::ensure!(
            dir.is_absolute() && dir.is_dir(),
            "Expected an absolute connector directory"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            anyhow::ensure!(
                dir.symlink_metadata()?.is_dir()
                    && dir.metadata()?.permissions().mode() & 0o077 == 0,
                "Connector directory must be private"
            );
        }
        let file = dir.join("remote.json");
        let config: Config = if file.try_exists()? {
            serde_json::from_slice(&std::fs::read(file)?)?
        } else {
            Config::default()
        };
        let mut config = config;
        if !config.devices.is_empty()
            || (dir.join("provision.json").exists() && !dir.join("passkeys-v1").is_file())
        {
            config.enabled = false;
        }
        let mut r = Self {
            dir: Some(dir),
            port,
            config,
            ..Default::default()
        };
        if r.config.enabled && r.launch().is_err() {
            eprintln!("Remote connector unavailable. Check Admin → Remote Access.");
        }
        Ok(r)
    }
    fn running(&mut self) -> bool {
        if self
            .process
            .as_mut()
            .is_some_and(|p| matches!(p.child.try_wait(), Ok(None)))
        {
            return true;
        }
        self.process = None;
        false
    }
    pub fn allow(&mut self, h: &HeaderMap, m: &Method) -> bool {
        permitted(&self.config, &self.gate, h, m) && self.running()
    }
    fn configured(&self) -> bool {
        self.dir.as_ref().is_some_and(|d| {
            d.join("tunnel.json").is_file()
                && d.join("edge.key").is_file()
                && (!d.join("provision.json").exists() || d.join("passkeys-v1").is_file())
        })
    }
    pub fn status(&mut self) -> Value {
        let running = self.running();
        json!({"managed":self.dir.as_ref().is_some_and(|d|d.join("passkeys-v1").is_file()),"migration":self.dir.as_ref().is_some_and(|d|d.join("provisioned").is_file() && !d.join("passkeys-v1").is_file()),"approval":self.approval.lock().unwrap().clone(),"settingUp":self.provisioning.load(std::sync::atomic::Ordering::Acquire),"configured":self.configured(),"available":self.dir.is_some(),"hostname":self.config.hostname,"enabled":self.config.enabled,"running":running})
    }
    pub fn prepare(&self, data: OAuth, address: &str) -> Result<Provision> {
        let dir = self
            .dir
            .as_ref()
            .ok_or(Invalid("Remote controls unavailable."))?;
        if self.config.enabled
            || !valid_host(&self.config.hostname)
            || self.config.hostname != data.hostname
            || data.client.is_empty()
            || data.code.is_empty()
            || data.verifier.len() != 43
            || !data
                .verifier
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            || data.redirect != format!("{address}/admin/remote-access")
        {
            return Err(Invalid(
                "Check the hostname and local address, then authorize again.",
            ));
        }
        if self
            .provisioning
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            return Err(Failure::Busy);
        }
        let mut params = json!(data);
        params["directory"] = json!(dir);
        Ok(Provision(self.provisioning.clone(), params))
    }
    fn launch(&mut self) -> Result<()> {
        if !self.configured() {
            return Err(Invalid(
                "Finish connector setup before starting the tunnel.",
            ));
        }

        let dir = self
            .dir
            .as_ref()
            .ok_or(Invalid("Connector directory unavailable."))?;
        let host = &self.config.hostname;
        if !valid_host(host) {
            return Err(Invalid("Set a hostname first."));
        }
        #[cfg(unix)]
        for file in ["edge.key", "tunnel.json"] {
            use std::os::unix::fs::PermissionsExt;
            if !dir
                .join(file)
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o077 == 0)
            {
                return Err(Invalid(
                    "Provide private edge.key and tunnel.json files with mode 0600.",
                ));
            }
        }
        let gate = std::fs::read_to_string(dir.join("edge.key")).unwrap_or_default();
        if !hex(gate.trim()) {
            return Err(Invalid("Provision the private 64-hex edge.key first."));
        }
        let credential = dir.join("tunnel.json");
        let id = std::fs::read(&credential)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v["TunnelID"].as_str().map(str::to_owned))
            .filter(|s| {
                s.len() == 36
                    && s.bytes().enumerate().all(|(i, b)| {
                        if matches!(i, 8 | 13 | 18 | 23) {
                            b == b'-'
                        } else {
                            b.is_ascii_hexdigit()
                        }
                    })
            })
            .ok_or(Invalid(
                "Install a locally managed tunnel credential as tunnel.json.",
            ))?;
        let mut file = tempfile::Builder::new()
            .suffix(".yml")
            .tempfile_in(dir)
            .map_err(|_| Failure::Internal)?;
        writeln!(file,"tunnel: {id}\ncredentials-file: {}\ningress:\n  - hostname: {host}\n    service: http://127.0.0.1:{}\n  - service: http_status:404",json!(credential),self.port).map_err(|_|Failure::Internal)?;
        let exe = std::env::var_os("HEARTH_CLOUDFLARED")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                if dir.join("cloudflared").is_file() {
                    dir.join("cloudflared")
                } else {
                    "/usr/bin/cloudflared".into()
                }
            });
        if exe == dir.join("cloudflared") {
            use sha2::{Digest, Sha256};
            let mut hash = Sha256::new();
            let mut file = std::fs::File::open(&exe).map_err(|_| Failure::Internal)?;
            std::io::copy(&mut file, &mut hash).map_err(|_| Failure::Internal)?;
            if !matches!(
                format!("{:x}", hash.finalize()).as_str(),
                "758796d8fdea3c095a6899865e50a7a80b99d12d63a6e0e881ac14dcb1da51c2"
                    | "4dcab96c353485a9b7f3919c2762f2875560553469460c821a696b6f16e2d947"
            ) {
                return Err(Invalid("Unrecognized cloudflared build."));
            }
        }
        if !exe.is_absolute() {
            return Err(Invalid("Use an absolute cloudflared path."));
        }
        let child = Command::new(exe)
            .env_clear()
            .args(["tunnel", "--no-autoupdate", "--config"])
            .arg(file.path())
            .args(["run", &id])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Invalid("Could not start cloudflared. Check the server installation."))?;
        self.gate = gate.trim().to_owned();
        self.process = Some(Connector { child, _file: file });
        Ok(())
    }
    fn save(&self, c: &Config) -> Result<()> {
        let dir = self
            .dir
            .as_ref()
            .ok_or(Invalid("Provision the local connector first."))?;
        let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| Failure::Internal)?;
        serde_json::to_writer(&mut file, c).map_err(|_| Failure::Internal)?;
        file.as_file().sync_all().map_err(|_| Failure::Internal)?;
        file.persist(dir.join("remote.json"))
            .map_err(|_| Failure::Internal)?;
        Ok(())
    }
    pub fn change(&mut self, op: &str, value: &str, _name: &str) -> Result<Value> {
        if self.provisioning.load(std::sync::atomic::Ordering::Acquire) {
            return Err(Failure::Busy);
        }
        let mut c = self.config.clone();
        match op {
            "configure" => {
                let h = value.trim().to_ascii_lowercase();
                if c.enabled || !valid_host(&h) {
                    return Err(Invalid(
                        "Stop the connector and enter a public subdomain without a scheme or path.",
                    ));
                }
                if h != c.hostname
                    && self
                        .dir
                        .as_ref()
                        .is_some_and(|d| d.join("provision.json").is_file())
                {
                    return Err(Invalid(
                        "This connector is bound to its Cloudflare hostname.",
                    ));
                }
                c.hostname = h;
            }
            "start" => {
                if self.running() {
                    return Err(Failure::Conflict);
                }
                self.launch()?;
                c.enabled = true;
            }
            "stop" => c.enabled = false,
            _ => return Err(Invalid("Unknown connector action.")),
        }
        if let Err(e) = self.save(&c) {
            self.process = None;
            return Err(e);
        }
        if !c.enabled {
            self.process = None;
            self.gate.clear();
        }
        self.config = c;
        Ok(self.status())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OAuth {
    hostname: String,
    client: String,
    redirect: String,
    code: String,
    verifier: String,
}
pub struct Provision(std::sync::Arc<std::sync::atomic::AtomicBool>, Value);
impl Drop for Provision {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}
impl Provision {
    pub fn run(self) -> Result<Value> {
        // Keep the grant in the process pipe. Never send a token to the browser.
        let mut child = Command::new("/usr/bin/python3")
            .env_clear()
            .args([
                "-I",
                "-c",
                concat!(include_str!("cloudflare.py"), "\nprint(json.dumps(main()))"),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Invalid("Install Python 3 on the server to configure Cloudflare."))?;
        let wrote = serde_json::to_writer(child.stdin.take().ok_or(Failure::Internal)?, &self.1);
        let out = child.wait_with_output().map_err(|_| Failure::Internal)?;
        if wrote.is_err() || !out.status.success() {
            return Err(Invalid(
                "Setup interrupted. Review Cloudflare before retrying.",
            ));
        }
        serde_json::from_slice(&out.stdout).map_err(|_| Failure::Internal)
    }
}

pub(super) struct Approval {
    child: tokio::process::Child,
    lines: tokio::io::Lines<tokio::io::BufReader<tokio::process::ChildStdout>>,
}
impl Approval {
    pub async fn start(params: Value) -> anyhow::Result<Self> {
        use tokio::io::AsyncBufReadExt;
        let mut child = tokio::process::Command::new("/usr/bin/python3")
            .env_clear()
            .args([
                "-I",
                "-c",
                concat!(
                    include_str!("cloudflare.py"),
                    "\n",
                    include_str!("device.py")
                ),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let lines = tokio::io::BufReader::new(child.stdout.take().unwrap()).lines();
        let mut a = Self { child, lines };
        a.send(&params.to_string()).await?;
        Ok(a)
    }
    pub async fn send(&mut self, text: &str) -> anyhow::Result<()> {
        use tokio::io::AsyncWriteExt;
        self.child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(format!("{text}\n").as_bytes())
            .await?;
        Ok(())
    }
    pub async fn next(&mut self) -> anyhow::Result<Value> {
        let line = self
            .lines
            .next_line()
            .await?
            .ok_or_else(|| anyhow::anyhow!("helper stopped"))?;
        Ok(serde_json::from_str(&line)?)
    }
    pub async fn finish(mut self) {
        self.child.stdin.take();
        let _ = self.child.wait().await;
    }
}
impl Remote {
    pub fn hostname(&self) -> &str {
        &self.config.hostname
    }
    pub fn authorize(&mut self, hostname: Option<&str>) -> Result<Value> {
        let dir = self.dir.as_ref().ok_or(Failure::Forbidden)?;
        if self.config.enabled
            || hostname != Some(&self.config.hostname)
            || !valid_host(&self.config.hostname)
        {
            return Err(Failure::Conflict);
        }
        if self
            .provisioning
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            return Err(Failure::Busy);
        }
        let guard = Provision(self.provisioning.clone(), Value::Null);
        let params = json!({"directory":dir,"hostname":self.config.hostname});
        let status = self.approval.clone();
        let update = move |value: Value| {
            *status.lock().unwrap() = value;
        };
        update(json!({"phase":"preparing"}));
        tokio::spawn(async move {
            let _guard = guard;
            if let Ok(mut a) = Approval::start(params).await {
                while let Ok(v) = a.next().await {
                    let done = matches!(v["phase"].as_str(), Some("failed" | "complete"));
                    update(v);
                    if done {
                        a.finish().await;
                        return;
                    }
                }
            }
            update(
                json!({"phase":"failed","message":"Cloudflare setup was interrupted. Check your dashboard before retrying."}),
            );
        });
        Ok(self.status())
    }
}
