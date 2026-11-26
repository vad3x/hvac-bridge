//! Concrete hardware information provider for ESP32-C6.
//!
//! Queries runtime heap, bootloader active/valid slot, efuse MAC, timers,
//! and Wi-Fi RSSI via the active platform implementation.

use hvac_core::domain::diagnostics::WifiSsid;
use hvac_core::ports::diagnostics::HardwareInfoDriver;

use crate::platform;

/// Concrete hardware information provider querying runtime heap, bootloader, efuse, and timers.
pub struct FirmwareHardwareInfo;

impl FirmwareHardwareInfo {
    /// Return live allocator usage split by internal RAM and optional external PSRAM.
    pub fn memory_info() -> hvac_adapter_http::MemorySnapshot {
        target_memory::memory_info()
    }
}

#[cfg(target_os = "none")]
mod target_memory {
    pub fn memory_info() -> hvac_adapter_http::MemorySnapshot {
        let mut internal = hvac_adapter_http::MemoryRegion {
            free_bytes: 0,
            total_bytes: 0,
        };
        let mut psram = None;
        for region in esp_alloc::HEAP.stats().region_stats.into_iter().flatten() {
            let stats = hvac_adapter_http::MemoryRegion {
                free_bytes: region.free,
                total_bytes: region.size,
            };
            if region
                .capabilities
                .contains(esp_alloc::MemoryCapability::External)
            {
                psram = Some(stats);
            } else if region
                .capabilities
                .contains(esp_alloc::MemoryCapability::Internal)
            {
                internal.free_bytes += stats.free_bytes;
                internal.total_bytes += stats.total_bytes;
            }
        }
        hvac_adapter_http::MemorySnapshot { internal, psram }
    }
}

#[cfg(not(target_os = "none"))]
mod target_memory {
    pub fn memory_info() -> hvac_adapter_http::MemorySnapshot {
        hvac_adapter_http::MemorySnapshot {
            internal: hvac_adapter_http::MemoryRegion {
                free_bytes: 0,
                total_bytes: crate::config::HEAP_SIZE,
            },
            psram: None,
        }
    }
}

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

    #[test]
    fn test_firmware_hardware_info_memory_snapshot_reports_internal_total_and_no_psram() {
        let mem = FirmwareHardwareInfo::memory_info();
        assert_eq!(mem.internal.total_bytes, crate::config::HEAP_SIZE);
        assert!(mem.psram.is_none());
    }
}
