use super::station::{ClockLayout, Hardware, LinuxModel, ring_indicators};
use std::path::Path;

pub(super) const MODEL: LinuxModel = LinuxModel {
    microphone: "127.0.0.1:9850",
    playback_device: "speakers",
    ring_pixels: 16,
    indicators: ring_indicators,
    hardware,
};

fn hardware(leds: &Path) -> Option<Hardware> {
    if !leds.join("pickle:red:ring0").exists() || !leds.join("pickle:red:logo0").exists() {
        return None;
    }
    let ring = Hardware::detect_framebuffer(leds, "fb0", "ring", MODEL.ring_pixels)?;
    let logo = Hardware::detect_framebuffer(leds, "fb1", "logo", 6)?;
    // Older KUYASE images give adjacent digits overlapping uppercase aliases.
    let clock = if leds.join("pickle:white:clock-a4").exists() {
        ClockLayout {
            prefix: "pickle:white:clock-",
            first_digit: 1,
            letters: b"abcdefg",
            symbols: &["deg", "p3", "q3", "m1"],
        }
    } else {
        ClockLayout {
            prefix: "pickle:white:clock",
            first_digit: 0,
            letters: b"ABCDEFG",
            symbols: &["DEGREE", "DH", "DL", "DM"],
        }
    };
    Some(Hardware::framebuffer(ring, Some(logo), leds, clock))
}
