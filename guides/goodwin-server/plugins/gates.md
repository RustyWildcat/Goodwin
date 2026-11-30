# Future smart-home plugin: gates

**Scope.** Proposed reference integration for a future smart-home package. A simulated controller with two independent adapters is sufficient to verify the server contract. The choice of real controller and adapter is a separate integration decision.

## Registration and identity

The package may host a controller adapter on the server or a Station. Each ready instance exports a local handle, exact supported action and version, target type, and optional external identity. Distinguish `gate.open`, `gate.read_state` and `gate.trigger`. A pulse-only toggle cannot fulfill an open request. Home settings own the display name, room, permissions and preferred route. Adapter endpoints and channel mapping belong to the instance. Controller credentials stay with the executing connection.

For example, the server's handle `driveway` and a garage Station's handle `relay-1` may report the same trusted namespace and value `GX74019/channel-1`. Register both routes to one logical gate. A second channel on that controller represents a separate target. If the adapters report unrelated identities, offer administrator-confirmed linking and unlinking. Preserve that binding across reconnects. Detect replacement hardware and require explicit rebinding when continuity cannot be established.

## Command and observation

An authenticated companion asks to open the driveway gate. Verify rights on that logical target and expose one permitted open action. Select one eligible route, journal the attempt and send a short-lived command. Fail over only after a definite pre-effect failure. If the adapter may have sent the command, reconcile or read an independent state sensor and report what is known. A sensor reporting open establishes the current position, not which command caused it. Never retry a toggle to infer the outcome. The reply returns to the phone. Show controller acceptance and observed physical state separately.

## Acceptance

Use two adapters and a countable simulated actuator. Verify one actuation for two matching identities, duplicate requests, lost acknowledgement and a server restart. Repeat with manual linking and unlinking, two channels, a toggle-only alternate, an unauthorized user and an expired phone request. Only a pre-dispatch outage or explicit pre-effect rejection may switch the operation to a second executor. A read-only observation can come from either authorized route. Report real hardware verification separately.
