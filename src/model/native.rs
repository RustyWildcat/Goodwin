use super::station::LinuxModel;

pub(super) const MODEL: LinuxModel = LinuxModel {
    microphone: "127.0.0.1:9850",
    playback_device: "default",
    indicators: || &[],
    hardware: |_| None,
};
