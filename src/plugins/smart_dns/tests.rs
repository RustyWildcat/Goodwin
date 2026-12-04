use std::{io, net::Ipv4Addr};

use axum::{
    Router,
    body::Bytes,
    extract::OriginalUri,
    http::{HeaderMap, header},
    routing::post,
    serve::Listener,
};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, server::TlsStream};

use super::*;

pub(in crate::plugins) fn dns_reply(packet: &[u8], hostname: &str) -> Vec<u8> {
    use hickory_resolver::proto::{
        op::Message,
        rr::{RData, Record, RecordType, rdata::A},
    };

    let request = Message::from_vec(packet).unwrap();
    let [query] = request.queries.as_slice() else {
        panic!("expected one DNS question")
    };
    assert_eq!(query.name().to_ascii(), hostname);
    let mut reply = Message::response(request.metadata.id, request.metadata.op_code);
    reply.metadata.recursion_desired = request.metadata.recursion_desired;
    reply.metadata.recursion_available = true;
    reply.add_query(query.clone());
    if query.query_type() == RecordType::A {
        reply.add_answer(Record::from_rdata(
            query.name().clone(),
            1,
            RData::A(A(Ipv4Addr::LOCALHOST)),
        ));
    }
    reply.to_vec().unwrap()
}

struct TlsListener(TcpListener, TlsAcceptor);

impl Listener for TlsListener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (tcp, peer) = self.0.accept().await.unwrap();
            if let Ok(stream) = self.1.accept(tcp).await {
                return (stream, peer);
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.0.local_addr()
    }
}

#[tokio::test]
async fn doh_uses_the_configured_https_url_and_verifies_its_certificate() {
    const HOST: &str = "api.goodwin-dns-fixture.test";
    crate::http_tls::install_provider();
    let identity = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    let certificate = identity.cert.der().clone();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(identity.signing_key.serialize_der());
    let tls = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![certificate.clone()], key.into())
        .unwrap();
    let listener = crate::test_support::loopback().await;
    let address = listener.local_addr().unwrap();
    let url = format!("https://{address}/custom/dns?profile=fixture");
    let router = Router::new().route(
        "/custom/dns",
        post(
            |OriginalUri(uri): OriginalUri, headers: HeaderMap, body: Bytes| async move {
                assert_eq!(uri.query(), Some("profile=fixture"));
                assert_eq!(headers[header::CONTENT_TYPE], "application/dns-message");
                assert_eq!(headers[header::ACCEPT], "application/dns-message");
                assert_eq!(&body[..2], &[0, 0]);
                (
                    [(header::CONTENT_TYPE, "application/dns-message")],
                    dns_reply(&body, &format!("{HOST}.")),
                )
            },
        ),
    );
    let task = tokio::spawn(async move {
        axum::serve(
            TlsListener(listener, TlsAcceptor::from(Arc::new(tls))),
            router,
        )
        .await
        .unwrap();
    });

    let untrusted = SmartResolver::from_setting(&url).unwrap();
    assert!(untrusted.lookup(HOST).await.is_err());

    let mut roots = rustls::RootCertStore::empty();
    roots.add(certificate).unwrap();
    let tls = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let resolver = SmartResolver::https(doh::Https::new(&url, tls).unwrap()).unwrap();
    assert_eq!(
        resolver.lookup(HOST).await.unwrap(),
        [IpAddr::V4(Ipv4Addr::LOCALHOST)]
    );
    task.abort();
}
