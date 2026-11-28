use crate::{Endpoint, Provider, RealtimeApi};
use goodwin_error::{Context, Result, ensure};
use goodwin_plugin::{
    Plugin,
    realtime::{Event, Request},
    settings::read_settings,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Settings {
    #[serde(default)]
    workspace_domain: String,
    #[serde(default)]
    key: String,
}

struct NativePlugin {
    api: RealtimeApi,
    provider: Provider,
    runtime: tokio::runtime::Runtime,
}
impl Plugin for NativePlugin {
    fn registration(&self) -> Value {
        json!({"apiVersion":1})
    }
    fn supports_realtime(&self) -> bool {
        true
    }
    fn realtime(&mut self, request: Request) -> Result<Event> {
        let endpoint = || {
            let settings: Settings = read_settings()?;
            let (base_url, name) = match self.api {
                RealtimeApi::OpenAi => ("https://api.openai.com/v1".into(), "OpenAI"),
                RealtimeApi::ElevenLabs => {
                    ("https://api.elevenlabs.io/v1/convai".into(), "ElevenLabs")
                }
                RealtimeApi::Qwen => (
                    crate::qwen::base_url(&settings.workspace_domain)?,
                    "DashScope",
                ),
            };
            let key = settings.key.trim();
            ensure!(!key.is_empty(), "Configure the {name} API key");
            Ok(Endpoint {
                api: self.api,
                base_url,
                key: key.into(),
                proxy: std::env::var("GOODWIN_PLUGIN_PROXY").ok(),
            })
        };
        self.runtime.block_on(async {
            tokio::time::timeout(
                std::time::Duration::from_secs(10),
                self.provider.handle(request, endpoint),
            )
            .await
            .context("Realtime request timed out")?
        })
    }
}
pub fn run(api: RealtimeApi) -> Result<()> {
    goodwin_plugin::run(NativePlugin {
        api,
        provider: Provider::default(),
        runtime: tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?,
    })
}
