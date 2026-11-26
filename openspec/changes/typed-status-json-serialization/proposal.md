# Proposal

## Why

`/api/status` in `hvac-adapter-http` currently formats `HvacState` via `edf_http_diagnostics::DiagnosticPayload` manual string concatenation. Adopting typed `serde` + `serde-json-core` serialization from `edf-http-diagnostics` eliminates manual JSON string formatting and gives `hvac-bridge` the shared `memory` and `cpu` telemetry fields with zero heap allocation.

## What Changes

- **HVAC HTTP Adapter (`hvac-adapter-http`)**:
  - Add `serde` (with `derive`, `default-features = false`) and `serde-json-core` to `hvac-bridge` workspace and `hvac-adapter-http`.
  - Replace `HvacPayload` (`DiagnosticPayload`) manual `write!` formatting with a typed `#[derive(Serialize)]` `HvacStatusDto` mapped from `HvacState` at the HTTP adapter boundary (keeping `hvac-core` free of `serde`).
  - Wire required `MemorySnapshot` and `CpuSnapshot` telemetry into `format_status_json` / `AppState` in `hvac-adapter-http` and `hvac-firmware`.
  - **BREAKING**: Reorganize `/api/status` into five symmetrical top-level buckets (`system`, `network`, `firmware`, `ecosystems`, `device`) matching `edf-http-diagnostics`:
    - `system`: `{ status, uptime_sec, memory, cpu }`
    - `network`: `{ ssid, rssi_dbm, ip, mac }`
    - `firmware`: `{ version, git_commit, build_date, active_slot, slot_valid }`
    - `ecosystems`: `{ available, active }`
    - `device`: `{ type: "hvac_bridge", state: HvacStatusDto }`
- **Frontend & Scripts (`hvac-bridge`)**:
  - **BREAKING**: Update the Solid.js dashboard (`frontend/src/types.ts`, `frontend/src/api.ts`, `frontend/src/store/`, `frontend/src/components/`) to read `status.system.*`, `status.network.*`, `status.firmware.*`, `status.ecosystems.*`, and `status.device.*`, and rebuild `assets/dashboard.html`.
  - Update `scripts/ota.py` (`status["device"]["type"]`, `status["firmware"]`, etc.).

## Capabilities

### New Capabilities
- `http-diagnostics-status`: Typed `serde` + `serde-json-core` serialization for `/api/status` in `hvac-adapter-http` using shared `edf-http-diagnostics` DTOs, required `memory` and `cpu` telemetry, and nested `"device"` HVAC state.

### Modified Capabilities
<!-- None: no existing specs in openspec/specs/ cover /api/status JSON serialization. -->

## Impact

- `Cargo.toml` (workspace `serde` and `serde-json-core` dependencies).
- `crates/hvac-adapter-http`: `Cargo.toml`, `src/router.rs`, `src/server.rs`, `tests/router_tests.rs`, `tests/server_tests.rs`.
- `crates/hvac-firmware`: wire `memory_info` / `cpu_info` providers (or default telemetry snapshots) into HTTP `AppState`.
- `crates/hvac-adapter-http/frontend`: `src/types.ts`, `src/api.ts`, `src/store/*`, `src/components/*`, and compiled `assets/dashboard.html`.
- `scripts/ota.py`.
