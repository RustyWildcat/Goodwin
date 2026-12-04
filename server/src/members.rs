use goodwin_error::{Result, ensure};
use ring::digest::{SHA256, digest};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::directory::{Directory, name, named_row, token};

pub(super) fn member_homes(db: &Connection, user: i64) -> Result<Vec<Value>> {
    let mut query = db.prepare(
        "SELECT h.id,h.name FROM homes h JOIN memberships m ON m.home=h.id
         WHERE user_id=?1 ORDER BY h.name,h.id",
    )?;
    Ok(query
        .query_map([user], named_row)?
        .collect::<rusqlite::Result<_>>()?)
}

pub(super) fn is_member(db: &Connection, user: i64, home: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM memberships WHERE user_id=?1 AND home=?2)",
        params![user, home],
        |row| row.get(0),
    )?)
}

impl Directory {
    pub(super) fn add_user(&self, password: &str) -> Result<i64> {
        let hash = crate::password::hash(password)?;
        let db = self.db()?;
        let inserted = db.execute(
            "INSERT INTO users(password_hash) SELECT ?1 WHERE EXISTS(SELECT 1 FROM users WHERE id=1)",
            [hash],
        )?;
        ensure!(inserted == 1, "Set up the server owner in the panel first");
        Ok(db.last_insert_rowid())
    }

    pub(super) fn grant_home(&self, user: i64, home: &str) -> Result<()> {
        self.db()?.execute(
            "INSERT INTO memberships(home,user_id) VALUES (?1,?2) ON CONFLICT DO NOTHING",
            params![home, user],
        )?;
        Ok(())
    }

    pub(super) fn revoke_home(&self, user: i64, home: &str) -> Result<()> {
        self.db()?.execute(
            "DELETE FROM memberships WHERE user_id=?1 AND home=?2",
            params![user, home],
        )?;
        Ok(())
    }

    pub(super) fn authorize_phone(&self, user: i64, label: &str) -> Result<Value> {
        let credential = token()?;
        let db = self.db()?;
        db.execute(
            "INSERT INTO companion_phones(user_id,name,credential_digest) VALUES (?1,?2,?3)",
            params![
                user,
                name(label)?,
                digest(&SHA256, credential.as_bytes()).as_ref()
            ],
        )?;
        Ok(json!({"phoneId": db.last_insert_rowid(), "credential": credential}))
    }

    pub(super) fn phones(&self, user: i64) -> Result<Vec<Value>> {
        let db = self.db()?;
        let mut query =
            db.prepare("SELECT id,name FROM companion_phones WHERE user_id=?1 ORDER BY id")?;
        Ok(query
            .query_map([user], |r| {
                Ok(json!({"phoneId":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?}))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn revoke_phone(&self, phone: i64) -> Result<()> {
        let deleted = self
            .db()?
            .execute("DELETE FROM companion_phones WHERE id=?1", [phone])?;
        ensure!(deleted == 1, "Unknown phone");
        Ok(())
    }
}
