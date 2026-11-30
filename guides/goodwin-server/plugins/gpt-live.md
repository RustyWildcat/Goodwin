# GPT Live

**Baseline.** [GPT Live](../../../plugins/gpt-live/src/lib.rs) is a WASM guest using the shared realtime dialect and a host-managed upstream WebSocket.

**Changes.** Register a server realtime role requiring WASM WebSocket and the existing realtime RPC. Map each home voice session to its own guest session and upstream conversation. Route tool results, transcripts and audio by session/turn. Use the Station's played-sample report to cancel generation and truncate upstream audio at the heard position. Leave capture and immediate playback stop at the Station. Keep panel text chat on its assigned cascade provider.

**Settings and migration.** Place this package's OpenAI key and VPN assignment on the executing host. Preserve its provider ID and assistant-owned model, voice and language selections. Switching the assistant to the ready server instance must preserve independent OpenAI-compatible connections and keys.

**Acceptance.** Using the actual guest and a loopback WebSocket, open sessions from two Stations, interrupt one partway through a reply, check the truncation offset and continue that conversation. The other session continues. Replay a provider tool-call ID and verify one authorized home operation within that session. Revoking or disconnecting a Station closes its upstream socket and releases bounded buffers.
