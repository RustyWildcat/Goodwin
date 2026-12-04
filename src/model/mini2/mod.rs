use super::station::{ClockLayout, Hardware, LinuxModel, ring_indicators};

pub(super) const MODEL: LinuxModel = LinuxModel {
    microphone: "127.0.0.1:9850",
    playback_device: "default",
    ring_pixels: 6,
    indicators: ring_indicators,
    hardware: |leds| {
        Hardware::sysfs_ring(
            leds,
            "mini2",
            MODEL.ring_pixels,
            Some(ClockLayout {
                prefix: "mini2:white:clock",
                first_digit: 1,
                letters: b"ABCDEFG",
                symbols: &["DEGREE", "PLUS1", "PLUS2", "MINUS"],
            }),
        )
    },
};
