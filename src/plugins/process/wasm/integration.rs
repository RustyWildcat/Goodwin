use std::fs;

use axum::{
    Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Request as HttpWireRequest},
    http::{HeaderMap, header},
    response::Response,
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, stream};
use goodwin_plugin::{
    provider::{SpeechRequest, TranscriptionRequest},
    wake::{Frame, Model},
};
use tokio::sync::Notify;

use super::*;
use crate::plugins::connections;

macro_rules! wasm {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/target/wasm32-unknown-unknown/release/goodwin-",
            $name,
            ".wasm"
        ))
    };
}

mod realtime;
mod smart_dns;
mod youtube;

#[tokio::test]
async fn panel_chat_can_remember_a_fact_and_voice_can_recall_it_after_restart() {
    use crate::{
        app::{App, Source},
        config::{Access, Config, DEFAULT_MICROPHONE_GAIN},
        station::Player,
    };
    let root = tempfile::tempdir().unwrap();
    let app = App::new(
        root.path().into(),
        Config {
            access: Access::Open,
            settings: Default::default(),
            system_prompt: String::new(),
        },
        Player::new(),
        DEFAULT_MICROPHONE_GAIN,
    );
    let mut manifest: Value =
        serde_json::from_str(include_str!("../../../../plugins/memory/manifest.json")).unwrap();
    manifest["target"] = json!("wasm32");
    manifest["executable"] = json!("bin/memory.wasm");
    let manifest = serde_json::to_vec(&manifest).unwrap();
    let archive = package_archive(&[
        ("manifest.json", &manifest),
        ("bin/memory.wasm", wasm!("memory")),
        ("ui/index.mjs", b"export default () => null;"),
        ("ui/style.css", b""),
    ]);
    assert!(app.plugins.upload(archive).await.is_ok());
    app.plugins.mock_provider(crate::assistant::DEFAULT_PROVIDER, Process::mock_rpc(|_, body| {
        let messages = body["messages"].as_array().unwrap();
        let last = messages.last().unwrap();
        let answer = match last["role"].as_str().unwrap() {
            "tool" => {
                assert_eq!(serde_json::from_str::<Value>(last["content"].as_str().unwrap()).unwrap()["status"], "saved");
                json!({"role":"assistant","content":"Понял."})
            }
            _ if last["content"] == "Я обычно пью эспрессо" => {
                assert_eq!(body["tools"].as_array().unwrap().len(), 3);
                let args = json!({"subject":"user","key":"coffee","fact":"Предпочитает эспрессо","topics":"coffee espresso breakfast drink"});
                json!({"role":"assistant","tool_calls":[{"id":"save","type":"function","function":{
                    "name":"memory__remember","arguments":args.to_string()
                }}]})
            }
            _ => {
                assert!(!body.to_string().contains("эспрессо"));
                json!({"role":"assistant","content":"Четыре."})
            }
        };
        Ok(json!({"message":answer}))
    }));
    let turn = app.start(Source::Chat).unwrap();
    app.chat(turn, "Я обычно пью эспрессо".into()).await;
    let panel = serde_json::to_value(app.snapshot()).unwrap();
    assert_eq!(panel["messages"][1]["text"], "Понял.");
    assert!(app.plugins.set_enabled("memory", false).await.is_ok());
    assert_eq!(app.plugins.chat_tools().definitions().len(), 0);
    assert!(app.plugins.set_enabled("memory", true).await.is_ok());
    let response = app
        .plugins
        .http(
            "memory",
            goodwin_plugin::HttpRequest {
                method: "GET".into(),
                path: "/facts/user".into(),
                query: None,
                body: Value::Null,
            },
        )
        .await
        .ok()
        .unwrap();
    assert_eq!(response.status, 200);
    let previous = &response.body.unwrap()["facts"][0];
    assert_eq!(previous["key"], "coffee");
    let response = app.plugins.http("memory", goodwin_plugin::HttpRequest {
        method: "PUT".into(), path: "/facts/user/coffee".into(), query: None,
        body: json!({"fact":"Предпочитает латте","topics":"drink breakfast","previous":previous}),
    }).await.ok().unwrap();
    assert_eq!(response.status, 200);
    let voice = app.plugins.voice_tools(1);
    assert!(voice.context().await.is_empty());
    for (subject, count) in [("assistant", 0), ("user", 1)] {
        let lookup = voice
            .call(
                "memory__recall",
                &json!({"subject":subject,"query":"drink breakfast"}).to_string(),
            )
            .await;
        assert_eq!(lookup["facts"].as_array().unwrap().len(), count);
        if count > 0 {
            assert_eq!(lookup["facts"][0]["fact"], "Предпочитает латте");
        }
    }
    app.clear_chat().unwrap();
    let turn = app.start(Source::Chat).unwrap();
    app.chat(turn, "Сколько будет два плюс два?".into()).await;
    let panel = serde_json::to_value(app.snapshot()).unwrap();
    assert_eq!(panel["messages"][1]["text"], "Четыре.");
    app.plugins.shutdown().await;
}

impl Process {
    pub(crate) async fn realtime_fixture(root: &Path, id: &str, url: &str) -> Self {
        let project = Path::new(env!("CARGO_MANIFEST_DIR"));
        let manifest: Value = serde_json::from_slice(
            &fs::read(project.join("plugins").join(id).join("manifest.json")).unwrap(),
        )
        .unwrap();
        let module = fs::read(
            project
                .join("target/wasm-plugins")
                .join(format!("{id}.wasm")),
        )
        .unwrap();
        let mut manifest = install(root, manifest, &module);
        // Override only the destination of the verified package to reach the loopback peer.
        let socket = manifest.wasm_web_socket.as_mut().unwrap();
        socket.url = url.into();
        socket.domain_setting = None;
        let mut settings = goodwin_plugin::settings::SettingsData::default();
        settings.secrets.insert("key".into(), "fixture-key".into());
        settings.save(root).unwrap();
        let (process, registration) = plugin(root, root, &manifest).await;
        assert!(registration.realtime_voice);
        assert!(!registration.speech_streaming);
        if id == "gpt-live" {
            assert!(
                registration.providers.contains(&Capability::Chat) && registration.model_catalog
            );
        } else {
            assert!(registration.providers.is_empty() && !registration.chat_streaming);
        }
        process
    }
}

fn install(root: &Path, mut manifest: Value, module: &[u8]) -> Manifest {
    fs::create_dir_all(root.join("bin")).unwrap();
    fs::write(root.join("bin/plugin.wasm"), module).unwrap();
    fs::create_dir_all(root.join("ui")).unwrap();
    fs::write(root.join("ui/index.mjs"), "export default null;").unwrap();
    fs::write(root.join("ui/style.css"), "").unwrap();
    manifest["target"] = json!("wasm32");
    manifest["executable"] = json!("bin/plugin.wasm");
    fs::write(
        root.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    Manifest::read(root).unwrap()
}

fn package_archive(files: &[(&str, &[u8])]) -> Bytes {
    let gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gzip);
    for &(path, contents) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(contents.len() as u64);
        header.set_mode(0o644);
        tar.append_data(&mut header, path, contents).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap().into()
}

#[tokio::test]
async fn community_release_is_discovered_before_install_and_its_source_survives_restart() {
    use crate::{
        plugins::{Plugins, catalog::Action},
        station::Player,
    };
    use sha2::{Digest, Sha256};

    let mut manifest: Value = serde_json::from_str(include_str!(
        "../../../../plugins/openai-compatible/manifest.json"
    ))
    .unwrap();
    manifest["id"] = json!("community-provider");
    manifest["version"] = json!("1.0");
    manifest["target"] = json!("wasm32");
    manifest["executable"] = json!("bin/plugin.wasm");
    let archive = package_archive(&[
        ("manifest.json", &serde_json::to_vec(&manifest).unwrap()),
        ("bin/plugin.wasm", wasm!("openai-compatible")),
        ("ui/index.mjs", b"export default null;"),
        ("ui/style.css", b""),
    ]);
    let release = json!({"tag_name":"v1.0", "assets":[{
        "name":"community-provider-wasm32.tar.gz", "size":archive.len(),
        "digest":format!("sha256:{}", crate::checksum::hex(&Sha256::digest(&archive)))
    }]});
    let (base, server) = crate::test_support::serve(
        Router::new()
            .route(
                "/repos/author/provider/releases/latest",
                get(move || async { axum::Json(release) }),
            )
            .route(
                "/author/provider/releases/download/v1.0/community-provider-wasm32.tar.gz",
                get(move || async { archive }),
            ),
    )
    .await;
    let directory = tempfile::tempdir().unwrap();
    let plugins = Plugins::new(directory.path(), Player::new());
    let catalog = plugins.package_catalog().clone();
    let (entry, bytes) = tokio::task::spawn_blocking(move || {
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .build()
            .unwrap();
        let fetch = |url: &str, _: usize| {
            let path = url::Url::parse(url).unwrap();
            let response = client
                .get(format!("{base}{}", path.path()))
                .send()
                .unwrap()
                .error_for_status()
                .unwrap();
            Ok(response.bytes().unwrap().to_vec())
        };
        assert!(
            catalog
                .run_with(
                    Action::Add {
                        url: "https://github.com/author/provider".into()
                    },
                    fetch
                )
                .unwrap()
                .is_none()
        );
        catalog
            .run_with(
                Action::Install {
                    id: "community-provider".into(),
                    repository: "author/provider".into(),
                    version: "1.0".into(),
                    from: None,
                },
                fetch,
            )
            .unwrap()
            .unwrap()
    })
    .await
    .unwrap();
    assert!(plugins.catalog().is_empty());
    plugins.install(bytes.into(), Some(entry)).await.unwrap();
    plugins.shutdown().await;
    let restored = Plugins::new(directory.path(), Player::new());
    restored.restore().await;
    let list = serde_json::to_value(restored.catalog()).unwrap();
    assert_eq!(list[0]["id"], "community-provider");
    assert_eq!(list[0]["repository"], "author/provider");
    assert_eq!(list[0]["status"], "ready");
    let id = "community-provider";
    let store = crate::plugins::store::Store::new(directory.path());
    fs::write(store.slot(id).join("data/saved"), b"keep").unwrap();
    restored.set_enabled(id, false).await.unwrap();
    manifest["version"] = json!("1.10.0");
    let newer = package_archive(&[
        ("manifest.json", &serde_json::to_vec(&manifest).unwrap()),
        ("bin/plugin.wasm", wasm!("openai-compatible")),
        ("ui/index.mjs", b"export default null;"),
        ("ui/style.css", b""),
    ]);
    let release = json!({"tag_name":"v1.10.0","assets":[{
        "name":"community-provider-wasm32.tar.gz", "size":newer.len(),
        "digest":format!("sha256:{}", crate::checksum::hex(&Sha256::digest(&newer)))
    }]});
    let repo = "author/provider";
    let catalog = restored.package_catalog();
    catalog
        .run_with(
            Action::Check {
                repository: repo.into(),
            },
            |_, _| Ok(release.to_string().into_bytes()),
        )
        .unwrap();
    let list = serde_json::to_value(restored.package_list().unwrap()).unwrap();
    let candidate = list
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .unwrap();
    assert_eq!(candidate["update_status"], "available");
    let action = Action::Install {
        id: id.into(),
        repository: repo.into(),
        from: Some("1.0".into()),
        version: "1.10.0".into(),
    };
    let (entry, bytes) = catalog
        .run_with(action, |_, _| Ok(newer.to_vec()))
        .unwrap()
        .unwrap();
    restored.install(bytes.into(), Some(entry)).await.unwrap();
    let list = serde_json::to_value(restored.catalog()).unwrap();
    assert_eq!(list[0]["version"], "1.10.0");
    assert_eq!(list[0]["status"], "disabled");
    assert_eq!(list[0]["repository"], repo);
    assert_eq!(
        fs::read(store.slot(id).join("data/saved")).unwrap(),
        b"keep"
    );
    restored.shutdown().await;
    server.abort();
}

#[tokio::test]
async fn upload_commits_a_started_package_and_restores_data_after_a_failed_update() {
    fn archive(version: &str, module: &[u8]) -> Bytes {
        let mut manifest: Value = serde_json::from_str(include_str!(
            "../../../../plugins/openai-compatible/manifest.json"
        ))
        .unwrap();
        manifest["target"] = json!("wasm32");
        manifest["executable"] = json!("bin/plugin.wasm");
        manifest["version"] = json!(version);
        let manifest = serde_json::to_vec(&manifest).unwrap();
        // The manifest references these web assets.
        let files = [
            ("manifest.json", manifest.as_slice()),
            ("bin/plugin.wasm", module),
            ("ui/index.mjs", b"export default null;"),
            ("ui/style.css", b""),
        ];
        package_archive(&files)
    }

    use crate::plugins::Failure;
    let directory = tempfile::tempdir().unwrap();
    let plugins = crate::plugins::Plugins::new(directory.path(), crate::station::Player::new());
    let store = crate::plugins::store::Store::new(directory.path());
    let id = "openai-compatible";
    let slot = store.slot(id);
    let invalid = b"\0asm\x01\0\0\0";
    assert!(matches!(
        plugins.upload(archive("1.0.0", invalid)).await,
        Err(Failure::StartFailed)
    ));
    assert!(!slot.exists());
    assert!(plugins.catalog().is_empty());

    assert!(
        plugins
            .upload(archive("1.0.0", wasm!("openai-compatible")))
            .await
            .is_ok()
    );
    fs::write(slot.join("data/saved"), b"original").unwrap();
    assert!(matches!(
        plugins.upload(archive("2.0.0", invalid)).await,
        Err(Failure::RolledBack)
    ));
    assert_eq!(fs::read(slot.join("data/saved")).unwrap(), b"original");
    assert_eq!(
        Manifest::read(&slot.join("package")).unwrap().version,
        "1.0.0"
    );
    assert!(
        plugins
            .provider(crate::assistant::DEFAULT_PROVIDER, Capability::Chat)
            .is_some()
    );

    assert!(
        plugins
            .upload(archive("2.0.0", wasm!("openai-compatible")))
            .await
            .is_ok()
    );
    assert_eq!(fs::read(slot.join("data/saved")).unwrap(), b"original");
    assert_eq!(
        Manifest::read(&slot.join("package")).unwrap().version,
        "2.0.0"
    );
    assert!(!store.unresolved(id).unwrap());
    assert!(plugins.set_enabled(id, false).await.is_ok());
    assert!(plugins.set_enabled(id, false).await.is_ok());
    plugins.shutdown().await;
    plugins
        .restore_selected(&[crate::assistant::DEFAULT_PROVIDER])
        .await;
    let catalog = serde_json::to_value(plugins.catalog()).unwrap();
    assert_eq!(catalog[0]["status"], "disabled");
    assert!(catalog[0]["error"].is_null());
    assert!(
        plugins
            .provider(crate::assistant::DEFAULT_PROVIDER, Capability::Chat)
            .is_none()
    );
    assert!(
        plugins
            .upload(archive("3.0.0", wasm!("openai-compatible")))
            .await
            .is_ok()
    );
    assert_eq!(fs::read(slot.join("data/saved")).unwrap(), b"original");
    assert_eq!(
        serde_json::to_value(plugins.catalog()).unwrap()[0]["status"],
        "disabled"
    );
    assert!(plugins.set_enabled(id, true).await.is_ok());
    assert!(
        plugins
            .provider(crate::assistant::DEFAULT_PROVIDER, Capability::Chat)
            .is_some()
    );
    let revision = serde_json::to_value(plugins.catalog()).unwrap()[0]["revision"].clone();
    assert!(plugins.set_enabled(id, true).await.is_ok());
    assert_eq!(
        serde_json::to_value(plugins.catalog()).unwrap()[0]["revision"],
        revision
    );
    plugins.shutdown().await;
}

async fn plugin(root: &Path, data: &Path, manifest: &Manifest) -> (Process, Registration) {
    let (sound, _) = mpsc::channel(1);
    let (changes, _) = watch::channel(());
    Process::start(root, data, manifest, sound, changes, Default::default())
        .await
        .unwrap()
}

fn save_connection_fixture(data: &Path, endpoint: &str, key: &str) {
    let mut store = connections::Store::default();
    store
        .update(
            serde_json::from_value(json!({
                "name": "Fixture", "protocol": "openai", "baseUrl": endpoint, "key": key,
            }))
            .unwrap(),
            || Ok("fixture".into()),
        )
        .ok()
        .unwrap();
    store.save(data).unwrap();
}

#[tokio::test]
async fn assigned_provider_stays_offline_after_restart_until_vpn_is_deselected() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    let router = Router::new().route(
        "/v1/models",
        get(move || async move {
            count.fetch_add(1, Ordering::SeqCst);
            axum::Json(json!({"data":[{"id":"direct-model"}]}))
        }),
    );
    let (server, task) = crate::test_support::serve(router).await;
    let root = tempfile::tempdir().unwrap();
    let id = "openai-compatible";
    let slot = root.path().join("plugins/installed").join(id);
    let data = slot.join("data");
    fs::create_dir_all(&data).unwrap();
    install(
        &slot.join("package"),
        serde_json::from_str(include_str!(
            "../../../../plugins/openai-compatible/manifest.json"
        ))
        .unwrap(),
        wasm!("openai-compatible"),
    );
    save_connection_fixture(&data, &format!("{server}/v1"), "test-key");
    goodwin_plugin::save_json(&data.join(".goodwin-vpn.json"), &true).unwrap();
    let plugins = crate::plugins::Plugins::new(root.path(), crate::station::Player::new());
    plugins.restore().await;
    let provider = "openai-compatible:fixture";
    let _ = plugins.models(provider, Capability::Chat).await;
    assert_eq!(requests.load(Ordering::SeqCst), 0);
    assert_eq!(
        serde_json::to_value(plugins.catalog()).unwrap()[0]["vpn"],
        true
    );
    assert!(plugins.route_via_vpn(id, false).await.is_ok());
    let catalog = plugins
        .models(provider, Capability::Chat)
        .await
        .ok()
        .unwrap();
    assert_eq!(catalog.models[0].id, "direct-model");
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    assert!(plugins.route_via_vpn(id, true).await.is_err());
    plugins.shutdown().await;
    task.abort();
}

#[tokio::test]
async fn provider_catalog_larger_than_esp_guest_memory_is_processed_incrementally() {
    use goodwin_plugin::provider::{MODELS_METHOD, ModelCatalog, ModelsRequest};

    let router = Router::new().route(
        "/v1/models",
        get(|| async {
            let prefix =
                stream::once(async { Ok::<_, std::io::Error>(Bytes::from_static(b"{\"data\":[")) });
            let models = stream::iter((0..180).map(|id| {
                let separator = if id == 0 { "" } else { "," };
                Ok(Bytes::from(format!(
                    r#"{separator}{{"id":"test-{id}","description":"{}"}}"#,
                    "x".repeat(20 * 1024)
                )))
            }));
            let suffix = stream::once(async { Ok(Bytes::from_static(b"]}")) });
            Response::new(Body::from_stream(prefix.chain(models).chain(suffix)))
        }),
    );
    let (server, task) = crate::test_support::serve(router).await;
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir(&data).unwrap();
    let manifest = install(
        root.path(),
        serde_json::from_str(include_str!(
            "../../../../plugins/openai-compatible/manifest.json"
        ))
        .unwrap(),
        wasm!("openai-compatible"),
    );
    save_connection_fixture(&data, &format!("{server}/v1"), "");
    let host = services::Host::new(data, &manifest, Default::default()).unwrap();
    let instance = Instance::open_with_host(
        root.path().join(&manifest.executable),
        Some(host),
        3 * 1024 * 1024,
    )
    .await
    .unwrap();
    instance
        .call(json!({"id":1,"method":"initialize","params":{"apiVersion":1}}))
        .await
        .unwrap();
    let (reply, _): Reply = instance
        .invoke(
            plugin_rpc::Request {
                jsonrpc: "2.0",
                id: 2,
                method: MODELS_METHOD,
                params: ModelsRequest {
                    capability: Capability::Chat,
                },
                now: None,
                timer_clock: None,
            },
            Some(ProviderTarget::Connection("fixture".into())),
            CallLimits::MODELS,
            None,
            CallGuards::default(),
        )
        .await
        .unwrap()
        .unwrap();
    let catalog: ModelCatalog =
        serde_json::from_value(response(reply, 2).unwrap().unwrap()).unwrap();
    assert!(catalog.available);
    assert_eq!(catalog.models.len(), 180);
    assert_eq!(catalog.models[179].id, "test-179");
    task.abort();
}

#[tokio::test]
async fn wasm_providers_use_host_http_for_transcription_models_and_live_streams() {
    for router_protocol in [false, true] {
        let first_chat = Arc::new(Notify::new());
        let first_speech = Arc::new(Notify::new());
        let chat = first_chat.clone();
        let speech = first_speech.clone();
        let router = Router::new()
            .route(
                "/v1/models",
                get(move |request: HttpWireRequest| async move {
                    assert_eq!(request.headers()[header::AUTHORIZATION], "Bearer fixture");
                    if router_protocol {
                        assert!(request.uri().query().unwrap().starts_with("endpoints="));
                    }
                    axum::Json(json!({"data":[{"id":"fixture"}]}))
                }),
            )
            .route(
                "/v1/audio/transcriptions",
                post(move |headers: HeaderMap, body: Bytes| async move {
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture");
                    let content_type = headers[header::CONTENT_TYPE].to_str().unwrap();
                    if router_protocol {
                        assert_eq!(content_type, "application/json");
                        let body: Value = serde_json::from_slice(&body).unwrap();
                        let encoded = body["input_audio"]["data"].as_str().unwrap();
                        assert!(encoded.starts_with("UklGRg"));
                        assert_eq!(encoded.len(), MAX_RECORDING_BYTES.div_ceil(3) * 4);
                    } else {
                        assert!(content_type.starts_with("multipart/form-data;"));
                        assert!(body.windows(4).any(|bytes| bytes == b"RIFF"));
                        assert!(body.len() > MAX_RECORDING_BYTES);
                    }
                    axum::Json(json!({"text":"hello"}))
                }),
            )
            .route(
                "/v1/chat/completions",
                post(
                    move |headers: HeaderMap, axum::Json(body): axum::Json<Value>| {
                        let chat = chat.clone();
                        async move {
                            assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture");
                            assert_eq!(headers[header::ACCEPT], "text/event-stream");
                            assert_eq!(body["stream"], true);
                            streamed(
                                "text/event-stream",
                                b"data: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\n",
                                b"data: [DONE]\n\n",
                                chat,
                            )
                        }
                    },
                ),
            )
            .route(
                "/v1/audio/speech",
                post(move |headers: HeaderMap| {
                    let speech = speech.clone();
                    async move {
                        if headers
                            .get(header::ACCEPT)
                            .is_none_or(|value| value != "audio/pcm")
                        {
                            let silence = stream::iter(
                                (0..MAX_SPEECH_BYTES).step_by(16 * 1024).map(|offset| {
                                    static BLOCK: [u8; 16 * 1024] = [0; 16 * 1024];
                                    Ok::<_, std::io::Error>(Bytes::from_static(
                                        &BLOCK[..(MAX_SPEECH_BYTES - offset).min(BLOCK.len())],
                                    ))
                                }),
                            );
                            return Response::builder()
                                .header(header::CONTENT_TYPE, "audio/pcm")
                                .body(Body::from_stream(silence))
                                .unwrap();
                        }
                        streamed(
                            "audio/pcm;rate=16000;channels=2",
                            &[1, 2, 3, 4, 5],
                            &[6, 7, 8],
                            speech,
                        )
                    }
                }),
            )
            .layer(DefaultBodyLimit::max(6 * 1024 * 1024));
        let (server, task) = crate::test_support::serve(router).await;
        let root = tempfile::tempdir().unwrap();
        let manifest = install(
            root.path(),
            serde_json::from_str(include_str!(
                "../../../../plugins/openai-compatible/manifest.json"
            ))
            .unwrap(),
            wasm!("openai-compatible"),
        );
        let endpoint = format!("{server}/v1");
        // Load the fixture directly so OpenRouter traffic also uses the loopback server.
        let store: connections::Store = serde_json::from_value(json!({
            "revision": 1,
            "entries": {
                "fixture": {
                    "name": "Fixture",
                    "protocol": if router_protocol { "openrouter" } else { "openai" },
                    "base_url": endpoint,
                    "key": "fixture",
                },
            },
        }))
        .unwrap();
        store.save(root.path()).unwrap();

        let (process, registration) = plugin(root.path(), root.path(), &manifest).await;
        let provider = process.for_connection("fixture", !router_protocol);
        assert!(registration.chat_streaming && registration.model_catalog);
        let timer_root = tempfile::tempdir().unwrap();
        let timer_manifest = install(
            timer_root.path(),
            serde_json::from_str(include_str!("../../../../plugins/timers/manifest.json")).unwrap(),
            wasm!("timers"),
        );
        let (timers, _) = plugin(timer_root.path(), timer_root.path(), &timer_manifest).await;
        let mut wav = vec![0; MAX_RECORDING_BYTES];
        wav[..4].copy_from_slice(b"RIFF");
        let selection = serde_json::from_value(json!({"model":"fixture"})).unwrap();
        let transcript: goodwin_plugin::provider::Transcription = provider
            .provider(
                Capability::Transcription,
                TranscriptionRequest {
                    wav_base64: STANDARD.encode(wav),
                    language: "ru".into(),
                    selection,
                },
            )
            .await
            .unwrap();
        assert_eq!(transcript.text, "hello");
        let models = provider.models(Capability::Chat).await.unwrap();
        assert!(models.models.iter().any(|model| model.id == "fixture"));
        let mut chat = provider
            .stream_chat(
                &serde_json::from_value(json!({
                    "messages":[], "max_completion_tokens":16, "selection":{"model":"fixture"},
                }))
                .unwrap(),
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            timeout(Duration::from_secs(8), chat.next())
                .await
                .unwrap()
                .unwrap()
                .as_deref(),
            Some("hello")
        );
        timeout(
            Duration::from_secs(2),
            timers.call("http", json!({"method":"GET","path":"/timers","body":null})),
        )
        .await
        .unwrap()
        .unwrap();
        first_chat.notify_one();
        assert!(chat.next().await.unwrap().is_none());
        if !router_protocol {
            let mut speech = provider
                .stream_speech(SpeechRequest {
                    text: "hello".into(),
                    selection: serde_json::from_value(json!({"model":"fixture"})).unwrap(),
                })
                .unwrap()
                .unwrap();
            let first = timeout(Duration::from_secs(8), speech.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!((first.sample_rate, first.channels), (16_000, 2));
            assert_eq!(STANDARD.decode(first.pcm_base64).unwrap(), [1, 2, 3, 4]);
            first_speech.notify_one();
            assert_eq!(
                STANDARD
                    .decode(speech.next().await.unwrap().unwrap().pcm_base64)
                    .unwrap(),
                [5, 6, 7, 8]
            );
            assert!(speech.next().await.unwrap().is_none());
            let buffered: SpeechAudio = provider
                .provider(
                    Capability::Speech,
                    SpeechRequest {
                        text: "hello".into(),
                        selection: serde_json::from_value(json!({"model":"fixture"})).unwrap(),
                    },
                )
                .await
                .expect("WASM provider returns a maximum-length buffered PCM reply");
            assert_eq!(buffered.pcm_base64.len(), MAX_SPEECH_BYTES.div_ceil(3) * 4);
        }
        provider.stop().await;
        timers.stop().await;
        task.abort();
    }
}

fn streamed(
    content_type: &'static str,
    first: &'static [u8],
    last: &'static [u8],
    gate: Arc<Notify>,
) -> Response {
    let chunks = stream::once(async move { Ok::<_, std::io::Error>(Bytes::from_static(first)) })
        .chain(stream::once(async move {
            gate.notified().await;
            Ok(Bytes::from_static(last))
        }));
    Response::builder()
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from_stream(chunks))
        .unwrap()
}

#[tokio::test]
async fn stopping_wasm_plugin_cancels_http_header_and_body_waits() {
    for stall_headers in [true, false] {
        let entered = Arc::new(Notify::new());
        let upstream = entered.clone();
        let server = Router::new().route(
            "/v1/chat/completions",
            post(move || {
                let upstream = upstream.clone();
                async move {
                    if stall_headers {
                        upstream.notify_one();
                        return std::future::pending::<Response>().await;
                    }
                    streamed(
                        "text/event-stream",
                        b"data: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\n",
                        b"data: [DONE]\n\n",
                        upstream,
                    )
                }
            }),
        );
        let (address, server) = crate::test_support::serve(server).await;
        let root = tempfile::tempdir().unwrap();
        let manifest = install(
            root.path(),
            serde_json::from_str(include_str!(
                "../../../../plugins/openai-compatible/manifest.json"
            ))
            .unwrap(),
            wasm!("openai-compatible"),
        );
        save_connection_fixture(root.path(), &format!("{address}/v1"), "");
        let (process, _) = plugin(root.path(), root.path(), &manifest).await;
        let provider = process.for_connection("fixture", true);
        let mut chat = provider
            .stream_chat(
                &serde_json::from_value(json!({
                    "messages":[], "max_completion_tokens":16, "selection":{"model":"fixture"},
                }))
                .unwrap(),
            )
            .unwrap()
            .unwrap();
        if stall_headers {
            timeout(Duration::from_secs(8), entered.notified())
                .await
                .unwrap();
        } else {
            assert_eq!(
                timeout(Duration::from_secs(8), chat.next())
                    .await
                    .unwrap()
                    .unwrap()
                    .as_deref(),
                Some("hello")
            );
        }
        timeout(Duration::from_secs(2), process.stop())
            .await
            .expect("Stopping the plugin cancels a stalled upstream request");
        assert!(chat.next().await.is_err());
        server.abort();
    }
}

#[tokio::test]
async fn named_connections_route_independently_and_persist_after_restart() {
    let router = Router::new()
        .route(
            "/first/models",
            get(|headers: HeaderMap| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer first-key");
                axum::Json(json!({"data":[{"id":"first-model"}]}))
            }),
        )
        .route(
            "/second/models",
            get(|headers: HeaderMap| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer second-key");
                axum::Json(json!({"data":[{"id":"second-model"}]}))
            }),
        );
    let (server, task) = crate::test_support::serve(router).await;
    let root = tempfile::tempdir().unwrap();
    let installed = root.path().join("plugins/installed");
    let slot = installed.join("openai-compatible");
    fs::create_dir_all(slot.join("data")).unwrap();
    install(
        &slot.join("package"),
        serde_json::from_str(include_str!(
            "../../../../plugins/openai-compatible/manifest.json"
        ))
        .unwrap(),
        wasm!("openai-compatible"),
    );
    let plugins = crate::plugins::Plugins::new(root.path(), crate::station::Player::new());
    let router_provider = crate::assistant::DEFAULT_PROVIDER;
    plugins.restore_selected(&[router_provider]).await;
    assert!(
        plugins
            .provider(router_provider, Capability::Chat)
            .is_some()
    );
    assert!(
        plugins
            .provider("openai-compatible", Capability::Chat)
            .is_none()
    );

    let connections =
        serde_json::to_value(plugins.connections("openai-compatible").await.ok().unwrap()).unwrap();
    let [router] = connections.as_array().unwrap().as_slice() else {
        panic!("Expected the initial OpenRouter connection");
    };
    assert_eq!(router["providerId"], router_provider);
    assert_eq!(router["protocol"], "openrouter");
    assert_eq!(router["hasKey"], false);
    assert_eq!(router["speechStreaming"], false);
    assert!(router.get("key").is_none());

    let (first_id, _) = plugins.save_connection("openai-compatible", serde_json::from_value(json!({
        "name":"First server", "protocol":"openai", "baseUrl":format!("{server}/first"), "key":"first-key",
    })).unwrap()).await.ok().unwrap();
    let first_provider = format!("openai-compatible:{first_id}");
    let (id, views) = plugins.save_connection("openai-compatible", serde_json::from_value(json!({
        "name":"Second server", "protocol":"openai", "baseUrl":format!("{server}/second"), "key":"second-key",
    })).unwrap()).await.ok().unwrap();
    let provider = format!("openai-compatible:{id}");
    assert!(
        views
            .iter()
            .any(|connection| connection.provider_id == provider)
    );
    let first = plugins
        .models(&first_provider, Capability::Chat)
        .await
        .ok()
        .unwrap();
    let second = plugins
        .models(&provider, Capability::Chat)
        .await
        .ok()
        .unwrap();
    assert_eq!(first.models[0].id, "first-model");
    assert_eq!(second.models[0].id, "second-model");
    let (_, views) = plugins.save_connection("openai-compatible", serde_json::from_value(json!({
        "id": id, "name":"Renamed server", "protocol":"openai", "baseUrl":format!("{server}/second"),
    })).unwrap()).await.ok().unwrap();
    assert!(
        serde_json::to_string(&views)
            .unwrap()
            .contains("Renamed server")
    );
    let (stale, _) = plugins.provider(router_provider, Capability::Chat).unwrap();
    plugins
        .remove_connection("openai-compatible", "openrouter".into())
        .await
        .ok()
        .unwrap();
    assert!(
        plugins
            .provider(router_provider, Capability::Chat)
            .is_none()
    );
    let error = stale
        .models(Capability::Chat)
        .await
        .err()
        .expect("The removed connection rejects the stale request");
    assert!(error.to_string().contains("Plugin rejected the request"));
    assert!(stale.running());
    assert_eq!(
        plugins
            .models(&provider, Capability::Chat)
            .await
            .ok()
            .unwrap()
            .models[0]
            .id,
        "second-model"
    );
    plugins.shutdown().await;
    plugins.restore().await;
    assert!(
        plugins
            .provider(router_provider, Capability::Chat)
            .is_none()
    );
    assert_eq!(
        plugins
            .models(&provider, Capability::Chat)
            .await
            .ok()
            .unwrap()
            .models[0]
            .id,
        "second-model"
    );
    plugins.remove("openai-compatible").await.ok().unwrap();
    assert!(plugins.provider(&provider, Capability::Chat).is_none());
    plugins.shutdown().await;
    task.abort();
}

#[tokio::test]
async fn dataset_resumes_partial_uploads_without_the_panel_and_updates_labels_in_place() {
    use axum::{extract::Path as RoutePath, http::StatusCode, routing::put};
    use goodwin_plugin::settings::SettingsData;
    use std::sync::atomic::AtomicUsize;

    let (sent, mut received) = mpsc::channel(8);
    let calls = Arc::new(AtomicUsize::new(0));
    let router = Router::new().route(
        "/backup/{name}",
        put(
            move |RoutePath(name): RoutePath<String>, headers: HeaderMap, body: Bytes| {
                let sent = sent.clone();
                let attempt = calls.fetch_add(1, Ordering::SeqCst);
                async move {
                    assert_eq!(headers["authorization"], "Bearer fixture");
                    let object: Value = serde_json::from_slice(&body).unwrap();
                    sent.send((name, object)).await.unwrap();
                    // An asynchronous acceptance is not confirmation of storage.
                    if attempt == 1 {
                        StatusCode::ACCEPTED
                    } else {
                        StatusCode::CREATED
                    }
                }
            },
        ),
    );
    let (address, server) = crate::test_support::serve(router).await;
    let root = tempfile::tempdir().unwrap();
    let manifest = install(
        root.path(),
        serde_json::from_str(include_str!(
            "../../../../plugins/wake-dataset/manifest.json"
        ))
        .unwrap(),
        wasm!("wake-dataset"),
    );
    let data = tempfile::tempdir().unwrap();
    let mut settings = SettingsData::default();
    settings
        .values
        .insert("storage_url".into(), format!("{address}/backup").into());
    settings
        .values
        .insert("delete_uploaded".into(), true.into());
    settings
        .secrets
        .insert("storage_token".into(), "fixture".into());
    settings.save(data.path()).unwrap();

    let mut wav = goodwin_plugin::audio::wav_header(16_000, 1, 960)
        .unwrap()
        .to_vec();
    wav.extend([0; 960]);
    for (id, label) in [(1, "positive"), (2, "pending")] {
        let dir = data.path().join("clips").join(label);
        fs::create_dir_all(&dir).unwrap();
        let mut bytes = json!({
            "model":{"id":"fixture","wakeWord":"Go","kind":"micro","sha256":"abc"},
            "capturedAtMs": id, "sampleRate":16000, "frameSamples":480,
            "gain":1.0, "threshold":0.5, "scores":[0.6],
        })
        .to_string()
        .into_bytes();
        bytes.push(b'\n');
        bytes.extend(&wav);
        fs::write(dir.join(format!("{id}.clip")), bytes).unwrap();
    }

    let (dataset, _) = plugin(root.path(), data.path(), &manifest).await;
    let start = json!({"method":"POST", "path":"/upload", "body":null});
    let list = json!({"method":"GET", "path":"/clips", "body":null});
    assert_eq!(
        dataset.call("http", start.clone()).await.unwrap()["status"],
        202
    );
    let mut next = async || {
        timeout(Duration::from_secs(8), received.recv())
            .await
            .unwrap()
            .unwrap()
    };
    let (_, first) = next().await;
    let (name, second) = next().await;
    assert_eq!(first["clip"]["label"], "positive");
    assert_eq!(second["clip"]["label"], "pending");
    assert_eq!(
        STANDARD.decode(second["wav"].as_str().unwrap()).unwrap(),
        wav
    );
    let page = dataset.call("http", list.clone()).await.unwrap();
    assert_eq!(page["body"]["status"]["positive"], 0);
    assert_eq!(page["body"]["status"]["upload"]["pending"], 1);
    assert_eq!(page["body"]["status"]["upload"]["lastOk"], false);
    dataset.stop().await;

    settings.values.insert("auto_upload".into(), true.into());
    settings
        .values
        .insert("delete_uploaded".into(), false.into());
    settings.save(data.path()).unwrap();
    let (dataset, _) = plugin(root.path(), data.path(), &manifest).await;
    assert_eq!(next().await, (name.clone(), second));
    let page = dataset.call("http", list.clone()).await.unwrap();
    assert_eq!(page["body"]["status"]["upload"]["pending"], 0);
    assert_eq!(page["body"]["status"]["upload"]["lastOk"], true);
    dataset.stop().await;

    let (dataset, _) = plugin(root.path(), data.path(), &manifest).await;
    let page = dataset.call("http", list).await.unwrap();
    assert_eq!(page["body"]["status"]["upload"]["pending"], 0);
    assert_eq!(page["body"]["status"]["pending"], 1);
    dataset
        .call(
            "http",
            json!({"method":"PUT","path":"/clips/2","body":{"label":"negative"}}),
        )
        .await
        .unwrap();
    dataset.call("http", start).await.unwrap();
    let (updated_name, updated) = next().await;
    assert_eq!(updated_name, name);
    assert_eq!(updated["clip"]["label"], "negative");
    // Begin a new capture with an empty local queue and leave the panel closed.
    dataset
        .call(
            "http",
            json!({"method":"DELETE","path":"/clips/2","body":null}),
        )
        .await
        .unwrap();
    dataset
        .call(
            "http",
            json!({"method":"PUT","path":"/capture","body":{"enabled":true}}),
        )
        .await
        .unwrap();
    let subscription = dataset.wake_subscription().unwrap();
    let frame = Event::Frame(Frame {
        stream: 7,
        index: 0,
        model: Model {
            id: "fixture".into(),
            wake_word: "Go".into(),
            kind: "micro".into(),
            sha256: "abc".into(),
        },
        ended_at_ms: 10_000,
        sample_rate: 16_000,
        gain: 1.0,
        threshold: 0.5,
        score: 0.6,
        pcm: STANDARD.encode([0; 960]),
    });
    dataset.observe_wake(subscription, &frame).unwrap();
    dataset
        .observe_wake(subscription, &Event::End { stream: 7 })
        .unwrap();
    let (fresh_name, fresh) = next().await;
    assert_ne!(fresh_name, name);
    assert_eq!(fresh["clip"]["label"], "pending");
    assert_eq!(fresh["clip"]["info"]["capturedAtMs"], 9970);
    dataset.stop().await;
    server.abort();
}

#[tokio::test]
async fn wasm_dataset_captures_audio_and_reopens_saved_clips() {
    let root = tempfile::tempdir().unwrap();
    let manifest = install(
        root.path(),
        serde_json::from_str(include_str!(
            "../../../../plugins/wake-dataset/manifest.json"
        ))
        .unwrap(),
        wasm!("wake-dataset"),
    );
    let data = tempfile::tempdir().unwrap();
    let (dataset, registration) = plugin(root.path(), data.path(), &manifest).await;
    assert!(registration.wake_events);
    assert_eq!(dataset.wake_subscription(), None);
    dataset
        .call(
            "http",
            json!({"method":"PUT", "path":"/capture", "body":{"enabled":true}}),
        )
        .await
        .unwrap();
    let subscription = dataset.wake_subscription().unwrap();
    let frame = Event::Frame(Frame {
        stream: 10,
        index: 0,
        model: Model {
            id: "fixture".into(),
            wake_word: "Goodwin".into(),
            kind: "micro".into(),
            sha256: "abc".into(),
        },
        ended_at_ms: 1000,
        sample_rate: 16_000,
        gain: 2.0,
        threshold: 0.4,
        score: 0.5,
        pcm: STANDARD.encode((-20_000_i16).to_le_bytes().repeat(1280)),
    });
    dataset.observe_wake(subscription, &frame).unwrap();
    dataset
        .observe_wake(subscription, &Event::End { stream: 10 })
        .unwrap();
    let list = dataset
        .call(
            "http",
            json!({"method":"GET", "path":"/clips", "body":null}),
        )
        .await
        .unwrap();
    let id = list["body"]["clips"][0]["id"].as_u64().unwrap();
    assert_eq!(list["body"]["clips"][0]["info"]["gainApplied"], true);
    let status = &list["body"]["status"];
    assert_eq!(status["storageMiB"], 4);
    assert_eq!(status["maxStorageMiB"], 128);
    assert_eq!(status["storageLimitBytes"], 4 * 1024 * 1024);
    dataset
        .call(
            "http",
            json!({"method":"PUT", "path":format!("/clips/{id}"), "body":{"label":"positive"}}),
        )
        .await
        .unwrap();
    dataset.stop().await;
    let (dataset, _) = plugin(root.path(), data.path(), &manifest).await;
    let restored = dataset.wake_subscription().unwrap();
    dataset.observe_wake(restored, &frame).unwrap();
    dataset
        .observe_wake(restored, &Event::End { stream: 10 })
        .unwrap();
    let list = dataset
        .call(
            "http",
            json!({"method":"GET", "path":"/clips", "body":null}),
        )
        .await
        .unwrap();
    assert_eq!(list["body"]["status"]["collecting"], true);
    assert_eq!(list["body"]["status"]["pending"], 1);
    assert_eq!(list["body"]["status"]["positive"], 1);
    assert!(
        data.path()
            .join(format!("clips/positive/{id}.clip"))
            .is_file()
    );
    let audio = dataset
        .call(
            "http",
            json!({"method":"GET", "path":format!("/clips/{id}/audio"), "body":null}),
        )
        .await
        .unwrap();
    let wav = STANDARD
        .decode(audio["body"]["wav"].as_str().unwrap())
        .unwrap();
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(wav.len(), 44 + 2560);
    assert_eq!(&wav[44..], &i16::MIN.to_le_bytes().repeat(1280));
    dataset
        .call(
            "http",
            json!({"method":"PUT", "path":"/capture", "body":{"enabled":false}}),
        )
        .await
        .unwrap();
    dataset.stop().await;
    let (dataset, _) = plugin(root.path(), data.path(), &manifest).await;
    assert_eq!(dataset.wake_subscription(), None);
    dataset.stop().await;
}
