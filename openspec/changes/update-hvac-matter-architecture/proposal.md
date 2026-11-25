# Proposal

## Why

`hvac-bridge` currently depends on local `[patch.crates-io]` overrides for `rs-matter` and `rs-matter-stack`, a local path dependency for `rs-matter-embassy`, and `rs-matter-embassy::enet::wait_global_stack()` / `EmbassyWifi`. All `rs-matter` and `rs-matter-embassy` patches have been merged upstream and `rs-matter-stack` has been folded into `rs-matter`, while `intercom-matter` `v1` (`205c6b1`) established a cleaner firmware-owned `embassy-net` stack, `edf_matter::ipv6_compat` wrapping, `WifiConfig` configuration, and a host-testable `platform/` abstraction. Aligning `hvac-bridge` with these upstream dependencies and the `intercom-matter` `v1` architecture eliminates local crate forks, enables Wi-Fi-only operational boot when commissioned, and improves host testability.

## What Changes

- **Upstream Matter Dependencies & Tooling**:
  - **BREAKING**: Remove local path `[patch.crates-io]` overrides for `rs-matter` and `rs-matter-stack`, and remove `rs-matter-stack` completely (now part of `rs-matter`).
  - Patch `crates.io` `rs-matter` to upstream `https://github.com/project-chip/rs-matter` (required because `rs-matter-embassy` and `edf-matter` depend on `rs-matter` `0.4` by version) and point `rs-matter-embassy` to upstream `https://github.com/sysgrok/rs-matter-embassy` (pinned to `0bf4ca5`, the latest commit before the `embassy-net`/`esp-hal` git `main` migration in `#99`).
  - Remove obsolete `rs-matter-embassy` features (`dhcpv4-hostname`, `mld-v1-compat`, `nd-learn-from-frames`).
  - Add `--baud 921600` to the ESP32-C6 runner in `.cargo/config.toml`.
- **Firmware-Owned Network Stack & IPv6 Compatibility**:
  - Replace `rs-matter-embassy::enet::wait_global_stack()` / `global_stack()` and `EmbassyWifi` with a firmware-owned `embassy-net` stack (`create_enet_stack`, `EnetStack::new`, `EnetNetif`, `PreexistingWireless`, `dhcp_config_with_hostname`).
  - Wrap `esp_radio::wifi::Interface::station()` with `edf_matter::ipv6_compat::wrap_ipv6_compat`.
- **Platform Abstraction & Wireless Boot-Mode Policy**:
  - Introduce `WirelessBootMode` (`OperationalWifiOnly`, `BleWifiCoex`) and `select_wireless_boot_mode(is_commissioned)` in `hvac-core` so commissioned devices boot directly into Wi-Fi-only operational mode (`run_wifi_oper`) and uncommissioned devices boot into BLE + Wi-Fi coex (`run_wifi`).
  - Introduce `MatterWirelessDriver` port in `hvac-adapter-matter` and `platform/` (`c6/board.rs`, `c6/wireless.rs`, `mock.rs`, `mod.rs`) in `hvac-firmware`, while preserving HVAC's multi-cluster Endpoint 1 (`RoomAirConditioner` `0x0072`) composition.

## Capabilities

### New Capabilities
- `matter-wireless-platform`: Firmware-owned `embassy-net` network stack, `edf_matter::ipv6_compat` driver wrapping, `platform/` target/mock abstraction, and commissioned-state wireless boot-mode selection.
- `upstream-matter-dependencies`: Direct upstream `rs-matter` and `rs-matter-embassy` dependency graph without local patches or `rs-matter-stack`, plus updated `espflash` baud rate configuration.

### Modified Capabilities
<!-- None: no existing specs exist in openspec/specs/. -->

## Impact

- Workspace manifests: `Cargo.toml`, `.cargo/config.toml`, `crates/hvac-adapter-matter/Cargo.toml`, `crates/hvac-firmware/Cargo.toml`.
- Domain & Matter adapter: `crates/hvac-core/src/domain/ecosystem.rs`, `crates/hvac-adapter-matter/src/{lib.rs,commissioning.rs,controller.rs}`.
- Firmware composition root: `crates/hvac-firmware/src/{lib.rs,main.rs,hardware_info.rs}` and new `crates/hvac-firmware/src/platform/` module tree.
