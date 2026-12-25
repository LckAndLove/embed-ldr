#!/usr/bin/env python3
"""
tools/esi2sii.py: EtherCAT ESI XML -> SII EEPROM 二进制镜像与 C 头文件生成工具

遵循 ETG.2010 / ETG.1000.6 SII EEPROM 规范：
- 解析标准 EtherCATInfo ESI XML，支持多 Device 选择与 Eeprom/ByteSize 自动识别/覆盖
- 编码 SII 头区 (0x0000..0x007F)：ConfigData (0x0000..0x000D) + CRC-8 (0x000E)、
  VendorID/ProductCode/RevisionNo/SerialNo、BootStrap/Standard 邮箱、MailboxProtocol、
  Word 0x003E (EEPROM Size in Kbit - 1) 与 Word 0x003F (Version = 1)
- 从 0x0080 编码类别链：Strings (0x000A)、General (0x001E)、FMMU (0x0028)、
  SyncM (0x0029)、TxPDO (0x0032)、RxPDO (0x0033)、DC (0x003C) 及 0xFFFF 结束标记
- 未用区域按规范填充 0xFF (EEPROM 擦除态默认值)
- 支持 --bin-out、--c-header-out (含 static const uint8_t g_ecat_sii_image[<size>])
- 支持 --if-newer / 按内容幂等写入，内容未变时不修改时间戳，避免触发 Keil/CMake 无意义重编译
- 支持 --compare-bin 按偏移对比生成镜像与实板/TwinCAT 读出的参考 SII BIN
"""

from __future__ import annotations

import argparse
import os
import re
import struct
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path

try:
    from ecat_build_info import BUILD_DATE, VERSION
except ImportError:
    VERSION = "development"
    BUILD_DATE = "unavailable"

SII_HEADER_BYTES = 0x0080
SII_VERSION = 1
SII_UNUSED_FILL = 0xFF

CAT_STRINGS = 0x000A
CAT_GENERAL = 0x001E
CAT_FMMU = 0x0028
CAT_SYNCM = 0x0029
CAT_TXPDO = 0x0032
CAT_RXPDO = 0x0033
CAT_DC = 0x003C
CAT_END = 0xFFFF

# ETG CoE base data type codes (commonly used in ESI DataType elements)
COE_DATATYPE_MAP = {
    "BOOL": 0x0001,
    "SINT": 0x0002,
    "INT": 0x0003,
    "DINT": 0x0004,
    "USINT": 0x0005,
    "UINT": 0x0006,
    "UDINT": 0x0007,
    "REAL": 0x0008,
    "STRING": 0x0009,
    "OCTET_STRING": 0x000A,
    "UNICODE_STRING": 0x000B,
    "LREAL": 0x0011,
    "INT8": 0x0002,
    "INT16": 0x0003,
    "INT32": 0x0004,
    "UINT8": 0x0005,
    "UINT16": 0x0006,
    "UINT32": 0x0007,
    "BIT1": 0x0030,
    "BIT2": 0x0031,
    "BIT3": 0x0032,
    "BIT4": 0x0033,
    "BIT5": 0x0034,
    "BIT6": 0x0035,
    "BIT7": 0x0036,
    "BIT8": 0x0037,
}

PHY_CODE_MAP = {
    "": 0,
    "NONE": 0,
    "MII": 1,
    "EBUS": 3,
    "LVDS": 3,
    "FX": 4,
    "100BASE-FX": 4,
    "100BASE-TX": 1,
}


def strip_ns(tag: str) -> str:
    if "}" in tag:
        return tag.split("}", 1)[1]
    return tag


def find_child(elem: ET.Element | None, name: str) -> ET.Element | None:
    if elem is None:
        return None
    for child in elem:
        if strip_ns(child.tag) == name:
            return child
    return None


def find_children(elem: ET.Element | None, name: str) -> list[ET.Element]:
    if elem is None:
        return []
    return [child for child in elem if strip_ns(child.tag) == name]


def child_text(elem: ET.Element | None, name: str, default: str = "") -> str:
    c = find_child(elem, name)
    if c is None or c.text is None:
        return default
    return c.text.strip()


def parse_etg_int(val: str | None, default: int = 0) -> int:
    if val is None:
        return default
    s = val.strip()
    if not s:
        return default
    if s.startswith("#x") or s.startswith("#X"):
        return int(s[2:], 16)
    if s.startswith("0x") or s.startswith("0X"):
        return int(s, 16)
    if s.startswith("#b") or s.startswith("#B"):
        return int(s[2:], 2)
    return int(s, 0)


def parse_bool_attr(elem: ET.Element | None, attr: str, default: bool = False) -> bool:
    if elem is None:
        return default
    raw = elem.attrib.get(attr)
    if raw is None:
        return default
    return raw.strip().lower() in ("1", "true", "yes")


def parse_hex_bytes(hex_str: str) -> bytes:
    cleaned = re.sub(r"[^0-9a-fA-F]", "", hex_str)
    if len(cleaned) % 2 != 0:
        raise ValueError(f"ConfigData hex 长度必须为偶数字节，当前长度 {len(cleaned)}")
    return bytes.fromhex(cleaned)


def sii_crc8(data14: bytes) -> int:
    """ETG.2010 SII ConfigData CRC-8: poly=0x07, init=0xFF, no reflect, no xorout."""
    if len(data14) != 14:
        raise ValueError(f"CRC-8 输入必须为 14 字节，实际 {len(data14)} 字节")
    crc = 0xFF
    for byte in data14:
        crc ^= byte
        for _ in range(8):
            if crc & 0x80:
                crc = ((crc << 1) ^ 0x07) & 0xFF
            else:
                crc = (crc << 1) & 0xFF
    return crc


class StringTable:
    """1-based SII Strings category (0x000A) builder."""

    def __init__(self) -> None:
        self._strings: list[str] = []
        self._index: dict[str, int] = {}

    def add(self, text: str | None) -> int:
        if not text:
            return 0
        if text in self._index:
            return self._index[text]
        if len(self._strings) >= 255:
            raise ValueError("SII Strings 类别最多支持 255 条字符串")
        self._strings.append(text)
        idx = len(self._strings)
        self._index[text] = idx
        return idx

    def encode(self) -> bytes:
        buf = bytearray([len(self._strings)])
        for s in self._strings:
            raw = s.encode("utf-8")
            if len(raw) > 255:
                raise ValueError(f"SII 字符串长度超过 255 字节: {s[:32]}...")
            buf.append(len(raw))
            buf.extend(raw)
        if len(buf) % 2 != 0:
            buf.append(SII_UNUSED_FILL)
        return bytes(buf)


def select_device(root: ET.Element, device_selector: str | None) -> tuple[ET.Element, ET.Element]:
    vendor_el = find_child(root, "Vendor")
    if vendor_el is None:
        raise ValueError("ESI XML 缺少 <Vendor> 节点")
    descriptions = find_child(root, "Descriptions")
    devices_el = find_child(descriptions, "Devices") if descriptions is not None else None
    devices = find_children(devices_el, "Device")
    if not devices:
        raise ValueError("ESI XML 缺少 <Descriptions>/<Devices>/<Device> 节点")

    if device_selector is None:
        if len(devices) > 1:
            names = [child_text(d, "Name") or child_text(d, "Type") or f"#{i}" for i, d in enumerate(devices)]
            raise ValueError(f"ESI 包含多个 Device ({', '.join(names)})，请通过 --device <名称或序号> 明确指定")
        return vendor_el, devices[0]

    # Match by 0-based index if numeric
    if device_selector.isdigit():
        idx = int(device_selector)
        if 0 <= idx < len(devices):
            return vendor_el, devices[idx]
        raise ValueError(f"Device 序号越界: {idx} (共 {len(devices)} 个)")

    for d in devices:
        type_el = find_child(d, "Type")
        type_name = type_el.text.strip() if (type_el is not None and type_el.text) else ""
        if child_text(d, "Name") == device_selector or type_name == device_selector:
            return vendor_el, d

    raise ValueError(f"未找到匹配的 Device: {device_selector}")


def parse_mailbox_pair(mbx_elem: ET.Element | None, sub_name: str) -> tuple[int, int, int, int]:
    sub = find_child(mbx_elem, sub_name)
    if sub is None:
        return 0, 0, 0, 0

    # Support both attributes and child <Recv>/<Send> elements
    recv_el = find_child(sub, "Recv")
    send_el = find_child(sub, "Send")
    if recv_el is not None or send_el is not None:
        r_start = parse_etg_int(child_text(recv_el, "Start", "0"))
        r_len = parse_etg_int(child_text(recv_el, "Length", "0"))
        s_start = parse_etg_int(child_text(send_el, "Start", "0"))
        s_len = parse_etg_int(child_text(send_el, "Length", "0"))
        return r_start, r_len, s_start, s_len

    r_start = parse_etg_int(sub.attrib.get("RecvStart") or child_text(sub, "RecvStart", "0"))
    r_len = parse_etg_int(sub.attrib.get("RecvLength") or child_text(sub, "RecvLength", "0"))
    s_start = parse_etg_int(sub.attrib.get("SendStart") or child_text(sub, "SendStart", "0"))
    s_len = parse_etg_int(sub.attrib.get("SendLength") or child_text(sub, "SendLength", "0"))
    return r_start, r_len, s_start, s_len


def encode_category(cat_type: int, payload: bytes) -> bytes:
    if len(payload) % 2 != 0:
        raise ValueError(f"Category 0x{cat_type:04X} 长度必须为 2 字节对齐，实际 {len(payload)}")
    return struct.pack("<HH", cat_type, len(payload) // 2) + payload


def encode_general_category(device: ET.Element, strings: StringTable) -> bytes:
    # Match TwinCAT string table ordering: Device Name -> GroupType -> Type/Order
    name_idx = strings.add(child_text(device, "Name"))
    group_idx = strings.add(child_text(device, "GroupType"))
    img_idx = 0
    type_el = find_child(device, "Type")
    order_str = type_el.text.strip() if (type_el is not None and type_el.text) else ""
    order_idx = strings.add(order_str)

    mbx_el = find_child(device, "Mailbox")
    coe_el = find_child(mbx_el, "CoE")
    coe_details = 0
    if coe_el is not None:
        coe_details |= 0x01  # SDO support
        if parse_bool_attr(coe_el, "SdoInfo", False):
            coe_details |= 0x02
        if parse_bool_attr(coe_el, "PdoAssign", False):
            coe_details |= 0x04
        if parse_bool_attr(coe_el, "PdoConfig", False):
            coe_details |= 0x08
        if parse_bool_attr(coe_el, "PdoUpload", False):
            coe_details |= 0x10
        if parse_bool_attr(coe_el, "CompleteAccess", False):
            coe_details |= 0x20

    foe_details = 0x01 if find_child(mbx_el, "FoE") is not None else 0x00
    eoe_details = 0x01 if find_child(mbx_el, "EoE") is not None else 0x00
    soe_channels = 1 if find_child(mbx_el, "SoE") is not None else 0
    ds402_channels = 0
    sysman_class = 0
    flags = 0x01  # EnableSafeOp default

    current_ebus = parse_etg_int(child_text(device, "CurrentOnEBus", "0"))
    physics = child_text(device, "Physics", "").upper()
    phy_word = 0
    for port_idx, ch in enumerate(physics[:4]):
        code = {"Y": 1, "H": 1, "K": 3, "E": 3, "F": 4}.get(ch, 0)
        phy_word |= (code & 0x0F) << (port_idx * 4)

    payload = struct.pack(
        "<BBBBBBBBBBBBhHH",
        group_idx,
        img_idx,
        order_idx,
        name_idx,
        0,  # reserved
        coe_details,
        foe_details,
        eoe_details,
        soe_channels,
        ds402_channels,
        sysman_class,
        flags,
        current_ebus,
        0,  # reserved
        phy_word,
    )
    return payload.ljust(32, b"\x00")


def encode_fmmu_category(device: ET.Element) -> bytes:
    fmmus = find_children(device, "Fmmu")
    if not fmmus:
        return b""
    mapping = {"UNSPECIFIED": 0, "UNUSED": 0, "OUTPUTS": 1, "INPUTS": 2, "MBOXSTATE": 3}
    buf = bytearray()
    for f in fmmus:
        txt = (f.text or "").strip().upper()
        buf.append(mapping.get(txt, 0))
    if len(buf) % 2 != 0:
        buf.append(0x00)
    return bytes(buf)


def encode_syncm_category(device: ET.Element) -> bytes:
    sms = find_children(device, "Sm")
    if not sms:
        return b""
    sm_type_map = {"MBOXOUT": 1, "MBOXIN": 2, "OUTPUTS": 3, "INPUTS": 4}
    buf = bytearray()
    for sm in sms:
        start_addr = parse_etg_int(sm.attrib.get("StartAddress"))
        default_size = parse_etg_int(sm.attrib.get("DefaultSize"))
        ctrl = parse_etg_int(sm.attrib.get("ControlByte"))
        enable = 1 if parse_bool_attr(sm, "Enable", True) else 0
        sm_type = sm_type_map.get((sm.text or "").strip().upper(), 0)
        buf.extend(struct.pack("<HHBBBB", start_addr, default_size, ctrl, 0, enable, sm_type))
    return bytes(buf)


def encode_pdo_category(device: ET.Element, tag_name: str, strings: StringTable) -> bytes:
    pdos = find_children(device, tag_name)
    if not pdos:
        return b""
    buf = bytearray()
    for pdo in pdos:
        pdo_idx = parse_etg_int(child_text(pdo, "Index"))
        entries = find_children(pdo, "Entry")
        sm_attr = pdo.attrib.get("Sm")
        sm_idx = parse_etg_int(sm_attr) if sm_attr is not None else 0xFF
        dc_sync = 0
        name_idx = strings.add(child_text(pdo, "Name"))
        flags = 0
        if parse_bool_attr(pdo, "Fixed", False):
            flags |= 0x0001
        if parse_bool_attr(pdo, "Mandatory", False):
            flags |= 0x0002
        if parse_bool_attr(pdo, "Virtual", False):
            flags |= 0x0004
        buf.extend(struct.pack("<HBBBBH", pdo_idx, len(entries), sm_idx, dc_sync, name_idx, flags))

        for entry in entries:
            e_idx = parse_etg_int(child_text(entry, "Index"))
            e_sub = parse_etg_int(child_text(entry, "SubIndex", "0"))
            e_name_idx = strings.add(child_text(entry, "Name"))
            dt_str = child_text(entry, "DataType", "USINT").upper()
            dt_code = COE_DATATYPE_MAP.get(dt_str, 0)
            bit_len = parse_etg_int(child_text(entry, "BitLen", "8"))
            e_flags = 0
            buf.extend(struct.pack("<HBBBBH", e_idx, e_sub, e_name_idx, dt_code, bit_len, e_flags))
    return bytes(buf)


def encode_dc_category(device: ET.Element, strings: StringTable) -> bytes:
    dc_el = find_child(device, "Dc")
    if dc_el is None:
        return b""
    opmodes = find_children(dc_el, "OpMode")
    if not opmodes:
        return b""
    buf = bytearray()
    for mode in opmodes:
        name_idx = strings.add(child_text(mode, "Name"))
        desc_idx = strings.add(child_text(mode, "Desc"))
        assign_activate = parse_etg_int(child_text(mode, "AssignActivate", "0"))

        c0_el = find_child(mode, "CycleTimeSync0")
        c0_val = parse_etg_int(c0_el.text if c0_el is not None else "0")
        c0_factor = parse_etg_int(c0_el.attrib.get("Factor") if c0_el is not None else None, 0)

        s0_val = parse_etg_int(child_text(mode, "ShiftTimeSync0", "0"))

        c1_el = find_child(mode, "CycleTimeSync1")
        c1_factor = parse_etg_int(c1_el.attrib.get("Factor") if c1_el is not None else None, 0)
        s1_val = parse_etg_int(child_text(mode, "ShiftTimeSync1", "0"))

        buf.extend(
            struct.pack(
                "<IiihHhBB4s",
                c0_val,
                s0_val,
                s1_val,
                c1_factor,
                assign_activate,
                c0_factor,
                name_idx,
                desc_idx,
                b"\x00\x00\x00\x00",
            )
        )
    return bytes(buf)


def build_sii_image(
    esi_path: Path,
    device_selector: str | None = None,
    eeprom_size_override: int | None = None,
    serial_no: int = 0,
) -> tuple[bytes, dict]:
    tree = ET.parse(esi_path)
    root = tree.getroot()
    vendor_el, device_el = select_device(root, device_selector)

    eeprom_el = find_child(device_el, "Eeprom")
    if eeprom_el is None:
        raise ValueError("所选 Device 缺少 <Eeprom> 节点")

    byte_size = eeprom_size_override
    if byte_size is None:
        byte_size = parse_etg_int(child_text(eeprom_el, "ByteSize"))
    if byte_size <= SII_HEADER_BYTES or byte_size % 128 != 0:
        raise ValueError(f"EEPROM ByteSize 必须大于 {SII_HEADER_BYTES} 且为 128 字节 (1 Kbit) 的整数倍，当前: {byte_size}")

    config_data_hex = child_text(eeprom_el, "ConfigData")
    config_data = parse_hex_bytes(config_data_hex)
    if len(config_data) < 14:
        raise ValueError(f"<Eeprom>/<ConfigData> 至少需要 14 字节，当前 {len(config_data)} 字节")
    config14 = config_data[:14]
    crc8 = sii_crc8(config14)

    vendor_id = parse_etg_int(child_text(vendor_el, "Id"))
    type_el = find_child(device_el, "Type")
    if type_el is None:
        raise ValueError("所选 Device 缺少 <Type> 节点")
    product_code = parse_etg_int(type_el.attrib.get("ProductCode"))
    revision_no = parse_etg_int(type_el.attrib.get("RevisionNo"))

    mbx_el = find_child(device_el, "Mailbox")
    eeprom_bootstrap_hex = child_text(eeprom_el, "BootStrap")
    bootstrap_raw: bytes | None = None
    if eeprom_bootstrap_hex:
        bootstrap_raw = parse_hex_bytes(eeprom_bootstrap_hex)
        if len(bootstrap_raw) != 8:
            raise ValueError(f"<Eeprom>/<BootStrap> 必须为 8 字节 (16 hex 字符)，当前 {len(bootstrap_raw)} 字节")
    else:
        boot_rx_off, boot_rx_len, boot_tx_off, boot_tx_len = parse_mailbox_pair(mbx_el, "BootStrap")

    std_rx_off, std_rx_len, std_tx_off, std_tx_len = parse_mailbox_pair(mbx_el, "Standard")
    if std_rx_off == 0 and std_rx_len == 0:
        # Some ESI files put Standard mailbox directly on <Sm> without <Standard> wrapper
        for sm in find_children(device_el, "Sm"):
            sm_type = (sm.text or "").strip().upper()
            if sm_type == "MBOXOUT" and std_rx_off == 0:
                std_rx_off = parse_etg_int(sm.attrib.get("StartAddress"))
                std_rx_len = parse_etg_int(sm.attrib.get("DefaultSize"))
            elif sm_type == "MBOXIN" and std_tx_off == 0:
                std_tx_off = parse_etg_int(sm.attrib.get("StartAddress"))
                std_tx_len = parse_etg_int(sm.attrib.get("DefaultSize"))

    mbx_proto = 0
    if mbx_el is not None:
        if find_child(mbx_el, "AoE") is not None:
            mbx_proto |= 0x0001
        if find_child(mbx_el, "EoE") is not None:
            mbx_proto |= 0x0002
        if find_child(mbx_el, "CoE") is not None:
            mbx_proto |= 0x0004
        if find_child(mbx_el, "FoE") is not None:
            mbx_proto |= 0x0008
        if find_child(mbx_el, "SoE") is not None:
            mbx_proto |= 0x0010
        if find_child(mbx_el, "VoE") is not None:
            mbx_proto |= 0x0020

    # Build header (0x0000..0x007F)
    header = bytearray(SII_HEADER_BYTES)
    header[0x0000:0x000E] = config14
    header[0x000E] = crc8
    header[0x000F] = 0x00
    struct.pack_into("<IIII", header, 0x0010, vendor_id, product_code, revision_no, serial_no)
    if bootstrap_raw is not None:
        header[0x0028:0x0030] = bootstrap_raw
    else:
        struct.pack_into("<HHHH", header, 0x0028, boot_rx_off, boot_rx_len, boot_tx_off, boot_tx_len)
    struct.pack_into("<HHHH", header, 0x0030, std_rx_off, std_rx_len, std_tx_off, std_tx_len)
    struct.pack_into("<H", header, 0x0038, mbx_proto)
    # ETG.2010 reserved words 0x0020..0x0022 (byte offsets 0x0040..0x0045) match TwinCAT 0xFF fill
    header[0x0040:0x0046] = b"\xFF" * 6

    size_kbit_minus_1 = (byte_size // 128) - 1
    struct.pack_into("<HH", header, 0x007C, size_kbit_minus_1, SII_VERSION)

    # Build categories (note: General/PDO/DC populate StringTable first, Strings category emitted first)
    strings = StringTable()
    cat_general = encode_general_category(device_el, strings)
    cat_fmmu = encode_fmmu_category(device_el)
    cat_syncm = encode_syncm_category(device_el)
    cat_txpdo = encode_pdo_category(device_el, "TxPdo", strings)
    cat_rxpdo = encode_pdo_category(device_el, "RxPdo", strings)
    cat_dc = encode_dc_category(device_el, strings)
    cat_strings = strings.encode()

    categories = bytearray()
    for c_type, c_payload in (
        (CAT_STRINGS, cat_strings),
        (CAT_GENERAL, cat_general),
        (CAT_FMMU, cat_fmmu),
        (CAT_SYNCM, cat_syncm),
        (CAT_TXPDO, cat_txpdo),
        (CAT_RXPDO, cat_rxpdo),
        (CAT_DC, cat_dc),
    ):
        if c_payload:
            categories.extend(encode_category(c_type, c_payload))
    categories.extend(struct.pack("<H", CAT_END))

    total_used = len(header) + len(categories)
    if total_used > byte_size:
        raise ValueError(f"SII 镜像超出 EEPROM 容量: 需要 {total_used} 字节, 容量仅 {byte_size} 字节")

    image = bytearray([SII_UNUSED_FILL] * byte_size)
    image[:total_used] = header + categories

    meta = {
        "device_name": child_text(device_el, "Name") or (type_el.text or "").strip(),
        "byte_size": byte_size,
        "used_bytes": total_used,
        "vendor_id": vendor_id,
        "product_code": product_code,
        "revision_no": revision_no,
        "serial_no": serial_no,
        "crc8": crc8,
    }
    return bytes(image), meta


def render_c_header(image: bytes, esi_path: Path, meta: dict, symbol: str = "g_ecat_sii_image") -> str:
    guard = "ECAT_SII_IMAGE_H"
    lines = [
        "/*",
        f" * Auto-generated by tools/esi2sii.py from {esi_path.name}",
        f" * Device: {meta['device_name']} | Size: {meta['byte_size']} bytes (used: {meta['used_bytes']} bytes)",
        f" * VendorID: 0x{meta['vendor_id']:08X} | ProductCode: 0x{meta['product_code']:08X} | RevisionNo: 0x{meta['revision_no']:08X}",
        " */",
        f"#ifndef {guard}",
        f"#define {guard}",
        "",
        "#include <stdint.h>",
        "",
        f"#define ECAT_SII_IMAGE_SIZE {len(image)}U",
        "",
        f"static const uint8_t {symbol}[{len(image)}] = {{",
    ]
    for offset in range(0, len(image), 16):
        chunk = image[offset : offset + 16]
        hex_items = ", ".join(f"0x{b:02X}U" for b in chunk)
        comma = "," if (offset + 16) < len(image) else ""
        lines.append(f"    {hex_items}{comma} /* 0x{offset:04X} */")
    lines.extend(["};", "", f"#endif /* {guard} */", ""])
    return "\n".join(lines)


def write_idempotent(path: Path, data: bytes, if_newer: bool = True) -> bool:
    """Write data atomically only if target is missing or content differs."""
    if path.exists():
        try:
            existing = path.read_bytes()
            if existing == data:
                return False
        except OSError:
            pass
    elif not if_newer:
        pass

    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=f".{path.name}.", dir=str(path.parent))
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(data)
        os.replace(tmp_name, path)
    except Exception:
        try:
            os.unlink(tmp_name)
        except OSError:
            pass
        raise
    return True


def compare_sii_bins(generated: bytes, reference: bytes, ignore_serial: bool = False) -> list[tuple[int, int, int]]:
    """Return list of (offset, gen_byte, ref_byte) differences."""
    max_len = max(len(generated), len(reference))
    diffs: list[tuple[int, int, int]] = []
    for off in range(max_len):
        if ignore_serial and 0x001C <= off <= 0x001F:
            continue
        g = generated[off] if off < len(generated) else -1
        r = reference[off] if off < len(reference) else -1
        if g != r:
            diffs.append((off, g, r))
    return diffs


def parse_sii_image(data: bytes) -> dict:
    """Parse SII header, categories, and resolve all 1-based string references."""
    if len(data) < SII_HEADER_BYTES:
        raise ValueError(f"SII 镜像长度不足 {SII_HEADER_BYTES} 字节: {len(data)}")
    header = data[:SII_HEADER_BYTES]
    crc_calc = sii_crc8(header[0x0000:0x000E])
    crc_stored = header[0x000E]
    raw_cats: dict[int, bytes] = {}
    off = SII_HEADER_BYTES
    while off + 2 <= len(data):
        cat_type = struct.unpack_from("<H", data, off)[0]
        if cat_type == CAT_END:
            break
        if off + 4 > len(data):
            raise ValueError(f"Category 0x{cat_type:04X} 头部截断")
        word_len = struct.unpack_from("<H", data, off + 2)[0]
        end = off + 4 + word_len * 2
        if end > len(data):
            raise ValueError(f"Category 0x{cat_type:04X} 超出镜像边界")
        raw_cats[cat_type] = data[off + 4 : end]
        off = end

    strings_list: list[str] = []
    if CAT_STRINGS in raw_cats and raw_cats[CAT_STRINGS]:
        sb = raw_cats[CAT_STRINGS]
        n_str = sb[0]
        pos = 1
        for _ in range(n_str):
            if pos >= len(sb):
                raise ValueError("Strings Category 截断")
            slen = sb[pos]
            pos += 1
            if pos + slen > len(sb):
                raise ValueError("Strings 条目长度越界")
            strings_list.append(sb[pos : pos + slen].decode("utf-8", errors="replace"))
            pos += slen

    def resolve_str(idx: int, ctx: str) -> str:
        if idx == 0:
            return ""
        if idx > len(strings_list):
            raise ValueError(f"{ctx} 引用越界 String Index={idx} (Strings 总数={len(strings_list)})")
        return strings_list[idx - 1]

    resolved: dict = {
        "crc_ok": (crc_calc == crc_stored),
        "bootstrap": header[0x0028:0x0030],
        "standard": header[0x0030:0x0038],
        "vendor_product_rev": header[0x0010:0x001C],
        "mbx_proto": header[0x0038:0x003A],
        "size_and_ver": header[0x007C:0x0080],
        "strings": strings_list,
    }

    if CAT_GENERAL in raw_cats and len(raw_cats[CAT_GENERAL]) >= 18:
        g = raw_cats[CAT_GENERAL]
        resolved["general"] = {
            "group": resolve_str(g[0], "General.GroupIdx"),
            "img": resolve_str(g[1], "General.ImgIdx"),
            "order": resolve_str(g[2], "General.OrderIdx"),
            "name": resolve_str(g[3], "General.NameIdx"),
            "flags_and_rest": g[4:],
        }

    for key, cat_id in (("txpdo", CAT_TXPDO), ("rxpdo", CAT_RXPDO)):
        if cat_id in raw_cats:
            pb = raw_cats[cat_id]
            pdos = []
            p = 0
            while p + 8 <= len(pb):
                p_idx, n_ent, sm_i, dc_s, n_idx, p_flags = struct.unpack_from("<HBBBBH", pb, p)
                p += 8
                entries = []
                for _ in range(n_ent):
                    e_idx, e_sub, e_nidx, e_dt, e_blen, e_flags = struct.unpack_from("<HBBBBH", pb, p)
                    p += 8
                    entries.append((e_idx, e_sub, resolve_str(e_nidx, f"{key}.Entry.NameIdx"), e_dt, e_blen, e_flags))
                pdos.append((p_idx, sm_i, dc_s, resolve_str(n_idx, f"{key}.NameIdx"), p_flags, entries))
            resolved[key] = pdos

    if CAT_SYNCM in raw_cats:
        resolved["syncm"] = raw_cats[CAT_SYNCM]
    if CAT_FMMU in raw_cats:
        resolved["fmmu"] = raw_cats[CAT_FMMU]
    if CAT_DC in raw_cats:
        db = raw_cats[CAT_DC]
        dcs = []
        p = 0
        while p + 24 <= len(db):
            c0, s0, s1, c1f, aa, c0f, n_i, d_i, rsv = struct.unpack_from("<IiihHhBB4s", db, p)
            p += 24
            dcs.append((c0, s0, s1, c1f, aa, c0f, resolve_str(n_i, "DC.NameIdx"), resolve_str(d_i, "DC.DescIdx"), rsv))
        resolved["dc"] = dcs

    return resolved


def compare_sii_semantic(generated: bytes, reference: bytes) -> list[str]:
    """Compare two SII images semantically, separating string order from reference/field errors."""
    g = parse_sii_image(generated)
    r = parse_sii_image(reference)
    issues: list[str] = []
    if not g["crc_ok"] or not r["crc_ok"]:
        issues.append(f"CRC-8 校验异常: generated={g['crc_ok']}, reference={r['crc_ok']}")
    for field in ("bootstrap", "standard", "vendor_product_rev", "mbx_proto", "size_and_ver", "general", "syncm", "fmmu", "txpdo", "rxpdo", "dc"):
        if g.get(field) != r.get(field):
            issues.append(f"语义字段或字符串引用不一致: {field}")
    return issues


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Convert EtherCAT ESI XML to SII EEPROM binary and C header.")
    parser.add_argument("--version", action="version", version=f"esi2sii {VERSION} (built {BUILD_DATE})")
    parser.add_argument("esi", type=Path, help="Input EtherCAT ESI XML file path")
    parser.add_argument("--device", default=None, help="Device Name, Type, or 0-based index for multi-device ESI")
    parser.add_argument("--eeprom-size", type=int, default=None, help="Override EEPROM size in bytes (e.g. 2048)")
    parser.add_argument("--serial", type=lambda x: int(x, 0), default=0, help="SerialNo value (default: 0)")
    parser.add_argument("--bin-out", type=Path, default=None, help="Output SII EEPROM binary (.bin) path")
    parser.add_argument("--c-header-out", type=Path, default=None, help="Output C header (.h) path")
    parser.add_argument("--symbol", default="g_ecat_sii_image", help="C array symbol name (default: g_ecat_sii_image)")
    parser.add_argument("--if-newer", action="store_true", help="Skip rewriting outputs when content is unchanged")
    parser.add_argument("--compare-bin", type=Path, default=None, help="Compare generated BIN against reference SII BIN")
    parser.add_argument("--ignore-serial", action="store_true", help="Ignore SerialNo (0x001C..0x001F) in --compare-bin")
    parser.add_argument("--semantic", action="store_true", help="Allow Strings table ordering differences when all resolved references and fields match")
    args = parser.parse_args(argv)

    if args.bin_out is None and args.c_header_out is None and args.compare_bin is None:
        parser.error("请至少指定 --bin-out、--c-header-out 或 --compare-bin 之一")

    image, meta = build_sii_image(
        args.esi,
        device_selector=args.device,
        eeprom_size_override=args.eeprom_size,
        serial_no=args.serial,
    )

    if args.bin_out is not None:
        changed = write_idempotent(args.bin_out, image, if_newer=args.if_newer)
        state = "updated" if changed else "unchanged"
        print(f"[esi2sii] BIN {state}: {args.bin_out} ({len(image)} bytes, used {meta['used_bytes']} bytes)")

    if args.c_header_out is not None:
        header_text = render_c_header(image, args.esi, meta, symbol=args.symbol).encode("utf-8")
        changed = write_idempotent(args.c_header_out, header_text, if_newer=args.if_newer)
        state = "updated" if changed else "unchanged"
        print(f"[esi2sii] Header {state}: {args.c_header_out} (symbol={args.symbol})")

    if args.compare_bin is not None:
        ref_bytes = args.compare_bin.read_bytes()
        diffs = compare_sii_bins(image, ref_bytes, ignore_serial=args.ignore_serial)
        if diffs:
            sem_issues = compare_sii_semantic(image, ref_bytes)
            if not sem_issues and args.semantic:
                print(f"[esi2sii] MATCH (semantic): functional fields and all resolved string references match {args.compare_bin} ({len(diffs)} byte ordering diff)")
                return 0
            print(f"[esi2sii] DIFF: found {len(diffs)} byte difference(s) vs {args.compare_bin}:", file=sys.stderr)
            for off, g, r in diffs[:32]:
                g_s = f"0x{g:02X}" if g >= 0 else "EOF"
                r_s = f"0x{r:02X}" if r >= 0 else "EOF"
                print(f"  offset 0x{off:04X}: generated={g_s} reference={r_s}", file=sys.stderr)
            if not sem_issues:
                print("  [semantic] NOTE: functional fields and resolved string references match (byte diffs are Strings ordering/padding only).", file=sys.stderr)
            else:
                for issue in sem_issues:
                    print(f"  [semantic] ERROR: {issue}", file=sys.stderr)
            return 1
        print(f"[esi2sii] MATCH: generated SII matches {args.compare_bin} ({len(image)} bytes)")

    return 0


if __name__ == "__main__":
    sys.exit(main())
