#[cfg(any(
    test,
    all(
        target_os = "espidf",
        any(feature = "wasm-plugins", feature = "wake-tflite")
    )
))]
pub(crate) mod catalogs;

use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub(crate) struct UpdateMicrophone {
    pub muted: bool,
}

#[derive(Deserialize)]
pub(crate) struct UpdateSpeakerVolume {
    pub percent: u8,
}

#[derive(Deserialize)]
pub(crate) struct UpdateSystemPrompt {
    pub system_prompt: String,
}

#[cfg(any(not(target_os = "espidf"), feature = "wake-tflite"))]
#[derive(Deserialize)]
pub(crate) struct InstallWakeModel {
    pub(crate) id: String,
    pub(crate) tag: String,
}

#[cfg(any(not(target_os = "espidf"), feature = "wake-tflite"))]
impl InstallWakeModel {
    pub(crate) fn valid(&self) -> bool {
        crate::wake_catalog::valid_model_id(&self.id) && self.tag.len() <= 33
    }
}

#[derive(Deserialize, Serialize)]
pub(crate) struct OperationTicket {
    pub(crate) operation: String,
}

pub(crate) fn normalize_system_prompt(prompt: &str) -> goodwin_error::Result<String> {
    let prompt = prompt.trim().replace("\r\n", "\n").replace('\r', "\n");
    goodwin_error::ensure!(
        prompt.encode_utf16().count() <= 4_000,
        "System prompt exceeds 4,000 UTF-16 code units"
    );
    Ok(prompt)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(target_os = "espidf", allow(dead_code))]
pub enum Source {
    Chat,
    Wake,
    FollowUp,
    ManualTest,
    WakeTest,
    WakeProbe,
    Correction,
    #[cfg(target_os = "espidf")]
    PushToTalk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(target_os = "espidf", allow(dead_code))]
pub enum Stage {
    AwaitingWake,
    AwaitingSpeech,
    Recording,
    Transcribing,
    Thinking,
    Synthesizing,
    Playing,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(target_os = "espidf", allow(dead_code))]
pub enum Failure {
    Cancelled,
    Busy,
    Microphone,
    MicrophoneMuted,
    Model,
    ProviderUnavailable,
    ProviderFailed,
    ProviderAuthentication,
    ProviderAccess,
    ProviderQuota,
    ProviderRateLimit,
    ProviderModel,
    ProviderConfiguration,
    ChatInterrupted,
    Playback,
    NoSpeech,
    NoWake,
}

#[derive(Clone, Copy, Serialize)]
pub struct Timing {
    pub(crate) stage: Stage,
    pub(crate) ms: u64,
}

#[derive(Clone, Serialize)]
pub struct Report {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) request_id: Option<u64>,
    pub(crate) source: Source,
    pub(crate) stage: Stage,
    pub(crate) timings: Vec<Timing>,
    pub(crate) error: Option<Failure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) message_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) chat_test: Option<ChatTest>,
    #[serde(skip)]
    #[cfg(not(target_os = "espidf"))]
    pub(crate) tested_configuration: Option<[u8; 32]>,
}

#[derive(Deserialize)]
pub(crate) struct CancelVoice {
    pub(crate) request_id: u64,
}

impl Report {
    pub(crate) fn record_timing(&mut self, elapsed: std::time::Duration) {
        self.timings.push(Timing {
            stage: self.stage,
            ms: elapsed.as_millis() as u64,
        });
    }
}

#[derive(Clone, Serialize)]
pub(crate) struct ChatTest {
    pub(crate) model: VoiceModel,
    pub(crate) answered: bool,
}

#[derive(Clone, Serialize)]
pub(crate) struct VoiceModel {
    pub(crate) provider: String,
    pub(crate) model: Option<String>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(target_os = "espidf", allow(dead_code))]
pub(crate) enum PlaybackMode {
    Streaming,
    Buffered,
    Announcement,
}

#[derive(Clone, Serialize)]
pub(crate) struct VoiceDetails {
    #[cfg(not(target_os = "espidf"))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) home_server: Option<String>,
    #[cfg(not(target_os = "espidf"))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) realtime: Option<VoiceModel>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) actions: Vec<ToolStep>,
    pub(crate) started_at_ms: u64,
    pub(crate) transcription: VoiceModel,
    pub(crate) chat: VoiceModel,
    pub(crate) speech: VoiceModel,
    pub(crate) transcript: Option<String>,
    pub(crate) answer: Option<String>,
    pub(crate) playback: Option<PlaybackMode>,
    pub(crate) error_stage: Option<Stage>,
}

#[derive(Clone, Serialize)]
pub(crate) struct ToolStep {
    pub(crate) tool: String,
    pub(crate) status: String,
    pub(crate) failed: bool,
}

#[derive(Deserialize)]
pub(crate) struct Correction {
    pub(crate) request_id: u64,
    pub(crate) text: String,
}

impl Correction {
    pub(crate) fn valid(&self) -> bool {
        !self.text.trim().is_empty() && self.text.len() <= 4096
    }
}

#[derive(Clone, Serialize)]
pub(crate) struct VoiceReport {
    #[serde(flatten)]
    pub(crate) report: Report,
    #[serde(flatten)]
    pub(crate) details: VoiceDetails,
}

// Panel diagnostics share the messages' sequence, but never enter a provider's chat context.
#[derive(Clone, Default, Serialize)]
#[serde(transparent)]
pub(crate) struct ConversationEvents(std::collections::VecDeque<SystemMessage>);

#[derive(Clone, Serialize)]
struct SystemMessage {
    id: u64,
    #[serde(flatten)]
    report: Report,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    actions: Vec<ToolStep>,
    #[serde(skip_serializing_if = "Option::is_none")]
    transcript: Option<String>,
}

impl ConversationEvents {
    pub(crate) fn record(
        &mut self,
        next_id: &mut u64,
        started_after: u64,
        report: &Report,
        voice: Option<&VoiceDetails>,
    ) {
        if report.source == Source::WakeProbe {
            return;
        }
        // A failure before a user message was added can still have a recognized transcript.
        let transcript = voice
            .filter(|_| *next_id == started_after)
            .and_then(|v| v.transcript.clone());
        *next_id += 1;
        if self.0.len() == 8 {
            self.0.pop_front();
        }
        let mut report = report.clone();
        if let Some(stage) = voice.and_then(|v| v.error_stage) {
            report.stage = stage;
        }
        self.0.push_back(SystemMessage {
            id: *next_id,
            report,
            transcript,
            actions: voice.map(|v| v.actions.clone()).unwrap_or_default(),
        });
    }
}

#[derive(Clone, Serialize)]
pub struct Message {
    pub(crate) id: u64,
    pub(crate) role: &'static str,
    pub(crate) text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<Failure>,
}

pub(crate) fn recent_chat<'a>(newest_first: impl Iterator<Item = &'a Message>) -> Vec<Message> {
    newest_first
        .filter(|message| message.role != "assistant" || message.error.is_none())
        .take(12)
        .cloned()
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) struct AccessState {
    pub protected: bool,
    pub authorized: bool,
    pub setup_required: bool,
}

#[derive(Deserialize)]
pub(crate) struct SetupPassword {
    pub password: String,
    pub confirmation: String,
}

#[derive(Deserialize)]
pub(crate) struct Login {
    pub password: String,
}

#[derive(Deserialize)]
pub(crate) struct Chat {
    pub message: String,
    #[serde(default)]
    pub test: bool,
}

impl Chat {
    pub(crate) fn into_message(self) -> Option<String> {
        let message = self.message.trim();
        (!message.is_empty() && message.len() <= 8_000 && message.chars().count() <= 2_000)
            .then(|| message.to_owned())
    }
}

pub(crate) const SESSION_DURATION: std::time::Duration =
    std::time::Duration::from_secs(30 * 24 * 60 * 60);

pub(crate) fn session_token(header: &str) -> Option<&str> {
    header
        .split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find_map(|(key, value)| (key == "goodwin_session").then_some(value))
}

pub(crate) fn session_cookie(token: &str, age: u64) -> String {
    format!("goodwin_session={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}")
}

include!("../shared/panel_origin.rs");

pub(crate) const PAGE_PATHS: &[&str] = &[
    "/",
    "/chat",
    "/voice",
    "/profiles",
    #[cfg(not(target_os = "espidf"))]
    "/setup",
    #[cfg(not(target_os = "espidf"))]
    "/station",
    "/settings",
    "/settings/activation",
    "/settings/assistant",
    "/settings/sound",
    "/settings/diagnostics",
    #[cfg(not(target_os = "espidf"))]
    "/settings/home-server",
    "/settings/panel",
    #[cfg(any(
        target_os = "espidf",
        all(target_os = "linux", goodwin_model = "mini3")
    ))]
    "/settings/network",
    "/settings/update",
    #[cfg(not(target_os = "espidf"))]
    "/plugins",
];

include!("../shared/panel_assets.rs");
include!("../shared/password_inputs.rs");
