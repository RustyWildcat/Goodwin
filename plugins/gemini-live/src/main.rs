mod provider;
#[path = "../../../shared/realtime_socket.rs"]
mod realtime_socket;

use goodwin_error::{Context, Result, ensure};
use goodwin_plugin::{
    Plugin,
    realtime::{Event, Request},
    settings::read_settings,
};
use provider::{Endpoint, Provider};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Settings {
    #[serde(default)]
    key: String,
}

struct GeminiLive {
    provider: Provider,
    runtime: tokio::runtime::Runtime,
}
impl Plugin for GeminiLive {
    fn registration(&self) -> Value {
        json!({"apiVersion":1})
    }
    fn supports_realtime(&self) -> bool {
        true
    }
    fn realtime(&mut self, request: Request) -> Result<Event> {
        self.runtime.block_on(async {
            tokio::time::timeout(
                std::time::Duration::from_secs(10),
                self.provider.handle(request, endpoint),
            )
            .await
            .context("Gemini Live request timed out")?
        })
    }
}

fn endpoint() -> Result<Endpoint> {
    let settings: Settings = read_settings()?;
    let key = settings.key.trim();
    ensure!(!key.is_empty(), "Configure the Gemini API key");
    Ok(Endpoint {
        url: concat!(
            "https://generativelanguage.googleapis.com/ws/",
            "google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent"
        )
        .into(),
        key: key.into(),
        proxy: std::env::var("GOODWIN_PLUGIN_PROXY").ok(),
    })
}

fn main() -> Result<()> {
    goodwin_plugin::run(GeminiLive {
        provider: Provider::default(),
        runtime: tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?,
    })
}
