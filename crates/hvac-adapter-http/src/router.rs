//! HTTP request router, query-string parser, and zero-allocation JSON serialization.
//!
//! Provides static route parsing and diagnostic telemetry formatting
//! directly into pre-allocated byte slices without heap allocation.

use core::fmt::Write;
use edf_http_diagnostics::{parse_diagnostic_route, CpuSnapshot, DiagnosticRoute, MemorySnapshot};
use edf_http_ota::{parse_ota_route, OtaRoute};
use hvac_core::domain::diagnostics::SystemDiagnostics;
use hvac_core::domain::ecosystem::EcosystemType;
use hvac_core::domain::hvac::{
    FanSpeed, HvacMode, HvacPatch, HvacState, TemperatureCentiC, VaneHorizontal, VaneVertical,
};
use serde::Serialize;

// ============================================================================
// Public Constants
// ============================================================================

/// Static HTTP 200 OK JSON response.
pub const HTTP_200_JSON_OK: &[u8] = b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 15\r\n\r\n{\"status\":\"ok\"}";

/// Static HTTP 404 Not Found JSON response.
pub const HTTP_404_NOT_FOUND: &[u8] = b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 22\r\n\r\n{\"error\":\"not_found\"}";

/// Static HTTP 400 Bad Request JSON response.
pub const HTTP_400_BAD_REQUEST: &[u8] = b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 24\r\n\r\n{\"error\":\"bad_request\"}";

// ============================================================================
// Public Route Definitions & Parsing
// ============================================================================

/// Identified HTTP routes supported by the HVAC Bridge HTTP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Dashboard,
    Status,
    Logs,
    LastFailure,
    ActionHvac(HvacPatch),
    ActionResetMatter,
    ActionResetFactory,
    ActionReboot,
    ActionClearFailure,
    OtaFlash,
    NotFound,
}

/// Parses an HTTP request line (e.g., `GET /api/status HTTP/1.1`) into a `Route`.
pub fn parse_route(request_line: &str) -> Route {
    let mut parts = request_line.split_whitespace();
    let method = match parts.next() {
        Some(m) => m,
        None => return Route::NotFound,
    };
    let raw_uri = match parts.next() {
        Some(u) => u,
        None => return Route::NotFound,
    };

    let (path, query) = match raw_uri.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (raw_uri, None),
    };

    if method == "GET" && path == "/api/last-failure" {
        return Route::LastFailure;
    }
    if method == "POST" && path == "/api/action/clear-failure" {
        return Route::ActionClearFailure;
    }
    if method == "POST" && path == "/api/action/hvac" {
        let patch = match query {
            Some(q) => parse_hvac_patch_query(q),
            None => HvacPatch::default(),
        };
        return Route::ActionHvac(patch);
    }
    if parse_ota_route(method, path) == Some(OtaRoute::Flash) {
        return Route::OtaFlash;
    }
    match parse_diagnostic_route(method, path) {
        Some(DiagnosticRoute::Dashboard) => Route::Dashboard,
        Some(DiagnosticRoute::Status) => Route::Status,
        Some(DiagnosticRoute::Logs) => Route::Logs,
        Some(DiagnosticRoute::Reboot) => Route::ActionReboot,
        Some(DiagnosticRoute::Reset(hvac_core::ports::ResetScope::Ecosystem)) => {
            Route::ActionResetMatter
        }
        Some(DiagnosticRoute::Reset(hvac_core::ports::ResetScope::Factory)) => {
            Route::ActionResetFactory
        }
        _ => Route::NotFound,
    }
}

/// Parses an `HvacPatch` from URL query parameters.
///
/// Example: `power=1&mode=cool&temp=2250&fan=quiet&vane_v=swing&vane_h=center`
pub fn parse_hvac_patch_query(query: &str) -> HvacPatch {
    let mut patch = HvacPatch::default();

    for param in query.split('&') {
        if param.is_empty() {
            continue;
        }
        let (key, val) = match param.split_once('=') {
            Some((k, v)) => (k, v),
            None => continue,
        };

        match key {
            "power" => {
                if val == "1" || val.eq_ignore_ascii_case("true") || val.eq_ignore_ascii_case("on")
                {
                    patch.power = Some(true);
                } else if val == "0"
                    || val.eq_ignore_ascii_case("false")
                    || val.eq_ignore_ascii_case("off")
                {
                    patch.power = Some(false);
                }
            }
            "mode" => {
                if val.eq_ignore_ascii_case("heat") {
                    patch.mode = Some(HvacMode::Heat);
                } else if val.eq_ignore_ascii_case("cool") {
                    patch.mode = Some(HvacMode::Cool);
                } else if val.eq_ignore_ascii_case("auto") {
                    patch.mode = Some(HvacMode::Auto);
                } else if val.eq_ignore_ascii_case("dry") {
                    patch.mode = Some(HvacMode::Dry);
                } else if val.eq_ignore_ascii_case("fan") || val.eq_ignore_ascii_case("fan_only") {
                    patch.mode = Some(HvacMode::FanOnly);
                }
            }
            "temp" => {
                if let Some(centi) = parse_temp_centi(val) {
                    patch.target_temp = Some(TemperatureCentiC::from_centi(centi).clamp_setpoint());
                }
            }
            "fan" => {
                if val.eq_ignore_ascii_case("auto") {
                    patch.fan_speed = Some(FanSpeed::Auto);
                } else if val.eq_ignore_ascii_case("quiet") {
                    patch.fan_speed = Some(FanSpeed::Quiet);
                } else if val == "1" {
                    patch.fan_speed = Some(FanSpeed::Speed1);
                } else if val == "2" {
                    patch.fan_speed = Some(FanSpeed::Speed2);
                } else if val == "3" {
                    patch.fan_speed = Some(FanSpeed::Speed3);
                } else if val == "4" {
                    patch.fan_speed = Some(FanSpeed::Speed4);
                }
            }
            "vane_v" => {
                if val.eq_ignore_ascii_case("auto") {
                    patch.vane_vertical = Some(VaneVertical::Auto);
                } else if val == "1" || val.eq_ignore_ascii_case("pos1") {
                    patch.vane_vertical = Some(VaneVertical::Pos1);
                } else if val == "2" || val.eq_ignore_ascii_case("pos2") {
                    patch.vane_vertical = Some(VaneVertical::Pos2);
                } else if val == "3" || val.eq_ignore_ascii_case("pos3") {
                    patch.vane_vertical = Some(VaneVertical::Pos3);
                } else if val == "4" || val.eq_ignore_ascii_case("pos4") {
                    patch.vane_vertical = Some(VaneVertical::Pos4);
                } else if val == "5" || val.eq_ignore_ascii_case("pos5") {
                    patch.vane_vertical = Some(VaneVertical::Pos5);
                } else if val.eq_ignore_ascii_case("swing") {
                    patch.vane_vertical = Some(VaneVertical::Swing);
                }
            }
            "vane_h" => {
                if val.eq_ignore_ascii_case("auto") {
                    patch.vane_horizontal = Some(VaneHorizontal::Auto);
                } else if val.eq_ignore_ascii_case("left_max") {
                    patch.vane_horizontal = Some(VaneHorizontal::LeftMax);
                } else if val.eq_ignore_ascii_case("left") {
                    patch.vane_horizontal = Some(VaneHorizontal::Left);
                } else if val.eq_ignore_ascii_case("center") {
                    patch.vane_horizontal = Some(VaneHorizontal::Center);
                } else if val.eq_ignore_ascii_case("right") {
                    patch.vane_horizontal = Some(VaneHorizontal::Right);
                } else if val.eq_ignore_ascii_case("right_max") {
                    patch.vane_horizontal = Some(VaneHorizontal::RightMax);
                } else if val.eq_ignore_ascii_case("split") {
                    patch.vane_horizontal = Some(VaneHorizontal::Split);
                } else if val.eq_ignore_ascii_case("swing") {
                    patch.vane_horizontal = Some(VaneHorizontal::Swing);
                }
            }
            _ => {}
        }
    }

    patch
}

/// Typed serde DTO representing HVAC telemetry under `device.state` in `/api/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HvacStatusDto<'a> {
    pub connected: bool,
    pub power: bool,
    pub mode: &'a str,
    pub target_temp_c: heapless::String<12>,
    pub room_temp_c: Option<heapless::String<12>>,
    pub fan_speed: &'a str,
    pub vane_vertical: &'a str,
    pub vane_horizontal: &'a str,
    pub wide_vane_adjustment: bool,
    pub operating: bool,
    pub compressor_freq_hz: Option<u8>,
}

impl<'a> From<&'a HvacState> for HvacStatusDto<'a> {
    fn from(hvac: &'a HvacState) -> Self {
        Self {
            connected: hvac.connected,
            power: hvac.power,
            mode: hvac.mode.as_str(),
            target_temp_c: format_temp_centi(hvac.target_temp),
            room_temp_c: hvac.room_temp.map(format_temp_centi),
            fan_speed: hvac.fan_speed.as_str(),
            vane_vertical: hvac.vane_vertical.as_str(),
            vane_horizontal: hvac.vane_horizontal.as_str(),
            wide_vane_adjustment: hvac.wide_vane_adjustment,
            operating: hvac.operating,
            compressor_freq_hz: hvac.compressor_freq_hz,
        }
    }
}

/// Formats `SystemDiagnostics` into caller-provided buffer as compact JSON.
///
/// Returns the number of bytes written, or `Err(())` if the buffer is too small.
pub fn format_status_json<T: EcosystemType>(
    diag: &SystemDiagnostics<HvacState, T>,
    memory: MemorySnapshot,
    cpu: CpuSnapshot,
    out: &mut [u8],
) -> Result<usize, ()> {
    let dto_diag = status_diagnostics(diag);
    edf_http_diagnostics::format_status_json(&dto_diag, memory, cpu, out).map_err(|_| ())
}

pub(crate) fn status_diagnostics<'a, T: EcosystemType>(
    diag: &'a SystemDiagnostics<HvacState, T>,
) -> SystemDiagnostics<HvacStatusDto<'a>, T> {
    SystemDiagnostics {
        device_type: diag.device_type,
        state: diag.state,
        domain: HvacStatusDto::from(&diag.domain),
        uptime_sec: diag.uptime_sec,
        wifi_ssid: diag.wifi_ssid,
        wifi_rssi_dbm: diag.wifi_rssi_dbm,
        ip: diag.ip,
        mac: diag.mac,
        active_slot: diag.active_slot,
        slot_valid: diag.slot_valid,
        free_heap_bytes: diag.free_heap_bytes,
        total_heap_bytes: diag.total_heap_bytes,
        available_ecosystems: diag.available_ecosystems,
        active_ecosystem: diag.active_ecosystem,
        version: diag.version,
        git_commit: diag.git_commit,
        build_date: diag.build_date,
    }
}

fn format_temp_centi(temp: TemperatureCentiC) -> heapless::String<12> {
    let (whole, tenths) = temp.whole_and_tenths();
    let mut s = heapless::String::new();
    if temp.0 < 0 && whole == 0 && tenths > 0 {
        let _ = write!(&mut s, "-0.{tenths}");
    } else {
        let _ = write!(&mut s, "{whole}.{tenths}");
    }
    s
}

// ============================================================================
// Private Helpers & Writers
// ============================================================================

fn parse_temp_centi(val: &str) -> Option<i16> {
    if let Some((whole_str, frac_str)) = val.split_once('.') {
        let whole: i16 = whole_str.parse().ok()?;
        let frac_digit: i16 = frac_str.chars().next()?.to_digit(10)? as i16;
        if whole >= 0 {
            Some(whole * 100 + frac_digit * 10)
        } else {
            Some(whole * 100 - frac_digit * 10)
        }
    } else {
        val.parse::<i16>().ok()
    }
}

pub(crate) struct BufferWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> BufferWriter<'a> {
    pub(crate) fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub(crate) fn written(&self) -> usize {
        self.pos
    }
}

impl<'a> Write for BufferWriter<'a> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let bytes = s.as_bytes();
        let remaining = self.buf.len().saturating_sub(self.pos);
        if bytes.len() > remaining {
            return Err(core::fmt::Error);
        }
        self.buf[self.pos..self.pos + bytes.len()].copy_from_slice(bytes);
        self.pos += bytes.len();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hvac_core::domain::ecosystem::{EcosystemId, EcosystemStatus, EndpointInfo};
    use hvac_core::events::SystemState;
    use serde_json::Value;

    #[test]
    fn status_json_escapes_shared_and_hvac_adjacent_strings() {
        let diag = SystemDiagnostics {
            device_type: "hvac\"bridge",
            state: SystemState::Operational,
            domain: HvacState::default(),
            uptime_sec: 0,
            wifi_ssid: None,
            wifi_rssi_dbm: None,
            ip: None,
            mac: [0; 6],
            active_slot: "ota_0",
            slot_valid: true,
            free_heap_bytes: 0,
            total_heap_bytes: 0,
            available_ecosystems: &[] as &[EcosystemId],
            active_ecosystem: Some(
                EcosystemStatus::new(EcosystemId::new("matter"), true).with_endpoint(
                    EndpointInfo::new(1, "HVAC\nzone", 0x0072).with_cluster(
                        hvac_core::domain::ecosystem::ClusterInfo::new(0x0201, "thermo\\stat"),
                    ),
                ),
            ),
            version: "v\"1",
            git_commit: "hash",
            build_date: "2026",
        };
        let memory = edf_http_diagnostics::MemorySnapshot {
            internal: edf_http_diagnostics::MemoryRegion {
                free_bytes: 0,
                total_bytes: 0,
            },
            psram: None,
        };
        let cpu = edf_http_diagnostics::CpuSnapshot::from_cores(&[]);
        let mut out = [0; 2048];
        let len = format_status_json(&diag, memory, cpu, &mut out).unwrap();
        let value: Value = serde_json::from_slice(&out[..len]).unwrap();
        assert_eq!(value["device"]["type"], "hvac\"bridge");
        assert_eq!(
            value["ecosystems"]["active"]["endpoints"][0]["name"],
            "HVAC\nzone"
        );
        assert_eq!(
            value["ecosystems"]["active"]["endpoints"][0]["clusters"][0]["name"],
            "thermo\\stat"
        );
        assert_eq!(value["firmware"]["version"], "v\"1");
    }
}
