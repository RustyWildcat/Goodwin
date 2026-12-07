use futures_util::{SinkExt, StreamExt};
use goodwin_error::{Result, ensure, report};
use reqwest::{Client, ClientBuilder, RequestBuilder, redirect::Policy};
use std::{sync::LazyLock, time::Duration};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        handshake::{client::generate_key, derive_accept_key},
        protocol::{Role, WebSocketConfig},
    },
};

pub(crate) fn client_builder(websocket: bool) -> ClientBuilder {
    let client = Client::builder()
        .tls_backend_preconfigured(crate::http_tls::client_config())
        .connect_timeout(Duration::from_secs(8))
        .redirect(Policy::none());
    if websocket {
        client.http1_only()
    } else {
        client
    }
}

pub(crate) fn http_client(proxy: Option<&str>, websocket: bool) -> Result<Client> {
    static DIRECT: LazyLock<Result<Client, reqwest::Error>> =
        LazyLock::new(|| client_builder(false).build());
    static HTTP1: LazyLock<Result<Client, reqwest::Error>> =
        LazyLock::new(|| client_builder(true).build());
    match proxy {
        Some(proxy) => Ok(client_builder(websocket)
            .proxy(reqwest::Proxy::all(proxy)?)
            .build()?),
        None => (if websocket { &HTTP1 } else { &DIRECT })
            .as_ref()
            .cloned()
            .map_err(|_| report!("Initialize Goodwin HTTP client")),
    }
}

pub(crate) type Socket = WebSocketStream<reqwest::Upgraded>;
pub(crate) const FRAME_LIMIT: usize = 2 << 20;

pub(crate) async fn connect(request: RequestBuilder) -> Result<Socket> {
    let key = generate_key();
    let request = request
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", &key);
    let response = request.send().await.map_err(reqwest::Error::without_url)?;
    if response.status().is_client_error() || response.status().is_server_error() {
        return Err(goodwin_plugin::provider::ProviderHttpError(response.status().as_u16()).into());
    }
    ensure!(
        response.status() == reqwest::StatusCode::SWITCHING_PROTOCOLS,
        "Realtime handshake returned {}",
        response.status()
    );
    let headers = response.headers();
    let has_token = |name: &str, token: &str| {
        headers
            .get(name)
            .and_then(|h| h.to_str().ok())
            .is_some_and(|h| h.split(',').any(|s| s.trim().eq_ignore_ascii_case(token)))
    };
    ensure!(
        has_token("connection", "upgrade")
            && has_token("upgrade", "websocket")
            && headers
                .get("sec-websocket-accept")
                .is_some_and(|h| h.as_bytes() == derive_accept_key(key.as_bytes()).as_bytes())
            && !headers.contains_key("sec-websocket-extensions")
            && !headers.contains_key("sec-websocket-protocol"),
        "Invalid Realtime handshake"
    );
    let config = WebSocketConfig::default()
        .max_message_size(Some(FRAME_LIMIT))
        .max_frame_size(Some(FRAME_LIMIT));
    Ok(
        WebSocketStream::from_raw_socket(response.upgrade().await?, Role::Client, Some(config))
            .await,
    )
}

pub(crate) async fn receive(socket: &mut Socket) -> Result<Vec<u8>> {
    while let Some(frame) = socket.next().await {
        let data = match frame? {
            Message::Text(text) => text.as_bytes().to_vec(),
            Message::Binary(bytes) => bytes.to_vec(),
            Message::Ping(_) => {
                socket.flush().await?;
                continue;
            }
            Message::Pong(_) => continue,
            _ => break,
        };
        ensure!(!data.is_empty(), "Empty WebSocket message");
        return Ok(data);
    }
    goodwin_error::bail!("WebSocket connection closed");
}
