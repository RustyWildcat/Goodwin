use std::{sync::Arc, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{SinkExt, StreamExt};
use goodwin_gpt_live::RealtimeApi;
use serde_json::{Value, json};
use tokio::{
    net::TcpStream,
    sync::oneshot,
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    WebSocketStream, accept_hdr_async,
    tungstenite::{Message, handshake::server::Request},
};

use super::{Player, TestSink};
use crate::{
    app::{App, Source, Stage},
    assistant::{AssistantSettings, Engine as VoiceEngine, RealtimeSettings},
    config::{Access, Config, Settings},
    plugins::Process,
    station::capture::{Detector, VAD_SAMPLES},
    test_support::loopback,
    voice_core::END_SILENCE,
};

async fn receive(socket: &mut WebSocketStream<TcpStream>) -> Value {
    let frame = socket.next().await.unwrap().unwrap().into_text().unwrap();
    serde_json::from_str(&frame).unwrap()
}

async fn send(socket: &mut WebSocketStream<TcpStream>, event: Value) {
    socket.send(Message::text(event.to_string())).await.unwrap();
}

fn feed(detector: &mut Detector, app: &Arc<App>, sample: i16, count: usize) {
    for _ in 0..count {
        detector.push_sample(sample, app);
    }
}

#[tokio::test]
async fn live_audio_starts_before_commit_plays_before_done_and_reuses_the_socket_until_mute() {
    timeout(
        Duration::from_secs(12),
        exercise_live_dialogue(RealtimeApi::OpenAi),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn elevenlabs_streams_a_microphone_turn_and_resumes_after_a_tool_call() {
    timeout(
        Duration::from_secs(12),
        exercise_live_dialogue(RealtimeApi::ElevenLabs),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn qwen_streams_native_capture_audio_runs_tools_and_reuses_the_workspace_session() {
    timeout(
        Duration::from_secs(12),
        exercise_live_dialogue(RealtimeApi::Qwen),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn speaking_over_generation_cancels_and_truncates_before_the_next_question() {
    timeout(
        Duration::from_secs(10),
        interrupt_reply(RealtimeApi::OpenAi, ServerState::Generating),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn speaking_over_buffered_audio_truncates_an_already_completed_response() {
    timeout(
        Duration::from_secs(10),
        interrupt_reply(RealtimeApi::OpenAi, ServerState::Draining),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn server_completion_racing_with_cancel_keeps_the_session_usable() {
    timeout(
        Duration::from_secs(10),
        interrupt_reply(RealtimeApi::OpenAi, ServerState::Racing),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn qwen_cancels_generation_and_discards_in_flight_audio_before_the_follow_up() {
    timeout(
        Duration::from_secs(10),
        interrupt_reply(RealtimeApi::Qwen, ServerState::Generating),
    )
    .await
    .unwrap();
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ServerState {
    Generating,
    Draining,
    Racing,
}

fn tone(sample: usize, hz: f32, rate: f32) -> i16 {
    (3000.0 * (std::f32::consts::TAU * sample as f32 * hz / rate).sin()) as i16
}

async fn interrupt_reply(api: RealtimeApi, server_state: ServerState) {
    let listener = loopback().await;
    let (_dir, sink, app) =
        live_station(format!("http://{}/v1", listener.local_addr().unwrap()), api).await;
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        let (audio_event, transcript_event) = output_events(api);
        if api == RealtimeApi::Qwen {
            send(&mut ws, json!({"type":"session.created"})).await;
        }
        let pcm: Vec<_> = (0..11520)
            .flat_map(|i| tone(i, 250., 24000.).to_le_bytes())
            .collect();
        for turn in 0..2 {
            assert_eq!(receive(&mut ws).await["type"], "session.update");
            send(&mut ws, json!({"type":"session.updated"})).await;
            let first = receive(&mut ws).await;
            assert_eq!(first["type"], "input_audio_buffer.append");
            if turn == 1 {
                let onset = STANDARD.decode(first["audio"].as_str().unwrap()).unwrap();
                let width = if api == RealtimeApi::Qwen { 2 } else { 3 };
                assert!(onset.len() >= 1920 * width);
                let second = if api == RealtimeApi::Qwen { 2 } else { 4 };
                assert_eq!(
                    i16::from_le_bytes([onset[second], onset[second + 1]]),
                    tone(1, 610., 16000.)
                );
            }
            loop {
                let event = receive(&mut ws).await;
                if event["type"] == "input_audio_buffer.commit" {
                    break;
                }
                assert_eq!(event["type"], "input_audio_buffer.append");
            }
            if api == RealtimeApi::Qwen {
                send(
                    &mut ws,
                    json!({"type":"input_audio_buffer.committed","item_id":"user"}),
                )
                .await;
                send(&mut ws, json!({"type":"conversation.item.input_audio_transcription.completed","item_id":"user","transcript":"Вопрос"})).await;
            }
            assert_eq!(receive(&mut ws).await["type"], "response.create");
            let delta = |data: &[u8]| json!({"type":audio_event,"response_id":"resp","item_id":"assistant-item","content_index":0,"delta":STANDARD.encode(data)});
            let done = json!({"type":"response.done","response":{"id":"resp","status":"completed","output":[]}});
            if turn == 1 {
                send(&mut ws, delta(&[42, 0])).await;
                send(
                    &mut ws,
                    json!({"type":transcript_event,"transcript":"Новый ответ"}),
                )
                .await;
                send(&mut ws, done).await;
                break;
            }
            send(&mut ws, delta(&pcm)).await;
            if server_state == ServerState::Draining {
                send(&mut ws, json!({"type":"response.output_audio_transcript.done","transcript":"Непрослушанный ответ"})).await;
                send(&mut ws, done).await;
            } else {
                let cancel = receive(&mut ws).await;
                assert_eq!(cancel["type"], "response.cancel");
                if api == RealtimeApi::Qwen {
                    assert!(cancel.get("response_id").is_none());
                } else {
                    assert_eq!(cancel["response_id"], "resp");
                }
                // These bytes and text were in flight when the microphone interrupted.
                send(&mut ws, delta(&[99, 0])).await;
                if server_state == ServerState::Racing {
                    send(&mut ws, done).await;
                    send(&mut ws, json!({"type":"error","error":{"code":"response_cancel_not_active","event_id":cancel["event_id"]}})).await;
                } else {
                    send(&mut ws, json!({"type":"response.done","response":{"id":"resp","status":"cancelled","output":[]}})).await;
                }
            }
            if api == RealtimeApi::Qwen {
                continue;
            }
            let truncate = receive(&mut ws).await;
            assert_eq!(truncate["type"], "conversation.item.truncate");
            assert_eq!(truncate["item_id"], "assistant-item");
            assert_eq!(truncate["content_index"], 0);
            assert!((1..480).contains(&truncate["audio_end_ms"].as_u64().unwrap()));
            send(&mut ws,json!({"type":"conversation.item.truncated","item_id":"assistant-item","content_index":0})).await;
        }
    });
    app.start(Source::Wake).unwrap();
    let mut detector = Detector::new(None);
    feed(&mut detector, &app, 1000, VAD_SAMPLES * 4);
    feed(&mut detector, &app, 0, END_SILENCE);
    while sink.lock().unwrap().is_empty() {
        sleep(Duration::from_millis(2)).await;
    }
    sleep(Duration::from_millis(10)).await;
    for i in 0..VAD_SAMPLES * 8 {
        detector.push_sample(-tone(i + 7, 250., 16000.) / 2, &app);
    }
    assert_eq!(app.active().unwrap().stage, Stage::Playing);
    for i in 0..VAD_SAMPLES * 8 {
        detector.push_sample(tone(i, 610., 16000.), &app);
    }
    assert_eq!(app.active().unwrap().stage, Stage::Recording);
    feed(&mut detector, &app, 0, END_SILENCE);
    server.await.unwrap();
    while app.active().unwrap().stage != Stage::AwaitingSpeech {
        sleep(Duration::from_millis(5)).await;
    }
    let state = serde_json::to_value(app.snapshot()).unwrap();
    assert_eq!(state["last_voice"]["answer"], "Новый ответ");
    assert!(!state["messages"].to_string().contains("Непрослушанный"));
    let sink = sink.lock().unwrap();
    assert_eq!(sink.len(), 2);
    assert_eq!(sink[1], [42, 0]);
}

async fn exercise_live_dialogue(api: RealtimeApi) {
    let listener = loopback().await;
    let path = match api {
        RealtimeApi::OpenAi => "/v1",
        RealtimeApi::ElevenLabs => "/v1/convai",
        RealtimeApi::Qwen => "/api-ws/v1",
    };
    let base = format!("http://{}{path}", listener.local_addr().unwrap());
    let (heard, first_input) = oneshot::channel();
    let (played, first_playback) = oneshot::channel();
    let (resumed, follow_up_input) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        #[allow(clippy::result_large_err)] // Tungstenite defines the callback's response type.
        let mut socket = accept_hdr_async(tcp, |req: &Request, response| {
            match api {
                RealtimeApi::OpenAi => {
                    assert_eq!(req.uri().to_string(), "/v1/realtime?model=gpt-realtime");
                    assert_eq!(req.headers()["authorization"], "Bearer fixture-key");
                }
                RealtimeApi::ElevenLabs => {
                    assert_eq!(
                        req.uri().to_string(),
                        "/v1/convai/realtime?model=eleven_realtime_v1_max"
                    );
                    assert_eq!(req.headers()["xi-api-key"], "fixture-key");
                    assert!(!req.headers().contains_key("authorization"));
                }
                RealtimeApi::Qwen => {
                    assert_eq!(
                        req.uri().to_string(),
                        "/api-ws/v1/realtime?model=qwen3.8-omni-flash-realtime"
                    );
                    assert_eq!(req.headers()["authorization"], "Bearer fixture-key");
                }
            }
            Ok(response)
        })
        .await
        .unwrap();
        if api == RealtimeApi::Qwen {
            send(&mut socket, json!({"type":"session.created"})).await;
        }
        let update = receive(&mut socket).await;
        let audio = &update["session"]["audio"];
        match api {
            RealtimeApi::OpenAi => assert_eq!(audio["output"]["voice"], "marin"),
            RealtimeApi::ElevenLabs => {
                assert_eq!(
                    audio["output"],
                    json!({"voice":"brian","format":{"type":"audio/pcm"}})
                );
                assert!(audio["input"]["transcription"]["language"].is_string());
                assert!(audio["input"]["transcription"].get("model").is_none());
                send(&mut socket, json!({"type":"conversation.created"})).await;
            }
            RealtimeApi::Qwen => {
                let session = &update["session"];
                assert_eq!(session["modalities"], json!(["text", "audio"]));
                assert_eq!(session["voice"], "Tina");
                assert_eq!(session.get("turn_detection"), Some(&Value::Null));
                assert_eq!(
                    session["input_audio_transcription"]["model"],
                    "qwen3-asr-flash-realtime"
                );
                assert!(
                    session["tools"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|tool| tool["function"]["name"] == "probe__example")
                );
            }
        }
        if api != RealtimeApi::Qwen {
            assert_eq!(audio["input"]["turn_detection"], Value::Null);
            assert_eq!(audio["input"]["format"]["rate"], 24000);
        }
        send(&mut socket, json!({"type":"session.updated"})).await;
        let chunk = receive(&mut socket).await;
        assert_eq!(chunk["type"], "input_audio_buffer.append");
        let pcm = STANDARD.decode(chunk["audio"].as_str().unwrap()).unwrap();
        let bytes_per_frame = if api == RealtimeApi::Qwen { 2 } else { 3 };
        assert_eq!(pcm.len(), VAD_SAMPLES * bytes_per_frame);
        assert!(
            pcm.as_chunks::<2>()
                .0
                .iter()
                .all(|s| *s == 1024i16.to_le_bytes())
        );
        heard.send(()).unwrap();
        loop {
            let event = receive(&mut socket).await;
            if event["type"] == "input_audio_buffer.commit" {
                break;
            }
            assert_eq!(event["type"], "input_audio_buffer.append");
        }
        send(
            &mut socket,
            json!({"type":"input_audio_buffer.committed","item_id":"item-1"}),
        )
        .await;
        assert_eq!(receive(&mut socket).await["type"], "response.create");
        if api == RealtimeApi::ElevenLabs {
            send(
                &mut socket,
                json!({"type":"error","error":{"code":"conversation_already_has_active_response"}}),
            )
            .await;
        }
        send(
            &mut socket,
            json!({"type":"response.done","response":{"status":"completed","output":[{
                "type":"function_call","name":"probe__example","call_id":"call1","arguments":"{}"
            }]}}),
        )
        .await;
        let output = receive(&mut socket).await;
        assert_eq!(output["item"]["call_id"], "call1");
        assert_eq!(output["item"]["output"], r#"{"status":"done"}"#);
        assert_eq!(receive(&mut socket).await["type"], "response.create");
        let (audio_event, transcript_event) = output_events(api);
        send(
            &mut socket,
            json!({"type":audio_event,"response_id":"reply","item_id":"answer","content_index":0,"delta":STANDARD.encode([1,2])}),
        )
        .await;
        first_playback.await.unwrap();
        send(
            &mut socket,
            json!({"type":audio_event,"response_id":"reply","item_id":"answer","content_index":0,"delta":STANDARD.encode([3,4])}),
        )
        .await;
        send(
            &mut socket,
            json!({"type":transcript_event,"transcript":"Ответ"}),
        )
        .await;
        send(
            &mut socket,
            json!({"type":"response.done","response":{"status":"completed","output":[]}}),
        )
        .await;
        send(&mut socket,json!({"type":"conversation.item.input_audio_transcription.completed","item_id":"item-1","transcript":"Вопрос"})).await;
        assert_eq!(receive(&mut socket).await["type"], "session.update");
        send(&mut socket, json!({"type":"session.updated"})).await;
        assert_eq!(
            receive(&mut socket).await["type"],
            "input_audio_buffer.append"
        );
        resumed.send(()).unwrap();
        while let Some(Ok(frame)) = socket.next().await {
            if frame.is_close() {
                break;
            }
            assert_eq!(
                serde_json::from_str::<Value>(frame.to_text().unwrap()).unwrap()["type"],
                "input_audio_buffer.append"
            );
        }
    });
    let (_dir, sink, app) = live_station(base, api).await;
    app.start(Source::Wake).unwrap();
    let mut detector = Detector::new(None);
    feed(&mut detector, &app, 1024, VAD_SAMPLES);
    first_input.await.unwrap();
    assert_eq!(app.active().unwrap().stage, Stage::Recording);
    feed(&mut detector, &app, 1024, VAD_SAMPLES * 4);
    feed(&mut detector, &app, 0, END_SILENCE);
    while sink.lock().unwrap().is_empty() {
        sleep(Duration::from_millis(5)).await
    }
    assert_eq!(app.active().unwrap().stage, Stage::Playing);
    played.send(()).unwrap();
    while app.active().unwrap().stage != Stage::AwaitingSpeech {
        sleep(Duration::from_millis(5)).await
    }
    assert_eq!(*sink.lock().unwrap(), [vec![1, 2], vec![3, 4]]);
    let state = serde_json::to_value(app.snapshot()).unwrap();
    assert_eq!(state["last_voice"]["transcript"], "Вопрос");
    assert_eq!(state["last_voice"]["answer"], "Ответ");
    assert_eq!(state["last_voice"]["actions"][0]["tool"], "probe__example");
    sleep(Duration::from_millis(130)).await;
    feed(&mut detector, &app, 1024, VAD_SAMPLES * 6);
    follow_up_input.await.unwrap();
    app.set_microphone_muted(true).unwrap();
    assert!(app.active().is_none());
    server.await.unwrap();
}

fn output_events(api: RealtimeApi) -> (&'static str, &'static str) {
    if api == RealtimeApi::Qwen {
        ("response.audio.delta", "response.audio_transcript.done")
    } else {
        (
            "response.output_audio.delta",
            "response.output_audio_transcript.done",
        )
    }
}

async fn live_station(base: String, api: RealtimeApi) -> (tempfile::TempDir, TestSink, Arc<App>) {
    let dir = tempfile::tempdir().unwrap();
    let sink = TestSink::default();
    let app = App::new(
        dir.path().into(),
        Config {
            access: Access::Open,
            settings: Settings::default(),
            system_prompt: "Test assistant".into(),
        },
        Player::recording_to(sink.clone()),
        1.0,
    );
    let service = Arc::new(tokio::sync::Mutex::new(
        goodwin_gpt_live::Provider::default(),
    ));
    let base: Arc<str> = base.into();
    let process = Process::mock_async_rpc(move |method, params| {
        let service = service.clone();
        let base = base.clone();
        let endpoint = move || {
            Ok(goodwin_gpt_live::Endpoint {
                api,
                base_url: base.to_string(),
                key: "fixture-key".into(),
                proxy: None,
            })
        };
        async move {
            assert_eq!(method, goodwin_plugin::realtime::METHOD);
            let event = service
                .lock()
                .await
                .handle(serde_json::from_value(params)?, endpoint)
                .await?;
            Ok(serde_json::to_value(event)?)
        }
    });
    let (provider, model, voice) = match api {
        RealtimeApi::OpenAi => ("gpt-live", "gpt-realtime", "marin"),
        RealtimeApi::ElevenLabs => ("elevenlabs-live", "eleven_realtime_v1_max", "brian"),
        RealtimeApi::Qwen => ("qwen-omni-realtime", "qwen3.8-omni-flash-realtime", "Tina"),
    };
    app.plugins.mock_plugin(
        provider,
        process,
        json!({"apiVersion":1, "realtimeVoice":true}),
    );
    app.plugins.mock_plugin("probe",Process::mock(|_| json!({"status":"done"})), json!({"apiVersion":1,"tools":[{
        "name":"example","description":"Fixture","parameters":{"type":"object","properties":{},"required":[],"additionalProperties":false}
    }]}));
    app.configuration()
        .update_settings(Settings {
            assistant: AssistantSettings {
                engine: VoiceEngine::Realtime,
                realtime: Some(RealtimeSettings {
                    provider: provider.into(),
                    model: model.into(),
                    voice: voice.into(),
                }),
                ..Default::default()
            },
            transcription_gain: Some(1.0),
            ..Default::default()
        })
        .unwrap();
    app.set_model(true, None);
    assert!(app.microphone_connected(&app.microphone_mute()));
    (dir, sink, app)
}
