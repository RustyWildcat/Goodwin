use std::{sync::Arc, time::Duration};

use goodwin_error::{Context, Result, ensure};
use tokio::{
    io::{AsyncWrite, AsyncWriteExt},
    sync::watch,
    time::timeout,
};

use crate::{
    app::Failure,
    providers::{Provider, SpeechStream},
    wav::PcmAudio,
};

use super::barge_in::PlaybackMonitor;
use crate::{model::Indicators, platform::linux::audio::Aplay};

#[derive(Clone)]
pub struct Player {
    output: Aplay,
    queue: Arc<tokio::sync::Mutex<()>>,
    volume: watch::Receiver<u8>,
    #[cfg(test)]
    sink: Option<TestSink>,
}

#[cfg(test)]
pub(super) type TestSink = Arc<std::sync::Mutex<Vec<Vec<u8>>>>;

pub(crate) trait PcmStream {
    fn next_pcm(&mut self) -> impl std::future::Future<Output = Result<Option<PcmAudio>>> + Send;
}

impl PcmStream for SpeechStream {
    async fn next_pcm(&mut self) -> Result<Option<PcmAudio>> {
        self.next().await
    }
}

impl Player {
    pub fn new() -> Self {
        Self {
            output: Aplay::from_env(),
            queue: Arc::default(),
            volume: watch::channel(crate::config::default_speaker_volume()).1,
            #[cfg(test)]
            sink: None,
        }
    }

    pub(crate) fn with_volume(mut self, volume: watch::Receiver<u8>) -> Self {
        self.volume = volume;
        self
    }

    #[cfg(test)]
    pub(crate) fn recording_to(sink: TestSink) -> Self {
        Self {
            sink: Some(sink),
            ..Self::new()
        }
    }

    pub async fn play(&self, wave: &[u8]) -> Result<()> {
        self.play_wave(wave, None).await
    }

    pub(crate) async fn play_speech(&self, wave: &[u8], indicators: &Indicators) -> Result<()> {
        self.play_wave(wave, Some(indicators)).await
    }

    async fn play_wave(&self, wave: &[u8], speech: Option<&Indicators>) -> Result<()> {
        let _turn = self.queue.lock().await;
        self.play_reserved(wave, speech).await
    }

    pub(crate) fn reserve_alarm(&self) -> Option<ReservedAlarm<'_>> {
        Some(ReservedAlarm {
            player: self,
            _turn: self.queue.try_lock().ok()?,
        })
    }

    async fn play_reserved(&self, wave: &[u8], speech: Option<&Indicators>) -> Result<()> {
        #[cfg(test)]
        if let Some(sink) = &self.sink {
            let mut output = Vec::with_capacity(wave.len());
            self.write_wave(&mut output, wave).await?;
            sink.lock().unwrap().push(output);
            return Ok(());
        }
        let speech = speech
            .and_then(|indicators| indicators.envelope(wave).map(|levels| (indicators, levels)));
        let mut child = self.output.command().spawn().context("Start aplay")?;
        timeout(Duration::from_secs(180), async {
            let mut input = child.stdin.take().context("Open playback input")?;
            if let Some((indicators, levels)) = speech {
                indicators.speak(levels);
            }
            self.write_wave(&mut input, wave).await?;
            drop(input);
            let status = child.wait().await.context("Wait for aplay")?;
            ensure!(status.success(), "aplay failed: {status}");
            Ok(())
        })
        .await
        .context("Playback timed out")?
    }

    async fn write_wave(&self, output: &mut (impl AsyncWrite + Unpin), wave: &[u8]) -> Result<()> {
        let data = crate::wav::pcm16_layout(wave)
            .context("Expected a PCM16 WAV file")?
            .data;
        output.write_all(&wave[..data.start]).await?;
        self.write_pcm(output, &wave[data.clone()], None).await?;
        output.write_all(&wave[data.end..]).await?;
        Ok(())
    }

    pub(crate) async fn play_stream(
        &self,
        first: PcmAudio,
        stream: &mut impl PcmStream,
        indicators: &Indicators,
        monitor: Option<&PlaybackMonitor>,
    ) -> Result<(), Failure> {
        let _turn = self.queue.lock().await;
        #[cfg(test)]
        if let Some(sink) = &self.sink {
            let mut next = Some(first);
            while let Some(audio) = next {
                let mut output = Vec::with_capacity(audio.data.len());
                self.write_pcm(&mut output, &audio.data, monitor)
                    .await
                    .map_err(playback_failure)?;
                sink.lock().unwrap().push(output);
                next = stream.next_pcm().await.map_err(Provider::failure)?;
            }
            if let Some(monitor) = monitor {
                monitor.drain().await;
            }
            return Ok(());
        }
        let mut child = self
            .output
            .command()
            .args(["-t", "raw", "-f", "S16_LE", "-r"])
            .arg(first.sample_rate.to_string())
            .arg("-c")
            .arg(first.channels.to_string())
            .args(["--buffer-time=100000", "--period-time=20000"])
            .spawn()
            .context("Start aplay")
            .map_err(playback_failure)?;
        timeout(Duration::from_secs(180), async {
            let mut input = child
                .stdin
                .take()
                .context("Open playback input")
                .map_err(playback_failure)?;
            let mut envelope = indicators.begin_stream(&first);
            let streamed = async {
                self.write_pcm(&mut input, &first.data, monitor)
                    .await
                    .map_err(playback_failure)?;
                while let Some(audio) = stream.next_pcm().await.map_err(Provider::failure)? {
                    if let Some(envelope) = &mut envelope {
                        indicators.append_levels(envelope.push(&audio.data));
                    }
                    self.write_pcm(&mut input, &audio.data, monitor)
                        .await
                        .map_err(playback_failure)?;
                }
                Ok(())
            }
            .await;
            if let Some(level) = envelope.and_then(|mut envelope| envelope.finish()) {
                indicators.append_levels(vec![level]);
            }
            drop(input);
            let status = child.wait().await;
            streamed?;
            let status = status.context("Wait for aplay").map_err(playback_failure)?;
            if !status.success() {
                return Err(playback_failure(goodwin_error::report!(
                    "aplay failed: {status}"
                )));
            }
            Ok(())
        })
        .await
        .context("Playback timed out")
        .map_err(playback_failure)?
    }

    async fn write_pcm(
        &self,
        output: &mut (impl AsyncWrite + Unpin),
        data: &[u8],
        monitor: Option<&PlaybackMonitor>,
    ) -> Result<()> {
        let mut scaled = [0; 4096];
        let chunk_size = if monitor.is_some() { 960 } else { scaled.len() };
        for chunk in data.chunks(chunk_size) {
            if let Some(monitor) = monitor {
                monitor.pace().await;
            }
            let percent = *self.volume.borrow();
            let rendered = if percent == 100 {
                chunk
            } else {
                let rendered = &mut scaled[..chunk.len()];
                for (src, dst) in chunk
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .zip(rendered.as_chunks_mut::<2>().0)
                {
                    *dst = crate::voice_core::speaker_sample(i16::from_le_bytes(*src), percent)
                        .to_le_bytes();
                }
                rendered
            };
            output
                .write_all(rendered)
                .await
                .context("Write speaker PCM")?;
            if let Some(monitor) = monitor {
                monitor.written(rendered);
            }
        }
        Ok(())
    }
}

pub(crate) struct ReservedAlarm<'a> {
    player: &'a Player,
    _turn: tokio::sync::MutexGuard<'a, ()>,
}

impl ReservedAlarm<'_> {
    pub(crate) async fn play(self) -> Result<()> {
        self.player.play_reserved(&timer_signal(), None).await
    }
}

pub(crate) fn playback_failure(error: goodwin_error::Error) -> Failure {
    log::warn!("Speech playback: {error:#}");
    Failure::Playback
}

pub(crate) fn timer_signal() -> Vec<u8> {
    use crate::wav::PcmAudio;
    let sample_rate = 16_000;
    let data = crate::voice_core::timer_signal_pcm(sample_rate);
    let mut wave = Vec::new();
    PcmAudio {
        data,
        sample_rate,
        channels: 1,
    }
    .write_wav(&mut wave)
    .expect("valid timer signal");
    wave
}
