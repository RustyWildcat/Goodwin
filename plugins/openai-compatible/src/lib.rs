#[cfg(not(target_arch = "wasm32"))]
#[path = "../../../shared/http_tls.rs"]
mod http_tls;
mod upstream;

use serde::Deserialize;

pub use upstream::{Protocol, Upstream};

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Config {
    pub base_url: String,
    pub transcription_model: String,
    pub chat_model: String,
    pub speech_model: String,
    pub voice: String,
    pub key: String,
}

impl Config {
    pub fn openrouter() -> Self {
        serde_json::from_slice(include_bytes!("../openrouter-defaults.json"))
            .expect("bundled OpenRouter defaults")
    }
}
