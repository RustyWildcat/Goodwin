use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const FEATURE: &str = "alarm-v1";
pub const ACTION: &str = "goodwin.audio.play_alarm";

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlarmCommand {
    pub command_id: String,
    pub expires_at: i64,
    pub action: String,
    pub version: u32,
    pub instance: String,
    pub target: String,
    pub args: Value,
}

impl AlarmCommand {
    pub fn timer(command_id: String, expires_at: i64) -> Self {
        Self {
            command_id,
            expires_at,
            action: ACTION.into(),
            version: 1,
            instance: "core".into(),
            target: "speaker".into(),
            args: json!({"sound":"timer"}),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Completed,
    Unknown,
    Expired,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Unknown => "unknown",
            Self::Expired => "expired",
        }
    }
}
