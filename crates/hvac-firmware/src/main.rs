//! CN105 HVAC Matter Bridge - ESP32-C6 Firmware Composition Root
//!
//! HVAC control (Mitsubishi CN105) via Apple Home (HomeKit), Google Home, and Home Assistant
//! using the Matter protocol over WiFi with BLE commissioning, plus an embedded HTTP Web Dashboard & OTA server.
//!
//! Target Hardware: `cn105-matter-bridge-HEAD` Rev 1.0 (ESP32-C6-WROOM-1-N8, 8 MB Flash)
//! Protocol: Matter over WiFi (Endpoint 1 Room Air Conditioner) + Mitsubishi CN105 UART1
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![recursion_limit = "256"]
#![allow(unexpected_cfgs, async_fn_in_trait)]

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod firmware {
    extern crate alloc;

    use core::pin::pin;

    use embassy_executor::Spawner;
    use esp_backtrace as _;
    use log::info;
    use static_cell::StaticCell;

    #[cfg(feature = "dummy-persist")]
    use rs_matter_embassy::matter::persist::DummyKvBlobStore;

    use hvac_core::app::App;
    use hvac_core::events::{HvacStateSender, HvacStateWatch, SystemStateSender, SystemStateWatch};
    use hvac_core::ports::{CommandChannel, HvacControllerHandle};
    use hvac_core::service::DiagnosticsService;

    use hvac_adapter_http::{HttpServer, HttpServerConfig};
    use hvac_adapter_matter::{
        derive_hvac_identity, ClusterReadinessBarrier, DeviceInfo, HvacFanControl,
        HvacFanControlConfig, HvacOnOff, HvacOnOffConfig, HvacThermostat, HvacThermostatConfig,
        MatterController, MatterControllerConfig, MatterHvacReporter,
    };

    use hvac_firmware::cpu_load;
    use hvac_firmware::hardware_info::FirmwareHardwareInfo;
    use hvac_firmware::platform::{self, ActivePlatform, PlatformDriver};
    use hvac_firmware::reset::{
        clear_persisted_last_failure, read_last_failure_bytes, FirmwareResetDriver,
        HvacFailureStore,
    };
    use hvac_firmware::{config, utils, version};
    use portable_atomic::{AtomicPtr, Ordering};

    static STATE_WATCH: SystemStateWatch = SystemStateWatch::new();
    static READINESS_PTR: AtomicPtr<ClusterReadinessBarrier> =
        AtomicPtr::new(core::ptr::null_mut());

    #[derive(Clone, Copy)]
    struct HvacDiagContext;

    impl edf_diag::DiagContext for HvacDiagContext {
        fn free_heap_bytes(&self) -> usize {
            platform::free_heap_bytes()
        }

        fn log_tail(&self, buf: &mut [u8]) -> usize {
            utils::uptime_logger::get_buffered_logs(buf)
        }

        fn is_updating(&self) -> bool {
            matches!(
                STATE_WATCH.try_get(),
                Some(hvac_core::events::SystemState::Updating)
            )
        }

        fn is_matter_healthy(&self) -> bool {
            let ptr = READINESS_PTR.load(Ordering::Acquire);
            if ptr.is_null() {
                return true;
            }
            // SAFETY: `READINESS_PTR` points to `'static` `READINESS` cell once initialized.
            unsafe { &*ptr }.is_transport_healthy()
        }
    }

    esp_bootloader_esp_idf::esp_app_desc!(
        version::SW_VER_STR,
        "hvac-bridge",
        esp_bootloader_esp_idf::BUILD_TIME,
        version::BUILD_DATE,
        esp_bootloader_esp_idf::ESP_IDF_COMPATIBLE_VERSION,
        esp_bootloader_esp_idf::MMU_PAGE_SIZE,
        0,
        u16::MAX,
        esp_bootloader_esp_idf::SECURE_VERSION
    );

    /// Called by `esp-backtrace` after printing the backtrace on panic.
    /// Persists failure context to flash and triggers a software reset.
    #[unsafe(no_mangle)]
    pub fn custom_halt() -> ! {
        edf_diag::persist_panic_and_reset(&HvacFailureStore, &HvacDiagContext);
    }

    #[esp_rtos::main]
    async fn main(spawner: Spawner) {
        if let Err(error) = utils::uptime_logger::init(log::LevelFilter::Info) {
            esp_println::println!("Failed to initialize uptime logger: {error:?}");
            custom_halt();
        }

        // Keep this first: a crash before it cannot be rolled back.
        edf_ota::bootloader::roll_back_failed_update(
            |message| esp_println::println!("{message}"),
            ActivePlatform::software_reset,
        );

        info!(
            "CN105 HVAC Bridge v{} (build: {}, date: {}, rev: {})",
            version::SW_VER_STR,
            if version::IS_DIRTY { "dirty" } else { "clean" },
            version::BUILD_DATE,
            version::SW_VER
        );

        let (_platform, drivers) = ActivePlatform::init();
        let is_wdt_reset = {
            use esp_hal::rtc_cntl::SocResetReason;
            matches!(
                esp_hal::system::reset_reason(),
                Some(
                    SocResetReason::CoreMwdt0
                        | SocResetReason::CoreMwdt1
                        | SocResetReason::CoreRtcWdt
                        | SocResetReason::Cpu0Mwdt0
                        | SocResetReason::Cpu0RtcWdt
                )
            )
        };
        let has_last_failure =
            edf_diag::record_boot_diagnostics(&HvacFailureStore, &HvacDiagContext, is_wdt_reset);

        info!("Hardware initialized");

        spawner
            .spawn(cpu_load::sample_core_load().expect("Failed to create Core 0 CPU load sampler"));

        // ====================================================================
        // Channels and synchronization primitives
        // ====================================================================

        let state_sender = SystemStateSender::new(&STATE_WATCH);
        let state_receiver = STATE_WATCH.receiver().unwrap();

        static HVAC_WATCH: HvacStateWatch = HvacStateWatch::new();
        let hvac_state_sender = HvacStateSender::new(&HVAC_WATCH);

        static COMMAND_CHANNEL: CommandChannel = CommandChannel::new();
        let hvac_handle = HvacControllerHandle::new(COMMAND_CHANNEL.sender());
        let command_receiver = COMMAND_CHANNEL.receiver();

        static READINESS: StaticCell<ClusterReadinessBarrier> = StaticCell::new();
        let readiness = READINESS.init(ClusterReadinessBarrier::new(state_sender));
        READINESS_PTR.store(readiness as *const _ as *mut _, Ordering::Release);

        // ====================================================================
        // Board hardware & Matter identity
        // ====================================================================

        let mac_bytes = platform::mac_address();
        static IDENTITY_CELL: StaticCell<hvac_adapter_matter::commissioning::DeviceIdentity> =
            StaticCell::new();
        let identity = &*IDENTITY_CELL
            .init(derive_hvac_identity(&mac_bytes).expect("valid HVAC identity prefixes"));
        let hostname = identity.hostname_str();
        info!("Generated DHCP hostname: {}", hostname);

        let mut hw = platform::wire_board(drivers.peripherals, hostname);

        // ====================================================================
        // Matter cluster handlers — Endpoint 1 (Room Air Conditioner 0x0072)
        // ====================================================================

        let on_off = HvacOnOff::new(HvacOnOffConfig {
            hvac: hvac_handle,
            readiness,
        });
        let thermostat = HvacThermostat::new(HvacThermostatConfig {
            hvac: hvac_handle,
            readiness,
        });
        let fan_control = HvacFanControl::new(HvacFanControlConfig {
            hvac: hvac_handle,
            readiness,
        });

        let matter = MatterController::new(
            MatterControllerConfig {
                wireless: hw.wireless,
                device_info: DeviceInfo {
                    hw_ver: config::HW_VER,
                    hw_ver_str: config::HW_VER_STR,
                    sw_ver: version::SW_VER,
                    sw_ver_str: version::SW_VER_STR,
                    serial_no: None,
                    hostname: None,
                    vendor_name: config::VENDOR_NAME,
                    product_name: config::PRODUCT_NAME,
                    device_name: config::DEVICE_NAME,
                },
                #[cfg(not(feature = "dummy-persist"))]
                store: hvac_adapter_matter::create_kv_blob_store(
                    config::MATTER_KVS_RANGE,
                    config::WIFI_KVS_RANGE,
                ),
                #[cfg(feature = "dummy-persist")]
                store: DummyKvBlobStore,
                comm_data: None,
            },
            state_sender,
            readiness,
            FirmwareResetDriver,
        )
        .register(&on_off)
        .register(&thermostat)
        .register(&fan_control);

        let matter_reporter = MatterHvacReporter::new(&on_off, &thermostat, &fan_control);
        let reporter = (matter_reporter, (hw.indicator, hvac_state_sender));

        let app = App::new(hw.cn105, reporter, hw.boot_button, FirmwareResetDriver);

        info!("CN105 HVAC Bridge Ready");

        let hardware_info = FirmwareHardwareInfo;
        let diagnostics_service = DiagnosticsService::with_ecosystem(
            &hardware_info,
            readiness,
            config::AVAILABLE_ECOSYSTEMS,
            &STATE_WATCH,
            &HVAC_WATCH,
        );

        // ====================================================================
        // Run App core services, Matter stack, LED indicator & HTTP server concurrently
        // ====================================================================

        let app_future = app.run(state_sender, &command_receiver);
        let matter_future = pin!(embassy_futures::join::join(
            hw.enet_runner.run(),
            matter.run(),
        ));
        let led_future = hw.indicator.run(state_receiver);
        let http_future = async {
            let http_config = HttpServerConfig {
                port: config::HTTP_PORT,
                tarpit_delay: config::HTTP_TARPIT_DELAY,
                start_read_timeout: config::HTTP_START_READ_TIMEOUT,
                persistent_start_read_timeout: config::HTTP_PERSISTENT_START_READ_TIMEOUT,
                read_request_timeout: config::HTTP_READ_REQUEST_TIMEOUT,
                write_timeout: config::HTTP_WRITE_TIMEOUT,
                socket_timeout: config::HTTP_SOCKET_TIMEOUT,
                reboot_delay: config::HTTP_REBOOT_DELAY,
                accept_retry_delay: config::HTTP_ACCEPT_RETRY_DELAY,
            };

            let mut http_server = HttpServer::new(
                hw.enet_iface,
                hvac_handle,
                &diagnostics_service,
                &mut hw.ota_driver,
                &FirmwareResetDriver,
                Some(state_sender),
                utils::uptime_logger::get_buffered_logs,
                http_config,
            )
            .with_memory_info_provider(FirmwareHardwareInfo::memory_info)
            .with_cpu_info_provider(cpu_load::cpu_info)
            .with_last_failure_handlers(read_last_failure_bytes, clear_persisted_last_failure);

            let confirm_slot_future = edf_ota::bootloader::confirm_slot_when_ready(
                || hw.enet_iface.is_link_up() && hw.enet_iface.is_config_v4_up(),
                embassy_time::Duration::from_secs(5),
            );
            embassy_futures::join::join(http_server.run(), confirm_slot_future).await;
        };

        let diag_future = edf_diag::run_diag_monitor(
            hw.timg0_wdt,
            hw.enet_iface,
            &HvacFailureStore,
            &HvacDiagContext,
            has_last_failure,
        );

        let offline_watchdog_future = edf_core::offline_watchdog::run_offline_watchdog(
            || readiness.is_paired(),
            || hw.enet_iface.is_link_up() && hw.enet_iface.is_config_v4_up(),
            &FirmwareResetDriver,
            edf_core::offline_watchdog::OfflineWatchdogConfig {
                timeout_secs: config::OFFLINE_RECOVERY_TIMEOUT_SECS,
                poll_interval_secs: config::OFFLINE_RECOVERY_POLL_SECS,
            },
        );

        info!("Matter Controller Running");

        embassy_futures::join::join5(
            app_future,
            matter_future,
            led_future,
            http_future,
            embassy_futures::join::join(diag_future, offline_watchdog_future),
        )
        .await;
    }
}
