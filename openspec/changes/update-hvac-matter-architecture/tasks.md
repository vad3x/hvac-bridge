# Tasks

## 1. Upstream Matter Dependencies & Runner Configuration

- [x] 1.1 Update `Cargo.toml` to remove local `[patch.crates-io]` overrides (`rs-matter` path, `rs-matter-stack`), patch `rs-matter` to `https://github.com/project-chip/rs-matter` in `[patch.crates-io]`, add `rs-matter-embassy` (`https://github.com/sysgrok/rs-matter-embassy`, `rev = "0bf4ca5"`), `esp-radio = "=1.0.0-beta.1"`, `heapless = "=0.9.3"`, and `rand_core = "0.9"`, and verify `mise exec -- cargo metadata --no-deps` succeeds.
- [x] 1.2 Update `.cargo/config.toml` to pass `--baud 921600` to `espflash flash` on the `riscv32imac-unknown-none-elf` runner, and verify `cat .cargo/config.toml` shows the updated runner.
- [x] 1.3 Update `crates/hvac-adapter-matter/Cargo.toml` and `crates/hvac-firmware/Cargo.toml` to use upstream `rs-matter-embassy` (`rev = "0bf4ca5"`, `features = ["esp", "trouble", "embassy-net", "enet-extra-sockets-4", "log", "rustcrypto", "kv-blob-store-8192", "max-im-buffers-4"]`) without `dhcpv4-hostname`, `mld-v1-compat`, or `nd-learn-from-frames`, add `edf-matter`, `heapless`, `rand_core`, `esp-radio` (`ble`, `coex`, `esp32c6`), and `embassy-net` (`dhcpv4`, `dhcpv4-hostname`), and verify `mise exec -- cargo metadata --format-version 1` resolves without `rs-matter-stack`.

## 2. Core Boot-Mode Policy (`hvac-core`)

- [x] 2.1 Add `WirelessBootMode` (`OperationalWifiOnly`, `BleWifiCoex`) and `select_wireless_boot_mode(is_commissioned: bool)` with host unit tests in `crates/hvac-core/src/domain/ecosystem.rs`, verifying tests pass with `mise exec -- cargo test -p hvac-core --target x86_64-apple-darwin`.

## 3. Matter Adapter (`hvac-adapter-matter`)

- [x] 3.1 Re-export `select_wireless_boot_mode` and `WirelessBootMode` in `crates/hvac-adapter-matter/src/commissioning.rs`, and verify `mise exec -- cargo test -p hvac-adapter-matter commissioning --target x86_64-apple-darwin` passes.
- [x] 3.2 Refactor `crates/hvac-adapter-matter/src/controller.rs` and `lib.rs` to introduce `MatterStackStorage` and `MatterWirelessDriver`, update to upstream `rs-matter` / `rs-matter-embassy` APIs (`MatterStack::init`, `DevCommData::Passcode`, `rs_matter::root_endpoint!(wifi)`, `identify::CLUSTER`, `BasicInfoConfig::max_subscription_max_interval_secs`, `RngAdaptor`, `stack::net::NetStack`) while preserving Endpoint 1 multi-cluster merging, and verify `mise exec -- cargo test -p hvac-adapter-matter --target x86_64-apple-darwin` passes.

## 4. Firmware Platform & Composition Root (`hvac-firmware`)

- [x] 4.1 Create `crates/hvac-firmware/src/platform/{mod.rs,mock.rs,c6/mod.rs,c6/board.rs,c6/wireless.rs}` implementing `PlatformDriver`, `ActivePlatform`, `dhcp_config_with_hostname` (with host unit tests), `init_esp_network` with `edf_matter::ipv6_compat::wrap_ipv6_compat` and `create_enet_stack`, `BoardWireless` (`MatterWirelessDriver` using `EnetStack::new`, `EnetNetif::new`, `EspWifiController::with_wifi_config(WifiConfig::new().with_scan_method(ScanMethod::AllChannels).with_failure_retry_cnt(3))`, `BuiltinMdns::new`, `EspGattPeripheral::new`, `PreexistingWireless::new`, and `select_wireless_boot_mode`), and board telemetry queries, and verify `mise exec -- cargo test -p hvac-firmware --lib --target x86_64-apple-darwin` passes.
- [x] 4.2 Update `crates/hvac-firmware/src/{lib.rs,hardware_info.rs,main.rs}` to export `platform`, delegate telemetry in `hardware_info.rs` to `crate::platform::*`, and wire `ActivePlatform::init()`, `platform::wire_board(...)`, `hw.enet_runner.run()`, `matter.run()`, and `hw.enet_stack` into `HttpServer::new(...)` without `wait_global_stack()`, and verify `mise exec -- cargo test -p hvac-firmware --lib --target x86_64-apple-darwin` passes.

## 5. Integration Verification

- [x] 5.1 Run all host tests (`mise exec -- cargo test -p hvac-core -p hvac-adapter-cn105 -p hvac-adapter-gpio -p hvac-adapter-matter -p hvac-adapter-http -p hvac-pairing-tool --target x86_64-apple-darwin` and `mise exec -- cargo test -p hvac-firmware --lib --target x86_64-apple-darwin`) and verify all tests pass.
- [x] 5.2 Build the ESP32-C6 release firmware (`mise exec -- cargo build -p hvac-firmware --release`) and verify formatting (`mise exec -- cargo fmt --check`).
