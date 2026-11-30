#![cfg(target_arch = "wasm32")]

use goodwin_error::Result;
use goodwin_plugin::realtime::{Event, Request, Tool};
use goodwin_realtime::{
    compatible::{Dialect, Provider, audio_session},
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
                ignore_error: |code| code == "conversation_already_has_active_response",
                ..Dialect::new(settings)
            },
        )
    }
}

fn settings(voice: Option<&str>, instructions: &str, language: &str, tools: &[Tool]) -> Value {
    audio_session(
        voice,
        instructions,
        tools,
        json!({"type":"audio/pcm"}),
        json!({"language":language}),
    )
}

goodwin_plugin::wasm_plugin!(Live<Voice>, open);
