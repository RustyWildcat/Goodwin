use std::{process::Stdio, sync::Arc, time::Duration};

use axum::extract::ws::Message;
use goodwin_error::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::mpsc,
    task::JoinSet,
    time::{Instant, timeout, timeout_at},
};

use super::{Directory, HANDSHAKE, LEASE, Session, Socket, database, send};
use crate::home_voice::{CHUNK_BYTES, packet, unpack};

// Sixteen seconds of speech plus wake pre-roll at 16 kHz, mono S16_LE.
const MAX_RECORDING: usize = 18 * 16_000 * 2;
const MAX_TURN: Duration = Duration::from_secs(180);

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum Control {
    #[serde(rename = "ping")]
    Ping,
    #[serde(rename = "voice.commit")]
    Commit { turn: u64, chunks: u32 },
    #[serde(rename = "voice.pull")]
    Pull { turn: u64 },
    #[serde(rename = "voice.stop")]
    Stop { turn: u64 },
}

async fn check(dir: &Directory, session: &Arc<Session>) -> Result<()> {
    let session = session.clone();
    database(dir, move |db| db.check_session(&session)).await
}

pub(super) async fn run(
    socket: &mut Socket,
    dir: &Directory,
    session: &Arc<Session>,
    turn: u64,
    worker: &Arc<[String]>,
    deadline: &mut Instant,
) -> Result<()> {
    check(dir, session).await?;
    send(
        socket,
        json!({"type":"voice.ready","turn":turn,"inputRate":16000,
        "outputRate":crate::home_voice::REPLY_HZ}),
    )
    .await?;
    let expires = Instant::now() + MAX_TURN;
    let mut recording = Some(Vec::new());
    let mut input_sequence = 0;
    let mut output_sequence = 0;
    let (output, mut replies) = mpsc::channel(1);
    let mut jobs = JoinSet::new();
    let mut credit = false;
    let mut ended = false;
    loop {
        tokio::select! {
            biased;
            message = timeout_at(expires.min(*deadline), socket.recv()) => {
                match message?.context("Voice connection closed")?? {
                    Message::Text(text) => match serde_json::from_str(&text)? {
                        Control::Ping => {
                            let session = session.clone();
                            database(dir, move |db| db.heartbeat(&session)).await?;
                            *deadline = Instant::now() + LEASE;
                            send(socket, json!({"type":"pong"})).await?;
                        }
                        Control::Stop {turn: id} if id == turn => {
                            jobs.abort_all();
                            return send(socket, json!({"type":"voice.stopped","turn":turn})).await;
                        }
                        Control::Commit {turn: id, chunks} if id == turn => {
                            let pcm = recording.take().context("Already committed")?;
                            ensure!(!pcm.is_empty() && chunks == input_sequence, "Incomplete recording");
                            check(dir, session).await?;
                            let worker = worker.clone();
                            let output = output.clone();
                            jobs.spawn(async move {
                                let result = render(&worker, pcm, &output).await;
                                let _ = output.send(result.map(|()| None)).await;
                            });
                        }
                        Control::Pull {turn: id} if id == turn && recording.is_none() && !credit && !ended => {
                            credit = true;
                        }
                        _ => bail!("Unexpected voice control"),
                    },
                    Message::Binary(bytes) => {
                        let (id, seq, pcm) = unpack(&bytes)?;
                        if id < turn { continue; }
                        ensure!(id == turn && seq == input_sequence, "Voice input sequence gap");
                        let recording = recording.as_mut().context("Voice input already closed")?;
                        ensure!(recording.len() + pcm.len() <= MAX_RECORDING, "Voice input limit");
                        recording.extend_from_slice(pcm);
                        input_sequence += 1;
                    }
                    Message::Ping(_) | Message::Pong(_) => {}
                    Message::Close(_) => bail!("Voice connection closed"),
                }
            }
            chunk = replies.recv(), if credit => {
                credit = false;
                check(dir, session).await?;
                match chunk.context("Voice worker closed")? {
                    Ok(Some(pcm)) => {
                        let data = packet(turn, output_sequence, &pcm);
                        timeout(HANDSHAKE, socket.send(Message::Binary(data.into()))).await??;
                        output_sequence += 1;
                    }
                    result => {
                        ended = true;
                        let kind = if result.is_ok() { "voice.end" } else { "voice.error" };
                        send(socket, json!({"type":kind,"turn":turn,"chunks":output_sequence})).await?;
                    }
                }
            }
        }
    }
}

// One worker owns one utterance. Dropping the connection aborts this task,
// closes both pipes and kills the worker, including while its output is blocked.
async fn render(
    worker: &[String],
    pcm: Vec<u8>,
    output: &mpsc::Sender<Result<Option<Vec<u8>>>>,
) -> Result<()> {
    let mut child = Command::new(&worker[0])
        .args(&worker[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut stdin = child.stdin.take().context("Voice worker stdin")?;
    let mut stdout = child.stdout.take().context("Voice worker stdout")?;
    let write = async move {
        stdin
            .write_all(&pcm)
            .await
            .map_err(goodwin_error::Error::from)
    };
    let read = async {
        let mut bytes = [0; CHUNK_BYTES];
        let mut carry = 0;
        loop {
            let count = stdout.read(&mut bytes[carry..]).await?;
            if count == 0 {
                ensure!(carry == 0, "Partial output sample");
                return Ok(());
            }
            let len = count + carry;
            let aligned = len & !1;
            if aligned > 0 {
                output.send(Ok(Some(bytes[..aligned].to_vec()))).await?;
            }
            carry = len - aligned;
            if carry != 0 {
                bytes[0] = bytes[aligned];
            }
        }
    };
    tokio::try_join!(write, read)?;
    ensure!(child.wait().await?.success(), "Voice worker failed");
    Ok(())
}
