use goodwin_error::{Result, ensure};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};

use crate::{
    alarm_command::{AlarmCommand, Outcome},
    directory::{Directory, Session, now, token},
};

fn expire(tx: &Transaction<'_>, home: &str, device: &str, time: i64) -> Result<()> {
    tx.execute(
        "UPDATE alarm_commands SET status='expired' WHERE home=?1 AND device=?2
        AND expires<=?3 AND status IN ('queued','offered')",
        params![home, device, time],
    )?;
    Ok(())
}

fn live_alarm(tx: &Transaction<'_>, s: &Session, time: i64) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT COALESCE(json_extract(i.snapshot,'$.actions[0].available'),0)
        FROM devices d LEFT JOIN inventories i ON i.home=d.home AND i.device=d.id
        AND i.session=d.session AND i.revision=d.revision
        WHERE d.home=?1 AND d.id=?2 AND d.session=?3 AND d.valid_until>?4",
        params![s.home, s.device, s.id, time],
        |row| row.get(0),
    )?)
}

impl Directory {
    pub fn queue_alarm(
        &self,
        home: &str,
        device: &str,
        operation: &str,
        ttl: i64,
    ) -> Result<String> {
        ensure!(
            !operation.is_empty()
                && operation.len() <= 128
                && !operation.chars().any(char::is_control),
            "Expected an operation ID of 1 to 128 bytes"
        );
        ensure!((1..=86400).contains(&ttl), "TTL must be 1 to 86400 seconds");
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some((id, same)) = tx
            .query_row(
                "SELECT id, device=?3 AND expires-created=?4
            FROM alarm_commands WHERE home=?1 AND operation=?2",
                params![home, operation, device, ttl],
                |r| Ok((r.get(0)?, r.get::<_, bool>(1)?)),
            )
            .optional()?
        {
            ensure!(same, "Operation ID already used for a different request");
            return Ok(id);
        }
        let time = now()?;
        expire(&tx, home, device, time)?;
        let id = token()?;
        let inserted = tx.execute("INSERT INTO alarm_commands(id,home,device,operation,created,expires)
            SELECT ?1,home,id,?4,?5,?6 FROM devices WHERE home=?2 AND id=?3 AND credential IS NOT NULL
            AND (SELECT count(*) FROM alarm_commands WHERE home=?2 AND device=?3 AND status IN ('queued','offered','started')) < 128",
            params![id,home,device,operation,time,time+ttl])?;
        ensure!(
            inserted == 1,
            "Unknown or revoked speaker, or its command queue is full"
        );
        tx.commit()?;
        Ok(id)
    }

    pub fn command_status(&self, home: &str, id: &str) -> Result<Value> {
        Ok(self.db()?.query_row("SELECT device,attempts,expires,CASE
            WHEN expires<=?3 AND status IN ('queued','offered') THEN 'expired'
            WHEN expires<=?3 AND status='started' THEN 'unknown' ELSE status END
            FROM alarm_commands WHERE home=?1 AND id=?2", params![home,id,now()?], |r| {
            Ok(json!({"commandId":id, "deviceId":r.get::<_,String>(0)?, "attempts":r.get::<_,i64>(1)?,
                "expiresAt":r.get::<_,i64>(2)?, "status":r.get::<_,String>(3)?}))
        })?)
    }

    pub fn next_alarm(&self, s: &Session) -> Result<Option<Value>> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let time = now()?;
        let available = live_alarm(&tx, s, time)?;
        expire(&tx, &s.home, &s.device, time)?;
        if available {
            crate::timers::dispatch_due(&tx, s, time)?;
        }
        let command = tx
            .query_row(
                "UPDATE alarm_commands SET last_session=?3, attempts=attempts+1,
            status=CASE WHEN status='started' THEN 'started' ELSE 'offered' END
            WHERE id=(SELECT id FROM alarm_commands WHERE home=?1 AND device=?2 AND
                (status='started' OR (?4 AND status IN ('queued','offered')))
                ORDER BY (status='started') DESC, created,rowid LIMIT 1)
            RETURNING id,expires,status",
                params![s.home, s.device, s.id, available],
                |r| {
                    let alarm = AlarmCommand::timer(r.get(0)?, r.get(1)?);
                    let kind = if r.get::<_, String>(2)? == "started" {
                        "action.status"
                    } else {
                        "action.invoke"
                    };
                    Ok(json!({"type":kind, "sessionId":s.id, "request":alarm}))
                },
            )
            .optional()?;
        tx.commit()?;
        Ok(command)
    }

    // This transaction orders permission to start playback against revocation, lease
    // replacement and expiry. After a grant only a receipt lookup may be retried.
    pub fn authorize_alarm(&self, s: &Session, id: &str) -> Result<Value> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let time = now()?;
        let ready = live_alarm(&tx, s, time)?;
        let granted = ready && tx.execute("UPDATE alarm_commands SET status='started'
            WHERE home=?1 AND device=?2 AND last_session=?3 AND id=?4 AND status='offered' AND expires>?5",
            params![s.home,s.device,s.id,id,time])? == 1;
        tx.commit()?;
        let milliseconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis() as u64;
        Ok(
            json!({"type":"action.permission","sessionId":s.id,"commandId":id,"granted":granted,"serverTimeMs":milliseconds}),
        )
    }

    pub fn finish_alarm(&self, s: &Session, id: &str, outcome: Outcome) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        live_alarm(&tx, s, now()?)?;
        let updated = tx.execute(
            "UPDATE alarm_commands SET status=?5 WHERE home=?1 AND device=?2
            AND last_session=?3 AND id=?4 AND status='started'",
            params![s.home, s.device, s.id, id, outcome.as_str()],
        )?;
        ensure!(updated == 1, "Unexpected alarm result");
        tx.commit()?;
        Ok(())
    }
}
