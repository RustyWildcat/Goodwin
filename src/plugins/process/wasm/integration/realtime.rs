use super::*;
use futures_util::SinkExt;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{
    WebSocketStream, accept_hdr_async, tungstenite::handshake::server::Request as Handshake,
};

type Peer = WebSocketStream<TcpStream>;

#[tokio::test]
async fn gpt_live_chat_uses_text_history_and_reports_quota_without_private_details() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let provider = Process::realtime_fixture(
        dir.path(),
        "gpt-live",
        &format!("http://{}/ws", listener.local_addr().unwrap()),
    )
    .await;
    let server = tokio::spawn(async move {
        for failed in [false, true] {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(tcp).await.unwrap();
            let event = read(&mut socket).await;
            assert_eq!(event["type"], "response.create");
            let response = &event["response"];
            assert_eq!(response["output_modalities"], json!(["text"]));
            assert_eq!(response["instructions"], "Answer briefly.");
            assert_eq!(
                response["input"][0]["content"][0],
                json!({"type":"output_text","text":"Earlier reply"})
            );
            assert_eq!(
                response["input"][1]["content"][0],
                json!({"type":"input_text","text":"Next question"})
            );
            let result = if failed {
                json!({"status":"failed","status_details":{"error":{"code":"insufficient_quota","message":"private detail"}}})
            } else {
                json!({"status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"Answer"}]}]})
            };
            reply(
                &mut socket,
                json!({"type":"response.done","response":result}),
            )
            .await;
        }
    });
    let request = json!({"messages":[{"role":"system","content":"Answer briefly."},{"role":"assistant","content":"Earlier reply"},
        {"role":"user","content":"Next question"}],"max_completion_tokens":100,"selection":{"model":"fixture"}});
    let result: goodwin_plugin::provider::Completion =
        provider.provider(Capability::Chat, &request).await.unwrap();
    assert_eq!(result.message.content.as_deref(), Some("Answer"));
    let error = provider
        .provider::<Value>(Capability::Chat, &request)
        .await
        .unwrap_err();
    assert!(matches!(
        error.find::<goodwin_plugin::provider::ProviderRejection>(),
        Some(goodwin_plugin::provider::ProviderRejection::Quota)
    ));
    server.await.unwrap();
    provider.stop().await;
}

async fn read(peer: &mut Peer) -> Value {
    let frame = peer.next().await.unwrap().unwrap();
    serde_json::from_slice(&frame.into_data()).unwrap()
}

async fn reply(peer: &mut Peer, value: Value) {
    peer.send(Message::binary(serde_json::to_vec(&value).unwrap()))
        .await
        .unwrap();
}

fn audio(pcm: &str) -> Value {
    json!({"inlineData":{"mimeType":"audio/pcm;rate=24000","data":pcm}})
}

async fn rpc(provider: &Process, session: u64, command: Value) -> Result<Value> {
    let request = serde_json::from_value(json!({"session":session, "command":command}))?;
    Ok(serde_json::to_value(provider.realtime(request).await?)?)
}

#[tokio::test]
async fn gemini_shares_setup_discards_interrupted_audio_and_runs_tools() {
    timeout(Duration::from_secs(12), dialogue()).await.unwrap();
}

async fn next(provider: &Process) -> Value {
    loop {
        let event = rpc(provider, 1, json!({"type":"poll"})).await.unwrap();
        if event["type"] != "pending" {
            return event;
        }
    }
}

async fn dialogue() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/ws/live", listener.local_addr().unwrap());
    let (polled, first_poll) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        #[allow(clippy::result_large_err)]
        let mut peer = accept_hdr_async(tcp, |req: &Handshake, response| {
            assert_eq!(req.uri().to_string(), "/ws/live");
            assert_eq!(req.headers()["x-goog-api-key"], "fixture-key");
            Ok(response)
        })
        .await
        .unwrap();
        let config = read(&mut peer).await["setup"].clone();
        assert_eq!(config["model"], "models/gemini-3.8-live");
        assert_eq!(
            config["generationConfig"]["responseModalities"],
            json!(["AUDIO"])
        );
        assert_eq!(
            config["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]["voiceName"],
            "Kore"
        );
        assert_eq!(
            config["realtimeInputConfig"]["automaticActivityDetection"]["disabled"],
            true
        );
        assert_eq!(
            config["tools"][0]["functionDeclarations"][0]["parametersJsonSchema"]["type"],
            "object"
        );
        reply(&mut peer, json!({"setupComplete":{}})).await;
        assert_eq!(
            read(&mut peer).await["clientContent"]["turns"][0]["parts"][0]["text"],
            "Hello"
        );
        // Let the host run a bounded poll before any audio arrives.
        first_poll.await.unwrap();
        reply(
            &mut peer,
            json!({"serverContent":{"modelTurn":{"parts":[audio("AQI=")]}}}),
        )
        .await;
        assert_eq!(
            read(&mut peer).await,
            json!({"realtimeInput":{"activityStart":{}}})
        );
        reply(
            &mut peer,
            json!({"serverContent":{"modelTurn":{"parts":[audio("//8=")]}}}),
        )
        .await;
        reply(
            &mut peer,
            json!({"serverContent":{"interrupted":true,"turnComplete":true}}),
        )
        .await;
        assert_eq!(
            read(&mut peer).await,
            json!({"realtimeInput":{"audio":{"data":"AQI=","mimeType":"audio/pcm;rate=16000"}}})
        );
        assert_eq!(
            read(&mut peer).await,
            json!({"realtimeInput":{"activityEnd":{}}})
        );
        reply(
            &mut peer,
            json!({"serverContent":{"inputTranscription":{"text":"Timer"}}}),
        )
        .await;
        reply(&mut peer, json!({"toolCall":{"functionCalls":[{"id":"a","name":"timer","args":{}},{"name":"timer","args":{}}]}})).await;
        assert_eq!(
            read(&mut peer).await,
            json!({"toolResponse":{"functionResponses":[
            {"id":"a","name":"timer","response":{"ok":true}},
            {"name":"timer","response":{"result":42}}]}})
        );
        reply(
            &mut peer,
            json!({"serverContent":{"outputTranscription":{"text":"Done"},
            "modelTurn":{"parts":[audio("AwQ="),audio("BQY=")]}, "turnComplete":true}}),
        )
        .await;
        reply(
            &mut peer,
            json!({"toolCall":{"functionCalls":[{"id":"late","name":"timer"}]}}),
        )
        .await;
    });

    let dir = tempfile::tempdir().unwrap();
    let provider = Process::realtime_fixture(dir.path(), "gemini-live", &url).await;
    macro_rules! command {
        ($($body:tt)*) => { rpc(&provider, 1, json!({$($body)*})).await.unwrap() };
    }
    command!("type":"open", "model":"models/gemini-3.8-live");
    let configure = json!({"type":"configure","language":"en","voice":"Kore","instructions":"Speak briefly","tools":[
        {"name":"timer","description":"Set timer","parameters":{"type":"object","properties":{},"required":[],"additionalProperties":false}}]});
    rpc(&provider, 1, configure.clone()).await.unwrap();
    rpc(&provider, 9, json!({"type":"close"})).await.unwrap();
    command!("type":"text","text":"Hello");
    assert_eq!(command!("type":"poll")["type"], "pending");
    polled.send(()).unwrap();
    assert_eq!(next(&provider).await, json!({"type":"audio","pcm":"AQI="}));
    assert_eq!(
        command!("type":"interrupt","played_samples":1)["type"],
        "transcript"
    );
    let mut follow_up = configure;
    follow_up["voice"] = Value::Null;
    rpc(&provider, 1, follow_up).await.unwrap();
    command!("type":"audio","pcm":"AQI=");
    command!("type":"commit");
    let event = next(&provider).await;
    assert_eq!(
        event["calls"][0],
        json!({"id":"a","name":"timer","arguments":"{}"})
    );
    let second_id = &event["calls"][1]["id"];
    command!("type":"tool_result","id":"a","result":{"ok":true});
    command!("type":"tool_result","id":second_id,"result":42);
    command!("type":"resume","allow_tools":false);
    assert_eq!(next(&provider).await["pcm"], "AwQ=");
    assert_eq!(next(&provider).await["pcm"], "BQY=");
    assert_eq!(
        command!("type":"poll"),
        json!({"type":"complete","calls":[]})
    );
    assert_eq!(
        command!("type":"finish"),
        json!({"type":"transcript","user":"Timer","assistant":"Done"})
    );
    assert!(rpc(&provider, 1, json!({"type":"poll"})).await.is_err());
    command!("type":"close");
    assert!(rpc(&provider, 1, json!({"type":"poll"})).await.is_err());
    server.await.unwrap();
}

#[tokio::test]
async fn gemini_rejects_malformed_audio_and_unexpected_calls() {
    for message in [
        json!({"serverContent":{"modelTurn":{"parts":[audio("")]}}}),
        json!({"serverContent":{"modelTurn":{"parts":[audio("AA==")]}}}),
        json!({"serverContent":{"modelTurn":{"parts":[audio("invalid!")]}}}),
        json!({"toolCall":{"functionCalls":[]}}),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let provider = Process::realtime_fixture(
            dir.path(),
            "gemini-live",
            &format!("http://{}/ws/live", listener.local_addr().unwrap()),
        )
        .await;
        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut peer = tokio_tungstenite::accept_async(tcp).await.unwrap();
            reply(&mut peer, message).await;
        });
        rpc(&provider, 1, json!({"type":"open","model":"test"}))
            .await
            .unwrap();
        assert!(rpc(&provider, 1, json!({"type":"poll"})).await.is_err());
        provider.stop().await;
        server.await.unwrap();
    }
}

#[tokio::test]
async fn stopping_a_guest_cancels_a_pending_socket_read_and_closes_its_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let process = Process::realtime_fixture(
        dir.path(),
        "gpt-live",
        &format!("http://{}/ws", listener.local_addr().unwrap()),
    )
    .await;
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(tcp).await.unwrap();
        assert_eq!(read(&mut socket).await["type"], "session.update");
        entered.send(()).unwrap();
        // Drop or a close frame are both valid outcomes when stopping the host.
        assert!(
            socket
                .next()
                .await
                .is_none_or(|f| f.is_err() || f.unwrap().is_close())
        );
    });
    rpc(&process, 1, json!({"type":"open","model":"test"}))
        .await
        .unwrap();
    let pending = process.clone();
    let configure = tokio::spawn(async move {
        rpc(
            &pending,
            1,
            json!({"type":"configure","language":"en","tools":[],"instructions":""}),
        )
        .await
    });
    timeout(Duration::from_secs(3), waiting)
        .await
        .unwrap()
        .unwrap();
    timeout(Duration::from_secs(2), process.stop())
        .await
        .unwrap();
    assert!(configure.await.unwrap().is_err());
    timeout(Duration::from_secs(2), server)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn replacing_a_native_realtime_package_keeps_its_settings_and_provider_id() {
    use goodwin_plugin::settings::SettingsData;
    let dir = tempfile::tempdir().unwrap();
    let plugins = crate::plugins::Plugins::new(dir.path(), crate::station::Player::new());
    let id = "qwen-omni-realtime";
    let slot = crate::plugins::store::Store::new(dir.path()).slot(id);
    let package = slot.join("package");
    let data = slot.join("data");
    fs::create_dir_all(package.join("bin")).unwrap();
    fs::create_dir_all(&data).unwrap();
    let mut guest: Value = serde_json::from_str(include_str!(
        "../../../../../plugins/qwen-omni-realtime/manifest.json"
    ))
    .unwrap();
    let mut previous = guest.clone();
    previous.as_object_mut().unwrap().remove("wasmWebSocket");
    previous["nativeProxy"] = true.into();
    previous["target"] = format!("linux-{}", std::env::consts::ARCH).into();
    previous["version"] = "0.1.0".into();
    previous["executable"] = "bin/qwen-omni-realtime".into();
    fs::write(
        package.join("manifest.json"),
        serde_json::to_vec(&previous).unwrap(),
    )
    .unwrap();
    fs::write(package.join("bin/qwen-omni-realtime"), []).unwrap();
    let mut settings = SettingsData::default();
    settings.values.insert(
        "workspace_domain".into(),
        "ws-123.sg.maas.aliyuncs.com".into(),
    );
    settings.secrets.insert("key".into(), "saved-key".into());
    settings.save(&data).unwrap();

    guest["target"] = "wasm32".into();
    guest["executable"] = "bin/qwen-omni-realtime.wasm".into();
    let module = fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("target/wasm-plugins/qwen-omni-realtime.wasm"),
    )
    .unwrap();
    let archive = package_archive(&[
        ("manifest.json", &serde_json::to_vec(&guest).unwrap()),
        ("bin/qwen-omni-realtime.wasm", &module),
    ]);
    assert!(plugins.upload(archive).await.is_ok());
    assert!(plugins.bind_realtime(id).is_some());
    let saved = SettingsData::read(&data).unwrap();
    assert_eq!(saved.values, settings.values);
    assert_eq!(saved.secrets, settings.secrets);
    plugins.shutdown().await;
}
