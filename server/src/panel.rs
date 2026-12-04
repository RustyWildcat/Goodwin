mod companion;

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Extension, Json, Router,
    extract::{
        DefaultBodyLimit, Path, Request, State, WebSocketUpgrade,
        ws::rejection::WebSocketUpgradeRejection,
    },
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use goodwin_error::Result;
use ring::digest::{SHA256, digest};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::{Mutex, Semaphore};

use crate::{
    directory::{Directory, now, token},
    panel_core,
    protocol::{self, database},
};

const COOKIE: &str = "__Host-goodwin_server";
const SESSION_SECONDS: i64 = 30 * 24 * 3600;

#[derive(Clone)]
struct Panel {
    dir: Directory,
    trust_pem: Arc<str>,
    voice_worker: Option<Arc<[String]>>,
    sessions: Arc<Semaphore>,
    next_login: Arc<Mutex<Option<Instant>>>,
}

pub(super) fn router(
    dir: Directory,
    trust_pem: Arc<str>,
    voice_worker: Option<Arc<[String]>>,
) -> Router {
    let panel = Panel {
        dir,
        trust_pem,
        voice_worker,
        sessions: Arc::new(Semaphore::new(64)),
        next_login: Default::default(),
    };
    let protected = Router::new()
        .route("/api/discovery/speakers", get(crate::discovery::nearby))
        .route("/api/homes/{home}/chat", post(chat))
        .route(
            "/api/homes/{home}/timers",
            get(list_timers).post(create_timer),
        )
        .route(
            "/api/homes/{home}/timers/{timer}",
            axum::routing::delete(cancel_timer),
        )
        .route("/api/homes", get(homes).post(create_home))
        .route("/api/homes/{home}", get(details))
        .route("/api/homes/{home}/rooms", post(create_room))
        .route("/api/homes/{home}/invitations", post(invite))
        .route("/api/homes/{home}/devices/{device}/revoke", post(revoke))
        .route_layer(middleware::from_fn_with_state(
            panel.clone(),
            require_membership,
        ));
    crate::panel_http::routes()
        .route("/", get(index))
        .route("/profiles", get(crate::panel_http::index))
        .route("/profiles/", get(crate::panel_http::index))
        .route(
            "/api/capabilities",
            get(|| async {
                Json(json!({"role":"server","manage_homes":true,"panel_updates":"poll"}))
            }),
        )
        .route("/api/access", get(access))
        .route("/api/setup", post(setup))
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .merge(companion::routes())
        .merge(protected)
        .layer(DefaultBodyLimit::max(16_384))
        .layer(middleware::from_fn(browser_headers))
        .with_state(panel)
}

async fn index(
    State(panel): State<Panel>,
    headers: HeaderMap,
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    if headers.contains_key(header::UPGRADE) {
        let Ok(ws) = ws else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        let Ok(slot) = panel.sessions.try_acquire_owned() else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        return ws
            .max_message_size(protocol::FRAME_BYTES)
            .max_frame_size(protocol::FRAME_BYTES)
            .read_buffer_size(4096)
            .write_buffer_size(4096)
            .max_write_buffer_size(2 * protocol::FRAME_BYTES)
            .on_upgrade(move |socket| async move {
                let _slot = slot;
                let _ = protocol::connection(socket, panel.dir, panel.voice_worker).await;
            });
    }
    crate::panel_http::index().await
}

async fn browser_headers(req: Request, next: Next) -> Response {
    let h = req.headers();
    let value = |key: &str| h.get(key).map(|v| v.to_str().unwrap_or_default());
    if !panel_core::same_origin(value("origin"), value("host"), value("sec-fetch-site"))
        && (req.uri().path().starts_with("/api/") || h.contains_key(header::UPGRADE))
    {
        return problem(StatusCode::FORBIDDEN, "origin");
    }
    let mut res = next.run(req).await;
    res.headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    res.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(panel_core::CONTENT_SECURITY_POLICY),
    );
    res.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    res
}

fn problem(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({"error":code}))).into_response()
}

fn internal(error: goodwin_error::Error) -> Response {
    eprintln!("Server panel request failed: {error}");
    problem(StatusCode::INTERNAL_SERVER_ERROR, "internal")
}

fn session_key(headers: &HeaderMap) -> Vec<u8> {
    let token = headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.split(';')
                .filter_map(|s| s.trim().split_once('='))
                .find(|(k, _)| *k == COOKIE)
        })
        .map_or("", |(_, v)| v);
    digest(&SHA256, token.as_bytes()).as_ref().into()
}

fn identity(db: &Directory, key: &[u8]) -> Result<Option<i64>> {
    Ok(db
        .db()?
        .query_row(
            "SELECT user_id FROM user_sessions WHERE digest=?1 AND expires>?2",
            params![key, now()?],
            |r| r.get(0),
        )
        .optional()?)
}

async fn access(State(p): State<Panel>, headers: HeaderMap) -> Response {
    let key = session_key(&headers);
    database(&p.dir, move |db| {
        let setup: bool =
            db.db()?
                .query_row("SELECT NOT EXISTS(SELECT 1 FROM users)", [], |r| r.get(0))?;
        let authorized = identity(&db, &key)?.is_some();
        Ok(Json(
            json!({"protected": true, "authorized": authorized, "setup_required": setup}),
        ))
    })
    .await
    .into_response_result()
}

trait Respond {
    fn into_response_result(self) -> Response;
}
impl<T: IntoResponse> Respond for Result<T> {
    fn into_response_result(self) -> Response {
        self.map(IntoResponse::into_response)
            .unwrap_or_else(internal)
    }
}

#[derive(Deserialize)]
struct Password {
    password: String,
    confirmation: Option<String>,
}

async fn setup(
    State(p): State<Panel>,
    Extension(peer): Extension<std::net::SocketAddr>,
    Json(body): Json<Password>,
) -> Response {
    if !panel_core::valid_password_length(&body.password) {
        return problem(StatusCode::BAD_REQUEST, "invalid_password");
    }
    if body.confirmation.as_ref() != Some(&body.password) {
        return problem(StatusCode::BAD_REQUEST, "password_mismatch");
    }
    authenticate(p, body.password, Some(peer.ip().is_loopback())).await
}
async fn login(State(p): State<Panel>, Json(body): Json<Password>) -> Response {
    authenticate(p, body.password, None).await
}

async fn login_attempt(
    p: &Panel,
    work: impl FnOnce(Directory) -> Result<Response> + Send + 'static,
) -> Response {
    let retry = || problem(StatusCode::TOO_MANY_REQUESTS, "login_retry");
    let Ok(mut next) = p.next_login.try_lock() else {
        return retry();
    };
    if next.is_some_and(|t| t > Instant::now()) {
        return retry();
    }
    let response = database(&p.dir, work).await.into_response_result();
    *next = (!response.status().is_success()).then(|| Instant::now() + Duration::from_secs(1));
    response
}

async fn authenticate(p: Panel, password: String, setup_local: Option<bool>) -> Response {
    login_attempt(&p, move |dir| {
        let mut db = dir.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let saved: Option<String> = tx
            .query_row("SELECT password_hash FROM users WHERE id=1", [], |r| {
                r.get(0)
            })
            .optional()?;
        match (saved, setup_local.is_some()) {
            (Some(_), true) => return Ok(problem(StatusCode::CONFLICT, "setup_complete")),
            (None, false) => return Ok(problem(StatusCode::UNAUTHORIZED, "setup_required")),
            (Some(hash), false) => {
                if !crate::password::supports_hash(&hash)
                    || !crate::password::verify(&hash, &password)?
                {
                    return Ok(problem(StatusCode::UNAUTHORIZED, "wrong_password"));
                }
            }
            (None, true) => {
                let existing: bool =
                    tx.query_row("SELECT EXISTS(SELECT 1 FROM homes)", [], |r| r.get(0))?;
                if existing && setup_local != Some(true) {
                    return Ok(problem(StatusCode::FORBIDDEN, "home_owner_setup_local"));
                }
                tx.execute(
                    "INSERT INTO users VALUES (1,?1)",
                    [crate::password::hash(&password)?],
                )?;
                tx.execute("INSERT INTO memberships SELECT id,1 FROM homes", [])?;
            }
        }
        let secret = token()?;
        let time = now()?;
        tx.execute("DELETE FROM user_sessions WHERE expires<=?1", [time])?;
        tx.execute(
            "INSERT INTO user_sessions VALUES (?1,1,?2)",
            params![
                digest(&SHA256, secret.as_bytes()).as_ref(),
                time + SESSION_SECONDS
            ],
        )?;
        tx.commit()?;
        Ok(cookie(&secret, SESSION_SECONDS))
    })
    .await
}

fn cookie(token: &str, age: i64) -> Response {
    (
        StatusCode::NO_CONTENT,
        [(
            header::SET_COOKIE,
            format!("{COOKIE}={token}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={age}"),
        )],
    )
        .into_response()
}

async fn logout(State(p): State<Panel>, headers: HeaderMap) -> Response {
    let key = session_key(&headers);
    database(&p.dir, move |db| {
        db.db()?
            .execute("DELETE FROM user_sessions WHERE digest=?1", [key])?;
        Ok(cookie("", 0))
    })
    .await
    .into_response_result()
}

async fn require_membership(
    State(p): State<Panel>,
    Path(params): Path<HashMap<String, String>>,
    mut req: Request,
    next: Next,
) -> Response {
    let key = session_key(req.headers());
    let home = params.get("home").cloned();
    let result = database(&p.dir, move |dir| {
        let Some(user) = identity(&dir, &key)? else {
            return Ok(None);
        };
        let allowed = if let Some(home) = home {
            crate::members::is_member(&dir.db()?, user, &home)?
        } else {
            true
        };
        Ok(Some((user, allowed)))
    })
    .await;
    match result {
        Ok(Some((user, true))) => {
            req.extensions_mut().insert(user);
            next.run(req).await
        }
        Ok(Some((_, false))) => problem(StatusCode::FORBIDDEN, "home_access"),
        Ok(None) => problem(StatusCode::UNAUTHORIZED, "login_required"),
        Err(e) => internal(e),
    }
}

async fn homes(State(p): State<Panel>, Extension(user): Extension<i64>) -> Response {
    database(&p.dir, move |dir| {
        Ok(Json(crate::members::member_homes(&dir.db()?, user)?))
    })
    .await
    .into_response_result()
}

#[derive(Deserialize)]
struct Name {
    name: String,
}

async fn create_home(
    State(p): State<Panel>,
    Extension(user): Extension<i64>,
    Json(body): Json<Name>,
) -> Response {
    database(&p.dir, move |db| {
        Ok(Json(json!({"id":db.add_home_for(&body.name,user)?})))
    })
    .await
    .into_response_result()
}
async fn details(State(p): State<Panel>, Path(home): Path<String>) -> Response {
    database(&p.dir, move |db| {
        Ok(Json(
            json!({"rooms":db.rooms(&home)?,"devices":db.devices(&home)?,
                "assistantConfigured":db.assistant_dir(&home).is_some()}),
        ))
    })
    .await
    .into_response_result()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChatRequest {
    text: String,
}

async fn chat(
    State(p): State<Panel>,
    Path(home): Path<String>,
    Json(body): Json<ChatRequest>,
) -> Response {
    let text = body.text.trim();
    if text.is_empty() || text.chars().count() > 2_000 {
        return problem(StatusCode::BAD_REQUEST, "invalid_message");
    }
    let Some(dir) = p.dir.assistant_dir(&home) else {
        return problem(StatusCode::SERVICE_UNAVAILABLE, "provider_unavailable");
    };
    match crate::cascade::chat(dir, text.to_owned()).await {
        Ok(text) => Json(json!({"text": text})).into_response(),
        Err(_) => problem(StatusCode::BAD_GATEWAY, "provider_failed"),
    }
}

#[derive(Deserialize)]
struct NewTimer {
    origin: String,
    #[serde(flatten)]
    request: crate::timers::Create,
}

async fn timer_action(
    p: Panel,
    home: String,
    user: i64,
    origin: Option<String>,
    action: crate::timers::Action,
) -> Response {
    database(&p.dir, move |dir| {
        let reply = dir.timer_action(
            crate::timers::Caller::Member {
                home: &home,
                user,
                origin: origin.as_deref(),
            },
            action,
        )?;
        let status = StatusCode::from_u16(reply.0)?;
        Ok(if status == StatusCode::NO_CONTENT {
            status.into_response()
        } else {
            (status, Json(reply.1)).into_response()
        })
    })
    .await
    .into_response_result()
}

async fn create_timer(
    State(p): State<Panel>,
    Path(home): Path<String>,
    Extension(user): Extension<i64>,
    Json(body): Json<NewTimer>,
) -> Response {
    timer_action(
        p,
        home,
        user,
        Some(body.origin),
        crate::timers::Action::Create(body.request),
    )
    .await
}

async fn list_timers(
    State(p): State<Panel>,
    Path(home): Path<String>,
    Extension(user): Extension<i64>,
) -> Response {
    timer_action(p, home, user, None, crate::timers::Action::List).await
}

async fn cancel_timer(
    State(p): State<Panel>,
    Path((home, id)): Path<(String, i64)>,
    Extension(user): Extension<i64>,
) -> Response {
    timer_action(p, home, user, None, crate::timers::Action::Cancel { id }).await
}
async fn create_room(
    State(p): State<Panel>,
    Path(home): Path<String>,
    Json(body): Json<Name>,
) -> Response {
    database(&p.dir, move |db| {
        Ok(Json(json!({"id":db.add_room(&home,&body.name)?})))
    })
    .await
    .into_response_result()
}

#[derive(Deserialize)]
struct Invitation {
    room: String,
    name: String,
}

async fn invite(
    State(p): State<Panel>,
    Path(home): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Invitation>,
) -> Response {
    let Some(host) = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<axum::http::uri::Authority>().ok())
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    database(&p.dir, move |db| {
        let (code, expires) = db.issue_invitation(&home, &body.room, &body.name, None)?;
        Ok(Json(json!({
            "invitation": {"url": format!("wss://{host}/"), "home": home, "code": code},
            "expires": expires,
            "certificate": p.trust_pem.as_ref()
        })))
    })
    .await
    .into_response_result()
}
async fn revoke(State(p): State<Panel>, Path((home, device)): Path<(String, String)>) -> Response {
    database(&p.dir, move |db| {
        db.revoke(&home, &device)?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
    .into_response_result()
}
