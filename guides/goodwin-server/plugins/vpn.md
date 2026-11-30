# VLESS VPN

**Baseline.** [VLESS VPN](../../../plugins/vpn/README.md) runs local Linux workers, selects a verified engine, and applies per-package routing. The plugin retains its profile and assignments across restarts.

**Changes.** Treat VPN as a host-local network service on supported Linux server and Station hosts. A package role's outbound HTTP/WebSocket uses the policy of its execution host. Configure assignments per host/package and preserve the existing behavior for multiple connections in that package. Keep local receiver controls and the home orchestration channel reachable independently of the optional provider proxy. A selected unavailable VPN blocks assigned upstream requests until the operator restores it or chooses Direct.

**Settings and migration.** VLESS links, subscription credentials, engine cache and worker lifecycle belong to the execution host. Retain existing Station assignments and verified profiles on pairing. Configure and verify any server profile explicitly. The panel can edit the chosen instance and show health, applied revision and routing assignments. Mask credentials. Scope `probe_url`, subscription interval and replacement checks to that instance. Package, fetch and verify engine artifacts for the host architecture.

**Acceptance.** Route a server-hosted voice provider and Station-local Spotify web traffic through separately configured fixtures. Verify that disabling one VPN affects only its host and that Soloist control remains local. Exercise connection replacement, subscription refresh, invalid replacement, worker restart and unsupported host architecture. Reconnect two hosts with different assignments and verify that no profile or credentials are copied between them.
