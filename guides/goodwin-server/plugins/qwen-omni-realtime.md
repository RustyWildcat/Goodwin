# Qwen Omni Realtime

**Baseline.** The [Qwen WASM guest](../../../plugins/qwen-omni-realtime/src/lib.rs) waits for the upstream greeting and input commit, accepts microphone input and handles tool results in the same conversation.

**Changes.** Run the realtime guest and Workspace connection on the server by default. Preserve Qwen's greeting/commit sequencing, 16 kHz input, 24 kHz reply path and tool restrictions. On interruption cancel generation, drop stale output at the Station and continue the affected conversation according to the provider dialect. Represent upstream history accurately when the provider retains unheard audio. Route ordinary text chat to its configured chat provider.

**Settings and migration.** Bind `workspace_domain` and `key` to the same server connection and apply its execution-host proxy assignment. Keep model/voice in the assistant. Preserve the package ID and legacy native/WASM settings mapping. Validate a matching Workspace and key before switching new Station sessions.

**Acceptance.** With a local upstream fixture, delay greeting and commit for one Station while another finishes a turn. Check audio formats, tool result correlation, interruption without unsupported truncation, and independent close. A Workspace mismatch fails that connection and appears as a redacted diagnostic. Upgrade a populated configuration and verify its provider reference and voice selection.
