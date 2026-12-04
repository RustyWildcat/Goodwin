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
    time::{sleep, timeout},
};
use tokio_rustls::{TlsConnector, client::TlsStream};
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};
use url::Url;

use crate::plugins::Plugins;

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
            let tls = self
                .tls
                .connect(ServerName::try_from(host.to_owned())?, tcp)
                .await?;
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
    let endpoint = Endpoint::new(url, &ca)?;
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

pub(super) async fn run(dir: PathBuf, plugins: Plugins) {
    let file = match fs::File::open(dir.join(FILE)) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return,
        Err(_) => {
            log::warn!("Could not open home server enrollment");
            return;
        }
    };
    let Ok(enrollment) = serde_json::from_reader::<_, Enrollment>(file) else {
        log::warn!("Unreadable home server enrollment");
        return;
    };
    let Ok(endpoint) = Endpoint::new(&enrollment.url, &enrollment.ca) else {
        log::warn!("Invalid home server address or trust configuration");
        return;
    };
    let mut delay = Duration::from_secs(1);
    loop {
        if session(&endpoint, &enrollment, &plugins, &mut delay)
            .await
            .is_ok()
        {
            log::warn!("Home server rejected the Station credential. Pair again to resume.");
            return;
        }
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
    delay: &mut Duration,
) -> Result<()> {
    let mut socket = endpoint.connect().await?;
    let welcome = exchange(
        &mut socket,
        json!({"type":"hello","homeId":enrollment.home,
        "credential":enrollment.credential,"versions":[1],"features":["inventory"]}),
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
    let mut previous = None;
    let mut revision = 0u64;
    loop {
        let packages = plugins.inventory_packages();
        if previous.as_ref() != Some(&packages) {
            revision += 1;
            // The core can play alarms locally. Remote dispatch arrives with RW-8.
            let ack = exchange(
                &mut socket,
                json!({"type":"device.inventory","plugins":packages,
                "revision":revision,"actions":[{"action":"goodwin.audio.play_alarm","version":1,
                    "instance":"core","target":"speaker","available":false}]}),
            )
            .await?;
            ensure!(
                ack["type"] == "inventory.result"
                    && ack["revision"] == revision
                    && ack["applied"] == true,
                "Inventory rejected"
            );
            previous = Some(packages);
            *delay = Duration::from_secs(1);
        }
        sleep(Duration::from_secs(heartbeat)).await;
        ensure!(
            exchange(&mut socket, json!({"type":"ping"})).await?["type"] == "pong",
            "Missing heartbeat acknowledgment"
        );
    }
}

#[cfg(test)]
mod tests;
