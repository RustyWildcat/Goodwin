#[cfg(not(target_os = "espidf"))]
mod app;
#[cfg(any(not(target_os = "espidf"), feature = "wasm-plugins"))]
mod assistant;
#[cfg(target_os = "espidf")]
mod builtin_assistant;
#[cfg(any(
    not(target_os = "espidf"),
    feature = "wake-tflite",
    feature = "wasm-plugins"
))]
#[path = "../shared/checksum.rs"]
mod checksum;
#[cfg(not(target_os = "espidf"))]
mod config;
#[cfg(not(target_os = "espidf"))]
mod core_update;
mod diagnostics;
mod discovery;
#[cfg(not(target_os = "espidf"))]
#[path = "../shared/http_tls.rs"]
mod http_tls;
#[cfg(not(target_os = "espidf"))]
mod journal;
mod journal_format;
mod model;
#[cfg(all(feature = "wasm-plugins", target_os = "linux"))]
mod network;
#[cfg(not(target_os = "espidf"))]
mod panel;
mod panel_core;
#[cfg(not(target_os = "espidf"))]
#[path = "../shared/panel_http.rs"]
mod panel_http;
mod password;
#[cfg(not(target_os = "espidf"))]
mod persistence;
mod platform;
#[cfg(any(not(target_os = "espidf"), feature = "wasm-plugins"))]
mod plugin_rpc;
#[cfg(all(
    feature = "wasm-plugins",
    any(target_os = "linux", target_os = "espidf")
))]
mod plugin_wasm;
#[cfg(any(not(target_os = "espidf"), feature = "wasm-plugins"))]
mod plugins;
#[cfg(not(target_os = "espidf"))]
mod providers;
#[cfg(not(target_os = "espidf"))]
mod realtime;
#[cfg(not(target_os = "espidf"))]
#[path = "../shared/speaker_browser.rs"]
mod speaker_browser;
#[cfg(not(target_os = "espidf"))]
mod station;
#[cfg(all(test, not(target_os = "espidf")))]
mod test_support;
mod voice_core;
#[cfg(not(target_os = "espidf"))]
mod wake;
#[cfg(any(not(target_os = "espidf"), feature = "wake-tflite"))]
#[path = "../shared/wake_catalog.rs"]
mod wake_catalog;
#[cfg(feature = "wake-tflite")]
#[path = "wake/tflite.rs"]
mod wake_tflite;
#[cfg(not(target_os = "espidf"))]
mod wav;
#[cfg(any(
    target_os = "espidf",
    all(target_os = "linux", goodwin_model = "mini3")
))]
mod wifi;

fn main() -> goodwin_error::Result<()> {
    platform::run()
}
