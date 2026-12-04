use super::*;
use crate::plugins::smart_dns::tests::dns_reply;
use std::sync::atomic::{AtomicUsize, Ordering};

#[tokio::test]
async fn configured_dns_routes_a_selected_provider_and_survives_restart() {
    use crate::{
        plugins::{NetworkRoute, Plugins},
        station::Player,
        test_support,
    };
    use axum::extract::State;
    use goodwin_plugin::HttpRequest;
    use tokio::net::UdpSocket;

    const HOST: &str = "api.goodwin-dns-fixture.test";
    const PROVIDER: &str = "openai-compatible:fixture";
    let dns = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let dns_address = dns.local_addr().unwrap();
    let dns_task = tokio::spawn(async move {
        let mut bytes = [0; 4096];
        loop {
            let (len, peer) = dns.recv_from(&mut bytes).await.unwrap();
            let reply = dns_reply(&bytes[..len], &format!("{HOST}."));
            dns.send_to(&reply, peer).await.unwrap();
        }
    });
    let upstream = test_support::loopback().await;
    let port = upstream.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    let upstream_task = tokio::spawn(async move {
        let router = Router::new()
            .route(
                "/v1/models",
                get(move |State(authority): State<String>, headers: HeaderMap| {
                    let count = count.clone();
                    async move {
                        assert_eq!(headers[header::HOST], authority);
                        count.fetch_add(1, Ordering::Relaxed);
                        axum::Json(json!({"data": [{"id": "smart-dns-model"}]}))
                    }
                }),
            )
            .with_state(format!("{HOST}:{port}"));
        axum::serve(upstream, router).await.unwrap();
    });

    let root = tempfile::tempdir().unwrap();
    let slot = root.path().join("plugins/installed/openai-compatible");
    let data = slot.join("data");
    fs::create_dir_all(&data).unwrap();
    install(
        &slot.join("package"),
        serde_json::from_str(include_str!(
            "../../../../../plugins/openai-compatible/manifest.json"
        ))
        .unwrap(),
        wasm!("openai-compatible"),
    );
    save_connection_fixture(&data, &format!("http://{HOST}:{port}/v1"), "test-key");

    let plugins = Plugins::new(root.path(), Player::new());
    plugins.restore().await;
    let mut manifest: Value = serde_json::from_str(include_str!(
        "../../../../../plugins/smart-dns/manifest.json"
    ))
    .unwrap();
    manifest["target"] = json!("wasm32");
    manifest["executable"] = json!("bin/smart-dns.wasm");
    let archive = package_archive(&[
        ("manifest.json", &serde_json::to_vec(&manifest).unwrap()),
        ("bin/smart-dns.wasm", wasm!("smart-dns")),
    ]);
    assert!(plugins.upload(archive).await.is_ok());

    assert!(
        plugins
            .route_plugin("openai-compatible", NetworkRoute::SmartDns)
            .await
            .is_err()
    );
    let settings = json!({"dns_server": dns_address.to_string()});
    assert!(
        plugins
            .update_settings("smart-dns", settings.as_object().unwrap().clone())
            .await
            .is_ok()
    );
    let failed_update = json!({"dns_server": "http://dns.example.com/dns-query"});
    assert!(
        plugins
            .update_settings("smart-dns", failed_update.as_object().unwrap().clone())
            .await
            .is_err()
    );

    let check = plugins
        .http(
            "smart-dns",
            HttpRequest {
                method: "POST".into(),
                path: "/check".into(),
                query: None,
                body: json!({"hostname": HOST}),
            },
        )
        .await
        .ok()
        .unwrap();
    assert_eq!(check.status, 200);
    assert_eq!(check.body.unwrap()["addresses"], json!(["127.0.0.1"]));

    plugins.mock_plugin(
        "vpn",
        Process::mock_rpc(|_, _| Ok(Value::Null)),
        json!({"apiVersion": 1}),
    );
    let catalog = serde_json::to_value(plugins.catalog()).unwrap();
    assert_eq!(catalog[0]["network_route"], "direct");
    assert_eq!(
        catalog[0]["network_routes"],
        json!(["direct", "vpn", "smart_dns"])
    );
    assert!(
        plugins
            .route_plugin("openai-compatible", NetworkRoute::Vpn)
            .await
            .is_ok()
    );
    let _ = plugins.models(PROVIDER, Capability::Chat).await;
    assert_eq!(requests.load(Ordering::Relaxed), 0);
    assert!(
        plugins
            .route_plugin("openai-compatible", NetworkRoute::SmartDns)
            .await
            .is_ok()
    );

    for pass in 0..2 {
        if pass == 1 {
            plugins.shutdown().await;
            plugins.restore_selected(&[PROVIDER]).await;
        }
        let catalog = plugins
            .models(PROVIDER, Capability::Chat)
            .await
            .ok()
            .unwrap();
        assert_eq!(catalog.models[0].id, "smart-dns-model");
    }
    assert_eq!(requests.load(Ordering::Relaxed), 2);
    assert!(plugins.set_enabled("smart-dns", false).await.is_ok());
    let catalog = serde_json::to_value(plugins.catalog()).unwrap();
    assert_eq!(catalog[0]["network_route"], "smart_dns");
    assert_eq!(catalog[0]["network_routes"], json!(["direct"]));
    let _ = plugins.models(PROVIDER, Capability::Chat).await;
    assert_eq!(requests.load(Ordering::Relaxed), 2);
    assert!(
        plugins
            .route_plugin("openai-compatible", NetworkRoute::Direct)
            .await
            .is_ok()
    );
    let catalog = serde_json::to_value(plugins.catalog()).unwrap();
    assert_eq!(catalog[0]["network_route"], "direct");
    plugins.shutdown().await;
    dns_task.abort();
    upstream_task.abort();
}
