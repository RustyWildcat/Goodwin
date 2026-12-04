use crate::panel_core::Stage;
use std::time::{Duration, Instant};

pub(crate) const WAKE_FLASH: Duration = Duration::from_millis(300);
pub(crate) const ERROR_FLASH: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum VoiceLight {
    Idle,
    Wake,
    Stage(Stage),
    Error,
}

impl VoiceLight {
    pub(crate) fn resolve(
        stage: Option<Stage>,
        wake: Option<Instant>,
        failed: Option<Instant>,
        now: Instant,
    ) -> Self {
        if stage.is_none() && failed.is_some_and(|at| now.duration_since(at) < ERROR_FLASH) {
            return Self::Error;
        }
        if wake.is_some_and(|at| now.duration_since(at) < WAKE_FLASH)
            && matches!(stage, None | Some(Stage::AwaitingWake | Stage::Recording))
        {
            return Self::Wake;
        }
        stage.map_or(Self::Idle, Self::Stage)
    }

    pub(crate) fn rgb(self) -> [u8; 3] {
        match self {
            Self::Idle | Self::Stage(Stage::AwaitingWake) => [0, 0, 0],
            Self::Wake => [0, 28, 0],
            Self::Stage(Stage::AwaitingSpeech) => [0, 4, 4],
            Self::Stage(Stage::Recording) => [0, 20, 20],
            Self::Stage(Stage::Transcribing) => [0, 0, 28],
            Self::Stage(Stage::Thinking) => [28, 12, 0],
            Self::Stage(Stage::Synthesizing) => [18, 0, 24],
            Self::Stage(Stage::Playing) => [16, 16, 16],
            Self::Error => [28, 0, 0],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detected_wake_is_visible_during_capture_and_after_a_probe() {
        let at = Instant::now();
        for stage in [None, Some(Stage::Recording)] {
            assert_eq!(
                VoiceLight::resolve(stage, Some(at), None, at),
                VoiceLight::Wake
            );
            assert_eq!(
                VoiceLight::resolve(stage, Some(at), None, at + WAKE_FLASH),
                stage.map_or(VoiceLight::Idle, VoiceLight::Stage)
            );
        }
        assert_eq!(
            VoiceLight::Stage(Stage::AwaitingWake).rgb(),
            VoiceLight::Idle.rgb()
        );
    }

    #[test]
    fn failure_expires_and_a_new_request_takes_priority() {
        let at = Instant::now();
        assert_eq!(
            VoiceLight::resolve(None, Some(at), Some(at), at),
            VoiceLight::Error
        );
        assert_eq!(
            VoiceLight::resolve(None, None, Some(at), at + ERROR_FLASH),
            VoiceLight::Idle
        );
        assert_eq!(
            VoiceLight::resolve(Some(Stage::Thinking), None, Some(at), at),
            VoiceLight::Stage(Stage::Thinking)
        );
    }
}
