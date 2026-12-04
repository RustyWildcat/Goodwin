use std::cell::RefCell;

use goodwin_plugin::{
    rpc::Frame,
    timer::{MIN_TRUSTED_WALL_MS, POLL_METHOD},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{http, registration, schedule::State, tool};

thread_local! {
    static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Initialize {
    api_version: u32,
    state: Option<State>,
    timer_alarms: bool,
}

fn dispatch(frame: &Frame<'_>, stored: &mut Option<State>) -> Option<Value> {
    if frame.method == "initialize" {
        let init: Initialize = frame.params().ok()?;
        if init.api_version != 1 || !init.timer_alarms || stored.is_some() {
            return None;
        }
        *stored = Some(init.state.unwrap_or_default());
        return Some(json!({"jsonrpc":"2.0", "id":frame.id, "result":registration()}));
    }

    let state = stored.as_mut()?;
    let mut next = state.clone();
    let now = frame.now_ms.filter(|&now| now >= MIN_TRUSTED_WALL_MS);
    if let Some(now) = now {
        next.advance(now);
    }
    let result = match frame.method.as_str() {
        "http" => serde_json::to_value(http(&mut next, frame.params().ok()?, now)).ok()?,
        "tool" => tool(&mut next, frame.params().ok()?, now),
        POLL_METHOD => serde_json::to_value(next.poll(frame.params().ok()?, now)).ok()?,
        _ => return None,
    };
    let mut reply = json!({"jsonrpc":"2.0", "id":frame.id, "result":result});
    if *state != next {
        reply["state"] = serde_json::to_value(&next).ok()?;
        *state = next;
    }
    Some(reply)
}

#[unsafe(no_mangle)]
extern "C" fn goodwin_input(length: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|buffer| {
        buffer.resize(length, 0);
        buffer.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
extern "C" fn goodwin_buffer() -> *mut u8 {
    BUFFER.with_borrow_mut(Vec::as_mut_ptr)
}

#[unsafe(no_mangle)]
extern "C" fn goodwin_call(length: usize) -> i32 {
    BUFFER.with_borrow_mut(|buffer| {
        let Ok(frame) = Frame::read(buffer.get(..length).unwrap_or_default()) else {
            return -1;
        };
        let reply = STATE.with_borrow_mut(|stored| dispatch(&frame, stored)).unwrap_or_else(|| {
            json!({"jsonrpc":"2.0", "id":frame.id, "error":{"code":-32000,"message":"Alarm request failed"}})
        });
        let Ok(output) = serde_json::to_vec(&reply) else {
            return -1;
        };
        *buffer = output;
        buffer.len() as i32
    })
}
