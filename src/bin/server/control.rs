//! Local operator CLI. Kernel peer credentials authorize access; no HTTP
//! endpoint, session token, or database writer outside the running server.
use super::Host;
use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
};

const MAX_REQUEST: u64 = 64 * 1024;
const MAX_REPLY: u64 = 8 * 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(10);

#[derive(Parser)]
#[command(name = "hearth", about = "Operate the local Sketos server")]
struct Cli {
    #[arg(long, global = true)]
    port: Option<u16>,
    #[arg(long, global = true)]
    socket: Option<PathBuf>,
    #[arg(long, global = true)]
    server_uid: Option<u32>,
    #[command(subcommand)]
    action: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List the same jobs and progress shown in Activity.
    Activity,
    /// Read the server's diagnostic logs.
    Logs,
    /// Import recognized media from a locally attached drive into Sketos Originals.
    Media {
        #[arg(long)]
        scan: Option<String>,
        /// Classify and check hashes without copying files.
        #[arg(long,requires="scan")]
        preview: bool,
        #[arg(long)]
        status: bool,
        #[arg(long)]
        files: Option<String>,
        #[arg(long,default_value_t=0)]
        after: i64,
        #[arg(long)]
        resume: Option<String>,
        #[arg(long)]
        cancel: Option<String>,
    },
    /// Queue Photos imports and inspect their results.
    Photos {
        #[arg(long, num_args = 1..)]
        scan: Vec<String>,
        #[arg(long)]
        history: bool,
        #[arg(long)]
        failures: Option<String>,
        #[arg(long, num_args = 1..)]
        file: Vec<String>,
        #[arg(long, default_value = "")]
        after: String,
        #[arg(long)]
        status: bool,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
enum Request {
    Activity,
    Logs,
    Scan { paths: Vec<String> },
    History { after: String },
    Failures { id: String, after: String },
    Files { paths: Vec<String> },
    DriveScan {path:String,preview:bool},
    DriveStatus,
    DriveFiles {id:String,after:i64},
    DriveResume {id:String},
    DriveCancel {id:String},
}

pub(super) fn cli_args() -> Option<Vec<OsString>> {
    let mut args: Vec<_> = std::env::args_os().collect();
    if Path::new(args.first()?).file_name() == Some("hearth".as_ref()) {
        return Some(args);
    }
    if args.get(1).is_some_and(|arg| arg == "--cli") {
        args.remove(1);
        args[0] = "hearth".into();
        return Some(args);
    }
    None
}

#[cfg(target_os = "linux")]
fn configured_port() -> u16 {
    std::fs::read_to_string("/etc/hearth/service.conf")
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|line| line.trim().strip_prefix("HEARTH_PORT=")?.parse().ok())
        })
        .unwrap_or(8787)
}

#[cfg(target_os = "linux")]
fn address(port: u16) -> Result<std::os::unix::net::SocketAddr> {
    use std::os::linux::net::SocketAddrExt;
    Ok(std::os::unix::net::SocketAddr::from_abstract_name(
        format!("hearth-control-v1-{port}").as_bytes(),
    )?)
}

fn uid() -> u32 {
    rustix::process::geteuid().as_raw()
}

fn expected_uid(explicit_socket: bool) -> u32 {
    if !explicit_socket {
        if let Ok(output) = std::process::Command::new("id")
            .args(["-u", "hearth"])
            .output()
            && output.status.success()
            && let Ok(value) = String::from_utf8_lossy(&output.stdout).trim().parse()
        {
            return value;
        }
    }
    uid()
}

pub(super) async fn client(args: Vec<OsString>) -> Result<()> {
    let cli = Cli::parse_from(args);
    let request = match cli.action {
        Command::Activity => Request::Activity,
        Command::Logs => Request::Logs,
        Command::Media {scan,preview,status,files,after,resume,cancel}=>{
            ensure!([scan.is_some(),status,files.is_some(),resume.is_some(),cancel.is_some()].into_iter().filter(|v|*v).count()==1,"Choose one Media action: --scan, --status, --files, --resume, --cancel");
            if let Some(path)=scan{Request::DriveScan{path,preview}}
            else if let Some(id)=files{Request::DriveFiles{id,after}}
            else if let Some(id)=resume{Request::DriveResume{id}}
            else if let Some(id)=cancel{Request::DriveCancel{id}}
            else {Request::DriveStatus}
        },
        Command::Photos {
            scan,
            history,
            failures,
            file,
            after,
            status,
        } => {
            ensure!(
                [
                    !scan.is_empty(),
                    history,
                    failures.is_some(),
                    !file.is_empty(),
                    status
                ]
                .into_iter()
                .filter(|value| *value)
                .count()
                    == 1,
                "Choose one Photos action: --scan, --history, --failures, --file, or --status"
            );
            if !scan.is_empty() {
                Request::Scan { paths: scan }
            } else if !file.is_empty() {
                Request::Files { paths: file }
            } else if let Some(id) = failures {
                Request::Failures { id, after }
            } else if history {
                Request::History { after }
            } else {
                Request::Activity
            }
        }
    };
    let socket = if let Some(path) = &cli.socket {
        std::os::unix::net::UnixStream::connect(path)
    } else {
        #[cfg(target_os = "linux")]
        {
            std::os::unix::net::UnixStream::connect_addr(&address(
                cli.port.unwrap_or_else(configured_port),
            )?)
        }
        #[cfg(not(target_os = "linux"))]
        {
            anyhow::bail!("Use --socket with the server's configured control socket.")
        }
    }
    .context("Could not connect to the local Sketos CLI socket")?;
    socket.set_nonblocking(true)?;
    let mut socket = UnixStream::from_std(socket)?;
    ensure!(
        socket.peer_cred()?.uid()
            == cli
                .server_uid
                .unwrap_or_else(|| expected_uid(cli.socket.is_some())),
        "CLI socket does not belong to the expected server account"
    );
    let deadline = if let Request::Scan { paths } = &request {
        Duration::from_secs(30 + 20 * paths.len() as u64)
    } else {
        DEADLINE * 3
    };
    let body = serde_json::to_vec(&request)?;
    ensure!(body.len() as u64 <= MAX_REQUEST, "CLI request too large");
    socket.write_all(&body).await?;
    socket.shutdown().await?;
    let mut response = Vec::new();
    tokio::time::timeout(
        deadline,
        socket.take(MAX_REPLY + 1).read_to_end(&mut response),
    )
    .await??;
    ensure!(response.len() as u64 <= MAX_REPLY, "CLI response too large");
    let response: Value =
        serde_json::from_slice(&response).context("CLI request rejected or server stopped")?;
    if let Some(error) = response["error"].as_str() {
        anyhow::bail!("{error}");
    }
    println!("{}", serde_json::to_string_pretty(&response["result"])?);
    Ok(())
}

// The developer who can already replace the entire debug executable is a
// trusted local operator of that installation. Production builds use only
// the service account, root or an explicitly configured UID.
fn development_uid() -> Option<u32> {
    #[cfg(all(debug_assertions, target_os = "linux"))]
    if std::env::var("HEARTH_DEV_ASSET_ROOT").as_deref()
        == Ok("/opt/hearth-development/web-current")
    {
        use std::os::unix::fs::MetadataExt;
        return std::fs::metadata("/opt/hearth-development")
            .ok()
            .map(|meta| meta.uid());
    }
    None
}

pub(super) fn start(
    host: Host,
    port: u16,
    path: Option<&Path>,
    extra_uid: Option<u32>,
) -> Result<()> {
    let listener = if let Some(path) = path {
        std::os::unix::net::UnixListener::bind(path)?
    } else {
        #[cfg(target_os = "linux")]
        {
            std::os::unix::net::UnixListener::bind_addr(&address(port)?)?
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = port;
            return Ok(());
        }
    };
    listener.set_nonblocking(true)?;
    let listener = UnixListener::from_std(listener)?;
    let dev_uid = development_uid();
    let permits = std::sync::Arc::new(tokio::sync::Semaphore::new(4));
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let Ok(peer) = socket.peer_cred() else {
                continue;
            };
            let peer = peer.uid();
            if peer != 0 && peer != uid() && Some(peer) != extra_uid && Some(peer) != dev_uid {
                continue;
            }
            let Ok(permit) = permits.clone().try_acquire_owned() else {
                continue;
            };
            let host = host.clone();
            tokio::spawn(async move {
                let _permit = permit;
                let mut body = Vec::new();
                let read = tokio::time::timeout(
                    DEADLINE,
                    (&mut socket).take(MAX_REQUEST + 1).read_to_end(&mut body),
                )
                .await;
                let result = match read {
                    Ok(Ok(_)) if body.len() as u64 <= MAX_REQUEST => {
                        match serde_json::from_slice::<Request>(&body) {
                            Ok(request) => {
                                match tokio::task::spawn_blocking(move || dispatch(&host, request))
                                    .await
                                {
                                    Ok(Ok(value)) => json!({"result":value}),
                                    Ok(Err(error)) => json!({"error":format!("{error:#}")}),
                                    Err(_) => json!({"error":"CLI operation stopped"}),
                                }
                            }
                            Err(_) => json!({"error":"Invalid CLI request"}),
                        }
                    }
                    _ => json!({"error":"CLI request too large or timed out"}),
                };
                if let Ok(bytes) = serde_json::to_vec(&result) {
                    let _ = tokio::time::timeout(DEADLINE, socket.write_all(&bytes)).await;
                }
            });
        }
    });
    Ok(())
}

fn dispatch(host: &Host, request: Request) -> Result<Value> {
    let service = host
        .service
        .lock()
        .map_err(|_| anyhow::anyhow!("Sketos unavailable"))?;
    service.core.check_identity()?;
    let admin = service.core.admin().to_owned();
    ensure!(
        !admin.is_empty() && service.core.active(&admin),
        "An active administrator is required"
    );
    if let Request::Activity = request {
        return service
            .operations()
            .map_err(|_| anyhow::anyhow!("Activity unavailable"));
    }
    if let Request::Logs = request {
        return Ok(hearth::diagnostics::snapshot());
    }
    if matches!(request,Request::DriveScan{..}|Request::DriveStatus|Request::DriveFiles{..}|Request::DriveResume{..}|Request::DriveCancel{..}) {
        let catalog=hearth::workspace::large_files::Catalog::open(&service.core)?;
        drop(service);
        return match request {
            Request::DriveScan{path,preview}=>catalog.queue_drive_import(&admin,&path,preview),
            Request::DriveStatus=>Ok(json!({"items":catalog.drive_import_status()?})),
            Request::DriveFiles{id,after}=>catalog.drive_import_files(&id,after),
            Request::DriveResume{id}=>{catalog.drive_import_resume(&id)?;Ok(json!({"id":id,"state":"queued"}))},
            Request::DriveCancel{id}=>{catalog.drive_import_state(&id,"cancelled","Cancelled by administrator")?;Ok(json!({"id":id,"state":"cancelled"}))},
            _=>unreachable!(),
        };
    }
    ensure!(
        service.photo_jobs_allowed(None),
        "Shared Photos is unavailable"
    );
    let catalog = service.photos_catalog()?;
    match request {
        Request::Scan { paths } => {
            ensure!(
                (1..=64).contains(&paths.len()),
                "Supply between 1 and 64 folders"
            );
            let epoch = service.file_epoch;
            drop(service);
            let folders = paths
                .iter()
                .map(|path| catalog.local_photo_path(path, true))
                .collect::<Result<Vec<_>>>()?;
            let mut jobs = Vec::new();
            let mut errors = Vec::new();
            for folder in folders {
                let mut attempt = 0;
                loop {
                    let result = {
                        let mut s = host
                            .service
                            .lock()
                            .map_err(|_| anyhow::anyhow!("Sketos unavailable"))?;
                        ensure!(
                            s.file_epoch == epoch && s.photo_jobs_allowed(Some(&admin)),
                            "Photos storage or permissions changed"
                        );
                        match catalog.enqueue_photo("scan", &folder, &admin) {
                            Ok(job) => {
                                s.photo_pending = true;
                                if s.photo_scan["active"] != true {
                                    s.photo_scan = catalog.photo_status("scan")?;
                                }
                                Ok(job)
                            }
                            Err(error) => Err(error),
                        }
                    };
                    match result {
                        Ok(job) => {
                            hearth::diagnostics::write(
                                "media",
                                "INFO",
                                format_args!("Photo scan queued from CLI: {folder}"),
                            );
                            jobs.push(job);
                            break;
                        }
                        Err(error)
                            if hearth::workspace::photos::database_busy(&error) && attempt < 2 =>
                        {
                            attempt += 1;
                            std::thread::sleep(Duration::from_millis(250 * attempt));
                        }
                        Err(error) => {
                            errors.push(json!({"folder":folder,"error":format!("{error:#}")}));
                            break;
                        }
                    }
                }
            }
            Ok(json!({"jobs":jobs,"errors":errors}))
        }
        Request::History { after } => catalog.for_user(&service.core, &admin).import_history(
            if service.photo_scan["active"] == true {
                service.photo_scan["id"].as_str().unwrap_or_default()
            } else {
                ""
            },
            "",
            &after,
        ),
        Request::Failures { id, after } => catalog
            .for_user(&service.core, &admin)
            .import_history("", &id, &after),
        Request::Files { paths } => {
            ensure!(
                (1..=100).contains(&paths.len()),
                "Supply between 1 and 100 paths"
            );
            let entries = paths
                .iter()
                .map(|path| catalog.local_photo_status(path))
                .collect::<Result<Vec<_>>>()?;
            Ok(json!({"items":entries}))
        }
        _ => unreachable!(),
    }
}
