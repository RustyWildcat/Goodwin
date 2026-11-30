# Distributed plugin SDK and host contract

This proposal extends the [package and RPC contract](../../plugins/README.md). Machine identifiers below are proposed public contract names. The local plugin RPC and the authenticated device protocol have independent versions. Native and WASM plugins use the same logical actions while retaining existing runtime and host-service checks.

## Package declarations and discovery

A package retains its stable plugin ID. It declares roles, allowed host kinds, required host features, versioned actions and settings consumers. A role is a deployable subset of a package. The administrator activates supported roles per instance. Loading the player role alone must not initialize the catalogue or require catalogue credentials. Native roles require packages for the execution host's OS and architecture. WASM roles require the negotiated engine, budgets and imports. Installation and activation report unmet requirements.

Example fragment for the proposed Spotify manifest extension:

```json
{
  "roles": [
    {"id":"catalog","runsOn":["server","station"],"actions":["spotify.catalog.search"]},
    {"id":"player","runsOn":["server","station"],"actions":["spotify.player.play_uri"]}
  ],
  "actions": [
    {"id":"spotify.catalog.search","version":1,"effect":"read","visibility":"internal"},
    {"id":"spotify.player.play_uri","version":1,"effect":"write","visibility":"internal"}
  ],
  "settings": [
    {"id":"market","type":"text","scope":"connection","consumers":["catalog"]},
    {"id":"soloist_url","type":"text","scope":"instance","consumers":["player"]}
  ]
}
```

During `initialize` the host offers supported extensions and enabled roles. The plugin registers the ready subset, input and result schemas, local target handles, optional external identities and subscribed state. The host supplies instance identity, enforces declarations and publishes changes in its device snapshot. A registered action may become unavailable without uninstalling the package. Core actions such as `goodwin.audio.play_alarm` use the same catalogue. Restrict the core namespace and external identity namespaces to authorized publishers.

Distinguish assistant tools, internal actions and administrative operations. Give the model a stable user-facing tool once after target/permission filtering. Keep executor handles, credentials and internal workflow steps in the host. A plugin may request a declared dependency through a host-mediated action call with an operation ID, logical target and deadline. The host enforces caller grants, original user authorization, cancellation, schema/size limits and target binding on every hop. Prevent delegation from expanding privileges or recursively calling without a depth limit. Standalone hosts can resolve the same call locally. Spotify owns search → URI → playback and the server owns target resolution.

## Instances, data and settings

Use home-scoped instance identity derived from host, package and installation identity. An upgrade keeps identity and data, while replacement/reinstallation must revalidate bindings before taking over pending work. Avoid collisions between two installations with the same package ID. A plugin's local target handle is meaningful only within its registered instance. Expose capability version and effect semantics independently of package version. UI actions, voice tools, cached context and provider calls must use the same effective scope.

| Setting scope | Authoritative copy and delivery |
| --- | --- |
| `home` | Home server stores a shared preference and publishes it to registered consumers in this home. |
| `user` | Server stores it under an authenticated profile and exposes it only in that user's authorized context. |
| `connection` | Named provider/service connection owns its endpoint and account-specific values. Deliver only to the role using that connection. |
| `instance` | Address, hardware or host-specific override belongs to one installation. The server can manage its desired revision when enrolled. |
| `local` | Execution host owns device-private state and credentials. Expose only declared status or explicitly authorized operations. |

Settings fields declare their scope, consumers, type, validation, required roles and sensitivity. Resolve instance/connection/profile references explicitly. Secrets use host references where supported, privileged entry/rotation and masked presence in UI, journals and inventory. Use scoped authenticated delivery only when an execution host actually requires secret material. Runtime state such as queues, playback position, facts, recordings and scheduled work has a domain owner and a separate read/update API.

Use revisioned writes with an expected base revision. Commit validated changes atomically per settings scope and deliver a snapshot of the consumer's effective settings. A stale edit returns the current revision. A disconnected consumer receives the latest applicable snapshot on reconnect. The host reports desired/applied revision separately, retries safely and keeps the last working configuration on apply failure. Removing a role withdraws its capabilities and access to credentials.

## Compatibility and acceptance

- A legacy v1 package continues using its local tools, storage, settings and panel routes. Remote export is opt-in. A host that cannot enforce distributed requirements must reject activation of a distributed-only package or select its declared standalone entry point. Verify old package/new host and new multi-role package/old host combinations before selecting manifest versioning for release.
- Preserve stable tool and provider names used by existing assistants. Bind panel pages and Now cards to an explicit home, instance or target. Authorize access at the host for every request, including status, plugin assets that require authorization, and administrative mutations. Maintain cancellation, per-instance storage isolation, WASM bounds and host-managed upstream networking.
- SDK fixtures must cover native and WASM registration, unavailable roles, malformed schemas, unsupported version, stale snapshot, duplicate local handles, forged identity, unauthorized cross-role calls, masked secrets and stale settings revisions. A catalogue-only instance and player-only instance must work independently. Verify that disabling one instance removes only its actions and leaves the package's other instances usable.
