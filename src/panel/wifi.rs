use std::{
    fs::File,
    io::{BufRead, BufReader},
    net::Ipv4Addr,
    num::NonZeroU32,
    os::unix::net::UnixDatagram,
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use axum::{extract::State, http::StatusCode, response::IntoResponse};
use goodwin_error::{Context, Result, ensure};
use ring::pbkdf2;
use serde_json::json;
use tempfile::TempDir;
use tokio::sync::Mutex;

use super::{Json, Panel, Response, problem};
use crate::{checksum::hex, wifi::WifiCredentials};

#[cfg(test)]
mod tests;

// S40wifi on bergamot starts wlan0 with this persistent configuration.
const CONFIG: &str = "/bkupgrade/data/wpa_supplicant.conf";
const CONTROL: &str = "/var/run/wpa_supplicant/wlan0";
const JOIN_TIMEOUT: Duration = Duration::from_secs(30);
pub(super) type NetworkChange = Arc<Mutex<Option<&'static str>>>;

fn updates_enabled(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut enabled = false;
    for line in BufReader::new(file).lines() {
        let Ok(line) = line else { return false };
        if let Some((key, value)) = line.split_once('=')
            && key.trim() == "update_config"
        {
            enabled = value.split('#').next().unwrap_or("").trim() == "1";
        }
    }
    enabled
}

struct Control {
    socket: UnixDatagram,
    _directory: TempDir,
}

impl Control {
    fn open(path: &Path) -> Result<Self> {
        let directory = tempfile::tempdir()?;
        let socket = UnixDatagram::bind(directory.path().join("ctrl"))?;
        socket.set_read_timeout(Some(Duration::from_secs(2)))?;
        socket.set_write_timeout(Some(Duration::from_secs(2)))?;
        socket.connect(path)?;
        Ok(Self {
            socket,
            _directory: directory,
        })
    }

    fn query(&self, command: &str) -> Result<Option<String>> {
        self.socket.send(command.as_bytes())?;
        let mut reply = [0; 8192];
        let size = self.socket.recv(&mut reply)?;
        let text = std::str::from_utf8(&reply[..size])?.trim_end_matches('\n');
        ensure!(
            size < reply.len() && text != "UNKNOWN COMMAND",
            "Wi-Fi command failed"
        );
        Ok((text != "FAIL").then(|| text.to_owned()))
    }

    fn request(&self, command: &str) -> Result<String> {
        self.query(command)?.context("Wi-Fi command rejected")
    }

    fn ok(&self, command: &str) -> Result<()> {
        ensure!(self.request(command)? == "OK", "Unexpected Wi-Fi response");
        Ok(())
    }
}

fn field<'a>(status: &'a str, key: &str) -> Option<&'a str> {
    status
        .lines()
        .filter_map(|line| line.split_once('='))
        .find_map(|(name, value)| (name == key).then_some(value))
}

fn address(status: &str) -> Option<Ipv4Addr> {
    if field(status, "wpa_state") != Some("COMPLETED") {
        return None;
    }
    field(status, "ip_address")?
        .parse::<Ipv4Addr>()
        .ok()
        .filter(|ip| !ip.is_unspecified())
}

// STATUS uses printf_encode for SSIDs, including non-ASCII UTF-8 bytes.
fn ssid_label(encoded: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = encoded.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        rest = tail;
        if byte == b'\\' {
            match rest {
                [b'x', a, b, tail @ ..] if a.is_ascii_hexdigit() && b.is_ascii_hexdigit() => {
                    bytes.push(
                        ((char::from(*a).to_digit(16).unwrap() << 4)
                            | char::from(*b).to_digit(16).unwrap()) as u8,
                    );
                    rest = tail;
                    continue;
                }
                [c @ (b'\\' | b'"'), tail @ ..] => {
                    bytes.push(*c);
                    rest = tail;
                    continue;
                }
                _ => {}
            }
        }
        bytes.push(byte);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

pub(super) async fn status(State(panel): State<Panel>) -> Response {
    let Ok(error) = panel.wifi.try_lock().map(|guard| *guard) else {
        return Json(json!({"status":"connecting"})).into_response();
    };
    let status = tokio::task::spawn_blocking(move || -> Result<_> {
        let status = Control::open(Path::new(CONTROL))?.request("STATUS")?;
        let ip = address(&status);
        Ok(json!({
            "status": if ip.is_some() { "connected" } else { "disconnected" },
            "ssid": field(&status, "ssid").map(ssid_label),
            "address": ip,
            "configurable": updates_enabled(Path::new(CONFIG)),
            "error": error,
        }))
    })
    .await;
    match status {
        Ok(Ok(value)) => Json(value).into_response(),
        _ => problem(StatusCode::SERVICE_UNAVAILABLE, "wifi_control_unavailable"),
    }
}

pub(super) async fn connect(
    State(panel): State<Panel>,
    Json(next): Json<WifiCredentials>,
) -> Response {
    let Ok(next) = next.validate() else {
        return problem(StatusCode::BAD_REQUEST, "invalid_wifi");
    };
    let Ok(mut result) = panel.wifi.try_lock_owned() else {
        return problem(StatusCode::CONFLICT, "busy");
    };
    if panel.app.active().is_some() {
        return problem(StatusCode::CONFLICT, "busy");
    }
    let control = tokio::task::spawn_blocking(|| {
        if !updates_enabled(Path::new(CONFIG)) {
            return Err("wifi_read_only");
        }
        Control::open(Path::new(CONTROL)).map_err(|_| "wifi_control_unavailable")
    })
    .await;
    let control = match control {
        Ok(Ok(control)) => control,
        Ok(Err("wifi_read_only")) => return problem(StatusCode::FORBIDDEN, "wifi_read_only"),
        _ => return problem(StatusCode::SERVICE_UNAVAILABLE, "wifi_control_unavailable"),
    };
    tokio::spawn(async move {
        // Give the HTTP acknowledgement time to leave on the old connection.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let changed =
            tokio::task::spawn_blocking(move || change(&control, next, JOIN_TIMEOUT)).await;
        *result = match changed {
            Ok(Ok(())) => None,
            Ok(Err(code)) => Some(code),
            Err(_) => Some("wifi_connect_failed"),
        };
    });
    StatusCode::ACCEPTED.into_response()
}

fn psk(credentials: &WifiCredentials) -> String {
    if credentials.password.len() == 64 {
        return credentials.password.clone();
    }
    let mut key = [0; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA1,
        NonZeroU32::new(4096).unwrap(),
        credentials.ssid.as_bytes(),
        credentials.password.as_bytes(),
        &mut key,
    );
    hex(&key)
}

fn stage(control: &Control, id: u32, next: &WifiCredentials, timeout: Duration) -> Result<()> {
    let mut priority = 0i32;
    let mut previous = Vec::new();
    for row in control.request("LIST_NETWORKS")?.lines().skip(1) {
        let other: u32 = row
            .split('\t')
            .next()
            .context("Missing Wi-Fi profile")?
            .parse()?;
        if other != id {
            let value = control.request(&format!("GET_NETWORK {other} priority"))?;
            priority = priority.max(value.parse()?);
            if control
                .query(&format!("GET_NETWORK {other} id_str"))?
                .as_deref()
                == Some("\"goodwin-panel\"")
            {
                previous.push(other);
            }
        }
    }
    let priority = priority.checked_add(1).context("Wi-Fi priority limit")?;
    let set = |key: &str, value: &str| control.ok(&format!("SET_NETWORK {id} {key} {value}"));
    set("ssid", &hex(next.ssid.as_bytes()))?;
    set("id_str", "\"goodwin-panel\"")?;
    set("priority", &priority.to_string())?;
    set("scan_ssid", "1")?;
    if next.password.is_empty() {
        set("key_mgmt", "NONE")?;
    } else {
        set("key_mgmt", "WPA-PSK")?;
        set("psk", &psk(next))?;
    }
    // Keep existing profiles enabled throughout the trial and after reboot.
    control.ok(&format!("ENABLE_NETWORK {id}"))?;
    control.ok("REASSOCIATE")?;
    let deadline = Instant::now() + timeout;
    loop {
        let status = control.request("STATUS")?;
        if field(&status, "id").and_then(|v| v.parse::<u32>().ok()) == Some(id)
            && address(&status).is_some()
        {
            break;
        }
        ensure!(Instant::now() < deadline, "Wi-Fi connection timed out");
        thread::sleep(Duration::from_millis(500));
    }
    for previous in previous {
        control.ok(&format!("REMOVE_NETWORK {previous}"))?;
    }
    Ok(())
}

fn change(control: &Control, next: WifiCredentials, timeout: Duration) -> Result<(), &'static str> {
    let id: u32 = control
        .request("ADD_NETWORK")
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or("wifi_connect_failed")?;
    let result = stage(control, id, &next, timeout)
        .map_err(|_| "wifi_connect_failed")
        .and_then(|_| control.ok("SAVE_CONFIG").map_err(|_| "save_failed"));
    if result.is_err() {
        // Reload the last persisted profiles, including any previous Goodwin profile.
        // A timed-out command may still reply on the trial socket.
        let peer = control
            .socket
            .peer_addr()
            .map_err(|_| "wifi_restore_failed")?;
        let control = Control::open(peer.as_pathname().ok_or("wifi_restore_failed")?)
            .map_err(|_| "wifi_restore_failed")?;
        let _ = control.ok(&format!("REMOVE_NETWORK {id}"));
        let restored = control.ok("RECONFIGURE");
        let reconnected = control.ok("REASSOCIATE");
        if restored.is_err() || reconnected.is_err() {
            return Err("wifi_restore_failed");
        }
    }
    result
}
