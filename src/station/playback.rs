use std::{sync::Arc, time::Duration};

use goodwin_error::{Context, Result, ensure};
use tokio::{io::AsyncWriteExt, time::timeout};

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
            #[cfg(test)]
            sink: None,
        }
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
            sink.lock().unwrap().push(wave.to_vec());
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
            input.write_all(wave).await?;
            drop(input);
            let status = child.wait().await.context("Wait for aplay")?;
            ensure!(status.success(), "aplay failed: {status}");
            Ok(())
        })
        .await
        .context("Playback timed out")?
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
            write_pcm(&mut tokio::io::sink(), &first.data, monitor).await?;
            sink.lock().unwrap().push(first.data);
            while let Some(audio) = stream.next_pcm().await.map_err(Provider::failure)? {
                write_pcm(&mut tokio::io::sink(), &audio.data, monitor).await?;
                sink.lock().unwrap().push(audio.data);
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
                write_pcm(&mut input, &first.data, monitor).await?;
                while let Some(audio) = stream.next_pcm().await.map_err(Provider::failure)? {
                    if let Some(envelope) = &mut envelope {
                        indicators.append_levels(envelope.push(&audio.data));
                    }
                    write_pcm(&mut input, &audio.data, monitor).await?;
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

async fn write_pcm(
    output: &mut (impl tokio::io::AsyncWrite + Unpin),
    data: &[u8],
    monitor: Option<&PlaybackMonitor>,
) -> Result<(), Failure> {
    if let Some(monitor) = monitor {
        for chunk in data.chunks(960) {
            monitor.pace().await;
            output
                .write_all(chunk)
                .await
                .context("Write speech PCM")
                .map_err(playback_failure)?;
            monitor.written(chunk);
        }
    } else {
        output
            .write_all(data)
            .await
            .context("Write speech PCM")
            .map_err(playback_failure)?;
    }
    Ok(())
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
