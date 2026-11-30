# Gemini Live

**Baseline.** The [Gemini Live guest](../../../plugins/gemini-live/src/lib.rs) uses Gemini activity boundaries, function declarations, tool results and streaming audio.

**Changes.** Register a server realtime role and isolate upstream state per conversation. Preserve setup, activity start/end, follow-up and authorized function calls. Forward Station interruptions into the affected activity and suppress obsolete audio locally. Upstream conversation history follows Gemini's interruption behavior. Preserve correlation of provider call IDs and scope them to their session.

**Settings and migration.** Keep the Gemini key and network route on the executing host. Reuse provider ID, assistant model, language and voice. Verify the server instance with the migrated assistant selection before routing new conversations to it.

**Acceptance.** Use a local Gemini protocol fixture to inspect setup and authorized function declarations. Reuse a call ID in two separate sessions and verify isolated results. Interrupt one Station while the other receives speech, then finish both sessions. Check that old activity frames cannot resume interrupted playback and that guest resources are released.
