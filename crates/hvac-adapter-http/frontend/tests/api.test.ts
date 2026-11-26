import { afterEach, describe, expect, test } from 'bun:test';
import { fetchStatus, MOCK_STATUS } from '../src/api';

const EXPECTED_BUCKETS = ['system', 'network', 'firmware', 'ecosystems', 'device'];
const EXPECTED_HVAC_KEYS = [
  'connected',
  'power',
  'mode',
  'target_temp_c',
  'room_temp_c',
  'fan_speed',
  'vane_vertical',
  'vane_horizontal',
  'wide_vane_adjustment',
  'operating',
  'compressor_freq_hz',
];
const LEGACY_ROOT_KEYS = [
  'device_type',
  'state',
  'hvac',
  'uptime_sec',
  'wifi_ssid',
  'wifi_rssi_dbm',
  'ip',
  'mac',
  'active_slot',
  'slot_valid',
  'memory',
  'available_ecosystems',
  'active_ecosystem',
  'version',
  'git_commit',
  'build_date',
];

const originalFetch = globalThis.fetch;

afterEach(() => {
  globalThis.fetch = originalFetch;
});

describe('API status 5-bucket contract', () => {
  test('MOCK_STATUS conforms to the five-bucket hvac_bridge schema with zero legacy keys', () => {
    const mockRecord = MOCK_STATUS as unknown as Record<string, unknown>;
    expect(Object.keys(mockRecord).sort()).toEqual([...EXPECTED_BUCKETS].sort());
    for (const legacyKey of LEGACY_ROOT_KEYS) {
      expect(Object.hasOwn(mockRecord, legacyKey)).toBe(false);
    }

    expect(MOCK_STATUS.system.status).toBe('Operational');
    expect(MOCK_STATUS.system.memory.internal.total_bytes).toBeGreaterThan(0);
    expect(MOCK_STATUS.system.memory.psram).toBeNull();
    expect(MOCK_STATUS.system.cpu.core_0?.load_pct).toBeNumber();

    expect(MOCK_STATUS.device.type).toBe('hvac_bridge');
    expect(Object.keys(MOCK_STATUS.device.state).sort()).toEqual([...EXPECTED_HVAC_KEYS].sort());
    expect(MOCK_STATUS.device.state.wide_vane_adjustment).toBeBoolean();
  });

  test('fetchStatus parses five-bucket /api/status JSON payload', async () => {
    const samplePayload = {
      system: {
        status: 'Operational',
        uptime_sec: 42,
        memory: { internal: { free_bytes: 120000, total_bytes: 320000 }, psram: null },
        cpu: { core_0: { load_pct: 8 } },
      },
      network: {
        ssid: 'LabWiFi',
        rssi_dbm: -50,
        ip: '192.168.1.200',
        mac: '98:A3:16:A6:78:44',
      },
      firmware: {
        version: '0.2.0',
        git_commit: 'abc1234',
        build_date: '2026-11-26',
        active_slot: 'ota_0',
        slot_valid: true,
      },
      ecosystems: {
        available: ['matter'],
        active: null,
      },
      device: {
        type: 'hvac_bridge',
        state: {
          connected: true,
          power: true,
          mode: 'heat',
          target_temp_c: '23.0',
          room_temp_c: '21.5',
          fan_speed: '2',
          vane_vertical: 'pos3',
          vane_horizontal: 'center',
          wide_vane_adjustment: true,
          operating: true,
          compressor_freq_hz: 52,
        },
      },
    };

    globalThis.fetch = (async () =>
      new Response(JSON.stringify(samplePayload), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      })) as unknown as typeof fetch;

    const status = await fetchStatus();
    expect(status.system.status).toBe('Operational');
    expect(status.network.mac).toBe('98:A3:16:A6:78:44');
    expect(status.firmware.active_slot).toBe('ota_0');
    expect(status.ecosystems.available).toEqual(['matter']);
    expect(status.device.type).toBe('hvac_bridge');
    expect(Object.keys(status.device.state).sort()).toEqual([...EXPECTED_HVAC_KEYS].sort());
  });
});
