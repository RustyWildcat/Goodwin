# Spotify

**Baseline.** [Spotify](../../../plugins/spotify/README.md) searches the catalogue, sends a URI to a signed-in Soloist receiver and exposes transport, state and queue views. Both roles currently share [one settings form](../../../plugins/spotify/manifest.json).

## Roles and request flow

- **Catalogue** runs on the server by default. Expose internal `spotify.catalog.search` for query, item type and market. Return the selected Spotify URI and display metadata. Keep the existing matching behavior for tracks, albums and playlists.
- **Player** runs beside or within reach of a particular Soloist receiver. Bind a logical player to the room where audio is heard. Register `spotify.player.play_uri` and only the transport and read operations supported by that receiver. Receive music directly through Soloist. The home protocol carries commands and state.
- Keep a single user-facing play tool. Resolve explicit room/player, then the conversation's applicable target for transport controls, or origin room for a new playback request. Respect the room default and clarify ambiguity. The plugin fixes the player and its listening connection before choosing the catalogue market, searches once, then uses the host action API to deliver the URI to that player. If the selected receiver disappears, return unavailable for that target.
- Carry command and interaction IDs through asynchronous search. A newer play request supersedes an unfinished request for the same player. Check its generation before dispatching a late search result. Other rooms search and play independently. Soloist dispatch acceptance and observed playback are separate results. Bind Now, player page, queue, history and command status to the selected receiver.

| Value | Owner and synchronization |
| --- | --- |
| `client_id` and `client_secret` | Catalogue connection. Only the catalogue executor needs them. Keep the short-lived app token in that executor. |
| `market` | Catalogue setting selected for the listening connection. Support one household default and explicit mapping for players with different listening accounts. |
| `soloist_url` and managed receiver availability | Address belongs to the player instance. Deliver an edit only to that instance. Preserve the local launcher's existing lifecycle on supported hosts. |
| Room, player name, defaults and bindings | Home registry. Update the directory and UI without restarting the receiver. |
| Soloist API key and signed-in session | Receiver-local. Provision or repair at that receiver. Read queue and playback state live. |

## Migration and acceptance

Allow both roles on an existing standalone installation. On pairing, retain its receiver, room assignment once chosen and local session. Configure server catalogue credentials and verify a search before switching. The player role can start with only its receiver settings.

Issue different concurrent requests in two rooms, replace one slow request, and verify both resulting URIs at the intended receivers. Target the living room from the kitchen, then pause the same player in a follow-up. Test an unavailable target, two receivers with different markets, and a receiver acknowledging a command before audio begins. An offline room receives only its own latest settings revision on reconnect. Inspect inventory and network fixtures for absence of catalogue secrets on player-only nodes and of music segments in the server link.
