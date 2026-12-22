//! ESP32-C6 wireless transport, firmware-owned Embassy network stack, and TRNG driver.

use core::cell::UnsafeCell;

use hvac_adapter_matter::{
    commissioning::select_wireless_boot_mode, commissioning::WirelessBootMode, MatterStackStorage,
    MatterWirelessDriver,
};
use portable_atomic::{AtomicBool, Ordering};
use rs_matter::dm::{AsyncHandler, Node};
use rs_matter::persist::KvBlobStore;
use rs_matter_embassy::enet::net::iface::Iface;
use rs_matter_embassy::enet::net::StaticPool;
use rs_matter_embassy::enet::{
    create_enet_stack, EnetLegacyDriver, EnetNetif, EnetPool, EnetRunner, EnetStack,
    EnetStackStorage,
};
use static_cell::{ConstStaticCell, StaticCell};

struct SingleCoreIfaceCell(UnsafeCell<Option<Iface<'static>>>);

// SAFETY: ESP32-C6 firmware runs on a single core and a single Embassy executor;
// `ENET_IFACE_READY` Release/Acquire ordering publishes the single initialization write.
unsafe impl Sync for SingleCoreIfaceCell {}

static ENET_IFACE: SingleCoreIfaceCell = SingleCoreIfaceCell(UnsafeCell::new(None));
static ENET_IFACE_READY: AtomicBool = AtomicBool::new(false);

/// Return the firmware-owned Embassy network interface once initialized.
pub fn enet_iface() -> Option<Iface<'static>> {
    if !ENET_IFACE_READY.load(Ordering::Acquire) {
        return None;
    }
    // SAFETY: `ENET_IFACE` is written once before `ENET_IFACE_READY` is set to true.
    unsafe { *ENET_IFACE.0.get() }
}

pub type EspWifiDriver = edf_matter::ipv6_compat::Ipv6CompatDriver<esp_radio::wifi::Interface>;

/// Packet buffer pool capacity on ESP32-C6 (16 x 1514B frames = ~24 KiB).
pub const C6_PACKET_POOL_COUNT: usize = 16;

pub struct BoardWireless {
    wifi_controller: esp_radio::wifi::WifiController<'static>,
    bt: esp_hal::peripherals::BT<'static>,
    enet_iface: Iface<'static>,
    btp_gatt: &'static mut rs_matter_embassy::ble::BtpGattContext,
}

/// Initialize the `esp-radio` Wi-Fi controller and `xarxa`-backed `embassy-net` stack once for ESP32-C6.
pub fn init_esp_network(
    wifi: esp_hal::peripherals::WIFI<'static>,
    bt: esp_hal::peripherals::BT<'static>,
    hostname: &str,
    seed: u64,
) -> (BoardWireless, Iface<'static>, EnetRunner<'static>) {
    static NET_POOL: ConstStaticCell<StaticPool<1514, C6_PACKET_POOL_COUNT>> =
        ConstStaticCell::new(StaticPool::new());
    static ENET_POOL: StaticCell<EnetPool<StaticPool<1514, C6_PACKET_POOL_COUNT>>> =
        StaticCell::new();
    static ENET_STORAGE: StaticCell<EnetStackStorage> = StaticCell::new();
    static LEGACY_DRIVER: StaticCell<EnetLegacyDriver<EspWifiDriver>> = StaticCell::new();
    static BTP_GATT: StaticCell<rs_matter_embassy::ble::BtpGattContext> = StaticCell::new();

    let enet_pool = ENET_POOL.init(EnetPool::new(NET_POOL.take()));
    let enet_storage = ENET_STORAGE.init(EnetStackStorage::new());
    let legacy_driver = LEGACY_DRIVER.init(EnetLegacyDriver::new(
        edf_matter::ipv6_compat::wrap_ipv6_compat(esp_radio::wifi::Interface::station()),
    ));
    let btp_gatt = BTP_GATT.init(rs_matter_embassy::ble::BtpGattContext::new());

    let mut controller = esp_radio::wifi::WifiController::new(
        wifi,
        esp_radio::wifi::ControllerConfig::default()
            .with_tx_queue_size(crate::config::WIFI_TX_QUEUE_SIZE)
            .with_sta_disconnected_pm(false),
    )
    .expect("Failed to create Wi-Fi controller");
    controller
        .set_power_saving(esp_radio::wifi::PowerSaveMode::None)
        .expect("Failed to disable Wi-Fi power saving");
    controller
        .set_max_tx_power(80)
        .expect("Failed to set Wi-Fi transmit power");

    let (iface, runner) = create_enet_stack(legacy_driver, enet_pool, enet_storage, seed)
        .expect("Failed to create embassy-net stack");
    if let Some(valid_hostname) = crate::platform::sanitize_dhcp_hostname(hostname) {
        let _ = iface.stack().set_hostname(valid_hostname);
    }

    // SAFETY: called once during single-threaded startup before concurrent tasks poll.
    unsafe {
        *ENET_IFACE.0.get() = Some(iface);
    }
    ENET_IFACE_READY.store(true, Ordering::Release);

    let wireless = BoardWireless {
        wifi_controller: controller,
        bt,
        enet_iface: iface,
        btp_gatt,
    };

    (wireless, iface, runner)
}

impl MatterWirelessDriver for BoardWireless {
    type Rng = esp_hal::rng::Trng;

    async fn init_entropy(&mut self) -> Self::Rng {
        esp_hal::rng::Trng::try_new().expect("TrngSource must be initialized in main")
    }

    async fn run_stack<'a, const BUMP_SIZE: usize, C, H, S, const KB: usize, M>(
        self,
        stack: &'a MatterStackStorage<BUMP_SIZE>,
        weak_rand: C::WeakRand<'a>,
        is_commissioned: bool,
        crypto: &'a C,
        handler: (Node<'a>, H),
        kv: rs_matter::dm::persist::SharedKvBlobStore<'a, S, KB>,
        monitor: M,
    ) where
        C: rs_matter::crypto::Crypto,
        H: AsyncHandler,
        S: KvBlobStore,
        M: rs_matter_embassy::stack::UserTask,
    {
        let net_stack = edf_matter::TimedNetStack::new(EnetStack::new(self.enet_iface));
        let netif = EnetNetif::new(
            self.enet_iface,
            rs_matter_embassy::matter::dm::clusters::gen_diag::InterfaceTypeEnum::WiFi,
        );
        let net_ctl = rs_matter_embassy::wifi::esp::EspWifiController::new(self.wifi_controller)
            .with_wifi_config(
                rs_matter_embassy::wireless::esp::WifiConfig::new()
                    .with_scan_method(rs_matter_embassy::wireless::esp::ScanMethod::AllChannels)
                    .with_failure_retry_cnt(3),
            );
        let net_ctl = edf_matter::TimedNetCtl::new(net_ctl);
        let mdns = rs_matter_embassy::matter::transport::network::mdns::builtin::BuiltinMdns::new();
        let gatt = rs_matter_embassy::wireless::esp::EspGattPeripheral::new(
            self.bt,
            Some(weak_rand),
            self.btp_gatt,
        );
        let wireless = rs_matter_embassy::stack::wireless::PreexistingWireless::new(
            net_stack, netif, net_ctl, mdns, gatt,
        );

        match select_wireless_boot_mode(is_commissioned) {
            WirelessBootMode::OperationalWifiOnly => {
                log::info!("Commissioned fabric present -> starting Wi-Fi-only operational stack");
                stack
                    .run_wifi_oper(wireless, crypto, handler, kv, monitor)
                    .await
                    .expect("Matter operational Wi-Fi stack fatal error");
            }
            WirelessBootMode::BleWifiCoex => {
                log::info!("Uncommissioned -> starting concurrent BLE + Wi-Fi commissioning");
                stack
                    .run_wifi(wireless, crypto, handler, kv, monitor)
                    .await
                    .expect("Matter coex stack fatal error");
            }
        }
    }
}
