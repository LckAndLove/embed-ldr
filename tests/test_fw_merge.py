#!/usr/bin/env python3
"""Unit and CLI tests for tools/fw_merge.py and `efw_pack.py merge`."""

from __future__ import annotations

import json
import os
import pathlib
import struct
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
EFW_TOOL = ROOT / "tools" / "efw_pack.py"
sys.path.insert(0, str(ROOT / "tools"))
import fw_merge  # noqa: E402


def run_merge(*args: str, cwd: pathlib.Path | None = None, check: bool = True) -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, str(EFW_TOOL), "merge", *args],
        cwd=cwd,
        capture_output=True,
        text=True,
        check=check,
    )


def main() -> None:
    with tempfile.TemporaryDirectory(prefix="fw-merge-test-") as tmp:
        tmp_path = pathlib.Path(tmp)
        boot_bin = tmp_path / "boot.bin"
        app_bin = tmp_path / "app.bin"
        app_hex = tmp_path / "app.hex"

        boot_data = bytes([0x11, 0x22, 0x33, 0x44] * 16)
        app_data = bytes([0xAA, 0xBB, 0xCC, 0xDD] * 32)
        boot_bin.write_bytes(boot_data)
        app_bin.write_bytes(app_data)
        app_hex.write_bytes(fw_merge.encode_intel_hex([(0x08010000, app_data)]))

        hex_out = tmp_path / "factory.hex"
        bin_out = tmp_path / "factory.bin"

        # 1. Merge Bootloader (.bin) + App (.hex) + Valid Magic Word into HEX and flat BIN
        res = run_merge(
            "--segment", f"0x08000000={boot_bin}",
            "--segment", str(app_hex),
            "--word", "0x080E0000=0x4E414346",
            "--hex-out", str(hex_out),
            "--bin-out", str(bin_out),
            "--flash-base", "0x08000000",
            "--flash-size", "0x00100000",
        )
        assert res.stdout.isascii() and "[ecat-efw] Merged:" in res.stdout

        # HEX skips flash holes so it must be much smaller than 1 MiB flat BIN
        assert hex_out.stat().st_size < 1024
        parsed_hex = fw_merge.parse_intel_hex(str(hex_out))
        assert parsed_hex == [
            (0x08000000, boot_data),
            (0x08010000, app_data),
            (0x080E0000, struct.pack("<I", 0x4E414346)),
        ]

        flat = bin_out.read_bytes()
        assert len(flat) == 0x00100000
        assert flat[0:len(boot_data)] == boot_data
        assert flat[0x00010000:0x00010000 + len(app_data)] == app_data
        assert flat[0x000E0000:0x000E0004] == struct.pack("<I", 0x4E414346)
        assert flat[len(boot_data)] == 0xFF and flat[0x000E0004] == 0xFF

        # 2. Existing file rejected without --overwrite, replaced with --overwrite
        no_ow = run_merge(
            "--segment", f"0x08000000={boot_bin}",
            "--hex-out", str(hex_out),
            check=False,
        )
        assert no_ow.returncode != 0
        run_merge(
            "--segment", f"0x08000000={boot_bin}",
            "--hex-out", str(hex_out),
            "--overwrite",
        )

        # 3. Overlap and out-of-bounds must be rejected
        overlap = run_merge(
            "--segment", f"0x08000000={boot_bin}",
            "--word", "0x08000010=0x4E414346",
            "--hex-out", str(tmp_path / "bad1.hex"),
            check=False,
        )
        assert overlap.returncode != 0 and "overlap" in overlap.stderr.lower()

        oob = run_merge(
            "--segment", f"0x08000000={boot_bin}",
            "--word", "0x08100000=0x4E414346",
            "--flash-base", "0x08000000",
            "--flash-size", "0x00100000",
            "--hex-out", str(tmp_path / "bad2.hex"),
            check=False,
        )
        assert oob.returncode != 0 and "bounds" in oob.stderr.lower()

        # 4. Config file (ecat-merge.json) auto-load
        cfg_file = tmp_path / "ecat-merge.json"
        cfg_file.write_text(
            json.dumps({
                "segments": [
                    {"addr": "0x08000000", "path": "boot.bin"},
                    {"addr": "0x08010000", "path": "app.bin"},
                ],
                "words": [
                    {"addr": "0x080E0000", "value": "0x4E414346"},
                ],
                "hex_out": "cfg_factory.hex",
                "overwrite": True,
            }),
            encoding="utf-8",
        )
        res_cfg = run_merge(cwd=tmp_path)
        assert res_cfg.returncode == 0
        assert fw_merge.parse_intel_hex(str(tmp_path / "cfg_factory.hex")) == parsed_hex

        # 5. Zero-config default output (merged.hex) without JSON file or --hex-out
        zero_dir = tmp_path / "zero"
        zero_dir.mkdir()
        res_zero = run_merge("-s", f"0x08000000={boot_bin}", cwd=zero_dir)
        assert res_zero.returncode == 0 and "merged.hex" in res_zero.stdout
        assert fw_merge.parse_intel_hex(str(zero_dir / "merged.hex")) == [(0x08000000, boot_data)]

    print("PASS: fw_merge merges BIN/HEX segments + valid-magic words, detects overlaps/OOB, and supports config")


if __name__ == "__main__":
    main()
