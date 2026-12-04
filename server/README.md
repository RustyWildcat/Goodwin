# Goodwin Server

The headless Rust binary hosts multiple homes in one SQLite database. Each home has its own stable ID, rooms, Station enrollments and inventory history. The Mini 3 client supports enrollment, session negotiation, heartbeats and inventory. Timer scheduling, action dispatch and companion sign-in are tracked in the [delivery specification](../guides/goodwin-server/README.md).

## Run locally

Build with `cargo build --locked --release -p goodwin-server`. Run the commands below as the account that owns the server data. Access to the data directory grants local administration of all homes. Use a private directory (0700 on Linux) and protect the TLS private key.

```sh
server=./target/release/goodwin-server
dir=./goodwin-server-data
"$server" init "$dir"
home=$("$server" home "$dir" "Home")
work=$("$server" home "$dir" "Work")
kitchen=$("$server" room "$dir" "$home" "Kitchen")
"$server" room "$dir" "$work" "Kitchen"
"$server" invite "$dir" "$home" "$kitchen" "Kitchen Mini"
"$server" serve "$dir" 127.0.0.1:8790 chain.pem key.pem
```

Supply a PEM certificate chain for the server hostname and its matching private key. Provision the trusted CA or server certificate on the client through a trusted channel before enrollment. Bind a LAN address for physical clients. The printed invitation expires after five minutes and can enroll one Station in the designated room. Transfer it privately. The administrator can use `homes`, `rooms`, `devices`, `move` and `revoke` while the server runs. Run `goodwin-server --help` for arguments.

## Find a speaker on the LAN

Run `goodwin-server discover` on the same multicast-capable LAN as the speaker. Each result contains its display name, discovery ID, current IP addresses and stable panel URL. Replace the ID below with one of the returned values to create an invitation.

```sh
"$server" invite "$dir" "$home" "$kitchen" --speaker 0123456789abcdef0123456789abcdef
```

The command prints the selected panel URL and a one-use invitation for private transfer to the control client. Once that invitation is redeemed, `devices` lists the stable `panelUrl`. The control session continues to use its existing device credential after an IP change. Discovery supplies contact information only. Invitations and credentials never appear in DNS records.

Mini 3 and ESP32-S3 announce `_goodwin._tcp.local.` with the panel's HTTP port and a TXT `id` of 32 lowercase hexadecimal digits. Their hostname is `goodwin-<id>.local`. The ID survives restarts and upgrades when the Goodwin data directory or ESP NVS is preserved. Native services bound to loopback stay private. Networks that isolate wireless clients or block multicast require manual setup.

## Control client

On the Mini 3, run the following command using the Station service's existing data directory. Supply the home ID printed by the server's `home` command and a trusted PEM certificate for the server or its CA. The hostname in the WSS address must match the certificate.

```sh
goodwin pair-server "$station_data" wss://home.example:8790 "$home" trusted-ca.pem
```

Enter the one-use invitation at the hidden prompt or supply it on standard input. Restart the Station's Goodwin service after pairing. It reads the saved enrollment from its data directory, connects in the background and republishes installed packages on reconnect. Check the home with `goodwin-server devices "$dir" "$home"`. The alarm action is listed as unavailable until the Station supports remote dispatch. An offline server leaves local functions available. After revocation, use a fresh invitation to pair again.

Connect to the server root over WSS with certificate and hostname verification. Exchange UTF-8 JSON text frames. Pair on one connection, save the returned device credential privately, and open a fresh connection for the session.

```json
{"type":"pair","homeId":"<home>","invite":"<invitation>"}
{"type":"paired","homeId":"<home>","deviceId":"<device>","credential":"<credential>"}
```

```json
{"type":"hello","homeId":"<home>","credential":"<credential>","versions":[1],"features":["inventory"]}
```

The server returns `welcome` with the session ID, negotiated version and features, Unix time in seconds, heartbeat interval, timeout and limits. A new authenticated connection supersedes the previous session for this enrollment. Send a full snapshot after every reconnect. Revisions start at one or higher and increase within the session. The server stores the latest 16 accepted snapshots per Station. An empty action list withdraws the Station's exports. The built-in v1 alarm is the first supported action declaration.

```json
{"type":"device.inventory","revision":1,"plugins":[],"actions":[{"action":"goodwin.audio.play_alarm","version":1,"instance":"core","target":"speaker","available":true}]}
{"type":"inventory.result","revision":1,"applied":true}
```

Each installed package entry contains `id`, `version` and `state` (`ready`, `disabled` or `unavailable`). Send `{"type":"ping"}` at the advertised interval and expect `{"type":"pong"}`. Expired, superseded and revoked sessions cannot publish. The local `devices` command shows the last inventory and whether it belongs to a session with a current lease. Starting the server invalidates all previous leases.

Run `cargo test --locked -p goodwin-server` for the loopback fixture. It starts the binary, generates a temporary TLS identity, pairs simulated Stations, publishes inventories and restarts the server with the same data.
