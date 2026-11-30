#![cfg(target_arch = "wasm32")]

use goodwin_error::Result;
use goodwin_plugin::realtime::{Event, Request, Tool};
use goodwin_realtime::{
    compatible::{Dialect, Provider},
    guest::{Live, RealtimeProvider, open},
};
use serde_json::{Value, json};

#[derive(Default)]
struct Voice(Provider);

impl RealtimeProvider for Voice {
    fn handle(&mut self, request: Request) -> Result<Event> {
        self.0.handle(
            request,
            Dialect {
                wait_for_greeting: true,
                wait_for_commit: true,
                truncate_items: false,
                capture_16khz: true,
                text_input: false,
                disable_session_tools: true,
                ..Dialect::new(settings)
            },
        )
    }
}

fn settings(voice: Option<&str>, instructions: &str, _language: &str, tools: &[Tool]) -> Value {
    let tools: Vec<_> = tools
        .iter()
        .map(|tool| {
            json!({
                "type":"function", "function":{
                    "name":tool.name, "description":tool.description, "parameters":tool.parameters
                }
            })
        })
        .collect();
    let mut session = json!({
        "modalities":["text","audio"], "turn_detection":null,
        "input_audio_transcription":{"model":"qwen3-asr-flash-realtime"},
        "instructions":instructions, "tools":tools
    });
    // Model Studio defaults to mono PCM16 at 16 kHz in and 24 kHz out.
    if let Some(voice) = voice {
        session["voice"] = voice.into();
    }
    session
}

goodwin_plugin::wasm_plugin!(Live<Voice>, open);
