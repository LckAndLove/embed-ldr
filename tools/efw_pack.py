#!/usr/bin/env python3
"""
tools/efw_pack.py: EtherCAT .efw 固件容器打包与检查工具 (format v2)

严格遵循 docs/spec/efw-format-v0.2.md 规范：
- 打包模式 (pack): 根据参数与二进制文件生成规范的 148 字节头部 .efw v2 固件容器 (支持可选 Ed25519ph 签名)
- 检查模式 (inspect/info/unpack): 解析 .efw 容器头，校验 Header CRC32、Payload CRC32、可选签名及各字段合法性
- 支持 --foe-packet-size N 尾部 0xFF 空包规避填充 (SII 补 2 字节，其余 1..65535 目标补 1 字节)
- 遵循规范 FoE 文件名编码 (<PROJECT>_<TARGET>_V<M.m.p.b>.efw，支持 MCU/FPGA/SII/EEPROM 与 T0005..TFFFF)
"""

import sys
import os
import argparse
import json
import struct
import binascii
import errno
import stat
import tempfile
from contextlib import contextmanager

try:
    import fw_merge
except ImportError:
    from tools import fw_merge

try:
    from ecat_build_info import BUILD_DATE, VERSION
except ImportError:
    # Source checkouts remain runnable without generated release metadata.
    VERSION = "development"
    BUILD_DATE = "unavailable"


def _check_existing_for_overwrite(path: str, protected_paths=()):
    """Validate an existing destination path before replacing it."""
    try:
        st = os.lstat(path)
    except FileNotFoundError:
        return None
    if stat.S_ISLNK(st.st_mode):
        raise ValueError(f"Refusing symlink target: {path}")
    if not stat.S_ISREG(st.st_mode) or st.st_nlink != 1:
        raise ValueError(f"Refusing non-regular or multi-hardlink target: {path}")
    for protected in protected_paths:
        if os.path.samestat(st, os.stat(protected)):
            raise ValueError(f"Refusing to overwrite input file: {path}")
    return st


def safe_open_for_write(path: str, overwrite: bool = False, protected_paths=()):
    """Open a regular output without truncating protected or linked files."""
    if overwrite and not hasattr(os, 'O_NOFOLLOW') and os.name != 'nt':
        raise ValueError('Safe overwrite is not supported on this platform; choose a new output path')
    flags = (os.O_WRONLY | os.O_CREAT | getattr(os, 'O_NOFOLLOW', 0)
             | getattr(os, 'O_BINARY', 0) | getattr(os, 'O_NONBLOCK', 0))
    if not overwrite:
        flags |= os.O_EXCL
    try:
        fd = os.open(path, flags, 0o644)
    except OSError as e:
        if e.errno == errno.EEXIST:
            raise FileExistsError(f"Target file already exists (use --overwrite to replace): {path}") from e
        if e.errno == errno.ELOOP or (hasattr(errno, 'EMLINK') and e.errno == errno.EMLINK):
            raise ValueError(f"Refusing symlink target: {path}") from e
        raise
    try:
        output = os.fstat(fd)
        if not stat.S_ISREG(output.st_mode):
            raise ValueError('Refusing non-regular output target')
        if overwrite:
            if output.st_nlink > 1:
                raise ValueError('Refusing target with multiple hardlinks')
            for protected in protected_paths:
                source = os.stat(protected)
                if os.path.samestat(output, source):
                    raise ValueError('Refusing to overwrite input file')
            os.ftruncate(fd, 0)
        return os.fdopen(fd, 'wb')
    except BaseException:
        os.close(fd)
        raise


def _remove_created_file(path: str, identity):
    """Best-effort cleanup only if the path still names the file we created."""
    try:
        current = os.lstat(path)
        if stat.S_ISREG(current.st_mode) and os.path.samestat(identity, current):
            os.unlink(path)
    except OSError:
        pass


@contextmanager
def safe_output_for_write(path: str, overwrite: bool = False, protected_paths=()):
    """Write replacements beside the target and publish only after a successful close."""
    if not overwrite:
        stream = safe_open_for_write(path, protected_paths=protected_paths)
        identity = os.fstat(stream.fileno())
        try:
            with stream:
                yield stream
        except BaseException:
            _remove_created_file(path, identity)
            raise
        return
    if not hasattr(os, 'O_NOFOLLOW') and os.name != 'nt':
        raise ValueError('Safe overwrite is not supported on this platform; choose a new output path')

    original = None
    if hasattr(os, 'O_NOFOLLOW'):
        try:
            fd = os.open(path, os.O_WRONLY | os.O_NOFOLLOW | getattr(os, 'O_NONBLOCK', 0))
        except FileNotFoundError:
            pass
        except OSError as e:
            if e.errno == errno.ELOOP or (hasattr(errno, 'EMLINK') and e.errno == errno.EMLINK):
                raise ValueError(f"Refusing symlink target: {path}") from e
            raise
        else:
            try:
                original = os.fstat(fd)
                if not stat.S_ISREG(original.st_mode) or original.st_nlink != 1:
                    raise ValueError('Refusing non-regular or multi-hardlink target')
                for protected in protected_paths:
                    if os.path.samestat(original, os.stat(protected)):
                        raise ValueError('Refusing to overwrite input file')
            finally:
                os.close(fd)
    else:
        original = _check_existing_for_overwrite(path, protected_paths=protected_paths)

    directory = os.path.dirname(os.path.abspath(path))
    temp_fd, temp_path = tempfile.mkstemp(prefix='.ecat-efw-', dir=directory)
    try:
        if original is not None and hasattr(os, 'fchmod'):
            os.fchmod(temp_fd, stat.S_IMODE(original.st_mode))
        with os.fdopen(temp_fd, 'wb') as stream:
            temp_fd = -1
            yield stream
        if original is None:
            # No-clobber publication if another file appeared during the write.
            try:
                os.link(temp_path, path)
                os.unlink(temp_path)
            except OSError as e:
                if e.errno not in (errno.ENOTSUP, errno.EPERM, errno.EACCES, getattr(errno, 'EOPNOTSUPP', -1)):
                    raise
                if os.path.lexists(path):
                    raise FileExistsError(f'Output path appeared during write: {path}') from e
                os.replace(temp_path, path)
        else:
            current = os.lstat(path)
            if stat.S_ISLNK(current.st_mode) or not stat.S_ISREG(current.st_mode) or current.st_nlink != 1 or not os.path.samestat(original, current):
                raise ValueError('Output file changed during write')
            os.replace(temp_path, path)
    finally:
        if temp_fd != -1:
            os.close(temp_fd)
        try:
            os.unlink(temp_path)
        except FileNotFoundError:
            pass


# 格式规范常量
EFW_MAGIC = 0x57464345  # 'ECFW' little-endian
EFW_FORMAT_VERSION = 2
EFW_HEADER_MIN_LEN = 148
EFW_RESERVED_LEN = 20

TARGET_MAP = {
    "MCU": 0x0001,
    "FPGA": 0x0002,
    "SII": 0x0003,
    "EEPROM": 0x0004,
}

TARGET_ID_TO_NAME = {
    0x0001: "MCU",
    0x0002: "FPGA",
    0x0003: "SII",
    0x0004: "EEPROM",
}


def format_target_name(target_id: int) -> str:
    """Encode target ID 1..65535 into canonical name (MCU/FPGA/SII/EEPROM or T0005..TFFFF)."""
    if not isinstance(target_id, int) or isinstance(target_id, bool) or not (1 <= target_id <= 0xFFFF):
        raise ValueError(f"Unsupported target ID: {target_id} (allowed: 1..65535)")
    if target_id in TARGET_ID_TO_NAME:
        return TARGET_ID_TO_NAME[target_id]
    return f"T{target_id:04X}"


def parse_version_str(v_str: str) -> int:
    """Parse version string into uint32 (Major<<24 | Minor<<16 | Patch<<8 | Build)."""
    s = v_str.strip()
    if s.lower().startswith('0x'):
        val = int(s, 16)
        if not (0 <= val <= 0xFFFFFFFF):
            raise ValueError(f'Version exceeds 32-bit range: {v_str}')
        return val
    if s.isascii() and s.isdigit():
        val = int(s, 10)
        if not (0 <= val <= 0xFFFFFFFF):
            raise ValueError(f'Version exceeds 32-bit range: {v_str}')
        return val
    if s.startswith(('v', 'V')):
        s = s[1:]
    parts = s.split('.')
    if len(parts) > 4:
        raise ValueError(f"Version has more than 4 components: {v_str}")
    vals = [int(p) for p in parts]
    while len(vals) < 4:
        vals.append(0)
    for v in vals:
        if v < 0 or v > 255:
            raise ValueError(f"Version component out of 0-255 range: {v}")
    return (vals[0] << 24) | (vals[1] << 16) | (vals[2] << 8) | vals[3]


def format_version_int(val: int) -> str:
    """Format uint32 version as Major.Minor.Patch.Build."""
    return f"{(val >> 24) & 0xFF}.{(val >> 16) & 0xFF}.{(val >> 8) & 0xFF}.{val & 0xFF}"


def parse_target_id(target_arg: str) -> int:
    """Parse canonical target name (MCU/FPGA/SII/EEPROM, T0005..TFFFF) or numeric ID 1..65535."""
    raw = target_arg.strip()
    if raw in TARGET_MAP:
        return TARGET_MAP[raw]
    if len(raw) == 5 and raw[0] == 'T' and all(c in '0123456789ABCDEF' for c in raw[1:]):
        tid = int(raw[1:], 16)
        if 5 <= tid <= 0xFFFF:
            return tid
        raise ValueError(f"Ambiguous target encoding {target_arg} (use MCU/FPGA/SII/EEPROM for 1..4, T0005..TFFFF for 5..65535)")
    if raw.startswith(('0x', '0X')) and len(raw) > 2 and all(c in '0123456789abcdefABCDEF' for c in raw[2:]):
        tid = int(raw, 16)
        if 1 <= tid <= 0xFFFF:
            return tid
        raise ValueError(f"Target ID out of range 1..65535: {target_arg}")
    if raw.isascii() and raw.isdigit():
        tid = int(raw, 10)
        if 1 <= tid <= 0xFFFF:
            return tid
        raise ValueError(f"Target ID out of range 1..65535: {target_arg}")
    raise ValueError(f"Unknown target: {target_arg} (supported: MCU, FPGA, SII, EEPROM, T0005..TFFFF, or 1..65535)")


def crc32_ieee(data: bytes) -> int:
    """Compute IEEE 802.3 CRC32."""
    return binascii.crc32(data) & 0xFFFFFFFF


def _read_key(path: str, expected_len: int, kind: str) -> bytes:
    """Read a raw key or its ASCII hex form without ever printing key material."""
    with open(path, 'rb') as f:
        raw = f.read()
    if len(raw) == expected_len:
        return bytes(raw)
    raw = raw.strip()
    try:
        decoded = bytes.fromhex(raw.decode('ascii'))
    except (UnicodeDecodeError, ValueError):
        decoded = b''
    if len(decoded) != expected_len:
        raise ValueError(f'{kind} must be {expected_len} raw bytes or {expected_len * 2} hex characters')
    return decoded


def _sodium():
    try:
        from nacl import bindings
    except ImportError as exc:
        raise ValueError('Signing requires optional dependency PyNaCl (libsodium)') from exc
    required = ('crypto_sign_seed_keypair', 'crypto_sign_ed25519ph_state',
                'crypto_sign_ed25519ph_update', 'crypto_sign_ed25519ph_final_create',
                'crypto_sign_ed25519ph_final_verify')
    if not all(hasattr(bindings, name) for name in required):
        raise ValueError('Installed PyNaCl/libsodium does not expose Ed25519ph streaming API')
    return bindings


def _key_id(public_key: bytes) -> bytes:
    return __import__('hashlib').sha256(b'ECAT-EFW-KEY-ID-v1\0' + public_key).digest()[:8]


def pack_efw(
    project_id: int,
    hardware_id: int,
    hw_ver_min: int,
    hw_ver_max: int,
    target_id: int,
    fw_version: int,
    min_allow_version: int,
    bin_data: bytes,
    project_name: str = "PROJECT",
    foe_packet_size: int = 0,
    out_path: str = None,
    overwrite: bool = False,
    protected_paths=(),
    signing_key: str = None,
    public_key_out: str = None
) -> str:
    """
    打包 .efw 文件
    """
    if not (0 <= project_id <= 0xFFFFFFFF) or not (0 <= hardware_id <= 0xFFFFFFFF):
        raise ValueError('project_id and hardware_id must be within 0..0xFFFFFFFF')
    if not (0 <= hw_ver_min <= 0xFFFF) or not (0 <= hw_ver_max <= 0xFFFF):
        raise ValueError('Hardware version must be within 0..65535')
    if hw_ver_min > hw_ver_max:
        raise ValueError('hw_ver_min cannot exceed hw_ver_max')
    if not (0 <= fw_version <= 0xFFFFFFFF) or not (0 <= min_allow_version <= 0xFFFFFFFF):
        raise ValueError('fw_version and min_allow_version must be within 0..0xFFFFFFFF')
    if min_allow_version > fw_version:
        raise ValueError('min_allow_version cannot exceed fw_version')
    if not isinstance(target_id, int) or isinstance(target_id, bool) or not (1 <= target_id <= 0xFFFF):
        raise ValueError('Unsupported target ID (allowed range: 1..65535)')
    if len(bin_data) == 0:
        raise ValueError('Firmware payload cannot be empty')
    if foe_packet_size < 0:
        raise ValueError('FoE packet size cannot be negative')
    if public_key_out and not signing_key:
        raise ValueError('--public-key-out requires --signing-key')
    header_length = EFW_HEADER_MIN_LEN
    payload = bytearray(bin_data)

    # FoE 整包规避尾部填充处理 (docs/spec/efw-format-v0.2.md)
    if foe_packet_size > 0:
        total_len = header_length + len(payload)
        if total_len % foe_packet_size == 0:
            # 恰好为整数倍，执行规避填充
            pad_len = 2 if target_id == 0x0003 else 1
            if pad_len % foe_packet_size == 0:
                raise ValueError('Cannot avoid full-packet boundary with allowed padding for this FoE packet size')
            payload.extend(b'\xFF' * pad_len)

    payload_bytes = bytes(payload)
    payload_length = len(payload_bytes)
    payload_crc = crc32_ieee(payload_bytes)

    flags = 0
    reserved = bytes(EFW_RESERVED_LEN)

    # 构造前 60 字节
    header_prefix = struct.pack(
        '<IHHIIHHHHIIII',
        EFW_MAGIC,
        EFW_FORMAT_VERSION,
        header_length,
        project_id,
        hardware_id,
        hw_ver_min,
        hw_ver_max,
        target_id,
        flags,
        fw_version,
        min_allow_version,
        payload_length,
        payload_crc
    ) + reserved

    public_key_bytes = None
    if signing_key:
        seed = bytearray(_read_key(signing_key, 32, 'Ed25519 private seed'))
        try:
            sodium = _sodium()
            public_key_bytes, secret_key = sodium.crypto_sign_seed_keypair(bytes(seed))
            ext = struct.pack('<4sHHHH8s', b'SIG2', 1, 1, 64, 8, _key_id(public_key_bytes))
            signed_prefix = header_prefix + ext
            domain = b'ECAT-EFW-SIG-V2\0'
            state = sodium.crypto_sign_ed25519ph_state()
            for part in (domain, signed_prefix, payload_bytes):
                sodium.crypto_sign_ed25519ph_update(state, part)
            signature = sodium.crypto_sign_ed25519ph_final_create(state, secret_key)
            signed_header = signed_prefix + signature
            header_bytes = signed_header + struct.pack('<I', crc32_ieee(signed_header))
        finally:
            for i in range(len(seed)):
                seed[i] = 0
    else:
        ext = struct.pack('<4sHHHH8s', b'SIG2', 1, 0, 0, 0, bytes(8))
        unsigned_header = header_prefix + ext + bytes(64)
        header_bytes = unsigned_header + struct.pack('<I', crc32_ieee(unsigned_header))

    efw_data = header_bytes + payload_bytes

    if not out_path:
        if not project_name or project_name in ('.', '..') or any(c in project_name for c in ('/', '\\', '\0')):
            raise ValueError('project_name cannot be empty or contain path separators')
        target_name = format_target_name(target_id)
        ver_str = format_version_int(fw_version)
        out_path = f"{project_name}_{target_name}_V{ver_str}.efw"
        if len(os.fsencode(out_path)) > 31:
            raise ValueError('Generated FoE filename exceeds 31 bytes; shorten project_name')

    if public_key_out and os.path.normcase(os.path.realpath(os.path.abspath(public_key_out))) == \
            os.path.normcase(os.path.realpath(os.path.abspath(out_path))):
        raise ValueError('--public-key-out and firmware output path cannot point to the same file')
    if public_key_out:
        if os.path.lexists(public_key_out):
            raise FileExistsError(f'Refusing to overwrite existing public key output path: {public_key_out}')

    package_protected = tuple(
        p for p in protected_paths
        if not public_key_out or os.path.normcase(os.path.abspath(p)) !=
        os.path.normcase(os.path.abspath(public_key_out))
    )
    key_identity = None
    if public_key_out:
        key_protected = tuple(p for p in (protected_paths) if p and
                              os.path.normcase(os.path.abspath(p)) !=
                              os.path.normcase(os.path.abspath(public_key_out)))
        # Create the optional public key first. If it cannot be written, the
        # firmware output (including an existing --overwrite target) is untouched.
        key_file = safe_open_for_write(public_key_out, protected_paths=key_protected)
        key_identity = os.fstat(key_file.fileno())
        try:
            with key_file:
                key_file.write(public_key_bytes)
        except BaseException:
            _remove_created_file(public_key_out, key_identity)
            raise

    try:
        with safe_output_for_write(out_path, overwrite=overwrite, protected_paths=package_protected) as f:
            f.write(efw_data)
    except BaseException:
        if key_identity is not None:
            _remove_created_file(public_key_out, key_identity)
        raise

    return out_path


def inspect_efw(efw_path: str, extract_bin: str = None, overwrite: bool = False,
                summary: bool = False, public_key_path: str = None) -> bool:
    """
    解析并验证 .efw 文件
    """
    if not os.path.exists(efw_path):
        print(f"Error: file not found: {efw_path}", file=sys.stderr)
        return False

    with open(efw_path, 'rb') as f:
        data = f.read()

    file_size = len(data)
    if file_size < 8:
        print(f"Error: file too small: {file_size} bytes", file=sys.stderr)
        return False

    magic, format_version, header_length = struct.unpack_from('<IHH', data, 0)
    if magic != EFW_MAGIC:
        print(f"Error: magic mismatch: expected 0x{EFW_MAGIC:08X}, got 0x{magic:08X}", file=sys.stderr)
        return False
    if format_version != EFW_FORMAT_VERSION:
        print(f"Error: unsupported format version: {format_version}", file=sys.stderr)
        return False
    expected_header_len = EFW_HEADER_MIN_LEN
    if header_length != expected_header_len:
        print(f"Error: EFW v{format_version} header length must be {expected_header_len} bytes", file=sys.stderr)
        return False
    if (header_length % 4) != 0:
        print(f"Error: invalid header length: {header_length}", file=sys.stderr)
        return False
    if file_size < header_length:
        print(f"Error: file size smaller than declared header length {header_length} bytes", file=sys.stderr)
        return False

    # Header CRC check (covers 0 to header_length - 4)
    expected_header_crc = struct.unpack_from('<I', data, header_length - 4)[0]
    calc_header_crc = crc32_ieee(data[:header_length - 4])
    if calc_header_crc != expected_header_crc:
        print(f"Error: Header CRC32 mismatch: expected 0x{expected_header_crc:08X}, got 0x{calc_header_crc:08X}", file=sys.stderr)
        return False

    # Parse metadata
    (
        project_id,
        hardware_id,
        hw_ver_min,
        hw_ver_max,
        target_id,
        flags,
        fw_version,
        min_allow_version,
        payload_length,
        payload_crc
    ) = struct.unpack_from('<IIHHHHIIII', data, 8)

    reserved = data[40:60]
    if any(b != 0 for b in reserved):
        print("Error: reserved header bytes are non-zero", file=sys.stderr)
        return False
    if flags != 0:
        print(f"Error: non-zero flags: 0x{flags:04X}", file=sys.stderr)
        return False

    ext_magic, ext_version, algorithm, sig_len, key_id_len = struct.unpack_from('<4sHHHH', data, 60)
    if ext_magic != b'SIG2' or ext_version != 1 or algorithm not in (0, 1):
        print('Error: unsupported signature extension format or algorithm', file=sys.stderr)
        return False
    if ((algorithm == 0 and (sig_len != 0 or key_id_len != 0 or any(data[72:144]))) or
            (algorithm == 1 and (sig_len != 64 or key_id_len != 8))):
        print('Error: invalid signature extension length or non-zero unused fields', file=sys.stderr)
        return False
    is_signed = algorithm == 1
    public_key = None
    signature_valid = False
    if is_signed:
        if public_key_path:
            public_key = _read_key(public_key_path, 32, 'Ed25519 public key')
            key_id = data[72:80]
            if _key_id(public_key) != key_id:
                print('Error: public key Key ID does not match firmware', file=sys.stderr)
                return False

    if hw_ver_min > hw_ver_max or min_allow_version > fw_version:
        print('Error: invalid hardware or firmware version range', file=sys.stderr)
        return False
    if not (1 <= target_id <= 0xFFFF):
        print(f'Error: unsupported target ID: {target_id}', file=sys.stderr)
        return False
    if payload_length == 0:
        print('Error: firmware payload cannot be empty', file=sys.stderr)
        return False

    # Total size check
    expected_total = header_length + payload_length
    if file_size != expected_total:
        print(f"Error: total file size mismatch: expected {expected_total} B, got {file_size} B", file=sys.stderr)
        return False

    payload = data[header_length:]
    calc_payload_crc = crc32_ieee(payload)
    if calc_payload_crc != payload_crc:
        print(f"Error: Payload CRC32 mismatch: expected 0x{payload_crc:08X}, got 0x{calc_payload_crc:08X}", file=sys.stderr)
        return False

    if is_signed and public_key is not None:
        sodium = _sodium()
        state = sodium.crypto_sign_ed25519ph_state()
        for part in (b'ECAT-EFW-SIG-V2\0', data[:80], payload):
            sodium.crypto_sign_ed25519ph_update(state, part)
        try:
            sodium.crypto_sign_ed25519ph_final_verify(state, data[80:144], public_key)
        except Exception:
            print('Error: Ed25519ph signature verification failed', file=sys.stderr)
            return False
        signature_valid = True
    elif public_key_path and not is_signed:
        print('Error: public key provided for unsigned firmware', file=sys.stderr)
        return False

    target_name = format_target_name(target_id)
    sig_status = 'Ed25519ph verified' if signature_valid else ('Present (unverified)' if is_signed else 'Unsigned')

    if summary:
        print("EFW package valid (structure and CRC passed; device compatibility not verified)")
        print(f"  Format Version:    {format_version}")
        print(f"  Signature:         {sig_status}")
        print(f"  Key ID:            {data[72:80].hex() if is_signed else 'None'}")
        print(f"  Firmware Version:  V{format_version_int(fw_version)}")
        print(f"  Project ID:        0x{project_id:08X}")
        print(f"  Hardware ID:       0x{hardware_id:08X}")
        print(f"  Hardware Range:    [{hw_ver_min}, {hw_ver_max}]")
        print(f"  Target:            {target_name} (0x{target_id:04X})")
        print(f"  Min Allow Version: V{format_version_int(min_allow_version)}")
        print(f"  Payload Size:      {payload_length} B")
        print("  Header CRC32:      PASS")
        print("  Payload CRC32:     PASS")
        print("  Package Date:      not provided")
    else:
        print("=== .efw structure, metadata and CRC passed (device compatibility not verified) ===")
        print(f"  File Path:         {efw_path}")
        print(f"  Total Size:        {file_size} B")
        print(f"  Header Length:     {header_length} B")
        print(f"  Signature:         {sig_status}")
        print(f"  Key ID:            {data[72:80].hex() if is_signed else 'None'}")
        print(f"  Header CRC32:      0x{expected_header_crc:08X} (PASS)")
        print(f"  Project ID:        0x{project_id:08X}")
        print(f"  Hardware ID:       0x{hardware_id:08X}")
        print(f"  Hardware Range:    [{hw_ver_min}, {hw_ver_max}]")
        print(f"  Target:            {target_id} ({target_name})")
        print(f"  Firmware Version:  0x{fw_version:08X} (V{format_version_int(fw_version)})")
        print(f"  Min Allow Version: 0x{min_allow_version:08X} (V{format_version_int(min_allow_version)})")
        print(f"  Payload Size:      {payload_length} B")
        print(f"  Payload CRC32:     0x{payload_crc:08X} (PASS)")

    if extract_bin:
        protected = tuple(path for path in (efw_path, public_key_path) if path)
        with safe_output_for_write(extract_bin, overwrite=overwrite, protected_paths=protected) as f:
            f.write(payload)
        print(f"  Extracted Payload: {extract_bin}")

    return True


def _load_pack_config(config_path: str | None) -> dict:
    """Load optional JSON configuration for pack metadata."""
    chosen = config_path
    if chosen is None and os.path.isfile("ecat-efw.json"):
        chosen = "ecat-efw.json"
    if chosen is None:
        return {}
    with open(chosen, "r", encoding="utf-8") as f:
        cfg = json.load(f)
    if not isinstance(cfg, dict):
        raise ValueError(f"Config file must be a JSON object: {chosen}")
    return cfg


def main():
    parser = argparse.ArgumentParser(description="EtherCAT .efw firmware container CLI")
    parser.add_argument(
        "--version", action="version",
        version=f"ecat-efw {VERSION} (built {BUILD_DATE})",
        help="Show tool version and build date and exit",
    )
    subparsers = parser.add_subparsers(dest="command")

    # pack subcommand
    pack_p = subparsers.add_parser("pack", help="Pack a binary image into an .efw container")
    pack_p.add_argument("-c", "--config", default=None, help="Optional JSON config file (auto-loads ./ecat-efw.json if present)")
    pack_p.add_argument("-i", "--bin", default=None, help="Input raw firmware binary (.bin)")
    pack_p.add_argument("-p", "--project-id", default=None, help="Project numeric ID (e.g. 0x10010001)")
    pack_p.add_argument("-n", "--project-name", default=None, help="Project name prefix (default: PROJECT)")
    pack_p.add_argument("-d", "--hardware-id", default=None, help="Hardware board ID (e.g. 0x00000001)")
    pack_p.add_argument("--hw-ver-min", type=int, default=None, help="Minimum supported hardware version (default: 1)")
    pack_p.add_argument("--hw-ver-max", type=int, default=None, help="Maximum supported hardware version (default: 1)")
    pack_p.add_argument("-t", "--target", default=None, help="Target (MCU, FPGA, SII, EEPROM, T0005..TFFFF, or 1..65535)")
    pack_p.add_argument("-v", "--fw-version", default=None, help="Firmware version (e.g. 1.2.3.4 or 0x01020304)")
    pack_p.add_argument("--min-allow-version", default=None, help="Anti-rollback minimum allowed version (default: 0)")
    pack_p.add_argument("--foe-packet-size", type=int, default=None, help="FoE packet size (e.g. 512) for zero-packet padding")
    pack_p.add_argument("--out", "-o", default=None, help="Output .efw file path (default: canonical filename)")
    pack_p.add_argument("--overwrite", action="store_true", default=None, help="Allow overwriting an existing regular file")
    pack_p.add_argument("--signing-key", default=None, help="Optional 32-byte Ed25519 private seed file (raw or 64-char hex)")
    pack_p.add_argument("--public-key-out", default=None, help="Optional 32-byte Ed25519 public key output path")

    # inspect / unpack subcommands
    inspect_p = subparsers.add_parser("inspect", help="Verify and print .efw container metadata")
    inspect_p.add_argument("efw_file", help="Path to .efw file")
    inspect_p.add_argument("--extract-bin", default=None, help="Extract payload to output binary file")
    inspect_p.add_argument("--overwrite", action="store_true", default=False, help="Allow overwriting an existing extracted file")
    inspect_p.add_argument("--public-key", default=None, help="Optional 32-byte Ed25519 public key file for signature check")

    unpack_p = subparsers.add_parser("unpack", help="Unpack an .efw file (alias for inspect)")
    unpack_p.add_argument("efw_file", help="Path to .efw file")
    unpack_p.add_argument("--extract-bin", default=None, help="Extract payload to output binary file")
    unpack_p.add_argument("--overwrite", action="store_true", default=False, help="Allow overwriting an existing extracted file")
    unpack_p.add_argument("--public-key", default=None, help="Optional 32-byte Ed25519 public key file for signature check")

    info_p = subparsers.add_parser("info", help="Show summary and verify an .efw firmware package")
    info_p.add_argument("efw_file", help="Path to firmware package")
    info_p.add_argument("--public-key", default=None, help="Optional 32-byte Ed25519 public key file for signature check")

    fw_merge.add_merge_subparser(subparsers)

    args = parser.parse_args()

    if args.command == "pack":
        cfg = _load_pack_config(args.config)
        bin_path = args.bin if args.bin is not None else cfg.get("bin")
        project_id_raw = args.project_id if args.project_id is not None else cfg.get("project_id")
        hardware_id_raw = args.hardware_id if args.hardware_id is not None else cfg.get("hardware_id")
        target_raw = args.target if args.target is not None else cfg.get("target")
        fw_ver_raw = args.fw_version if args.fw_version is not None else cfg.get("fw_version")

        missing = [name for name, val in (
            ("--bin", bin_path),
            ("--project-id", project_id_raw),
            ("--hardware-id", hardware_id_raw),
            ("--target", target_raw),
            ("--fw-version", fw_ver_raw),
        ) if val is None]
        if missing:
            raise ValueError(f"Missing required argument(s): {', '.join(missing)}")

        project_name = args.project_name if args.project_name is not None else str(cfg.get("project_name", "PROJECT"))
        hw_ver_default = cfg.get("hw_ver", 1)
        hw_ver_min = int(args.hw_ver_min if args.hw_ver_min is not None else cfg.get("hw_ver_min", hw_ver_default))
        hw_ver_max = int(args.hw_ver_max if args.hw_ver_max is not None else cfg.get("hw_ver_max", hw_ver_default))
        min_allow_raw = args.min_allow_version if args.min_allow_version is not None else str(cfg.get("min_allow_version", "0"))
        foe_pkt_size = int(args.foe_packet_size if args.foe_packet_size is not None else cfg.get("foe_packet_size", 0))
        out_path = args.out if args.out is not None else cfg.get("out")
        overwrite = bool(args.overwrite if args.overwrite is not None else cfg.get("overwrite", False))
        signing_key = args.signing_key if args.signing_key is not None else cfg.get("signing_key")
        public_key_out = args.public_key_out if args.public_key_out is not None else cfg.get("public_key_out")

        if public_key_out and not signing_key:
            raise ValueError('--public-key-out requires --signing-key')
        if public_key_out and out_path and os.path.normcase(os.path.abspath(public_key_out)) == \
                os.path.normcase(os.path.abspath(out_path)):
            raise ValueError('--public-key-out and firmware output path cannot be identical')
        with open(bin_path, 'rb') as f:
            bin_data = f.read()

        p_id = int(str(project_id_raw), 0)
        h_id = int(str(hardware_id_raw), 0)
        t_id = parse_target_id(str(target_raw))
        fw_ver = parse_version_str(str(fw_ver_raw))
        min_ver = parse_version_str(str(min_allow_raw))

        out_file = pack_efw(
            project_id=p_id,
            hardware_id=h_id,
            hw_ver_min=hw_ver_min,
            hw_ver_max=hw_ver_max,
            target_id=t_id,
            fw_version=fw_ver,
            min_allow_version=min_ver,
            bin_data=bin_data,
            project_name=project_name,
            foe_packet_size=foe_pkt_size,
            out_path=out_path,
            overwrite=overwrite,
            protected_paths=tuple(p for p in (bin_path, signing_key) if p),
            signing_key=signing_key,
            public_key_out=public_key_out
        )
        out_size = os.path.getsize(out_file)
        print(f"[ecat-efw] Packed: {out_file} ({out_size} B)")

    elif args.command in ("inspect", "unpack"):
        ok = inspect_efw(args.efw_file, extract_bin=args.extract_bin, overwrite=args.overwrite,
                         public_key_path=args.public_key)
        sys.exit(0 if ok else 1)
    elif args.command == "info":
        sys.exit(0 if inspect_efw(args.efw_file, summary=True, public_key_path=args.public_key) else 1)
    elif args.command == "merge":
        sys.exit(fw_merge.run_merge_cli(args, safe_output_for_write))
    else:
        parser.print_help()
        sys.exit(1)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, struct.error) as exc:
        print(f"Error: {exc}", file=sys.stderr)
        sys.exit(1)
