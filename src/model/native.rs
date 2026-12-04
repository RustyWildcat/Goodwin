use crate::{platform::linux::audio::yio::Capture, wake, wake_catalog::Runtime};

use super::Capabilities;

pub(crate) const PLAYBACK_DEVICE: &str = if cfg!(goodwin_model = "mini3") {
    "speakers"
} else {
    "default"
};

pub(crate) fn microphone() -> goodwin_error::Result<Capture> {
    Capture::from_env("127.0.0.1:9850")
}

pub(crate) fn capabilities() -> Capabilities<Runtime> {
    Capabilities {
        role: "speaker",
        home_server_pairing: true,
        platform: "linux",
        device: env!("GOODWIN_MODEL"),
        activation: &["wake_word", "manual"],
        indicators: if cfg!(goodwin_model = "mini3") {
            &["logo", "clock"]
        } else {
            &[]
        },
        wake_runtimes: wake::runtimes(),
        speech_streaming: true,
        panel_updates: "events",
        provider_configuration: "plugins",
        plugin_packages: true,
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
