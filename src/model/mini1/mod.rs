use super::station::LinuxModel;

#[cfg(goodwin_model = "mini1")]
pub(crate) const APLAY: &str = "/system/workdir/bin/aplay";
#[cfg(goodwin_model = "mini1")]
pub(crate) const APLAY_LIBRARIES: &str = "/system/vendor/quasar/libs:/system/workdir/lib";

pub(super) const MODEL: LinuxModel = LinuxModel {
    microphone: "127.0.0.1:9850",
    playback_device: "default",
    ring_pixels: 6,
    // The firmware drives the SN3236 directly. It exposes no LED class or framebuffer.
    indicators: || &[],
    hardware: |_| None,
};
