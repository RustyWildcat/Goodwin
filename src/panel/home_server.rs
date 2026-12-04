use super::{Json, Panel, auth, problem};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;

pub(super) async fn status(State(panel): State<Panel>) -> Response {
    Json(panel.app.home_connection.status()).into_response()
}

#[derive(Deserialize)]
pub(super) struct Pair {
    url: String,
    home: String,
    code: String,
    ca: String,
}

pub(super) async fn pair(
    State(panel): State<Panel>,
    headers: HeaderMap,
    Json(pair): Json<Pair>,
) -> Response {
    if let Some(rejection) =
        auth::password_rejection(&panel, &headers, "home_server_password").await
    {
        return rejection;
    }
    let id = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
    if !id(&pair.home) || !id(&pair.code) {
        return problem(StatusCode::BAD_REQUEST, "home_server_invite");
    }
    match panel
        .app
        .home_connection
        .enroll(&panel.app.dir, &pair.url, &pair.home, pair.ca, &pair.code)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => {
            let code = match e.to_string().as_str() {
                "home_server_tls" | "home_server_trust" => "home_server_tls",
                "Pairing rejected" => "home_server_invite",
                _ => "home_server_failed",
            };
            problem(StatusCode::BAD_REQUEST, code)
        }
    }
}
