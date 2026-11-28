use goodwin_error::{Result, ensure};
use goodwin_plugin::realtime::Tool;
use serde_json::{Value, json};

pub(crate) fn base_url(domain: &str) -> Result<String> {
    let domain = domain.trim().to_ascii_lowercase();
    let valid_label = |s: &str| {
        (1..=63).contains(&s.len())
            && !s.starts_with('-')
            && !s.ends_with('-')
            && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    };
    let valid = domain
        .strip_suffix(".maas.aliyuncs.com")
        .and_then(|prefix| prefix.split_once('.'))
        .is_some_and(|(workspace, region)| valid_label(workspace) && valid_label(region));
    ensure!(valid, "Enter the Model Studio Workspace domain");
    Ok(format!("https://{domain}/api-ws/v1"))
}

pub(crate) fn settings(voice: Option<&str>, instructions: &str, tools: &[Tool]) -> Value {
    let tools: Vec<_> = tools
        .iter()
        .map(|tool| {
            json!({
                "type":"function", "function":{
                    "name":tool.name, "description":tool.description, "parameters":tool.parameters
                }
            })
        })
        .collect();
    let mut session = json!({
        "modalities":["text","audio"], "turn_detection":null,
        "input_audio_transcription":{"model":"qwen3-asr-flash-realtime"},
        "instructions":instructions, "tools":tools
    });
    // Model Studio defaults to mono PCM16 at 16 kHz in and 24 kHz out.
    if let Some(voice) = voice {
        session["voice"] = voice.into();
    }
    session
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_keys_are_sent_only_to_model_studio_domains() {
        assert_eq!(
            base_url(" ws-123.ap-southeast-1.maas.aliyuncs.com ").unwrap(),
            "https://ws-123.ap-southeast-1.maas.aliyuncs.com/api-ws/v1"
        );
        for domain in [
            "",
            "evil.test/#.maas.aliyuncs.com",
            "evil.test@foo.sg.maas.aliyuncs.com",
            "foo.sg.maas.aliyuncs.com.evil.test",
            "foo..maas.aliyuncs.com",
        ] {
            assert!(base_url(domain).is_err());
        }
    }
}
