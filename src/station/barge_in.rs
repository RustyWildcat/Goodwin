use std::{collections::VecDeque, sync::Mutex, time::Duration};

use tokio::time::Instant;

// Realtime output is mono S16_LE at 24 kHz. Keep the writer close to the
// speaker clock, even when the server delivers seconds of PCM in one event.
const RATE: u64 = 24_000;
const DEVICE_BUFFER: Duration = Duration::from_millis(100);
const WRITE_AHEAD: Duration = Duration::from_millis(160);
const REFERENCE_SAMPLES: usize = 1000; // half a second at 2 kHz

#[derive(Default)]
pub(crate) struct PlaybackMonitor(Mutex<Render>);

#[derive(Default)]
struct Render {
    end: Option<Instant>,
    written: u64,
    drained: u64,
    reference: VecDeque<f32>,
    partial_sum: i32,
    partial_count: usize,
}

impl PlaybackMonitor {
    #[cfg(test)]
    pub(crate) async fn drain(&self) {
        let end = self.0.lock().expect("render clock").end;
        if let Some(end) = end {
            tokio::time::sleep_until(end).await;
        }
    }
    pub(crate) async fn pace(&self) {
        let end = self.0.lock().expect("render clock").end;
        if let Some(end) = end {
            tokio::time::sleep_until(end - WRITE_AHEAD).await;
        }
    }

    pub(crate) fn written(&self, bytes: &[u8]) {
        let mut render = self.0.lock().expect("render clock");
        let now = Instant::now();
        let frames = bytes.len() as u64 / 2;
        let end = match render.end {
            Some(end) if end > now => end,
            _ => {
                render.drained = render.written;
                now + DEVICE_BUFFER
            }
        };
        render.end = Some(end + Duration::from_secs_f64(frames as f64 / RATE as f64));
        render.written += frames;
        for &sample in bytes.as_chunks::<2>().0 {
            render.partial_sum += i32::from(i16::from_le_bytes(sample));
            render.partial_count += 1;
            if render.partial_count == 12 {
                let value = render.partial_sum as f32 / 12.0;
                render.reference.push_back(value);
                render.partial_sum = 0;
                render.partial_count = 0;
            }
        }
        let excess = render.reference.len().saturating_sub(REFERENCE_SAMPLES);
        render.reference.drain(..excess);
    }

    pub(crate) fn played_samples(&self) -> u64 {
        let render = self.0.lock().expect("render clock");
        let left = render.end.map_or(Duration::ZERO, |end| {
            end.saturating_duration_since(Instant::now())
        });
        render
            .written
            .saturating_sub((left.as_secs_f64() * RATE as f64).ceil() as u64)
            .max(render.drained)
    }

    // Compare the VQE microphone frame with recent speaker PCM at a common
    // sample rate. Normalized correlation tolerates gain, polarity and delay.
    fn near_end_voice(&self, frame: &[i16], gain: f32) -> bool {
        let mut mic = [0.0; 40];
        debug_assert_eq!(frame.len(), mic.len() * 8);
        for (out, samples) in mic.iter_mut().zip(frame.as_chunks::<8>().0) {
            *out = samples.iter().map(|&s| f32::from(s)).sum::<f32>() / 8.0;
        }
        let mean = mic.iter().sum::<f32>() / mic.len() as f32;
        for sample in &mut mic {
            *sample -= mean;
        }
        let energy = mic.iter().map(|s| s * s).sum::<f32>();
        if energy * gain * gain < 180.0_f32.powi(2) * mic.len() as f32 {
            return false;
        }
        let mut render = self.0.lock().expect("render reference");
        if render.written == 0 {
            return false;
        }
        !render
            .reference
            .make_contiguous()
            .windows(mic.len())
            .any(|window| {
                let mean = window.iter().sum::<f32>() / window.len() as f32;
                let mut dot = 0.0;
                let mut reference_energy = 0.0;
                for (&a, &b) in mic.iter().zip(window) {
                    dot += a * (b - mean);
                    reference_energy += (b - mean) * (b - mean);
                }
                reference_energy > 1.0 && dot * dot > 0.72 * energy * reference_energy
            })
    }
}

#[derive(Default)]
pub(crate) struct InterruptionDetector {
    onset: Vec<i16>,
}

impl InterruptionDetector {
    pub(crate) fn listen(
        &mut self,
        monitor: &PlaybackMonitor,
        frame: &[i16],
        gain: f32,
    ) -> Option<Vec<i16>> {
        if !monitor.near_end_voice(frame, gain) {
            self.onset.clear();
            return None;
        }
        self.onset.extend_from_slice(frame);
        // Six consecutive 20 ms microphone frames, including the first syllable.
        (self.onset.len() >= 1920).then(|| std::mem::take(&mut self.onset))
    }
}
