use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use goodwin_error::Result;
use ring::digest::{Digest, SHA256, digest};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::json;

use super::{Panel, Respond, SESSION_SECONDS, login_attempt, problem};
use crate::{
    directory::{Directory, now, token},
    members::{is_member, member_homes},
    protocol::database,
};

pub(super) fn routes() -> Router<Panel> {
    Router::new()
        .route("/api/companion/login", post(login))
        .route("/api/companion/homes", get(homes))
        .route("/api/companion/home", get(selected_home).put(select_home))
        .route("/api/companion/logout", post(logout))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Login {
    password: String,
    credential: String,
}

async fn login(State(p): State<Panel>, Json(body): Json<Login>) -> Response {
    login_attempt(&p, move |dir| {
        let denied = || problem(StatusCode::UNAUTHORIZED, "invalid_credentials");
        let mut db = dir.db()?;
        let key = digest(&SHA256, body.credential.as_bytes());
        let phone: Option<(i64, String)> = db
            .query_row(
                "SELECT p.id,u.password_hash FROM companion_phones p JOIN users u ON u.id=p.user_id
                 WHERE p.credential_digest=?1",
                [key.as_ref()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((phone, hash)) = phone else {
            return Ok(denied());
        };
        if !crate::password::verify(&hash, &body.password)? {
            return Ok(denied());
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let time = now()?;
        let expires = time + SESSION_SECONDS;
        let secret = token()?;
        tx.execute("DELETE FROM companion_sessions WHERE expires<=?1", [time])?;
        // Revocation may have completed while the password was being verified.
        let inserted = tx.execute(
            "INSERT INTO companion_sessions(digest,phone,expires)
             SELECT ?1,id,?2 FROM companion_phones WHERE id=?3 AND credential_digest=?4",
            params![
                digest(&SHA256, secret.as_bytes()).as_ref(),
                expires,
                phone,
                key.as_ref()
            ],
        )?;
        if inserted == 0 {
            return Ok(denied());
        }
        tx.commit()?;
        Ok(Json(json!({"token":secret,"expiresAt":expires})).into_response())
    })
    .await
}

struct Session {
    digest: Digest,
    user: i64,
    home: Option<String>,
}

async fn with_session(
    p: Panel,
    headers: HeaderMap,
    behavior: TransactionBehavior,
    work: impl FnOnce(&Transaction<'_>, Session) -> Result<Response> + Send + 'static,
) -> Response {
    let unauthorized = || problem(StatusCode::UNAUTHORIZED, "login_required");
    let Some((scheme, secret)) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split_once(' '))
    else {
        return unauthorized();
    };
    if !scheme.eq_ignore_ascii_case("Bearer") || secret.is_empty() {
        return unauthorized();
    }
    let key = digest(&SHA256, secret.as_bytes());
    database(&p.dir, move |dir| {
        let mut db = dir.db()?;
        let tx = db.transaction_with_behavior(behavior)?;
        let session = tx
            .query_row(
                "SELECT p.user_id,s.home FROM companion_sessions s
                 JOIN companion_phones p ON p.id=s.phone WHERE s.digest=?1 AND s.expires>?2",
                params![key.as_ref(), now()?],
                |row| {
                    Ok(Session {
                        digest: key,
                        user: row.get(0)?,
                        home: row.get(1)?,
                    })
                },
            )
            .optional()?;
        let Some(session) = session else {
            return Ok(unauthorized());
        };
        let response = work(&tx, session)?;
        tx.commit()?;
        Ok(response)
    })
    .await
    .into_response_result()
}

async fn homes(State(p): State<Panel>, headers: HeaderMap) -> Response {
    with_session(p, headers, TransactionBehavior::Deferred, |tx, session| {
        Ok(Json(member_homes(tx, session.user)?).into_response())
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Selection {
    home_id: String,
}

async fn select_home(
    State(p): State<Panel>,
    headers: HeaderMap,
    Json(body): Json<Selection>,
) -> Response {
    with_session(
        p,
        headers,
        TransactionBehavior::Immediate,
        move |tx, session| {
            if !is_member(tx, session.user, &body.home_id)? {
                return Ok(problem(StatusCode::FORBIDDEN, "home_access"));
            }
            tx.execute(
                "UPDATE companion_sessions SET home=?1 WHERE digest=?2",
                params![body.home_id, session.digest.as_ref()],
            )?;
            Ok(StatusCode::NO_CONTENT.into_response())
        },
    )
    .await
}

async fn selected_home(State(p): State<Panel>, headers: HeaderMap) -> Response {
    with_session(p, headers, TransactionBehavior::Deferred, |tx, session| {
        let Some(home) = session.home else {
            return Ok(problem(StatusCode::CONFLICT, "select_home"));
        };
        if !is_member(tx, session.user, &home)? {
            return Ok(problem(StatusCode::FORBIDDEN, "home_access"));
        }
        let rooms = Directory::rooms_in(tx, &home)?;
        let devices = Directory::devices_in(tx, &home)?;
        Ok(Json(json!({"homeId": home, "rooms": rooms, "devices": devices})).into_response())
    })
    .await
}

async fn logout(State(p): State<Panel>, headers: HeaderMap) -> Response {
    with_session(p, headers, TransactionBehavior::Immediate, |tx, session| {
        tx.execute(
            "DELETE FROM companion_sessions WHERE digest=?1",
            [session.digest.as_ref()],
        )?;
        Ok(StatusCode::NO_CONTENT.into_response())
    })
    .await
}
