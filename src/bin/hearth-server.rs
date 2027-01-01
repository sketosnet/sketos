//! Local administration endpoint. Optional first-party resources share the local policy boundary.
#[cfg(unix)]
#[path = "server/control.rs"]
mod control;
#[path = "server/file_api.rs"]
mod file_api;
#[path = "server/finances_api.rs"]
mod finances_api;
#[path = "server/drive_import.rs"]
mod drive_import;
#[cfg(all(unix, any(target_os = "macos", test)))]
#[path = "server/library_setup.rs"]
mod library_setup;
#[cfg(target_os = "macos")]
#[path = "server/machine.rs"]
mod machine;
#[path = "server/monitor/mod.rs"]
mod monitor;
#[path = "server/music_organizer.rs"]
mod music_organizer;
#[path = "server/photo_worker.rs"]
mod photo_worker;
#[path = "server/photos_api.rs"]
mod photos_api;
#[path = "server/lan_https.rs"]
mod lan_https;
#[path = "server/remote.rs"]
mod remote;
#[path = "server/service.rs"]
mod service;
#[path = "server/shortcuts.rs"]
mod shortcuts;
#[path = "server/vault_music.rs"]
mod vault_music;

#[cfg(debug_assertions)]
#[path = "server/dev_network.rs"]
mod dev_network;

use anyhow::Result;
use axum::{
    Json, Router,
    extract::{ConnectInfo, DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{Next, from_fn_with_state},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use clap::Parser;
use hearth::core::Core;
use service::{Input, Service};
use std::{
    io::Write,
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Parser)]
#[command(about = "Run Sketos Core on this computer. Leave Terminal open. Stop with Ctrl+C.")]
struct Args {
    /// Private Core directory, separate from installations and application data.
    #[arg(long)]
    data: PathBuf,
    /// Prepare an empty server for first claim. Requires a new directory.
    #[arg(long)]
    init: bool,
    /// Prepare a new private Core directory and exit, without opening a listener.
    #[arg(long, conflicts_with_all = ["init", "open"])]
    init_only: bool,
    #[arg(long, default_value_t = 8787)]
    port: u16,
    /// Additional trusted local Unix account (numeric UID) allowed to operate the CLI.
    #[cfg(unix)]
    #[arg(long)]
    control_uid: Option<u32>,
    /// Optional pathname socket for the local CLI. Linux defaults to an abstract socket.
    #[cfg(unix)]
    #[arg(long)]
    control_socket: Option<PathBuf>,
    /// Open the local console in the default macOS browser.
    #[arg(long)]
    open: bool,
    /// Dedicated launchd job. Only valid in the provisioned machine store.
    #[cfg(target_os = "macos")]
    #[arg(long, hide = true, conflicts_with_all = ["init", "init_only", "open"])]
    mac_service: bool,
}

#[derive(Clone)]
struct Host {
    mac_home: bool,
    https_state:Arc<Mutex<serde_json::Value>>,
    https_only:Arc<std::sync::atomic::AtomicBool>,
    remote: bool,
    lan: Option<std::net::Ipv4Addr>,
    photo_results: Arc<Mutex<std::collections::VecDeque<photos_api::UploadResult>>>,
    photo_upload: Arc<Mutex<Vec<photos_api::PendingUpload>>>,
    addr: String,
    service: Arc<Mutex<Service>>,
}

impl Host {
    // A slow disk commit must not tie up an async executor thread waiting on
    // the service mutex. Keep the existing per-chunk playback authorization.
    fn playback_lock(&self) -> std::io::Result<std::sync::MutexGuard<'_, Service>> {
        match self.service.try_lock() {
            Ok(guard) => Ok(guard),
            Err(std::sync::TryLockError::WouldBlock) => {
                tokio::task::block_in_place(|| self.service.lock())
                    .map_err(|_| std::io::Error::other("Server unavailable"))
            }
            Err(_) => Err(std::io::Error::other("Server unavailable")),
        }
    }
}

// HTTP/2 carries the target in :authority, which Hyper exposes on the URI.
// Require at least one authority and reject ambiguous or conflicting values.
fn tls_authority(req: &Request, expected: &str) -> bool {
    let mut values = req.headers().get_all(header::HOST).iter();
    let host = values.next();
    let authority = req.uri().authority();
    values.next().is_none()
        && (host.is_some() || authority.is_some())
        && host.is_none_or(|value| value.as_bytes() == expected.as_bytes())
        && authority.is_none_or(|value| value.as_str() == expected)
        && req.uri().scheme_str().is_none_or(|scheme| scheme == "https")
}

#[test]
fn private_https_requires_an_unambiguous_authority() {
    let expected = "setup.example.org:8443";
    let check = |uri: &str, hosts: &[&str]| {
        let mut builder = Request::builder().uri(uri);
        for host in hosts { builder = builder.header(header::HOST, *host); }
        tls_authority(&builder.body(axum::body::Body::empty()).unwrap(), expected)
    };
    let h2 = "https://setup.example.org:8443/admin/remote-access";
    assert!(check(h2, &[]));
    assert!(check(h2, &[expected]));
    assert!(!check("https://setup.example.org/", &[]));
    assert!(!check("https://setup.example.org:443/", &[]));
    assert!(check("/", &[expected]));
    assert!(!check("/", &[]));
    assert!(!check(h2, &["wrong.example.org:8443"]));
    assert!(!check(h2, &[expected, expected]));
    assert!(!check("https://wrong.example.org:8443/", &[expected]));
    assert!(!check("http://setup.example.org:8443/", &[]));
}

fn browser_key<'a>(headers: &'a HeaderMap, prefix: &str) -> Option<&'a str> {
    headers.get(header::COOKIE)?.to_str().ok()?.split(';')
        .find_map(|part| part.trim().strip_prefix(prefix))
}

async fn guard(State(host): State<Host>, mut req: Request, next: Next) -> Response {
    let h = req.headers();
    if let Some(ip)=host.lan {
        let peer=req.extensions().get::<ConnectInfo<std::net::SocketAddr>>();
        if !peer.is_some_and(|peer|lan_https::local(ip,peer.0)) ||
            !tls_authority(&req, &host.addr) ||
            (req.method()!=axum::http::Method::GET || h.contains_key(header::ORIGIN)) &&
            h.get(header::ORIGIN).and_then(|v|v.to_str().ok())!=Some(format!("https://{}",host.addr).as_str()) {
            return StatusCode::FORBIDDEN.into_response();
        }
    } else if host.remote {
        let path = req.uri().path();
        // A browser may send the private origin when resolving the public RP.
        // Only the read-only WebAuthn manifest can receive that cross-origin request.
        let manifest = path=="/.well-known/webauthn" && req.method()==axum::http::Method::GET;
        if manifest && h.contains_key(header::ORIGIN) {
            let allowed=host.playback_lock().ok().and_then(|s|s.related_origin());
            if !allowed.as_ref().is_some_and(|o|h.get(header::ORIGIN).is_some_and(|v|v.as_bytes()==o.as_bytes())) {
                return StatusCode::FORBIDDEN.into_response();
            }
            req.headers_mut().remove(header::ORIGIN);
        }
        let h=req.headers();
        let path=req.uri().path();
        if path == "/health" || !host.playback_lock().is_ok_and(|mut service| {
                if path == "/admin" || path.starts_with("/admin/") {
                    let view = matches!(path, "/admin" | "/admin/overview" | "/admin/performance"
                        | "/admin/storage" | "/admin/import" | "/admin/activity" | "/admin/logs" | "/admin/updates");
                    if !view || req.method() != axum::http::Method::GET
                        || !browser_key(h, "__Host-hearth-browser=").is_some_and(|key| service.public_admin(key)) {
                        return false;
                    }
                }
                let mut auth = h.get_all(header::AUTHORIZATION).iter();
                let allowed = auth.next().is_none_or(|v| v.to_str().ok()
                    .and_then(|s| s.strip_prefix("Bearer "))
                    .is_some_and(|key|service.public_session(key)));
                allowed && auth.next().is_none() && service.remote.allow(h, req.method())
            }) {
            return StatusCode::FORBIDDEN.into_response();
        }
        req.headers_mut().remove("x-hearth-edge");
        req.headers_mut().remove("x-hearth-device");
        req.headers_mut().insert("x-hearth-proxy", "remote".parse().unwrap());
    } else if h.get(header::HOST).and_then(|v| v.to_str().ok()) != Some(&host.addr)
        || h.get(header::ORIGIN)
            .is_some_and(|v| v.as_bytes() != format!("http://{}", host.addr).as_bytes())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    // Remote administrator credentials (including app scopes) cannot be
    // replayed against a private listener to gain unrestricted privileges.
    if !host.remote
        && let Some(key) = req.headers().get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok()).and_then(|s| s.strip_prefix("Bearer "))
        && !host.playback_lock().is_ok_and(|s| !s.remote_admin_credential(key))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !host.remote && host.lan.is_none() && host.https_only.load(std::sync::atomic::Ordering::Acquire) {
        let path=req.uri().path();
        // The deployment health check compares public static assets on loopback.
        let asset=path=="/health" || (path.matches('/').count()==1 && [".css",".js",".mjs"].iter().any(|suffix|path.ends_with(suffix)));
        if req.method()!=axum::http::Method::GET{return StatusCode::FORBIDDEN.into_response()}
        if !asset {
            // Existing households keep the hostname on their installed certificate.
            let legacy = host.https_state.lock().is_ok_and(|s| s["name"]=="hearth.local");
            let url = if legacy { "https://hearth.local:8443/" } else { "https://sketos.local:8443/" };
            return axum::response::Redirect::temporary(url).into_response()
        }
    }
    let guest = req.uri().path() == "/guest";
    let mut response = next.run(req).await;
    let h = response.headers_mut();
    h.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    h.insert(header::CONTENT_SECURITY_POLICY,
        "default-src 'self'; img-src 'self' https://i.discogs.com; style-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'".parse().unwrap());
    if guest {
        h.insert(header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; script-src 'self'; connect-src 'self'; img-src 'self' blob:; style-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'".parse().unwrap());
        h.insert("x-robots-tag", "noindex, nofollow".parse().unwrap());
    }
    h.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    h.insert(header::REFERRER_POLICY, "no-referrer".parse().unwrap());
    response
}

async fn api(
    State(host): State<Host>,
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
    Path(action): Path<String>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    #[cfg(debug_assertions)]
    let network_local = dev_network::local_client(&headers, peer.ip());
    #[cfg(not(debug_assertions))]
    let network_local = false;
    if action=="drive-import" && (host.remote || host.lan.is_some() || !peer.ip().is_loopback()
        || !headers.contains_key(header::ORIGIN)
        || ["x-forwarded-for","x-hearth-proxy","forwarded","cf-connecting-ip","x-real-ip"].iter().any(|key| headers.contains_key(*key))) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if action=="local-https" && ((host.mac_home && host.lan.is_some()) || host.remote||!headers.contains_key(header::ORIGIN)) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if matches!(action.as_str(),"remote"|"passkey-invite") && (host.remote || (host.lan.is_none() && !peer.ip().is_loopback())
        || ["x-forwarded-for","x-hearth-proxy","forwarded","cf-connecting-ip","x-real-ip"]
            .iter().any(|key|headers.contains_key(*key))
        || !headers.contains_key(header::ORIGIN)) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if action == "dev-network" && !network_local {
        return StatusCode::FORBIDDEN.into_response();
    }
    // The cookie gates remote admin shell navigation and same-origin bootstrap. Other
    // endpoints continue to require explicit bearer or app-scoped credentials.
    let remote = host.remote;
    let secure = remote || host.lan.is_some();
    let prefix = if secure { "__Host-hearth-browser=" } else { "hearth-browser=" };
    let browser_cookie = browser_key(&headers, prefix).unwrap_or("").to_owned();
    let mut bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .unwrap_or("")
        .to_owned();
    if action == "browser-session" && bearer.is_empty() {
        bearer = browser_cookie.clone();
    }
    let cookie_action = action.clone();
    let cookie_matches = !bearer.is_empty() && bearer == browser_cookie;
    if !matches!(action.as_str(), "save-item" | "family" | "spaces") && body.len() > 8192 {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    let mut params: Input = if body.is_empty() {
        Input::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(data) => data,
            Err(_) => return (StatusCode::BAD_REQUEST, "Invalid request.").into_response(),
        }
    };
    if action=="local-https" && params.operation=="strict" && (host.lan.is_none() || !matches!(host.addr.as_str(),"hearth.local:8443"|"sketos.local:8443")){return StatusCode::FORBIDDEN.into_response()}
    params.public = remote;
    if action.starts_with("passkey-") {
        if !secure && action!="passkey-invite" {return StatusCode::FORBIDDEN.into_response()}
        let Some(origin)=headers.get(header::ORIGIN).and_then(|o|o.to_str().ok()) else{return StatusCode::FORBIDDEN.into_response()};
        // The guard has already checked the exact TLS origin and Host.
        params.origin=Some(origin.to_owned());
    }
    let agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    #[cfg(target_os = "macos")]
    let retry_host = host.clone();
    #[cfg(target_os = "macos")]
    let retry_action = action.clone();
    #[cfg(target_os = "macos")]
    let retry_bearer = bearer.clone();
    #[cfg(target_os = "macos")]
    let retry_body = body.clone();
    #[cfg(all(debug_assertions, target_os = "macos"))]
    let dev_backend = host.addr.clone();
    #[cfg(debug_assertions)]
    let client_ip = dev_network::peer(&headers, peer.ip());
    #[cfg(not(debug_assertions))]
    let client_ip = peer.ip();
    let result = tokio::task::spawn_blocking(move || {
        let mut service = host
            .service
            .lock()
            .map_err(|_| service::Failure::Internal)?;
        if remote && action=="browser-session" && !service.public_session(&bearer) {
            return Err(service::Failure::Denied);
        }
        if remote && !service.member_request(&action,&bearer,&params) {
            return Err(service::Failure::Forbidden);
        }
        if action == "remote" && params.operation == "provision" {
            let data=params.authorization.take().ok_or(service::Failure::Invalid("Authorize Cloudflare first."))?;
            service.call(&action, &bearer, params)?;
            let scheme=if host.lan.is_some(){"https"}else{"http"};
            let request=service.remote.prepare(data,&format!("{scheme}://{}",host.addr))?;
            drop(service);
            return request.run();
        }
        let result = service.call(&action, &bearer, params);
        #[cfg(debug_assertions)]
        let result = result.map(|mut body| {
            if action == "status"
                && let Some(network) = dev_network::status(&host.addr)
            {
                body["devNetwork"] = network;
            }
            #[cfg(target_os = "macos")]
            if action == "status" && dev_network::available() {
                body["devLanAvailable"] = true.into();
                body["devLanLocal"] = network_local.into();
            }
            body
        });
        if matches!(action.as_str(), "claim" | "login" | "passkey-finish" | "passkey-unlock")
            && let Ok(body) = &result
            && let Some(token) = body["token"].as_str()
        {
            service.record_client(token, client_ip, &agent);
        }
        result
    })
    .await;
    let attributes = if secure { "Path=/; Secure; HttpOnly; SameSite=Strict" } else { "Path=/api; HttpOnly; SameSite=Strict" };
    let clear = || format!("{prefix}; {attributes}; Max-Age=0");
    match result {
        Ok(Ok(body)) => {
            let cookie=if matches!(cookie_action.as_str(),"claim"|"login"|"passkey-finish"|"passkey-unlock"|"browser-session"){
                let ttl = body["adminSecondsLeft"].as_u64().unwrap_or(31536000);
                body["token"].as_str().map(|token|format!("{prefix}{token}; {attributes}; Max-Age={ttl}"))
            }else if cookie_matches&&matches!(cookie_action.as_str(),"logout"|"change-password"){
                Some(clear())
            }else{None};
            let mut response=Json(body).into_response();
            if let Some(cookie)=cookie && let Ok(value)=header::HeaderValue::from_str(&cookie){
                response.headers_mut().append(header::SET_COOKIE,value);
            }
            response
        },
        #[cfg(all(debug_assertions, target_os = "macos"))]
        Ok(Err(service::Failure::DevNetwork { hostname, enabled })) => {
            match tokio::task::spawn_blocking(move || dev_network::change(&hostname, &dev_backend, enabled)).await {
                Ok(Ok(())) => Json(serde_json::json!({})).into_response(),
                _ => service::Failure::Invalid("LAN setup was cancelled or could not finish. Enable it on the server Mac and approve the macOS prompt.").into_response(),
            }
        }
        #[cfg(target_os = "macos")]
        Ok(Err(service::Failure::LibrarySetup(path))) => {
            let setup = tokio::task::spawn_blocking(move || {
                library_setup::authorize(std::path::Path::new(&path))
            })
            .await;
            match setup {
                Ok(Ok(())) => tokio::task::spawn_blocking(move || {
                    let params = serde_json::from_slice::<Input>(&retry_body)
                        .map_err(|_| service::Failure::Invalid("Invalid request."))?;
                    retry_host
                        .service
                        .lock()
                        .map_err(|_| service::Failure::Internal)?
                        .call(&retry_action, &retry_bearer, params)
                })
                .await
                .map_or_else(
                    |_| service::Failure::Internal.into_response(),
                    |result| match result {
                        Ok(body) => Json(body).into_response(),
                        Err(error) => error.into_response(),
                    },
                ),
                Ok(Err(error)) => {
                    hearth::diagnostics::write("server", "WARN", format_args!("Native Library setup failed: {error:#}"));
                    service::Failure::Invalid(
                        "Library folder setup was cancelled or could not finish.",
                    )
                    .into_response()
                }
                Err(_) => service::Failure::Internal.into_response(),
            }
        }
        Ok(Err(err)) => {
            let mut response=err.into_response();
            if cookie_action=="browser-session" && cookie_matches && response.status()==StatusCode::UNAUTHORIZED {
                response.headers_mut().append(header::SET_COOKIE,clear().parse().unwrap());
            }
            response
        },
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn note(
    State(host): State<Host>,
    Path(id): Path<String>,
    method: axum::http::Method,
    uri: axum::http::Uri,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .unwrap_or("")
        .to_owned();
    let metadata = uri.path().ends_with("/meta");
    let put = method == axum::http::Method::PUT;
    let condition = headers
        .get(header::IF_MATCH)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
        .to_owned();
    if put
        && headers
            .get(header::CONTENT_TYPE)
            .and_then(|h| h.to_str().ok())
            .and_then(|h| h.split(';').next())
            != Some("text/markdown")
    {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }
    if put && condition.is_empty() {
        return StatusCode::PRECONDITION_REQUIRED.into_response();
    }
    let Ok(text) = String::from_utf8(body.to_vec()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let resource = format!("/resources/{id}");
    let reply = tokio::task::spawn_blocking(move || {
        let mut service = host
            .service
            .lock()
            .map_err(|_| service::Failure::Internal)?;
        service.note_http(&token, &id, metadata, put.then_some((&condition, text)))
    })
    .await;
    match reply {
        Ok(Ok((content, number))) => {
            let mut response = if put {
                StatusCode::NO_CONTENT.into_response()
            } else {
                content.into_response()
            };
            response
                .headers_mut()
                .insert(header::ETAG, format!("\"{number}\"").parse().unwrap());
            let (mime, link) = if metadata {
                (
                    "text/turtle; charset=utf-8",
                    format!("<{resource}>; rel=\"describes\""),
                )
            } else {
                (
                    "text/markdown; charset=utf-8",
                    format!(
                        "<{resource}/meta>; rel=\"describedby\", <http://www.w3.org/ns/ldp#NonRDFSource>; rel=\"type\""
                    ),
                )
            };
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, mime.parse().unwrap());
            response
                .headers_mut()
                .insert(header::LINK, link.parse().unwrap());
            response
        }
        Ok(Err(e)) => e.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

// Release programs always serve embedded assets. The local watcher explicitly
// opts debug builds into reading this checkout's UI files on each request.
fn web_asset(name: &str, embedded: &'static str) -> String {
    #[cfg(debug_assertions)]
    if std::env::var_os("HEARTH_DEV_ASSETS").as_deref() == Some(std::ffi::OsStr::new("1")) {
        // The Mini keeps developer homes hidden from its service account.
        // Its watcher publishes UI assets to a separate read-only code folder.
        let folder = std::env::var_os("HEARTH_DEV_ASSET_ROOT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("web"));
        let path = folder.join(name);
        if let Ok(contents) = std::fs::read_to_string(path) {
            return contents;
        }
    }
    let _ = name;
    embedded.to_owned()
}

#[tokio::main]
async fn main() -> Result<()> {
    #[cfg(unix)]
    if let Some(args) = control::cli_args() {
        return control::client(args).await;
    }
    #[cfg(target_os = "macos")]
    {
        let raw: Vec<_> = std::env::args_os().collect();
        if raw.get(1).is_some_and(|value| value == "--setup-library") {
            return library_setup::run_privileged(&raw[2..]);
        }
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--family-worker")) {
        return hearth::workspace::family::worker();
    }
    let args = Args::parse();
    if args.init_only {
        Core::initialize(&args.data)?;
        return Ok(());
    }
    let listener =
        tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, args.port)).await?;
    if args.init {
        Core::initialize(&args.data)?;
    }
    let addr = listener.local_addr()?.to_string();
    #[cfg(target_os = "macos")]
    let system = args.mac_service;
    #[cfg(not(target_os = "macos"))]
    let system = false;
    #[cfg(target_os = "macos")]
    if system {
        machine::prepare(&args.data, args.port)?;
    }
    let core = Core::open(&args.data)?;
    if let Err(error) = hearth::diagnostics::start(core.root()) {
        eprintln!("Sketos diagnostic log unavailable: {error:#}");
    }
    let mut service = Service::new(core, system)?;
    // A dedicated loopback socket avoids trusting forwarding headers on the LAN listener.
    let mac_home = system || cfg!(all(target_os = "macos", feature = "homebrew-mac"));
    let tunnel = if !mac_home && !service.core.needs_claim() && !service.core.system_accounts()
        && let Some(dir) = remote::Remote::local_dir(service.core.root()) {
        let socket = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST,0)).await?;
        match remote::Remote::open(dir.clone(),socket.local_addr()?.port()) {
            Ok(remote) => { service.remote=remote; service.lan.folder=Some(dir); Some(socket) }
            Err(_) => { eprintln!("Remote settings unavailable. Keeping local access only."); None }
        }
    } else { None };
    hearth::diagnostics::write(
        "storage",
        "INFO",
        format_args!("Host performance and storage monitoring started"),
    );
    hearth::diagnostics::write(
        "server",
        "INFO",
        format_args!("Sketos Core started (PID {})", std::process::id()),
    );
    let url = format!("http://{addr}/");
    let enrolling = !system && service.prepare_link(&url)?;
    let host = Host {
        mac_home,
        https_state:service.lan.state.clone(),
        https_only:service.lan.strict.clone(),
        remote: false,
        lan: None,
        photo_results: Arc::default(),
        photo_upload: Arc::default(),
        addr,
        service: Arc::new(Mutex::new(service)),
    };
    #[cfg(target_os = "macos")]
    if system {
        machine::start(&host)?;
    }
    #[cfg(unix)]
    if let Err(error) = control::start(
        host.clone(),
        listener.local_addr()?.port(),
        args.control_socket.as_deref(),
        args.control_uid,
    ) {
        hearth::diagnostics::write(
            "server",
            "WARN",
            format_args!("Local CLI unavailable: {error:#}"),
        );
    }
    vault_music::start(host.clone())?;
    music_organizer::start(host.clone())?;
    photo_worker::start(host.clone())?;
    drive_import::start(host.clone())?;
    let transfers = host.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            photos_api::expire_uploads(&transfers);
        }
    });
    let queue = host.clone();
    std::thread::Builder::new()
        .name("photo-queue".into())
        .spawn(move || {
            // Linux niceness applies to this dedicated worker and its child tools.
            #[cfg(target_os = "linux")]
            let _ = rustix::process::nice(8);
            loop {
                match photos_api::run_next(&queue) {
                    Ok(true) => continue,
                    Ok(false) => std::thread::sleep(std::time::Duration::from_millis(500)),
                    Err(error) => {
                        hearth::diagnostics::write(
                            "media",
                            "WARN",
                            format_args!("Photo queue deferred: {error:#}"),
                        );
                        std::thread::sleep(std::time::Duration::from_secs(10));
                    }
                }
            }
        })?;
    let service = Arc::downgrade(&host.service);
    std::thread::Builder::new()
        .name("household-maintenance".into())
        .spawn(move || {
            loop {
                {
                    let Some(service) = service.upgrade() else {
                        break;
                    };
                    let Ok(mut service) = service.lock() else {
                        break;
                    };
                    service.maintenance();
                }
                std::thread::sleep(std::time::Duration::from_secs(60));
            }
        })?;
    let shell = || async {
        Html(web_asset(
            "index.html",
            include_str!("../../web/index.html"),
        ))
    };
    let app = Router::new()
        .route(
            "/health",
            get(|| async {
                Json(serde_json::json!({"status": "ready", "pid": std::process::id()}))
            }),
        )
        .route("/", get(shell))
        .route("/auth-mode", get(|State(host): State<Host>| async move {
            let home = host.lan.is_some() && host.playback_lock().is_ok_and(|mut s|
                s.related_origin().is_some() && s.remote.status()["running"]==true);
            Json(serde_json::json!({"passkeyOnly":host.remote,"home":home}))
        }))
        .route("/.well-known/webauthn", get(|State(host): State<Host>| async move {
            if !host.remote {return StatusCode::NOT_FOUND.into_response();}
            let origins:Vec<_>=host.playback_lock().ok().and_then(|s|s.related_origin()).into_iter().collect();
            ([(header::ACCESS_CONTROL_ALLOW_ORIGIN,"*")],Json(serde_json::json!({"origins":origins}))).into_response()
        }))
        .route("/admin", get(shell))
        .route("/admin/{page}", get(shell))
        .route(
            "/style.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    web_asset("style.css", include_str!("../../web/style.css")),
                )
            }),
        )
        .route(
            "/controls.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    web_asset("controls.js", include_str!("../../web/controls.js")),
                )
            }),
        )
        .route(
            "/monitor.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    web_asset("monitor.js", include_str!("../../web/monitor.js")),
                )
            }),
        )
        .route(
            "/music-tools.mjs",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    web_asset("music-tools.mjs", include_str!("../../web/music-tools.mjs")),
                )
            }),
        )
        .route(
            "/audiobooks.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    web_asset("audiobooks.js", include_str!("../../web/audiobooks.js")),
                )
            }),
        )
        .route(
            "/music.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    web_asset("music.js", include_str!("../../web/music.js")),
                )
            }),
        )
        .route(
            "/drop.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    web_asset("drop.js", include_str!("../../web/drop.js")),
                )
            }),
        )
        .route(
            "/apps.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    web_asset("apps.js", include_str!("../../web/apps.js")),
                )
            }),
        )
        .route(
            "/admin.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    web_asset("admin.js", include_str!("../../web/admin.js")),
                )
            }),
        )
        .route(
            "/account.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    web_asset("account.js", include_str!("../../web/account.js")),
                )
            }),
        )
        .route("/apps/{id}", get(shortcuts::shell))
        .route("/apps/{id}/manifest.webmanifest", get(shortcuts::manifest))
        .route("/apps/{id}/icon.png", get(shortcuts::icon))
        .route("/finances.js", get(|| async {
            ([(header::CONTENT_TYPE, "text/javascript")], web_asset("finances.js", include_str!("../../web/finances.js")))
        }))
        .route("/finances.css", get(|| async {
            ([(header::CONTENT_TYPE, "text/css")], web_asset("finances.css", include_str!("../../web/finances.css")))
        }))
        // A recovery file contains up to 12 MiB of ciphertext, base64 encoded.
        .route("/finances-api", post(finances_api::handle).layer(DefaultBodyLimit::max(18 * 1024 * 1024)))
        .merge(file_api::router())
        .merge(photos_api::router())
        .route("/api/{action}", post(api))
        .route("/resources/{id}/meta", get(note))
        .route("/resources/{id}", get(note).put(note))
        .layer(DefaultBodyLimit::max(7 * 1024 * 1024));
    #[cfg(target_os = "macos")]
    if mac_home {
        let home = host.clone();
        let routes = app.clone();
        tokio::spawn(async move {
            loop {
                if let Ok(networks) = sysinfo::Networks::new_with_refreshed_list() {
                    let mut addresses: Vec<_> = networks.iter()
                        .filter(|(name, _)| name.as_encoded_bytes().starts_with(b"en"))
                        .flat_map(|(_, net)| net.ip_networks())
                        .filter_map(|n| match n.addr {
                            std::net::IpAddr::V4(ip) if ip.is_private() => Some(ip),
                            _ => None,
                        }).collect();
                    addresses.sort();
                    addresses.dedup();
                    if let [ip] = addresses.as_slice()
                        && let Ok(mut service) = home.playback_lock()
                        && !service.core.needs_claim() {
                        let dir = service.core.root().join("home-https");
                        if std::fs::create_dir_all(&dir).is_ok() {
                            service.lan.mac_home(routes, home.clone(), dir, *ip);
                            break;
                        }
                    }
                }
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
        });
    }
    if let Some(socket)=tunnel {
        host.service.lock().unwrap().lan.spawn(app.clone(),host.clone());
        let mut endpoint=host.clone();
        endpoint.remote=true;
        let routes=app.clone().layer(from_fn_with_state(endpoint.clone(),guard)).with_state(endpoint);
        tokio::spawn(async move {
            if axum::serve(socket,routes.into_make_service_with_connect_info::<std::net::SocketAddr>()).await.is_err(){
                eprintln!("Remote listener stopped.");
            }
        });
    }
    let shutdown_service=host.service.clone();
    let app = app.layer(from_fn_with_state(host.clone(), guard))
        .with_state(host);
    #[cfg(target_os = "macos")]
    if system {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            term.recv().await;
        })
        .await?;
        return Ok(());
    }
    if enrolling {
        println!("Open the private setup-link file inside your Core directory. Stop with Ctrl+C.");
    } else {
        println!("Sketos Core is running locally. Stop with Ctrl+C.");
    }
    println!("{url}");
    std::io::stdout().flush()?;
    #[cfg(target_os = "macos")]
    if args.open
        && !enrolling
        && !std::process::Command::new("open")
            .arg(&url)
            .status()
            .is_ok_and(|s| s.success())
    {
        eprintln!("Open the link above in your browser.");
    }
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        let _=tokio::task::spawn_blocking(move || {
            if let Ok(mut service)=shutdown_service.lock() { service.remote=Default::default(); }
        }).await;
    })
    .await?;
    Ok(())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut terminate) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {},
                    _ = terminate.recv() => {},
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
