use goodwin_error::{Result, ensure};
use goodwin_gpt_live::{Endpoint, Provider};
use goodwin_plugin::{
    Plugin,
    realtime::{Event, Request},
    settings::read_settings,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Settings {
    key: String,
}

struct GptLive {
    provider: Provider,
    runtime: tokio::runtime::Runtime,
}
impl Plugin for GptLive {
    fn registration(&self) -> Value {
        json!({"apiVersion":1})
    }
    fn supports_realtime(&self) -> bool {
        true
    }
    fn realtime(&mut self, request: Request) -> Result<Event> {
        self.runtime.block_on(self.provider.handle(request, || {
            let settings: Settings = read_settings()?;
            ensure!(
                !settings.key.trim().is_empty(),
                "Configure the OpenAI API key"
            );
            Ok(Endpoint {
                base_url: "https://api.openai.com/v1".into(),
                key: settings.key,
                proxy: std::env::var("GOODWIN_PLUGIN_PROXY").ok(),
            })
        }))
    }
}
fn main() -> Result<()> {
    goodwin_plugin::run(GptLive {
        provider: Provider::default(),
        runtime: tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?,
    })
}
