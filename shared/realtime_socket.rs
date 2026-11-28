use std::time::Duration;

use goodwin_error::{Result, ensure};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        handshake::{client::generate_key, derive_accept_key},
        protocol::{Role, WebSocketConfig},
    },
};

#[path = "http_tls.rs"]
mod http_tls;

pub(crate) type Socket = WebSocketStream<reqwest::Upgraded>;

pub(crate) async fn connect(
    url: reqwest::Url,
    proxy: Option<&str>,
    authorize: impl FnOnce(reqwest::RequestBuilder) -> reqwest::RequestBuilder,
) -> Result<Socket> {
    let mut builder = reqwest::Client::builder()
        .http1_only()
        .tls_backend_preconfigured(http_tls::client_config())
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8));
    if let Some(proxy) = proxy {
        builder = builder.proxy(reqwest::Proxy::all(proxy)?);
    }
    let key = generate_key();
    let request = builder
        .build()?
        .get(url)
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", &key);
    let response = authorize(request).send().await?;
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
        .max_message_size(Some(2 << 20))
        .max_frame_size(Some(2 << 20));
    Ok(
        WebSocketStream::from_raw_socket(response.upgrade().await?, Role::Client, Some(config))
            .await,
    )
}
