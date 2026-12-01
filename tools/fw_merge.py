#!/usr/bin/env python3
"""
tools/fw_merge.py: Merge Bootloader, App, and valid-magic words into Intel HEX / BIN.

Supports multi-segment .bin/.hex inputs, 32-bit little-endian metadata words,
overlap and flash-bounds validation, JSON config files, and safe overwrite.
"""

import argparse
import json
import os
import struct
import sys
from pathlib import Path


def parse_int(val) -> int:
    if isinstance(val, int) and not isinstance(val, bool):
        return val
    return int(str(val).strip(), 0)


def parse_intel_hex(path: str) -> list[tuple[int, bytes]]:
    """Parse an Intel HEX file into merged contiguous (start_addr, data) segments."""
    ext_linear = 0
    ext_seg = 0
    chunks: list[tuple[int, bytes]] = []
    saw_eof = False

    with open(path, "r", encoding="ascii") as f:
        for line_no, raw_line in enumerate(f, 1):
            line = raw_line.strip()
            if not line:
                continue
            if not line.startswith(":"):
                raise ValueError(f"{path}:{line_no}: invalid Intel HEX record (missing ':')")
            try:
                raw = bytes.fromhex(line[1:])
            except ValueError as exc:
                raise ValueError(f"{path}:{line_no}: invalid hex characters") from exc
            if len(raw) < 5:
                raise ValueError(f"{path}:{line_no}: truncated Intel HEX record")
            byte_count = raw[0]
            if len(raw) != byte_count + 5:
                raise ValueError(f"{path}:{line_no}: record length mismatch")
            if (sum(raw) & 0xFF) != 0:
                raise ValueError(f"{path}:{line_no}: Intel HEX checksum mismatch")

            offset = (raw[1] << 8) | raw[2]
            rec_type = raw[3]
            payload = raw[4 : 4 + byte_count]

            if rec_type == 0x00:  # Data
                abs_addr = ext_linear + ext_seg + offset
                chunks.append((abs_addr, payload))
            elif rec_type == 0x01:  # EOF
                saw_eof = True
                break
            elif rec_type == 0x02:  # Extended Segment Address
                if byte_count != 2:
                    raise ValueError(f"{path}:{line_no}: invalid type 02 record length")
                ext_seg = ((payload[0] << 8) | payload[1]) << 4
                ext_linear = 0
            elif rec_type == 0x04:  # Extended Linear Address
                if byte_count != 2:
                    raise ValueError(f"{path}:{line_no}: invalid type 04 record length")
                ext_linear = ((payload[0] << 8) | payload[1]) << 16
                ext_seg = 0
            elif rec_type in (0x03, 0x05):  # Start address records (ignored for image data)
                continue
            else:
                raise ValueError(f"{path}:{line_no}: unsupported Intel HEX record type 0x{rec_type:02X}")

    if not saw_eof:
        raise ValueError(f"{path}: missing Intel HEX EOF (:00000001FF) record")
    if not chunks:
        raise ValueError(f"{path}: Intel HEX contains no data records")

    # Sort and coalesce adjacent chunks
    chunks.sort(key=lambda c: c[0])
    merged: list[tuple[int, bytearray]] = []
    for addr, data in chunks:
        if not data:
            continue
        if merged:
            prev_addr, prev_buf = merged[-1]
            prev_end = prev_addr + len(prev_buf)
            if addr < prev_end:
                raise ValueError(f"{path}: overlapping records inside Intel HEX at 0x{addr:08X}")
            if addr == prev_end:
                prev_buf.extend(data)
                continue
        merged.append((addr, bytearray(data)))
    return [(a, bytes(b)) for a, b in merged]


def _ihex_line(byte_count: int, addr16: int, rec_type: int, payload: bytes) -> str:
    rec = bytes([byte_count, (addr16 >> 8) & 0xFF, addr16 & 0xFF, rec_type]) + payload
    csum = (-sum(rec)) & 0xFF
    return ":" + rec.hex().upper() + f"{csum:02X}"


def encode_intel_hex(segments: list[tuple[int, bytes]], bytes_per_line: int = 16) -> bytes:
    """Encode non-overlapping (addr, data) segments into Intel HEX format."""
    lines: list[str] = []
    cur_upper = None
    for seg_addr, seg_data in sorted(segments, key=lambda s: s[0]):
        pos = 0
        while pos < len(seg_data):
            addr = seg_addr + pos
            upper = (addr >> 16) & 0xFFFF
            if upper != cur_upper:
                lines.append(_ihex_line(2, 0x0000, 0x04, struct.pack(">H", upper)))
                cur_upper = upper
            low = addr & 0xFFFF
            # Do not cross a 64 KiB boundary in a single data record
            max_in_page = min(bytes_per_line, 0x10000 - low, len(seg_data) - pos)
            chunk = seg_data[pos : pos + max_in_page]
            lines.append(_ihex_line(len(chunk), low, 0x00, chunk))
            pos += max_in_page
    lines.append(":00000001FF")
    return ("\n".join(lines) + "\n").encode("ascii")


def parse_segment_spec(spec: str) -> tuple[int | None, str]:
    if "=" in spec:
        addr_str, path = spec.split("=", 1)
        return parse_int(addr_str), path
    return None, spec


def parse_word_spec(spec: str) -> tuple[int, int]:
    if "=" not in spec:
        raise ValueError(f"Word specification must be <addr>=<value>: {spec}")
    addr_str, val_str = spec.split("=", 1)
    return parse_int(addr_str), parse_int(val_str)


def load_segment(addr: int | None, path: str) -> list[tuple[int, bytes, str]]:
    if not os.path.exists(path):
        raise FileNotFoundError(f"Segment file not found: {path}")
    if path.lower().endswith(".hex"):
        hex_segs = parse_intel_hex(path)
        if addr is not None:
            min_hex_addr = hex_segs[0][0]
            if min_hex_addr == 0:
                return [(addr + a, d, path) for a, d in hex_segs]
            if min_hex_addr != addr:
                raise ValueError(
                    f"HEX file {path} starts at 0x{min_hex_addr:08X}, which conflicts with specified base 0x{addr:08X}"
                )
        return [(a, d, path) for a, d in hex_segs]

    if addr is None:
        raise ValueError(f"Binary segment requires explicit base address (<addr>=<path>): {path}")
    with open(path, "rb") as f:
        data = f.read()
    if len(data) == 0:
        raise ValueError(f"Segment file is empty: {path}")
    return [(addr, data, path)]


def merge_images(
    segment_specs: list[tuple[int | None, str]],
    word_specs: list[tuple[int, int]] = (),
    flash_base: int | None = None,
    flash_size: int | None = None,
    fill_byte: int = 0xFF,
    big_endian_words: bool = False,
) -> tuple[list[tuple[int, bytes]], int, int]:
    """Validate and merge segments + 32-bit words; returns (sorted_segments, total_data_bytes, min_addr)."""
    if not (0 <= fill_byte <= 0xFF):
        raise ValueError(f"fill byte must be within 0..0xFF: {fill_byte}")
    if not segment_specs and not word_specs:
        raise ValueError("At least one --segment or --word must be provided")

    items: list[tuple[int, bytes, str]] = []
    for addr, path in segment_specs:
        items.extend(load_segment(addr, path))

    endian_fmt = ">I" if big_endian_words else "<I"
    for w_addr, w_val in word_specs:
        if not (0 <= w_val <= 0xFFFFFFFF):
            raise ValueError(f"32-bit word value out of range: 0x{w_val:X}")
        items.append((w_addr, struct.pack(endian_fmt, w_val), f"word@0x{w_addr:08X}"))

    # Check bounds
    if flash_base is not None and flash_size is not None:
        if flash_size <= 0:
            raise ValueError(f"flash_size must be positive: {flash_size}")
        flash_end = flash_base + flash_size
        for s_addr, s_data, label in items:
            s_end = s_addr + len(s_data)
            if s_addr < flash_base or s_end > flash_end:
                raise ValueError(
                    f"Segment {label} [0x{s_addr:08X}, 0x{s_end:08X}) exceeds flash bounds [0x{flash_base:08X}, 0x{flash_end:08X})"
                )

    # Sort and check overlap
    items.sort(key=lambda x: x[0])
    for i in range(1, len(items)):
        prev_addr, prev_data, prev_label = items[i - 1]
        cur_addr, cur_data, cur_label = items[i]
        prev_end = prev_addr + len(prev_data)
        if cur_addr < prev_end:
            raise ValueError(
                f"Address overlap at 0x{cur_addr:08X}: {prev_label} [0x{prev_addr:08X}, 0x{prev_end:08X}) vs {cur_label} [0x{cur_addr:08X}, 0x{cur_addr + len(cur_data):08X})"
            )

    segments = [(a, d) for a, d, _ in items]
    total_bytes = sum(len(d) for _, d in segments)
    min_addr = segments[0][0]
    return segments, total_bytes, min_addr


def render_flat_bin(
    segments: list[tuple[int, bytes]],
    flash_base: int | None = None,
    flash_size: int | None = None,
    fill_byte: int = 0xFF,
) -> bytes:
    if not segments:
        raise ValueError("No segments to render")
    base = flash_base if flash_base is not None else segments[0][0]
    max_end = max(a + len(d) for a, d in segments)
    end = (flash_base + flash_size) if (flash_base is not None and flash_size is not None) else max_end
    if end < max_end or base > segments[0][0]:
        raise ValueError("Segments fall outside flat binary output bounds")
    buf = bytearray([fill_byte] * (end - base))
    for addr, data in segments:
        off = addr - base
        buf[off : off + len(data)] = data
    return bytes(buf)


def run_merge_cli(args, safe_output_fn) -> int:
    cfg = {}
    cfg_path = args.config
    if cfg_path is None and not args.segment and not args.word and os.path.isfile("ecat-merge.json"):
        cfg_path = "ecat-merge.json"
    if cfg_path is not None:
        with open(cfg_path, "r", encoding="utf-8") as f:
            cfg = json.load(f)
        if not isinstance(cfg, dict):
            raise ValueError(f"Config file must be a JSON object: {cfg_path}")

    segment_specs: list[tuple[int | None, str]] = []
    for entry in cfg.get("segments", []):
        if isinstance(entry, dict):
            segment_specs.append((parse_int(entry["addr"]) if "addr" in entry and entry["addr"] is not None else None, str(entry["path"])))
        else:
            segment_specs.append(parse_segment_spec(str(entry)))
    for spec in args.segment or []:
        segment_specs.append(parse_segment_spec(spec))

    word_specs: list[tuple[int, int]] = []
    for entry in cfg.get("words", []):
        if isinstance(entry, dict):
            word_specs.append((parse_int(entry["addr"]), parse_int(entry["value"])))
        else:
            word_specs.append(parse_word_spec(str(entry)))
    for spec in args.word or []:
        word_specs.append(parse_word_spec(spec))

    hex_out = args.hex_out if args.hex_out is not None else cfg.get("hex_out")
    bin_out = args.bin_out if args.bin_out is not None else cfg.get("bin_out")
    if hex_out is None and bin_out is None:
        raise ValueError("At least one of --hex-out or --bin-out is required")

    flash_base = parse_int(args.flash_base) if args.flash_base is not None else (parse_int(cfg["flash_base"]) if cfg.get("flash_base") is not None else None)
    flash_size = parse_int(args.flash_size) if args.flash_size is not None else (parse_int(cfg["flash_size"]) if cfg.get("flash_size") is not None else None)
    fill_byte = parse_int(args.fill) if args.fill is not None else parse_int(cfg.get("fill", 0xFF))
    overwrite = bool(args.overwrite if args.overwrite is not None else cfg.get("overwrite", False))
    big_endian = bool(args.big_endian if args.big_endian is not None else cfg.get("big_endian", False))

    segments, total_bytes, _ = merge_images(
        segment_specs=segment_specs,
        word_specs=word_specs,
        flash_base=flash_base,
        flash_size=flash_size,
        fill_byte=fill_byte,
        big_endian_words=big_endian,
    )

    protected = tuple(p for _, p in segment_specs if p)
    outputs = []
    if hex_out is not None:
        hex_bytes = encode_intel_hex(segments)
        with safe_output_fn(hex_out, overwrite=overwrite, protected_paths=protected) as f:
            f.write(hex_bytes)
        outputs.append(f"{hex_out} (HEX)")

    if bin_out is not None:
        bin_bytes = render_flat_bin(segments, flash_base=flash_base, flash_size=flash_size, fill_byte=fill_byte)
        with safe_output_fn(bin_out, overwrite=overwrite, protected_paths=protected) as f:
            f.write(bin_bytes)
        outputs.append(f"{bin_out} (BIN {len(bin_bytes)} B)")

    n_segs = len(segment_specs)
    n_words = len(word_specs)
    print(f"[ecat-efw] Merged: {', '.join(outputs)} ({n_segs} segment(s), {n_words} word(s), {total_bytes} B data)")
    return 0


def add_merge_subparser(subparsers) -> None:
    merge_p = subparsers.add_parser("merge", help="Merge Bootloader, App, and valid-magic words into HEX/BIN")
    merge_p.add_argument("-c", "--config", default=None, help="Optional JSON config file (auto-loads ./ecat-merge.json if present)")
    merge_p.add_argument("-s", "--segment", action="append", default=None, help="Input segment (<addr>=<path.bin|hex> or <path.hex>); repeatable")
    merge_p.add_argument("-w", "--word", action="append", default=None, help="32-bit word to append (<addr>=<value>); repeatable")
    merge_p.add_argument("--hex-out", default=None, help="Output Intel HEX (.hex) path")
    merge_p.add_argument("--bin-out", default=None, help="Optional flat binary (.bin) output path")
    merge_p.add_argument("--flash-base", default=None, help="Optional flash base address for bounds checking / flat BIN")
    merge_p.add_argument("--flash-size", default=None, help="Optional flash size in bytes for bounds checking / flat BIN")
    merge_p.add_argument("--fill", default=None, help="Unused byte fill for flat BIN (default: 0xFF)")
    merge_p.add_argument("--big-endian", action="store_true", default=None, help="Encode --word values as big-endian (default: little-endian)")
    merge_p.add_argument("--overwrite", action="store_true", default=None, help="Allow overwriting existing regular files")
