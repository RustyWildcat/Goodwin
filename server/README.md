# Goodwin Server

The headless Rust binary hosts multiple homes in one SQLite database. Each home has its own stable ID, rooms, Station enrollments and inventory history. The first implementation covers enrollment, session negotiation, heartbeats and inventory. Timer scheduling, action dispatch, the Station firmware client and companion sign-in are tracked in the [delivery specification](../guides/goodwin-server/README.md).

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

## Control client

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
