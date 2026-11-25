//! Concrete system reset driver and Matter persistence management.
//!
//! Handles SPI flash Matter KVS and Wi-Fi KVS sector erasure and software system reboot.

use edf_diag::{FailureStore, FailureStoreError};
use hvac_core::ports::{ResetScope, SystemResetDriver};
use log::info;
#[cfg(target_arch = "riscv32")]
use log::warn;

#[cfg(target_arch = "riscv32")]
#[cfg(not(feature = "dummy-persist"))]
use esp_hal::rom::spiflash;
#[cfg(target_arch = "riscv32")]
#[cfg(not(feature = "dummy-persist"))]
use hvac_adapter_gpio::flash::EspFlash;
#[cfg(target_arch = "riscv32")]
#[cfg(not(feature = "dummy-persist"))]
use rs_matter::persist::KvBlobStore;
#[cfg(target_arch = "riscv32")]
#[cfg(not(feature = "dummy-persist"))]
use rs_matter_embassy::persist::SeqMapKvBlobStore;

/// KV key in `wifi_kvs` storing the persisted last failure diagnostic summary.
#[cfg(target_arch = "riscv32")]
#[cfg(not(feature = "dummy-persist"))]
const LAST_FAILURE_KEY: u16 = 259;

/// Outbound [`FailureStore`] backed by the `wifi_kvs` flash partition.
#[derive(Clone, Copy, Debug, Default)]
pub struct HvacFailureStore;

impl FailureStore for HvacFailureStore {
    fn persist(&self, summary: &str) -> Result<(), FailureStoreError> {
        #[cfg(target_arch = "riscv32")]
        #[cfg(not(feature = "dummy-persist"))]
        {
            let flash = EspFlash::new(crate::config::WIFI_KVS_RANGE);
            let mut store = SeqMapKvBlobStore::new(flash, crate::config::WIFI_KVS_RANGE);
            let mut scratch = [0u8; 1024];
            let bytes = summary.as_bytes();
            let max_len = bytes.len().min(512);
            let mut end = max_len;
            while end > 0 && !summary.is_char_boundary(end) {
                end -= 1;
            }
            store
                .store(LAST_FAILURE_KEY, &bytes[..end], &mut scratch)
                .map_err(|_| FailureStoreError)?;
        }
        #[cfg(any(not(target_arch = "riscv32"), feature = "dummy-persist"))]
        {
            let _ = summary;
        }
        Ok(())
    }

    fn read<'a>(&self, buf: &'a mut [u8]) -> Option<&'a str> {
        #[cfg(target_arch = "riscv32")]
        #[cfg(not(feature = "dummy-persist"))]
        {
            let flash = EspFlash::new(crate::config::WIFI_KVS_RANGE);
            let mut store = SeqMapKvBlobStore::new(flash, crate::config::WIFI_KVS_RANGE);
            match store.load(LAST_FAILURE_KEY, buf) {
                Ok(Some(slice)) => core::str::from_utf8(slice).ok(),
                _ => None,
            }
        }
        #[cfg(any(not(target_arch = "riscv32"), feature = "dummy-persist"))]
        {
            let _ = buf;
            None
        }
    }

    fn clear(&self) -> Result<(), FailureStoreError> {
        #[cfg(target_arch = "riscv32")]
        #[cfg(not(feature = "dummy-persist"))]
        {
            let flash = EspFlash::new(crate::config::WIFI_KVS_RANGE);
            let mut store = SeqMapKvBlobStore::new(flash, crate::config::WIFI_KVS_RANGE);
            let mut scratch = [0u8; 1024];
            store
                .remove(LAST_FAILURE_KEY, &mut scratch)
                .map_err(|_| FailureStoreError)?;
        }
        Ok(())
    }
}

/// Copy the persisted last-failure summary into `out`, returning bytes written (`0` if none).
pub fn read_last_failure_bytes(out: &mut [u8]) -> usize {
    edf_diag::read_last_failure_bytes(&HvacFailureStore, out)
}

/// Clear any persisted last-failure summary from flash.
pub fn clear_persisted_last_failure() {
    let _ = HvacFailureStore.clear();
}

/// Outbound reset driver implementing persistent credential erasure and hardware reboot.
#[derive(Clone, Copy, Debug)]
pub struct FirmwareResetDriver;

impl SystemResetDriver for FirmwareResetDriver {
    fn erase_credentials(&self, scope: ResetScope) {
        #[cfg(target_arch = "riscv32")]
        {
            #[cfg(not(feature = "dummy-persist"))]
            match scope {
                ResetScope::Ecosystem => {
                    erase_flash_range(
                        &crate::config::MATTER_KVS_RANGE,
                        "Matter KVS (ecosystem only)",
                    );
                }
                ResetScope::Factory => {
                    erase_flash_range(&crate::config::MATTER_KVS_RANGE, "Matter KVS");
                    erase_flash_range(&crate::config::WIFI_KVS_RANGE, "Wi-Fi KVS");
                }
            }
            #[cfg(feature = "dummy-persist")]
            info!("Reset {:?} skipped (dummy-persist)", scope);
        }
        #[cfg(not(target_arch = "riscv32"))]
        info!("Reset {:?} simulated on host", scope);
    }

    fn reboot(&self) -> ! {
        #[cfg(target_arch = "riscv32")]
        {
            esp_hal::system::software_reset();
        }
        #[cfg(not(target_arch = "riscv32"))]
        {
            panic!("Host reboot requested");
        }
    }
}

/// Helper function to erase all 4 KiB sectors in a given flash range.
#[cfg(target_arch = "riscv32")]
#[cfg(not(feature = "dummy-persist"))]
pub fn erase_flash_range(range: &core::ops::Range<u32>, label: &str) {
    const SECTOR_SIZE: u32 = 4096;

    info!(
        "Erasing {}: 0x{:x}..0x{:x} ({} sectors)",
        label,
        range.start,
        range.end,
        (range.end - range.start) / SECTOR_SIZE
    );

    let ret = unsafe { spiflash::esp_rom_spiflash_unlock() };
    if ret != spiflash::ESP_ROM_SPIFLASH_RESULT_OK {
        warn!("Flash unlock failed for {}: {}", label, ret);
        return;
    }

    let mut addr = range.start;
    while addr < range.end {
        let sector = addr / SECTOR_SIZE;
        let ret = unsafe { spiflash::esp_rom_spiflash_erase_sector(sector) };
        if ret != spiflash::ESP_ROM_SPIFLASH_RESULT_OK {
            warn!(
                "Flash erase sector {} for {} failed: {}",
                sector, label, ret
            );
        }
        addr += SECTOR_SIZE;
    }

    info!("{} erased successfully", label);
}
