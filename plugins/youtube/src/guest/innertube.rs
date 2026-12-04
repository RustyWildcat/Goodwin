use goodwin_plugin::{
    error::{Result, ensure},
    services::{HttpBody, HttpRequest, HttpResponse, Request, guest},
};
use serde_json::{Value, json};

const WEB_VERSION: &str = "2.20261112.01.00";
const WEB_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/132.0.0.0 Safari/537.36";
const VR_VERSION: &str = "1.65.10";
const VR_AGENT: &str = "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220705.009.A1) gzip";
const RESPONSE_LIMIT: usize = 2 * 1024 * 1024;
type Outcome<T> = std::result::Result<T, &'static str>;

pub(super) struct Track {
    pub url: String,
    pub title: Option<String>,
    pub user_agent: &'static str,
}

pub(super) fn search(query: &str) -> Outcome<String> {
    let result = post(
        "search",
        WEB_AGENT,
        true,
        json!({
            "context":{"client":web()}, "query":query,
        }),
    )?;
    let primary = &result["contents"]["twoColumnSearchResultsRenderer"]["primaryContents"];
    first_video(primary, 0)
        .map(str::to_owned)
        .ok_or("no_search_results")
}

fn first_video(value: &Value, depth: usize) -> Option<&str> {
    if depth > 16 {
        return None;
    }
    if let Some(renderer) = value.get("videoRenderer") {
        return renderer["videoId"].as_str().filter(|id| valid_id(id));
    }
    if let Some(items) = value.as_array() {
        return items.iter().find_map(|item| first_video(item, depth + 1));
    }
    ["sectionListRenderer", "itemSectionRenderer", "contents"]
        .iter()
        .filter_map(|key| value.get(key))
        .find_map(|item| first_video(item, depth + 1))
}

pub(super) fn resolve(id: &str, authenticated: bool) -> Outcome<Track> {
    let (client, user_agent) = if authenticated {
        (web(), WEB_AGENT)
    } else {
        (
            json!({"clientName":"ANDROID_VR","clientVersion":VR_VERSION,"osName":"Android","osVersion":"12L","androidSdkVersion":32,"deviceModel":"Quest 3","hl":"en","gl":"US"}),
            VR_AGENT,
        )
    };
    let result = post(
        "player",
        user_agent,
        authenticated,
        json!({
            "context":{"client":client}, "videoId":id,
        }),
    )?;
    match result["playabilityStatus"]["status"].as_str() {
        Some("OK") => {}
        Some("LOGIN_REQUIRED" | "AGE_CHECK_REQUIRED" | "CONTENT_CHECK_REQUIRED") => {
            return Err("login_required");
        }
        _ => return Err("video_unavailable"),
    }
    let url = result["streamingData"]["adaptiveFormats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|format| {
            let mime = format["mimeType"].as_str()?;
            if !mime.starts_with("audio/webm") || !mime.contains("opus") {
                return None;
            }
            let url = format["url"].as_str().filter(|url| url.len() <= 4096)?;
            Some((format["bitrate"].as_u64().unwrap_or_default(), url))
        })
        .max_by_key(|(bitrate, _)| *bitrate)
        .map(|(_, url)| url.to_owned())
        .ok_or("no_audio_stream")?;
    let title = result["videoDetails"]["title"].as_str().map(|title| {
        title
            .chars()
            .filter(|char| !char.is_control())
            .take(200)
            .collect()
    });
    Ok(Track {
        url,
        title,
        user_agent,
    })
}

fn web() -> Value {
    json!({"clientName":"WEB","clientVersion":WEB_VERSION,"hl":"en","gl":"US"})
}

fn post(path: &str, agent: &str, authenticated: bool, data: Value) -> Outcome<Value> {
    let request = HttpRequest {
        path: vec![path.into()],
        get: false,
        query: vec![("prettyPrint".into(), "false".into())],
        accept: None,
        timeout_ms: 2400,
        body: HttpBody::ClientJson {
            user_agent: agent.into(),
            authenticated,
        },
    };
    let input = serde_json::to_vec(&data).map_err(|_| "youtube_request_failed")?;
    let head = guest::call_vec(Request::HttpStart { request }, &input, 2048)
        .map_err(|_| "youtube_unavailable")?;
    let result = read_reply(&head);
    guest::call(Request::HttpClose, &[], &mut []).map_err(|_| "youtube_unavailable")?;
    result
}

fn read_reply(head: &[u8]) -> Outcome<Value> {
    let head: HttpResponse =
        goodwin_plugin::json_codec::from_slice(head).map_err(|_| "youtube_invalid_response")?;
    match head.status {
        200 => read_body().map_err(|_| "youtube_invalid_response"),
        401 | 403 => Err("login_required"),
        429 => Err("youtube_rate_limited"),
        _ => Err("youtube_unavailable"),
    }
}

fn read_body() -> Result<Value> {
    let mut body = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        let count = guest::http_read(&mut chunk)?;
        if count == 0 {
            break;
        }
        ensure!(
            body.len() + count <= RESPONSE_LIMIT,
            "InnerTube response is too large"
        );
        body.extend_from_slice(&chunk[..count]);
    }
    Ok(serde_json::from_slice(&body)?)
}

fn valid_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub(super) fn video_id(url: &str) -> Option<&str> {
    let (host, rest) = url.strip_prefix("https://")?.split_once('/')?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let id = match (host, path) {
        ("youtu.be", path) => path.split('#').next()?,
        ("youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com", "watch") => {
            let mut ids = query
                .split('#')
                .next()?
                .split('&')
                .filter_map(|part| part.strip_prefix("v="));
            let id = ids.next()?;
            if ids.next().is_some() {
                return None;
            }
            id
        }
        ("youtube.com" | "www.youtube.com" | "m.youtube.com", path) => path
            .strip_prefix("shorts/")
            .or_else(|| path.strip_prefix("live/"))?
            .split('#')
            .next()?,
        _ => return None,
    };
    valid_id(id).then_some(id)
}
