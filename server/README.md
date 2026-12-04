# Goodwin Server

The headless Rust binary hosts multiple homes in one SQLite database. Each home has its own stable ID, rooms, Station enrollments, inventory history and timers. A paired Mini 3 can play a timer sound requested by its home server. See the [delivery specification](../guides/goodwin-server/README.md) for the distributed assistant roadmap.

## Run locally

Build the embedded panel with `npm ci --prefix web` and `npm run build --prefix web`, then build the server with `cargo build --locked --release -p goodwin-server`. Run the commands below as the account that owns the server data. Access to the data directory grants local administration of all homes. Use a private directory (0700 on Linux) and protect the TLS private key.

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

## Pair from the two web panels

1. Open the server’s HTTPS address using the hostname on its TLS certificate. The speaker must be able to reach that address. On first use, set the owner password on a trusted network. When upgrading a directory that already contains CLI-created homes, complete the initial password setup over loopback on the server. Subsequent sign-ins work over the LAN.
2. Select or create a home and room. Enter a speaker name and select **Create invitation**. Copy the invitation before the displayed expiry time. For a self-signed server, expand **Server certificate** on this authenticated page and copy the PEM as well.
3. Sign in to the speaker panel and open **Station → Home server** (also available under **Settings**). Paste the invitation, check the displayed WSS address and choose **Trust and connect**. For a private CA, supply the trusted CA or the self-signed server certificate in the PEM field. An empty field uses public roots. Both modes verify the hostname.
4. The speaker connects immediately. In the server panel the selected room shows the speaker, its connection state and its last plugin inventory. **Revoke access** invalidates its credential and lease. The speaker notices revocation on its next heartbeat and reconnect attempt.

The HTTPS panel and the WSS protocol share a port. Sessions use a secure HTTP-only cookie and the home routes check the authenticated owner’s membership. The JSON endpoints for clients are `GET /api/homes`, `GET /api/homes/{home}`, and `POST /api/homes/{home}/rooms`, `/invitations` and `/devices/{device}/revoke`. Creating a home or room takes `{"name":"…"}`. Invitations take `{"room":"<room ID>","name":"…"}` and return the invitation, Unix expiry time in seconds and a PEM certificate. The panel session belongs to the server. Each speaker stores its own device credential.

### Browser acceptance test

Build the panel and both debug binaries, install Python packages `playwright` and `cryptography`, and run `python server/tests/panel_pairing.py` with Chrome installed. Use `--bin-dir` to select another build directory. The test starts both services on loopback with temporary data and a TLS identity, copies the invitation and certificate through the browser, checks the plugin inventory, exercises certificate and invitation errors, restarts the services and revokes access.

## Companion sign-in and home selection

After the owner sets up the server in the panel, the local administrator can create a household user, grant access to existing homes and authorize a phone. The owner can also authorize a phone for their own account using user ID 1.

```sh
user=$("$server" add-user "$dir")
"$server" grant-home "$dir" "$user" "$home"
"$server" authorize-phone "$dir" "$user" "Anna's phone"
```

`add-user` prompts for a password or reads one line from standard input. A new user starts with an empty list of homes. Repeat `grant-home` for each home the user can access. The last command prints a public `phoneId` and a secret `credential` for that installation. Transfer the credential privately and store it in the phone's secure storage under the server profile.

### Flutter HTTP contract

Use the server's verified HTTPS address and send JSON bodies with `Content-Type: application/json`. After sign-in, send `Authorization: Bearer <token>` on every Companion request. Persist the token in secure storage if the session should survive an app restart.

| Request | Successful response | Client action |
| --- | --- | --- |
| `POST /api/companion/login` with `{"password":"<user password>","credential":"<phone credential>"}` | `200 {"token":"<token>","expiresAt":1800000000}` | Save the session token. The credential identifies the user and phone. Expiry is in Unix seconds, 30 days after sign-in. |
| `GET /api/companion/homes` | `200 [{"id":"h1","name":"Home"},{"id":"h2","name":"Work"}]` | Display the homes the user can currently access. An empty array is valid. |
| `PUT /api/companion/home` with `{"homeId":"h1"}` | `204` | Switch this session to the selected home. Each new session starts without a selection. |
| `GET /api/companion/home` | `200` with the snapshot below | Match each speaker's `roomId` to a room in the response. Display names can repeat across homes. |
| `POST /api/companion/logout` | `204` | Discard this session token. The phone can sign in again. |

```json
{
  "homeId": "h1",
  "rooms": [{"id": "r1", "name": "Kitchen"}],
  "devices": [{
    "id": "s1", "name": "Mini", "roomId": "r1", "revoked": false,
    "lastSeen": null, "inventoryLive": false, "lastInventory": null, "panelUrl": null
  }]
}
```

On `409 {"error":"select_home"}`, show the home picker. A denied switch returns `403 {"error":"home_access"}` and preserves the previous selection. If membership in the selected home is removed, reading it also returns 403. Clear the displayed snapshot and refresh the home list. An expired or revoked session returns `401 {"error":"login_required"}`. Clear its token and return to sign-in. Sign-in itself returns `401 {"error":"invalid_credentials"}` for an invalid password or phone credential. On `429 {"error":"login_retry"}`, wait at least one second before retrying.

### Revoke access

Use `goodwin-server revoke-home <dir> <user-id> <home-id>` to remove one membership. To revoke a lost phone, find its ID with `goodwin-server phones <dir> <user-id>` and run `goodwin-server revoke-phone <dir> <phone-id>`. This invalidates every session for that phone and its sign-in credential immediately. Other phones retain their sessions and home selections.

Run `cargo test --locked -p goodwin-server phone_sessions_isolate_homes` for the HTTPS test with two homes, identically named kitchens, paired speakers and independently revocable phones.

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

Enter the one-use invitation at the hidden prompt or supply it on standard input. Restart the Station's Goodwin service after pairing. It reads the saved enrollment from its data directory, connects in the background and republishes installed packages on reconnect. Check the home with `goodwin-server devices "$dir" "$home"`. An offline server leaves local functions available. After revocation, use a fresh invitation to pair again.

Connect to the server root over WSS with certificate and hostname verification. Exchange UTF-8 JSON text frames. Pair on one connection, save the returned device credential privately, and open a fresh connection for the session.

```json
{"type":"pair","homeId":"<home>","invite":"<invitation>"}
{"type":"paired","homeId":"<home>","deviceId":"<device>","credential":"<credential>"}
```

```json
{"type":"hello","homeId":"<home>","credential":"<credential>","versions":[1],"features":["inventory","alarm-v1"]}
```

The server returns `welcome` with the session ID, negotiated version and features, Unix time in seconds, heartbeat interval, timeout and limits. A new authenticated connection supersedes the previous session for this enrollment. Send a full snapshot after every reconnect. Revisions start at one or higher and increase within the session. The server stores the latest 16 accepted snapshots per Station. An empty action list withdraws the Station's exports. The built-in v1 alarm is the first supported action declaration.

```json
{"type":"device.inventory","revision":1,"plugins":[],"actions":[{"action":"goodwin.audio.play_alarm","version":1,"instance":"core","target":"speaker","available":true}]}
{"type":"inventory.result","revision":1,"applied":true}
```

Each installed package entry contains `id`, `version` and `state` (`ready`, `disabled` or `unavailable`). Send `{"type":"ping"}` at the advertised interval and expect `{"type":"pong"}`. Expired, superseded and revoked sessions cannot publish. The local `devices` command shows the last inventory and whether it belongs to a session with a current lease. Starting the server invalidates all previous leases.

Run `cargo test --locked -p goodwin-server` for the loopback fixture. It starts the binary, generates a temporary TLS identity, pairs simulated Stations, publishes inventories and restarts the server with the same data.

## Voice sessions

### Configure the home cascade

On the Linux host, build both binaries with `cargo build --locked --release -p goodwin -p goodwin-server --features goodwin/wasm-plugins` and keep them together. Each home can have a Goodwin assistant profile inside the server's private data directory. Set `dir` to that directory and `home` to the ID from `goodwin-server homes "$dir"`.

```sh
profile="$dir/assistants/$home"
target/release/goodwin setup "$profile"
target/release/goodwin serve "$profile" 127.0.0.1:8787
```

In the local setup panel, install `openai-compatible-wasm32.tar.gz`, configure the provider connections and select the cascade assistant. Choose a connection and model for each of transcription, chat and speech. The voice, speed and streaming switch are assistant settings. Provider URLs must be reachable from the server. An existing profile can retain its stage assignments when installed with the corresponding package and connection IDs. Supply credentials on the server. Stop the setup panel before running the home service against the configured profile.

Start `goodwin-server serve` as usual and reconnect the paired Station. On connection the server checks for `assistants/<home-id>/config.json`. A configured home runs each committed utterance in a separate Goodwin process. The server sends incremental PCM when the assistant enables streaming and the speech connection supports it. Otherwise it waits for the full synthesized response. The speaker receives mono PCM at 24 kHz. Homes without a profile use the speaker's local assistant.

To send a text request, sign in to the server panel, select the home and use **Chat**. Panel clients can also send `POST /api/homes/{home}/chat` with `{"text":"Hello"}` and receive `{"text":"…"}`. Each request uses that home's chat stage and has its own lifetime. Stopping a voice turn also closes its upstream provider request.

Build the WASM fixtures with `python scripts/build-wasm-plugins.py` and both debug binaries with `cargo build --locked -p goodwin -p goodwin-server --features goodwin/wasm-plugins`. Run `python server/tests/cascade.py` on Linux with Python's `cryptography` package installed. The fixture checks separate stage endpoints and credentials, buffered OpenRouter speech, the streaming switch and concurrent chat during a voice interruption.

### Custom PCM worker and wire protocol

To supply a custom audio handler for all homes, append `--voice-worker <program> [args...]` to the server's `serve` command. This handler takes precedence over a home's cascade for voice. The server starts one instance per committed utterance. The program reads mono signed 16-bit little-endian PCM at 16 kHz from standard input until EOF and writes a mono PCM reply at 24 kHz to standard output. Exit successfully after the last sample. The server terminates the worker when the turn is interrupted or its socket closes.

Both peers must negotiate `voice-pcm-v1` in the authenticated control handshake. The Station opens a turn with `{"type":"voice.start","turn":1}` and waits for `voice.ready` with the matching turn and input/output rates. Turn numbers start above zero and increase on the same connection. Wake detection, microphone mute, recognition gain, speech-end detection and playback interruption run on the Station.

Each binary message contains an eight-byte turn number and a four-byte sequence number, both unsigned big-endian, followed by up to 4096 bytes of whole PCM samples. Each direction has its own sequence starting at zero. The server accepts up to 18 seconds of microphone PCM per turn. The Station sends `voice.commit` with the turn and the total number of input `chunks`, then sends `voice.pull` with that turn for each output chunk. One pull permits one binary chunk or a terminal `voice.end` or `voice.error` carrying the output chunk count. A sequence gap aborts the stream. Heartbeats continue during capture and playback.

On completion or interruption the Station drops the player, sends `voice.stop` with the turn, and discards outstanding audio until the matching `voice.stopped` acknowledgement. A reconnect starts with fresh queues and turn numbers. Audio is held in memory during transport.

After building both debug binaries, run `python server/tests/voice.py` with Python's `cryptography` package installed. The fixture starts two paired Stations with synthetic microphones and independent players, interrupts one speaker with new speech, and breaks its connection while the other completes playback.

## Home timers

Sign in to the server panel, select a home, and open **Home timers**. Choose an origin speaker and duration. **Follow me** uses the owner's most recent confirmed room observation within five minutes and falls back to the original room when needed. Selecting a room explicitly restricts delivery to that room. The speaker panel and its voice tools continue to manage local plugin timers, including timers created before pairing.

For the first test profile, sign in as the initial server owner (user ID 1). The local administrator can record a physical observation in the room of an enrolled speaker:

```sh
"$server" presence "$dir" "$home" 1 "$living_room_device_id"
```

At expiry the server waits up to two minutes for a live speaker with an available alarm player. An unplayed signal expires. Once offered, the command and its receipt belong to the selected speaker across reconnects. The panel shows the playback outcome.

The authenticated home API supports `POST /api/homes/{home}/timers` with `{"operation":"request-1","origin":"<device ID>","seconds":60,"name":"Tea"}` and an optional `room` ID. Reuse the operation ID on retries. The response includes the timer ID and original Unix deadline in milliseconds. Use `GET` on the collection to list your timers and `DELETE /api/homes/{home}/timers/{id}` to cancel an active timer. A browser request does not record physical presence.

Paired protocol clients can negotiate `timers-v1` and use the same operations for a guest. Reuse the interaction ID for that conversation and the operation ID for retries. The current session supplies the home and origin device. Guest timers default to their original room.

```json
{"type":"timer.request","interaction":"conversation-1","request":{"action":"create","seconds":60,"operation":"request-1"}}
{"type":"timer.request","interaction":"conversation-1","request":{"action":"list"}}
{"type":"timer.request","interaction":"conversation-1","request":{"action":"cancel","id":1}}
```

Each response has type `timer.result`, a numeric HTTP-style status and a JSON body. On create, status 201 indicates a new timer and 200 a replay. Reusing an operation with different parameters returns 409.

### Two-room acceptance test

Build the embedded panel, install Python's `cryptography` package and run the test from the repository root.

```sh
cargo build --locked -p goodwin -p goodwin-server
python server/tests/home_timers.py
```

The test starts a server and two Station processes on loopback. Each Station has its own data directory and a test player that counts non-silent WAV outputs. Timers originate in the kitchen through the authenticated panel API. The test checks another household member's activity, an explicit kitchen destination, and the owner's move to the living room. It interrupts the server after the living room receives the audio, restarts all three processes, and checks the recovered timer and playback counts. The Linux verification job runs this scenario without cloud keys, a wake model, or audio hardware. Use `--bin-dir` to select a different build directory.

## Send an alarm

Choose a device ID from `devices`. Use a unique operation ID for each intended sound and reuse it when retrying that operation. The last argument gives the delivery window in seconds (1–86400). Delivery normally starts on the next ten-second heartbeat.

```sh
command=$("$server" play-alarm "$dir" "$home" "$device" timer-42 60)
"$server" command "$dir" "$home" "$command"
```

The status includes the selected device, deadline, and number of delivery or recovery attempts. `completed` means the speaker's player finished successfully. `expired` and `revoked` mean the command expired or access was revoked before playback was authorized. If playback may have started and its completion could not be established, the outcome is `unknown`.

Peers negotiate `alarm-v1` during the handshake. A heartbeat response can carry one `command` with its session ID and an `action.invoke` request for the registered core alarm. The request contains a command ID and an absolute Unix deadline in seconds. When the local output is free, the speaker sends `action.accept`. The server validates the current lease, inventory and deadline, records the grant, and replies with `action.permission` and its current time in milliseconds. The speaker accounts for elapsed time before starting audio and persists a receipt in its data directory before playback. Following a lost connection after a grant, the server sends `action.status` to the same device. The speaker returns the recorded outcome through `action.result`.

To exercise recovery, build both debug binaries, install the Python `cryptography` package and run `python server/tests/alarm_recovery.py`. The fixture counts WAV outputs and restarts both processes around the completion write.
