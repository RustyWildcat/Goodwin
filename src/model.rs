#[cfg(goodwin_model = "esp32s3-generic")]
mod esp32s3_generic;
#[cfg(not(target_os = "espidf"))]
mod mini3;
#[cfg(not(target_os = "espidf"))]
mod native;
#[cfg(any(test, goodwin_model = "esp32s3-generic"))]
pub(crate) mod voice_light;

#[cfg(goodwin_model = "esp32s3-generic")]
pub(crate) use esp32s3_generic::*;
#[cfg(not(target_os = "espidf"))]
pub(crate) use mini3::Indicators;
#[cfg(not(target_os = "espidf"))]
pub(crate) use native::*;

#[derive(serde::Serialize)]
pub(crate) struct Capabilities<R: 'static> {
    pub role: &'static str,
    pub home_server_pairing: bool,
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
}
