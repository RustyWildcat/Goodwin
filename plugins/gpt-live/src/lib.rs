use std::{collections::HashSet, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{SinkExt, StreamExt};
use goodwin_error::{Context, Result, bail, ensure};
use goodwin_plugin::{
    provider::{FunctionCall, MAX_SPEECH_BYTES},
    realtime::{Call, Command, Event, Request, Tool},
};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

#[path = "../../../shared/realtime_socket.rs"]
mod realtime_socket;

mod native;
mod qwen;
pub use native::run;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RealtimeApi {
    OpenAi,
    ElevenLabs,
    Qwen,
}

pub struct Endpoint {
    pub api: RealtimeApi,
    pub base_url: String,
    pub key: String,
    pub proxy: Option<String>,
}
impl Endpoint {
    async fn connect(&self, model: &str) -> Result<Session> {
        let mut url = reqwest::Url::parse(&self.base_url)?;
        url.path_segments_mut()
            .map_err(|_| goodwin_error::report!("Invalid Realtime URL"))?
            .pop_if_empty()
            .push("realtime");
        url.query_pairs_mut().append_pair("model", model);
        let (header, mut value) = match self.api {
            RealtimeApi::OpenAi | RealtimeApi::Qwen => (
                "authorization",
                reqwest::header::HeaderValue::from_str(&format!("Bearer {}", self.key))?,
            ),
            RealtimeApi::ElevenLabs => (
                "xi-api-key",
                reqwest::header::HeaderValue::from_str(&self.key)?,
            ),
        };
        value.set_sensitive(true);
        let socket = realtime_socket::connect(url, self.proxy.as_deref(), |request| {
            request.header(header, value)
        })
        .await?;
        let mut session = Session {
            api: self.api,
            socket,
            cancel_event: None,
        };
        if self.api == RealtimeApi::Qwen {
            ensure!(
                session.event().await?["type"] == "session.created",
                "Missing Qwen session greeting"
            );
        }
        Ok(session)
    }
}

struct Session {
    api: RealtimeApi,
    socket: realtime_socket::Socket,
    cancel_event: Option<String>,
}

impl Session {
    async fn send(&mut self, event: Value) -> Result<()> {
        self.socket.send(Message::text(event.to_string())).await?;
        Ok(())
    }

    async fn truncate(&mut self, part: &AudioPart, samples: u64) -> Result<()> {
        self.send(
            json!({"type":"conversation.item.truncate","item_id":part.item,
            "content_index":part.index,"audio_end_ms":samples / 24}),
        )
        .await
    }

    async fn event(&mut self) -> Result<Value> {
        while let Some(frame) = self.socket.next().await {
            match frame? {
                Message::Text(text) => {
                    let event: Value = serde_json::from_str(&text)?;
                    // ElevenLabs can start answering a committed turn before it
                    // processes response.create. Keep streaming that active reply.
                    if self.api == RealtimeApi::ElevenLabs
                        && event["type"] == "error"
                        && event["error"]["code"] == "conversation_already_has_active_response"
                    {
                        continue;
                    }
                    if event["type"] == "error"
                        && event["error"]["code"] == "response_cancel_not_active"
                        && self
                            .cancel_event
                            .as_deref()
                            .is_some_and(|id| event["error"]["event_id"] == id)
                    {
                        self.cancel_event = None;
                        continue;
                    }
                    ensure!(
                        event["type"] != "error",
                        "Realtime API error ({})",
                        event["error"]["code"].as_str().unwrap_or("unknown")
                    );
                    return Ok(event);
                }
                Message::Ping(_) => self.socket.flush().await?,
                Message::Pong(_) => {}
                _ => break,
            }
        }
        bail!("Realtime connection closed");
    }

    async fn configure(
        &mut self,
        voice: Option<&str>,
        instructions: &str,
        language: &str,
        tools: &[Tool],
    ) -> Result<()> {
        let settings = self.api.settings(voice, instructions, language, tools);
        self.send(json!({"type":"session.update","session":settings}))
            .await?;
        while self.event().await?["type"] != "session.updated" {}
        Ok(())
    }
}

impl RealtimeApi {
    fn settings(
        self,
        voice: Option<&str>,
        instructions: &str,
        language: &str,
        tools: &[Tool],
    ) -> Value {
        let format = json!({"type":"audio/pcm","rate":24000});
        let (output_format, transcription) = match self {
            RealtimeApi::OpenAi => (
                format.clone(),
                json!({"model":"gpt-4o-mini-transcribe","language":language}),
            ),
            RealtimeApi::ElevenLabs => (json!({"type":"audio/pcm"}), json!({"language":language})),
            RealtimeApi::Qwen => return qwen::settings(voice, instructions, tools),
        };
        let definitions: Vec<_> = tools.iter().map(|tool| {
            json!({"type":"function", "name":tool.name, "description":tool.description, "parameters":tool.parameters})
        }).collect();
        let mut output = json!({"format":output_format});
        if let Some(voice) = voice {
            output["voice"] = voice.into();
        }
        json!({
            "type": "realtime", "instructions": instructions,
            "output_modalities": ["audio"], "tools": definitions,
            "audio": {
                "input": {
                    "format": format, "turn_detection": null,
                    "transcription": transcription
                },
                "output": output
            }
        })
    }
}
// Each 20 ms capture frame contains an even number of mono samples at 16 kHz.
fn pcm24(input: &[u8], previous: &mut Option<i16>) -> Result<Vec<u8>> {
    let (pairs, remainder) = input.as_chunks::<4>();
    ensure!(
        !pairs.is_empty() && remainder.is_empty(),
        "Invalid capture frame"
    );
    let mut pcm = Vec::with_capacity(pairs.len() * 6);
    for &[lo_a, hi_a, lo_b, hi_b] in pairs {
        let first = i16::from_le_bytes([lo_a, hi_a]);
        let second = i16::from_le_bytes([lo_b, hi_b]);
        let prev = i32::from(previous.replace(second).unwrap_or(first));
        let a = i32::from(first);
        let b = i32::from(second);
        for value in [(prev + 2 * a) / 3, (2 * a + b) / 3, b] {
            pcm.extend((value as i16).to_le_bytes());
        }
    }
    Ok(pcm)
}

#[derive(Default)]
struct Turn {
    previous: Option<i16>,
    received: usize,
    response_id: Option<String>,
    completed: Option<Value>,
    output: Vec<AudioPart>,
    item_id: Option<String>,
    transcript: Option<String>,
    answer: String,
}

struct AudioPart {
    item: String,
    index: u64,
    samples: u64,
}

impl Turn {
    fn track_audio(&mut self, event: &Value, samples: u64) -> Result<()> {
        let response = event["response_id"]
            .as_str()
            .context("Missing Realtime response ID")?;
        let item = event["item_id"]
            .as_str()
            .context("Missing Realtime output item ID")?;
        let index = event["content_index"]
            .as_u64()
            .context("Missing Realtime audio index")?;
        ensure!(
            self.response_id.get_or_insert_with(|| response.into()) == response,
            "Unexpected Realtime response"
        );
        if let Some(part) = self
            .output
            .last_mut()
            .filter(|p| p.item == item && p.index == index)
        {
            part.samples += samples;
        } else {
            ensure!(self.output.len() < 64, "Too many Realtime audio parts");
            self.output.push(AudioPart {
                item: item.into(),
                index,
                samples,
            });
        }
        Ok(())
    }

    fn input_transcript(&mut self, event: &Value) -> bool {
        if !self
            .item_id
            .as_deref()
            .is_some_and(|id| event["item_id"] == id)
        {
            return false;
        }
        match event["type"].as_str() {
            Some("conversation.item.input_audio_transcription.completed") => {
                self.transcript = event["transcript"].as_str().map(String::from);
            }
            Some("conversation.item.input_audio_transcription.failed") => {}
            _ => return false,
        }
        self.item_id = None;
        true
    }

    async fn interrupt(&mut self, session: &mut Session, mut played: u64) -> Result<()> {
        let id = self
            .response_id
            .clone()
            .context("Missing interrupted response ID")?;
        if self.completed.is_none() {
            let event_id = format!("cancel_{id}");
            session.cancel_event = Some(event_id.clone());
            let mut cancel = json!({"type":"response.cancel","event_id":event_id});
            if session.api != RealtimeApi::Qwen {
                cancel["response_id"] = id.clone().into();
            }
            session.send(cancel).await?;
        }
        let mut pending = HashSet::new();
        // Model Studio supports cancellation but has no item-truncation event.
        if session.api != RealtimeApi::Qwen {
            for (index, part) in self.output.iter().enumerate() {
                let heard = played.min(part.samples);
                played -= heard;
                let generating_tail = self.completed.is_none() && index + 1 == self.output.len();
                if heard < part.samples || generating_tail {
                    session.truncate(part, heard).await?;
                    pending.insert((part.item.clone(), part.index));
                }
            }
        }
        // The acknowledgement and terminal response can arrive in either order.
        // Consume old events without playing audio or dispatching stale calls.
        while self.completed.is_none() || !pending.is_empty() {
            let mut event = session.event().await?;
            match event["type"].as_str() {
                Some("response.done") if event["response"]["id"] == id => {
                    self.completed = Some(event["response"].take());
                }
                Some("conversation.item.truncated") => {
                    if let (Some(item), Some(index)) =
                        (event["item_id"].as_str(), event["content_index"].as_u64())
                    {
                        pending.remove(&(item.to_owned(), index));
                    }
                }
                Some("response.output_audio.delta") if event["response_id"] == id => {
                    let parts = self.output.len();
                    self.track_audio(&event, 0)?;
                    if let Some(part) = self.output.get(parts) {
                        session.truncate(part, 0).await?;
                        pending.insert((part.item.clone(), part.index));
                    }
                }
                _ => {
                    self.input_transcript(&event);
                }
            }
        }
        if let Some(items) = self.completed.as_ref().and_then(|r| r["output"].as_array()) {
            for item in items
                .iter()
                .filter(|i| i["type"] == "function_call" && i["status"] == "completed")
            {
                session.send(json!({"type":"conversation.item.create","item":{"type":"function_call_output",
                    "call_id":item["call_id"],"output":"{\"error\":\"interrupted\"}"}})).await?;
            }
        }
        Ok(())
    }

    async fn finish_transcript(&mut self, session: &mut Session) {
        // Input transcription is independent of response.done and can arrive after playback.
        if self.item_id.is_some() {
            let _ = tokio::time::timeout(Duration::from_millis(750), async {
                while let Ok(event) = session.event().await {
                    if self.input_transcript(&event) {
                        break;
                    }
                }
            })
            .await;
        }
    }

    async fn next(&mut self, session: &mut Session) -> Result<Event> {
        loop {
            let mut event = session.event().await?;
            match event["type"].as_str() {
                Some("input_audio_buffer.committed") => {
                    self.item_id = event["item_id"].as_str().map(String::from)
                }
                Some(
                    "conversation.item.input_audio_transcription.completed"
                    | "conversation.item.input_audio_transcription.failed",
                ) => {
                    self.input_transcript(&event);
                }
                Some(
                    "response.output_audio_transcript.done" | "response.audio_transcript.done",
                ) => {
                    if !self.answer.is_empty() {
                        self.answer.push(' ');
                    }
                    self.answer.push_str(
                        event["transcript"]
                            .as_str()
                            .context("Missing reply transcript")?,
                    );
                    ensure!(
                        self.answer.len() <= 65536,
                        "Realtime transcript exceeds limit"
                    );
                }
                Some("response.output_audio.delta" | "response.audio.delta") => {
                    let Value::String(pcm) = event["delta"].take() else {
                        bail!("Missing Realtime audio");
                    };
                    let data = STANDARD.decode(&pcm)?;
                    self.received += data.len();
                    self.track_audio(&event, data.len() as u64 / 2)?;
                    ensure!(
                        !data.is_empty()
                            && data.len().is_multiple_of(2)
                            && self.received <= MAX_SPEECH_BYTES,
                        "Invalid Realtime PCM"
                    );
                    return Ok(Event::Audio { pcm });
                }
                Some("response.done") => {
                    self.completed = Some(event["response"].take());
                    return self.completion();
                }
                _ => {}
            }
        }
    }

    fn completion(&self) -> Result<Event> {
        let response = self
            .completed
            .as_ref()
            .context("Missing response completion")?;
        ensure!(
            response["status"] == "completed",
            "Realtime response did not complete"
        );
        let items = response["output"]
            .as_array()
            .context("Missing Realtime output")?;
        let mut calls = Vec::new();
        for item in items.iter().filter(|item| item["type"] == "function_call") {
            ensure!(calls.len() < 4, "Too many tool calls");
            calls.push(Call {
                id: item["call_id"]
                    .as_str()
                    .context("Missing tool call ID")?
                    .into(),
                function: FunctionCall {
                    name: item["name"].as_str().context("Missing tool name")?.into(),
                    arguments: item["arguments"]
                        .as_str()
                        .context("Missing tool arguments")?
                        .into(),
                },
            });
        }
        ensure!(
            !calls.is_empty() || self.received > 0,
            "Empty Realtime audio reply"
        );
        Ok(Event::Complete { calls })
    }
    fn transcripts(&mut self) -> Event {
        Event::Transcript {
            user: self.transcript.take(),
            assistant: std::mem::take(&mut self.answer),
        }
    }
}

#[derive(Default)]
pub struct Provider {
    active: Option<(u64, Session, Turn)>,
}

impl Provider {
    /// A new open replaces any abandoned conversation. Late closes are scoped to their session.
    pub async fn handle(
        &mut self,
        request: Request,
        endpoint: impl FnOnce() -> Result<Endpoint>,
    ) -> Result<Event> {
        let Request { session, command } = request;
        if let Command::Open { model } = command {
            self.active = None;
            self.active = Some((session, endpoint()?.connect(&model).await?, Turn::default()));
            return Ok(Event::Ready);
        }
        if matches!(command, Command::Close) {
            if self.active.as_ref().is_some_and(|(id, ..)| *id == session) {
                self.active = None;
            }
            return Ok(Event::Ready);
        }
        let (_, live, turn) = self
            .active
            .as_mut()
            .filter(|(id, ..)| *id == session)
            .context("Realtime session ended")?;
        match command {
            Command::Configure {
                voice,
                instructions,
                language,
                tools,
            } => {
                live.configure(voice.as_deref(), &instructions, &language, &tools)
                    .await?;
                *turn = Turn::default();
            }
            Command::Audio { pcm } => {
                let bytes = STANDARD.decode(&pcm)?;
                let pcm = if live.api == RealtimeApi::Qwen {
                    ensure!(
                        !bytes.is_empty() && bytes.len().is_multiple_of(2),
                        "Invalid capture frame"
                    );
                    pcm
                } else {
                    STANDARD.encode(pcm24(&bytes, &mut turn.previous)?)
                };
                live.send(json!({"type":"input_audio_buffer.append",
                    "audio":pcm}))
                    .await?;
            }
            Command::Commit => {
                live.send(json!({"type":"input_audio_buffer.commit"}))
                    .await?;
                if live.api == RealtimeApi::Qwen {
                    loop {
                        let event = live.event().await?;
                        if event["type"] == "input_audio_buffer.committed" {
                            turn.item_id = Some(
                                event["item_id"]
                                    .as_str()
                                    .context("Missing Qwen input item ID")?
                                    .into(),
                            );
                            break;
                        }
                    }
                }
                live.send(json!({"type":"response.create"})).await?;
            }
            Command::Text { text } => {
                ensure!(
                    live.api != RealtimeApi::Qwen,
                    "Qwen Omni Realtime requires microphone input"
                );
                live.send(json!({"type":"conversation.item.create",
                    "item":{"type":"message","role":"user","content":[{"type":"input_text","text":text}]}})).await?;
                live.send(json!({"type":"response.create"})).await?;
            }
            Command::Poll => {
                return tokio::time::timeout(Duration::from_millis(80), turn.next(live))
                    .await
                    .unwrap_or(Ok(Event::Pending));
            }
            Command::Interrupt { played_samples } => {
                turn.interrupt(live, played_samples).await?;
                return Ok(turn.transcripts());
            }
            Command::ToolResult { id, result } => {
                live.send(json!({"type":"conversation.item.create","item":{
                    "type":"function_call_output","call_id":id,"output":result.to_string()}}))
                    .await?;
            }
            Command::Resume { allow_tools } => {
                let mut next = json!({"type":"response.create"});
                if !allow_tools && live.api == RealtimeApi::Qwen {
                    live.send(json!({"type":"session.update","session":{"tools":[]}}))
                        .await?;
                    loop {
                        let event = live.event().await?;
                        if event["type"] == "session.updated" {
                            break;
                        }
                        turn.input_transcript(&event);
                    }
                } else if !allow_tools {
                    next["response"] = json!({"tool_choice":"none"});
                }
                live.send(next).await?;
                turn.completed = None;
                turn.response_id = None;
                turn.output.clear();
            }
            Command::Finish => {
                turn.finish_transcript(live).await;
                return Ok(turn.transcripts());
            }
            Command::Open { .. } | Command::Close => unreachable!(),
        }
        Ok(Event::Ready)
    }
}

#[cfg(test)]
mod tests {
    use super::pcm24;

    #[test]
    fn microphone_resampling_continues_across_chunks_and_rejects_partial_pairs() {
        fn pcm(samples: &[i16]) -> Vec<u8> {
            samples.iter().flat_map(|s| s.to_le_bytes()).collect()
        }
        let mut previous = None;
        assert_eq!(
            pcm24(&pcm(&[300, 600]), &mut previous).unwrap(),
            pcm(&[300, 400, 600])
        );
        assert!(pcm24(&pcm(&[42]), &mut previous).is_err());
        assert_eq!(
            pcm24(&pcm(&[-300, -600]), &mut previous).unwrap(),
            pcm(&[0, -400, -600])
        );
    }
}
