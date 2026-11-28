use std::{collections::VecDeque, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{SinkExt, StreamExt};
use goodwin_error::{Context, Result, bail, ensure};
use goodwin_plugin::{
    provider::{FunctionCall, MAX_SPEECH_BYTES},
    realtime::{Call, Command, Event, Request, Tool},
};
use serde_json::{Value, json};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;

use crate::realtime_socket::{self, Socket};

pub(super) struct Endpoint {
    pub url: String,
    pub key: String,
    pub proxy: Option<String>,
}

impl Endpoint {
    async fn connect(self) -> Result<Socket> {
        let mut key = reqwest::header::HeaderValue::from_str(&self.key)?;
        key.set_sensitive(true);
        realtime_socket::connect(self.url.parse()?, self.proxy.as_deref(), |request| {
            request.header("x-goog-api-key", key)
        })
        .await
    }
}

async fn send(socket: &mut Socket, message: Value) -> Result<()> {
    socket.send(Message::text(message.to_string())).await?;
    Ok(())
}

async fn receive(socket: &mut Socket) -> Result<Value> {
    while let Some(frame) = socket.next().await {
        let message: Value = match frame? {
            Message::Text(text) => serde_json::from_str(&text)?,
            Message::Binary(bytes) => serde_json::from_slice(&bytes)?,
            Message::Ping(_) => {
                socket.flush().await?;
                continue;
            }
            Message::Pong(_) => continue,
            Message::Close(Some(frame)) => bail!("Gemini Live connection closed ({})", frame.code),
            _ => break,
        };
        ensure!(
            message.get("error").is_none(),
            "Gemini Live API error ({})",
            message["error"]["code"]
        );
        return Ok(message);
    }
    bail!("Gemini Live connection closed");
}

fn setup(model: &str, voice: Option<&str>, instructions: &str, tools: &[Tool]) -> Value {
    let model = model.strip_prefix("models/").unwrap_or(model);
    let mut config = json!({
        "model":format!("models/{model}"),
        "generationConfig":{"responseModalities":["AUDIO"]},
        "realtimeInputConfig":{"automaticActivityDetection":{"disabled":true}},
        "systemInstruction":{"parts":[{"text":instructions}]},
        "inputAudioTranscription":{}, "outputAudioTranscription":{}
    });
    if let Some(voice) = voice {
        config["generationConfig"]["speechConfig"] =
            json!({"voiceConfig":{"prebuiltVoiceConfig":{"voiceName":voice}}});
    }
    if !tools.is_empty() {
        let declarations: Vec<_> = tools.iter().map(|tool| json!({
            "name": tool.name, "description": tool.description, "parametersJsonSchema":tool.parameters
        })).collect();
        config["tools"] = json!([{"functionDeclarations":declarations}]);
    }
    config
}

struct PendingCall {
    id: String,
    response: Value,
}

#[derive(Default)]
struct Turn {
    events: VecDeque<Event>,
    received: usize,
    user: String,
    assistant: String,
    complete: bool,
    pending: Vec<PendingCall>,
    call_count: usize,
    tools_disabled: bool,
}

impl Turn {
    fn content(&mut self, content: &Value) -> Result<()> {
        for (transcript, field) in [
            (&mut self.user, "inputTranscription"),
            (&mut self.assistant, "outputTranscription"),
        ] {
            if let Some(text) = content[field]["text"].as_str() {
                ensure!(
                    transcript.len() + text.len() <= 65536,
                    "Gemini Live transcript exceeds limit"
                );
                transcript.push_str(text);
            }
        }
        if let Some(parts) = content["modelTurn"]["parts"].as_array() {
            for audio in parts.iter().filter_map(|p| p.get("inlineData")) {
                ensure!(
                    audio["mimeType"] == "audio/pcm;rate=24000",
                    "Unsupported Gemini Live reply format"
                );
                let pcm = audio["data"]
                    .as_str()
                    .context("Missing Gemini Live audio")?;
                let bytes = STANDARD.decode(pcm)?.len();
                self.received += bytes;
                ensure!(
                    bytes > 0 && bytes.is_multiple_of(2) && self.received <= MAX_SPEECH_BYTES,
                    "Invalid Gemini Live PCM"
                );
                self.events.push_back(Event::Audio { pcm: pcm.into() });
            }
        }
        if content["turnComplete"] == true && content["interactionStatus"] != "IN_PROGRESS" {
            self.complete = true;
            self.events.push_back(Event::Complete { calls: Vec::new() });
        }
        Ok(())
    }

    fn tool_calls(&mut self, message: &Value) -> Result<()> {
        let functions = message["functionCalls"]
            .as_array()
            .context("Missing Gemini Live calls")?;
        ensure!(
            !self.tools_disabled
                && self.pending.is_empty()
                && !functions.is_empty()
                && self.call_count + functions.len() <= 4,
            "Unexpected Gemini Live tool calls"
        );
        let mut calls = Vec::new();
        for function in functions {
            let name = function["name"]
                .as_str()
                .context("Missing Gemini Live function name")?;
            self.call_count += 1;
            let mut response = json!({"name":name});
            let id = if let Some(id) = function["id"].as_str() {
                response["id"] = id.into();
                id.to_owned()
            } else {
                format!("goodwin-call-{}", self.call_count)
            };
            let args = function.get("args").cloned().unwrap_or_else(|| json!({}));
            ensure!(args.is_object(), "Invalid Gemini Live tool arguments");
            self.pending.push(PendingCall {
                id: id.clone(),
                response,
            });
            calls.push(Call {
                id,
                function: FunctionCall {
                    name: name.into(),
                    arguments: args.to_string(),
                },
            });
        }
        self.events.push_back(Event::Complete { calls });
        Ok(())
    }

    fn transcripts(&mut self) -> Event {
        Event::Transcript {
            user: (!self.user.is_empty()).then(|| std::mem::take(&mut self.user)),
            assistant: std::mem::take(&mut self.assistant),
        }
    }

    async fn poll(&mut self, socket: &mut Socket) -> Result<Event> {
        loop {
            if let Some(event) = self.events.pop_front() {
                return Ok(event);
            }
            let message = receive(socket).await?;
            if let Some(content) = message.get("serverContent") {
                self.content(content)?;
            }
            if let Some(tools) = message.get("toolCall") {
                self.tool_calls(tools)?;
            }
        }
    }
}

struct Session {
    id: u64,
    model: String,
    socket: Socket,
    config: Option<Value>,
    activity: bool,
    turn: Turn,
}

impl Session {
    async fn start_activity(&mut self) -> Result<()> {
        if !self.activity {
            send(
                &mut self.socket,
                json!({"realtimeInput":{"activityStart":{}}}),
            )
            .await?;
            self.activity = true;
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Provider {
    active: Option<Session>,
}

impl Provider {
    pub async fn handle(
        &mut self,
        request: Request,
        endpoint: impl FnOnce() -> Result<Endpoint>,
    ) -> Result<Event> {
        let Request { session, command } = request;
        if let Command::Open { model } = command {
            self.active = None;
            self.active = Some(Session {
                id: session,
                model,
                socket: endpoint()?.connect().await?,
                config: None,
                activity: false,
                turn: Turn::default(),
            });
            return Ok(Event::Ready);
        }
        if matches!(command, Command::Close) {
            if self.active.as_ref().is_some_and(|s| s.id == session) {
                self.active = None;
            }
            return Ok(Event::Ready);
        }
        let live = self
            .active
            .as_mut()
            .filter(|s| s.id == session)
            .context("Gemini Live session ended")?;
        match command {
            Command::Configure {
                voice,
                instructions,
                tools,
                ..
            } => {
                let previous_voice = live.config.as_ref()
                    .and_then(|c| c.pointer("/generationConfig/speechConfig/voiceConfig/prebuiltVoiceConfig/voiceName"))
                    .and_then(Value::as_str);
                let config = setup(
                    &live.model,
                    voice.as_deref().or(previous_voice),
                    &instructions,
                    &tools,
                );
                // Gemini accepts setup once. Keep the opening system prompt (including
                // the wake-word hint) across follow-ups on the same connection.
                let reconnect = live.config.as_ref().is_some_and(|c| {
                    c["tools"] != config["tools"]
                        || c["generationConfig"] != config["generationConfig"]
                });
                if reconnect {
                    live.socket = endpoint()?.connect().await?;
                    live.activity = false;
                }
                if reconnect || live.config.is_none() {
                    send(&mut live.socket, json!({"setup":config})).await?;
                    let ack = receive(&mut live.socket).await?;
                    ensure!(
                        ack["setupComplete"].is_object(),
                        "Gemini Live setup was not acknowledged"
                    );
                    live.config = Some(config);
                }
                live.turn = Turn::default();
            }
            Command::Audio { pcm } => {
                let bytes = STANDARD.decode(&pcm)?.len();
                ensure!(
                    bytes > 0 && bytes.is_multiple_of(2),
                    "Invalid microphone PCM"
                );
                live.start_activity().await?;
                let audio = json!({"mimeType": "audio/pcm;rate=16000", "data": pcm});
                send(&mut live.socket, json!({"realtimeInput": {"audio": audio}})).await?;
            }
            Command::Commit => {
                ensure!(live.activity, "No Gemini Live input to commit");
                send(
                    &mut live.socket,
                    json!({"realtimeInput":{"activityEnd":{}}}),
                )
                .await?;
                live.activity = false;
            }
            Command::Text { text } => {
                let content = json!({"turns": [{"role": "user", "parts": [{"text": text}]}], "turnComplete": true});
                send(&mut live.socket, json!({"clientContent": content})).await?;
            }
            Command::Poll => {
                return timeout(Duration::from_millis(80), live.turn.poll(&mut live.socket))
                    .await
                    .unwrap_or(Ok(Event::Pending));
            }
            Command::Interrupt { .. } => {
                // The activity boundary interrupts generation upstream and also opens
                // the next microphone turn. Discard any old audio still in flight.
                live.start_activity().await?;
                while !live.turn.complete {
                    let message = receive(&mut live.socket).await?;
                    if let Some(content) = message.get("serverContent") {
                        live.turn.content(content)?;
                        live.turn.events.clear();
                    }
                }
                return Ok(live.turn.transcripts());
            }
            Command::ToolResult { id, result } => {
                let call = live
                    .turn
                    .pending
                    .iter_mut()
                    .find(|c| c.id == id && c.response.get("response").is_none())
                    .context("Unknown Gemini Live tool result")?;
                call.response["response"] = if result.is_object() {
                    result
                } else {
                    json!({"result":result})
                };
            }
            Command::Resume { allow_tools } => {
                ensure!(
                    !live.turn.pending.is_empty()
                        && live
                            .turn
                            .pending
                            .iter()
                            .all(|c| c.response["response"].is_object()),
                    "Missing Gemini Live tool results"
                );
                let responses: Vec<_> = live.turn.pending.drain(..).map(|c| c.response).collect();
                send(
                    &mut live.socket,
                    json!({"toolResponse":{"functionResponses":responses}}),
                )
                .await?;
                live.turn.tools_disabled = !allow_tools;
            }
            Command::Finish => return Ok(live.turn.transcripts()),
            Command::Open { .. } | Command::Close => unreachable!(),
        }
        Ok(Event::Ready)
    }
}

#[cfg(test)]
mod tests;
