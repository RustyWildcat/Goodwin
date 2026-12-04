use super::station::{ClockLayout, Hardware, LinuxModel, ring_indicators};

pub(super) const MODEL: LinuxModel = LinuxModel {
    microphone: "127.0.0.1:9850",
    playback_device: "speakers",
    ring_pixels: 3,
    indicators: ring_indicators,
    hardware: |leds| {
        let clock = if leds.join("plum:white:clockH0").exists() {
            ClockLayout {
                prefix: "plum:white:clock",
                first_digit: 0,
                letters: b"ABCDEFG",
                symbols: &["DEGREE", "DH", "DL", "DM", "H0", "H1", "H2", "H3"],
            }
        } else {
            // Older KUYASE images alias A0 and A1 to the same digit.
            // Their dashed names address all four digits independently.
            ClockLayout {
                prefix: "plum:white:clock-",
                first_digit: 1,
                letters: b"abcdefg",
                symbols: &["deg", "p3", "q3", "m1", "h1", "h2", "l1", "l2"],
            }
        };
        Hardware::sysfs_ring(leds, "plum", MODEL.ring_pixels, Some(clock))
    },
};
