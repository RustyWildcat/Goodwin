use base64::{Engine, engine::general_purpose::STANDARD};
use goodwin_error::{Context, Result, bail, ensure};
use goodwin_plugin::{
    provider::MAX_SPEECH_BYTES,
    realtime::{Call, Command, Event, Request, Tool},
};
use serde_json::json;
use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::mpsc;

use crate::{
    plugins::{Process, VoiceTools},
    station::PcmStream,
    voice_core::{RecordingGain, VoiceRequest},
    wav::PcmAudio,
};

#[derive(Clone)]
pub(crate) struct Endpoint {
    pub process: Process,
    pub revision: u64,
    pub package: Arc<()>,
}
impl Endpoint {
    pub(crate) fn same_connection(&self, other: &Self) -> bool {
        self.revision == other.revision && Arc::ptr_eq(&self.package, &other.package)
    }
    pub(crate) async fn connect(&self, model: &str) -> Result<Session> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let session = Session {
            process: self.process.clone(),
            id: NEXT.fetch_add(1, Ordering::Relaxed),
        };
        session
            .send(Command::Open {
                model: model.into(),
            })
            .await?;
        Ok(session)
    }
}
pub(crate) enum Input {
    Audio(Vec<i16>),
    Commit,
}
pub(crate) enum TurnInput {
    Microphone(mpsc::Receiver<Input>),
    Text(String),
}

pub(crate) struct Session {
    process: Process,
    id: u64,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.process.close_realtime(self.id);
    }
}
impl Session {
    async fn call(&self, command: Command) -> Result<Event> {
        let stage = match &command {
            Command::Open { .. } => "connect",
            Command::Configure { .. } => "configure",
            Command::Audio { .. } | Command::Commit | Command::Text { .. } => "submit",
            Command::Interrupt { .. } => "interrupt",
            _ => "response",
        };
        self.process
            .realtime(Request {
                session: self.id,
                command,
            })
            .await
            .with_context(|| format!("Realtime {stage}"))
    }
    async fn send(&self, command: Command) -> Result<()> {
        ensure!(
            matches!(self.call(command).await?, Event::Ready),
            "Unexpected realtime acknowledgement"
        );
        Ok(())
    }
    pub(crate) async fn configure(
        &self,
        voice: Option<&str>,
        instructions: &str,
        language: &str,
        tools: &VoiceTools,
    ) -> Result<()> {
        let tools = tools
            .definitions()
            .map(|(name, description, parameters)| Tool {
                name: name.into(),
                description: description.into(),
                parameters: parameters.clone(),
            })
            .collect();
        self.send(Command::Configure {
            voice: voice.map(String::from),
            instructions: instructions.into(),
            language: language.into(),
            tools,
        })
        .await
    }
    pub(crate) async fn submit(&self, input: TurnInput, gain: RecordingGain) -> Result<()> {
        match input {
            TurnInput::Text(text) => self.send(Command::Text { text }).await,
            TurnInput::Microphone(mut rx) => {
                let mut peak = 0.0;
                while let Input::Audio(mut samples) =
                    rx.recv().await.context("Recording ended before commit")?
                {
                    peak = gain.prepare_with_peak(&mut samples, peak);
                    for chunk in samples.chunks(16000) {
                        let bytes: Vec<_> = chunk.iter().flat_map(|s| s.to_le_bytes()).collect();
                        self.send(Command::Audio {
                            pcm: STANDARD.encode(bytes),
                        })
                        .await?;
                    }
                }
                self.send(Command::Commit).await
            }
        }
    }
}

pub(crate) struct Reply<'a> {
    session: &'a Session,
    tools: &'a VoiceTools,
    request: &'a VoiceRequest,
    calls: HashSet<String>,
    pending: Vec<Call>,
    received: usize,
    pub transcript: Option<String>,
    pub answer: String,
}
impl<'a> Reply<'a> {
    pub(crate) fn new(
        session: &'a Session,
        tools: &'a VoiceTools,
        request: &'a VoiceRequest,
        transcript: Option<String>,
    ) -> Self {
        Self {
            session,
            tools,
            request,
            calls: HashSet::new(),
            pending: Vec::new(),
            received: 0,
            transcript,
            answer: String::new(),
        }
    }
    async fn transcripts(&mut self, command: Command) -> Result<()> {
        let Event::Transcript { user, assistant } = self.session.call(command).await? else {
            bail!("Missing realtime transcripts")
        };
        if let Some(user) = user {
            self.transcript = Some(user);
        }
        self.answer = assistant;
        Ok(())
    }
    pub(crate) async fn interrupt(&mut self, played_samples: u64) -> Result<()> {
        self.transcripts(Command::Interrupt { played_samples })
            .await
    }
    pub(crate) async fn finish_transcript(&mut self) -> Result<()> {
        self.transcripts(Command::Finish).await
    }
    pub(crate) async fn continue_after_tools(&mut self) -> Result<bool> {
        if self.pending.is_empty() {
            ensure!(self.received > 0, "Empty realtime audio reply");
            return Ok(false);
        }
        let mut clarify = false;
        for call in self.pending.drain(..) {
            self.request
                .check()
                .map_err(|_| goodwin_error::report!("Realtime request cancelled"))?;
            let name = &call.function.name;
            let result = if clarify {
                json!({"error":"clarification_required"})
            } else {
                let value = self.tools.call(name, &call.function.arguments).await;
                self.request.record_tool(name, &value);
                value
            };
            clarify |= result["error"] == "clarification_required";
            self.session
                .send(Command::ToolResult {
                    id: call.id,
                    result,
                })
                .await?;
        }
        self.session
            .send(Command::Resume {
                allow_tools: !clarify && self.calls.len() < 4,
            })
            .await?;
        Ok(true)
    }
}
impl PcmStream for Reply<'_> {
    async fn next_pcm(&mut self) -> Result<Option<PcmAudio>> {
        loop {
            match self.session.call(Command::Poll).await? {
                Event::Audio { pcm } => {
                    let data = STANDARD.decode(pcm)?;
                    self.received += data.len();
                    ensure!(
                        !data.is_empty()
                            && data.len().is_multiple_of(2)
                            && self.received <= MAX_SPEECH_BYTES,
                        "Invalid realtime PCM"
                    );
                    return Ok(Some(PcmAudio {
                        data,
                        sample_rate: 24000,
                        channels: 1,
                    }));
                }
                Event::Complete { calls } => {
                    ensure!(
                        self.calls.len() + calls.len() <= 4,
                        "Too many realtime tool calls"
                    );
                    for call in &calls {
                        ensure!(
                            !call.id.is_empty()
                                && call.id.len() <= 128
                                && self.calls.insert(call.id.clone()),
                            "Invalid or repeated tool call"
                        );
                    }
                    self.pending = calls;
                    return Ok(None);
                }
                Event::Pending => {}
                _ => bail!("Unexpected realtime reply"),
            }
        }
    }
}
