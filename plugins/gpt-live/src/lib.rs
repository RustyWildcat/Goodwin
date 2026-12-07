#![cfg(target_arch = "wasm32")]

use goodwin_error::{Result, ensure};
use goodwin_plugin::realtime::{Event, Request, Tool};
use goodwin_plugin::{
    Plugin,
    provider::{Capability, ChatRequest, Completion, Model, ModelCatalog, ModelsRequest},
};
use goodwin_realtime::compatible::{Dialect, Provider, audio_session};
use serde_json::{Value, json};

mod chat;

#[derive(Default)]
struct Voice(Provider);

impl Plugin for Voice {
    fn registration(&self) -> Value {
        json!({"apiVersion":1, "providers":["chat"], "modelCatalog":true})
    }

    fn supports_realtime(&self) -> bool {
        true
    }

    fn realtime(&mut self, request: Request) -> Result<Event> {
        self.0.handle(request, Dialect::new(settings))
    }

    fn complete(&mut self, request: ChatRequest) -> Result<Completion> {
        chat::complete(request)
    }

    fn models(&mut self, request: ModelsRequest) -> Result<ModelCatalog> {
        ensure!(
            request.capability == Capability::Chat,
            "Expected a chat catalog"
        );
        catalog()
    }
}

fn catalog() -> Result<ModelCatalog> {
    let known = models()?;
    let available = chat::account_models();
    let ids: Vec<_> = match &available {
        Ok(account) => known
            .into_iter()
            .filter(|id| account.contains(id))
            .collect(),
        Err(_) => known,
    };
    Ok(ModelCatalog {
        available: available.is_ok(),
        default: ids.first().cloned(),
        models: ids
            .into_iter()
            .map(|id| Model {
                id,
                name: None,
                voices: vec![],
            })
            .collect(),
    })
}

fn models() -> Result<Vec<String>> {
    let mut catalog: std::collections::BTreeMap<String, Vec<String>> =
        serde_json::from_str(include_str!("../catalog.json"))?;
    catalog
        .remove("models")
        .ok_or_else(|| goodwin_error::report!("Missing GPT Live catalog"))
}

fn open() -> Result<Voice> {
    Ok(Voice::default())
}

fn settings(voice: Option<&str>, instructions: &str, language: &str, tools: &[Tool]) -> Value {
    audio_session(
        voice,
        instructions,
        tools,
        json!({"type":"audio/pcm","rate":24000}),
        json!({"model":"gpt-4o-mini-transcribe","language":language}),
    )
}

goodwin_plugin::wasm_plugin!(Voice, open);
