//! Hardware platform selection and lifecycle abstraction.

#[cfg(target_os = "none")]
pub mod c6;
#[cfg(not(target_os = "none"))]
pub mod mock;

/// Peripheral ownership transferred from platform startup to the application.
pub struct PlatformDrivers<P> {
    pub peripherals: P,
}

/// Initializes a hardware target and provides target-level reset control.
pub trait PlatformDriver: Sized {
    type Drivers;

    fn init() -> (Self, Self::Drivers);

    fn software_reset() -> !;
}

#[cfg(target_os = "none")]
pub type ActivePlatform = c6::C6Platform;
#[cfg(not(target_os = "none"))]
pub type ActivePlatform = mock::MockPlatform;

#[cfg(target_os = "none")]
pub use c6::board::{
    active_slot, free_heap_bytes, ip_address, is_slot_valid, mac_address, wifi_rssi, wifi_ssid,
    wire_board, BoardHardware,
};
#[cfg(target_os = "none")]
pub use c6::wireless::{enet_iface, init_esp_network, BoardWireless, EspWifiDriver};

#[cfg(not(target_os = "none"))]
pub use mock::{
    active_slot, free_heap_bytes, ip_address, is_slot_valid, mac_address, wifi_rssi, wifi_ssid,
};

pub use edf_matter::sanitize_dhcp_hostname;
