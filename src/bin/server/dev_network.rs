//! Development gateway metadata. Never enabled in a release or installed service.
use axum::http::HeaderMap;
use std::{net::IpAddr, path::PathBuf, time::Duration};
fn runtime() -> Option<PathBuf> {
    (std::env::var_os("HEARTH_DEV_ASSETS").as_deref() == Some(std::ffi::OsStr::new("1")))
        .then(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/dev"))
}
fn forwarded_peer(headers: &HeaderMap, peer: IpAddr) -> Option<IpAddr> {
    if !peer.is_loopback() {
        return None;
    }
    let token = runtime().and_then(|path| std::fs::read_to_string(path.join("lan-token")).ok())?;
    if token.trim().len() < 32
        || headers
            .get("x-hearth-proxy")
            .is_none_or(|value| value.as_bytes() != token.trim().as_bytes())
    {
        return None;
    }
    headers
        .get("x-hearth-peer")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
}
pub fn peer(headers: &HeaderMap, peer: IpAddr) -> IpAddr {
    forwarded_peer(headers, peer).unwrap_or(peer)
}
pub fn local_client(headers: &HeaderMap, peer: IpAddr) -> bool {
    if !peer.is_loopback() {
        return false;
    }
    if !headers.contains_key("x-hearth-proxy") {
        return true;
    }
    let Some(ip) = forwarded_peer(headers, peer) else {
        return false;
    };
    if ip.is_loopback() {
        return true;
    }
    sysinfo::Networks::new_with_refreshed_list().is_ok_and(|networks| {
        networks.iter().any(|(_, network)| {
            network
                .ip_networks()
                .iter()
                .any(|address| address.addr == ip)
        })
    })
}
pub fn status(backend: &str) -> Option<serde_json::Value> {
    let runtime = runtime()?;
    let read = |name: &str| -> Option<serde_json::Value> {
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(runtime.join(name)).ok()?).ok()?;
        (value["backend"].as_str() == Some(backend)).then_some(value)
    };
    let mut value = read("lan-config.json")?;
    if value["enabled"] != true {
        return None;
    }
    let path = runtime.join("lan.json");
    if path
        .metadata()
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.elapsed().ok())
        .is_some_and(|age| age <= Duration::from_secs(30))
        && let Some(mut live) = read("lan.json")
        && live["url"] == value["url"]
        && live["revision"] == value["revision"]
    {
        if live.get("ready").is_none() {
            live["ready"] = true.into();
        }
        return Some(live);
    }
    value["ready"] = false.into();
    Some(value)
}
#[cfg(target_os = "macos")]
pub fn available() -> bool {
    runtime().is_some()
}
#[cfg(target_os = "macos")]
pub fn change(hostname: &str, backend: &str, enabled: bool) -> anyhow::Result<()> {
    use std::{
        process::{Command, Stdio},
        sync::atomic::{AtomicBool, Ordering},
    };
    static PENDING: AtomicBool = AtomicBool::new(false);
    anyhow::ensure!(
        !PENDING.swap(true, Ordering::SeqCst),
        "another network authorization is pending"
    );
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            PENDING.store(false, Ordering::SeqCst);
        }
    }
    let _guard = Guard;
    anyhow::ensure!(hearth::core::valid_hostname(hostname), "invalid hostname");
    let port = backend.parse::<std::net::SocketAddr>()?.port();
    let mut command = Command::new("/usr/bin/python3");
    command
        .arg(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/dev-lan.py"))
        .args(["--hostname", hostname, "--port", &port.to_string()]);
    if !enabled {
        command.arg("--disable");
    }
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    anyhow::ensure!(
        status.success(),
        "LAN setup was cancelled or could not finish"
    );
    Ok(())
}
