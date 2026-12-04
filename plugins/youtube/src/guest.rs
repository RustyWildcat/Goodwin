mod innertube;

use goodwin_plugin::{
    Plugin, ToolCall,
    audio::Layer,
    error::Result,
    services::{AudioRequest, AudioStatus, guest},
};
use serde::Deserialize;
use serde_json::{Value, json};

const MUSIC: Layer = Layer::Music;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Play {
    query: Option<String>,
    url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Pause,
    Resume,
    Stop,
    Status,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    action: Action,
}

enum Pending {
    Search(String),
    Resolve { id: String, authenticated: bool },
    Start(innertube::Track, u8),
}

#[derive(Default)]
struct YouTube {
    pending: Option<Pending>,
    title: Option<String>,
    failure: Option<&'static str>,
    pause_when_ready: bool,
    schedule_tick: bool,
}

impl Plugin for YouTube {
    fn supports_chat_tools(&self) -> bool {
        true
    }

    fn registration(&self) -> Value {
        json!({
            "apiVersion": 1,
            "tools": [{
                "name": "play",
                "description": "Play a single track on the speaker when the user asks for YouTube or YouTube Music. Pass either the track and artist as query or a direct YouTube video URL. If starting is returned, say the track is loading. Use control with status when asked whether playback started.",
                "parameters": {
                    "type": "object", "additionalProperties": false,
                    "properties": {
                        "query": {"type": "string", "description": "Artist and track title", "maxLength": 300},
                        "url": {"type": "string", "description": "Direct HTTPS YouTube video URL", "maxLength": 2048}
                    },
                    "required": []
                }
            }, {
                "name": "control",
                "description": "Pause, resume, stop or check the current status of YouTube playback on the speaker. Only say it is playing when the status is playing.",
                "parameters": {
                    "type": "object", "additionalProperties": false, "required": ["action"],
                    "properties": {"action": {"type": "string", "enum": ["pause", "resume", "stop", "status"]}}
                }
            }]
        })
    }

    fn tool(&mut self, call: ToolCall) -> Result<Value> {
        let reply = match call.name.as_str() {
            "play" => self.play(call.arguments),
            "control" => serde_json::from_value::<Control>(call.arguments)
                .map_err(|_| "invalid_arguments")
                .and_then(|control| {
                    self.control(control.action)
                        .map_err(|_| "audio_unavailable")
                }),
            _ => Err("unknown_tool"),
        };
        Ok(reply.unwrap_or_else(|error| json!({"error": error})))
    }

    fn take_tick_delay_ms(&mut self) -> Option<u64> {
        std::mem::take(&mut self.schedule_tick).then_some(25)
    }

    fn tick(&mut self) -> Result<()> {
        let Some(pending) = self.pending.take() else {
            return Ok(());
        };
        match pending {
            Pending::Search(query) => match innertube::search(&query) {
                Ok(id) => {
                    self.pending = Some(Pending::Resolve {
                        id,
                        authenticated: false,
                    })
                }
                Err(error) => self.failure = Some(error),
            },
            Pending::Resolve { id, authenticated } => {
                match innertube::resolve(&id, authenticated) {
                    Ok(track) => self.start(track, 20),
                    Err("no_audio_stream" | "login_required") if !authenticated => {
                        self.pending = Some(Pending::Resolve {
                            id,
                            authenticated: true,
                        });
                    }
                    Err(error) => self.failure = Some(error),
                }
            }
            Pending::Start(track, retries) => self.start(track, retries),
        }
        self.schedule_tick = self.pending.is_some();
        Ok(())
    }
}

impl YouTube {
    fn play(&mut self, arguments: Value) -> std::result::Result<Value, &'static str> {
        let pending = match serde_json::from_value::<Play>(arguments) {
            Ok(Play {
                query: Some(query),
                url: None,
            }) if valid_input(&query, 300) => Pending::Search(query.trim().into()),
            Ok(Play {
                query: None,
                url: Some(url),
            }) if valid_input(&url, 2048) => {
                let id = innertube::video_id(url.trim()).ok_or("invalid_video_url")?;
                Pending::Resolve {
                    id: id.into(),
                    authenticated: false,
                }
            }
            _ => return Err("invalid_arguments"),
        };
        guest::audio(AudioRequest::Stop { layer: MUSIC }, &[]).map_err(|_| "audio_unavailable")?;
        self.pending = Some(pending);
        self.schedule_tick = true;
        self.title = None;
        self.failure = None;
        self.pause_when_ready = false;
        Ok(json!({"status": AudioStatus::Starting}))
    }

    fn start(&mut self, track: innertube::Track, retries: u8) {
        let result = guest::audio(
            AudioRequest::PlayWebm {
                layer: MUSIC,
                url: track.url.clone(),
                user_agent: track.user_agent.into(),
            },
            &[],
        );
        match result {
            Ok(AudioStatus::Starting) => {
                self.title = track.title;
                if self.pause_when_ready {
                    let _ = guest::audio(
                        AudioRequest::Pause {
                            layer: MUSIC,
                            paused: true,
                        },
                        &[],
                    );
                }
            }
            Ok(AudioStatus::Busy) if retries > 0 => {
                self.pending = Some(Pending::Start(track, retries - 1))
            }
            Ok(AudioStatus::Busy) => self.failure = Some("music_layer_busy"),
            _ => self.failure = Some("audio_unavailable"),
        }
    }

    fn control(&mut self, action: Action) -> Result<Value> {
        let request = match action {
            Action::Stop => {
                self.pending = None;
                self.failure = None;
                self.title = None;
                AudioRequest::Stop { layer: MUSIC }
            }
            _ if self.pending.is_some() => {
                match action {
                    Action::Pause => self.pause_when_ready = true,
                    Action::Resume => self.pause_when_ready = false,
                    _ => {}
                }
                return Ok(
                    json!({"status": if self.pause_when_ready { AudioStatus::Paused } else { AudioStatus::Starting }}),
                );
            }
            _ if self.failure.is_some() => {
                return Ok(json!({"status": AudioStatus::Failed, "error": self.failure}));
            }
            Action::Pause => AudioRequest::Pause {
                layer: MUSIC,
                paused: true,
            },
            Action::Resume => AudioRequest::Pause {
                layer: MUSIC,
                paused: false,
            },
            Action::Status => AudioRequest::Status { layer: MUSIC },
        };
        let status = guest::audio(request, &[])?;
        Ok(json!({"status": status, "title": self.title}))
    }
}

fn valid_input(input: &str, limit: usize) -> bool {
    !input.trim().is_empty()
        && input.chars().count() <= limit
        && !input.chars().any(char::is_control)
}

fn open() -> Result<YouTube> {
    Ok(YouTube::default())
}

goodwin_plugin::wasm_plugin!(YouTube, open);
