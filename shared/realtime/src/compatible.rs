use super::audio::pcm24;
use base64::{Engine, engine::general_purpose::STANDARD};
use goodwin_error::{Context, Result, bail, ensure};
use goodwin_plugin::{
    provider::{FunctionCall, MAX_SPEECH_BYTES},
    realtime::{Call, Command, Event, Request, Tool},
    services::guest::WebSocket as Socket,
};
use serde_json::{Value, json};
use std::collections::HashSet;

pub fn upstream_error(error: &Value) -> goodwin_error::Error {
    use goodwin_plugin::provider::ProviderRejection;
    ["code", "type"]
        .into_iter()
        .find_map(|field| error[field].as_str().and_then(ProviderRejection::from_code))
        .map_or_else(
            || goodwin_error::report!("Realtime API rejected the request"),
            Into::into,
        )
}

#[derive(Clone, Copy)]
pub struct Dialect {
    pub settings: fn(Option<&str>, &str, &str, &[Tool]) -> Value,
    pub ignore_error: fn(&str) -> bool,
    pub wait_for_greeting: bool,
    pub wait_for_commit: bool,
    pub truncate_items: bool,
    pub capture_16khz: bool,
    pub text_input: bool,
    pub disable_session_tools: bool,
}

impl Dialect {
    pub const fn new(settings: fn(Option<&str>, &str, &str, &[Tool]) -> Value) -> Self {
        Self {
            settings,
            ignore_error: |_| false,
            wait_for_greeting: false,
            wait_for_commit: false,
            truncate_items: true,
            capture_16khz: false,
            text_input: true,
            disable_session_tools: false,
        }
    }
}

pub fn audio_session(
    voice: Option<&str>,
    instructions: &str,
    tools: &[Tool],
    output_format: Value,
    transcription: Value,
) -> Value {
    let tools: Vec<_> = tools.iter().map(|tool| json!({"type":"function","name":tool.name,"description":tool.description,"parameters":tool.parameters})).collect();
    let mut output = json!({"format":output_format});
    if let Some(voice) = voice {
        output["voice"] = voice.into();
    }
    json!({
        "type":"realtime", "instructions":instructions, "output_modalities":["audio"], "tools":tools,
        "audio": {
            "input":{"format":{"type":"audio/pcm","rate":24000},"turn_detection":null,"transcription":transcription},
            "output":output
        }
    })
}

struct Session {
    dialect: Dialect,
    socket: Socket,
    cancel_event: Option<String>,
}

impl Session {
    fn send(&mut self, event: Value) -> Result<()> {
        self.socket.send_text(&serde_json::to_vec(&event)?)
    }

    fn truncate(&mut self, part: &AudioPart, samples: u64) -> Result<()> {
        self.send(
            json!({"type":"conversation.item.truncate","item_id":part.item,
            "content_index":part.index,"audio_end_ms":samples / 24}),
        )
    }

    fn event(&mut self) -> Result<Value> {
        self.read(10_000)?.context("Realtime response timed out")
    }

    fn read(&mut self, budget_ms: u64) -> Result<Option<Value>> {
        while let Some(bytes) = self.socket.receive(budget_ms)? {
            let event: Value = serde_json::from_slice(&bytes)?;
            if event["type"] == "error" {
                let code = event["error"]["code"].as_str().unwrap_or("unknown");
                if (self.dialect.ignore_error)(code) {
                    continue;
                }
                if code == "response_cancel_not_active"
                    && self
                        .cancel_event
                        .as_deref()
                        .is_some_and(|id| event["error"]["event_id"] == id)
                {
                    self.cancel_event = None;
                    continue;
                }
                return Err(upstream_error(&event["error"]));
            }
            return Ok(Some(event));
        }
        Ok(None)
    }

    fn configure(
        &mut self,
        voice: Option<&str>,
        instructions: &str,
        language: &str,
        tools: &[Tool],
    ) -> Result<()> {
        let settings = (self.dialect.settings)(voice, instructions, language, tools);
        self.send(json!({"type":"session.update","session":settings}))?;
        while self.event()?["type"] != "session.updated" {}
        Ok(())
    }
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

    fn interrupt(&mut self, session: &mut Session, mut played: u64) -> Result<()> {
        let id = self
            .response_id
            .clone()
            .context("Missing interrupted response ID")?;
        if self.completed.is_none() {
            let event_id = format!("cancel_{id}");
            session.cancel_event = Some(event_id.clone());
            let mut cancel = json!({"type":"response.cancel","event_id":event_id});
            if session.dialect.truncate_items {
                cancel["response_id"] = id.clone().into();
            }
            session.send(cancel)?;
        }
        let mut pending = HashSet::new();
        if session.dialect.truncate_items {
            for (index, part) in self.output.iter().enumerate() {
                let heard = played.min(part.samples);
                played -= heard;
                let generating_tail = self.completed.is_none() && index + 1 == self.output.len();
                if heard < part.samples || generating_tail {
                    session.truncate(part, heard)?;
                    pending.insert((part.item.clone(), part.index));
                }
            }
        }
        // The acknowledgement and terminal response can arrive in either order.
        // Consume old events without playing audio or dispatching stale calls.
        while self.completed.is_none() || !pending.is_empty() {
            let mut event = session.event()?;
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
                Some("response.output_audio.delta" | "response.audio.delta")
                    if session.dialect.truncate_items && event["response_id"] == id =>
                {
                    let parts = self.output.len();
                    self.track_audio(&event, 0)?;
                    if let Some(part) = self.output.get(parts) {
                        session.truncate(part, 0)?;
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
                session.send(
                    json!({"type":"conversation.item.create","item":{"type":"function_call_output",
                    "call_id":item["call_id"],"output":"{\"error\":\"interrupted\"}"}}),
                )?;
            }
        }
        Ok(())
    }

    fn finish_transcript(&mut self, session: &mut Session) {
        // Input transcription is independent of response.done and can arrive after playback.
        while self.item_id.is_some() {
            let Ok(Some(event)) = session.read(750) else {
                break;
            };
            self.input_transcript(&event);
        }
    }

    fn next(&mut self, session: &mut Session) -> Result<Event> {
        loop {
            let Some(mut event) = session.read(80)? else {
                return Ok(Event::Pending);
            };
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
        if response["status"] == "failed" {
            return Err(upstream_error(&response["status_details"]["error"]));
        }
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
    pub fn handle(&mut self, request: Request, dialect: Dialect) -> Result<Event> {
        let Request { session, command } = request;
        if let Command::Open { model } = command {
            self.active = None;
            let mut live = Session {
                socket: Socket::open(vec![("model".into(), model)])?,
                dialect,
                cancel_event: None,
            };
            if dialect.wait_for_greeting {
                ensure!(
                    live.event()?["type"] == "session.created",
                    "Missing realtime session greeting"
                );
            }
            self.active = Some((session, live, Turn::default()));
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
                live.configure(voice.as_deref(), &instructions, &language, &tools)?;
                *turn = Turn::default();
            }
            Command::Audio { pcm } => {
                let bytes = STANDARD.decode(&pcm)?;
                let pcm = if live.dialect.capture_16khz {
                    ensure!(
                        !bytes.is_empty() && bytes.len().is_multiple_of(2),
                        "Invalid capture frame"
                    );
                    pcm
                } else {
                    STANDARD.encode(pcm24(&bytes, &mut turn.previous)?)
                };
                live.send(json!({"type":"input_audio_buffer.append",
                    "audio":pcm}))?;
            }
            Command::Commit => {
                live.send(json!({"type":"input_audio_buffer.commit"}))?;
                if live.dialect.wait_for_commit {
                    loop {
                        let event = live.event()?;
                        if event["type"] == "input_audio_buffer.committed" {
                            turn.item_id = Some(
                                event["item_id"]
                                    .as_str()
                                    .context("Missing committed input item ID")?
                                    .into(),
                            );
                            break;
                        }
                    }
                }
                live.send(json!({"type":"response.create"}))?;
            }
            Command::Text { text } => {
                ensure!(
                    live.dialect.text_input,
                    "This provider requires microphone input"
                );
                live.send(json!({"type":"conversation.item.create",
                    "item":{"type":"message","role":"user","content":[{"type":"input_text","text":text}]}}))?;
                live.send(json!({"type":"response.create"}))?;
            }
            Command::Poll => {
                return turn.next(live);
            }
            Command::Interrupt { played_samples } => {
                turn.interrupt(live, played_samples)?;
                return Ok(turn.transcripts());
            }
            Command::ToolResult { id, result } => {
                live.send(json!({"type":"conversation.item.create","item":{
                    "type":"function_call_output","call_id":id,"output":result.to_string()}}))?;
            }
            Command::Resume { allow_tools } => {
                let mut next = json!({"type":"response.create"});
                if !allow_tools && live.dialect.disable_session_tools {
                    live.send(json!({"type":"session.update","session":{"tools":[]}}))?;
                    loop {
                        let event = live.event()?;
                        if event["type"] == "session.updated" {
                            break;
                        }
                        turn.input_transcript(&event);
                    }
                } else if !allow_tools {
                    next["response"] = json!({"tool_choice":"none"});
                }
                live.send(next)?;
                turn.completed = None;
                turn.response_id = None;
                turn.output.clear();
            }
            Command::Finish => {
                turn.finish_transcript(live);
                return Ok(turn.transcripts());
            }
            Command::Open { .. } | Command::Close => unreachable!(),
        }
        Ok(Event::Ready)
    }
}
