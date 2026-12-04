use std::{
    fs,
    io::{BufRead, BufReader},
    net::SocketAddr,
    path::PathBuf,
    process::{Child, Command, Output, Stdio},
    sync::Arc,
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use rustls::{ClientConfig, RootCertStore, pki_types::ServerName};
use serde_json::{Value, json};
use tokio::{net::TcpStream, time::timeout};
use tokio_rustls::{TlsConnector, client::TlsStream};
use tokio_tungstenite::{WebSocketStream, client_async, tungstenite::Message};

type Client = WebSocketStream<TlsStream<TcpStream>>;

#[path = "control/companion.rs"]
mod companion;

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Fixture {
    _temp: tempfile::TempDir,
    dir: PathBuf,
    tls: TlsConnector,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("private");
        let identity = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let mut trusted = RootCertStore::empty();
        trusted.add(identity.cert.der().clone()).unwrap();
        let config =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_root_certificates(trusted)
                .with_no_client_auth();
        let fixture = Self {
            _temp: temp,
            dir,
            tls: TlsConnector::from(Arc::new(config)),
        };
        fixture.cli("init", &[]);
        fs::write(fixture.dir.join("cert.pem"), identity.cert.pem()).unwrap();
        fs::write(
            fixture.dir.join("key.pem"),
            identity.signing_key.serialize_pem(),
        )
        .unwrap();
        fixture
    }

    fn command(&self, command: &str) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_goodwin-server"));
        cmd.arg(command).arg(&self.dir);
        cmd
    }

    fn output(&self, cmd: &str, args: &[&str]) -> Output {
        self.command(cmd).args(args).output().unwrap()
    }

    fn cli(&self, cmd: &str, args: &[&str]) -> String {
        let out = self.output(cmd, args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().into()
    }

    fn start(&self) -> (Running, SocketAddr) {
        let mut child = Running(
            self.command("serve")
                .arg("127.0.0.1:0")
                .arg(self.dir.join("cert.pem"))
                .arg(self.dir.join("key.pem"))
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let mut line = String::new();
        BufReader::new(child.0.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let addr = line
            .trim()
            .strip_prefix("Goodwin Server listening on wss://")
            .unwrap()
            .parse()
            .unwrap();
        (child, addr)
    }

    async fn socket(&self, addr: SocketAddr) -> Client {
        let tcp = TcpStream::connect(addr).await.unwrap();
        let tls = self
            .tls
            .connect(ServerName::try_from("localhost").unwrap(), tcp)
            .await
            .unwrap();
        client_async("wss://localhost/", tls).await.unwrap().0
    }

    async fn first(&self, addr: SocketAddr, frame: Value) -> (Client, Value) {
        let mut socket = self.socket(addr).await;
        let response = exchange(&mut socket, frame).await;
        (socket, response)
    }

    fn devices(&self, home: &str) -> Vec<Value> {
        serde_json::from_str(&self.cli("devices", &[home])).unwrap()
    }
}

async fn exchange(socket: &mut Client, frame: Value) -> Value {
    socket.send(Message::text(frame.to_string())).await.unwrap();
    let response = timeout(Duration::from_secs(5), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    serde_json::from_str(response.to_text().unwrap()).unwrap()
}

async fn assert_inactive(socket: &mut Client) {
    if socket
        .send(Message::text(r#"{"type":"ping"}"#))
        .await
        .is_ok()
    {
        assert!(matches!(
            timeout(Duration::from_secs(5), socket.next())
                .await
                .unwrap(),
            None | Some(Err(_)) | Some(Ok(Message::Close(_)))
        ));
    }
}

fn hello(home: &str, credential: &Value) -> Value {
    json!({"type":"hello","versions":[1],"features":["inventory"],"homeId":home,"credential":credential})
}

fn inventory(revision: i64, available: bool) -> Value {
    json!({"type":"device.inventory","revision":revision,"plugins":[],
        "actions":[{"action":"goodwin.audio.play_alarm","version":1,"instance":"core","target":"speaker","available":available}]})
}

#[tokio::test]
async fn a_guest_retries_a_timer_after_reconnecting_and_cancels_only_its_own_timer() {
    let f = Fixture::new();
    let home = f.cli("home", &["Home"]);
    let room = f.cli("room", &[&home, "Kitchen"]);
    let (server, addr) = f.start();
    let (_, paired) = f
        .first(
            addr,
            json!({"type":"pair","homeId":home,"invite":f.cli("invite",&[&home,&room,"Mini"])}),
        )
        .await;
    let mut greeting = hello(&home, &paired["credential"]);
    greeting["features"] = json!(["inventory", "timers-v1"]);
    let (mut client, welcome) = f.first(addr, greeting.clone()).await;
    assert!(
        welcome["features"]
            .as_array()
            .unwrap()
            .contains(&json!("timers-v1"))
    );
    let frame = |interaction: &str, request: Value| json!({"type":"timer.request","interaction":interaction,"request":request});
    let create = frame(
        "conversation",
        json!({"action":"create","seconds":120,"operation":"request-1"}),
    );
    let first = exchange(&mut client, create.clone()).await;
    assert_eq!(first["status"], 201);
    drop(client);
    drop(server);
    let (_server, addr) = f.start();
    let (mut client, _) = f.first(addr, greeting).await;
    let retry = exchange(&mut client, create).await;
    assert_eq!(retry["status"], 200);
    assert_eq!(retry["body"], first["body"]);
    let list = exchange(&mut client, frame("conversation", json!({"action":"list"}))).await;
    assert_eq!(list["body"]["timers"][0]["rule"], "origin");
    let cancel = json!({"action":"cancel","id":first["body"]["id"]});
    assert_eq!(
        exchange(&mut client, frame("other", cancel.clone())).await["status"],
        404
    );
    assert_eq!(
        exchange(&mut client, frame("conversation", cancel)).await["status"],
        204
    );
}

#[tokio::test]
async fn only_the_offered_live_session_can_start_an_unexpired_alarm() {
    let f = Fixture::new();
    let home = f.cli("home", &["Home"]);
    let room = f.cli("room", &[&home, "Kitchen"]);
    let (_server, addr) = f.start();
    let (_, paired) = f
        .first(
            addr,
            json!({"type":"pair","homeId":home,
        "invite":f.cli("invite",&[&home,&room,"Mini"])}),
        )
        .await;
    let device = paired["deviceId"].as_str().unwrap();
    let mut greeting = hello(&home, &paired["credential"]);
    greeting["features"] = json!(["inventory", "alarm-v1"]);
    let (mut client, _) = f.first(addr, greeting.clone()).await;
    let id = f.cli("play-alarm", &[&home, device, "timer-1", "60"]);
    assert_eq!(id, f.cli("play-alarm", &[&home, device, "timer-1", "60"]));
    assert!(
        !f.output("play-alarm", &[&home, device, "timer-1", "61"])
            .status
            .success()
    );
    exchange(&mut client, inventory(1, false)).await;
    let ping = json!({"type":"ping"});
    assert!(
        exchange(&mut client, ping.clone())
            .await
            .get("command")
            .is_none()
    );
    exchange(&mut client, inventory(2, true)).await;
    assert_eq!(
        exchange(&mut client, ping.clone()).await["command"]["request"]["commandId"],
        id
    );
    let accept = json!({"type":"action.accept","commandId":id});
    let (mut new, _) = f.first(addr, greeting).await;
    assert_inactive(&mut client).await;
    exchange(&mut new, inventory(1, true)).await;
    assert_eq!(exchange(&mut new, accept.clone()).await["granted"], false);
    assert_eq!(
        exchange(&mut new, ping.clone()).await["command"]["type"],
        "action.invoke"
    );
    let db = rusqlite::Connection::open(f.dir.join("homes.sqlite3")).unwrap();
    db.execute("UPDATE alarm_commands SET expires=0 WHERE id=?1", [&id])
        .unwrap();
    assert_eq!(exchange(&mut new, accept).await["granted"], false);
    assert!(
        exchange(&mut new, ping.clone())
            .await
            .get("command")
            .is_none()
    );
    let status = |id: &str| serde_json::from_str::<Value>(&f.cli("command", &[&home, id])).unwrap();
    assert_eq!(status(&id)["status"], "expired");

    let revoked = f.cli("play-alarm", &[&home, device, "timer-2", "60"]);
    assert_eq!(
        exchange(&mut new, ping).await["command"]["request"]["commandId"],
        revoked
    );
    f.cli("revoke", &[&home, device]);
    new.send(Message::text(
        json!({"type":"action.accept","commandId":revoked}).to_string(),
    ))
    .await
    .unwrap();
    assert!(matches!(
        timeout(Duration::from_secs(5), new.next()).await.unwrap(),
        None | Some(Err(_)) | Some(Ok(Message::Close(_)))
    ));
    assert_eq!(status(&revoked)["status"], "revoked");
}

#[tokio::test]
async fn two_rooms_publish_independently_and_a_racing_invitation_enrolls_once() {
    let f = Fixture::new();
    let home = f.cli("home", &["Home"]);
    let first_room = f.cli("room", &[&home, "Kitchen"]);
    let second_room = f.cli("room", &[&home, "Living room"]);
    let (_server, addr) = f.start();
    let pair = |room: &str| json!({"type":"pair","homeId":home,"invite":f.cli("invite",&[&home,room,"Mini"])});
    let invite = pair(&first_room);
    let ((_, a), (_, b)) = tokio::join!(f.first(addr, invite.clone()), f.first(addr, invite));
    let (winner, loser) = if a["type"] == "paired" {
        (a, b)
    } else {
        (b, a)
    };
    assert_eq!(loser["code"], "unauthorized");
    let (_, other) = f.first(addr, pair(&second_room)).await;
    let mut incompatible = hello(&home, &winner["credential"]);
    incompatible["versions"] = json!([2]);
    assert_eq!(f.first(addr, incompatible).await.1["code"], "incompatible");
    let (mut first, _) = f.first(addr, hello(&home, &winner["credential"])).await;
    let (mut second, _) = f.first(addr, hello(&home, &other["credential"])).await;
    let (a, b) = tokio::join!(
        exchange(&mut first, inventory(1, true)),
        exchange(&mut second, inventory(1, true))
    );
    assert_eq!(a["applied"], true);
    assert_eq!(b["applied"], true);
    let devices = f.devices(&home);
    assert_eq!(devices.len(), 2);
    assert!(devices.iter().all(|d| d["inventoryLive"] == true));
    let withdrawal = json!({"type":"device.inventory","revision":2,"plugins":[],"actions":[]});
    assert_eq!(exchange(&mut first, withdrawal).await["applied"], true);
    assert_eq!(
        exchange(&mut second, json!({"type":"ping"})).await["type"],
        "pong"
    );
    for device in f.devices(&home) {
        let actions = device["lastInventory"]["actions"].as_array().unwrap();
        assert_eq!(actions.is_empty(), device["roomId"] == first_room);
    }
}

#[tokio::test]
async fn rooms_credentials_and_live_inventories_are_isolated_across_homes_and_restarts() {
    let f = Fixture::new();
    let home = f.cli("home", &["Home"]);
    let work = f.cli("home", &["Work"]);
    let kitchen = f.cli("room", &[&home, "Kitchen"]);
    let office = f.cli("room", &[&work, "Kitchen"]);
    let living = f.cli("room", &[&home, "Living room"]);
    assert!(
        !f.output("invite", &[&home, &office, "Mini"])
            .status
            .success()
    );
    let code = f.cli("invite", &[&home, &kitchen, "Mini"]);
    let work_code = f.cli("invite", &[&work, &office, "Mini"]);
    let (server, addr) = f.start();
    let pair = |home: &str, code: &str| json!({"type":"pair","homeId":home,"invite":code});
    assert_eq!(
        f.first(addr, pair(&work, &code)).await.1["code"],
        "unauthorized"
    );
    let (_, paired) = f.first(addr, pair(&home, &code)).await;
    assert_eq!(paired["type"], "paired");
    assert_eq!(
        f.first(addr, pair(&home, &code)).await.1["code"],
        "unauthorized"
    );
    let (_, other) = f.first(addr, pair(&work, &work_code)).await;
    let id = paired["deviceId"].as_str().unwrap();
    let key = &paired["credential"];
    assert_eq!(
        f.first(addr, hello(&work, key)).await.1["code"],
        "unauthorized"
    );
    let (mut old, welcome) = f.first(addr, hello(&home, key)).await;
    assert_eq!(welcome["deviceId"], id);
    let (mut office_socket, _) = f.first(addr, hello(&work, &other["credential"])).await;
    assert_eq!(
        exchange(&mut office_socket, inventory(1, false)).await["applied"],
        true
    );
    assert_eq!(
        exchange(&mut old, inventory(3, true)).await["applied"],
        true
    );
    assert_eq!(
        exchange(&mut old, inventory(2, false)).await["applied"],
        false
    );
    assert_eq!(f.devices(&home)[0]["lastInventory"]["revision"], 3);
    let (mut new, welcome2) = f.first(addr, hello(&home, key)).await;
    assert_ne!(welcome["sessionId"], welcome2["sessionId"]);
    assert_inactive(&mut old).await;
    assert_eq!(f.devices(&home)[0]["inventoryLive"], false);
    assert_eq!(
        exchange(&mut new, inventory(1, true)).await["applied"],
        true
    );
    assert!(!f.output("move", &[&home, id, &office]).status.success());
    assert!(!f.output("revoke", &[&work, id]).status.success());
    f.cli("move", &[&home, id, &living]);
    assert_eq!(f.devices(&work).len(), 1);
    assert_eq!(f.devices(&work)[0]["roomId"], office);
    drop(server);
    let (_server, addr) = f.start();
    let devices = f.devices(&home);
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0]["id"], id);
    assert_eq!(devices[0]["roomId"], living);
    assert_eq!(devices[0]["inventoryLive"], false);
    assert_eq!(devices[0]["lastInventory"]["actions"][0]["available"], true);
    let (mut recovered, _) = f.first(addr, hello(&home, key)).await;
    assert_eq!(
        exchange(&mut recovered, inventory(1, true)).await["applied"],
        true
    );
    f.cli("revoke", &[&home, id]);
    assert_inactive(&mut recovered).await;
    assert_eq!(
        f.first(addr, hello(&home, key)).await.1["code"],
        "unauthorized"
    );
    assert_eq!(
        f.first(addr, hello(&work, &other["credential"])).await.1["type"],
        "welcome"
    );
}
