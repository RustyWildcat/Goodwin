#![cfg(any(test, target_arch = "wasm32"))]

mod schedule;
#[cfg(target_arch = "wasm32")]
mod wasm;

use goodwin_plugin::{HttpRequest, HttpResponse, ToolCall};
use schedule::{Rejection, State};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

fn registration() -> Value {
    json!({
        "apiVersion": 1,
        "timerAlarms": true,
        "voiceContextTool": "list",
        "pages": [{
            "id": "main", "path": "", "navigation": true, "icon": "alarm",
            "title": {"en": "Alarms", "ru": "Будильники"}
        }],
        "routes": [
            {"method": "GET", "path": "/alarms"},
            {"method": "POST", "path": "/alarms"},
            {"method": "POST", "path": "/update"},
            {"method": "POST", "path": "/enable"},
            {"method": "POST", "path": "/remove"},
            {"method": "POST", "path": "/stop"},
            {"method": "POST", "path": "/snooze"}
        ],
        "tools": serde_json::from_str::<Value>(include_str!("tools.json")).expect("valid alarm tool definitions")
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    id: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    id: u64,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    id: u64,
    schedule: schedule::Draft,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ringing {
    id: Option<u64>,
}

fn arguments<T: DeserializeOwned>(args: Value) -> Result<T, Rejection> {
    serde_json::from_value(args).map_err(|_| "invalid_arguments")
}

fn action(
    state: &mut State,
    name: &str,
    args: Value,
    now: Option<u64>,
) -> Result<Value, Rejection> {
    let value = match name {
        "list" => json!({
            "clockReady": now.is_some(),
            "timeZone": state.time_zone,
            "localDateTime": now.and_then(|now| state.local_date_time(now)),
            "alarms": state.alarms
        }),
        "create" => {
            json!(state.save_alarm(None, arguments(args)?, now.ok_or("clock_unavailable")?)?)
        }
        "update" => {
            let Update { id, schedule } = arguments(args)?;
            json!(state.save_alarm(Some(id), schedule, now.ok_or("clock_unavailable")?)?)
        }
        "enable" => {
            let Switch { id, enabled } = arguments(args)?;
            json!(state.set_enabled(id, enabled, now)?)
        }
        "remove" => {
            let Target { id } = arguments(args)?;
            json!(state.remove(id)?)
        }
        "stop" | "snooze" => {
            let Ringing { id } = arguments(args)?;
            json!({"affected": state.settle(id, name == "snooze", now)?})
        }
        _ => return Err("not_found"),
    };
    Ok(value)
}

fn http(state: &mut State, request: HttpRequest, now: Option<u64>) -> HttpResponse {
    let (name, status) = match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/alarms") => ("list", 200),
        ("POST", "/alarms") => ("create", 201),
        ("POST", "/update") => ("update", 200),
        ("POST", "/enable") => ("enable", 200),
        ("POST", "/remove") => ("remove", 200),
        ("POST", "/stop") => ("stop", 200),
        ("POST", "/snooze") => ("snooze", 200),
        _ => return HttpResponse::json(404, json!({"error":"not_found"})),
    };
    match action(state, name, request.body, now) {
        Ok(body) => HttpResponse::json(status, body),
        Err(error) => {
            let status = match error {
                "alarm_not_found" => 404,
                "alarm_limit" | "alarm_not_ringing" => 409,
                "clock_unavailable" => 503,
                _ => 400,
            };
            HttpResponse::json(status, json!({"error":error}))
        }
    }
}

fn tool(state: &mut State, call: ToolCall, now: Option<u64>) -> Value {
    action(state, &call.name, call.arguments, now).unwrap_or_else(|error| json!({"error":error}))
}

#[cfg(test)]
mod tests;
