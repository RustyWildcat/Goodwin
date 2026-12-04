use std::{
    future::{Ready, ready},
    net::IpAddr,
};

use goodwin_error::{Context, Result, ensure};
use hickory_resolver::{
    ConnectionProvider, PoolContext,
    config::ConnectionConfig,
    net::{
        NetError,
        runtime::TokioRuntimeProvider,
        xfer::{DnsHandle, DnsResponseStream},
    },
    proto::op::{DnsRequest, DnsResponse, MessageType},
};
use reqwest::{Client, Url, header};

use super::DNS_TIMEOUT;

const MEDIA_TYPE: &str = "application/dns-message";
const MAX_RESPONSE: usize = u16::MAX as usize;

#[derive(Clone)]
pub(super) struct Https {
    url: Url,
    client: Client,
    runtime: TokioRuntimeProvider,
}

impl Https {
    pub(super) fn new(address: &str, mut tls: rustls::ClientConfig) -> Result<Self> {
        let url = Url::parse(address).context("Invalid Smart DNS server address")?;
        ensure!(
            url.scheme() == "https"
                && url.host().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none()
                && url.port() != Some(0),
            "Invalid DNS-over-HTTPS URL"
        );
        // Only the DoH server's own hostname uses the system resolver.
        tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        let client = crate::network::client_builder(false)
            .no_proxy()
            .timeout(DNS_TIMEOUT)
            .tls_backend_preconfigured(tls)
            .build()?;
        Ok(Self {
            url,
            client,
            runtime: TokioRuntimeProvider::default(),
        })
    }

    async fn exchange(&self, mut query: DnsRequest) -> Result<DnsResponse, NetError> {
        // HTTP correlates requests and replies. A fixed ID allows upstream caching.
        query.metadata.id = 0;
        let mut response = self
            .client
            .post(self.url.clone())
            .header(header::CONTENT_TYPE, MEDIA_TYPE)
            .header(header::ACCEPT, MEDIA_TYPE)
            .body(query.to_vec()?)
            .send()
            .await
            .map_err(|_| NetError::Message("DNS-over-HTTPS request failed"))?;
        if !response.status().is_success() {
            return Err(NetError::Message(
                "DNS-over-HTTPS server returned an HTTP error",
            ));
        }
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next());
        if !content_type.is_some_and(|value| value.trim().eq_ignore_ascii_case(MEDIA_TYPE)) {
            return Err(NetError::Message("Invalid DNS-over-HTTPS content type"));
        }

        let mut packet = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| NetError::Message("DNS-over-HTTPS response failed"))?
        {
            if packet.len() + chunk.len() > MAX_RESPONSE {
                return Err(NetError::Message("DNS-over-HTTPS response is too large"));
            }
            packet.extend_from_slice(&chunk);
        }
        let reply = DnsResponse::from_buffer(packet)?;
        if reply.metadata.message_type != MessageType::Response
            || reply.metadata.id != query.metadata.id
            || reply.metadata.op_code != query.metadata.op_code
            || reply.queries != query.queries
        {
            return Err(NetError::Message(
                "DNS-over-HTTPS response does not match the query",
            ));
        }
        Ok(reply)
    }
}

impl ConnectionProvider for Https {
    type Conn = Self;
    type FutureConn = Ready<Result<Self, NetError>>;
    type RuntimeProvider = TokioRuntimeProvider;

    fn new_connection(
        &self,
        _: IpAddr,
        _: &ConnectionConfig,
        _: &PoolContext,
    ) -> Result<Self::FutureConn, NetError> {
        Ok(ready(Ok(self.clone())))
    }

    fn runtime_provider(&self) -> &Self::RuntimeProvider {
        &self.runtime
    }
}

impl DnsHandle for Https {
    type Response = DnsResponseStream;
    type Runtime = TokioRuntimeProvider;

    fn send(&self, query: DnsRequest) -> Self::Response {
        let https = self.clone();
        Box::pin(async move { https.exchange(query).await }).into()
    }
}
