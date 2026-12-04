use super::station::{ClockLayout, Hardware, LinuxModel};
use std::{fs, path::Path};

pub(super) const MODEL: LinuxModel = LinuxModel {
    microphone: "127.0.0.1:9850",
    playback_device: "speakers",
    ring_pixels: 6,
    indicators: || &["logo", "clock"],
    hardware,
};

fn hardware(leds: &Path) -> Option<Hardware> {
    let graphics = Path::new("/sys/class/graphics/fb0");
    let matches = |name, expected| {
        fs::read_to_string(graphics.join(name)).is_ok_and(|value| value.trim() == expected)
    };
    if !leds.join("bergamot:red:logo0").exists()
        || !matches("name", "logo")
        || !matches("virtual_size", "6,1")
        || !matches("bits_per_pixel", "24")
        || !matches("stride", "18")
    {
        return None;
    }
    Some(Hardware::framebuffer(
        "/dev/fb0".into(),
        leds,
        ClockLayout {
            prefix: "bergamot:white:clock",
            first_digit: 0,
            letters: b"ABCDEFG",
            symbols: &["DEGREE", "DH", "DL", "DM"],
        },
    ))
}
