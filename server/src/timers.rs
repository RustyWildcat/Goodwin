use goodwin_error::{Result, ensure};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::directory::{Directory, Session, now, token};

const DELIVERY_SECONDS: i64 = 120;
const PRESENCE_SECONDS: i64 = 300;

#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Create {
    pub operation: String,
    pub seconds: i64,
    pub name: Option<String>,
    pub room: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    Create(Create),
    List,
    Cancel { id: i64 },
}

pub enum Caller<'a> {
    Member {
        home: &'a str,
        user: i64,
        origin: Option<&'a str>,
    },
    Guest {
        session: &'a Session,
        interaction: &'a str,
    },
}

pub struct Reply(pub u16, pub Value);

fn invalid(code: &'static str) -> Reply {
    Reply(400, json!({"error":code}))
}

fn identifier(value: &str) -> bool {
    !value.is_empty() && value.len() <= 128 && !value.chars().any(char::is_control)
}

impl Directory {
    pub fn timer_action(&self, caller: Caller<'_>, action: Action) -> Result<Reply> {
        let mut db = self.db()?;
        let behavior = match action {
            Action::List => TransactionBehavior::Deferred,
            _ => TransactionBehavior::Immediate,
        };
        let tx = db.transaction_with_behavior(behavior)?;
        let time = now()?;
        let (home, owner, origin, personal) = match caller {
            Caller::Member { home, user, origin } => (home, format!("user:{user}"), origin, true),
            Caller::Guest {
                session,
                interaction,
            } => {
                if !identifier(interaction) {
                    return Ok(invalid("invalid_timer_interaction"));
                }
                tx.query_row("SELECT 1 FROM devices WHERE home=?1 AND id=?2 AND session=?3 AND valid_until>?4",
                    params![session.home,session.device,session.id,time], |_| Ok(()))?;
                (
                    session.home.as_str(),
                    format!("guest:{}:{interaction}", session.device),
                    Some(session.device.as_str()),
                    false,
                )
            }
        };
        let result = match action {
            Action::Create(request) => {
                let rule = if request.room.is_some() {
                    "room"
                } else if personal {
                    "follow"
                } else {
                    "origin"
                };
                create(
                    &tx,
                    home,
                    &owner,
                    origin.unwrap_or_default(),
                    rule,
                    request,
                    time,
                )?
            }
            Action::List => list(&tx, home, &owner, personal, time)?,
            Action::Cancel { id } => {
                if tx.execute(
                    "UPDATE home_timers SET state='cancelled' WHERE home=?1 AND owner=?2
                    AND id=?3 AND state='scheduled' AND due>?4",
                    params![home, owner, id, time],
                )? == 1
                {
                    Reply(204, Value::Null)
                } else {
                    Reply(404, json!({"error":"timer_not_active"}))
                }
            }
        };
        tx.commit()?;
        Ok(result)
    }

    // The local administrator supplies a confirmed physical observation for the test profile.
    pub fn observe_presence(&self, home: &str, user: i64, device: &str) -> Result<()> {
        let changed = self.db()?.execute(
            "INSERT INTO timer_presence(home,owner,room,observed)
            SELECT d.home,?4,d.room,?5 FROM devices d JOIN memberships m ON m.home=d.home
            WHERE m.user_id=?2 AND d.home=?1 AND d.id=?3 AND d.credential IS NOT NULL
            ON CONFLICT(home,owner) DO UPDATE SET room=excluded.room,observed=excluded.observed",
            params![home, user, device, format!("user:{user}"), now()?],
        )?;
        ensure!(changed == 1, "Unknown home member or speaker");
        Ok(())
    }
}

fn list(tx: &Transaction<'_>, home: &str, owner: &str, personal: bool, time: i64) -> Result<Reply> {
    let mut query = tx.prepare(
        "SELECT t.id,t.name,t.seconds,t.due,t.deadline,t.origin_room,t.rule,t.target_room,
                    CASE WHEN c.status='started' AND c.expires<=?3 THEN 'unknown'
                         WHEN c.status IN ('queued','offered') AND c.expires<=?3 THEN 'expired'
                         WHEN c.status IS NOT NULL THEN c.status
                         WHEN t.state='scheduled' AND t.deadline<=?3 THEN 'expired'
                         WHEN t.state='scheduled' AND t.due<=?3 THEN 'pending'
                         ELSE t.state END AS status
                    FROM home_timers t LEFT JOIN alarm_commands c ON c.id=t.command
                    WHERE t.home=?1 AND t.owner=?2 AND t.state!='cancelled'
                    ORDER BY (t.due>?3) DESC,t.due DESC,t.id DESC LIMIT ?4",
    )?;
    // All 32 active timers fit. Bound history on WSS to the negotiated frame size.
    let limit = if personal { 96 } else { 40 };
    let timers = query
        .query_map(params![home, owner, time, limit], |row| {
            let due: i64 = row.get(3)?;
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "name": row.get::<_, Option<String>>(1)?,
                "seconds": row.get::<_, i64>(2)?,
                "expiresAt": due * 1000,
                "completed": due <= time,
                "deliveryDeadline": row.get::<_, i64>(4)?,
                "originRoom": row.get::<_, String>(5)?,
                "rule": row.get::<_, String>(6)?,
                "room": row.get::<_, Option<String>>(7)?,
                "status": row.get::<_, String>(8)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Reply(200, json!({"timers": timers, "now": time * 1000})))
}

fn create(
    tx: &Transaction<'_>,
    home: &str,
    owner: &str,
    origin: &str,
    rule: &str,
    request: Create,
    time: i64,
) -> Result<Reply> {
    if !identifier(&request.operation) {
        return Ok(invalid("invalid_timer_operation"));
    }
    if !(1..=7 * 86400).contains(&request.seconds) {
        return Ok(invalid("invalid_timer_duration"));
    }
    let name = request
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    if name.is_some_and(|n| n.chars().count() > 64 || n.chars().any(char::is_control)) {
        return Ok(invalid("invalid_timer_name"));
    }
    if let Some((id, due, same)) = tx
        .query_row(
            "SELECT id,due,origin_device=?4 AND seconds=?5 AND name IS ?6 AND target_room IS ?7
        FROM home_timers WHERE home=?1 AND owner=?2 AND operation=?3",
            params![
                home,
                owner,
                request.operation,
                origin,
                request.seconds,
                name,
                request.room
            ],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            },
        )
        .optional()?
    {
        return Ok(if same {
            Reply(200, json!({"id":id,"expiresAt":due*1000}))
        } else {
            Reply(409, json!({"error":"timer_operation_conflict"}))
        });
    }
    let due = time + request.seconds;
    let count: i64 = tx.query_row("SELECT count(*) FROM home_timers WHERE home=?1 AND owner=?2 AND state='scheduled' AND deadline>?3",
        params![home,owner,time],|r|r.get(0))?;
    if count >= 32 {
        return Ok(Reply(409, json!({"error":"timer_limit"})));
    }
    let id = tx.query_row("INSERT INTO home_timers(home,owner,operation,origin_device,origin_room,rule,target_room,name,seconds,due,deadline)
        SELECT d.home,?2,?3,d.id,d.room,?5,?6,?7,?8,?9,?10 FROM devices d WHERE d.home=?1 AND d.id=?4 AND d.credential IS NOT NULL
        AND (?6 IS NULL OR EXISTS (SELECT 1 FROM rooms WHERE home=?1 AND id=?6)) RETURNING id",
        params![home,owner,request.operation,origin,rule,request.room,name,request.seconds,due,due+DELIVERY_SECONDS], |r|r.get::<_,i64>(0)).optional()?;
    Ok(match id {
        Some(id) => Reply(201, json!({"id":id,"expiresAt":due*1000})),
        None => invalid("invalid_timer_destination"),
    })
}

impl Directory {
    pub fn expire_timers(&self) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let time = now()?;
        tx.execute(
            "UPDATE home_timers SET state='expired' WHERE state='scheduled' AND due<=?1 AND deadline<=?1",
            [time],
        )?;
        tx.execute(
            "UPDATE alarm_commands SET status='expired' WHERE expires<=?1
            AND status IN ('queued','offered') AND EXISTS
            (SELECT 1 FROM home_timers WHERE command=alarm_commands.id)",
            [time],
        )?;
        tx.commit()?;
        Ok(())
    }
}

pub fn dispatch_due(tx: &Transaction<'_>, session: &Session, time: i64) -> Result<()> {
    // Bind only when the chosen speaker polls for work. Until the first offer a
    // disconnect or a newer presence observation can still change the destination.
    let timer: Option<(i64, i64)> = tx
        .query_row(
            include_str!("dispatch_timer.sql"),
            params![session.home, session.device, time, time - PRESENCE_SECONDS],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((id, deadline)) = timer {
        let command = token()?;
        tx.execute(
            "INSERT INTO alarm_commands (id,home,device,operation,created,expires)
            VALUES (?1,?2,?3,?1,?4,?5)",
            params![command, session.home, session.device, time, deadline],
        )?;
        tx.execute(
            "UPDATE home_timers SET state='dispatched',command=?2 WHERE id=?1",
            params![id, command],
        )?;
    }
    Ok(())
}
