import type { fetchStatus } from './api';
import type { HvacTelemetry, SystemDiagnostics } from './types';

export type FetchedStatus = Awaited<ReturnType<typeof fetchStatus>>;

export interface ExpectedHvacStatusContract {
  system: {
    status: string;
    uptime_sec: number;
    memory: {
      internal: { free_bytes: number; total_bytes: number };
      psram: { free_bytes: number; total_bytes: number } | null;
    };
    cpu: Record<string, { load_pct: number } | null>;
  };
  network: {
    ssid: string | null;
    rssi_dbm: number | null;
    ip: string | null;
    mac: string;
  };
  firmware: {
    version: string;
    git_commit: string;
    build_date: string;
    active_slot: string;
    slot_valid: boolean;
  };
  ecosystems: {
    available: string[];
    active: {
      type: string;
      paired: boolean;
      properties: Record<string, boolean | number | string | undefined>;
    } | null;
  };
  device: {
    type: string;
    state: HvacTelemetry;
  };
}

export const assertFetchedStatusContract = (status: FetchedStatus): ExpectedHvacStatusContract =>
  status;

export const assertRequiredWideVane = (state: FetchedStatus['device']['state']): boolean =>
  state.wide_vane_adjustment;

export const VALID_HVAC_STATUS_SAMPLE: SystemDiagnostics = {
  system: {
    status: 'Operational',
    uptime_sec: 3642,
    memory: {
      internal: { free_bytes: 184320, total_bytes: 327680 },
      psram: null,
    },
    cpu: {
      core_0: { load_pct: 12 },
    },
  },
  network: {
    ssid: 'Home_IoT_5G',
    rssi_dbm: -58,
    ip: '192.168.1.150',
    mac: '98:A3:16:A6:78:44',
  },
  firmware: {
    version: '0.1.0',
    git_commit: 'a1b2c3d',
    build_date: '2026-11-26',
    active_slot: 'ota_1',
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
      mode: 'cool',
      target_temp_c: '22.0',
      room_temp_c: '23.5',
      fan_speed: 'auto',
      vane_vertical: 'auto',
      vane_horizontal: 'center',
      wide_vane_adjustment: false,
      operating: true,
      compressor_freq_hz: 45,
    },
  },
};

export const REJECT_LEGACY_DEVICE_TYPE: Partial<SystemDiagnostics> = {
  // @ts-expect-error legacy flat root key must not exist on SystemDiagnostics
  device_type: 'hvac_bridge',
};

export const REJECT_LEGACY_STATE: Partial<SystemDiagnostics> = {
  // @ts-expect-error legacy flat root key must not exist on SystemDiagnostics
  state: 'Operational',
};

export const REJECT_LEGACY_HVAC: Partial<SystemDiagnostics> = {
  // @ts-expect-error legacy flat root key must not exist on SystemDiagnostics
  hvac: VALID_HVAC_STATUS_SAMPLE.device.state,
};

export const REJECT_LEGACY_ACTIVE_ECOSYSTEM: Partial<SystemDiagnostics> = {
  // @ts-expect-error legacy flat root key must not exist on SystemDiagnostics
  active_ecosystem: null,
};
