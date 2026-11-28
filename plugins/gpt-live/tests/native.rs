use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn native_provider_negotiates_only_realtime_and_handles_session_commands() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_goodwin-gpt-live"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for (id, method, params) in [
        (
            0,
            "initialize",
            json!({"apiVersion":1, "realtimeVoice":true, "chatStreaming":true, "speechStreaming":true}),
        ),
        (
            1,
            "provider.realtime",
            json!({"session":7, "command":{"type":"close"}}),
        ),
        (
            2,
            "provider.realtime",
            json!({"session":7, "command":{"type":"poll"}}),
        ),
        (
            3,
            "provider.realtime",
            json!({"session":8, "command":{"type":"close"}}),
        ),
    ] {
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )
        .unwrap();
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let replies: Vec<Value> = serde_json::Deserializer::from_slice(&output.stdout)
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(replies.len(), 4);
    assert_eq!(
        replies[0]["result"],
        json!({"apiVersion":1,"realtimeVoice":true})
    );
    assert_eq!(replies[1]["result"], json!({"type":"ready"}));
    assert!(replies[2]["error"].is_object());
    assert_eq!(replies[3]["result"], json!({"type":"ready"}));
}
