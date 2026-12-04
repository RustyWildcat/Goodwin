use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, RwLock},
    time::Duration,
};

use goodwin_error::{Context, Result, ensure};
use goodwin_plugin::settings::SettingsData;
use hickory_resolver::{
    ConnectionProvider, Resolver, TokioResolver,
    config::{NameServerConfig, ResolveHosts, ResolverConfig},
    net::runtime::TokioRuntimeProvider,
    proto::rr::Name,
};
use reqwest::{Client, dns};
use serde_json::Value;

mod doh;
#[cfg(test)]
pub(super) mod tests;

const MAX_ADDRESSES: usize = 32;
const DNS_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Default)]
pub(super) struct Routing(Arc<RwLock<Option<Configuration>>>);

impl Routing {
    pub(super) fn set(&self, configuration: Option<Configuration>) {
        *self.0.write().expect("Smart DNS routing") = configuration;
    }

    pub(super) fn ready(&self) -> bool {
        self.0.read().expect("Smart DNS routing").is_some()
    }

    pub(super) fn client(&self, websocket: bool) -> Option<Client> {
        let current = self.0.read().expect("Smart DNS routing");
        let config = current.as_ref()?;
        Some(if websocket {
            config.websocket.clone()
        } else {
            config.http.clone()
        })
    }

    pub(super) async fn lookup(&self, hostname: &str) -> Result<Vec<IpAddr>> {
        let resolver = self
            .0
            .read()
            .expect("Smart DNS routing")
            .as_ref()
            .map(|config| config.resolver.clone())
            .context("Configure a Smart DNS server")?;
        resolver.lookup(hostname).await
    }
}

pub(super) struct Configuration {
    resolver: SmartResolver,
    http: Client,
    websocket: Client,
}

impl Configuration {
    pub(super) fn read(settings: &SettingsData) -> Result<Option<Self>> {
        let Some(address) = settings.values.get("dns_server").and_then(Value::as_str) else {
            return Ok(None);
        };
        let resolver = SmartResolver::from_setting(address)?;
        let client = |websocket| {
            crate::network::client_builder(websocket)
                .no_proxy()
                .dns_resolver(resolver.clone())
                .build()
        };
        Ok(Some(Self {
            http: client(false)?,
            websocket: client(true)?,
            resolver,
        }))
    }
}

#[derive(Clone)]
enum SmartResolver {
    Dns(Arc<TokioResolver>),
    Https(Arc<Resolver<doh::Https>>),
}

impl SmartResolver {
    fn from_setting(address: &str) -> Result<Self> {
        if let Ok(address) = address
            .parse::<IpAddr>()
            .map(|ip| SocketAddr::new(ip, 53))
            .or_else(|_| address.parse::<SocketAddr>())
        {
            ensure!(
                !address.ip().is_unspecified()
                    && !address.ip().is_multicast()
                    && address.port() != 0,
                "Invalid Smart DNS server address"
            );
            let mut server = NameServerConfig::udp_and_tcp(address.ip());
            for connection in &mut server.connections {
                connection.port = address.port();
            }
            let resolver = build_resolver(server, TokioRuntimeProvider::default())?;
            return Ok(Self::Dns(Arc::new(resolver)));
        }
        Self::https(doh::Https::new(address, crate::http_tls::client_config())?)
    }

    fn https(https: doh::Https) -> Result<Self> {
        // The resolver needs one logical upstream. Https owns the only transport.
        let server = NameServerConfig::udp(std::net::Ipv4Addr::LOCALHOST.into());
        Ok(Self::Https(Arc::new(build_resolver(server, https)?)))
    }

    async fn lookup(&self, hostname: &str) -> Result<Vec<IpAddr>> {
        let mut name = Name::from_ascii(hostname)?;
        ensure!(!name.is_root(), "Missing DNS hostname");
        name.set_fqdn(true);
        let lookup = match self {
            Self::Dns(resolver) => resolver.lookup_ip(name).await?,
            Self::Https(resolver) => resolver.lookup_ip(name).await?,
        };
        let addresses: Vec<_> = lookup.iter().take(MAX_ADDRESSES).collect();
        ensure!(!addresses.is_empty(), "Smart DNS returned no addresses");
        Ok(addresses)
    }
}

fn build_resolver<P: ConnectionProvider>(
    server: NameServerConfig,
    provider: P,
) -> Result<Resolver<P>> {
    let mut resolver =
        Resolver::builder_with_config(ResolverConfig::from_name_servers(vec![server]), provider);
    let options = resolver.options_mut();
    options.use_hosts_file = ResolveHosts::Never;
    options.timeout = DNS_TIMEOUT;
    options.attempts = 1;
    Ok(resolver.build()?)
}

impl dns::Resolve for SmartResolver {
    fn resolve(&self, name: dns::Name) -> dns::Resolving {
        let resolver = self.clone();
        Box::pin(async move {
            let addresses = resolver
                .lookup(name.as_str())
                .await
                .map_err(goodwin_error::Error::into_boxed)?;
            let sockets = addresses.into_iter().map(|ip| SocketAddr::new(ip, 0));
            Ok(Box::new(sockets) as dns::Addrs)
        })
    }
}
