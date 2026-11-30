use std::{collections::HashSet, path::Path, sync::Arc, time::Duration};

use futures_util::{SinkExt, StreamExt};
use goodwin_error::{Context, Result, bail, ensure};
use rustls::{
    ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    time::{Instant, timeout, timeout_at},
};
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tokio_tungstenite::{
    WebSocketStream, accept_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

use crate::directory::{Directory, LEASE_SECONDS, Session, now};

const FRAME_BYTES: usize = 32 * 1024;
const HANDSHAKE: Duration = Duration::from_secs(8);
const LEASE: Duration = Duration::from_secs(LEASE_SECONDS as u64);
type Socket = WebSocketStream<TlsStream<TcpStream>>;

pub fn tls(cert: &Path, key: &Path) -> Result<TlsAcceptor> {
    let certs = CertificateDer::pem_file_iter(cert)?.collect::<Result<Vec<_>, _>>()?;
    let config =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(certs, PrivateKeyDer::from_pem_file(key)?)?;
    Ok(TlsAcceptor::from(Arc::new(config)))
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

fn snapshot(revision: i64, plugins: &[Package], actions: &[Action]) -> Result<String> {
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
        &json!({"revision":revision,"plugins":plugins,"actions":actions}),
    )?)
}

pub async fn serve(listener: TcpListener, tls: TlsAcceptor, dir: Directory) -> Result<()> {
    let _server_lock = dir.start_server()?;
    let slots = Arc::new(Semaphore::new(64));
    println!(
        "Goodwin Server listening on wss://{}",
        listener.local_addr()?
    );
    loop {
        let (tcp, _) = listener.accept().await?;
        let Ok(slot) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let dir = dir.clone();
        let tls = tls.clone();
        tokio::spawn(async move {
            let _slot = slot;
            let _ = connection(tcp, tls, dir).await;
        });
    }
}

async fn database<T: Send + 'static>(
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

async fn connection(tcp: TcpStream, tls: TlsAcceptor, dir: Directory) -> Result<()> {
    let (mut socket, first) = timeout(HANDSHAKE, async {
        let tls_stream = tls.accept(tcp).await?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(FRAME_BYTES))
            .max_frame_size(Some(FRAME_BYTES))
            .read_buffer_size(4096)
            .write_buffer_size(4096)
            .max_write_buffer_size(2 * FRAME_BYTES);
        let mut socket = accept_async_with_config(tls_stream, Some(config)).await?;
        let first = serde_json::from_str(&read(&mut socket).await?)?;
        Ok::<_, goodwin_error::Error>((socket, first))
    })
    .await??;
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
                Some(s) => Arc::new(s),
                None => {
                    return send(&mut socket, json!({"type":"error","code":"unauthorized"})).await;
                }
            }
        }
    };
    let result = active(&mut socket, &dir, &session).await;
    database(&dir, move |db| db.disconnect(&session)).await?;
    result
}

async fn active(socket: &mut Socket, dir: &Directory, s: &Arc<Session>) -> Result<()> {
    let mut deadline = Instant::now() + LEASE;
    send(
        socket,
        json!({"type":"welcome","version":1,"features":["inventory"],"sessionId":s.id,
        "homeId":s.home,"deviceId":s.device,"heartbeatSeconds":10,"timeoutSeconds":LEASE_SECONDS,
        "maxFrameBytes":FRAME_BYTES,"maxInFlight":1,"serverTime":now()?}),
    )
    .await?;
    loop {
        let frame = timeout_at(deadline, read(socket)).await??;
        let session = s.clone();
        match serde_json::from_str(&frame)? {
            ClientFrame::Ping => {
                database(dir, move |db| db.heartbeat(&session)).await?;
                deadline = Instant::now() + LEASE;
                send(socket, json!({"type":"pong"})).await?;
            }
            ClientFrame::Inventory {
                revision,
                plugins,
                actions,
            } => {
                let body = snapshot(revision, &plugins, &actions)?;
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
