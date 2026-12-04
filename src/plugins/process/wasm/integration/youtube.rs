use super::*;
use crate::station::Player;
use axum::Json;

#[tokio::test]
async fn youtube_wasm_searches_and_requests_a_track_with_innertube() {
    let (observed, mut requests) = mpsc::channel(4);
    let router = Router::new()
        .route(
            "/search",
            post({
                let observed = observed.clone();
                move |Json(body): Json<Value>| async move {
                    assert_eq!(body["query"], "Кино Группа крови");
                    observed.send("search").await.unwrap();
                    Json(
                        json!({"contents":{"twoColumnSearchResultsRenderer":{"primaryContents":{
                            "sectionListRenderer":{"contents":[{"itemSectionRenderer":{"contents":[
                                {"videoRenderer":{"videoId":"abcdefghijk"}}
                            ]}}]}
                        }}}}),
                    )
                }
            }),
        )
        .route(
            "/player",
            post(move |Json(body): Json<Value>| async move {
                assert_eq!(body["videoId"], "abcdefghijk");
                let client = body["context"]["client"]["clientName"].as_str().unwrap();
                match client {
                    "ANDROID_VR" => observed.send("anonymous").await.unwrap(),
                    "WEB" => observed.send("account").await.unwrap(),
                    _ => panic!("unexpected InnerTube client"),
                }
                Json(json!({"playabilityStatus":{"status":"LOGIN_REQUIRED"}}))
            }),
        );
    let (server, task) = crate::test_support::serve(router).await;
    let root = tempfile::tempdir().unwrap();
    let mut manifest = install(
        root.path(),
        serde_json::from_str(include_str!("../../../../../plugins/youtube/manifest.json")).unwrap(),
        wasm!("youtube"),
    );
    // The production manifest and media scope were verified before substituting the loopback API.
    let http = manifest.wasm_http.as_mut().unwrap();
    http.base_url = Some(server);
    http.youtube_cookie_setting = None;
    goodwin_plugin::settings::SettingsData::default()
        .save(root.path())
        .unwrap();
    let (sound, _) = mpsc::channel(1);
    let (changes, _) = watch::channel(());
    let (process, _) = Process::start(
        root.path(),
        root.path(),
        &manifest,
        sound,
        changes,
        Network {
            player: Some(Player::new()),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    let ambiguous = json!({"name":"play","voiceTurn":1,"arguments":{"query":"Кино","url":"https://youtu.be/abcdefghijk"}});
    assert_eq!(
        process.call("tool", ambiguous).await.unwrap()["error"],
        "invalid_arguments"
    );
    let play = json!({"name":"play","voiceTurn":1,"arguments":{"query":" Кино Группа крови "}});
    assert_eq!(
        process.call("tool", play).await.unwrap()["status"],
        "starting"
    );
    for expected in ["search", "anonymous", "account"] {
        assert_eq!(
            timeout(Duration::from_secs(3), requests.recv())
                .await
                .unwrap(),
            Some(expected)
        );
    }
    let status = json!({"name":"control","voiceTurn":1,"arguments":{"action":"status"}});
    let failure = timeout(Duration::from_secs(3), async {
        loop {
            let reply = process.call("tool", status.clone()).await.unwrap();
            if reply["status"] != "starting" {
                break reply;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(failure, json!({"status":"failed","error":"login_required"}));
    task.abort();
}
