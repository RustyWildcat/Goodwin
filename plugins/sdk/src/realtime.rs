//! Stateful voice provider RPC for native plugins. Audio is mono PCM16LE.
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::provider::{FunctionCall, ToolSchema};

pub const METHOD: &str = "provider.realtime";

#[derive(Deserialize, Serialize)]
pub struct Request {
    pub session: u64,
    pub command: Command,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    Open {
        model: String,
    },
    Configure {
        voice: Option<String>,
        instructions: String,
        language: String,
        tools: Vec<Tool>,
    },
    /// Base64 PCM captured at 16 kHz.
    Audio {
        pcm: String,
    },
    Commit,
    Text {
        text: String,
    },
    Poll,
    Interrupt {
        played_samples: u64,
    },
    ToolResult {
        id: String,
        result: Value,
    },
    Resume {
        allow_tools: bool,
    },
    Finish,
    Close,
}

#[derive(Deserialize, Serialize)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub parameters: ToolSchema,
}

#[derive(Deserialize, Serialize)]
pub struct Call {
    pub id: String,
    #[serde(flatten)]
    pub function: FunctionCall,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Ready,
    /// Poll again. An outstanding poll must yield promptly for interruption.
    Pending,
    /// Base64 audio at 24 kHz. Interruption offsets use samples at this rate.
    Audio {
        pcm: String,
    },
    Complete {
        calls: Vec<Call>,
    },
    Transcript {
        user: Option<String>,
        assistant: String,
    },
}
