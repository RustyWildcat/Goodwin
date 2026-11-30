# ElevenLabs Live

**Baseline.** [ElevenLabs Live](../../../plugins/elevenlabs-live/src/lib.rs) uses the compatible realtime guest with ElevenLabs audio/session settings and special handling of an already-active response.

**Changes.** Host the WASM guest and upstream WebSocket on the server. Preserve the provider's configure, audio, interruption and follow-up behavior. Maintain a separate upstream conversation, pending poll and tool-call map for each active home session. Stop local audio immediately on interruption. Prevent late chunks from a prior response reaching the player after a new turn begins.

**Settings and migration.** Keep the ElevenLabs key and proxy selection with the executing connection/host. Keep model and voice in assistant settings. Preserve the provider ID and preview current settings when switching an existing Station to a configured home instance.

**Acceptance.** Send distinct model/voice pairs from concurrent sessions through a loopback fixture. Inject the supported already-active-response condition in one session and verify recovery without swallowing unrelated provider errors. Interrupt playback, perform a permitted tool call, continue with a second turn and then disconnect. Verify scoped audio, tool results and cleanup.
