use std::{sync::Arc, time::Duration};

use goodwin_error::{Context, Result};
use goodwin_plugin::audio::Layer;
#[cfg(test)]
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::{sync::watch, time::timeout};

use crate::{
    app::Failure,
    providers::{Provider, SpeechStream},
    wav::PcmAudio,
};

use super::barge_in::PlaybackMonitor;
use crate::{model::Indicators, platform::linux::audio::Aplay};

mod mixer;
pub(crate) use mixer::LayerWriter;
use mixer::{Mixer, Slot};

#[derive(Clone)]
pub struct Player {
    output: Aplay,
    mixer: Arc<Mixer>,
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
            mixer: Arc::default(),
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
        self.play_wave(wave, Layer::Notification, None).await
    }

    pub(crate) async fn play_speech(&self, wave: &[u8], indicators: &Indicators) -> Result<()> {
        self.play_wave(wave, Layer::Provider, Some(indicators))
            .await
    }

    async fn play_wave(
        &self,
        wave: &[u8],
        layer: Layer,
        speech: Option<&Indicators>,
    ) -> Result<()> {
        let slot = self.mixer.reserve(layer).await;
        self.play_reserved(wave, slot, speech).await
    }

    pub(crate) fn reserve_alarm(&self) -> Option<ReservedAlarm<'_>> {
        Some(ReservedAlarm {
            player: self,
            slot: self.mixer.try_reserve(Layer::Notification)?,
        })
    }

    fn open_layer(&self, slot: Slot, rate: u32, channels: u16) -> Result<LayerWriter> {
        self.mixer.open(
            slot,
            (rate, channels),
            self.output.clone(),
            self.volume.clone(),
        )
    }

    #[cfg(all(feature = "wasm-plugins", target_os = "linux"))]
    pub(crate) fn try_open_layer(
        &self,
        layer: Layer,
        rate: u32,
        channels: u16,
    ) -> Result<Option<LayerWriter>> {
        self.mixer
            .try_reserve(layer)
            .map(|slot| self.open_layer(slot, rate, channels))
            .transpose()
    }

    async fn play_reserved(
        &self,
        wave: &[u8],
        slot: Slot,
        speech: Option<&Indicators>,
    ) -> Result<()> {
        #[cfg(test)]
        if let Some(sink) = &self.sink {
            let mut output = Vec::with_capacity(wave.len());
            self.write_wave(&mut output, wave).await?;
            sink.lock().unwrap().push(output);
            return Ok(());
        }
        let layout = crate::wav::pcm16_layout(wave).context("Expected a PCM16 WAV file")?;
        let mut writer = self.open_layer(slot, layout.sample_rate, layout.channels)?;
        timeout(Duration::from_secs(180), async {
            if let Some(indicators) = speech
                && let Some(levels) = indicators.envelope(wave)
            {
                indicators.speak(levels);
            }
            writer.write(&wave[layout.data]).await?;
            writer.finish().await
        })
        .await
        .context("Playback timed out")?
    }

    #[cfg(test)]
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
        let slot = self.mixer.reserve(Layer::Provider).await;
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
        let format = (first.sample_rate, first.channels);
        let mut writer = self
            .open_layer(slot, format.0, format.1)
            .map_err(playback_failure)?;
        timeout(Duration::from_secs(180), async {
            let mut envelope = indicators.begin_stream(&first);
            self.write_to_layer(&mut writer, &first.data, monitor)
                .await
                .map_err(playback_failure)?;
            while let Some(audio) = stream.next_pcm().await.map_err(Provider::failure)? {
                if (audio.sample_rate, audio.channels) != format {
                    return Err(playback_failure(goodwin_error::report!(
                        "Provider PCM format changed midstream"
                    )));
                }
                if let Some(envelope) = &mut envelope {
                    indicators.append_levels(envelope.push(&audio.data));
                }
                self.write_to_layer(&mut writer, &audio.data, monitor)
                    .await
                    .map_err(playback_failure)?;
            }
            if let Some(level) = envelope.and_then(|mut envelope| envelope.finish()) {
                indicators.append_levels(vec![level]);
            }
            writer.finish().await.map_err(playback_failure)
        })
        .await
        .context("Playback timed out")
        .map_err(playback_failure)?
    }

    async fn write_to_layer(
        &self,
        writer: &mut LayerWriter,
        data: &[u8],
        monitor: Option<&PlaybackMonitor>,
    ) -> Result<()> {
        let Some(monitor) = monitor else {
            return writer.write(data).await;
        };
        let mut scaled = [0; 960];
        for chunk in data.chunks(scaled.len()) {
            monitor.pace().await;
            writer.write(chunk).await?;
            monitor.written(scale(chunk, &mut scaled, *self.volume.borrow()));
        }
        Ok(())
    }

    #[cfg(test)]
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
            let rendered = scale(chunk, &mut scaled, *self.volume.borrow());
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

fn scale<'a>(chunk: &'a [u8], scaled: &'a mut [u8], percent: u8) -> &'a [u8] {
    if percent == 100 {
        return chunk;
    }
    let rendered = &mut scaled[..chunk.len()];
    for (src, dst) in chunk
        .as_chunks::<2>()
        .0
        .iter()
        .zip(rendered.as_chunks_mut::<2>().0)
    {
        *dst = crate::voice_core::speaker_sample(i16::from_le_bytes(*src), percent).to_le_bytes();
    }
    rendered
}

pub(crate) struct ReservedAlarm<'a> {
    player: &'a Player,
    slot: Slot,
}

impl ReservedAlarm<'_> {
    pub(crate) async fn play(self) -> Result<()> {
        self.player
            .play_reserved(&timer_signal(), self.slot, None)
            .await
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
