use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use goodwin_error::{Context, Result, ensure};
use ring::digest::{SHA256, digest};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};

pub const LEASE_SECONDS: i64 = 30;
pub(super) const INVITE_SECONDS: i64 = 300;

#[derive(Clone)]
pub struct Directory(PathBuf);

pub struct Enrollment {
    pub home_id: String,
    pub device_id: String,
    pub credential: String,
}

pub struct Session {
    pub home: String,
    pub device: String,
    pub id: String,
}

pub fn now() -> Result<i64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_secs()
        .try_into()?)
}

pub(super) fn token() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(super) fn name(value: &str) -> Result<&str> {
    let value = value.trim();
    ensure!(
        !value.is_empty() && value.len() <= 128 && !value.chars().any(char::is_control),
        "Invalid display name"
    );
    Ok(value)
}

impl Directory {
    pub fn new(path: &Path) -> Self {
        Self(path.into())
    }

    // Called only with a home ID from an authenticated session or membership.
    pub(super) fn assistant_dir(&self, home: &str) -> Option<PathBuf> {
        let dir = self.0.join("assistants").join(home);
        dir.join("config.json").is_file().then_some(dir)
    }

    fn open(&self, flags: OpenFlags) -> Result<Connection> {
        let db = Connection::open_with_flags(self.0.join("homes.sqlite3"), flags)?;
        db.pragma_update(None, "foreign_keys", true)?;
        Ok(db)
    }

    pub(super) fn db(&self) -> Result<Connection> {
        self.open(OpenFlags::SQLITE_OPEN_READ_WRITE)
    }

    pub fn initialize(&self) -> Result<()> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&self.0)?;
        #[cfg(unix)]
        ensure!(
            std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&self.0)?.permissions()) & 0o077
                == 0,
            "Use a private data directory (mode 0700)"
        );
        let mut db =
            self.open(OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let tx = db.transaction()?;
        tx.execute_batch(include_str!("schema.sql"))?;
        tx.commit()?;
        self.upgrade()
    }

    pub fn upgrade(&self) -> Result<()> {
        let mut db = self.db()?;
        if db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 0 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if tx.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? == 0 {
                tx.execute_batch(
                    "ALTER TABLE invites ADD COLUMN panel_url TEXT;
                                  ALTER TABLE devices ADD COLUMN panel_url TEXT;
                                  PRAGMA user_version=1;",
                )?;
            }
            tx.commit()?;
        }
        db.execute_batch(include_str!("panel_schema.sql"))?;
        db.execute_batch(include_str!("commands.sql"))?;
        db.execute_batch(include_str!("timers.sql"))?;
        Ok(())
    }

    pub fn start_server(&self) -> Result<File> {
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.0.join("server.lock"))?;
        lock.try_lock().context("Lock Goodwin Server directory")?;
        self.db()?.execute("UPDATE devices SET session=NULL, valid_until=NULL, revision=0 WHERE session IS NOT NULL", [])?;
        Ok(lock)
    }

    pub fn add_home(&self, label: &str) -> Result<String> {
        self.add_home_for(label, 1)
    }

    pub(super) fn add_home_for(&self, label: &str, owner: i64) -> Result<String> {
        let id = token()?;
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO homes VALUES (?1, ?2)",
            params![id, name(label)?],
        )?;
        tx.execute(
            "INSERT INTO memberships(home,user_id) SELECT ?1,id FROM users WHERE id=?2",
            params![id, owner],
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn homes(&self) -> Result<Vec<Value>> {
        let db = self.db()?;
        let mut query = db.prepare("SELECT id, name FROM homes ORDER BY name, id")?;
        Ok(query
            .query_map([], named_row)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_room(&self, home: &str, label: &str) -> Result<String> {
        let id = token()?;
        self.db()?.execute(
            "INSERT INTO rooms VALUES (?1, ?2, ?3)",
            params![home, id, name(label)?],
        )?;
        Ok(id)
    }

    pub fn rooms(&self, home: &str) -> Result<Vec<Value>> {
        Self::rooms_in(&self.db()?, home)
    }

    pub(super) fn rooms_in(db: &Connection, home: &str) -> Result<Vec<Value>> {
        let mut query = db.prepare("SELECT id, name FROM rooms WHERE home=?1 ORDER BY name, id")?;
        Ok(query
            .query_map([home], named_row)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn invite(&self, home: &str, room: &str, label: &str) -> Result<String> {
        self.invite_with_panel(home, room, label, None)
    }

    pub fn invite_with_panel(
        &self,
        home: &str,
        room: &str,
        label: &str,
        panel_url: Option<&str>,
    ) -> Result<String> {
        Ok(self.issue_invitation(home, room, label, panel_url)?.0)
    }

    pub(super) fn issue_invitation(
        &self,
        home: &str,
        room: &str,
        label: &str,
        panel_url: Option<&str>,
    ) -> Result<(String, i64)> {
        let code = token()?;
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let time = now()?;
        tx.execute("DELETE FROM invites WHERE expires<=?1", [time])?;
        tx.execute(
            "INSERT INTO invites(digest,home,room,name,expires,panel_url) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                digest(&SHA256, code.as_bytes()).as_ref(),
                home,
                room,
                name(label)?,
                time + INVITE_SECONDS, panel_url
            ],
        )?;
        tx.commit()?;
        Ok((code, time + INVITE_SECONDS))
    }

    pub fn enroll(&self, home: String, code: &str) -> Result<Option<Enrollment>> {
        let key = digest(&SHA256, code.as_bytes());
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let device = token()?;
        let credential = token()?;
        let inserted = tx.execute(
            "INSERT INTO devices(home,id,room,name,credential,panel_url)
            SELECT home,?1,room,name,?2,panel_url FROM invites WHERE digest=?3 AND home=?4 AND expires>?5",
            params![
                device,
                digest(&SHA256, credential.as_bytes()).as_ref(),
                key.as_ref(),
                home,
                now()?
            ],
        )?;
        if inserted == 0 {
            return Ok(None);
        }
        tx.execute("DELETE FROM invites WHERE digest=?1", [key.as_ref()])?;
        tx.commit()?;
        Ok(Some(Enrollment {
            home_id: home,
            device_id: device,
            credential,
        }))
    }

    pub fn connect(&self, home: String, credential: &str) -> Result<Option<Session>> {
        let id = token()?;
        let time = now()?;
        let device = self
            .db()?
            .query_row(
                "UPDATE devices SET session=?1,revision=0,last_seen=?2,valid_until=?3
            WHERE home=?4 AND credential=?5 RETURNING id",
                params![
                    id,
                    time,
                    time + LEASE_SECONDS,
                    home,
                    digest(&SHA256, credential.as_bytes()).as_ref()
                ],
                |row| row.get(0),
            )
            .optional()?;
        Ok(device.map(|device| Session { home, device, id }))
    }

    pub fn heartbeat(&self, s: &Session) -> Result<()> {
        let time = now()?;
        let updated = self.db()?.execute(
            "UPDATE devices SET last_seen=?1,valid_until=?2
            WHERE home=?3 AND id=?4 AND session=?5 AND valid_until>?1",
            params![time, time + LEASE_SECONDS, s.home, s.device, s.id],
        )?;
        ensure!(updated == 1, "Inactive session");
        Ok(())
    }

    pub fn check_session(&self, s: &Session) -> Result<()> {
        self.db()?.query_row(
            "SELECT 1 FROM devices WHERE home=?1 AND id=?2 AND session=?3 AND valid_until>?4",
            params![s.home, s.device, s.id, now()?],
            |_| Ok(()),
        )?;
        Ok(())
    }

    pub fn inventory(&self, s: &Session, revision: i64, snapshot: &str) -> Result<bool> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let time = now()?;
        let updated = tx.execute(
            "UPDATE devices SET revision=?1,last_seen=?2
            WHERE home=?3 AND id=?4 AND session=?5 AND valid_until>?2 AND revision<?1",
            params![revision, time, s.home, s.device, s.id],
        )?;
        if updated == 0 {
            tx.query_row(
                "SELECT 1 FROM devices WHERE home=?1 AND id=?2 AND session=?3 AND valid_until>?4",
                params![s.home, s.device, s.id, time],
                |_| Ok(()),
            )?;
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO inventories VALUES (?1,?2,?3,?4,?5,?6)",
            params![s.home, s.device, s.id, revision, time, snapshot],
        )?;
        tx.execute(
            "DELETE FROM inventories WHERE rowid IN (SELECT rowid FROM inventories
            WHERE home=?1 AND device=?2 ORDER BY rowid DESC LIMIT -1 OFFSET 16)",
            params![s.home, s.device],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn disconnect(&self, s: &Session) -> Result<()> {
        self.db()?.execute("UPDATE devices SET session=NULL,valid_until=NULL,revision=0 WHERE home=?1 AND id=?2 AND session=?3",
            params![s.home,s.device,s.id])?;
        Ok(())
    }

    pub fn move_device(&self, home: &str, device: &str, room: &str) -> Result<()> {
        let count = self.db()?.execute(
            "UPDATE devices SET room=?3 WHERE home=?1 AND id=?2",
            params![home, device, room],
        )?;
        ensure!(count == 1, "Unknown device in this home");
        Ok(())
    }

    pub fn revoke(&self, home: &str, device: &str) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let count = tx.execute("UPDATE devices SET credential=NULL,session=NULL,valid_until=NULL,revision=0 WHERE home=?1 AND id=?2", params![home,device])?;
        ensure!(count == 1, "Unknown device in this home");
        tx.execute("UPDATE alarm_commands SET status=CASE WHEN status='started' THEN 'unknown' ELSE 'revoked' END
            WHERE home=?1 AND device=?2 AND status IN ('queued','offered','started')", params![home,device])?;
        tx.commit()?;
        Ok(())
    }

    pub fn devices(&self, home: &str) -> Result<Vec<Value>> {
        Self::devices_in(&self.db()?, home)
    }

    pub(super) fn devices_in(db: &Connection, home: &str) -> Result<Vec<Value>> {
        let mut query = db.prepare(
            "SELECT d.id,d.name,d.room,d.credential IS NULL,d.last_seen,
            coalesce(d.valid_until>?2 AND d.revision>0,0), i.snapshot,d.panel_url
            FROM devices d LEFT JOIN inventories i ON i.rowid=(SELECT max(rowid) FROM inventories
                WHERE home=d.home AND device=d.id)
            WHERE d.home=?1 ORDER BY d.name,d.id",
        )?;
        let mut rows = query.query(params![home, now()?])?;
        let mut devices = Vec::new();
        while let Some(row) = rows.next()? {
            let snapshot = row
                .get::<_, Option<String>>(6)?
                .map(|v| serde_json::from_str::<Value>(&v))
                .transpose()?;
            devices.push(
                json!({"id":row.get::<_,String>(0)?, "name":row.get::<_,String>(1)?,
                "roomId":row.get::<_,String>(2)?, "revoked":row.get::<_,bool>(3)?,
                "lastSeen":row.get::<_,Option<i64>>(4)?, "inventoryLive":row.get::<_,bool>(5)?,
                "lastInventory":snapshot,"panelUrl":row.get::<_,Option<String>>(7)?}),
            );
        }
        Ok(devices)
    }
}

pub(super) fn named_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({"id":row.get::<_,String>(0)?, "name":row.get::<_,String>(1)?}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_devices_survive_upgrade_and_discovered_panels_survive_reconnect() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = Directory::new(temp.path());
        let db = Connection::open(temp.path().join("homes.sqlite3"))?;
        db.execute_batch(include_str!("schema.sql"))?;
        db.execute_batch("INSERT INTO homes VALUES ('home','Home');
                          INSERT INTO rooms VALUES ('home','room','Room');
                          INSERT INTO devices(home,id,name,room) VALUES ('home','legacy','Legacy','room');")?;
        dir.upgrade()?;
        dir.upgrade()?;
        assert!(dir.devices("home")?[0]["panelUrl"].is_null());
        let panel = "http://goodwin-1234567890abcdef1234567890abcdef.local:8787/";
        let code = dir.invite_with_panel("home", "room", "Mini", Some(panel))?;
        let enrolled = dir.enroll("home".into(), &code)?.unwrap();
        for _ in 0..2 {
            let session = dir.connect("home".into(), &enrolled.credential)?.unwrap();
            assert_eq!(session.device, enrolled.device_id);
            dir.disconnect(&session)?;
        }
        let devices = dir.devices("home")?;
        assert_eq!(devices.len(), 2);
        assert_eq!(
            devices
                .iter()
                .find(|row| row["id"] == enrolled.device_id)
                .unwrap()["panelUrl"],
            panel
        );
        Ok(())
    }

    #[test]
    fn expired_invites_and_leases_cannot_be_reused() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = Directory::new(&temp.path().join("private"));
        dir.initialize()?;
        let home = dir.add_home("Home")?;
        let room = dir.add_room(&home, "Kitchen")?;
        let expired = dir.invite(&home, &room, "Mini")?;
        dir.db()?
            .execute("UPDATE invites SET expires=?1", [now()?])?;
        assert!(dir.enroll(home.clone(), &expired)?.is_none());
        let code = dir.invite(&home, &room, "Mini")?;
        let paired = dir.enroll(home.clone(), &code)?.unwrap();
        let session = dir.connect(home.clone(), &paired.credential)?.unwrap();
        assert!(dir.inventory(&session, 1, "{}")?);
        dir.db()?
            .execute("UPDATE devices SET valid_until=?1", [now()?])?;
        assert!(dir.heartbeat(&session).is_err());
        assert!(dir.inventory(&session, 2, "{}").is_err());
        assert_eq!(dir.devices(&home)?[0]["inventoryLive"], false);
        Ok(())
    }
}
