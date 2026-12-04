use super::*;
use std::fs;

#[test]
fn firmware_must_explicitly_allow_persistent_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wpa_supplicant.conf");
    assert!(!updates_enabled(&path));
    fs::write(&path, "# update_config=1\nupdate_config=0\n").unwrap();
    assert!(!updates_enabled(&path));
    fs::write(&path, "update_config=1 # managed by firmware\n").unwrap();
    assert!(updates_enabled(&path));
}

#[test]
fn status_preserves_spaces_and_decodes_utf8_network_names() {
    assert_eq!(
        ssid_label(r#"  \xd0\x94\xd0\xbe\xd0\xbc\\2  "#),
        "  Дом\\2  "
    );
    assert_eq!(address("wpa_state=SCANNING\nip_address=192.0.2.1"), None);
    assert_eq!(address("wpa_state=COMPLETED\nip_address=0.0.0.0"), None);
}

// Exercise the actual datagram protocol without changing the host's network.
fn trial(
    status: &'static str,
    save_reply: &'static str,
) -> (Result<(), &'static str>, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wlan0");
    let server = UnixDatagram::bind(&path).unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let task = thread::spawn(move || {
        let mut commands = Vec::new();
        let mut packet = [0; 1024];
        loop {
            let (n, from) = server.recv_from(&mut packet).unwrap();
            let command = std::str::from_utf8(&packet[..n]).unwrap();
            let reply = match command {
                "ADD_NETWORK" => "2",
                "LIST_NETWORKS" => {
                    "network id / ssid / bssid / flags\n0\tHome\tany\t[CURRENT]\n1\tPrevious\tany\t\n2\t\tany\t[DISABLED]"
                }
                "GET_NETWORK 0 priority" => "50",
                "GET_NETWORK 1 priority" => "51",
                "GET_NETWORK 0 id_str" => "FAIL",
                "GET_NETWORK 1 id_str" => "\"goodwin-panel\"",
                "STATUS" => status,
                "SAVE_CONFIG" => save_reply,
                "TEST_END" => return commands,
                _ => "OK",
            };
            commands.push(command.to_owned());
            server
                .send_to(reply.as_bytes(), from.as_pathname().unwrap())
                .unwrap();
        }
    });
    let control = Control::open(&path).unwrap();
    let next = WifiCredentials {
        ssid: "IEEE".into(),
        password: "password".into(),
    };
    let result = change(&control, next, Duration::ZERO);
    control.socket.send(b"TEST_END").unwrap();
    (result, task.join().unwrap())
}

#[test]
fn confirmed_network_replaces_only_the_previous_goodwin_profile_before_saving() {
    let (result, commands) = trial("id=2\nwpa_state=COMPLETED\nip_address=192.0.2.20", "OK");
    result.unwrap();
    assert!(commands.iter().any(|c| c == "SET_NETWORK 2 priority 52"));
    assert!(commands.iter().any(|c| c == "SET_NETWORK 2 ssid 49454545"));
    assert!(commands.iter().any(|c| c
        == "SET_NETWORK 2 psk f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e"));
    assert!(commands.ends_with(&[
        "STATUS".into(),
        "REMOVE_NETWORK 1".into(),
        "SAVE_CONFIG".into()
    ]));
    assert!(
        !commands
            .iter()
            .any(|c| c.contains("password") || c == "REMOVE_NETWORK 0")
    );
}

#[test]
fn wrong_network_or_missing_ip_restores_saved_profiles_without_saving() {
    for status in [
        "id=0\nwpa_state=COMPLETED\nip_address=192.0.2.10",
        "id=2\nwpa_state=COMPLETED",
        "id=2\nwpa_state=4WAY_HANDSHAKE\nip_address=192.0.2.10",
    ] {
        let (result, commands) = trial(status, "OK");
        assert_eq!(result, Err("wifi_connect_failed"));
        assert!(!commands.iter().any(|c| c == "SAVE_CONFIG"));
        assert!(commands.ends_with(&[
            "REMOVE_NETWORK 2".into(),
            "RECONFIGURE".into(),
            "REASSOCIATE".into()
        ]));
    }
}

#[test]
fn failed_persistence_restores_the_original_configuration() {
    let (result, commands) = trial("id=2\nwpa_state=COMPLETED\nip_address=192.0.2.20", "FAIL");
    assert_eq!(result, Err("save_failed"));
    assert!(commands.ends_with(&[
        "SAVE_CONFIG".into(),
        "REMOVE_NETWORK 2".into(),
        "RECONFIGURE".into(),
        "REASSOCIATE".into()
    ]));
}
