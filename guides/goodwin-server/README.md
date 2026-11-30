# Goodwin Server technical specification

**Status:** design proposal. The requirements below describe the intended distributed product. The [current package contract](../../plugins/README.md) remains the baseline for standalone installations.

One self-hosted server can manage several independent homes, for example Home and Work. Each home can pair multiple Stations and companion clients. The home owns shared services, device identities, permissions and routing decisions. A person can start a timer in the kitchen and hear it in the living room, open the home gate from an authenticated phone, or request music in one room while speaking in another.

The [server quick start](../../server/README.md) covers the implemented enrollment and inventory commands.

## Implementation specifications

Start with the [server, Station and companion contract](server.md) and the [plugin SDK, manifest and host contract](plugin-contract.md). Each package below has its own changes, migration rules and acceptance checks.

| Package | Default placement in a paired home | Specification |
| --- | --- | --- |
| Timers | Server scheduler and Station core alarm player | [Timers](plugins/timers.md) |
| Spotify | Server catalogue and controller for each receiver | [Spotify](plugins/spotify.md) |
| Memory | Server store partitioned by person and assistant | [Memory](plugins/memory.md) |
| Weather | Server forecast service | [Weather](plugins/weather.md) |
| Wake-word dataset | Capture and storage on each collecting Station | [Wake-word dataset](plugins/wake-dataset.md) |
| VLESS VPN | Local network service on each host that needs a proxy | [VPN](plugins/vpn.md) |
| OpenAI-compatible | Server cascade provider with named connections | [OpenAI-compatible](plugins/openai-compatible.md) |
| GPT Live | Server realtime provider | [GPT Live](plugins/gpt-live.md) |
| ElevenLabs Live | Server realtime provider | [ElevenLabs Live](plugins/elevenlabs-live.md) |
| Qwen Omni Realtime | Server realtime provider | [Qwen Omni Realtime](plugins/qwen-omni-realtime.md) |
| Gemini Live | Server realtime provider | [Gemini Live](plugins/gemini-live.md) |
| Future smart-home integration | Server or Station adapter for a gate controller | [Gates](plugins/gates.md) |

## Delivery and acceptance

1. **Route one alarm.** Pair two simulated Stations with a headless Linux server, assign rooms, publish inventories and use a test identity to create a personal timer. Pass the restart, lost acknowledgement, room selection and standalone cases in the timer specification. This milestone requires neither a cloud provider nor a voice recognition model.
2. **Move the voice pipeline.** Run the cascade and each realtime guest on the server with local provider fixtures. Exercise two concurrent Stations, follow-up turns, tool authorization, interruptions, stream loss and bounded memory. Bring up memory, weather and per-host network routing. Validate capture, local mute, playback and indicators separately on a physical Mini 3.
3. **Resolve distributed actions.** Demonstrate two independent Spotify receivers and two adapters for one simulated gate. Accept simultaneous playback requests in different rooms and exactly one attempted gate actuation after an ambiguous link failure. Exercise the phone flow over an authenticated remote connection.
4. **Enable personal use.** Replace the test identity with opt-in voice enrollment, implement profile controls and test migration of populated standalone installations. Test loopback and real devices separately. Record results for Mini 3 and any supported ESP build, and identify optional features excluded by its runtime or memory budget.

Proposed first deployment is a single self-hosted Linux server with durable local storage. The server must run without Station hardware. Select the distribution artifact, storage engine, speaker recognition model and remote access deployment before shipping their respective milestones. The companion contract covers sign-in, push-to-talk, target selection and results. Full mobile application design is a separate deliverable.
