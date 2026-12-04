use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use goodwin_error::{Context, Result, bail, ensure};
use rustls::{
    ClientConfig, RootCertStore,
    pki_types::{CertificateDer, ServerName, pem::PemObject},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    net::TcpStream,
    sync::{Mutex, watch},
    time::{sleep, timeout},
};
use tokio_rustls::{TlsConnector, client::TlsStream};
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};
use url::Url;

use crate::{plugins::Plugins, station::Player};
#[path = "../../../shared/alarm_command.rs"]
mod alarm_command;
mod alarms;
pub(crate) mod voice;
#[path = "../../../shared/home_voice.rs"]
pub(super) mod wire;
use alarms::AlarmExecutor;

const FILE: &str = "home-server.json";
const IO_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_FRAME: usize = 32 * 1024;
type Socket = WebSocketStream<TlsStream<TcpStream>>;

#[derive(Deserialize, Serialize)]
struct Enrollment {
    url: String,
    ca: String,
    home: String,
    device: String,
    credential: String,
}

struct Endpoint {
    url: Url,
    tls: TlsConnector,
}

impl Endpoint {
    fn new(url: &str, ca: &str) -> Result<Self> {
        let url = Url::parse(url)?;
        ensure!(
            url.scheme() == "wss"
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && url.path() == "/",
            "Expected wss://hostname[:port]/"
        );
        let mut roots = RootCertStore::empty();
        if ca.is_empty() {
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        }
        for cert in CertificateDer::pem_slice_iter(ca.as_bytes()) {
            roots.add(cert?)?;
        }
        ensure!(!roots.is_empty(), "Missing trusted certificate");
        let config =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()?
                .with_root_certificates(roots)
                .with_no_client_auth();
        Ok(Self {
            url,
            tls: TlsConnector::from(Arc::new(config)),
        })
    }

    async fn connect(&self) -> Result<Socket> {
        let host = self.url.host().context("Missing server host")?.to_string();
        let host = host.trim_matches(['[', ']']);
        let port = self.url.port().unwrap_or(443);
        timeout(IO_TIMEOUT, async {
            let tcp = TcpStream::connect((host, port)).await?;
            tcp.set_nodelay(true)?;
            let tls = self
                .tls
                .connect(ServerName::try_from(host.to_owned())?, tcp)
                .await
                .context("home_server_tls")?;
            let config = WebSocketConfig::default()
                .max_message_size(Some(MAX_FRAME))
                .max_frame_size(Some(MAX_FRAME))
                .read_buffer_size(4096)
                .write_buffer_size(4096);
            Ok(
                client_async_with_config(self.url.as_str(), tls, Some(config))
                    .await?
                    .0,
            )
        })
        .await?
    }
}

async fn exchange(socket: &mut Socket, request: Value) -> Result<Value> {
    timeout(IO_TIMEOUT, async {
        socket.send(Message::text(request.to_string())).await?;
        while let Some(frame) = socket.next().await {
            match frame? {
                Message::Text(s) => return Ok(serde_json::from_str(&s)?),
                Message::Ping(_) | Message::Pong(_) => continue,
                _ => break,
            }
        }
        bail!("Home server closed the connection")
    })
    .await?
}

pub(super) async fn pair(
    dir: &Path,
    url: &str,
    home: &str,
    ca: String,
    invite: &str,
) -> Result<()> {
    ensure!(
        !home.is_empty() && !invite.is_empty(),
        "Enter a home ID and invitation"
    );
    let endpoint = Endpoint::new(url, &ca).context("home_server_trust")?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    let mut socket = endpoint.connect().await?;
    let reply = exchange(
        &mut socket,
        json!({"type":"pair","homeId":home,"invite":invite}),
    )
    .await?;
    ensure!(
        reply["type"] == "paired" && reply["homeId"] == home,
        "Pairing rejected"
    );
    let field = |key: &str| {
        reply[key]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .context("Invalid pairing response")
    };
    let enrollment = Enrollment {
        url: url.into(),
        home: home.into(),
        device: field("deviceId")?,
        credential: field("credential")?,
        ca,
    };
    serde_json::to_writer(file.as_file_mut(), &enrollment)?;
    file.as_file().sync_all()?;
    file.persist(dir.join(FILE))?;
    crate::persistence::sync_after_commit(dir);
    Ok(())
}

#[derive(Default)]
pub(crate) struct HomeConnection {
    pairing: Mutex<()>,
    reload: watch::Sender<()>,
    status: watch::Sender<LinkStatus>,
}

#[derive(Default, Clone, Serialize)]
pub(crate) struct LinkStatus {
    url: Option<String>,
    home: Option<String>,
    state: LinkState,
    #[serde(skip)]
    voice: Option<voice::Link>,
}

#[derive(Default, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum LinkState {
    #[default]
    Unpaired,
    Connecting,
    Online,
    Offline,
    Revoked,
    Invalid,
}

impl HomeConnection {
    pub(crate) fn voice(&self) -> Option<(voice::Link, String)> {
        let status = self.status.borrow();
        let link = status.voice.as_ref().filter(|link| !link.is_closed())?;
        Some((link.clone(), status.url.clone()?))
    }

    pub(crate) fn status(&self) -> LinkStatus {
        self.status.borrow().clone()
    }

    pub(crate) async fn enroll(
        &self,
        dir: &Path,
        url: &str,
        home: &str,
        ca: String,
        code: &str,
    ) -> Result<()> {
        let _lock = self.pairing.lock().await;
        pair(dir, url, home, ca, code).await?;
        self.reload.send_replace(());
        Ok(())
    }

    pub(crate) async fn supervise(&self, dir: PathBuf, plugins: Plugins, player: Player) {
        let mut reload = self.reload.subscribe();
        loop {
            tokio::select! {
                biased;
                _ = reload.changed() => {}
                () = run(dir.clone(), plugins.clone(), player.clone(), self) => {
                    // With no binding or a revoked credential, wait for a successful pairing.
                    let _ = reload.changed().await;
                }
            }
        }
    }
}

async fn run(dir: PathBuf, plugins: Plugins, player: Player, connection: &HomeConnection) {
    let status = &connection.status;
    let file = match fs::File::open(dir.join(FILE)) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return,
        Err(_) => {
            status.send_modify(|s| s.state = LinkState::Invalid);
            log::warn!("Could not open home server enrollment");
            return;
        }
    };
    let Ok(enrollment) = serde_json::from_reader::<_, Enrollment>(file) else {
        status.send_modify(|s| s.state = LinkState::Invalid);
        log::warn!("Unreadable home server enrollment");
        return;
    };
    status.send_replace(LinkStatus {
        url: Some(enrollment.url.clone()),
        home: Some(enrollment.home.clone()),
        state: LinkState::Connecting,
        voice: None,
    });
    let Ok(endpoint) = Endpoint::new(&enrollment.url, &enrollment.ca) else {
        status.send_modify(|s| s.state = LinkState::Invalid);
        log::warn!("Invalid home server address or trust configuration");
        return;
    };
    let mut delay = Duration::from_secs(1);
    let alarms = AlarmExecutor::new(&dir, &enrollment.credential, player);
    loop {
        if session(
            &endpoint,
            &enrollment,
            &plugins,
            &alarms,
            &mut delay,
            connection,
        )
        .await
        .is_ok()
        {
            status.send_modify(|s| s.state = LinkState::Revoked);
            log::warn!("Home server rejected the Station credential. Pair again to resume.");
            return;
        }
        status.send_modify(|s| s.state = LinkState::Offline);
        log::debug!("Home server disconnected. Retrying in {}s", delay.as_secs());
        sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(60));
    }
}

// A definitive credential rejection ends the worker. Transport failures are retried.
async fn session(
    endpoint: &Endpoint,
    enrollment: &Enrollment,
    plugins: &Plugins,
    alarms: &AlarmExecutor,
    delay: &mut Duration,
    connection: &HomeConnection,
) -> Result<()> {
    let mut socket = endpoint.connect().await?;
    let welcome = exchange(
        &mut socket,
        json!({"type":"hello","homeId":enrollment.home,
        "credential":enrollment.credential,"versions":[1],"features":["inventory",alarm_command::FEATURE,wire::FEATURE]}),
    )
    .await?;
    if welcome["type"] == "error" && welcome["code"] == "unauthorized" {
        return Ok(());
    }
    ensure!(
        welcome["type"] == "welcome"
            && welcome["version"] == 1
            && welcome["homeId"] == enrollment.home
            && welcome["deviceId"] == enrollment.device
            && welcome["features"]
                .as_array()
                .is_some_and(|fs| fs.iter().any(|f| f == "inventory")),
        "Unexpected home server session"
    );
    let heartbeat = welcome["heartbeatSeconds"]
        .as_u64()
        .filter(|s| {
            (1..=3600).contains(s)
                && welcome["timeoutSeconds"]
                    .as_u64()
                    .is_some_and(|timeout| *s < timeout)
        })
        .context("Invalid heartbeat interval")?;
    let alarm_session = if welcome["features"]
        .as_array()
        .is_some_and(|fs| fs.iter().any(|f| f == alarm_command::FEATURE))
    {
        Some(
            welcome["sessionId"]
                .as_str()
                .filter(|s| !s.is_empty())
                .context("Missing alarm session")?,
        )
    } else {
        None
    };
    let mut previous = None;
    let mut revision = 0u64;
    let (link, mut calls) = tokio::sync::mpsc::channel(1);
    let voice_enabled = welcome["features"]
        .as_array()
        .is_some_and(|features| features.iter().any(|f| f == wire::FEATURE));
    let heartbeat = Duration::from_secs(heartbeat);
    let mut turn = 0;
    loop {
        let packages = plugins.inventory_packages();
        if previous.as_ref() != Some(&packages) {
            revision += 1;
            let ack = exchange(
                &mut socket,
                json!({"type":"device.inventory","plugins":packages,
                "revision":revision,"actions":[{"action":"goodwin.audio.play_alarm","version":1,
                    "instance":"core","target":"speaker","available":alarm_session.is_some()}]}),
            )
            .await?;
            ensure!(
                ack["type"] == "inventory.result"
                    && ack["revision"] == revision
                    && ack["applied"] == true,
                "Inventory rejected"
            );
            connection.status.send_modify(|s| {
                s.state = LinkState::Online;
                s.voice = voice_enabled.then(|| link.clone());
            });
            previous = Some(packages);
            *delay = Duration::from_secs(1);
        }
        let pong = exchange(&mut socket, json!({"type":"ping"})).await?;
        ensure!(pong["type"] == "pong", "Missing heartbeat acknowledgment");
        if let Some(command) = pong.get("command") {
            alarms
                .receive(
                    &mut socket,
                    alarm_session.context("Unnegotiated alarm")?,
                    command,
                )
                .await?;
        }
        tokio::select! {
            Some(call) = calls.recv(), if voice_enabled => {
                turn += 1;
                voice::serve(&mut socket, turn, call, heartbeat).await?;
            }
            frame = socket.next() => match frame.transpose()? {
                Some(Message::Ping(_) | Message::Pong(_)) => {}
                _ => bail!("Home server closed or sent an unexpected message"),
            },
            () = sleep(heartbeat) => {}
        }
    }
}

#[cfg(test)]
mod tests;
