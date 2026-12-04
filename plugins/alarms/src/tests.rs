use goodwin_plugin::timer::Poll;
use jiff::Timestamp;

use super::*;

fn at(value: &str) -> u64 {
    value.parse::<Timestamp>().unwrap().as_millisecond() as u64
}

fn call(state: &mut State, name: &str, arguments: Value, now: Option<u64>) -> Value {
    if let Some(now) = now {
        state.advance(now);
    }
    tool(
        state,
        ToolCall {
            name: name.into(),
            arguments,
            voice_turn: 1,
        },
        now,
    )
}

fn poll(state: &mut State, now: u64, played: Option<u64>) -> goodwin_plugin::timer::Status {
    state.advance(now);
    state.poll(Poll { played }, Some(now))
}

#[test]
fn scheduled_alarm_can_reload_and_retries_the_signal_until_acknowledged() {
    let before = at("2026-12-04T03:45:00Z");
    let due = at("2026-12-04T04:00:00Z");
    let mut state = State::default();
    let created = call(
        &mut state,
        "create",
        json!({"time":"07:00","timeZone":"Europe/Minsk"}),
        Some(before),
    );
    assert_eq!(registration()["timerAlarms"], true);
    assert_eq!(created["nextAt"], due);
    assert_eq!(poll(&mut state, due - 1, None).alarm, None);
    let first = poll(&mut state, due, None).alarm.unwrap();
    let mut state: State = serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
    assert_eq!(poll(&mut state, due + 100, None).alarm, Some(first));
    let acknowledged = poll(&mut state, due + 200, Some(first));
    assert_eq!(acknowledged.alarm, None);
    assert_eq!(acknowledged.wake_after_ms, Some(5_000));
    assert_ne!(poll(&mut state, due + 5_200, None).alarm.unwrap(), first);
    assert_eq!(poll(&mut state, due + 60_000, None).alarm, None);
    let snapshot = call(&mut state, "list", json!({}), Some(due + 60_000));
    assert!(snapshot["alarms"][0]["nextAt"].is_null());
    assert!(snapshot["alarms"][0]["ringUntil"].is_null());
}

#[test]
fn snoozing_and_stopping_keep_the_next_weekday_occurrence() {
    let friday = at("2026-12-04T04:00:00Z");
    let monday = at("2026-12-07T04:00:00Z");
    let mut state = State::default();
    call(
        &mut state,
        "create",
        json!({"time":"07:00","timeZone":"Europe/Minsk","weekdays":[5,1,2,3,4,1]}),
        Some(friday - 60_000),
    );
    assert!(poll(&mut state, friday, None).alarm.is_some());
    assert_eq!(
        call(&mut state, "snooze", json!({}), Some(friday))["affected"],
        1
    );
    assert_eq!(poll(&mut state, friday + 599_999, None).alarm, None);
    assert!(poll(&mut state, friday + 600_000, None).alarm.is_some());
    assert_eq!(
        call(&mut state, "stop", json!({"id":1}), Some(friday + 600_000))["affected"],
        1
    );
    assert_eq!(poll(&mut state, friday + 600_000, None).alarm, None);
    assert_eq!(
        call(&mut state, "list", json!({}), Some(friday + 600_000))["alarms"][0]["nextAt"],
        monday
    );
}

#[test]
fn an_outage_skips_old_rings_but_recovers_a_recent_repeat() {
    let friday = at("2026-12-04T07:00:00Z");
    let mut state = State::default();
    call(
        &mut state,
        "create",
        json!({"time":"07:00","timeZone":"UTC"}),
        Some(friday - 60_000),
    );
    call(
        &mut state,
        "create",
        json!({"time":"07:00","weekdays":[1,2,3,4,5,6,7]}),
        Some(friday - 60_000),
    );
    let sunday = at("2026-12-06T07:03:00Z");
    assert!(poll(&mut state, sunday, None).alarm.is_some());
    let snapshot = call(&mut state, "list", json!({}), Some(sunday));
    assert!(snapshot["alarms"][0]["ringUntil"].is_null());
    assert!(snapshot["alarms"][1]["ringUntil"].is_number());
    assert_eq!(snapshot["alarms"][1]["nextAt"], at("2026-12-07T07:00:00Z"));
}

#[test]
fn repeats_follow_local_time_across_unusual_clock_hours() {
    let mut state = State::default();
    let now = at("2026-03-28T08:00:00Z");
    let created = call(
        &mut state,
        "create",
        json!({"time":"02:30","timeZone":"Europe/Berlin","weekdays":[7]}),
        Some(now),
    );
    let spring = at("2026-03-29T01:30:00Z");
    assert_eq!(created["nextAt"], spring);
    poll(&mut state, spring, None);
    let snapshot = call(&mut state, "list", json!({}), Some(spring));
    assert_eq!(snapshot["alarms"][0]["nextAt"], at("2026-04-05T00:30:00Z"));
    let fall = at("2026-10-25T00:30:00Z");
    poll(&mut state, fall, None);
    assert!(call(&mut state, "list", json!({}), Some(fall))["alarms"][0]["ringUntil"].is_number());
    assert_eq!(poll(&mut state, fall + 3_600_000, None).alarm, None);
}

#[test]
fn invalid_changes_leave_the_saved_alarm_and_disabled_dates_can_be_restored() {
    let now = at("2026-12-04T07:00:00Z");
    let mut state = State::default();
    let request = HttpRequest {
        method: "POST".into(),
        path: "/alarms".into(),
        query: None,
        body: json!({"time":"09:00","timeZone":"UTC","when":"2026-12-10"}),
    };
    let response = serde_json::to_value(http(&mut state, request, Some(now))).unwrap();
    assert_eq!(response["status"], 201);
    let rejected = call(
        &mut state,
        "update",
        json!({"id":1,"schedule":{"time":"24:00"}}),
        Some(now),
    );
    assert_eq!(rejected["error"], "invalid_time");
    call(&mut state, "enable", json!({"id":1,"enabled":false}), None);
    assert_eq!(
        call(&mut state, "enable", json!({"id":1,"enabled":true}), None)["error"],
        "clock_unavailable"
    );
    let restored = call(
        &mut state,
        "enable",
        json!({"id":1,"enabled":true}),
        Some(now),
    );
    assert_eq!(restored["nextAt"], at("2026-12-10T09:00:00Z"));
}

#[test]
fn registers_the_alarm_page_and_read_only_voice_context() {
    let registration = registration();
    assert_eq!(registration["timerAlarms"], true);
    assert_eq!(registration["voiceContextTool"], "list");
    assert_eq!(registration["pages"][0]["title"]["ru"], "Будильники");
}
