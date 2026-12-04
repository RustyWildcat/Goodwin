use std::{
    collections::HashMap,
    fs,
    net::{Ipv4Addr, SocketAddrV4},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    body::{to_bytes, Body},
    extract::{Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    Router,
};
use reqwest::{Client, Url};
use rustls::pki_types::pem::PemObject;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

const ACCESS_COOKIE: &str = "goodwin_companion_panel";
const FRAME_PATH: &str = "/companion/plugin-frame";
const PANEL_DOCUMENT: &str = "companion-panel.html";
const PLUGIN_DOCUMENT: &str = "companion-plugin.html";
const MAX_FRAMES: usize = 64;

#[derive(Clone)]
pub struct PanelHost {
    app: AppHandle,
    authority: String,
    active: Arc<Mutex<Option<Connection>>>,
    sessions: Arc<Mutex<Sessions>>,
}

#[derive(Clone)]
struct Device {
    origin: Url,
    http: Client,
}

struct Connection {
    device: Device,
    access: Uuid,
    entry: Option<Uuid>,
    landing: &'static str,
    frames: HashMap<Uuid, String>,
    profiles: Vec<Profile>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Profile {
    id: String,
    name: String,
    address: Url,
    mode: String,
    certificate: Option<String>,
}

struct Sessions {
    path: PathBuf,
    cookies: HashMap<String, SessionCookie>,
}

#[derive(Deserialize, Serialize)]
struct SessionCookie {
    value: String,
    expires: u64,
}

#[derive(Deserialize)]
struct PluginFrame {
    id: String,
    revision: String,
}

impl PanelHost {
    pub fn start(app: AppHandle) -> Result<Self, Box<dyn std::error::Error>> {
        let directory = app.path().app_local_data_dir()?;
        fs::create_dir_all(&directory)?;
        let port_path = directory.join("panel-port");
        let saved_port = fs::read_to_string(&port_path)
            .ok()
            .and_then(|value| value.parse::<u16>().ok())
            .filter(|port| *port >= 1024)
            .unwrap_or_default();
        let bind = |port| std::net::TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
        let listener = bind(saved_port).or_else(|_| bind(0))?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let _ = fs::write(port_path, address.port().to_string());
        let host = Self {
            app,
            authority: address.to_string(),
            active: Arc::default(),
            sessions: Arc::new(Mutex::new(Sessions::read(
                directory.join("panel-sessions.json"),
            ))),
        };
        let service = Router::new().fallback(serve).with_state(host.clone());
        tauri::async_runtime::spawn(async move {
            if let Ok(listener) = tokio::net::TcpListener::from_std(listener) {
                let _ = axum::serve(listener, service).await;
            }
        });
        Ok(host)
    }

    fn origin(&self) -> String {
        format!("http://{}", self.authority)
    }

    pub fn serves(&self, url: &Url) -> bool {
        url.origin().ascii_serialization() == self.origin()
    }

    pub fn open(
        &self,
        url: Url,
        certificate: Option<&str>,
        profiles: Vec<Profile>,
    ) -> Result<String, String> {
        self.open_at(url, certificate, profiles, "/")
    }

    fn open_at(
        &self,
        url: Url,
        certificate: Option<&str>,
        profiles: Vec<Profile>,
        landing: &'static str,
    ) -> Result<String, String> {
        let device = Device::new(url, certificate)?;
        let entry = Uuid::new_v4();
        *self.active.lock().unwrap() = Some(Connection {
            device,
            access: Uuid::new_v4(),
            entry: Some(entry),
            landing,
            frames: HashMap::new(),
            profiles,
        });
        Ok(format!("{}/companion/open/{entry}", self.origin()))
    }

    fn activate(&self, entry: &str) -> Response {
        let Ok(entry) = Uuid::parse_str(entry) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let mut active = self.active.lock().unwrap();
        let Some(connection) = active
            .as_mut()
            .filter(|connection| connection.entry == Some(entry))
        else {
            return StatusCode::NOT_FOUND.into_response();
        };
        connection.entry = None;
        let body = format!("<!doctype html><meta name=\"referrer\" content=\"no-referrer\"><meta http-equiv=\"refresh\" content=\"0;url={}\">", connection.landing);
        (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8".to_owned()),
                (
                    header::SET_COOKIE,
                    format!(
                        "{ACCESS_COOKIE}={}; Path=/; HttpOnly; SameSite=Strict",
                        connection.access
                    ),
                ),
                (header::REFERRER_POLICY, "no-referrer".to_owned()),
                (header::CACHE_CONTROL, "no-store".to_owned()),
            ],
            body,
        )
            .into_response()
    }

    fn asset(&self, path: &str) -> Response {
        let path = path.trim_start_matches('/');
        if !self
            .app
            .asset_resolver()
            .iter()
            .any(|(key, _)| key.as_ref().trim_start_matches('/') == path)
        {
            return StatusCode::NOT_FOUND.into_response();
        }
        let Some(asset) = self.app.asset_resolver().get(path.to_owned()) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        ([(header::CONTENT_TYPE, asset.mime_type)], asset.bytes).into_response()
    }

    async fn proxy(&self, device: Device, request: Request, path: &str, prefix: &str) -> Response {
        let Some(url) = device.url(path, prefix) else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        let api = prefix == "/api/";
        let (parts, body) = request.into_parts();
        let mut upstream = device.http.request(parts.method.clone(), url.clone());
        if let Some(value) = self.sessions.lock().unwrap().header(&url) {
            upstream = upstream.header(header::COOKIE, value);
        }
        if api && parts.method != Method::GET && parts.method != Method::HEAD {
            upstream =
                upstream.header(header::ORIGIN, device.origin.origin().ascii_serialization());
            if let Some(value) = parts.headers.get(header::CONTENT_TYPE) {
                upstream = upstream.header(header::CONTENT_TYPE, value);
            }
            if let Some(value) = parts.headers.get(header::CONTENT_LENGTH) {
                upstream = upstream.header(header::CONTENT_LENGTH, value);
            }
            upstream = upstream.body(reqwest::Body::wrap_stream(body.into_data_stream()));
        }
        let Ok(response) = upstream.send().await else {
            return (
                StatusCode::BAD_GATEWAY,
                axum::Json(serde_json::json!({ "error": "connection" })),
            )
                .into_response();
        };
        if response.status().is_redirection() && response.status() != StatusCode::NOT_MODIFIED {
            return StatusCode::BAD_GATEWAY.into_response();
        }
        let headers = response.headers();
        if api {
            self.sessions
                .lock()
                .unwrap()
                .store(&url, headers.get_all(header::SET_COOKIE).iter());
        }
        let mut outgoing = Response::builder()
            .status(response.status())
            .header(header::CACHE_CONTROL, "no-store")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
        for name in [
            header::CONTENT_TYPE,
            header::CONTENT_DISPOSITION,
            header::CONTENT_LENGTH,
        ] {
            if let Some(value) = headers.get(&name) {
                outgoing = outgoing.header(name, value);
            }
        }
        if api {
            outgoing = outgoing.header(
                header::CONTENT_SECURITY_POLICY,
                "sandbox; default-src 'none'; frame-ancestors 'none'",
            );
        } else {
            outgoing = outgoing
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .header(header::CONTENT_SECURITY_POLICY, self.plugin_policy())
                .header(header::REFERRER_POLICY, "no-referrer");
        }
        outgoing
            .body(Body::from_stream(response.bytes_stream()))
            .unwrap()
    }

    fn plugin_policy(&self) -> String {
        let origin = self.origin();
        format!("sandbox allow-scripts; default-src 'none'; script-src {origin}; style-src {origin} 'unsafe-inline'; img-src {origin} data: blob:; font-src {origin} data:; frame-ancestors {origin}; base-uri 'none'; form-action 'none'")
    }
}

impl Device {
    fn new(url: Url, certificate: Option<&str>) -> Result<Self, String> {
        if !matches!(url.scheme(), "http" | "https")
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("Invalid panel address".into());
        }
        let mut roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        if let Some(certificate) = certificate.filter(|value| !value.trim().is_empty()) {
            let certificates =
                rustls::pki_types::CertificateDer::pem_slice_iter(certificate.as_bytes());
            let mut found = false;
            for certificate in certificates {
                roots
                    .add(certificate.map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
                found = true;
            }
            if !found {
                return Err("Invalid server certificate".into());
            }
        }
        let tls = rustls::ClientConfig::builder_with_provider(
            rustls::crypto::ring::default_provider().into(),
        )
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let http = Client::builder()
            .use_preconfigured_tls(tls)
            .connect_timeout(Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { origin: url, http })
    }

    fn url(&self, path: &str, prefix: &str) -> Option<Url> {
        if !path.starts_with(prefix) {
            return None;
        }
        let url = self.origin.join(path).ok()?;
        (url.origin() == self.origin.origin()
            && url.path().starts_with(prefix)
            && url.fragment().is_none())
        .then_some(url)
    }
}

impl Sessions {
    fn read(path: PathBuf) -> Self {
        let mut cookies: HashMap<String, SessionCookie> = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        cookies.retain(|_, cookie| cookie.expires > now());
        Self { path, cookies }
    }

    fn header(&self, url: &Url) -> Option<String> {
        let cookie = self.cookies.get(&url.origin().ascii_serialization())?;
        (cookie.expires > now()).then(|| cookie.value.clone())
    }

    fn store<'a>(&mut self, url: &Url, headers: impl Iterator<Item = &'a HeaderValue>) {
        for value in headers.filter_map(|value| value.to_str().ok()) {
            let mut parts = value.split(';');
            let Some((name, token)) = parts.next().and_then(|item| item.split_once('=')) else {
                continue;
            };
            if name != "goodwin_session"
                && (name != "__Host-goodwin_server" || url.scheme() != "https")
            {
                continue;
            }
            let Some(age) =
                parts.find_map(|part| part.trim().strip_prefix("Max-Age=")?.parse::<u64>().ok())
            else {
                continue;
            };
            let key = url.origin().ascii_serialization();
            if age == 0 || token.is_empty() {
                self.cookies.remove(&key);
            } else if token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            {
                self.cookies.insert(
                    key,
                    SessionCookie {
                        value: format!("{name}={token}"),
                        expires: now().saturating_add(age),
                    },
                );
            }
            if let Some(dir) = self.path.parent() {
                let _ = fs::create_dir_all(dir);
            }
            if let Ok(bytes) = serde_json::to_vec(&self.cookies) {
                let temp = self.path.with_extension("tmp");
                if fs::write(&temp, bytes).is_ok() {
                    let _ = fs::rename(temp, &self.path);
                }
            }
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn atom(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn cookie(request: &Request) -> Option<Uuid> {
    request
        .headers()
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .find_map(|value| {
            Uuid::parse_str(value.trim().strip_prefix("goodwin_companion_panel=")?).ok()
        })
}

fn authorize(active: &mut Option<Connection>, access: Option<Uuid>) -> Option<&mut Connection> {
    active
        .as_mut()
        .filter(|connection| Some(connection.access) == access && connection.entry.is_none())
}

async fn serve(State(host): State<PanelHost>, request: Request) -> Response {
    let target = request
        .uri()
        .path_and_query()
        .map(ToString::to_string)
        .unwrap_or_default();
    let path = request.uri().path().to_owned();
    let method = request.method().clone();
    if request
        .headers()
        .get(header::HOST)
        .and_then(|header| header.to_str().ok())
        != Some(&host.authority)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if method == Method::GET {
        if let Some(entry) = path.strip_prefix("/companion/open/") {
            return host.activate(entry);
        }
        if path.starts_with("/assets/")
            || matches!(
                path.as_str(),
                "/plugin-runtime-v1.js" | "/openrouter-models.js"
            )
        {
            let mut response = host.asset(&path);
            response.headers_mut().insert(
                header::ACCESS_CONTROL_ALLOW_ORIGIN,
                HeaderValue::from_static("*"),
            );
            response.headers_mut().insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            return response;
        }
        if let Some(frame) = path.strip_prefix(&format!("{FRAME_PATH}/")) {
            return frame_resource(&host, request, &target, frame).await;
        }
    }
    let origin = host.origin();
    if request
        .headers()
        .get(header::ORIGIN)
        .is_some_and(|header| header != origin.as_str())
        || request
            .headers()
            .get("sec-fetch-site")
            .is_some_and(|header| header == "cross-site")
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let access = cookie(&request);
    if path == FRAME_PATH && method == Method::POST {
        let Ok(body) = to_bytes(request.into_body(), 4096).await else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        let Ok(frame) = serde_json::from_slice::<PluginFrame>(&body) else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        if !atom(&frame.id) || !atom(&frame.revision) {
            return StatusCode::BAD_REQUEST.into_response();
        }
        let mut active = host.active.lock().unwrap();
        let Some(connection) = authorize(&mut active, access) else {
            return StatusCode::FORBIDDEN.into_response();
        };
        if connection.frames.len() >= MAX_FRAMES {
            return StatusCode::TOO_MANY_REQUESTS.into_response();
        }
        let ticket = Uuid::new_v4();
        connection.frames.insert(
            ticket,
            format!("/plugin-assets/{}/{}/", frame.id, frame.revision),
        );
        return axum::Json(
            serde_json::json!({ "url": format!("{FRAME_PATH}/{ticket}/index.html") }),
        )
        .into_response();
    }
    let (device, profiles) = {
        let mut active = host.active.lock().unwrap();
        let Some(connection) = authorize(&mut active, access) else {
            return StatusCode::FORBIDDEN.into_response();
        };
        if method == Method::DELETE {
            if let Some(ticket) = path
                .strip_prefix(&format!("{FRAME_PATH}/"))
                .and_then(|value| Uuid::parse_str(value).ok())
            {
                connection.frames.remove(&ticket);
                return StatusCode::NO_CONTENT.into_response();
            }
        }
        (connection.device.clone(), connection.profiles.clone())
    };
    if path.starts_with("/api/") {
        return host.proxy(device, request, &target, "/api/").await;
    }
    if path == "/companion/invite-speaker" && method == Method::POST {
        let Ok(body) = to_bytes(request.into_body(), 4096).await else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        let Ok(id) = serde_json::from_slice::<String>(&body) else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        let Some(profile) = profiles
            .iter()
            .find(|profile| profile.id == id && profile.mode == "speaker")
        else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let mut target = profile.address.clone();
        target.set_path("/");
        return match host.open_at(
            target.clone(),
            profile.certificate.as_deref(),
            profiles.clone(),
            "/settings/home-server",
        ) {
            Ok(url) => axum::Json(
                serde_json::json!({ "url": url, "origin": target.origin().ascii_serialization() }),
            )
            .into_response(),
            Err(_) => StatusCode::BAD_REQUEST.into_response(),
        };
    }
    if method != Method::GET {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    if path == "/companion/target" {
        return axum::Json(serde_json::json!({ "origin": device.origin.origin().ascii_serialization(), "profiles": profiles })).into_response();
    }
    let mut response = host.asset(PANEL_DOCUMENT);
    response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(
        "default-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self' data:; img-src 'self' data: blob:; frame-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"
    ));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn frame_resource(
    host: &PanelHost,
    request: Request,
    target: &str,
    frame_path: &str,
) -> Response {
    let Some((ticket, path)) = frame_path.split_once('/') else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(ticket) = Uuid::parse_str(ticket) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let (device, prefix) = {
        let active = host.active.lock().unwrap();
        let Some(connection) = active.as_ref() else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let Some(prefix) = connection.frames.get(&ticket) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        (connection.device.clone(), prefix.clone())
    };
    if path == "index.html" {
        let mut response = host.asset(PLUGIN_DOCUMENT);
        response.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_str(&host.plugin_policy()).unwrap(),
        );
        response.headers_mut().insert(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        );
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        return response;
    }
    let Some(asset) = target.strip_prefix(&format!("{FRAME_PATH}/{ticket}/assets/")) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    host.proxy(device, request, &format!("{prefix}{asset}"), &prefix)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_paths_stay_on_the_selected_server_and_inside_the_exported_prefix() {
        let device = Device::new("http://127.0.0.1:8787/".parse().unwrap(), None).unwrap();
        let api = device.url("/api/state?from=1", "/api/").unwrap();
        assert_eq!(api.as_str(), "http://127.0.0.1:8787/api/state?from=1");
        let prefix = "/plugin-assets/test/v1/";
        assert!(device
            .url("/plugin-assets/test/v1/ui/index.mjs", prefix)
            .is_some());
        assert!(device
            .url("/plugin-assets/test/v1/%2e%2e/v2/ui/index.mjs", prefix)
            .is_none());
        assert!(device.url("//localhost/api/state", "/api/").is_none());
    }

    #[test]
    fn a_panel_session_is_scoped_to_the_origin_including_the_port() {
        let sessions = Sessions {
            path: PathBuf::new(),
            cookies: HashMap::from([(
                "http://127.0.0.1:8787".into(),
                SessionCookie {
                    value: "goodwin_session=test".into(),
                    expires: now() + 10,
                },
            )]),
        };
        assert!(sessions
            .header(&"http://127.0.0.1:8787/api/state".parse().unwrap())
            .is_some());
        assert!(sessions
            .header(&"http://127.0.0.1:8888/api/state".parse().unwrap())
            .is_none());
        assert!(sessions
            .header(&"https://127.0.0.1:8787/api/state".parse().unwrap())
            .is_none());
    }
}
