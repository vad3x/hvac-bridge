//! Concrete hardware information provider for ESP32-C6.
//!
//! Queries runtime heap, bootloader active/valid slot, efuse MAC, timers,
//! and Wi-Fi RSSI via the active platform implementation.

use hvac_core::domain::diagnostics::WifiSsid;
use hvac_core::ports::diagnostics::HardwareInfoDriver;

use crate::platform;

/// Concrete hardware information provider querying runtime heap, bootloader, efuse, and timers.
pub struct FirmwareHardwareInfo;

impl HardwareInfoDriver for FirmwareHardwareInfo {
    fn device_type(&self) -> &'static str {
        crate::config::DEVICE_TYPE
    }

    fn uptime_secs(&self) -> u64 {
        embassy_time::Instant::now().as_secs()
    }

    fn free_heap_bytes(&self) -> usize {
        platform::free_heap_bytes()
    }

    fn total_heap_bytes(&self) -> usize {
        crate::config::HEAP_SIZE
    }

    fn wifi_ssid(&self) -> Option<WifiSsid> {
        platform::wifi_ssid()
    }

    fn wifi_rssi(&self) -> Option<i8> {
        platform::wifi_rssi()
    }

    fn ip_address(&self) -> Option<[u8; 4]> {
        platform::ip_address()
    }

    fn mac_address(&self) -> [u8; 6] {
        platform::mac_address()
    }

    fn active_slot(&self) -> &'static str {
        platform::active_slot()
    }

    fn is_slot_valid(&self) -> bool {
        platform::is_slot_valid()
    }

    fn firmware_version(&self) -> &'static str {
        crate::version::SW_VER_STR
    }

    fn git_commit(&self) -> &'static str {
        crate::version::GIT_HASH
    }

    fn build_date(&self) -> &'static str {
        crate::version::BUILD_DATE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_firmware_hardware_info_version_and_heap() {
        // Arrange
        let info = FirmwareHardwareInfo;

        // Act
        let version = info.firmware_version();
        let commit = info.git_commit();
        let date = info.build_date();
        let total_heap = info.total_heap_bytes();

        // Assert
        assert!(!version.is_empty());
        assert!(!commit.is_empty());
        assert!(!date.is_empty());
        assert_eq!(total_heap, crate::config::HEAP_SIZE);
    }
}
