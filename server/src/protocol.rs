use std::{collections::HashSet, path::Path, sync::Arc, time::Duration};

use axum::extract::ws::{Message, WebSocket as Socket};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::StreamExt;
use goodwin_error::{Context, Result, bail, ensure};
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use rustls::{
    ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    sync::Semaphore,
    time::{Instant, timeout, timeout_at},
};
use tokio_rustls::TlsAcceptor;

use crate::alarm_command::{FEATURE, Outcome};
use crate::cascade::VoiceWorker;
use crate::directory::{Directory, LEASE_SECONDS, Session, now};
mod voice;

pub(super) const FRAME_BYTES: usize = 32 * 1024;
const HANDSHAKE: Duration = Duration::from_secs(8);
const LEASE: Duration = Duration::from_secs(LEASE_SECONDS as u64);

pub struct Identity {
    acceptor: TlsAcceptor,
    trust_pem: Arc<str>,
}

pub fn tls(cert: &Path, key: &Path) -> Result<Identity> {
    let certs = CertificateDer::pem_file_iter(cert)?.collect::<Result<Vec<_>, _>>()?;
    // Export only the last public certificate in the configured TLS chain.
    let anchor = certs.last().context("Missing server certificate")?;
    let encoded = STANDARD.encode(anchor.as_ref());
    let mut pem = String::from("-----BEGIN CERTIFICATE-----\n");
    for line in encoded.as_bytes().chunks(64) {
        pem.push_str(std::str::from_utf8(line)?);
        pem.push('\n');
    }
    pem.push_str("-----END CERTIFICATE-----\n");
    let config =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(certs, PrivateKeyDer::from_pem_file(key)?)?;
    Ok(Identity {
        acceptor: TlsAcceptor::from(Arc::new(config)),
        trust_pem: pem.into(),
    })
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields, rename_all_fields = "camelCase")]
enum FirstFrame {
    #[serde(rename = "pair")]
    Pair { home_id: String, invite: String },
    #[serde(rename = "hello")]
    Hello {
        home_id: String,
        credential: String,
        versions: Vec<u32>,
        features: Vec<String>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum ClientFrame {
    #[serde(rename = "voice.start")]
    VoiceStart { turn: u64 },
    #[serde(rename = "timer.request")]
    Timer {
        interaction: String,
        request: crate::timers::Action,
    },
    #[serde(rename = "action.accept", rename_all = "camelCase")]
    Accept { command_id: String },
    #[serde(rename = "action.result", rename_all = "camelCase")]
    Result { command_id: String, status: Outcome },
    #[serde(rename = "ping")]
    Ping,
    #[serde(rename = "device.inventory")]
    Inventory {
        revision: i64,
        plugins: Vec<Package>,
        actions: Vec<Action>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    id: String,
    version: String,
    state: PackageState,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum PackageState {
    Ready,
    Disabled,
    Unavailable,
}

// The first distributed action has a fixed, host-owned contract.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    action: String,
    version: u32,
    instance: String,
    target: String,
    available: bool,
}

fn snapshot(
    revision: i64,
    plugins: &[Package],
    actions: &[Action],
    alarms: bool,
) -> Result<String> {
    ensure!(
        revision > 0 && plugins.len() <= 128 && actions.len() <= 1,
        "Invalid inventory"
    );
    let mut ids = HashSet::new();
    for p in plugins {
        ensure!(
            !p.id.is_empty()
                && p.id.len() <= 128
                && p.id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
                && ids.insert(&p.id)
                && !p.version.is_empty()
                && p.version.len() <= 64
                && !p.version.chars().any(char::is_control),
            "Invalid package"
        );
    }
    for a in actions {
        ensure!(
            a.action == "goodwin.audio.play_alarm"
                && a.version == 1
                && a.instance == "core"
                && a.target == "speaker",
            "Unsupported action"
        );
    }
    Ok(serde_json::to_string(
        &json!({"revision":revision,"plugins":plugins,"actions":actions,"alarmDelivery":alarms}),
    )?)
}

pub async fn serve(
    listener: TcpListener,
    identity: Identity,
    dir: Directory,
    worker: Option<Arc<[String]>>,
) -> Result<()> {
    let _server_lock = dir.start_server()?;
    let scheduler = dir.clone();
    tokio::spawn(async move {
        loop {
            if let Err(error) = database(&scheduler, |db| db.expire_timers()).await {
                eprintln!("Home timer scheduler: {error}");
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });
    let slots = Arc::new(Semaphore::new(64));
    println!(
        "Goodwin Server listening on wss://{}",
        listener.local_addr()?
    );
    let router = crate::panel::router(dir, identity.trust_pem, worker);
    loop {
        let (tcp, peer) = listener.accept().await?;
        let Ok(slot) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let service = TowerToHyperService::new(router.clone().layer(axum::Extension(peer)));
        let tls = identity.acceptor.clone();
        tokio::spawn(async move {
            let _slot = slot;
            if let Ok(Ok(stream)) = timeout(HANDSHAKE, tls.accept(tcp)).await {
                let _ = hyper::server::conn::http1::Builder::new()
                    .timer(TokioTimer::new())
                    .header_read_timeout(HANDSHAKE)
                    .serve_connection(TokioIo::new(stream), service)
                    .with_upgrades()
                    .await;
            }
        });
    }
}

pub(super) async fn database<T: Send + 'static>(
    dir: &Directory,
    work: impl FnOnce(Directory) -> Result<T> + Send + 'static,
) -> Result<T> {
    let dir = dir.clone();
    tokio::task::spawn_blocking(move || work(dir)).await?
}

async fn send(socket: &mut Socket, frame: Value) -> Result<()> {
    timeout(HANDSHAKE, socket.send(Message::text(frame.to_string()))).await??;
    Ok(())
}

async fn read(socket: &mut Socket) -> Result<String> {
    loop {
        match socket.next().await.context("Connection closed")?? {
            Message::Text(s) => return Ok(s.to_string()),
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => bail!("Expected text frame"),
        }
    }
}

pub(super) async fn connection(
    mut socket: Socket,
    dir: Directory,
    worker: Option<Arc<[String]>>,
) -> Result<()> {
    let first = serde_json::from_str(&timeout(HANDSHAKE, read(&mut socket)).await??)?;
    let session = match first {
        FirstFrame::Pair { home_id, invite } => {
            let result = database(&dir, move |db| db.enroll(home_id, &invite)).await?;
            let frame = match result {
                Some(device) => {
                    json!({"type":"paired", "homeId":device.home_id, "deviceId":device.device_id, "credential":device.credential})
                }
                None => json!({"type":"error","code":"unauthorized"}),
            };
            return send(&mut socket, frame).await;
        }
        FirstFrame::Hello {
            home_id,
            credential,
            versions,
            features,
        } => {
            if !versions.contains(&1) || !features.iter().any(|f| f == "inventory") {
                return send(&mut socket, json!({"type":"error","code":"incompatible"})).await;
            }
            match database(&dir, move |db| db.connect(home_id, &credential)).await? {
                Some(s) => {
                    let worker = if features.iter().any(|f| f == crate::home_voice::FEATURE) {
                        worker
                            .map(VoiceWorker::Custom)
                            .or_else(|| dir.assistant_dir(&s.home).map(VoiceWorker::Cascade))
                    } else {
                        None
                    };
                    (
                        Arc::new(s),
                        features.iter().any(|f| f == FEATURE),
                        features.iter().any(|f| f == "timers-v1"),
                        worker,
                    )
                }
                None => {
                    return send(&mut socket, json!({"type":"error","code":"unauthorized"})).await;
                }
            }
        }
    };
    let (session, alarms, timers, worker) = session;
    let result = active(&mut socket, &dir, &session, alarms, timers, worker.as_ref()).await;
    database(&dir, move |db| db.disconnect(&session)).await?;
    result
}

async fn active(
    socket: &mut Socket,
    dir: &Directory,
    s: &Arc<Session>,
    alarms: bool,
    timers: bool,
    worker: Option<&VoiceWorker>,
) -> Result<()> {
    let mut deadline = Instant::now() + LEASE;
    let mut features = vec!["inventory"];
    if worker.is_some() {
        features.push(crate::home_voice::FEATURE);
    }
    if timers {
        features.push("timers-v1");
    }
    if alarms {
        features.push(FEATURE);
    }
    send(
        socket,
        json!({"type":"welcome","version":1,"features":features,"sessionId":s.id,
        "homeId":s.home,"deviceId":s.device,"heartbeatSeconds":10,"timeoutSeconds":LEASE_SECONDS,
        "maxFrameBytes":FRAME_BYTES,"maxInFlight":1,"serverTime":now()?}),
    )
    .await?;
    let mut last_turn = 0;
    loop {
        let frame = timeout_at(deadline, read(socket)).await??;
        let session = s.clone();
        match serde_json::from_str(&frame)? {
            ClientFrame::VoiceStart { turn } => {
                let worker = worker.context("Voice feature not negotiated")?;
                ensure!(turn > last_turn, "Replayed voice turn");
                last_turn = turn;
                voice::run(socket, dir, s, turn, worker, &mut deadline).await?;
            }
            ClientFrame::Timer {
                interaction,
                request,
            } => {
                ensure!(timers, "Timer feature not negotiated");
                let reply = database(dir, move |db| {
                    db.timer_action(
                        crate::timers::Caller::Guest {
                            session: &session,
                            interaction: &interaction,
                        },
                        request,
                    )
                })
                .await?;
                send(
                    socket,
                    json!({"type":"timer.result","status":reply.0,"body":reply.1}),
                )
                .await?;
            }
            ClientFrame::Ping => {
                let command = database(dir, move |db| {
                    db.heartbeat(&session)?;
                    if alarms {
                        db.next_alarm(&session)
                    } else {
                        Ok(None)
                    }
                })
                .await?;
                deadline = Instant::now() + LEASE;
                let mut pong = json!({"type":"pong"});
                if let Some(command) = command {
                    pong["command"] = command;
                }
                send(socket, pong).await?;
            }
            ClientFrame::Accept { command_id } if alarms => {
                let grant =
                    database(dir, move |db| db.authorize_alarm(&session, &command_id)).await?;
                send(socket, grant).await?;
            }
            ClientFrame::Result { command_id, status } if alarms => {
                let id = command_id.clone();
                database(dir, move |db| db.finish_alarm(&session, &id, status)).await?;
                send(socket, json!({"type":"result.ack","commandId":command_id})).await?;
            }
            ClientFrame::Accept { .. } | ClientFrame::Result { .. } => {
                bail!("Alarm feature not negotiated")
            }
            ClientFrame::Inventory {
                revision,
                plugins,
                actions,
            } => {
                let body = snapshot(revision, &plugins, &actions, alarms)?;
                let applied =
                    database(dir, move |db| db.inventory(&session, revision, &body)).await?;
                send(
                    socket,
                    json!({"type":"inventory.result","revision":revision,"applied":applied}),
                )
                .await?;
            }
        }
    }
}
