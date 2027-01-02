//! Local, scoped household finance operations. A single writer protects the
//! snapshot while requests to Plaid run outside Core's service lock.
use super::{Host, service::Failure};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use hearth::workspace::finances::Store;
use serde_json::{Value, json};
use std::sync::Mutex;

static WRITER: Mutex<()> = Mutex::new(());

pub(super) async fn handle(
    State(host): State<Host>,
    headers: HeaderMap,
    Json(p): Json<Value>,
) -> Response {
    if host.remote {
        return Failure::Forbidden.into_response();
    }
    let Some(token) = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(str::to_owned)
    else {
        return Failure::Denied.into_response();
    };
    tokio::task::spawn_blocking(move || {
        dispatch(host, token, p).unwrap_or_else(|e| e.into_response())
    })
    .await
    .unwrap_or_else(|_| Failure::Internal.into_response())
}
fn dispatch(host: Host, token: String, p: Value) -> Result<Response, Failure> {
    let (identity, root) = {
        let mut svc = host.service.lock().map_err(|_| Failure::Internal)?;
        (svc.finance_user(&token)?, svc.core.root().to_owned())
    };
    let (user, admin, session) = &identity;
    if !admin && p["action"] != "read" {
        return Err(Failure::Forbidden);
    }
    let _guard = WRITER.try_lock().map_err(|_| Failure::Busy)?;
    let store = Store::new(&root);
    let mut ledger = store.load().map_err(Failure::Invalid)?;
    let (result, changed) = match ledger.apply(&p, user, session) {
        Ok(v) => v,
        Err(msg) if msg.starts_with("This book changed") => {
            return Ok((StatusCode::CONFLICT, msg).into_response());
        }
        Err(msg) => return Err(Failure::Invalid(msg)),
    };
    let mut svc = host.service.lock().map_err(|_| Failure::Internal)?;
    if svc.finance_user(&token)? != identity {
        return Err(Failure::Forbidden);
    }
    if changed {
        store.save(&ledger).map_err(Failure::Invalid)?;
    }
    drop(svc);
    Ok(Json(json!({"book":ledger.view(*admin),"result":result})).into_response())
}
