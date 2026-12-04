use super::station::{ClockLayout, Hardware, LinuxModel};
use std::path::Path;

pub(super) const MODEL: LinuxModel = LinuxModel {
    microphone: "127.0.0.1:9850",
    playback_device: "speakers",
    ring_pixels: 6,
    indicators: || &["logo", "clock"],
    hardware,
};

fn hardware(leds: &Path) -> Option<Hardware> {
    if !leds.join("bergamot:red:logo0").exists() {
        return None;
    }
    Some(Hardware::framebuffer(
        Hardware::detect_framebuffer(leds, "fb0", "logo", MODEL.ring_pixels)?,
        None,
        leds,
        ClockLayout {
            prefix: "bergamot:white:clock",
            first_digit: 0,
            letters: b"ABCDEFG",
            symbols: &["DEGREE", "DH", "DL", "DM"],
        },
    ))
}
