use super::{Duration, Host, Instant, wait_for_http};
use crate::network::{self, FRAME_LIMIT};
use futures_util::SinkExt;
use goodwin_error::{Context, Result, ensure};
use reqwest::{Url, header::HeaderValue};
use tokio_tungstenite::tungstenite::Message;

impl Host {
    pub(super) fn socket_open(&mut self, query: Vec<(String, String)>) -> Result<Vec<u8>> {
        let config = self
            .websocket
            .as_ref()
            .context("WebSocket access is unavailable")?;
        let settings = self.settings()?;
        let mut url = Url::parse(&config.url)?;
        if let Some(field) = &config.domain_setting {
            let domain = settings
                .values
                .get(field)
                .and_then(|v| v.as_str())
                .context("Configure the workspace domain")?;
            apply_domain(&mut url, domain)?;
        }
        ensure!(
            query.len() <= 16
                && query
                    .iter()
                    .all(|(k, v)| !k.is_empty() && k.len() <= 64 && v.len() <= 1024),
            "Invalid WebSocket query"
        );
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        let key = settings
            .secrets
            .get(&config.key_setting)
            .map(|s| s.trim())
            .filter(|key| !key.is_empty())
            .context("Configure the provider API key")?;
        let request = self.client()?.get(url);
        let request = if let Some(header) = &config.key_header {
            let mut value = HeaderValue::from_str(key)?;
            value.set_sensitive(true);
            request.header(header, value)
        } else {
            request.bearer_auth(key)
        };
        let socket = self.runtime.block_on(wait_for_http(
            network::connect(request),
            self.deadline,
            self.shutdown.clone(),
        ))??;
        self.socket_id = self
            .socket_id
            .checked_add(1)
            .context("WebSocket handle exhausted")?;
        self.socket = Some(socket);
        Ok(self.socket_id.to_le_bytes().to_vec())
    }

    pub(super) fn socket_close(&mut self, handle: u64) -> Result<Vec<u8>> {
        if handle == self.socket_id
            && let Some(mut socket) = self.socket.take()
        {
            let deadline = self
                .deadline
                .min(Instant::now() + Duration::from_millis(250));
            self.runtime.block_on(wait_for_http(
                socket.close(None),
                deadline,
                self.shutdown.clone(),
            ))??;
        }
        Ok(Vec::new())
    }

    pub(super) fn socket_send(&mut self, handle: u64, input: &[u8]) -> Result<Vec<u8>> {
        ensure!(
            input.len() <= FRAME_LIMIT && handle == self.socket_id,
            "Invalid WebSocket send"
        );
        let message = Message::text(std::str::from_utf8(input)?.to_owned());
        let socket = self.socket.as_mut().context("WebSocket closed")?;
        self.runtime.block_on(wait_for_http(
            socket.send(message),
            self.deadline,
            self.shutdown.clone(),
        ))??;
        Ok(Vec::new())
    }

    pub(super) fn socket_read(&mut self, handle: u64, timeout_ms: u64) -> Result<Vec<u8>> {
        ensure!(handle == self.socket_id, "Invalid WebSocket handle");
        let socket = self.socket.as_mut().context("WebSocket closed")?;
        let start = *self.read_started.get_or_insert_with(Instant::now);
        let until = self
            .deadline
            .min(start + Duration::from_millis(timeout_ms.min(60_000)));
        if Instant::now() >= until {
            return Ok(Vec::new());
        }
        let receive = async {
            match tokio::time::timeout_at(until.into(), network::receive(socket)).await {
                Ok(result) => result,
                Err(_) => Ok(Vec::new()),
            }
        };
        self.runtime
            .block_on(wait_for_http(receive, self.deadline, self.shutdown.clone()))?
    }
}

// Workspace settings may select a tenant and region under the declared service domain.
fn apply_domain(url: &mut Url, value: &str) -> Result<()> {
    let domain = value.trim().to_ascii_lowercase();
    let suffix = url.domain().context("Missing service domain")?;
    let prefix = domain
        .strip_suffix(suffix)
        .and_then(|s| s.strip_suffix('.'))
        .context("Invalid workspace domain")?;
    let valid_label = |s: &str| {
        (1..=63).contains(&s.len())
            && !s.starts_with('-')
            && !s.ends_with('-')
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    ensure!(
        prefix
            .split_once('.')
            .is_some_and(|(tenant, region)| valid_label(tenant) && valid_label(region)),
        "Invalid workspace domain"
    );
    url.set_host(Some(&domain))?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    fn base_url(domain: &str) -> Result<String> {
        let mut url = Url::parse("https://maas.aliyuncs.com/api-ws/v1")?;
        apply_domain(&mut url, domain)?;
        Ok(url.into())
    }
    #[test]
    fn workspace_keys_are_sent_only_to_model_studio_domains() {
        assert_eq!(
            base_url(" ws-123.ap-southeast-1.maas.aliyuncs.com ").unwrap(),
            "https://ws-123.ap-southeast-1.maas.aliyuncs.com/api-ws/v1"
        );
        for domain in [
            "",
            "evil.test/#.maas.aliyuncs.com",
            "evil.test@foo.sg.maas.aliyuncs.com",
            "foo.sg.maas.aliyuncs.com.evil.test",
            "foo..maas.aliyuncs.com",
        ] {
            assert!(base_url(domain).is_err());
        }
    }
}
