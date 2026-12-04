use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use goodwin_error::{Context, Result, ensure};
use ring::digest::{SHA256, digest};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::{
    Socket,
    alarm_command::{AlarmCommand, Outcome},
    exchange,
};
use crate::station::Player;

pub(super) struct AlarmExecutor {
    path: PathBuf,
    enrollment: Vec<u8>,
    player: Player,
}

enum Receipt {
    Lookup,
    Reserve,
    Finish(Outcome),
}

impl AlarmExecutor {
    pub(super) fn new(dir: &Path, credential: &str, player: Player) -> Self {
        Self {
            path: dir.join("home-alarm-receipts.sqlite3"),
            enrollment: digest(&SHA256, credential.as_bytes()).as_ref().into(),
            player,
        }
    }

    // Only the transaction that inserts the durable unknown receipt may start audio.
    // A missing receipt on a status query also has an unknown outcome.
    async fn receipt(&self, command: &AlarmCommand, operation: Receipt) -> Result<Option<Outcome>> {
        let path = self.path.clone();
        let enrollment = self.enrollment.clone();
        let id = command.command_id.clone();
        let expiry = command.expires_at;
        tokio::task::spawn_blocking(move || {
            let db = Connection::open(path)?;
            db.execute_batch(
                "PRAGMA synchronous=FULL;
                CREATE TABLE IF NOT EXISTS receipts (
                    enrollment BLOB NOT NULL, id TEXT NOT NULL, expires INTEGER NOT NULL,
                    status TEXT NOT NULL, PRIMARY KEY(enrollment,id))",
            )?;
            let key = params![enrollment, id, expiry];
            match operation {
                Receipt::Reserve => {
                    if db.execute(
                        "INSERT INTO receipts VALUES (?1,?2,?3,'unknown')
                        ON CONFLICT(enrollment,id) DO NOTHING",
                        key,
                    )? == 1
                    {
                        return Ok(None);
                    }
                }
                Receipt::Finish(outcome) => {
                    let updated = db.execute(
                        "UPDATE receipts SET status=?4
                        WHERE enrollment=?1 AND id=?2 AND expires=?3 AND status='unknown'",
                        params![enrollment, id, expiry, outcome.as_str()],
                    )?;
                    ensure!(updated == 1, "Missing alarm reservation");
                    return Ok(Some(outcome));
                }
                Receipt::Lookup => {}
            }
            let saved = db
                .query_row(
                    "SELECT expires,status FROM receipts WHERE enrollment=?1 AND id=?2",
                    params![enrollment, id],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?;
            let Some((prior_expiry, status)) = saved else {
                return Ok(Some(Outcome::Unknown));
            };
            ensure!(
                prior_expiry == expiry,
                "Alarm ID reused with a different request"
            );
            Ok(Some(serde_json::from_value(Value::String(status))?))
        })
        .await?
    }

    pub(super) async fn receive(
        &self,
        socket: &mut Socket,
        session: &str,
        frame: &Value,
    ) -> Result<()> {
        ensure!(frame["sessionId"] == session, "Stale alarm session");
        let command: AlarmCommand = serde_json::from_value(frame["request"].clone())?;
        ensure!(
            !command.command_id.is_empty()
                && command.command_id.len() <= 128
                && command == AlarmCommand::timer(command.command_id.clone(), command.expires_at),
            "Unsupported alarm request"
        );
        let id = &command.command_id;
        let outcome = match frame["type"].as_str() {
            Some("action.status") => self
                .receipt(&command, Receipt::Lookup)
                .await?
                .context("Missing lookup result")?,
            Some("action.invoke") => {
                // A busy local player leaves the offer pending. Never queue a grant behind speech.
                let Some(turn) = self.player.reserve_alarm() else {
                    return Ok(());
                };
                let sent = Instant::now();
                let grant =
                    exchange(socket, json!({"type":"action.accept","commandId":id})).await?;
                ensure!(
                    grant["type"] == "action.permission"
                        && grant["commandId"] == *id
                        && grant["sessionId"] == session,
                    "Invalid alarm permission"
                );
                if grant["granted"] != true {
                    return Ok(());
                }
                let time = grant["serverTimeMs"]
                    .as_i64()
                    .filter(|v| *v > 0)
                    .context("Missing server time")?;
                let remaining = command
                    .expires_at
                    .saturating_mul(1000)
                    .saturating_sub(time)
                    .saturating_sub(1);
                if let Some(prior) = self.receipt(&command, Receipt::Reserve).await? {
                    prior
                } else {
                    let outcome = if remaining <= 0
                        || sent.elapsed() >= Duration::from_millis(remaining as u64)
                    {
                        Outcome::Expired
                    } else if let Err(error) = turn.play().await {
                        log::warn!("Remote alarm playback: {error:#}");
                        Outcome::Unknown
                    } else {
                        Outcome::Completed
                    };
                    self.receipt(&command, Receipt::Finish(outcome)).await?;
                    outcome
                }
            }
            _ => goodwin_error::bail!("Unexpected alarm message"),
        };
        let ack = exchange(
            socket,
            json!({"type":"action.result","commandId":id,"status":outcome}),
        )
        .await?;
        ensure!(
            ack["type"] == "result.ack" && ack["commandId"] == *id,
            "Unconfirmed alarm result"
        );
        Ok(())
    }
}
