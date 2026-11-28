use super::*;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{
    WebSocketStream, accept_hdr_async, tungstenite::handshake::server::Request as Handshake,
};

type Peer = WebSocketStream<TcpStream>;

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

async fn rpc(provider: &mut Provider, url: &str, session: u64, command: Value) -> Result<Value> {
    let request = serde_json::from_value(json!({"session":session, "command":command}))?;
    let event = provider
        .handle(request, || {
            Ok(Endpoint {
                url: url.into(),
                key: "test-key".into(),
                proxy: None,
            })
        })
        .await?;
    Ok(serde_json::to_value(event)?)
}

#[test]
fn voice_turns_share_setup_and_discard_interrupted_audio_before_running_tools() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            timeout(Duration::from_secs(8), dialogue()).await.unwrap();
        });
}

async fn next(provider: &mut Provider, url: &str) -> Value {
    loop {
        let event = rpc(provider, url, 1, json!({"type":"poll"})).await.unwrap();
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
            assert_eq!(req.headers()["x-goog-api-key"], "test-key");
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
    });

    let mut provider = Provider::default();
    macro_rules! command {
        ($($body:tt)*) => { rpc(&mut provider, &url, 1, json!({$($body)*})).await.unwrap() };
    }
    command!("type":"open", "model":"models/gemini-3.8-live");
    let configure = json!({"type":"configure","language":"en","voice":"Kore","instructions":"Speak briefly","tools":[
        {"name":"timer","description":"Set timer","parameters":{"type":"object","properties":{},"required":[],"additionalProperties":false}}]});
    rpc(&mut provider, &url, 1, configure.clone())
        .await
        .unwrap();
    rpc(&mut provider, &url, 9, json!({"type":"close"}))
        .await
        .unwrap();
    command!("type":"text","text":"Hello");
    assert_eq!(command!("type":"poll")["type"], "pending");
    polled.send(()).unwrap();
    assert_eq!(
        next(&mut provider, &url).await,
        json!({"type":"audio","pcm":"AQI="})
    );
    assert_eq!(
        command!("type":"interrupt","played_samples":1)["type"],
        "transcript"
    );
    let mut follow_up = configure;
    follow_up["voice"] = Value::Null;
    rpc(&mut provider, &url, 1, follow_up).await.unwrap();
    command!("type":"audio","pcm":"AQI=");
    command!("type":"commit");
    let event = next(&mut provider, &url).await;
    assert_eq!(
        event["calls"][0],
        json!({"id":"a","name":"timer","arguments":"{}"})
    );
    let second_id = &event["calls"][1]["id"];
    command!("type":"tool_result","id":"a","result":{"ok":true});
    command!("type":"tool_result","id":second_id,"result":42);
    command!("type":"resume","allow_tools":false);
    assert_eq!(next(&mut provider, &url).await["pcm"], "AwQ=");
    assert_eq!(next(&mut provider, &url).await["pcm"], "BQY=");
    assert_eq!(
        command!("type":"poll"),
        json!({"type":"complete","calls":[]})
    );
    assert_eq!(
        command!("type":"finish"),
        json!({"type":"transcript","user":"Timer","assistant":"Done"})
    );
    command!("type":"close");
    assert!(
        rpc(&mut provider, &url, 1, json!({"type":"poll"}))
            .await
            .is_err()
    );
    server.await.unwrap();
}

#[test]
fn malformed_audio_and_calls_after_clarification_are_rejected() {
    let mut turn = Turn::default();
    for pcm in ["", "AA==", "invalid!"] {
        assert!(
            turn.content(&json!({"modelTurn":{"parts":[audio(pcm)]}}))
                .is_err()
        );
    }
    turn.tools_disabled = true;
    assert!(
        turn.tool_calls(&json!({"functionCalls":[{"id":"a", "name":"timer"}]}))
            .is_err()
    );
}
