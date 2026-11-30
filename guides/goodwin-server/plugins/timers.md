# Timers

**Baseline.** The [timer plugin](../../../plugins/timers/src/state.rs) persists countdowns, saved phrases and pending alarm IDs. The [local SDK](../../../plugins/sdk/src/timer.rs) reports an alarm through `timer.poll` and accepts `played` after successful playback.

## Required changes

1. Run a home scheduler on the server. Expose the existing create/list/cancel and saved-phrase behavior through the assigned scheduler. An explicitly local timer remains owned by its Station. The Station core exports `goodwin.audio.play_alarm` with a durable command receipt regardless of whether the timer package is installed there.
2. Store owner profile or guest interaction, origin device, creation operation ID and delivery rule atomically with the timer. Supported rules are an explicit room, origin, and follow-person. An identified caller may use follow-person by default. Guests default to origin. Confirm creation only after persistence. Namespace local timer/alarm IDs by scheduler instance. Scope lists, saved context and numbered cancellation choices to their owner and conversation.
3. At expiry, resolve follow-person using a fresh confident observation, then fall back to origin if stale or unavailable before dispatch. For an explicitly requested room use only that room. If no allowed destination is reachable, keep the signal pending through a finite delivery deadline. Expose expired/undelivered alarms in the panel.
4. Retain local `timer.poll` between the owning plugin and host. Extend negotiated alarm metadata or provide a lookup from alarm ID to the persisted delivery rule. Persist a unique operation per scheduler/alarm before sending. Report `played` only after the selected player's successful completion. Extend the host/plugin contract to settle expired or unresolved alarms with their distinct outcome and stop further sound attempts. Poll retries after host restart must find the same operation and terminal result.
5. Existing local timers, saved phrases, offline deadlines and pending alarms stay on the original scheduler when pairing. Direct new personal timers to the server after activation. Retain the current local restart/clock behavior and allow existing timers to finish. An offline Station can start an explicitly local timer and identify it as such.

## Acceptance

- Start a personal timer on the kitchen Station, interact in the living room as the same person, then hear one signal there. A second person's interaction, stale presence or a remote phone interaction must not move the first person's timer. Verify fixed-room and guest behavior separately.
- Drop the result after playback, restart both ends and reconcile the recorded receipt. Assert one observed sound. Inject a crash between audio and durable completion and verify an unknown outcome without automatic replay. Disconnect before dispatch and verify permitted fallback.
- Race cancellation with expiry, submit duplicate creates, and cancel by a numbered choice concurrently in two rooms. Check that each terminal outcome is consistent with the winning operation and no other person's timer is affected. Load a populated legacy state file and exercise standalone and paired operation.
