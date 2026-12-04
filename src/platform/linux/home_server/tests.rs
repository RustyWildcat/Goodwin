use super::*;
use crate::{plugins::Process, station::Player, test_support};
use tokio::net::TcpListener;
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tokio_tungstenite::accept_async;

struct Server {
    listener: TcpListener,
    acceptor: TlsAcceptor,
    ca: String,
    url: String,
}

type Peer = WebSocketStream<TlsStream<TcpStream>>;

impl Server {
    async fn new() -> Self {
        let identity = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![identity.cert.der().clone()],
            rustls::pki_types::PrivatePkcs8KeyDer::from(identity.signing_key.serialize_der())
                .into(),
        )
        .unwrap();
        let listener = test_support::loopback().await;
        let url = format!("wss://{}/", listener.local_addr().unwrap());
        Self {
            listener,
            url,
            ca: identity.cert.pem(),
            acceptor: TlsAcceptor::from(Arc::new(config)),
        }
    }

    async fn client(&self) -> Peer {
        let (tcp, _) = self.listener.accept().await.unwrap();
        accept_async(self.acceptor.accept(tcp).await.unwrap())
            .await
            .unwrap()
    }
}

async fn read(peer: &mut Peer) -> Value {
    let msg = peer.next().await.unwrap().unwrap();
    serde_json::from_str(msg.to_text().unwrap()).unwrap()
}

async fn send(peer: &mut Peer, value: Value) {
    peer.send(Message::text(value.to_string())).await.unwrap();
}

async fn next_voice_frame(peer: &mut Peer) -> Message {
    loop {
        let frame = peer.next().await.unwrap().unwrap();
        if let Message::Text(text) = &frame
            && serde_json::from_str::<Value>(text).unwrap()["type"] == "ping"
        {
            send(peer, json!({"type":"pong"})).await;
            continue;
        }
        return frame;
    }
}

#[tokio::test]
async fn a_delayed_reply_never_reaches_the_next_turn_and_a_sequence_gap_ends_playback() {
    use crate::{realtime::Input, station::PcmStream, voice_core::RecordingGain};
    use tokio::sync::mpsc;

    let server = Server::new().await;
    let endpoint = Endpoint::new(&server.url, &server.ca).unwrap();
    let (link, mut calls) = mpsc::channel(1);
    let transport = async {
        let mut socket = endpoint.connect().await.unwrap();
        for turn in 1..=2 {
            let result =
                voice::serve(&mut socket, turn, calls.recv().await.unwrap(), IO_TIMEOUT).await;
            if turn == 1 {
                result.unwrap();
            } else {
                assert_eq!(result.unwrap_err().to_string(), "Voice reply sequence gap");
            }
        }
    };
    let player = async {
        for turn in 1..=2 {
            let (tx, rx) = mpsc::channel(2);
            tx.send(Input::Audio(vec![turn])).await.unwrap();
            tx.send(Input::Commit).await.unwrap();
            let mut reply = voice::Reply::open(&link, rx, RecordingGain::Fixed(2.0))
                .await
                .unwrap();
            let first = reply.next_pcm().await.unwrap().unwrap();
            assert_eq!(first.data, turn.to_le_bytes());
            if turn == 2 {
                assert!(reply.next_pcm().await.is_err());
            }
        }
    };
    let host = async {
        let mut peer = server.client().await;
        for turn in 1u64..=2 {
            assert_eq!(
                read(&mut peer).await,
                json!({"type":"voice.start","turn":turn})
            );
            send(
                &mut peer,
                json!({"type":"voice.ready","turn":turn,"inputRate":16000,"outputRate":24000}),
            )
            .await;
            let frame = next_voice_frame(&mut peer).await;
            assert_eq!(
                wire::unpack(&frame.into_data()).unwrap(),
                (turn, 0, (2 * turn as i16).to_le_bytes().as_slice())
            );
            let control = async |peer: &mut Peer| {
                serde_json::from_str::<Value>(next_voice_frame(peer).await.to_text().unwrap())
                    .unwrap()
            };
            assert_eq!(
                control(&mut peer).await,
                json!({"type":"voice.commit","turn":turn,"chunks":1})
            );
            assert_eq!(
                control(&mut peer).await,
                json!({"type":"voice.pull","turn":turn})
            );
            if turn == 2 {
                peer.send(Message::binary(wire::packet(1, 1, &[99, 99])))
                    .await
                    .unwrap();
                send(&mut peer, json!({"type":"voice.end","turn":1,"chunks":2})).await;
            }
            peer.send(Message::binary(wire::packet(
                turn,
                0,
                &(turn as i16).to_le_bytes(),
            )))
            .await
            .unwrap();
            if turn == 1 {
                assert_eq!(
                    control(&mut peer).await,
                    json!({"type":"voice.stop","turn":1})
                );
                peer.send(Message::binary(wire::packet(1, 1, &[88, 88])))
                    .await
                    .unwrap();
                send(&mut peer, json!({"type":"voice.stopped","turn":1})).await;
            } else {
                assert_eq!(
                    control(&mut peer).await,
                    json!({"type":"voice.pull","turn":2})
                );
                peer.send(Message::binary(wire::packet(2, 2, &[77, 77])))
                    .await
                    .unwrap();
            }
        }
        // Keep the connection open until the client has read the out-of-sequence frame.
        peer
    };
    timeout(IO_TIMEOUT, async {
        tokio::join!(transport, player, host);
    })
    .await
    .unwrap();
}

async fn inventory(server: &Server) -> (Peer, Value) {
    let mut peer = server.client().await;
    assert_eq!(
        read(&mut peer).await,
        json!({"type":"hello","homeId":"home",
        "credential":"device-secret","features":["inventory",alarm_command::FEATURE,wire::FEATURE],"versions":[1]})
    );
    send(
        &mut peer,
        json!({"type":"welcome","homeId":"home","deviceId":"mini","heartbeatSeconds":1,
        "timeoutSeconds":5,"version":1,"features":["inventory"]}),
    )
    .await;
    let first = read(&mut peer).await;
    assert_eq!(first["type"], "device.inventory");
    assert_eq!(first["revision"], 1);
    assert_eq!(first["actions"][0]["available"], false);
    send(
        &mut peer,
        json!({"type":"inventory.result","revision":1,"applied":true}),
    )
    .await;
    (peer, first["plugins"].clone())
}

#[tokio::test]
async fn saved_pairing_republishes_current_inventory_after_disconnect_and_stops_on_rejection() {
    timeout(Duration::from_secs(15), async {
        let dir = tempfile::tempdir().unwrap();
        let server = Server::new().await;
        let responder = async {
            let mut peer = server.client().await;
            assert_eq!(read(&mut peer).await, json!({"type":"pair","homeId":"home","invite":"one-use"}));
            send(&mut peer, json!({"type":"paired","homeId":"home","deviceId":"mini","credential":"device-secret"})).await;
        };
        let (result, ()) = tokio::join!(pair(dir.path(), &server.url, "home", server.ca.clone(), "one-use"), responder);
        result.unwrap();
        let saved = fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(!saved.contains("one-use"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(dir.path().join(FILE)).unwrap().permissions().mode() & 0o077, 0);
        }
        let plugins = Plugins::new(dir.path(), Player::new());
        let worker_dir = dir.path().to_owned();
        let worker_plugins = plugins.clone();
        let worker = tokio::spawn(async move {
            run(worker_dir, worker_plugins, Player::new(), &HomeConnection::default()).await
        });
        let (mut peer, packages) = inventory(&server).await;
        assert_eq!(packages, json!([]));
        assert_eq!(read(&mut peer).await["type"], "ping");
        drop(peer);
        plugins.mock_provider("fixture", Process::mock(|_| Value::Null));
        let (peer, packages) = inventory(&server).await;
        assert_eq!(packages, json!([{"id":"fixture","version":"1.0.0","state":"ready"}]));
        drop(peer);
        let mut peer = server.client().await;
        assert_eq!(read(&mut peer).await["type"], "hello");
        send(&mut peer, json!({"type":"error","code":"unauthorized"})).await;
        worker.await.unwrap();
    }).await.unwrap();
}

#[tokio::test]
async fn untrusted_server_cannot_redeem_an_invitation_or_replace_an_enrollment() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::new().await;
    let other = Server::new().await;
    fs::write(dir.path().join(FILE), "old enrollment").unwrap();
    let handshake = async {
        let (tcp, _) = timeout(IO_TIMEOUT, server.listener.accept())
            .await
            .unwrap()
            .unwrap();
        assert!(server.acceptor.accept(tcp).await.is_err());
    };
    let (result, ()) = tokio::join!(
        pair(dir.path(), &server.url, "home", other.ca, "one-use"),
        handshake
    );
    assert!(result.is_err());
    assert_eq!(
        fs::read_to_string(dir.path().join(FILE)).unwrap(),
        "old enrollment"
    );
}

#[tokio::test]
async fn rejected_invitation_preserves_the_saved_binding_and_running_worker() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::new().await;
    fs::write(dir.path().join(FILE), "previous binding").unwrap();
    let connection = HomeConnection::default();
    let reload = connection.reload.subscribe();
    let reject = async {
        let mut peer = server.client().await;
        assert_eq!(read(&mut peer).await["type"], "pair");
        send(&mut peer, json!({"type":"error","code":"unauthorized"})).await;
    };
    let (result, ()) = tokio::join!(
        connection.enroll(
            dir.path(),
            &server.url,
            "home",
            server.ca.clone(),
            "expired"
        ),
        reject
    );
    assert!(result.is_err());
    assert!(!reload.has_changed().unwrap());
    assert_eq!(
        fs::read_to_string(dir.path().join(FILE)).unwrap(),
        "previous binding"
    );
}

#[tokio::test]
async fn replayed_invocation_returns_the_saved_result_and_late_permission_stays_silent() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::new().await;
    let endpoint = Endpoint::new(&server.url, &server.ca).unwrap();
    let sink = Arc::default();
    for (id, server_time, expected) in [
        ("one", 1_000, "completed"),
        ("one", 1_000, "completed"),
        ("late", 60_000, "expired"),
    ] {
        let player = Player::recording_to(Arc::clone(&sink));
        let executor = AlarmExecutor::new(dir.path(), "binding", player);
        let invoke = json!({"type":"action.invoke","sessionId":"current",
            "request":alarm_command::AlarmCommand::timer(id.into(),60)});
        let station = async {
            let mut socket = endpoint.connect().await.unwrap();
            assert!(
                executor
                    .receive(&mut socket, "superseded", &invoke)
                    .await
                    .is_err()
            );
            executor
                .receive(&mut socket, "current", &invoke)
                .await
                .unwrap();
        };
        let host = async {
            let mut peer = server.client().await;
            assert_eq!(
                read(&mut peer).await,
                json!({"type":"action.accept","commandId":id})
            );
            send(
                &mut peer,
                json!({"type":"action.permission","sessionId":"current",
                "commandId":id,"serverTimeMs":server_time,"granted":true}),
            )
            .await;
            assert_eq!(
                read(&mut peer).await,
                json!({"type":"action.result","commandId":id,"status":expected})
            );
            send(&mut peer, json!({"type":"result.ack","commandId":id})).await;
        };
        timeout(IO_TIMEOUT, async {
            tokio::join!(station, host);
        })
        .await
        .unwrap();
    }
    assert_eq!(
        sink.lock().unwrap().as_slice(),
        [crate::station::timer_signal()]
    );
}
