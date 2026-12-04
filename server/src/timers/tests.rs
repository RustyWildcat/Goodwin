use super::*;
use crate::alarm_command::Outcome;

struct Home {
    temp: tempfile::TempDir,
    dir: Directory,
    kitchen: Session,
    living: Session,
    kitchen_room: String,
}

impl Home {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let dir = Directory::new(&temp.path().join("private"));
        dir.initialize()?;
        dir.db()?
            .execute("INSERT INTO users VALUES (1,'test'),(2,'other')", [])?;
        let home = dir.add_home("Home")?;
        dir.db()?
            .execute("INSERT INTO memberships VALUES (?1,2)", [&home])?;
        let kitchen_room = dir.add_room(&home, "Kitchen")?;
        let living_room = dir.add_room(&home, "Living room")?;
        let pair = |room| -> Result<Session> {
            let code = dir.invite(&home, room, "Speaker")?;
            let enrollment = dir.enroll(home.clone(), &code)?.unwrap();
            let session = dir.connect(home.clone(), &enrollment.credential)?.unwrap();
            dir.inventory(
                &session,
                1,
                r#"{"actions":[{"available":true}],"alarmDelivery":true}"#,
            )?;
            Ok(session)
        };
        let kitchen = pair(&kitchen_room)?;
        let living = pair(&living_room)?;
        Ok(Self {
            temp,
            dir,
            kitchen,
            living,
            kitchen_room,
        })
    }

    fn member(&self, user: i64) -> Caller<'_> {
        Caller::Member {
            home: &self.kitchen.home,
            origin: Some(&self.kitchen.device),
            user,
        }
    }

    fn guest<'a>(&'a self, interaction: &'a str) -> Caller<'a> {
        Caller::Guest {
            session: &self.kitchen,
            interaction,
        }
    }

    fn due(&self) -> Result<()> {
        self.dir.db()?.execute(
            "UPDATE home_timers SET due=?1,deadline=?2",
            params![now()?, now()? + DELIVERY_SECONDS],
        )?;
        Ok(())
    }
}

fn request(room: Option<&str>) -> Action {
    Action::Create(Create {
        operation: "operation-1".into(),
        seconds: 120,
        name: Some("Tea".into()),
        room: room.map(String::from),
    })
}

#[test]
fn retry_after_restart_returns_the_persisted_timer_and_cancel_is_owner_scoped() -> Result<()> {
    let f = Home::new()?;
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| f.dir.timer_action(f.member(1), request(None)));
        let b = f.dir.timer_action(f.member(1), request(None));
        (a.join().unwrap(), b)
    });
    let (a, b) = (a?, b?);
    assert_eq!(a.1, b.1);
    assert!(matches!((a.0, b.0), (201, 200) | (200, 201)));
    let restarted = Directory::new(&f.temp.path().join("private"));
    let _lock = restarted.start_server()?;
    assert_eq!(restarted.timer_action(f.member(1), request(None))?.1, a.1);
    assert_eq!(
        restarted
            .timer_action(f.member(1), request(Some(&f.kitchen_room)))?
            .0,
        409
    );
    let list = restarted.timer_action(f.member(1), Action::List)?.1;
    assert_eq!(list["timers"].as_array().unwrap().len(), 1);
    let timer = &list["timers"][0];
    assert_eq!(timer["rule"], "follow");
    assert_eq!(timer["originRoom"], f.kitchen_room);
    assert_eq!(timer["expiresAt"], a.1["expiresAt"]);
    assert_eq!(
        restarted.timer_action(f.member(2), Action::List)?.1["timers"],
        json!([])
    );
    let id = a.1["id"].as_i64().unwrap();
    assert_eq!(
        restarted
            .timer_action(f.member(2), Action::Cancel { id })?
            .0,
        404
    );
    assert_eq!(
        restarted
            .timer_action(f.member(1), Action::Cancel { id })?
            .0,
        204
    );
    assert_eq!(restarted.timer_action(f.member(1), request(None))?.1, a.1);
    assert_eq!(
        restarted.timer_action(f.member(1), Action::List)?.1["timers"],
        json!([])
    );
    Ok(())
}

#[test]
fn follow_uses_only_the_owners_fresh_reachable_room_and_fixed_or_guest_stays_in_origin()
-> Result<()> {
    for (scenario, follows) in [
        ("fresh", true),
        ("other", false),
        ("stale", false),
        ("offline", false),
        ("fixed", false),
        ("guest", false),
    ] {
        let f = Home::new()?;
        let caller = || {
            if scenario == "guest" {
                f.guest("first")
            } else {
                f.member(1)
            }
        };
        let fixed = (scenario == "fixed").then_some(f.kitchen_room.as_str());
        assert_eq!(f.dir.timer_action(caller(), request(fixed))?.0, 201);
        f.dir.observe_presence(
            &f.kitchen.home,
            if scenario == "other" { 2 } else { 1 },
            &f.living.device,
        )?;
        if scenario == "stale" {
            f.dir
                .db()?
                .execute("UPDATE timer_presence SET observed=0", [])?;
        }
        if scenario == "offline" {
            f.dir.disconnect(&f.living)?;
        }
        f.due()?;
        let (target, other) = if follows {
            (&f.living, &f.kitchen)
        } else {
            (&f.kitchen, &f.living)
        };
        if scenario != "offline" {
            assert!(f.dir.next_alarm(other)?.is_none(), "{scenario}");
        }
        let message = f.dir.next_alarm(target)?.expect(scenario);
        let command = message["request"]["commandId"].as_str().unwrap();
        assert_eq!(f.dir.authorize_alarm(target, command)?["granted"], true);
        f.dir.finish_alarm(target, command, Outcome::Completed)?;
        assert!(f.dir.next_alarm(target)?.is_none());
        assert_eq!(
            f.dir.timer_action(caller(), Action::List)?.1["timers"][0]["status"],
            "completed"
        );
    }
    Ok(())
}

#[test]
fn an_unreachable_explicit_room_expires_without_a_fallback_or_late_replay() -> Result<()> {
    let f = Home::new()?;
    f.dir
        .timer_action(f.guest("first"), request(Some(&f.kitchen_room)))?;
    assert_eq!(
        f.dir.timer_action(f.guest("second"), Action::List)?.1["timers"],
        json!([])
    );
    f.due()?;
    f.dir
        .inventory(&f.kitchen, 2, r#"{"alarmDelivery":true,"actions":[]}"#)?;
    assert!(f.dir.next_alarm(&f.living)?.is_none());
    assert_eq!(
        f.dir.timer_action(f.guest("first"), Action::List)?.1["timers"][0]["status"],
        "pending"
    );
    f.dir
        .db()?
        .execute("UPDATE home_timers SET deadline=?1", [now()?])?;
    f.dir.expire_timers()?;
    f.dir.inventory(
        &f.kitchen,
        3,
        r#"{"alarmDelivery":true,"actions":[{"available":true}]}"#,
    )?;
    assert!(f.dir.next_alarm(&f.kitchen)?.is_none());
    assert_eq!(
        f.dir.timer_action(f.guest("first"), Action::List)?.1["timers"][0]["status"],
        "expired"
    );
    Ok(())
}
