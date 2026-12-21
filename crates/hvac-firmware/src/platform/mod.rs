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

/// Validate a DHCPv4 Option 12 hostname for `embassy_net::Stack::set_hostname` (non-empty, <= 63 bytes).
pub fn sanitize_dhcp_hostname(hostname: &str) -> Option<&str> {
    (!hostname.is_empty() && hostname.len() <= 63).then_some(hostname)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_dhcp_hostname_accepts_non_empty_hostname() {
        assert_eq!(
            sanitize_dhcp_hostname("hvac-bridge-7844"),
            Some("hvac-bridge-7844")
        );
    }

    #[test]
    fn sanitize_dhcp_hostname_rejects_empty_or_overlong_hostname() {
        assert_eq!(sanitize_dhcp_hostname(""), None);
        assert_eq!(sanitize_dhcp_hostname(&"a".repeat(64)), None);
    }
}
