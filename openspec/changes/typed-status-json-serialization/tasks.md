# Tasks (Wave 2 — `hvac-bridge`)

> **Prerequisite (Wave 1 Blocker):** Complete and verify `../intercom-matter/openspec/changes/typed-status-json-serialization/wave1-edf-tasks.md` in `../embedded-device-foundation` before running this Wave 2 checklist in `/swarm`.

## 1. Dependencies & Workspace Setup

- [x] 1.1 Add `serde` (`default-features = false, features = ["derive"]`) and `serde-json-core` to `Cargo.toml` (`[workspace.dependencies]`) and `crates/hvac-adapter-http/Cargo.toml`, verifying resolution with: `mise exec -- cargo check -p hvac-adapter-http --target x86_64-apple-darwin`

## 2. HVAC HTTP Adapter (`crates/hvac-adapter-http`)

- [x] 2.1 [RED] Update and add unit tests in `crates/hvac-adapter-http/tests/router_tests.rs` covering:
  - **CASE:** formats HVAC status JSON with five buckets and all device state fields
    - **UNIT:** `hvac_adapter_http::router::format_status_json`
    - **GIVEN:** operational `SystemDiagnostics<HvacState>` with `MemorySnapshot` and `CpuSnapshot`
    - **WHEN:** status JSON is formatted into `JSON_BUFFER_SIZE`
    - **THEN:**
      - `device.type == "hvac_bridge"`
      - `device.state` contains `connected`, `power`, `mode`, `target_temp_c`, `room_temp_c`, `fan_speed`, `vane_vertical`, `vane_horizontal`, `wide_vane_adjustment`, `operating`, `compressor_freq_hz`
      - `system.status`, `system.memory`, `system.cpu`, `network`, `firmware`, `ecosystems` are present
  - **CASE:** serializes null for absent HVAC and system optional fields
    - **UNIT:** `hvac_adapter_http::router::format_status_json`
    - **GIVEN:** `HvacState` with `room_temp == None`, `compressor_freq_hz == None`, and `SystemDiagnostics` with `wifi_ssid == None`, `ip == None`, `psram == None`, `active_ecosystem == None`
    - **WHEN:** status JSON is formatted
    - **THEN:**
      - `device.state.room_temp_c == null`
      - `device.state.compressor_freq_hz == null`
      - `network.ssid == null` and `network.ip == null`
      - `system.memory.psram == null` and `ecosystems.active == null`
  - **CASE:** rejects undersized buffer without panicking
    - **UNIT:** `hvac_adapter_http::router::format_status_json`
    - **GIVEN:** a tiny output buffer
    - **WHEN:** status JSON is formatted
    - **THEN:**
      - returns an error without panicking
  - **CASE:** fits maximum fabrics and endpoints within JSON_BUFFER_SIZE
    - **UNIT:** `hvac_adapter_http::router::format_status_json`
    - **GIVEN:** `SystemDiagnostics<HvacState>` with maximum fabrics, endpoints, `MemorySnapshot`, and `CpuSnapshot`
    - **WHEN:** status JSON is formatted into `JSON_BUFFER_SIZE`
    - **THEN:**
      - serialized length <= `JSON_BUFFER_SIZE`
  Verify failure with: `mise exec -- cargo test -p hvac-adapter-http --test router_tests --target x86_64-apple-darwin`
- [x] 2.2 [GREEN] Replace `HvacPayload` (`DiagnosticPayload`) manual `write!` formatting in `crates/hvac-adapter-http/src/router.rs` with `#[derive(serde::Serialize)]` `HvacStatusDto` (`From<&HvacState>`) delegating to `edf_http_diagnostics::format_status_json`, and update `JSON_BUFFER_SIZE` in `src/config.rs` if needed, verifying all tests pass with: `mise exec -- cargo test -p hvac-adapter-http --test router_tests --target x86_64-apple-darwin`
- [x] 2.3 [RED] Update `crates/hvac-adapter-http/tests/server_tests.rs` covering:
  - **CASE:** GET /api/status matches golden five-bucket HVAC JSON snapshot
    - **UNIT:** `GET /api/status`
    - **GIVEN:** running HTTP server with `SystemDiagnostics<HvacState>`, `MemorySnapshot`, and `CpuSnapshot` providers
    - **WHEN:** client sends `GET /api/status` and compares parsed JSON against the expected five-bucket HVAC snapshot
    - **THEN:**
      - HTTP status == 200 and `Content-Type == "application/json"`
      - parsed JSON equals the expected five-bucket snapshot (`system`, `network`, `firmware`, `ecosystems`, `device` with `type == "hvac_bridge"`) with no stray legacy keys
  Verify failure with: `mise exec -- cargo test -p hvac-adapter-http --test server_tests --target x86_64-apple-darwin`
- [x] 2.4 [GREEN] Wire required `MemorySnapshot` and `CpuSnapshot` providers into `hvac-adapter-http/src/server.rs` (`AppState` and `/api/status` route) and `crates/hvac-firmware/src/main.rs`, verifying tests pass with: `mise exec -- cargo test -p hvac-adapter-http --test server_tests --target x86_64-apple-darwin`

## 3. HVAC Solid.js Dashboard, Scripts & Firmware Verification

- [x] 3.1 [RED] Add/update frontend type & API check in `crates/hvac-adapter-http/frontend` covering:
  - **CASE:** frontend status model consumes five-bucket HVAC schema
    - **UNIT:** `fetchStatus`
    - **GIVEN:** five-bucket `/api/status` payload for `hvac_bridge`
    - **WHEN:** type-checked by TypeScript
    - **THEN:**
      - status model requires `system`, `network`, `firmware`, `ecosystems`, and `device` (`type == "hvac_bridge"`, `state` with all 11 HVAC fields)
      - dev mock fallback status conforms to the five-bucket schema
  Verify failure with: `mise exec -- cargo fe-check`
- [x] 3.2 [GREEN] Update `crates/hvac-adapter-http/frontend/src/types.ts`, `src/api.ts`, `src/store/*`, and `src/components/*` to consume `status.system.*`, `status.network.*`, `status.firmware.*`, `status.ecosystems.*`, and `status.device.*`, then rebuild `assets/dashboard.html`, verifying with: `mise exec -- cargo fe-check && mise exec -- cargo fe-build`
- [x] 3.3 Update `scripts/ota.py` (`status["device"]["type"]`, `status["firmware"]`, etc.) for the updated `/api/status` schema, and verify full host test suite + ESP32-C6 release firmware build: `mise exec -- cargo test -p hvac-core -p hvac-adapter-http -p hvac-pairing-tool --target x86_64-apple-darwin && mise exec -- cargo build -p hvac-firmware --release`
