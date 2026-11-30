# Weather

**Baseline.** The [Weather plugin](../../../plugins/weather/README.md) uses a configured city, an optional city in the request and a ten-minute forecast cache. It supplies a forecast tool, Now card and page.

**Changes.** Install one native package built for the home server architecture. Expose its forecast as a shared read action. A city explicitly supplied by the user applies to that request only. Otherwise use the home city. Use the resolved location to key cached observations and preserve local forecast time, units and city disambiguation. Return results to the originating interaction. Panel and Now use the same service. Place outbound requests and any plugin proxy selection on the executing host.

**Settings and migration.** Make `city` home-scoped for the server instance. During migration present candidate cities from existing Stations, retain local defaults while standalone and let the administrator resolve conflicts. The service can start with independent empty caches.

**Acceptance.** Request Brest from the kitchen while another Station requests the configured home city. Verify forecast, time and cache isolation. Update the home city and confirm that both panels display the new default. Exercise unavailable upstream data and an unsupported native package architecture.
