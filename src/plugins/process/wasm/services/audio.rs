use std::{
    future::Future,
    io::{self, Read, Seek, SeekFrom},
    time::{Duration, Instant},
};

use axum::body::Bytes;
use goodwin_error::{Context, Result, bail, ensure};
use goodwin_plugin::{
    audio::Layer,
    services::{AudioRequest, AudioStatus},
};
use reqwest::{Client, Response, Url, header};
use symphonia::core::{
    audio::sample::Sample,
    codecs::audio::AudioDecoder,
    formats::{TrackType, probe::Hint},
    io::{MediaSource, MediaSourceStream},
};
use tokio::{runtime::Handle, sync::watch};

use super::{HttpResponseBody, wait_for_http};
use crate::station::{LayerWriter, Player};

const MAX_PCM_BYTES: usize = 32 * 1024;
const MAX_MEDIA_BYTES: usize = 256 * 1024 * 1024;
const MEDIA_TIMEOUT: Duration = Duration::from_secs(8);

pub(super) struct Layers {
    player: Player,
    domain: Option<String>,
    layers: [Option<Source>; 3],
}

enum Source {
    Pcm(Box<LayerWriter>),
    Webm(Playback),
}

impl Layers {
    pub(super) fn new(player: Player, domain: Option<String>) -> Self {
        Self {
            player,
            domain,
            layers: [None, None, None],
        }
    }

    pub(super) fn execute(
        &mut self,
        request: AudioRequest,
        input: &[u8],
        client: Option<Client>,
        runtime: &Handle,
        deadline: Instant,
        shutdown: Option<watch::Receiver<bool>>,
    ) -> Result<AudioStatus> {
        use AudioRequest::*;
        let layer = match &request {
            Open { layer, .. }
            | Write { layer }
            | Finish { layer }
            | PlayWebm { layer, .. }
            | Pause { layer, .. }
            | Stop { layer }
            | Status { layer } => *layer,
        };
        let slot = &mut self.layers[match layer {
            Layer::Music => 0,
            Layer::Provider => 1,
            Layer::Notification => 2,
        }];
        if !matches!(request, Write { .. }) {
            ensure!(input.is_empty(), "Unexpected audio input");
        }
        Ok(match request {
            Open {
                sample_rate,
                channels,
                ..
            } => {
                if active(slot) {
                    return Ok(AudioStatus::Busy);
                }
                let Some(writer) = self.player.try_open_layer(layer, sample_rate, channels)? else {
                    return Ok(AudioStatus::Busy);
                };
                *slot = Some(Source::Pcm(Box::new(writer)));
                AudioStatus::Starting
            }
            Write { .. } => {
                ensure!(
                    (1..=MAX_PCM_BYTES).contains(&input.len()),
                    "Invalid PCM chunk size"
                );
                ensure!(
                    matches!(slot, Some(Source::Pcm(_))),
                    "Open a PCM layer first"
                );
                let Some(Source::Pcm(mut writer)) = slot.take() else {
                    unreachable!()
                };
                runtime.block_on(wait_for_http(writer.write(input), deadline, shutdown))??;
                *slot = Some(Source::Pcm(writer));
                AudioStatus::Playing
            }
            Finish { .. } => {
                ensure!(
                    matches!(slot, Some(Source::Pcm(_))),
                    "Open a PCM layer first"
                );
                let Some(Source::Pcm(writer)) = slot.take() else {
                    unreachable!()
                };
                runtime.block_on(wait_for_http(writer.finish(), deadline, shutdown))??;
                AudioStatus::Finished
            }
            PlayWebm {
                url, user_agent, ..
            } => {
                if active(slot) {
                    return Ok(AudioStatus::Busy);
                }
                let domain = self
                    .domain
                    .as_ref()
                    .context("Plugin does not declare a media domain")?;
                let url =
                    media_url(&url, domain).context("Media URL is outside the declared domain")?;
                ensure!(
                    user_agent.len() <= 512 && !user_agent.is_empty(),
                    "Invalid media user agent"
                );
                let agent = header::HeaderValue::from_str(&user_agent)?;
                let Some(writer) = self.player.try_open_layer(layer, 48_000, 2)? else {
                    return Ok(AudioStatus::Busy);
                };
                let client = client.context("Media HTTP client is unavailable")?;
                *slot = Some(Source::Webm(Playback::start(
                    Media {
                        client,
                        url,
                        domain: domain.clone(),
                        agent,
                    },
                    writer,
                    runtime,
                )));
                AudioStatus::Starting
            }
            Pause { paused, .. } => match slot {
                Some(Source::Webm(playback)) => playback.pause(paused),
                Some(Source::Pcm(_)) => bail!("Pause requires a managed media stream"),
                None => AudioStatus::Idle,
            },
            Stop { .. } => {
                *slot = None;
                AudioStatus::Idle
            }
            Status { .. } => state(slot),
        })
    }
}

fn state(slot: &Option<Source>) -> AudioStatus {
    match slot {
        None => AudioStatus::Idle,
        Some(Source::Pcm(_)) => AudioStatus::Playing,
        Some(Source::Webm(playback)) => playback.status(),
    }
}

fn active(slot: &Option<Source>) -> bool {
    matches!(
        state(slot),
        AudioStatus::Starting | AudioStatus::Playing | AudioStatus::Paused
    )
}

fn media_url(url: &str, domain: &str) -> Option<Url> {
    if url.len() > 4096 {
        return None;
    }
    let url = Url::parse(url).ok()?;
    let host = url.domain()?;
    (url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && (host == domain
            || host
                .strip_suffix(domain)
                .is_some_and(|prefix| prefix.ends_with('.'))))
    .then_some(url)
}

struct Playback {
    paused: watch::Sender<bool>,
    state: watch::Receiver<AudioStatus>,
}

impl Playback {
    fn start(media: Media, writer: LayerWriter, runtime: &Handle) -> Self {
        let (paused, pause) = watch::channel(false);
        let (send, state) = watch::channel(AudioStatus::Starting);
        let worker = runtime.clone();
        runtime.spawn_blocking(move || {
            let result = media.play(writer, pause, &send, worker);
            let status = match result {
                Ok(()) => AudioStatus::Finished,
                Err(error) => {
                    if send.receiver_count() > 0 {
                        log::warn!("WASM media playback failed: {error:#}");
                    }
                    AudioStatus::Failed
                }
            };
            send.send_replace(status);
        });
        Self { paused, state }
    }

    fn status(&self) -> AudioStatus {
        let status = *self.state.borrow();
        if *self.paused.borrow() && matches!(status, AudioStatus::Starting | AudioStatus::Playing) {
            AudioStatus::Paused
        } else {
            status
        }
    }

    fn pause(&self, paused: bool) -> AudioStatus {
        self.paused.send_replace(paused);
        self.status()
    }
}

struct Media {
    client: Client,
    url: Url,
    domain: String,
    agent: header::HeaderValue,
}

impl Media {
    async fn response(self) -> Result<Response> {
        let mut url = self.url;
        for _ in 0..=4 {
            let response = self
                .client
                .get(url.clone())
                .header(header::USER_AGENT, self.agent.clone())
                .send()
                .await
                .map_err(reqwest::Error::without_url)?;
            if response.status().is_redirection() {
                url = response
                    .headers()
                    .get(header::LOCATION)
                    .and_then(|location| location.to_str().ok())
                    .and_then(|location| url.join(location).ok())
                    .and_then(|next| media_url(next.as_str(), &self.domain))
                    .context("Media redirect left the declared domain")?;
                continue;
            }
            ensure!(
                response.status() == reqwest::StatusCode::OK,
                "Media HTTP status {}",
                response.status()
            );
            ensure!(
                response
                    .content_length()
                    .is_none_or(|length| length <= MAX_MEDIA_BYTES as u64),
                "Media exceeds its size limit"
            );
            return Ok(response);
        }
        bail!("Too many media redirects")
    }

    fn play(
        self,
        mut writer: LayerWriter,
        mut pause: watch::Receiver<bool>,
        state: &watch::Sender<AudioStatus>,
        runtime: Handle,
    ) -> Result<()> {
        let response = runtime.block_on(until_stopped(&mut pause, async {
            tokio::time::timeout(MEDIA_TIMEOUT, self.response())
                .await
                .context("Open media timed out")?
        }))?;
        let reader = HttpMedia {
            response: HttpResponseBody {
                response,
                unread: Bytes::new(),
            },
            remaining: MAX_MEDIA_BYTES,
            pause: pause.clone(),
            runtime: runtime.clone(),
        };
        let source = MediaSourceStream::new(Box::new(reader), Default::default());
        decode(source, |pcm| {
            runtime.block_on(async {
                pause
                    .wait_for(|paused| !paused)
                    .await
                    .context("Media stopped")?;
                until_stopped(&mut pause, writer.write(pcm)).await
            })?;
            if *state.borrow() == AudioStatus::Starting {
                state.send_replace(AudioStatus::Playing);
            }
            Ok(())
        })?;
        runtime.block_on(until_stopped(&mut pause, writer.finish()))
    }
}

async fn until_stopped<T>(
    pause: &mut watch::Receiver<bool>,
    operation: impl Future<Output = Result<T>>,
) -> Result<T> {
    tokio::select! {
        biased;
        _ = async { while pause.changed().await.is_ok() {} } => bail!("Media stopped"),
        result = operation => result,
    }
}

struct HttpMedia {
    response: HttpResponseBody,
    remaining: usize,
    pause: watch::Receiver<bool>,
    runtime: Handle,
}

impl Read for HttpMedia {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        if self.remaining == 0 {
            return Err(io::Error::other("Media exceeds its size limit"));
        }
        let len = data.len().min(self.remaining).min(64 * 1024);
        let bytes = self
            .runtime
            .block_on(until_stopped(&mut self.pause, async {
                tokio::time::timeout(MEDIA_TIMEOUT, self.response.read(len))
                    .await
                    .context("Media read timed out")?
            }))
            .map_err(|error| io::Error::other(error.into_boxed()))?;
        data[..bytes.len()].copy_from_slice(&bytes);
        self.remaining -= bytes.len();
        Ok(bytes.len())
    }
}

impl Seek for HttpMedia {
    fn seek(&mut self, _pos: SeekFrom) -> io::Result<u64> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Media is streamed",
        ))
    }
}

impl MediaSource for HttpMedia {
    fn is_seekable(&self) -> bool {
        false
    }
    fn byte_len(&self) -> Option<u64> {
        self.response.response.content_length()
    }
}

fn decode(source: MediaSourceStream, mut write: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let mut format = symphonia::default::get_probe().probe(
        Hint::new().with_extension("webm"),
        source,
        Default::default(),
        Default::default(),
    )?;
    let track = format
        .default_track(TrackType::Audio)
        .context("WebM has no audio track")?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|codec| codec.audio())
        .context("WebM has no audio parameters")?;
    let mut decoder = symphonia_opus::OpusDecoder::try_new(params, &Default::default())?;
    let track_id = track.id;
    let mut samples = Vec::new();
    let mut pcm = Vec::new();
    let mut received_audio = false;
    while let Some(packet) = format.next_packet()? {
        if packet.track_id != track_id {
            continue;
        }
        let buffer = decoder.decode(&packet)?;
        let channels = buffer.spec().channels().count();
        ensure!(
            buffer.spec().rate() == 48_000 && matches!(channels, 1 | 2),
            "Unsupported media PCM format"
        );
        samples.resize(buffer.samples_interleaved(), i16::MID);
        buffer.copy_to_slice_interleaved(&mut samples);
        pcm.clear();
        for frame in samples.chunks_exact(channels) {
            pcm.extend_from_slice(&frame[0].to_le_bytes());
            pcm.extend_from_slice(&frame.get(1).unwrap_or(&frame[0]).to_le_bytes());
        }
        if !pcm.is_empty() {
            write(&pcm)?;
            received_audio = true;
        }
    }
    ensure!(received_audio, "WebM playback contained no audio");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webm_opus_decodes_to_stereo_pcm() {
        let fixture = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/mixer-opus.webm"
        ));
        let input = MediaSourceStream::new(Box::new(io::Cursor::new(fixture)), Default::default());
        let mut samples = 0;
        let mut audible = false;
        decode(input, |pcm| {
            for frame in pcm.as_chunks::<4>().0 {
                assert_eq!(&frame[..2], &frame[2..]);
                audible |= frame[0] != 0 || frame[1] != 0;
                samples += 1;
            }
            Ok(())
        })
        .unwrap();
        assert!(
            audible && (4000..=6000).contains(&samples),
            "Decoded {samples} samples"
        );
    }

    #[test]
    fn media_urls_are_confined_to_https_and_the_manifest_domain() {
        assert!(
            media_url(
                "https://r1.googlevideo.com/videoplayback?sig=example",
                "googlevideo.com"
            )
            .is_some()
        );
        for url in [
            "http://r1.googlevideo.com/track",
            "https://evilgooglevideo.com/track",
            "https://googlevideo.com@other.example/track",
            "https://127.0.0.1/track",
            "https://r1.googlevideo.com:444/track",
        ] {
            assert!(media_url(url, "googlevideo.com").is_none());
        }
    }
}
