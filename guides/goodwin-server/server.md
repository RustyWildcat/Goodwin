# Home server, Station and companion

## Responsibilities and state

One server hosts multiple homes. Use a stable home ID in membership, rooms, targets, plugin instances, credentials, settings, presence, timer ownership and command recovery. A companion user with membership in several homes selects one before starting an interaction. Bind the selection to the authenticated session. Changing homes requires checking membership again. A Station enrollment belongs to one home. Resolve names and fallback routes within the interaction's home, including when another home has an identically named room or player. Test with two homes on one server, overlapping display names and a credential authorized for only one home.

| Component | Owns |
| --- | --- |
| Home server | Pairing, membership and permissions, plugin hosting, profiles, observations, conversation isolation, target registry, invocation journal, settings revisions and home panel |
| Station | Wake word, microphone mute and gains, capture, audio output, interruption and indicators, local plugins, durable receipts for remote effects |
| Companion | User sign-in and revocable device authorization, push-to-talk, selected home/target and private reply channel. The originating phone can be outside the home. |
| Plugin | Domain behavior and state for its declared role. The host validates permissions, selects routes and provides negotiated services. |

Persist the home ID, users, devices, rooms, bindings, plugin instances, configuration and command journal across server restarts. Rooms and display names can change without changing identity. A logical target names something the user can act on. A route identifies an instance and its local target handle for one action/version. Keep multiple routes to an object and multiple objects in one room. Persist historical inventories for diagnostics. Routability expires with the live session.

Pairing is explicit and admin-authorized. Use a short-lived, single-use enrollment credential and establish the server's identity during pairing. Subsequent outbound Station connections use TLS with server verification and a revocable device credential. A phone also authenticates its user. Enforce membership and per-target action permissions at dispatch time for voice, panel and companion alike. Revocation invalidates live sessions. A speaker match can personalize routing. Sensitive actions such as gate opening require a principal authorized through the companion or another explicitly configured authenticated control.

## Control protocol v1

The [Companion HTTPS API](../../server/README.md#companion-sign-in-and-home-selection) implements user sign-in, session-bound home selection and phone revocation. The Station control connection uses the protocol below.

Use a persistent WebSocket over TLS. Device identity comes from authentication. Bind every frame to the negotiated connection. Ignore traffic from superseded sessions. The following message names and fields are proposed v1 contracts.

| Exchange | Required behavior |
| --- | --- |
| Client `hello` → server `welcome` | Exchange supported protocol versions and feature flags. Server selects a common version, assigns `sessionId` and advertises heartbeat, frame/queue limits and server time. Return incompatibility before activation if no version matches. |
| Host `device.inventory` → server | Full snapshot for this session with increasing `revision`, installed plugin IDs/versions/states and exported actions, versions, schemas, local handles, availability and optional external target identities. Atomically replace the preceding snapshot. The server host registers its local instances through the same registry. |
| `ping` / `pong` | Missed negotiated deadline makes the session unroutable. A reconnect uses backoff, a fresh session and a full snapshot. Reconcile outstanding commands and settings before advertising affected actions as ready. |
| Server `action.invoke` → host | Include `commandId`, action/version, instance, local target handle, validated arguments and `expiresAt`. The host resolves these against its current registration and permissions. A valid server-assigned deadline is required for side effects. Refuse time-sensitive execution when deadline validity cannot be established. |
| Host `action.result` → server | Report `accepted`, `completed`, `rejected` or `unknown` and structured detail. `rejected` guarantees no effect was attempted. An error after attempting execution carries `unknown` unless the outcome is proven. Domain result distinguishes controller acceptance, audio playback and sensor state. |
| Server `action.status` → host | Query the stored receipt by `commandId` after loss of contact. Unknown or missing historical records cannot establish that an effect never happened. |
| `settings.apply` / `settings.result` | Deliver the scoped desired revision to its authorized consumer. Report applied revision or validation error. See the [settings contract](plugin-contract.md). |
| `target.state` | Report a bound target, property, observation time and sequence within the publishing session. Discard stale updates. Show source and freshness to clients. State observations do not dispatch commands. |

**Routing.** Resolve the explicit target or room first. Otherwise use the domain rule, for example origin room for new music or a fresh personal observation for a timer. Apply authorization, action semantics, compatible version and current availability. For a single logical target choose its configured primary eligible route, then an ordered eligible alternative. Ask the user if multiple logical targets still fit. Persist the selected route before sending. Revalidate at the receiving host if a plugin or binding changed. Deliver replies to the originating interaction unless the requested action has its own output target.

**Command recovery.** Allocate an operation ID at ingress and deduplicate client retries under that authenticated client. Persist the decision and an attempt with a unique `commandId` before transmission. At the receiving host, bind the receipt to the full request, persist acceptance before effect, and return the prior outcome on duplicate delivery. Reject ID reuse with different content. A crash between physical execution and recording completion leaves an unknown outcome. Retain receipts through the entire negotiated retry window and reject expired deliveries after receipt eviction. Serialize decisions for a single operation so parallel dispatch workers cannot both send. A definitive pre-effect rejection permits a new attempt on an alternative route under the same operation. Once dispatch is uncertain, reconcile with the original executor or report unknown. A new route for an uncertain side effect requires a domain guarantee shared by both executors. Never broadcast a single-target action. Bound queues and expire undelivered commands.

**Target identity.** A trusted integration may report a stable identity in a host-approved namespace, including the particular resource or channel. Merge routes only within the same home and compatible target type. Names, rooms, network addresses and adapter-local IDs are insufficient. Offer explicit reversible linking for unrelated namespaces. Replacing hardware or changing a binding invalidates stale routes. Audit link, unlink, issuer, selected route, timestamps and outcome. Redact credentials and exclude raw audio from command logs.

### Timer delivery example

Assume the server has placed the living-room Station's ready core action in the home registry. At expiry it resolves a personal timer to that Station and records an attempt. The following frames illustrate one successful exchange over the selected Station's connection.

```json
{"type":"action.invoke","commandId":"cmd-981","action":"goodwin.audio.play_alarm","version":1,"instance":"core","target":"speaker","args":{"sound":"timer"},"expiresAt":"2026-11-30T15:12:30Z"}
```

```json
{"type":"action.result","commandId":"cmd-981","status":"accepted"}
```

```json
{"type":"action.result","commandId":"cmd-981","status":"completed","result":{"played":true}}
```

Here `target` is the handle exported by this executor. The logical home target, operation ID, route and original timer owner stay in the server journal or owning plugin. Only the last frame permits the scheduler to acknowledge successful playback. If it is lost, the server sends `action.status` for `cmd-981` after reconnect.

## Voice and presence

Keep wake detection, mute and immediate playback stop on the Station. Open a voice session after activation. Negotiate audio formats and limits, identify session, turn and stream, and sequence binary audio frames. Bound queued input and output, prioritize stop/control messages, discard late frames from interrupted turns and abort a stream on an unrecoverable gap. Apply recognition gain exactly once on the capture path. Use the existing provider formats through a server adapter. For realtime, count samples actually played at the provider output rate. On disconnect, stop stale audio, cancel the affected upstream session and release resources. Other rooms continue. Preserve stage selection, buffered and streaming replies, follow-up and authorized tool calls. Restore local indicators on exit.

Enrollment requires an identified person and explicit participation. Store deletable voice templates on the home server. Compare the activated utterance against enrolled profiles. Low confidence or ambiguity yields a guest interaction. Bind a recognized person's observation to the capture Station, room and server time. Only a newer confident interaction updates that person's presence. Remote phone use supplies no home room. Apply a finite configurable freshness window and test both sides of its boundary. Deleting a profile removes templates and observations. Define a measured matching threshold using held-out speakers and false matches before enabling recognition by default.

Conversation and numbered clarifications are scoped to the authorized user/guest interaction and conversation ID. A new speaker must not inherit another person's history. Expose person recognition, permission identity and interaction origin as distinct host context. The physical output and the spoken reply can have different destinations.

## Administration, migration and acceptance

- The home panel shows devices/rooms, last contact, live actions versus installed packages, target bindings, primary routes, settings revisions and pending/unknown operations. Users can select and identify a player, revoke a device, and review an action's observed outcome. A disconnected Station retains local access through its configured panel mode. Household administration requires authorization.
- Show an inventory and placement preview when pairing an existing Station. Administrator selects roles to move, configures required server credentials and verifies server readiness before switching new requests. Existing local work retains one owner until completed or explicitly transferred. Unpairing restores available local roles and reports missing configuration. Home data and other rooms survive.
- Acceptance fixture: restart the server after saving an attempt, disconnect before and after host acceptance, replay an old inventory, replace a session, revoke a phone, uninstall a plugin mid-call and race two workers for one command. Verify receipts and the number of observed effects at the executor.
- Acceptance fixture: create two profiles and one guest, move one between rooms, invoke a command from outside the home and interrupt simultaneous conversations independently. Verify room selection, history isolation and replies at the origin. With the server unavailable, demonstrate configured standalone functions and a clear unavailable result for server-only actions.
