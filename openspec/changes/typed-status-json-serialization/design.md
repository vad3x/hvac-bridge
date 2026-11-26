# Design

## Context

See [proposal.md](proposal.md) for motivation. Today, `hvac-adapter-http` implements `edf_http_diagnostics::DiagnosticPayload` for `HvacPayload` using `core::fmt::Write` and `edf_http_diagnostics::write_json_string`, and has no `memory` or `cpu` telemetry in `/api/status`.

Under Hexagonal Architecture, `hvac-core` must remain pure `no_std` with zero `serde` or HTTP transport coupling. All `serde::Serialize` DTOs and `From<&HvacState>` mappings belong in `hvac-adapter-http`.

## Goals / Non-Goals

**Goals:**
- Adopt the updated `serde` + `serde-json-core` `edf-http-diagnostics` API (`StatusDto<'a, D>`, required `MemorySnapshot` and `CpuSnapshot`, nested `device`).
- Replace `HvacPayload` manual `write!` formatting in `hvac-adapter-http/src/router.rs` with a `#[derive(serde::Serialize)]` `HvacStatusDto` mapped from `HvacState`.
- Wire `MemorySnapshot` and `CpuSnapshot` into `hvac-adapter-http`'s `AppState` and `hvac-firmware`.
- Update the Solid.js dashboard and `scripts/ota.py` to consume `status.device.*`, `status.memory`, and `status.cpu`.

**Non-Goals:**
- Adding `serde` derives to `hvac-core` domain structs.
- Changing `/api/action/hvac` query parameter parsing or `/api/logs`.

## Decisions

1. **Typed `HvacStatusDto` in `hvac-adapter-http`**
   - Define `HvacStatusDto<'a>` with `#[derive(serde::Serialize)]` in `hvac-adapter-http/src/router.rs` and implement `From<&'a HvacState> for HvacStatusDto<'a>` (formatting `target_temp_c` and `room_temp_c` into stack-allocated `heapless::String<12>`).
   - *Why:* Keeps `hvac-core` pure domain while eliminating all manual JSON string building in `hvac-adapter-http`.

2. **Required `MemorySnapshot` and `CpuSnapshot` in `hvac-adapter-http` and `hvac-firmware`**
   - Add `memory_info` and `cpu_info` providers (matching `intercom-adapter-http`) to `hvac-adapter-http::server::AppState` with fallback to `SystemDiagnostics` heap fields + `CpuSnapshot::from_cores(&[])` in tests, and wire real ESP32-C6 heap/CPU telemetry from `hvac-firmware`.
   - *Why:* Keeps `/api/status` schema uniform across `edf`, `intercom-matter`, and `hvac-bridge`.

3. **Update `JSON_BUFFER_SIZE` if needed**
   - Verify `JSON_BUFFER_SIZE` (currently `2048` in `hvac-adapter-http/src/config.rs`) accommodates the full `HvacStatusDto` + `memory` + `cpu` + max fabrics/endpoints payload, bumping to `2560` if needed.

## Risks / Trade-offs

- **[Adding `serde` + `serde-json-core` to `hvac-adapter-http`]** → Increases flash slightly on ESP32-C6; verify `cargo build -p hvac-firmware --release` succeeds within partition limits.
- **[Dependency on `edf-http-diagnostics`]** → Requires the `embedded-device-foundation` `edf-http-diagnostics` update to be completed first (tracked in `intercom-matter`'s `typed-status-json-serialization` change).

## JSON & DTO Model Schema

`hvac-adapter-http` uses the shared `edf-http-diagnostics` five-bucket envelope (`system`, `network`, `firmware`, `ecosystems`, `device` — see `intercom-matter` `design.md` for the shared envelope schema and Rust DTOs) with `device` containing `type: "hvac_bridge"` and `state` typed as `HvacStatusDto`:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "type": "object",
  "required": [
    "connected", "power", "mode", "target_temp_c", "room_temp_c",
    "fan_speed", "vane_vertical", "vane_horizontal",
    "wide_vane_adjustment", "operating", "compressor_freq_hz"
  ],
  "properties": {
    "connected": { "type": "boolean" },
    "power": { "type": "boolean" },
    "mode": { "type": "string", "enum": ["heat", "cool", "auto", "dry", "fan_only"] },
    "target_temp_c": { "type": "string", "pattern": "^-?[0-9]+\\.[0-9]$" },
    "room_temp_c": { "type": ["string", "null"], "pattern": "^-?[0-9]+\\.[0-9]$" },
    "fan_speed": { "type": "string", "enum": ["auto", "quiet", "1", "2", "3", "4"] },
    "vane_vertical": { "type": "string", "enum": ["auto", "1", "2", "3", "4", "5", "swing"] },
    "vane_horizontal": {
      "type": "string",
      "enum": ["auto", "left_max", "left", "center", "right", "right_max", "split", "swing"]
    },
    "wide_vane_adjustment": { "type": "boolean" },
    "operating": { "type": "boolean" },
    "compressor_freq_hz": { "type": ["integer", "null"], "minimum": 0 }
  }
}
```

### Rust DTO Model (`hvac-adapter-http`)

`HvacStatusDto` lives in `hvac-adapter-http` (zero `serde` in `hvac-core`) and is passed as `D` into `edf_http_diagnostics::StatusDto<'a, D, T>`:

```rust
// hvac-adapter-http (no_std, zero alloc)
#[derive(serde::Serialize)]
pub struct HvacStatusDto<'a> {
    pub connected: bool,
    pub power: bool,
    pub mode: &'a str,
    pub target_temp_c: heapless::String<12>,
    pub room_temp_c: Option<heapless::String<12>>,
    pub fan_speed: &'a str,
    pub vane_vertical: &'a str,
    pub vane_horizontal: &'a str,
    pub wide_vane_adjustment: bool,
    pub operating: bool,
    pub compressor_freq_hz: Option<u8>,
}

impl<'a> From<&'a HvacState> for HvacStatusDto<'a> {
    fn from(hvac: &'a HvacState) -> Self {
        // Formats target_temp and room_temp via whole_and_tenths() into stack heapless::String<12>
        // without heap allocation.
        ...
    }
}
```

### Sample JSON Payload (`hvac-bridge`)

```json
{
  "system": {
    "status": "Operational",
    "uptime_sec": 3642,
    "memory": {
      "internal": { "free_bytes": 184320, "total_bytes": 327680 },
      "psram": null
    },
    "cpu": {
      "core_0": { "load_pct": 12 }
    }
  },
  "network": {
    "ssid": "Home_IoT_5G",
    "rssi_dbm": -58,
    "ip": "192.168.1.150",
    "mac": "98:A3:16:A6:78:44"
  },
  "firmware": {
    "version": "0.1.0",
    "git_commit": "a1b2c3d",
    "build_date": "2026-11-26",
    "active_slot": "ota_1",
    "slot_valid": true
  },
  "ecosystems": {
    "available": ["matter"],
    "active": {
      "type": "matter",
      "paired": true,
      "properties": { "thermostat_subscribed": true },
      "fabrics": [],
      "endpoints": [
        {
          "id": 1,
          "name": "Thermostat",
          "device_type": "0x0072",
          "clusters": [{ "id": "0x0201", "name": "Thermostat" }]
        }
      ]
    }
  },
  "device": {
    "type": "hvac_bridge",
    "state": {
      "connected": true,
      "power": true,
      "mode": "cool",
      "target_temp_c": "22.0",
      "room_temp_c": "23.5",
      "fan_speed": "auto",
      "vane_vertical": "auto",
      "vane_horizontal": "center",
      "wide_vane_adjustment": false,
      "operating": true,
      "compressor_freq_hz": 45
    }
  }
}
```



