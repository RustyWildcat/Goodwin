#[cfg(goodwin_model = "esp32s3-generic")]
mod esp32s3_generic;
#[cfg(not(target_os = "espidf"))]
mod lite;
#[cfg(not(target_os = "espidf"))]
mod lite2;
#[cfg(not(target_os = "espidf"))]
mod lite2nc;
#[cfg(not(target_os = "espidf"))]
mod mini1;
#[cfg(not(target_os = "espidf"))]
mod mini2;
#[cfg(not(target_os = "espidf"))]
mod mini2nc;
#[cfg(not(target_os = "espidf"))]
mod mini3;
#[cfg(not(target_os = "espidf"))]
mod mini3pro;
#[cfg(not(target_os = "espidf"))]
mod native;
#[cfg(not(target_os = "espidf"))]
mod station;
#[cfg(any(test, goodwin_model = "esp32s3-generic"))]
pub(crate) mod voice_light;

#[cfg(goodwin_model = "esp32s3-generic")]
pub(crate) use esp32s3_generic::*;
#[cfg(not(target_os = "espidf"))]
pub(crate) use station::{Indicators, PLAYBACK_DEVICE, capabilities, microphone};

#[cfg(goodwin_model = "mini1")]
pub(crate) use mini1::{APLAY, APLAY_LIBRARIES};

#[cfg(not(target_os = "espidf"))]
const LINUX_MODEL: station::LinuxModel = if cfg!(goodwin_model = "lite") {
    lite::MODEL
} else if cfg!(goodwin_model = "lite2") {
    lite2::MODEL
} else if cfg!(goodwin_model = "lite2nc") {
    lite2nc::MODEL
} else if cfg!(goodwin_model = "mini1") {
    mini1::MODEL
} else if cfg!(goodwin_model = "mini2") {
    mini2::MODEL
} else if cfg!(goodwin_model = "mini2nc") {
    mini2nc::MODEL
} else if cfg!(goodwin_model = "mini3") {
    mini3::MODEL
} else if cfg!(goodwin_model = "mini3pro") {
    mini3pro::MODEL
} else {
    native::MODEL
};

#[derive(serde::Serialize)]
pub(crate) struct Capabilities<R: 'static> {
    pub role: &'static str,
    pub version: &'static str,
    pub home_server_pairing: bool,
    pub wifi_settings: bool,
    pub platform: &'static str,
    pub device: &'static str,
    pub activation: &'static [&'static str],
    pub indicators: &'static [&'static str],
    pub wake_runtimes: &'static [R],
    pub wake_catalog: bool,
    pub speech_streaming: bool,
    pub panel_updates: &'static str,
    pub provider_configuration: &'static str,
    pub plugin_packages: bool,
    pub plugin_registry: bool,
}
