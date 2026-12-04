use super::station::{Hardware, LinuxModel, ring_indicators};

pub(super) const MODEL: LinuxModel = LinuxModel {
    microphone: "127.0.0.1:9850",
    playback_device: "speakers",
    ring_pixels: 3,
    indicators: ring_indicators,
    hardware: |leds| Hardware::sysfs_ring(leds, "plum", MODEL.ring_pixels, None),
};
