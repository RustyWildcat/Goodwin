use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use goodwin_error::{Context, Result, ensure};
use goodwin_plugin::audio::Layer;
use tokio::{
    io::AsyncWriteExt,
    sync::{Mutex, Notify, OwnedMutexGuard, mpsc, oneshot, watch},
    time::{Instant, sleep_until, timeout},
};

use crate::platform::linux::audio::Aplay;

const RATE: u32 = 48_000;
const PERIOD: Duration = Duration::from_millis(10);
const SAMPLES: usize = RATE as usize / 100 * 2;
type Frame = [i16; SAMPLES];

const fn index(layer: Layer) -> usize {
    match layer {
        Layer::Music => 0,
        Layer::Provider => 1,
        Layer::Notification => 2,
    }
}

#[derive(Default)]
pub(super) struct Mixer {
    worker: std::sync::Mutex<Option<mpsc::Sender<Source>>>,
    gates: [Arc<Mutex<()>>; 3],
    ready: Arc<Notify>,
}

pub(super) struct Slot {
    layer: Layer,
    _gate: OwnedMutexGuard<()>,
}

impl Mixer {
    pub(super) async fn reserve(&self, layer: Layer) -> Slot {
        Slot {
            layer,
            _gate: self.gates[index(layer)].clone().lock_owned().await,
        }
    }

    pub(super) fn try_reserve(&self, layer: Layer) -> Option<Slot> {
        Some(Slot {
            layer,
            _gate: self.gates[index(layer)].clone().try_lock_owned().ok()?,
        })
    }

    pub(super) fn open(
        &self,
        slot: Slot,
        format: (u32, u16),
        device: Aplay,
        volume: watch::Receiver<u8>,
    ) -> Result<LayerWriter> {
        let (rate, channels) = format;
        ensure!(
            (8_000..=96_000).contains(&rate) && matches!(channels, 1 | 2),
            "Invalid mixer PCM format"
        );
        let mut worker = self.worker.lock().expect("audio mixer worker");
        if worker.as_ref().is_none_or(mpsc::Sender::is_closed) {
            let (send, receive) = mpsc::channel(3);
            tokio::spawn(render(receive, device, volume, self.ready.clone()));
            *worker = Some(send);
        }
        let (send, receive) = mpsc::channel(4);
        let (done, finished) = oneshot::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        worker
            .as_ref()
            .expect("audio mixer worker")
            .try_send(Source {
                slot,
                receive,
                done,
                cancelled: cancelled.clone(),
            })
            .map_err(|_| goodwin_error::report!("Audio mixer is unavailable"))?;
        Ok(LayerWriter {
            send: Some(send),
            finished,
            cancelled,
            rate,
            channels,
            ready: self.ready.clone(),
            frame: [0; SAMPLES],
            used: 0,
            phase: 0,
            previous: None,
        })
    }
}

pub(crate) struct LayerWriter {
    send: Option<mpsc::Sender<Frame>>,
    finished: oneshot::Receiver<Result<()>>,
    cancelled: Arc<AtomicBool>,
    ready: Arc<Notify>,
    rate: u32,
    channels: u16,
    frame: Frame,
    used: usize,
    phase: u32,
    previous: Option<[i16; 2]>,
}

impl LayerWriter {
    pub(crate) async fn write(&mut self, data: &[u8]) -> Result<()> {
        let samples = data.as_chunks::<2>();
        ensure!(
            samples.1.is_empty() && samples.0.len().is_multiple_of(self.channels.into()),
            "Unaligned mixer PCM"
        );
        for frame in samples.0.chunks_exact(self.channels.into()) {
            let left = i16::from_le_bytes(frame[0]);
            let right = frame
                .get(1)
                .map_or(left, |&sample| i16::from_le_bytes(sample));
            self.push([left, right]).await?;
        }
        Ok(())
    }

    async fn push(&mut self, next: [i16; 2]) -> Result<()> {
        let Some(previous) = self.previous.replace(next) else {
            return Ok(());
        };
        while self.phase < RATE {
            for (from, to) in previous.into_iter().zip(next) {
                let delta = i64::from(to) - i64::from(from);
                self.frame[self.used] =
                    (i64::from(from) + delta * i64::from(self.phase) / i64::from(RATE)) as i16;
                self.used += 1;
            }
            self.phase += self.rate;
            if self.used == SAMPLES {
                self.flush_frame().await?;
            }
        }
        self.phase -= RATE;
        Ok(())
    }

    async fn flush_frame(&mut self) -> Result<()> {
        self.send
            .as_ref()
            .context("Audio layer is closed")?
            .send(std::mem::replace(&mut self.frame, [0; SAMPLES]))
            .await
            .map_err(|_| goodwin_error::report!("Audio layer stopped"))?;
        self.used = 0;
        self.ready.notify_one();
        Ok(())
    }

    pub(crate) async fn finish(mut self) -> Result<()> {
        if let Some(previous) = self.previous {
            self.push(previous).await?;
        }
        if self.used > 0 {
            self.flush_frame().await?;
        }
        self.send.take();
        self.ready.notify_one();
        (&mut self.finished).await.context("Audio mixer stopped")?
    }
}

impl Drop for LayerWriter {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.ready.notify_one();
    }
}

struct Source {
    slot: Slot,
    receive: mpsc::Receiver<Frame>,
    done: oneshot::Sender<Result<()>>,
    cancelled: Arc<AtomicBool>,
}

fn next_frames(
    sources: &mut [Option<Source>; 3],
    frames: &mut [Option<Frame>; 3],
    finished: &mut Vec<Source>,
) {
    for (source, frame) in sources.iter_mut().zip(frames) {
        *frame = None;
        let Some(active) = source else {
            continue;
        };
        if active.cancelled.load(Ordering::Acquire) {
            source.take();
            continue;
        }
        match active.receive.try_recv() {
            Ok(data) => *frame = Some(data),
            Err(mpsc::error::TryRecvError::Disconnected) => {
                if let Some(source) = source.take() {
                    finished.push(source);
                }
            }
            Err(mpsc::error::TryRecvError::Empty) => {}
        }
    }
}

fn mix(frames: &[Option<Frame>; 3], output: &mut [u8; SAMPLES * 2], volume: u8) {
    // Each active higher layer reduces this source by a further 12 dB.
    let shifts = [
        2 * frames[1..].iter().filter(|frame| frame.is_some()).count(),
        2 * usize::from(frames[2].is_some()),
        0,
    ];
    for (sample, out) in output.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let sum: i32 = frames
            .iter()
            .zip(shifts)
            .filter_map(|(frame, shift)| {
                let pcm = i32::from(frame.as_ref()?[sample]);
                Some(pcm / (1 << shift))
            })
            .sum();
        let mixed = (sum * i32::from(volume) / 100).clamp(i16::MIN.into(), i16::MAX.into()) as i16;
        *out = mixed.to_le_bytes();
    }
}

async fn render(
    mut incoming: mpsc::Receiver<Source>,
    device: Aplay,
    volume: watch::Receiver<u8>,
    ready: Arc<Notify>,
) {
    while let Some(first) = incoming.recv().await {
        let mut sources = [None, None, None];
        insert(&mut sources, first);
        let outcome = render_active(&mut incoming, &mut sources, &device, &volume, &ready).await;
        if let Err(error) = outcome {
            log::warn!("Speaker mixer: {error:#}");
            for source in sources.into_iter().flatten() {
                let _ = source
                    .done
                    .send(Err(goodwin_error::report!("Speaker output failed")));
            }
        }
    }
}

fn insert(sources: &mut [Option<Source>; 3], source: Source) {
    let layer = index(source.slot.layer);
    debug_assert!(sources[layer].is_none());
    sources[layer] = Some(source);
}

async fn render_active(
    incoming: &mut mpsc::Receiver<Source>,
    sources: &mut [Option<Source>; 3],
    device: &Aplay,
    volume: &watch::Receiver<u8>,
    ready: &Notify,
) -> Result<()> {
    let mut child = None;
    let mut input = None;
    let mut next = Instant::now();
    let mut frames = [None, None, None];
    let mut output = [0; SAMPLES * 2];
    let mut finished = Vec::with_capacity(3);
    let mut silent_periods = 0;
    loop {
        while let Ok(source) = incoming.try_recv() {
            insert(sources, source);
        }
        next_frames(sources, &mut frames, &mut finished);
        if sources.iter().all(Option::is_none) {
            break;
        }
        let audible = frames.iter().any(Option::is_some);
        silent_periods = if audible { 0 } else { silent_periods + 1 };
        if audible && child.is_none() {
            let mut process = device
                .command()
                .args([
                    "-t",
                    "raw",
                    "-f",
                    "S16_LE",
                    "-r",
                    "48000",
                    "-c",
                    "2",
                    "--buffer-time=60000",
                    "--period-time=10000",
                ])
                .spawn()
                .context("Start speaker mixer aplay")?;
            input = Some(process.stdin.take().context("Open speaker mixer input")?);
            child = Some(process);
        }
        if silent_periods >= 8 {
            drop(input.take());
            drain_device(child.take()).await?;
        }
        if let Some(input) = &mut input {
            mix(&frames, &mut output, *volume.borrow());
            timeout(Duration::from_secs(2), input.write_all(&output))
                .await
                .context("Speaker mixer write timed out")??;
        }
        for source in finished.drain(..) {
            let _ = source.done.send(Ok(()));
        }
        if input.is_none() {
            tokio::select! {
                source = incoming.recv(), if !incoming.is_closed() || !incoming.is_empty() => {
                    if let Some(source) = source {
                        insert(sources, source);
                    }
                }
                _ = ready.notified() => {}
            }
            next = Instant::now();
            continue;
        }
        next = (next + PERIOD).max(Instant::now());
        sleep_until(next).await;
    }
    drop(input);
    drain_device(child).await?;
    for source in finished {
        let _ = source.done.send(Ok(()));
    }
    Ok(())
}

async fn drain_device(child: Option<tokio::process::Child>) -> Result<()> {
    if let Some(mut child) = child {
        let status = timeout(Duration::from_secs(2), child.wait())
            .await
            .context("Drain speaker mixer")??;
        ensure!(status.success(), "Speaker mixer aplay failed: {status}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn higher_layers_duck_only_while_they_supply_audio() {
        let music = Some([1600; SAMPLES]);
        let provider = Some([2400; SAMPLES]);
        let notification = Some([3200; SAMPLES]);
        let mut output = [0; SAMPLES * 2];
        for (frames, expected) in [
            ([music, None, None], 1600),
            ([music, provider, None], 2800),
            ([music, provider, notification], 3900),
            ([music, None, notification], 3600),
            ([None, None, None], 0),
        ] {
            mix(&frames, &mut output, 100);
            assert_eq!(
                i16::from_le_bytes(output[..2].try_into().unwrap()),
                expected
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn concurrent_layers_share_one_output_and_recover_after_ducking() {
        use std::{fs, os::unix::fs::PermissionsExt};

        let directory = tempfile::tempdir().unwrap();
        let player = directory.path().join("aplay");
        let output = directory.path().join("audio.pcm");
        fs::write(&player, "#!/bin/sh\ncat > \"$3\"\n").unwrap();
        fs::set_permissions(&player, fs::Permissions::from_mode(0o700)).unwrap();
        let mixer = Mixer::default();
        let device = Aplay::fixture(&player, &output);
        let (_volume, level) = watch::channel(100);
        let open = |layer| {
            mixer
                .open(
                    mixer.try_reserve(layer).unwrap(),
                    (RATE, 2),
                    device.clone(),
                    level.clone(),
                )
                .unwrap()
        };
        let mut music = open(Layer::Music);
        let mut provider = open(Layer::Provider);
        let mut notification = open(Layer::Notification);
        assert!(mixer.try_reserve(Layer::Music).is_none());
        let samples = |value: i16, periods: usize| value.to_le_bytes().repeat(SAMPLES * periods);
        music.write(&samples(1600, 4)).await.unwrap();
        provider.write(&samples(2400, 2)).await.unwrap();
        notification.write(&samples(3200, 1)).await.unwrap();
        tokio::try_join!(music.finish(), provider.finish(), notification.finish()).unwrap();

        let bytes = fs::read(output).unwrap();
        let changes: Vec<_> = bytes
            .chunks_exact(SAMPLES * 2)
            .map(|frame| i16::from_le_bytes(frame[..2].try_into().unwrap()))
            .collect();
        assert_eq!(changes, [3900, 2800, 1600, 1600]);
        assert!(mixer.try_reserve(Layer::Music).is_some());
    }
}
