#!/usr/bin/env python3
"""CN105 HVAC Bridge Over-The-Air (OTA) Firmware Update Tool.

Discovers HVAC bridge devices on the local network via mDNS (_matter._tcp.local.),
signs firmware binaries with Ed25519 private key, and streams signed updates over HTTP.
"""

import argparse
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
import hashlib
import http.client
import json
import os
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from typing import Dict, List, Optional, Tuple

# Graceful dependency imports
try:
    from cryptography.hazmat.primitives.asymmetric import ed25519
    from cryptography.hazmat.primitives import serialization
    HAVE_CRYPTO = True
except ImportError:
    HAVE_CRYPTO = False

try:
    import zeroconf
    HAVE_ZEROCONF = True
except ImportError:
    HAVE_ZEROCONF = False

MDNS_SERVICE_TYPES = ["_matter._tcp.local.", "_matterc._udp.local."]
MDNS_SERVICE_TYPE = MDNS_SERVICE_TYPES[0]
OTA_HEADER_MAGIC = b"ICOT"
OTA_HEADER_LEN = 72  # 4 (magic) + 4 (len) + 64 (sig)
MAX_APP_SLOT_SIZE = 0x350000  # 3.4 MB (3,473,408 bytes)
DEFAULT_KEY_PATH = Path.home() / ".hvac" / "ota_key.pem"


@dataclass
class DiscoveredDevice:
    name: str
    hostname: str
    ip: str
    port: int
    sw_ver: str
    slot: str
    mac: str

    def display_line(self) -> str:
        ver_info = f"v{self.sw_ver}" if self.sw_ver != "unknown" else "unknown ver"
        slot_info = f", running {self.slot}" if self.slot != "unknown" else ""
        host_info = f"{self.hostname} - " if self.hostname else ""
        return f"{self.name} ({host_info}{self.ip}:{self.port}) [{ver_info}{slot_info}]"


class OtaMdnsListener:
    """Zeroconf listener collecting Matter services concurrently."""

    def __init__(self, zc: "zeroconf.Zeroconf", executor: ThreadPoolExecutor):
        self.zc = zc
        self.executor = executor
        self.devices: Dict[str, "zeroconf.ServiceInfo"] = {}
        self.lock = threading.Lock()

    def add_service(self, zc: "zeroconf.Zeroconf", type_: str, name: str) -> None:
        self.executor.submit(self._resolve, type_, name)

    def update_service(self, zc: "zeroconf.Zeroconf", type_: str, name: str) -> None:
        self.executor.submit(self._resolve, type_, name)

    def remove_service(self, zc: "zeroconf.Zeroconf", type_: str, name: str) -> None:
        with self.lock:
            self.devices.pop(name, None)

    def _resolve(self, type_: str, name: str) -> None:
        try:
            info = self.zc.get_service_info(type_, name, timeout=1500)
            if info:
                with self.lock:
                    self.devices[name] = info
        except Exception:
            pass


def check_dependencies(require_zeroconf: bool = True) -> None:
    """Verify that required external dependencies are installed."""
    missing = []
    if not HAVE_CRYPTO:
        missing.append("cryptography")
    if require_zeroconf and not HAVE_ZEROCONF:
        missing.append("zeroconf")

    if missing:
        sys.stderr.write(
            f"Error: Missing required Python dependencies: {', '.join(missing)}\n"
            f"Please install them using:\n"
            f"    pip3 install {' '.join(missing)}\n"
        )
        sys.exit(1)


def is_hvac_status_payload(data: object) -> bool:
    """Return True if parsed JSON matches the five-bucket HVAC Bridge /api/status schema."""
    return (
        isinstance(data, dict)
        and isinstance(data.get("device"), dict)
        and data["device"].get("type") == "hvac_bridge"
    )


def extract_device_telemetry(status: Optional[Dict]) -> Tuple[str, str, str]:
    """Extract (sw_ver, slot, mac) from a five-bucket /api/status payload."""
    if not isinstance(status, dict):
        return ("unknown", "unknown", "unknown")
    firmware = status.get("firmware")
    network = status.get("network")
    sw_ver = firmware.get("version") if isinstance(firmware, dict) else None
    slot = firmware.get("active_slot") if isinstance(firmware, dict) else None
    mac = network.get("mac") if isinstance(network, dict) else None
    return (
        sw_ver if isinstance(sw_ver, str) and sw_ver else "unknown",
        slot if isinstance(slot, str) and slot else "unknown",
        mac if isinstance(mac, str) and mac else "unknown",
    )


def probe_hvac_status(ip: str, port: int = 8080, timeout: float = 1.5) -> Optional[Dict]:
    """Probe an IP on port 8080 to check if it is an HVAC Bridge running the HTTP server."""
    try:
        conn = http.client.HTTPConnection(ip, port, timeout=timeout)
        conn.request("GET", "/api/status")
        res = conn.getresponse()
        if res.status == 200:
            data = json.loads(res.read().decode())
            if is_hvac_status_payload(data):
                return data
        conn.close()
    except Exception:
        pass
    return None


def discover_devices(timeout: float = 3.5, port: int = 8080) -> List[DiscoveredDevice]:
    """Scan the local network for HVAC bridge OTA services via mDNS."""
    check_dependencies(require_zeroconf=True)

    print("Scanning local network for CN105 HVAC units (Matter mDNS)...", flush=True)
    zc = zeroconf.Zeroconf()
    with ThreadPoolExecutor(max_workers=20) as resolver_pool:
        listener = OtaMdnsListener(zc, resolver_pool)
        browser = zeroconf.ServiceBrowser(zc, MDNS_SERVICE_TYPES, listener)

        try:
            time.sleep(timeout)
        finally:
            browser.cancel()

        # Shutdown resolver pool waiting for in-flight resolutions to finish
        resolver_pool.shutdown(wait=True)
        zc.close()

    with listener.lock:
        device_infos = list(listener.devices.values())

    # Collect unique candidate IPv4 addresses and associated hostnames
    candidates: Dict[str, str] = {}
    for info in device_infos:
        ipv4_addrs = [a for a in info.parsed_addresses() if re.match(r"^\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}$", a)]
        hostname = (info.server or "").rstrip(".")
        for ip in ipv4_addrs:
            if ip not in candidates:
                candidates[ip] = hostname

    devices: List[DiscoveredDevice] = []

    def verify_candidate(item: Tuple[str, str]) -> Optional[DiscoveredDevice]:
        ip, hostname = item
        # Probe HTTP /api/status on port 8080 to verify device identity and read live telemetry
        status = probe_hvac_status(ip, port=port, timeout=1.5)
        if status:
            sw_ver, slot, mac = extract_device_telemetry(status)
            return DiscoveredDevice(
                name="CN105 HVAC Bridge",
                hostname=hostname,
                ip=ip,
                port=port,
                sw_ver=sw_ver,
                slot=slot,
                mac=mac,
            )
        return None

    if candidates:
        with ThreadPoolExecutor(max_workers=min(20, max(1, len(candidates)))) as executor:
            for dev in executor.map(verify_candidate, candidates.items()):
                if dev:
                    devices.append(dev)

    # Sort deterministically by name and IP
    devices.sort(key=lambda d: (d.name, d.ip))
    return devices


def parse_direct_target(target: str, default_port: int = 8080) -> Optional[DiscoveredDevice]:
    """If target is directly an IP or IP:PORT, parse it immediately."""
    ip_match = re.match(r"^(?P<ip>\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3})(:(?P<port>\d+))?$", target.strip())
    if ip_match:
        ip = ip_match.group("ip")
        port = int(ip_match.group("port")) if ip_match.group("port") else default_port
        return DiscoveredDevice(
            name=f"Manual Target ({ip}:{port})",
            hostname="",
            ip=ip,
            port=port,
            sw_ver="unknown",
            slot="unknown",
            mac="unknown",
        )
    return None


def match_target(target: str, devices: List[DiscoveredDevice]) -> List[DiscoveredDevice]:
    """Match a target query string against discovered devices."""
    t_clean = target.strip().lower()
    t_mac = t_clean.replace(":", "").replace("-", "")

    matched = []
    for d in devices:
        d_mac = d.mac.lower().replace(":", "").replace("-", "")
        if (
            t_clean == d.name.lower()
            or t_clean in d.name.lower()
            or t_clean == d.hostname.lower()
            or t_clean == d.hostname.lower().rstrip(".local")
            or t_clean == d.ip
            or (t_mac and t_mac == d_mac)
        ):
            matched.append(d)

    return matched


def prompt_device_selection(devices: List[DiscoveredDevice]) -> List[DiscoveredDevice]:
    """Interactively ask user to select one or all devices."""
    print(f"Found {len(devices)} devices:")
    for idx, d in enumerate(devices, start=1):
        host_str = f"{d.hostname} - " if d.hostname else ""
        ver_info = f"v{d.sw_ver}" if d.sw_ver != "unknown" else "unknown ver"
        slot_info = f", running {d.slot}" if d.slot != "unknown" else ""
        print(f"  [{idx}] {d.name} ({host_str}{d.ip}) [{ver_info}{slot_info}]")
    print(f"  [A] All devices (sequential update)\n")

    while True:
        try:
            choice = input(f"Select target [1-{len(devices)}, A]: ").strip()
        except (EOFError, KeyboardInterrupt):
            print("\nAborted.")
            sys.exit(130)

        if choice.upper() == "A":
            return devices
        if choice.isdigit():
            idx = int(choice)
            if 1 <= idx <= len(devices):
                return [devices[idx - 1]]
        print(f"Invalid selection: '{choice}'. Enter 1-{len(devices)} or A.")


def sign_firmware(binary_data: bytes, key_path: Path) -> bytes:
    """Sign raw firmware binary bytes using Ed25519 private key."""
    check_dependencies(require_zeroconf=False)

    if not key_path.exists():
        sys.stderr.write(
            f"Error: Ed25519 private key not found at {key_path}\n"
            f"Run scripts/generate_keys.py first to create a signing key.\n"
        )
        sys.exit(1)

    try:
        with open(key_path, "rb") as f:
            private_key = serialization.load_pem_private_key(f.read(), password=None)
    except Exception as e:
        sys.stderr.write(f"Error loading private key from {key_path}: {e}\n")
        sys.exit(1)

    if not isinstance(private_key, ed25519.Ed25519PrivateKey):
        sys.stderr.write(f"Error: Key at {key_path} is not an Ed25519 private key.\n")
        sys.exit(1)

    return private_key.sign(binary_data)


def build_ota_header(payload_len: int, signature: bytes) -> bytes:
    """Construct standard 72-byte OTA update header.
    Format: [4B magic ('ICOT')] + [4B payload_len (LE)] + [64B signature]
    """
    assert len(OTA_HEADER_MAGIC) == 4
    assert len(signature) == 64
    header = bytearray(OTA_HEADER_LEN)
    header[0:4] = OTA_HEADER_MAGIC
    header[4:8] = struct.pack("<I", payload_len)
    header[8:72] = signature
    return bytes(header)


def render_progress(current: int, total: int, start_time: float, width: int = 40) -> str:
    """Render terminal progress bar with transfer rate and ETA."""
    elapsed = max(0.001, time.time() - start_time)
    speed = current / elapsed
    pct = (current / total) * 100 if total > 0 else 0
    filled = int(width * current // total) if total > 0 else 0
    bar = "=" * filled + "-" * (width - filled)
    speed_kb = speed / 1024
    eta = (total - current) / speed if speed > 0 else 0
    return f"\rUploading: [{bar}] {pct:5.1f}% ({speed_kb:5.1f} KB/s, ETA {eta:4.1f}s)"


def convert_elf_to_bin(elf_path: Path) -> Path:
    """Auto-detect ELF executable and convert to flat binary using espflash save-image."""
    out_path = elf_path.with_suffix(".bin")

    cmd = [
        "mise",
        "exec",
        "--",
        "espflash",
        "save-image",
        "--chip",
        "esp32c6",
        "--flash-size",
        "8mb",
        str(elf_path),
        str(out_path),
    ]

    try:
        proc = subprocess.run(
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=False,
        )
    except Exception as e:
        sys.stderr.write(f"Error executing espflash: {e}\n")
        sys.exit(1)

    if proc.returncode != 0:
        sys.stderr.write(
            f"Error: Failed to convert ELF '{elf_path.name}' using espflash:\n"
            f"{proc.stderr or proc.stdout}\n"
            f"You can manually convert using:\n"
            f"    {' '.join(cmd)}\n"
        )
        sys.exit(1)

    if not out_path.exists() or out_path.stat().st_size == 0:
        sys.stderr.write(f"Error: Converted binary not created at {out_path}\n")
        sys.exit(1)

    out_size = out_path.stat().st_size
    print(f"Detected ELF executable. Converting to ESP32-C6 flat binary via espflash ({out_size} bytes)...")
    return out_path


def push_ota_to_device(
    device: DiscoveredDevice,
    header: bytes,
    binary_path: Path,
    binary_len: int,
    http_timeout: float = 60.0,
) -> bool:
    """Stream signed firmware to target device over HTTP POST."""
    total_size = len(header) + binary_len
    target_desc = f"{device.name} ({device.ip}:{device.port})"

    print(f"\nTarget: {target_desc}")
    print(f"Firmware: {binary_path.name} ({binary_len / (1024*1024):.2f} MB, header: {len(header)} B)")

    start_time = time.time()
    conn = None
    try:
        conn = http.client.HTTPConnection(device.ip, device.port, timeout=http_timeout)
        conn.putrequest("POST", "/api/v1/ota/flash")
        conn.putheader("Content-Length", str(total_size))
        conn.putheader("Content-Type", "application/octet-stream")
        conn.endheaders()

        # Send header (72 bytes)
        conn.send(header)
        bytes_sent = len(header)

        # Stream binary payload
        chunk_size = 4096
        with open(binary_path, "rb") as f:
            while True:
                chunk = f.read(chunk_size)
                if not chunk:
                    break
                conn.send(chunk)
                bytes_sent += len(chunk)
                sys.stdout.write(render_progress(bytes_sent, total_size, start_time))
                sys.stdout.flush()

        print()  # End progress bar line
        print("Transfer complete. Awaiting device flash validation...")

        resp = conn.getresponse()
        resp_data = resp.read().decode("utf-8", errors="replace").strip()

        if resp.status == 200:
            elapsed = time.time() - start_time
            print(f"✅ SUCCESS ({elapsed:.1f}s): Device verified signature and initiated reboot.")
            if resp_data:
                print(f"   Device message: {resp_data}")
            return True
        else:
            print(f"❌ FAILED: HTTP {resp.status} {resp.reason}")
            if resp_data:
                print(f"   Device message: {resp_data}")
            return False

    except BrokenPipeError:
        print()
        if conn:
            try:
                resp = conn.getresponse()
                resp_data = resp.read().decode("utf-8", errors="replace").strip()
                if resp.status == 200:
                    elapsed = time.time() - start_time
                    print(f"✅ SUCCESS ({elapsed:.1f}s): Device verified signature and initiated reboot.")
                    if resp_data:
                        print(f"   Device message: {resp_data}")
                    return True
                print(f"❌ Device rejected update: HTTP {resp.status} {resp.reason}")
                if resp_data:
                    print(f"   Device message: {resp_data}")
                return False
            except Exception:
                pass
        print(f"❌ Network connection closed prematurely by target device.")
        return False
    except Exception as e:
        print()
        print(f"❌ Network error while streaming to {device.ip}:{device.port}: {e}")
        return False
    finally:
        if conn:
            conn.close()


def normalize_mac(mac: str) -> str:
    cleaned = mac.strip().replace(":", "").replace("-", "").lower()
    if not cleaned or cleaned == "unknown":
        return "unknown"
    return cleaned


def build_deploy_tag_name(mac: str, ip: str) -> str:
    mac_slug = normalize_mac(mac)
    device_slug = mac_slug if mac_slug != "unknown" else ip.replace(".", "-")
    return f"deploy/{device_slug}"


def resolve_git_version_ref(repo_dir: Path) -> Optional[str]:
    for args in (
        ["git", "describe", "--tags", "--match", "v[0-9]*.[0-9]*.[0-9]*", "--long", "--abbrev=7"],
        ["git", "rev-parse", "--short=7", "HEAD"],
    ):
        res = subprocess.run(args, cwd=repo_dir, capture_output=True, text=True)
        if res.returncode == 0 and res.stdout.strip():
            return res.stdout.strip()
    return None


def tag_deployed_device(repo_dir: Path, device: DiscoveredDevice) -> Optional[str]:
    version_ref = resolve_git_version_ref(repo_dir) or "unknown"
    tag_name = build_deploy_tag_name(device.mac, device.ip)
    msg = f"Deployed {version_ref} to {device.name} ({device.mac}) at {device.ip}"
    res = subprocess.run(
        ["git", "tag", "-f", "-a", tag_name, "-m", msg],
        cwd=repo_dir,
        capture_output=True,
        text=True,
    )
    if res.returncode == 0:
        return tag_name
    return None


def main():
    parser = argparse.ArgumentParser(
        description="Stream signed firmware updates to CN105 HVAC Bridge devices over HTTP."
    )
    parser.add_argument(
        "firmware",
        nargs="?",
        default="target/riscv32imac-unknown-none-elf/release/hvac-bridge",
        help="Path to compiled ELF or flat .bin firmware image",
    )
    parser.add_argument(
        "--target",
        "-t",
        default=None,
        help="Target IP address, hostname, MAC address, or partial name to match",
    )
    parser.add_argument(
        "--key",
        "-k",
        default=str(DEFAULT_KEY_PATH),
        help=f"Path to Ed25519 private key (default: {DEFAULT_KEY_PATH})",
    )
    parser.add_argument(
        "--port",
        "-p",
        type=int,
        default=8080,
        help="HTTP port on target device (default: 8080)",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=3.5,
        help="mDNS discovery timeout in seconds (default: 3.5)",
    )
    parser.add_argument(
        "--http-timeout",
        type=float,
        default=60.0,
        help="HTTP upload timeout in seconds (default: 60.0)",
    )
    parser.add_argument(
        "--no-tag",
        action="store_true",
        help="Skip creating a deploy/<mac> git tag",
    )

    args = parser.parse_args()

    # 1. Validate firmware binary path and size
    binary_path = Path(args.firmware).resolve()
    if not binary_path.exists() or not binary_path.is_file():
        sys.stderr.write(f"Error: Firmware binary not found: {binary_path}\n")
        sys.exit(1)

    # Check if input file is an ELF executable and auto-convert to flat binary if needed
    with open(binary_path, "rb") as f:
        magic = f.read(4)

    if magic == b"\x7fELF":
        binary_path = convert_elf_to_bin(binary_path)

    binary_len = binary_path.stat().st_size
    if binary_len == 0:
        sys.stderr.write(f"Error: Firmware binary is empty: {binary_path}\n")
        sys.exit(1)

    if binary_len > MAX_APP_SLOT_SIZE:
        sys.stderr.write(
            f"Error: Firmware binary size ({binary_len} bytes / {binary_len/(1024*1024):.2f} MB) "
            f"exceeds maximum OTA partition capacity ({MAX_APP_SLOT_SIZE} bytes / 3.4 MB).\n"
        )
        sys.exit(1)

    # 2. Sign binary
    key_path = Path(args.key).expanduser().resolve()
    print(f"Reading firmware: {binary_path.name} ({binary_len} bytes)")
    print(f"Signing with Ed25519 key: {key_path}")
    binary_data = binary_path.read_bytes()
    signature = sign_firmware(binary_data, key_path)
    header = build_ota_header(binary_len, signature)
    print(f"Generated 72-byte OTA header (Magic: ICOT, Signature: {signature[:8].hex()}...)")

    # 3. Resolve target devices
    targets: List[DiscoveredDevice] = []

    if args.target:
        # Check if direct IP was specified
        direct_dev = parse_direct_target(args.target, default_port=args.port)
        if direct_dev:
            targets = [direct_dev]
        else:
            # Query mDNS and match against target string
            discovered = discover_devices(timeout=args.timeout, port=args.port)
            matches = match_target(args.target, discovered)
            if len(matches) == 1:
                targets = matches
            elif len(matches) > 1:
                print(f"Ambiguous target '{args.target}' matched {len(matches)} devices.")
                targets = prompt_device_selection(matches)
            else:
                # If target looks like a hostname (e.g. hvac-bridge-7844.local), try resolving it
                hostname = args.target.rstrip(".")
                try:
                    resolved_ip = socket.gethostbyname(hostname)
                    status = probe_hvac_status(resolved_ip, port=args.port, timeout=1.0)
                    sw_ver, slot, mac = extract_device_telemetry(status)
                    targets = [
                        DiscoveredDevice(
                            name="CN105 HVAC Bridge" if status else f"Hostname Target ({hostname})",
                            hostname=hostname,
                            ip=resolved_ip,
                            port=args.port,
                            sw_ver=sw_ver,
                            slot=slot,
                            mac=mac,
                        )
                    ]
                except socket.gaierror:
                    sys.stderr.write(f"Error: Target '{args.target}' could not be discovered via mDNS or resolved.\n")
                    sys.exit(1)
    else:
        # No target given -> discover and prompt
        discovered = discover_devices(timeout=args.timeout, port=args.port)
        if not discovered:
            sys.stderr.write(
                "No CN105 HVAC Bridge devices found on local network via mDNS.\n"
                "Ensure device is connected to Wi-Fi, or specify an IP directly:\n"
                "    scripts/ota.py --target 192.168.1.150\n"
            )
            sys.exit(1)

        if len(discovered) == 1:
            targets = [discovered[0]]
            print(f"Found device: {targets[0].display_line()}")
        else:
            targets = prompt_device_selection(discovered)

    # 4. Stream OTA update to resolved targets sequentially
    repo_dir = Path(__file__).resolve().parent.parent
    success_count = 0
    total_targets = len(targets)

    for idx, dev in enumerate(targets, start=1):
        if total_targets > 1:
            print(f"\n========================================================")
            print(f"[{idx}/{total_targets}] Updating {dev.name} ({dev.ip})")
            print(f"========================================================")

        if normalize_mac(dev.mac) == "unknown":
            status = probe_hvac_status(dev.ip, port=dev.port, timeout=1.5)
            _, _, mac = extract_device_telemetry(status)
            if mac != "unknown":
                dev.mac = mac

        ok = push_ota_to_device(
            device=dev,
            header=header,
            binary_path=binary_path,
            binary_len=binary_len,
            http_timeout=args.http_timeout,
        )
        if ok:
            success_count += 1
            if not args.no_tag:
                tag_name = tag_deployed_device(repo_dir, dev)
                if tag_name:
                    print(f"🏷️  Tagged deployment: {tag_name}")

    print("\nSummary:")
    print(f"  Total targets: {total_targets}")
    print(f"  Successful:    {success_count}")
    print(f"  Failed:        {total_targets - success_count}")

    if success_count < total_targets:
        sys.exit(1)


if __name__ == "__main__":
    main()
