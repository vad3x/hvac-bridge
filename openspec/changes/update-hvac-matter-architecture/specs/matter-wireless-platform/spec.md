# Spec Delta

## Purpose

Defines the firmware-owned network stack, IPv6 Wi-Fi compatibility wrapping, target/host platform abstraction, and commissioned-state wireless boot-mode selection for `hvac-bridge`.

## ADDED Requirements

### Requirement: Firmware-owned network stack and DHCP hostname
The firmware SHALL initialize and own the IP network stack, configure DHCPv4 with a hostname derived from the device MAC address when non-empty and within 32 bytes, and provide the same stack handle to both the Matter protocol stack and the embedded HTTP server.

#### Scenario: Non-empty DHCP hostname configured
- **WHEN** the network stack is initialized with a valid non-empty hostname within 32 bytes
- **THEN** DHCPv4 configuration includes that hostname

#### Scenario: Empty DHCP hostname ignored
- **WHEN** the network stack is initialized with an empty hostname
- **THEN** DHCPv4 configuration leaves the hostname unset

#### Scenario: HTTP server starts without global stack polling
- **WHEN** the firmware launches concurrent tasks
- **THEN** the HTTP server receives the firmware-owned network stack directly without waiting on a global stack singleton

### Requirement: IPv6 Wi-Fi multicast and neighbor compatibility
The firmware SHALL wrap the Wi-Fi station network interface driver with MLDv2-to-MLDv1 report conversion on TX and passive neighbor learning on RX before passing it to the IP stack.

#### Scenario: Station interface wrapped at network initialization
- **WHEN** the ESP32-C6 network stack is created
- **THEN** outgoing MLDv2 single-record reports are rewritten to MLDv1 and incoming unicast IPv6 peers are learned passively

### Requirement: Commissioned-state wireless boot-mode selection
The system SHALL select the wireless boot mode deterministically from persisted commissioning state: Wi-Fi-only operational mode when at least one active controller fabric is present, and concurrent BLE + Wi-Fi commissioning mode when uncommissioned.

#### Scenario: Commissioned device boots in Wi-Fi-only mode
- **WHEN** the device has an active controller fabric at startup
- **THEN** wireless boot-mode selection chooses Wi-Fi-only operational mode

#### Scenario: Uncommissioned device boots in BLE + Wi-Fi coex mode
- **WHEN** the device has no active controller fabric at startup
- **THEN** wireless boot-mode selection chooses concurrent BLE + Wi-Fi commissioning mode

### Requirement: Host-testable platform abstraction and multi-cluster endpoint preservation
The firmware SHALL separate ESP32-C6 peripheral initialization and telemetry queries from host-testable policy and mock stubs, while preserving Endpoint 1 (`RoomAirConditioner` `0x0072`, rev 2) hosting `OnOff`, `Thermostat`, and `FanControl` clusters.

#### Scenario: Host unit tests run without ESP hardware crates
- **WHEN** firmware library unit tests run on a host target
- **THEN** the mock platform and wireless boot-mode policy compile and pass without `esp-hal` or `esp-radio`

#### Scenario: Endpoint 1 composes all three HVAC clusters
- **WHEN** `OnOff`, `Thermostat`, and `FanControl` are registered on Endpoint 1
- **THEN** the Matter node descriptor exposes a single Endpoint 1 of device type `0x0072` (rev 2) containing `Descriptor`, `Identify`, `OnOff`, `Thermostat`, and `FanControl`
