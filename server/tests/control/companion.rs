use std::{io::Write, net::SocketAddr, process::Stdio, time::Duration};

use reqwest::{Certificate, Client, Method, StatusCode};
use serde_json::{Value, json};

use super::Fixture;

struct Api {
    client: Client,
    base: String,
}

impl Api {
    fn new(fixture: &Fixture, addr: SocketAddr) -> Self {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let pem = std::fs::read(fixture.dir.join("cert.pem")).unwrap();
        let client = Client::builder()
            .no_proxy()
            .resolve("localhost", addr)
            .tls_certs_only([Certificate::from_pem(&pem).unwrap()])
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();
        Self {
            client,
            base: format!("https://localhost:{}/api", addr.port()),
        }
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        token: &str,
        body: Value,
        status: StatusCode,
    ) -> Value {
        let mut request = self.client.request(method, format!("{}/{path}", self.base));
        if !token.is_empty() {
            request = request.bearer_auth(token);
        }
        if !body.is_null() {
            request = request.json(&body);
        }
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), status, "{path}");
        if status == StatusCode::NO_CONTENT {
            Value::Null
        } else {
            response.json().await.unwrap()
        }
    }

    async fn login(&self, phone: &Value, password: &str, status: StatusCode) -> Value {
        self.request(
            Method::POST,
            "companion/login",
            "",
            json!({"password":password,"credential":phone["credential"]}),
            status,
        )
        .await
    }

    async fn select(&self, token: &str, home: &str, status: StatusCode) {
        self.request(
            Method::PUT,
            "companion/home",
            token,
            json!({"homeId":home}),
            status,
        )
        .await;
    }

    async fn get(&self, resource: &str, token: &str, status: StatusCode) -> Value {
        self.request(Method::GET, resource, token, Value::Null, status)
            .await
    }

    async fn check_kitchen(&self, token: &str, home: &str, room: &str, device: &Value) {
        let data = self.get("companion/home", token, StatusCode::OK).await;
        assert_eq!(data["homeId"], home);
        assert_eq!(data["rooms"], json!([{"id":room,"name":"Kitchen"}]));
        let devices = data["devices"].as_array().unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0]["id"], device["deviceId"]);
        assert_eq!(devices[0]["roomId"], room);
        assert_eq!(devices[0]["name"], "Mini");
    }
}

fn add_user(f: &Fixture, password: &str) -> String {
    let mut child = f
        .command("add-user")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{password}").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap().trim().into()
}

async fn pair_kitchen_speaker(f: &Fixture, addr: SocketAddr, home: &str) -> (String, Value) {
    let room = f.cli("room", &[home, "Kitchen"]);
    let invite = f.cli("invite", &[home, &room, "Mini"]);
    let (_, paired) = f
        .first(addr, json!({"type":"pair","homeId":home,"invite":invite}))
        .await;
    assert_eq!(paired["type"], "paired");
    (room, paired)
}

#[tokio::test]
async fn phone_sessions_isolate_homes_and_enforce_live_membership_and_revocation() {
    use StatusCode as S;

    let f = Fixture::new();
    let (server, addr) = f.start();
    let api = Api::new(&f, addr);
    let password = "member test password";
    let owner = "owner test password";
    api.request(
        Method::POST,
        "setup",
        "",
        json!({"password":owner,"confirmation":owner}),
        S::NO_CONTENT,
    )
    .await;
    let user = add_user(&f, password);
    let home = f.cli("home", &["Home"]);
    let work = f.cli("home", &["Work"]);
    let (home_room, home_speaker) = pair_kitchen_speaker(&f, addr, &home).await;
    let (work_room, work_speaker) = pair_kitchen_speaker(&f, addr, &work).await;
    f.cli("grant-home", &[&user, &home]);
    let authorize = |name| -> Value {
        serde_json::from_str(&f.cli("authorize-phone", &[&user, name])).unwrap()
    };
    let phone = authorize("Phone");
    let tablet = authorize("Tablet");
    let granted_devices: Value = serde_json::from_str(&f.cli("phones", &[&user])).unwrap();
    assert_eq!(
        granted_devices,
        json!([{"phoneId":phone["phoneId"],"name":"Phone"},{"phoneId":tablet["phoneId"],"name":"Tablet"}])
    );
    let sign_in = api.login(&phone, password, S::OK).await;
    assert!(sign_in["expiresAt"].as_i64().unwrap() > 0);
    let token = sign_in["token"].as_str().unwrap();
    let second_login = api.login(&phone, password, S::OK).await;
    let second = second_login["token"].as_str().unwrap();
    let tablet_login = api.login(&tablet, password, S::OK).await;
    let other = tablet_login["token"].as_str().unwrap();

    assert_eq!(
        api.get("companion/homes", token, S::OK).await,
        json!([{"id":home,"name":"Home"}])
    );
    api.get("companion/home", token, S::CONFLICT).await;
    api.select(token, &home, S::NO_CONTENT).await;
    api.select(token, &work, S::FORBIDDEN).await;
    api.check_kitchen(token, &home, &home_room, &home_speaker)
        .await;
    api.get("companion/home", other, S::CONFLICT).await;
    api.select(other, &home, S::NO_CONTENT).await;
    api.get("homes", token, S::UNAUTHORIZED).await;
    api.get(
        "companion/homes",
        phone["credential"].as_str().unwrap(),
        S::UNAUTHORIZED,
    )
    .await;

    f.cli("grant-home", &[&user, &work]);
    assert_eq!(
        api.get("companion/homes", token, S::OK).await,
        json!([{"id":home,"name":"Home"},{"id":work,"name":"Work"}])
    );
    api.select(token, &work, S::NO_CONTENT).await;
    api.login(&phone, owner, S::UNAUTHORIZED).await;
    drop(server);
    let (_server, addr) = f.start();
    let api = Api::new(&f, addr);
    api.check_kitchen(token, &work, &work_room, &work_speaker)
        .await;
    api.check_kitchen(other, &home, &home_room, &home_speaker)
        .await;
    f.cli("revoke-home", &[&user, &work]);
    api.get("companion/home", token, S::FORBIDDEN).await;
    api.select(token, &work, S::FORBIDDEN).await;
    api.select(token, &home, S::NO_CONTENT).await;

    f.cli("revoke-phone", &[&phone["phoneId"].to_string()]);
    api.get("companion/homes", token, S::UNAUTHORIZED).await;
    api.select(second, &home, S::UNAUTHORIZED).await;
    api.check_kitchen(other, &home, &home_room, &home_speaker)
        .await;
    api.request(
        Method::POST,
        "companion/logout",
        other,
        Value::Null,
        S::NO_CONTENT,
    )
    .await;
    api.get("companion/home", other, S::UNAUTHORIZED).await;
    api.login(&phone, password, S::UNAUTHORIZED).await;
}
