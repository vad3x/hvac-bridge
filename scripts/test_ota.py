import json
import unittest
from unittest.mock import MagicMock, patch

import ota


FIVE_BUCKET_STATUS = {
    "system": {
        "status": "Operational",
        "uptime_sec": 1234,
        "memory": {"internal": {"free_bytes": 180000, "total_bytes": 320000}, "psram": None},
        "cpu": {"core_0": {"load_pct": 12}},
    },
    "network": {
        "ssid": "HomeNet",
        "rssi_dbm": -55,
        "ip": "192.168.1.150",
        "mac": "98:A3:16:A6:78:44",
    },
    "firmware": {
        "version": "0.2.0",
        "git_commit": "abc1234",
        "build_date": "2026-11-26",
        "active_slot": "ota_1",
        "slot_valid": True,
    },
    "ecosystems": {"available": ["matter"], "active": None},
    "device": {
        "type": "hvac_bridge",
        "state": {"connected": True, "power": True},
    },
}


class OtaStatusSchemaTests(unittest.TestCase):
    def test_is_hvac_status_payload_accepts_five_bucket_hvac_bridge(self) -> None:
        self.assertTrue(ota.is_hvac_status_payload(FIVE_BUCKET_STATUS))

    def test_is_hvac_status_payload_rejects_legacy_flat_or_wrong_device_type(self) -> None:
        legacy_flat = {
            "device_type": "hvac_bridge",
            "mac": "98:A3:16:A6:78:44",
            "version": "0.1.0",
            "active_slot": "ota_0",
            "hvac": {"connected": True},
        }
        other_device = {
            **FIVE_BUCKET_STATUS,
            "device": {"type": "intercom_bridge", "state": {}},
        }
        self.assertFalse(ota.is_hvac_status_payload(legacy_flat))
        self.assertFalse(ota.is_hvac_status_payload(other_device))
        self.assertFalse(ota.is_hvac_status_payload(None))

    def test_extract_device_telemetry_reads_firmware_and_network_buckets(self) -> None:
        self.assertEqual(
            ota.extract_device_telemetry(FIVE_BUCKET_STATUS),
            ("0.2.0", "ota_1", "98:A3:16:A6:78:44"),
        )
        self.assertEqual(
            ota.extract_device_telemetry(None),
            ("unknown", "unknown", "unknown"),
        )
        self.assertEqual(
            ota.extract_device_telemetry({"firmware": {}, "network": {}}),
            ("unknown", "unknown", "unknown"),
        )

    def test_extract_device_telemetry_rejects_non_string_fields_and_avoids_downstream_crash(
        self,
    ) -> None:
        payload = {
            "device": {"type": "hvac_bridge"},
            "firmware": {"version": 123, "active_slot": True},
            "network": {"mac": 999},
        }
        sw_ver, slot, mac = ota.extract_device_telemetry(payload)
        self.assertEqual((sw_ver, slot, mac), ("unknown", "unknown", "unknown"))

        dev = ota.DiscoveredDevice(
            name="CN105 HVAC Bridge",
            hostname="hvac-bridge.local",
            ip="192.168.1.150",
            port=8080,
            sw_ver=sw_ver,
            slot=slot,
            mac=mac,
        )
        self.assertEqual(ota.normalize_mac(dev.mac), "unknown")
        self.assertEqual(ota.match_target("98a316a67844", [dev]), [])

    @patch("ota.http.client.HTTPConnection")
    def test_probe_hvac_status_returns_five_bucket_payload(self, mock_conn_cls: MagicMock) -> None:
        mock_conn = mock_conn_cls.return_value
        mock_res = MagicMock()
        mock_res.status = 200
        mock_res.read.return_value = json.dumps(FIVE_BUCKET_STATUS).encode()
        mock_conn.getresponse.return_value = mock_res

        result = ota.probe_hvac_status("192.168.1.150")
        self.assertEqual(result, FIVE_BUCKET_STATUS)


if __name__ == "__main__":
    unittest.main()
