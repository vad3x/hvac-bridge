# Design

## Context

See [proposal.md](proposal.md) for motivation. Currently, `hvac-bridge` relies on:
- Local `[patch.crates-io]` overrides for `rs-matter` and `rs-matter-stack` and a local path dependency for `rs-matter-embassy` with custom features (`dhcpv4-hostname`, `mld-v1-compat`, `nd-learn-from-frames`).
- `EmbassyWifiMatterStack` / `EmbassyWifi` in `hvac-adapter-matter/src/controller.rs`, plus `rs_matter_embassy::enet::wait_global_stack()` and `global_stack()` in `hvac-firmware`.
- Direct `esp_hal` / `esp_rtos` / `esp_alloc` initialization inside `hvac-firmware/src/main.rs` and `esp_wifi_sys_esp32c6` FFI inside `hvac-firmware/src/hardware_info.rs`.

## Goals / Non-Goals

**Goals:**
- Use upstream `project-chip/rs-matter` (`main`) and `sysgrok/rs-matter-embassy` directly without local `[patch.crates-io]` overrides or `rs-matter-stack`.
- Adopt `intercom-matter` `v1` (`205c6b1`) patterns: firmware-owned `embassy-net` stack, `edf_matter::ipv6_compat::wrap_ipv6_compat`, `MatterWirelessDriver` port, `platform/{mod,mock,c6/*}`, `WifiConfig`, and `WirelessBootMode` / `select_wireless_boot_mode`.
- Keep all host tests and the `riscv32imac-unknown-none-elf` release build green, preserving HVAC's composed Endpoint 1 (`RoomAirConditioner` `0x0072`).

**Non-Goals:**
- Migrating `hvac-bridge` or `embedded-device-foundation` to unreleased `embassy-net` (`xarxa`) / `esp-hal` git `main` branches.
- Adding Matter-over-TCP (`EnetStack::new_with_tcp`) or 4 MB DevKit flash profiles (HVAC targets 8 MB ESP32-C6-WROOM-1-N8).
- Modifying CN105 UART1 protocol logic or HTTP dashboard UI.

## Decisions

### 1. Pin `rs-matter-embassy` to upstream commit `0bf4ca5` and patch `rs-matter` to upstream `main`
- **Decision:** Keep `rs-matter = { version = "=0.4.1", default-features = false }` in `[workspace.dependencies]` with `[patch.crates-io] rs-matter = { git = "https://github.com/project-chip/rs-matter" }` (`main`), and point `rs-matter-embassy` to `git = "https://github.com/sysgrok/rs-matter-embassy", rev = "0bf4ca5"`.
- **Rationale:** Both `rs-matter-embassy` (`0bf4ca5`) and `edf-matter` depend on `rs-matter` by crates.io version (`0.4` / `=0.4.1`), and crates.io `0.4.1` lacks `rs-matter-stack` (`stack-max-im-buffers-4`); patching `crates-io` to `project-chip/rs-matter` resolves all crates cleanly to upstream `main` without local forks. Meanwhile, upstream `sysgrok/rs-matter-embassy` `master` merged PR #99 (`a2dd866`), which switches `embassy-net` to unreleased `xarxa` (`ipv4`/`ipv6` feature renames) and `esp-hal`/`esp-radio`/`embassy-time` to git `main`. That is incompatible with `embedded-device-foundation` (`edf-matter`, `edf-http-*`), `picoserve = "=0.20.1"`, and `embassy-net = "=0.9.1"`. Commit `0bf4ca5` (*"feat(wifi): add WifiConfig for configurable ESP scan, connection, and result handling (#97)"*) includes all merged upstream patches while staying on `embassy-net = "0.9"`, `esp-hal = "~1.2"`, and `esp-radio = "1.0.0-beta.1"`.
- **Alternative considered:** Tracking `rs-matter-embassy` `master` (`a2dd866`) and patching `embassy-net`/`esp-hal`/`embassy-time` across both `hvac-bridge` and `embedded-device-foundation`. Deferred as out of scope and high churn.

### 2. Firmware-owned `embassy-net` stack and `edf_matter::ipv6_compat`
- **Decision:** Move Wi-Fi controller creation, `wrap_ipv6_compat(esp_radio::wifi::Interface::station())`, `create_enet_stack(...)`, and `ConfigV4::Dhcp(dhcp_config_with_hostname(hostname))` into `crates/hvac-firmware/src/platform/c6/wireless.rs`. Expose `enet_stack()` via `SingleCoreStackCell` for `hardware_info` / `platform::ip_address()`, and pass `hw.enet_stack` directly to `HttpServer::new(...)` while running `hw.enet_runner.run()` alongside `matter.run()`.
- **Rationale:** Matches `intercom-matter` `v1` (`205c6b1`), removes `wait_global_stack()` / `global_stack()` globals, and replaces removed `rs-matter-embassy` features (`dhcpv4-hostname`, `mld-v1-compat`, `nd-learn-from-frames`) with `edf_matter::ipv6_compat` and `embassy-net`'s `dhcpv4-hostname` feature.

### 3. `EspWifiController::with_wifi_config` in `0bf4ca5`
- **Decision:** Configure `EspWifiController` using `EspWifiController::new(self.wifi_controller).with_wifi_config(WifiConfig::new().with_scan_method(ScanMethod::AllChannels).with_failure_retry_cnt(3))`, matching `intercom-matter` `v1` (`205c6b1`).
- **Rationale:** Upstream PR #97 (`0bf4ca5`) replaced `EspWifiController::with_protocols` with `EspWifiController::with_wifi_config(WifiConfig)`, and `intercom-matter` `v1` (`205c6b1`) validated `AllChannels` + `failure_retry_cnt(3)` against `0bf4ca5`.

### 4. `MatterWirelessDriver` port and `WirelessBootMode` policy
- **Decision:** Add `WirelessBootMode` (`OperationalWifiOnly`, `BleWifiCoex`) and `select_wireless_boot_mode(is_commissioned)` in `hvac-core/src/domain/ecosystem.rs`, re-export from `hvac-adapter-matter::commissioning`, and parameterize `MatterController<S, R, W, H>` over `W: MatterWirelessDriver` (matching `intercom-adapter-matter`). Preserve `hvac-adapter-matter`'s multi-cluster-per-endpoint merging in `register()`.
- **Rationale:** Keeps `hvac-adapter-matter` decoupled from `esp-hal`/`esp-radio` for host unit tests and avoids running BLE coex unnecessarily when already commissioned.

### 5. `platform/` module layout in `hvac-firmware`
- **Decision:** Add `crates/hvac-firmware/src/platform/{mod.rs,mock.rs,c6/{mod.rs,board.rs,wireless.rs}}` gated by `target_os = "none"` / `not(target_os = "none")` (consistent with `intercom-firmware`), and delegate `hardware_info.rs` queries to `crate::platform::*`.
- **Rationale:** Isolates `esp-hal`/`esp-radio` wiring from `main.rs` and `hardware_info.rs`, enabling clean host test compilation.

## Risks / Trade-offs

- **Upstream `rs-matter` (`main`) API drift vs `0bf4ca5`:** `rs-matter` `main` (`4e4105a`) has newer commits beyond `0bf4ca5`'s original lockfile (`#672`–`#678`). → Verify compilation of both `x86_64-apple-darwin` host tests and `riscv32imac-unknown-none-elf` release build immediately after updating manifests.
- **SRAM / Heap headroom on ESP32-C6:** Moving `EnetMatterStackResources` (`StaticCell`) and `EnetMatterUdpBuffers` (`Box::leak`) into `platform/c6/wireless.rs` changes static `.bss` vs heap allocation. → Verify `cargo build -p hvac-firmware --release` links cleanly within ESP32-C6 RAM limits.
