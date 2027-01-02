//! Only the public shell and static app branding are served at bookmark URLs.
//! Private content still requires the same account session and scoped app key.
use axum::{
    Json,
    extract::Path,
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use serde_json::json;

fn app(id: &str) -> Option<(&'static str, &'static [u8])> {
    Some(match id {
        "photos" => ("Photos", include_bytes!("../../../web/icons/files.png")),
        "files" => ("Files", include_bytes!("../../../web/icons/files.png")),
        "notes" => ("Notes", include_bytes!("../../../web/icons/notes.png")),
        "people" => ("People", include_bytes!("../../../web/icons/people.png")),
        "events" => ("Events", include_bytes!("../../../web/icons/events.png")),
        "tasks" => ("Tasks", include_bytes!("../../../web/icons/tasks.png")),
        "audiobooks" => ("Audiobooks", include_bytes!("../../../web/icons/files.png")),
        "finances" => ("Finances", include_bytes!("../../../web/icons/files.png")),
        "music" => ("Music", include_bytes!("../../../web/icons/files.png")),
        "mail" => ("Mail", include_bytes!("../../../web/icons/mail.png")),
        _ => return None,
    })
}

pub async fn shell(Path(id): Path<String>) -> Result<Html<String>, StatusCode> {
    let (name, _) = app(&id).ok_or(StatusCode::NOT_FOUND)?;
    let head = format!(
        r#"<title>{name} · Sketos</title>
<link rel="manifest" href="/apps/{id}/manifest.webmanifest">
<link rel="apple-touch-icon" href="/apps/{id}/icon.png">
<meta name="apple-mobile-web-app-title" content="{name}">"#
    );
    Ok(Html(
        super::web_asset("index.html", include_str!("../../../web/index.html"))
            .replace("<title>Sketos Core</title>", &head),
    ))
}
pub async fn manifest(Path(id): Path<String>) -> Result<Response, StatusCode> {
    let (name, _) = app(&id).ok_or(StatusCode::NOT_FOUND)?;
    let path = format!("/apps/{id}");
    let data = json!({
        "id":path,"name":format!("{name} · Sketos"),"short_name":name,
        "scope":path,"start_url":path,"display":"standalone",
        "background_color":"#ffffff","theme_color":"#ffffff",
        "icons":[{"src":format!("{path}/icon.png"),"sizes":"512x512","type":"image/png"}]
    });
    Ok((
        [(header::CONTENT_TYPE, "application/manifest+json")],
        Json(data),
    )
        .into_response())
}
pub async fn icon(Path(id): Path<String>) -> Result<Response, StatusCode> {
    let (_, icon) = app(&id).ok_or(StatusCode::NOT_FOUND)?;
    Ok(([(header::CONTENT_TYPE, "image/png")], icon).into_response())
}
