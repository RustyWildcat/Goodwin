use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use goodwin_error::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tokio::{
    sync::{mpsc, oneshot},
    time::{Instant, interval, timeout},
};
use tokio_tungstenite::tungstenite::Message;

use super::{IO_TIMEOUT, Socket, exchange, wire};
use crate::{realtime::Input, station::PcmStream, voice_core::RecordingGain, wav::PcmAudio};

pub(crate) type Link = mpsc::Sender<Call>;
type Pull = oneshot::Sender<Option<PcmAudio>>;

pub(crate) struct Call {
    input: mpsc::Receiver<Input>,
    gain: RecordingGain,
    pulls: mpsc::Receiver<Pull>,
    stopped: oneshot::Receiver<()>,
}

pub(crate) struct Reply {
    pulls: mpsc::Sender<Pull>,
    // Dropping playback signals stop even if a chunk is in flight.
    _stop: oneshot::Sender<()>,
}

impl Reply {
    pub(crate) async fn open(
        link: &Link,
        input: mpsc::Receiver<Input>,
        gain: RecordingGain,
    ) -> Result<Self> {
        let (pulls, requests) = mpsc::channel(1);
        let (stop, stopped) = oneshot::channel();
        link.send(Call {
            input,
            gain,
            pulls: requests,
            stopped,
        })
        .await?;
        Ok(Self { pulls, _stop: stop })
    }
}

impl PcmStream for Reply {
    async fn next_pcm(&mut self) -> Result<Option<PcmAudio>> {
        let (tx, rx) = oneshot::channel();
        self.pulls.send(tx).await?;
        Ok(rx.await?)
    }
}

async fn send(socket: &mut Socket, message: Message) -> Result<()> {
    timeout(IO_TIMEOUT, socket.send(message)).await??;
    Ok(())
}

async fn control(socket: &mut Socket, value: Value) -> Result<()> {
    send(socket, Message::text(value.to_string())).await
}

pub(super) async fn serve(
    socket: &mut Socket,
    turn: u64,
    mut call: Call,
    heartbeat: Duration,
) -> Result<()> {
    if call.pulls.is_closed() {
        return Ok(());
    }
    let ready = exchange(socket, json!({"type":"voice.start","turn":turn})).await?;
    ensure!(
        ready["type"] == "voice.ready"
            && ready["turn"] == turn
            && ready["inputRate"] == crate::voice_core::CAPTURE_HZ
            && ready["outputRate"] == wire::REPLY_HZ,
        "Unexpected voice format"
    );
    let mut peak = 0.0;
    let mut input_sequence = 0u32;
    let mut output_sequence = 0u32;
    let mut committed = false;
    let mut pending: Option<Pull> = None;
    let mut clock = interval(heartbeat);
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut pong_due = None;
    loop {
        tokio::select! {
            biased;
            _ = &mut call.stopped => break,
            _ = async { if let Some(deadline) = pong_due { tokio::time::sleep_until(deadline).await; } },
                if pong_due.is_some() => bail!("Voice heartbeat timed out"),
            frame = socket.next() => match frame.context("Voice connection closed")?? {
                Message::Text(text) => {
                    let value: Value = serde_json::from_str(&text)?;
                    if value["type"] == "pong" {
                        pong_due = None;
                        continue;
                    }
                    if value["turn"].as_u64().is_some_and(|id| id < turn) { continue; }
                    ensure!(value["turn"] == turn && value["chunks"] == output_sequence,
                        "Unexpected voice completion");
                    let pull = pending.take().context("Unrequested voice completion")?;
                    match value["type"].as_str() {
                        Some("voice.end") => { let _ = pull.send(None); }
                        Some("voice.error") => break,
                        _ => bail!("Unknown voice response"),
                    }
                }
                Message::Binary(bytes) => {
                    let (id, seq, pcm) = wire::unpack(&bytes)?;
                    if id < turn { continue; }
                    ensure!(id == turn && seq == output_sequence, "Voice reply sequence gap");
                    let pull = pending.take().context("Unrequested voice reply")?;
                    let _ = pull.send(Some(PcmAudio { data: pcm.to_vec(), sample_rate: wire::REPLY_HZ, channels: 1 }));
                    output_sequence += 1;
                }
                Message::Ping(_) | Message::Pong(_) => {}
                _ => bail!("Voice connection closed"),
            },
            _ = clock.tick(), if pong_due.is_none() => {
                control(socket, json!({"type":"ping"})).await?;
                pong_due = Some(Instant::now() + IO_TIMEOUT);
            }
            input = call.input.recv(), if !committed => match input {
                Some(Input::Audio(mut samples)) => {
                    peak = call.gain.prepare_with_peak(&mut samples, peak);
                    for chunk in samples.chunks(wire::CHUNK_BYTES / 2) {
                        let pcm: Vec<_> = chunk.iter().flat_map(|sample| sample.to_le_bytes()).collect();
                        send(socket, Message::binary(wire::packet(turn, input_sequence, &pcm))).await?;
                        input_sequence += 1;
                    }
                }
                Some(Input::Commit) => {
                    control(socket, json!({"type":"voice.commit","turn":turn,"chunks":input_sequence})).await?;
                    committed = true;
                }
                None => break,
            },
            pull = call.pulls.recv(), if committed && pending.is_none() => {
                let Some(pull) = pull else { break; };
                pending = Some(pull);
                control(socket, json!({"type":"voice.pull","turn":turn})).await?;
            }
        }
    }
    // The stop acknowledgement is a barrier before reusing this socket for
    // inventory, alarms or another turn. A pending reply may arrive first.
    control(socket, json!({"type":"voice.stop","turn":turn})).await?;
    timeout(IO_TIMEOUT, async {
        while let Some(frame) = socket.next().await {
            match frame? {
                Message::Text(text) => {
                    let value: Value = serde_json::from_str(&text)?;
                    if value["type"] == "voice.stopped" && value["turn"] == turn {
                        return Ok(());
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        bail!("Missing voice stop acknowledgement")
    })
    .await?
}
