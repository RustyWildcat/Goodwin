use super::{Capabilities, LINUX_MODEL as MODEL};
use crate::{platform::linux::audio::yio::Capture, wake, wake_catalog::Runtime};
use std::path::Path;

mod indicators;
pub(crate) use indicators::Indicators;
pub(super) use indicators::{ClockLayout, Hardware, ring_indicators};

pub(super) struct LinuxModel {
    pub microphone: &'static str,
    pub playback_device: &'static str,
    pub ring_pixels: usize,
    pub indicators: fn() -> &'static [&'static str],
    pub hardware: fn(&Path) -> Option<Hardware>,
}

pub(crate) const PLAYBACK_DEVICE: &str = MODEL.playback_device;

pub(crate) fn microphone() -> goodwin_error::Result<Capture> {
    Capture::from_env(MODEL.microphone)
}

pub(crate) fn capabilities() -> Capabilities<Runtime> {
    Capabilities {
        role: "speaker",
        version: env!("CARGO_PKG_VERSION"),
        home_server_pairing: true,
        wifi_settings: cfg!(all(target_os = "linux", goodwin_model = "mini3")),
        platform: "linux",
        device: env!("GOODWIN_MODEL"),
        activation: &["wake_word", "manual"],
        indicators: (MODEL.indicators)(),
        wake_runtimes: wake::runtimes(),
        speech_streaming: true,
        panel_updates: "events",
        provider_configuration: "plugins",
        plugin_packages: true,
        plugin_registry: true,
        wake_catalog: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_reports_the_compiled_hardware_and_wake_backends() {
        let profile = capabilities();
        #[cfg(goodwin_model = "native")]
        {
            assert_eq!(profile.device, "native");
            assert!(profile.indicators.is_empty());
        }
        #[cfg(goodwin_model = "mini3")]
        {
            assert_eq!(profile.device, "mini3");
            assert_eq!(profile.indicators, ["logo", "clock"]);
        }
        assert_eq!(
            profile.wake_runtimes,
            Runtime::available(cfg!(feature = "wake-onnx"), cfg!(feature = "wake-tflite"))
        );
    }
}
