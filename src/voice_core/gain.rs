use super::scale_sample;

#[derive(Clone, Copy)]
pub(crate) enum RecordingGain {
    Automatic(f32),
    Fixed(f32),
}

impl RecordingGain {
    pub(crate) fn new(fixed: Option<f32>, fallback: f32) -> Self {
        fixed.map_or(Self::Automatic(fallback), Self::Fixed)
    }

    pub(crate) fn input_gain(self) -> f32 {
        match self {
            Self::Automatic(gain) | Self::Fixed(gain) => gain,
        }
    }

    pub(crate) fn prepare(self, samples: &mut [i16]) {
        self.prepare_with_peak(samples, 0.0);
    }

    // For live input, carry the previous peak across frames so gain does not jump
    // during a pause between syllables. A complete recording starts with zero.
    pub(crate) fn prepare_with_peak(self, samples: &mut [i16], previous_peak: f32) -> f32 {
        let input_gain = self.input_gain();
        for sample in samples.iter_mut() {
            *sample = scale_sample(*sample, input_gain);
        }
        if let Self::Automatic(_) = self {
            let frame_peak = samples
                .iter()
                .map(|sample| sample.unsigned_abs())
                .max()
                .unwrap_or(0);
            let peak = if previous_peak > 0.0 {
                let seconds = samples.len() as f32 / super::CAPTURE_HZ as f32;
                (previous_peak * 0.5_f32.powf(seconds)).max(f32::from(frame_peak))
            } else {
                f32::from(frame_peak)
            };
            let gain = (16_384.0 / peak.max(1.0)).clamp(1.0, 16.0);
            if gain > 1.0 {
                for sample in samples {
                    *sample = scale_sample(*sample, gain);
                }
            }
            return peak;
        }
        0.0
    }
}
