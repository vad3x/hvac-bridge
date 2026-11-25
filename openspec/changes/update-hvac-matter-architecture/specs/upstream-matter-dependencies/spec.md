# Spec Delta

## Purpose

Defines the upstream `rs-matter` and `rs-matter-embassy` dependency graph, removal of local patches and `rs-matter-stack`, and high-baud ESP32-C6 flashing configuration.

## ADDED Requirements

### Requirement: Upstream Matter dependencies without local patches
The workspace SHALL consume `rs-matter` and `rs-matter-embassy` from their upstream GitHub repositories (via `[patch.crates-io]` pointing `rs-matter` to `https://github.com/project-chip/rs-matter` and direct git dependency for `rs-matter-embassy`) without any local path overrides and without any dependency on `rs-matter-stack`.

#### Scenario: Workspace resolves upstream Matter crates cleanly
- **WHEN** Cargo resolves dependencies for both host tests and the `riscv32imac-unknown-none-elf` firmware target
- **THEN** no local path `[patch.crates-io]` overrides exist, `rs-matter` resolves to upstream `project-chip/rs-matter`, and `rs-matter-stack` is absent from all manifests and lockfile

#### Scenario: Obsolete rs-matter-embassy compatibility features removed
- **WHEN** `hvac-adapter-matter` and `hvac-firmware` declare features on `rs-matter-embassy`
- **THEN** removed features (`dhcpv4-hostname`, `mld-v1-compat`, `nd-learn-from-frames`) are not requested

### Requirement: High-baud ESP32-C6 target runner
The workspace Cargo configuration SHALL flash the ESP32-C6 target at 921600 baud.

#### Scenario: Target runner uses 921600 baud
- **WHEN** `cargo run` or the target runner invokes `espflash flash` for `riscv32imac-unknown-none-elf`
- **THEN** `--baud 921600` is passed to `espflash flash`
