use std::collections::HashMap;
use std::fs;
use std::path::Path;

use roxmltree::{Document, Node};

use crate::core::efw::sha256_hex;
use crate::core::safe_io::write_idempotent_atomic;
use crate::types::{EsiConvertRequest, EsiConvertResult, EsiDeviceSummary};

const SII_HEADER_BYTES: usize = 0x0080;
const SII_VERSION: u16 = 1;
const SII_UNUSED_FILL: u8 = 0xFF;

const CAT_STRINGS: u16 = 0x000A;
const CAT_GENERAL: u16 = 0x001E;
const CAT_FMMU: u16 = 0x0028;
const CAT_SYNCM: u16 = 0x0029;
const CAT_TXPDO: u16 = 0x0032;
const CAT_RXPDO: u16 = 0x0033;
const CAT_DC: u16 = 0x003C;
const CAT_END: u16 = 0xFFFF;

fn coe_datatype_code(dt_upper: &str) -> u8 {
    match dt_upper {
        "BOOL" => 0x01,
        "SINT" | "INT8" => 0x02,
        "INT" | "INT16" => 0x03,
        "DINT" | "INT32" => 0x04,
        "USINT" | "UINT8" => 0x05,
        "UINT" | "UINT16" => 0x06,
        "UDINT" | "UINT32" => 0x07,
        "REAL" => 0x08,
        "STRING" => 0x09,
        "OCTET_STRING" => 0x0A,
        "UNICODE_STRING" => 0x0B,
        "LREAL" => 0x11,
        "BIT1" => 0x30,
        "BIT2" => 0x31,
        "BIT3" => 0x32,
        "BIT4" => 0x33,
        "BIT5" => 0x34,
        "BIT6" => 0x35,
        "BIT7" => 0x36,
        "BIT8" => 0x37,
        _ => 0x00,
    }
}

fn find_child<'a, 'input>(elem: Option<Node<'a, 'input>>, name: &str) -> Option<Node<'a, 'input>> {
    let elem = elem?;
    elem.children()
        .find(|n| n.is_element() && n.tag_name().name() == name)
}

fn find_children<'a, 'input>(elem: Option<Node<'a, 'input>>, name: &str) -> Vec<Node<'a, 'input>> {
    let Some(elem) = elem else {
        return Vec::new();
    };
    elem.children()
        .filter(|n| n.is_element() && n.tag_name().name() == name)
        .collect()
}

fn node_text(elem: Node<'_, '_>) -> String {
    elem.text().unwrap_or("").trim().to_string()
}

fn child_text(elem: Option<Node<'_, '_>>, name: &str, default: &str) -> String {
    match find_child(elem, name).and_then(|c| c.text()) {
        Some(t) => t.trim().to_string(),
        None => default.to_string(),
    }
}

fn parse_etg_int(val: Option<&str>, default: i64) -> Result<i64, String> {
    let Some(raw) = val else {
        return Ok(default);
    };
    let s = raw.trim();
    if s.is_empty() {
        return Ok(default);
    }
    if let Some(rest) = s.strip_prefix("#x").or_else(|| s.strip_prefix("#X")) {
        return i64::from_str_radix(rest, 16)
            .map_err(|_| format!("无效的 ETG 十六进制数值：{}", raw));
    }
    if let Some(rest) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return i64::from_str_radix(rest, 16)
            .map_err(|_| format!("无效的十六进制数值：{}", raw));
    }
    if let Some(rest) = s.strip_prefix("#b").or_else(|| s.strip_prefix("#B")) {
        return i64::from_str_radix(rest, 2)
            .map_err(|_| format!("无效的 ETG 二进制数值：{}", raw));
    }
    if let Some(rest) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B")) {
        return i64::from_str_radix(rest, 2)
            .map_err(|_| format!("无效的二进制数值：{}", raw));
    }
    if let Some(rest) = s.strip_prefix("0o").or_else(|| s.strip_prefix("0O")) {
        return i64::from_str_radix(rest, 8)
            .map_err(|_| format!("无效的八进制数值：{}", raw));
    }
    s.parse::<i64>()
        .map_err(|_| format!("无效的整数数值：{}", raw))
}

fn parse_bool_attr(elem: Option<Node<'_, '_>>, attr: &str, default: bool) -> bool {
    let Some(raw) = elem.and_then(|e| e.attribute(attr)) else {
        return default;
    };
    matches!(raw.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes")
}

fn parse_hex_bytes(hex_str: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = hex_str
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();
    if !cleaned.len().is_multiple_of(2) {
        return Err(format!(
            "十六进制字节流长度必须为偶数，当前长度 {}",
            cleaned.len()
        ));
    }
    hex::decode(&cleaned).map_err(|e| format!("十六进制数据解析失败：{}", e))
}

pub fn sii_crc8(data14: &[u8]) -> Result<u8, String> {
    if data14.len() != 14 {
        return Err(format!("CRC-8 输入必须为 14 字节，实际 {} 字节", data14.len()));
    }
    let mut crc: u8 = 0xFF;
    for &byte in data14 {
        crc ^= byte;
        for _ in 0..8 {
            if (crc & 0x80) != 0 {
                crc = (crc << 1) ^ 0x07;
            } else {
                crc <<= 1;
            }
        }
    }
    Ok(crc)
}

struct StringTable {
    strings: Vec<String>,
    index: HashMap<String, u8>,
}

impl StringTable {
    fn new() -> Self {
        Self {
            strings: Vec::new(),
            index: HashMap::new(),
        }
    }

    fn add(&mut self, text: &str) -> Result<u8, String> {
        if text.is_empty() {
            return Ok(0);
        }
        if let Some(&idx) = self.index.get(text) {
            return Ok(idx);
        }
        if self.strings.len() >= 255 {
            return Err("SII Strings 类别最多支持 255 条字符串".to_string());
        }
        self.strings.push(text.to_string());
        let idx = self.strings.len() as u8;
        self.index.insert(text.to_string(), idx);
        Ok(idx)
    }

    fn encode(&self) -> Result<Vec<u8>, String> {
        let mut buf = Vec::new();
        buf.push(self.strings.len() as u8);
        for s in &self.strings {
            let raw = s.as_bytes();
            if raw.len() > 255 {
                return Err(format!(
                    "SII 字符串长度超过 255 字节：{}...",
                    s.chars().take(32).collect::<String>()
                ));
            }
            buf.push(raw.len() as u8);
            buf.extend_from_slice(raw);
        }
        if !buf.len().is_multiple_of(2) {
            buf.push(SII_UNUSED_FILL);
        }
        Ok(buf)
    }
}

fn select_device<'a, 'input>(
    root: Node<'a, 'input>,
    device_selector: Option<&str>,
) -> Result<(Node<'a, 'input>, Node<'a, 'input>), String> {
    let vendor_el =
        find_child(Some(root), "Vendor").ok_or_else(|| "ESI XML 缺少 <Vendor> 节点".to_string())?;
    let descriptions = find_child(Some(root), "Descriptions");
    let devices_el = find_child(descriptions, "Devices");
    let devices = find_children(devices_el, "Device");
    if devices.is_empty() {
        return Err("ESI XML 缺少 <Descriptions>/<Devices>/<Device> 节点".to_string());
    }

    let sel = device_selector.map(str::trim).filter(|s| !s.is_empty());
    let Some(selector) = sel else {
        if devices.len() > 1 {
            let names: Vec<String> = devices
                .iter()
                .enumerate()
                .map(|(i, &d)| {
                    let n = child_text(Some(d), "Name", "");
                    if !n.is_empty() {
                        n
                    } else {
                        let t = child_text(Some(d), "Type", "");
                        if !t.is_empty() {
                            t
                        } else {
                            format!("#{}", i)
                        }
                    }
                })
                .collect();
            return Err(format!(
                "ESI 包含多个 Device（{}），请明确选择目标设备",
                names.join(", ")
            ));
        }
        return Ok((vendor_el, devices[0]));
    };

    if selector.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(idx) = selector.parse::<usize>() {
            if idx < devices.len() {
                return Ok((vendor_el, devices[idx]));
            }
            return Err(format!("Device 序号越界：{}（共 {} 个）", idx, devices.len()));
        }
    }

    for &d in &devices {
        let name_str = child_text(Some(d), "Name", "");
        let type_str = find_child(Some(d), "Type")
            .map(node_text)
            .unwrap_or_default();
        if name_str == selector || type_str == selector {
            return Ok((vendor_el, d));
        }
    }

    Err(format!("未找到匹配的 Device：{}", selector))
}

fn parse_mailbox_pair(mbx_elem: Option<Node<'_, '_>>, sub_name: &str) -> Result<(u16, u16, u16, u16), String> {
    let Some(sub) = find_child(mbx_elem, sub_name) else {
        return Ok((0, 0, 0, 0));
    };

    let recv_el = find_child(Some(sub), "Recv");
    let send_el = find_child(Some(sub), "Send");
    if recv_el.is_some() || send_el.is_some() {
        let r_start = parse_etg_int(Some(&child_text(recv_el, "Start", "0")), 0)? as u16;
        let r_len = parse_etg_int(Some(&child_text(recv_el, "Length", "0")), 0)? as u16;
        let s_start = parse_etg_int(Some(&child_text(send_el, "Start", "0")), 0)? as u16;
        let s_len = parse_etg_int(Some(&child_text(send_el, "Length", "0")), 0)? as u16;
        return Ok((r_start, r_len, s_start, s_len));
    }

    let r_start_s = sub
        .attribute("RecvStart")
        .map(ToString::to_string)
        .unwrap_or_else(|| child_text(Some(sub), "RecvStart", "0"));
    let r_len_s = sub
        .attribute("RecvLength")
        .map(ToString::to_string)
        .unwrap_or_else(|| child_text(Some(sub), "RecvLength", "0"));
    let s_start_s = sub
        .attribute("SendStart")
        .map(ToString::to_string)
        .unwrap_or_else(|| child_text(Some(sub), "SendStart", "0"));
    let s_len_s = sub
        .attribute("SendLength")
        .map(ToString::to_string)
        .unwrap_or_else(|| child_text(Some(sub), "SendLength", "0"));

    Ok((
        parse_etg_int(Some(&r_start_s), 0)? as u16,
        parse_etg_int(Some(&r_len_s), 0)? as u16,
        parse_etg_int(Some(&s_start_s), 0)? as u16,
        parse_etg_int(Some(&s_len_s), 0)? as u16,
    ))
}

fn encode_category(cat_type: u16, payload: &[u8]) -> Result<Vec<u8>, String> {
    if !payload.len().is_multiple_of(2) {
        return Err(format!(
            "Category 0x{:04X} 长度必须为 2 字节对齐，实际 {}",
            cat_type,
            payload.len()
        ));
    }
    let word_len = (payload.len() / 2) as u16;
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&cat_type.to_le_bytes());
    out.extend_from_slice(&word_len.to_le_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

fn encode_general_category(device: Node<'_, '_>, strings: &mut StringTable) -> Result<Vec<u8>, String> {
    // Match TwinCAT / tools/esi2sii.py ordering: Name -> GroupType -> Type/Order
    let name_idx = strings.add(&child_text(Some(device), "Name", ""))?;
    let group_idx = strings.add(&child_text(Some(device), "GroupType", ""))?;
    let img_idx: u8 = 0;
    let order_str = find_child(Some(device), "Type")
        .map(node_text)
        .unwrap_or_default();
    let order_idx = strings.add(&order_str)?;

    let mbx_el = find_child(Some(device), "Mailbox");
    let coe_el = find_child(mbx_el, "CoE");
    let mut coe_details: u8 = 0;
    if coe_el.is_some() {
        coe_details |= 0x01;
        if parse_bool_attr(coe_el, "SdoInfo", false) {
            coe_details |= 0x02;
        }
        if parse_bool_attr(coe_el, "PdoAssign", false) {
            coe_details |= 0x04;
        }
        if parse_bool_attr(coe_el, "PdoConfig", false) {
            coe_details |= 0x08;
        }
        if parse_bool_attr(coe_el, "PdoUpload", false) {
            coe_details |= 0x10;
        }
        if parse_bool_attr(coe_el, "CompleteAccess", false) {
            coe_details |= 0x20;
        }
    }

    let foe_details: u8 = if find_child(mbx_el, "FoE").is_some() {
        0x01
    } else {
        0x00
    };
    let eoe_details: u8 = if find_child(mbx_el, "EoE").is_some() {
        0x01
    } else {
        0x00
    };
    let soe_channels: u8 = if find_child(mbx_el, "SoE").is_some() {
        1
    } else {
        0
    };
    let ds402_channels: u8 = 0;
    let sysman_class: u8 = 0;
    let flags: u8 = 0x01; // EnableSafeOp default

    let current_ebus = parse_etg_int(Some(&child_text(Some(device), "CurrentOnEBus", "0")), 0)? as i16;
    let physics = child_text(Some(device), "Physics", "").to_ascii_uppercase();
    let mut phy_word: u16 = 0;
    for (port_idx, ch) in physics.chars().take(4).enumerate() {
        let code: u16 = match ch {
            'Y' | 'H' => 1,
            'K' | 'E' => 3,
            'F' => 4,
            _ => 0,
        };
        phy_word |= (code & 0x0F) << (port_idx * 4);
    }

    let mut payload = Vec::with_capacity(32);
    payload.push(group_idx);
    payload.push(img_idx);
    payload.push(order_idx);
    payload.push(name_idx);
    payload.push(0); // reserved
    payload.push(coe_details);
    payload.push(foe_details);
    payload.push(eoe_details);
    payload.push(soe_channels);
    payload.push(ds402_channels);
    payload.push(sysman_class);
    payload.push(flags);
    payload.extend_from_slice(&current_ebus.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes()); // reserved
    payload.extend_from_slice(&phy_word.to_le_bytes());
    payload.resize(32, 0x00);
    Ok(payload)
}

fn encode_fmmu_category(device: Node<'_, '_>) -> Vec<u8> {
    let fmmus = find_children(Some(device), "Fmmu");
    if fmmus.is_empty() {
        return Vec::new();
    }
    let mut buf = Vec::with_capacity(fmmus.len() + 1);
    for f in fmmus {
        let txt = node_text(f).to_ascii_uppercase();
        let val = match txt.as_str() {
            "OUTPUTS" => 1,
            "INPUTS" => 2,
            "MBOXSTATE" => 3,
            _ => 0,
        };
        buf.push(val);
    }
    if !buf.len().is_multiple_of(2) {
        buf.push(0x00);
    }
    buf
}

fn encode_syncm_category(device: Node<'_, '_>) -> Result<Vec<u8>, String> {
    let sms = find_children(Some(device), "Sm");
    if sms.is_empty() {
        return Ok(Vec::new());
    }
    let mut buf = Vec::with_capacity(sms.len() * 8);
    for sm in sms {
        let start_addr = parse_etg_int(sm.attribute("StartAddress"), 0)? as u16;
        let default_size = parse_etg_int(sm.attribute("DefaultSize"), 0)? as u16;
        let ctrl = parse_etg_int(sm.attribute("ControlByte"), 0)? as u8;
        let enable: u8 = if parse_bool_attr(Some(sm), "Enable", true) {
            1
        } else {
            0
        };
        let sm_type: u8 = match node_text(sm).to_ascii_uppercase().as_str() {
            "MBOXOUT" => 1,
            "MBOXIN" => 2,
            "OUTPUTS" => 3,
            "INPUTS" => 4,
            _ => 0,
        };
        buf.extend_from_slice(&start_addr.to_le_bytes());
        buf.extend_from_slice(&default_size.to_le_bytes());
        buf.push(ctrl);
        buf.push(0);
        buf.push(enable);
        buf.push(sm_type);
    }
    Ok(buf)
}

fn encode_pdo_category(
    device: Node<'_, '_>,
    tag_name: &str,
    strings: &mut StringTable,
) -> Result<Vec<u8>, String> {
    let pdos = find_children(Some(device), tag_name);
    if pdos.is_empty() {
        return Ok(Vec::new());
    }
    let mut buf = Vec::new();
    for pdo in pdos {
        let pdo_idx = parse_etg_int(Some(&child_text(Some(pdo), "Index", "0")), 0)? as u16;
        let entries = find_children(Some(pdo), "Entry");
        let sm_idx = match pdo.attribute("Sm") {
            Some(v) => parse_etg_int(Some(v), 0xFF)? as u8,
            None => 0xFF,
        };
        let dc_sync: u8 = 0;
        let name_idx = strings.add(&child_text(Some(pdo), "Name", ""))?;
        let mut flags: u16 = 0;
        if parse_bool_attr(Some(pdo), "Fixed", false) {
            flags |= 0x0001;
        }
        if parse_bool_attr(Some(pdo), "Mandatory", false) {
            flags |= 0x0002;
        }
        if parse_bool_attr(Some(pdo), "Virtual", false) {
            flags |= 0x0004;
        }
        buf.extend_from_slice(&pdo_idx.to_le_bytes());
        buf.push(entries.len() as u8);
        buf.push(sm_idx);
        buf.push(dc_sync);
        buf.push(name_idx);
        buf.extend_from_slice(&flags.to_le_bytes());

        for entry in entries {
            let e_idx = parse_etg_int(Some(&child_text(Some(entry), "Index", "0")), 0)? as u16;
            let e_sub = parse_etg_int(Some(&child_text(Some(entry), "SubIndex", "0")), 0)? as u8;
            let e_name_idx = strings.add(&child_text(Some(entry), "Name", ""))?;
            let dt_str = child_text(Some(entry), "DataType", "USINT").to_ascii_uppercase();
            let dt_code = coe_datatype_code(&dt_str);
            let bit_len = parse_etg_int(Some(&child_text(Some(entry), "BitLen", "8")), 8)? as u8;
            let e_flags: u16 = 0;
            buf.extend_from_slice(&e_idx.to_le_bytes());
            buf.push(e_sub);
            buf.push(e_name_idx);
            buf.push(dt_code);
            buf.push(bit_len);
            buf.extend_from_slice(&e_flags.to_le_bytes());
        }
    }
    Ok(buf)
}

fn encode_dc_category(device: Node<'_, '_>, strings: &mut StringTable) -> Result<Vec<u8>, String> {
    let Some(dc_el) = find_child(Some(device), "Dc") else {
        return Ok(Vec::new());
    };
    let opmodes = find_children(Some(dc_el), "OpMode");
    if opmodes.is_empty() {
        return Ok(Vec::new());
    }
    let mut buf = Vec::with_capacity(opmodes.len() * 24);
    for mode in opmodes {
        let name_idx = strings.add(&child_text(Some(mode), "Name", ""))?;
        let desc_idx = strings.add(&child_text(Some(mode), "Desc", ""))?;
        let assign_activate =
            parse_etg_int(Some(&child_text(Some(mode), "AssignActivate", "0")), 0)? as u16;

        let c0_el = find_child(Some(mode), "CycleTimeSync0");
        let c0_val = parse_etg_int(c0_el.and_then(|n| n.text()), 0)? as u32;
        let c0_factor = parse_etg_int(c0_el.and_then(|n| n.attribute("Factor")), 0)? as i16;

        let s0_val = parse_etg_int(Some(&child_text(Some(mode), "ShiftTimeSync0", "0")), 0)? as i32;

        let c1_el = find_child(Some(mode), "CycleTimeSync1");
        let c1_factor = parse_etg_int(c1_el.and_then(|n| n.attribute("Factor")), 0)? as i16;
        let s1_val = parse_etg_int(Some(&child_text(Some(mode), "ShiftTimeSync1", "0")), 0)? as i32;

        buf.extend_from_slice(&c0_val.to_le_bytes());
        buf.extend_from_slice(&s0_val.to_le_bytes());
        buf.extend_from_slice(&s1_val.to_le_bytes());
        buf.extend_from_slice(&c1_factor.to_le_bytes());
        buf.extend_from_slice(&assign_activate.to_le_bytes());
        buf.extend_from_slice(&c0_factor.to_le_bytes());
        buf.push(name_idx);
        buf.push(desc_idx);
        buf.extend_from_slice(&[0u8; 4]);
    }
    Ok(buf)
}

pub struct SiiMeta {
    pub device_name: String,
    pub byte_size: usize,
    pub used_bytes: usize,
    pub vendor_id: u32,
    pub product_code: u32,
    pub revision_no: u32,
}

pub fn parse_esi_devices(esi_path: &str) -> Result<Vec<EsiDeviceSummary>, String> {
    let xml = fs::read_to_string(esi_path)
        .map_err(|e| format!("读取 ESI XML 文件失败（{}）：{}", esi_path, e))?;
    let doc = Document::parse(&xml).map_err(|e| format!("解析 ESI XML 失败：{}", e))?;
    let root = doc.root_element();

    let descriptions = find_child(Some(root), "Descriptions");
    let devices_el = find_child(descriptions, "Devices");
    let devices = find_children(devices_el, "Device");
    if devices.is_empty() {
        return Err("ESI XML 缺少 <Descriptions>/<Devices>/<Device> 节点".to_string());
    }

    let mut list = Vec::with_capacity(devices.len());
    for (index, d) in devices.into_iter().enumerate() {
        let type_el = find_child(Some(d), "Type");
        let type_name = type_el.map(node_text).unwrap_or_default();
        let name = {
            let n = child_text(Some(d), "Name", "");
            if n.is_empty() {
                type_name.clone()
            } else {
                n
            }
        };
        let product_code = parse_etg_int(type_el.and_then(|t| t.attribute("ProductCode")), 0)? as u32;
        let revision_no = parse_etg_int(type_el.and_then(|t| t.attribute("RevisionNo")), 0)? as u32;
        list.push(EsiDeviceSummary {
            index,
            name,
            type_name,
            product_code: format!("0x{:08X}", product_code),
            revision_no: format!("0x{:08X}", revision_no),
        });
    }
    Ok(list)
}

pub fn build_sii_image(
    esi_path: &Path,
    device_selector: Option<&str>,
    eeprom_size_override: Option<u32>,
    serial_no: u32,
) -> Result<(Vec<u8>, SiiMeta), String> {
    let xml = fs::read_to_string(esi_path)
        .map_err(|e| format!("读取 ESI XML 文件失败（{}）：{}", esi_path.display(), e))?;
    let doc = Document::parse(&xml).map_err(|e| format!("解析 ESI XML 失败：{}", e))?;
    let root = doc.root_element();
    let (vendor_el, device_el) = select_device(root, device_selector)?;

    let eeprom_el = find_child(Some(device_el), "Eeprom")
        .ok_or_else(|| "所选 Device 缺少 <Eeprom> 节点".to_string())?;

    let byte_size: usize = match eeprom_size_override {
        Some(v) => v as usize,
        None => parse_etg_int(Some(&child_text(Some(eeprom_el), "ByteSize", "0")), 0)? as usize,
    };
    if byte_size <= SII_HEADER_BYTES || !byte_size.is_multiple_of(128) {
        return Err(format!(
            "EEPROM ByteSize 必须大于 {} 且为 128 字节（1 Kbit）的整数倍，当前：{}",
            SII_HEADER_BYTES, byte_size
        ));
    }

    let config_data_hex = child_text(Some(eeprom_el), "ConfigData", "");
    let config_data = parse_hex_bytes(&config_data_hex)?;
    if config_data.len() < 14 {
        return Err(format!(
            "<Eeprom>/<ConfigData> 至少需要 14 字节，当前 {} 字节",
            config_data.len()
        ));
    }
    let config14 = &config_data[..14];
    let crc8 = sii_crc8(config14)?;

    let vendor_id = parse_etg_int(Some(&child_text(Some(vendor_el), "Id", "0")), 0)? as u32;
    let type_el = find_child(Some(device_el), "Type")
        .ok_or_else(|| "所选 Device 缺少 <Type> 节点".to_string())?;
    let product_code = parse_etg_int(type_el.attribute("ProductCode"), 0)? as u32;
    let revision_no = parse_etg_int(type_el.attribute("RevisionNo"), 0)? as u32;

    let mbx_el = find_child(Some(device_el), "Mailbox");
    let eeprom_bootstrap_hex = child_text(Some(eeprom_el), "BootStrap", "");
    let bootstrap_raw = if !eeprom_bootstrap_hex.is_empty() {
        let b = parse_hex_bytes(&eeprom_bootstrap_hex)?;
        if b.len() != 8 {
            return Err(format!(
                "<Eeprom>/<BootStrap> 必须为 8 字节（16 位十六进制字符），当前 {} 字节",
                b.len()
            ));
        }
        Some(b)
    } else {
        None
    };

    let boot_pair = if bootstrap_raw.is_none() {
        parse_mailbox_pair(mbx_el, "BootStrap")?
    } else {
        (0, 0, 0, 0)
    };

    let (mut std_rx_off, mut std_rx_len, mut std_tx_off, mut std_tx_len) =
        parse_mailbox_pair(mbx_el, "Standard")?;
    if std_rx_off == 0 && std_rx_len == 0 {
        for sm in find_children(Some(device_el), "Sm") {
            let sm_type = node_text(sm).to_ascii_uppercase();
            if sm_type == "MBOXOUT" && std_rx_off == 0 {
                std_rx_off = parse_etg_int(sm.attribute("StartAddress"), 0)? as u16;
                std_rx_len = parse_etg_int(sm.attribute("DefaultSize"), 0)? as u16;
            } else if sm_type == "MBOXIN" && std_tx_off == 0 {
                std_tx_off = parse_etg_int(sm.attribute("StartAddress"), 0)? as u16;
                std_tx_len = parse_etg_int(sm.attribute("DefaultSize"), 0)? as u16;
            }
        }
    }

    let mut mbx_proto: u16 = 0;
    if mbx_el.is_some() {
        if find_child(mbx_el, "AoE").is_some() {
            mbx_proto |= 0x0001;
        }
        if find_child(mbx_el, "EoE").is_some() {
            mbx_proto |= 0x0002;
        }
        if find_child(mbx_el, "CoE").is_some() {
            mbx_proto |= 0x0004;
        }
        if find_child(mbx_el, "FoE").is_some() {
            mbx_proto |= 0x0008;
        }
        if find_child(mbx_el, "SoE").is_some() {
            mbx_proto |= 0x0010;
        }
        if find_child(mbx_el, "VoE").is_some() {
            mbx_proto |= 0x0020;
        }
    }

    let mut header = [0u8; SII_HEADER_BYTES];
    header[0x00..0x0E].copy_from_slice(config14);
    header[0x0E] = crc8;
    header[0x0F] = 0x00;
    header[0x10..0x14].copy_from_slice(&vendor_id.to_le_bytes());
    header[0x14..0x18].copy_from_slice(&product_code.to_le_bytes());
    header[0x18..0x1C].copy_from_slice(&revision_no.to_le_bytes());
    header[0x1C..0x20].copy_from_slice(&serial_no.to_le_bytes());

    if let Some(bs) = bootstrap_raw {
        header[0x28..0x30].copy_from_slice(&bs);
    } else {
        header[0x28..0x2A].copy_from_slice(&boot_pair.0.to_le_bytes());
        header[0x2A..0x2C].copy_from_slice(&boot_pair.1.to_le_bytes());
        header[0x2C..0x2E].copy_from_slice(&boot_pair.2.to_le_bytes());
        header[0x2E..0x30].copy_from_slice(&boot_pair.3.to_le_bytes());
    }
    header[0x30..0x32].copy_from_slice(&std_rx_off.to_le_bytes());
    header[0x32..0x34].copy_from_slice(&std_rx_len.to_le_bytes());
    header[0x34..0x36].copy_from_slice(&std_tx_off.to_le_bytes());
    header[0x36..0x38].copy_from_slice(&std_tx_len.to_le_bytes());
    header[0x38..0x3A].copy_from_slice(&mbx_proto.to_le_bytes());
    header[0x40..0x46].copy_from_slice(&[0xFFu8; 6]);

    let size_kbit_minus_1 = ((byte_size / 128) - 1) as u16;
    header[0x7C..0x7E].copy_from_slice(&size_kbit_minus_1.to_le_bytes());
    header[0x7E..0x80].copy_from_slice(&SII_VERSION.to_le_bytes());

    let mut strings = StringTable::new();
    let cat_general = encode_general_category(device_el, &mut strings)?;
    let cat_fmmu = encode_fmmu_category(device_el);
    let cat_syncm = encode_syncm_category(device_el)?;
    let cat_txpdo = encode_pdo_category(device_el, "TxPdo", &mut strings)?;
    let cat_rxpdo = encode_pdo_category(device_el, "RxPdo", &mut strings)?;
    let cat_dc = encode_dc_category(device_el, &mut strings)?;
    let cat_strings = strings.encode()?;

    let mut categories = Vec::new();
    for (c_type, c_payload) in [
        (CAT_STRINGS, cat_strings.as_slice()),
        (CAT_GENERAL, cat_general.as_slice()),
        (CAT_FMMU, cat_fmmu.as_slice()),
        (CAT_SYNCM, cat_syncm.as_slice()),
        (CAT_TXPDO, cat_txpdo.as_slice()),
        (CAT_RXPDO, cat_rxpdo.as_slice()),
        (CAT_DC, cat_dc.as_slice()),
    ] {
        if !c_payload.is_empty() {
            categories.extend_from_slice(&encode_category(c_type, c_payload)?);
        }
    }
    categories.extend_from_slice(&CAT_END.to_le_bytes());

    let total_used = header.len() + categories.len();
    if total_used > byte_size {
        return Err(format!(
            "SII 镜像超出 EEPROM 容量：需要 {} 字节，容量仅 {} 字节",
            total_used, byte_size
        ));
    }

    let mut image = vec![SII_UNUSED_FILL; byte_size];
    image[..header.len()].copy_from_slice(&header);
    image[header.len()..total_used].copy_from_slice(&categories);

    let device_name = {
        let n = child_text(Some(device_el), "Name", "");
        if n.is_empty() {
            node_text(type_el)
        } else {
            n
        }
    };

    Ok((
        image,
        SiiMeta {
            device_name,
            byte_size,
            used_bytes: total_used,
            vendor_id,
            product_code,
            revision_no,
        },
    ))
}

pub fn render_c_header(image: &[u8], esi_path: &Path, meta: &SiiMeta, symbol: &str) -> String {
    let guard = "ECAT_SII_IMAGE_H";
    let esi_name = esi_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("esi.xml");

    let mut lines = vec![
        "/*".to_string(),
        format!(" * Auto-generated by tools/esi2sii.py from {}", esi_name),
        format!(
            " * Device: {} | Size: {} bytes (used: {} bytes)",
            meta.device_name, meta.byte_size, meta.used_bytes
        ),
        format!(
            " * VendorID: 0x{:08X} | ProductCode: 0x{:08X} | RevisionNo: 0x{:08X}",
            meta.vendor_id, meta.product_code, meta.revision_no
        ),
        " */".to_string(),
        format!("#ifndef {}", guard),
        format!("#define {}", guard),
        String::new(),
        "#include <stdint.h>".to_string(),
        String::new(),
        format!("#define ECAT_SII_IMAGE_SIZE {}U", image.len()),
        String::new(),
        format!("static const uint8_t {}[{}] = {{", symbol, image.len()),
    ];

    for offset in (0..image.len()).step_by(16) {
        let end = (offset + 16).min(image.len());
        let chunk = &image[offset..end];
        let hex_items: Vec<String> = chunk.iter().map(|b| format!("0x{:02X}U", b)).collect();
        let comma = if end < image.len() { "," } else { "" };
        lines.push(format!(
            "    {}{} /* 0x{:04X} */",
            hex_items.join(", "),
            comma,
            offset
        ));
    }
    lines.push("};".to_string());
    lines.push(String::new());
    lines.push(format!("#endif /* {} */", guard));
    lines.push(String::new());
    lines.join("\n")
}

fn compare_sii_bins(generated: &[u8], reference: &[u8], ignore_serial: bool) -> Vec<(usize, Option<u8>, Option<u8>)> {
    let max_len = generated.len().max(reference.len());
    let mut diffs = Vec::new();
    for off in 0..max_len {
        if ignore_serial && (0x001C..=0x001F).contains(&off) {
            continue;
        }
        let g = generated.get(off).copied();
        let r = reference.get(off).copied();
        if g != r {
            diffs.push((off, g, r));
        }
    }
    diffs
}

#[derive(PartialEq, Eq)]
struct ResolvedGeneral {
    group: String,
    img: String,
    order: String,
    name: String,
    flags_and_rest: Vec<u8>,
}

type ResolvedPdoEntry = (u16, u8, String, u8, u8, u16);
type ResolvedPdo = (u16, u8, u8, String, u16, Vec<ResolvedPdoEntry>);
type ResolvedDc = (u32, i32, i32, i16, u16, i16, String, String, [u8; 4]);

struct ParsedSiiSemantic {
    crc_ok: bool,
    bootstrap: [u8; 8],
    standard: [u8; 8],
    vendor_product_rev: [u8; 12],
    mbx_proto: [u8; 2],
    size_and_ver: [u8; 4],
    general: Option<ResolvedGeneral>,
    syncm: Option<Vec<u8>>,
    fmmu: Option<Vec<u8>>,
    txpdo: Option<Vec<ResolvedPdo>>,
    rxpdo: Option<Vec<ResolvedPdo>>,
    dc: Option<Vec<ResolvedDc>>,
}

fn parse_sii_semantic(data: &[u8]) -> Result<ParsedSiiSemantic, String> {
    if data.len() < SII_HEADER_BYTES {
        return Err(format!(
            "SII 镜像长度不足 {} 字节：{}",
            SII_HEADER_BYTES,
            data.len()
        ));
    }
    let header = &data[..SII_HEADER_BYTES];
    let crc_calc = sii_crc8(&header[0x00..0x0E])?;
    let crc_ok = crc_calc == header[0x0E];

    let mut raw_cats: HashMap<u16, &[u8]> = HashMap::new();
    let mut off = SII_HEADER_BYTES;
    while off + 2 <= data.len() {
        let cat_type = u16::from_le_bytes(data[off..off + 2].try_into().unwrap());
        if cat_type == CAT_END {
            break;
        }
        if off + 4 > data.len() {
            return Err(format!("Category 0x{:04X} 头部截断", cat_type));
        }
        let word_len = u16::from_le_bytes(data[off + 2..off + 4].try_into().unwrap()) as usize;
        let end = off + 4 + word_len * 2;
        if end > data.len() {
            return Err(format!("Category 0x{:04X} 超出镜像边界", cat_type));
        }
        raw_cats.insert(cat_type, &data[off + 4..end]);
        off = end;
    }

    let mut strings_list = Vec::new();
    if let Some(&sb) = raw_cats.get(&CAT_STRINGS) {
        if !sb.is_empty() {
            let n_str = sb[0] as usize;
            let mut pos = 1usize;
            for _ in 0..n_str {
                if pos >= sb.len() {
                    return Err("Strings Category 截断".to_string());
                }
                let slen = sb[pos] as usize;
                pos += 1;
                if pos + slen > sb.len() {
                    return Err("Strings 条目长度越界".to_string());
                }
                strings_list.push(String::from_utf8_lossy(&sb[pos..pos + slen]).into_owned());
                pos += slen;
            }
        }
    }

    let resolve_str = |idx: u8, ctx: &str| -> Result<String, String> {
        if idx == 0 {
            return Ok(String::new());
        }
        let i = idx as usize;
        if i > strings_list.len() {
            return Err(format!(
                "{} 引用越界 String Index={}（Strings 总数={}）",
                ctx,
                idx,
                strings_list.len()
            ));
        }
        Ok(strings_list[i - 1].clone())
    };

    let general = if let Some(&g) = raw_cats.get(&CAT_GENERAL) {
        if g.len() >= 18 {
            Some(ResolvedGeneral {
                group: resolve_str(g[0], "General.GroupIdx")?,
                img: resolve_str(g[1], "General.ImgIdx")?,
                order: resolve_str(g[2], "General.OrderIdx")?,
                name: resolve_str(g[3], "General.NameIdx")?,
                flags_and_rest: g[4..].to_vec(),
            })
        } else {
            None
        }
    } else {
        None
    };

    let parse_pdos = |cat_id: u16, key: &str| -> Result<Option<Vec<ResolvedPdo>>, String> {
        let Some(&pb) = raw_cats.get(&cat_id) else {
            return Ok(None);
        };
        let mut pdos = Vec::new();
        let mut p = 0usize;
        while p + 8 <= pb.len() {
            let p_idx = u16::from_le_bytes(pb[p..p + 2].try_into().unwrap());
            let n_ent = pb[p + 2] as usize;
            let sm_i = pb[p + 3];
            let dc_s = pb[p + 4];
            let n_idx = pb[p + 5];
            let p_flags = u16::from_le_bytes(pb[p + 6..p + 8].try_into().unwrap());
            p += 8;
            let mut entries = Vec::with_capacity(n_ent);
            for _ in 0..n_ent {
                if p + 8 > pb.len() {
                    return Err(format!("{} Entry 截断", key));
                }
                let e_idx = u16::from_le_bytes(pb[p..p + 2].try_into().unwrap());
                let e_sub = pb[p + 2];
                let e_nidx = pb[p + 3];
                let e_dt = pb[p + 4];
                let e_blen = pb[p + 5];
                let e_flags = u16::from_le_bytes(pb[p + 6..p + 8].try_into().unwrap());
                p += 8;
                entries.push((
                    e_idx,
                    e_sub,
                    resolve_str(e_nidx, &format!("{}.Entry.NameIdx", key))?,
                    e_dt,
                    e_blen,
                    e_flags,
                ));
            }
            pdos.push((
                p_idx,
                sm_i,
                dc_s,
                resolve_str(n_idx, &format!("{}.NameIdx", key))?,
                p_flags,
                entries,
            ));
        }
        Ok(Some(pdos))
    };

    let txpdo = parse_pdos(CAT_TXPDO, "txpdo")?;
    let rxpdo = parse_pdos(CAT_RXPDO, "rxpdo")?;

    let dc = if let Some(&db) = raw_cats.get(&CAT_DC) {
        let mut dcs = Vec::new();
        let mut p = 0usize;
        while p + 24 <= db.len() {
            let c0 = u32::from_le_bytes(db[p..p + 4].try_into().unwrap());
            let s0 = i32::from_le_bytes(db[p + 4..p + 8].try_into().unwrap());
            let s1 = i32::from_le_bytes(db[p + 8..p + 12].try_into().unwrap());
            let c1f = i16::from_le_bytes(db[p + 12..p + 14].try_into().unwrap());
            let aa = u16::from_le_bytes(db[p + 14..p + 16].try_into().unwrap());
            let c0f = i16::from_le_bytes(db[p + 16..p + 18].try_into().unwrap());
            let n_i = db[p + 18];
            let d_i = db[p + 19];
            let mut rsv = [0u8; 4];
            rsv.copy_from_slice(&db[p + 20..p + 24]);
            p += 24;
            dcs.push((
                c0,
                s0,
                s1,
                c1f,
                aa,
                c0f,
                resolve_str(n_i, "DC.NameIdx")?,
                resolve_str(d_i, "DC.DescIdx")?,
                rsv,
            ));
        }
        Some(dcs)
    } else {
        None
    };

    Ok(ParsedSiiSemantic {
        crc_ok,
        bootstrap: header[0x28..0x30].try_into().unwrap(),
        standard: header[0x30..0x38].try_into().unwrap(),
        vendor_product_rev: header[0x10..0x1C].try_into().unwrap(),
        mbx_proto: header[0x38..0x3A].try_into().unwrap(),
        size_and_ver: header[0x7C..0x80].try_into().unwrap(),
        general,
        syncm: raw_cats.get(&CAT_SYNCM).map(|s| s.to_vec()),
        fmmu: raw_cats.get(&CAT_FMMU).map(|s| s.to_vec()),
        txpdo,
        rxpdo,
        dc,
    })
}

fn compare_sii_semantic(generated: &[u8], reference: &[u8]) -> Result<Vec<String>, String> {
    let g = parse_sii_semantic(generated)?;
    let r = parse_sii_semantic(reference)?;
    let mut issues = Vec::new();
    if !g.crc_ok || !r.crc_ok {
        issues.push(format!(
            "CRC-8 校验异常：生成={}, 参考={}",
            g.crc_ok, r.crc_ok
        ));
    }
    if g.bootstrap != r.bootstrap {
        issues.push("语义字段不一致：bootstrap".to_string());
    }
    if g.standard != r.standard {
        issues.push("语义字段不一致：standard".to_string());
    }
    if g.vendor_product_rev != r.vendor_product_rev {
        issues.push("语义字段不一致：vendor_product_rev".to_string());
    }
    if g.mbx_proto != r.mbx_proto {
        issues.push("语义字段不一致：mbx_proto".to_string());
    }
    if g.size_and_ver != r.size_and_ver {
        issues.push("语义字段不一致：size_and_ver".to_string());
    }
    if g.general != r.general {
        issues.push("语义字段或字符串引用不一致：general".to_string());
    }
    if g.syncm != r.syncm {
        issues.push("语义字段不一致：syncm".to_string());
    }
    if g.fmmu != r.fmmu {
        issues.push("语义字段不一致：fmmu".to_string());
    }
    if g.txpdo != r.txpdo {
        issues.push("语义字段或字符串引用不一致：txpdo".to_string());
    }
    if g.rxpdo != r.rxpdo {
        issues.push("语义字段或字符串引用不一致：rxpdo".to_string());
    }
    if g.dc != r.dc {
        issues.push("语义字段或字符串引用不一致：dc".to_string());
    }
    Ok(issues)
}

fn validate_c_symbol(sym: &str) -> Result<String, String> {
    let s = sym.trim();
    if s.is_empty() {
        return Ok("g_ecat_sii_image".to_string());
    }
    let mut chars = s.chars();
    let first = chars.next().unwrap();
    if !(first.is_ascii_alphabetic() || first == '_')
        || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(format!("C 数组符号名不合法：{}", sym));
    }
    Ok(s.to_string())
}

pub fn convert_esi_to_sii(req: &EsiConvertRequest) -> Result<EsiConvertResult, String> {
    let esi_p = Path::new(req.esi_path.trim());
    let bin_out = req
        .bin_out_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let hdr_out = req
        .c_header_out_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let cmp_bin = req
        .compare_bin_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if bin_out.is_none() && hdr_out.is_none() && cmp_bin.is_none() {
        return Err("请至少指定 SII 二进制输出、C 头文件输出或参考 BIN 对比路径之一".to_string());
    }

    let symbol = validate_c_symbol(&req.symbol)?;
    let (image, meta) = build_sii_image(
        esi_p,
        req.device_selector.as_deref(),
        req.eeprom_size,
        req.serial,
    )?;

    let mut protected: Vec<&Path> = vec![esi_p];
    if let Some(cb) = cmp_bin {
        protected.push(Path::new(cb));
    }

    if let Some(bo) = bin_out {
        let _ = write_idempotent_atomic(Path::new(bo), &image, true, &protected)?;
    }
    if let Some(ho) = hdr_out {
        let header_text = render_c_header(&image, esi_p, &meta, &symbol);
        let _ = write_idempotent_atomic(Path::new(ho), header_text.as_bytes(), true, &protected)?;
    }

    let mut compare_passed = None;
    let mut compare_summary = None;
    let mut compare_diffs = Vec::new();

    if let Some(cb) = cmp_bin {
        let ref_bytes = fs::read(cb)
            .map_err(|e| format!("读取参考 SII BIN 失败（{}）：{}", cb, e))?;
        let diffs = compare_sii_bins(&image, &ref_bytes, req.ignore_serial);
        if diffs.is_empty() {
            compare_passed = Some(true);
            compare_summary = Some(format!(
                "逐字节完全一致（{} 字节{}）",
                image.len(),
                if req.ignore_serial { "，已忽略序列号" } else { "" }
            ));
        } else {
            let sem_res = compare_sii_semantic(&image, &ref_bytes);
            for (off, g, r) in diffs.iter().take(64) {
                let gs = g.map(|b| format!("0x{:02X}", b)).unwrap_or_else(|| "EOF".to_string());
                let rs = r.map(|b| format!("0x{:02X}", b)).unwrap_or_else(|| "EOF".to_string());
                compare_diffs.push(format!("0x{:04X}: 生成={} 参考={}", off, gs, rs));
            }
            match sem_res {
                Ok(sem_issues) if sem_issues.is_empty() && req.semantic_compare => {
                    compare_passed = Some(true);
                    compare_summary = Some(format!(
                        "语义一致（仅 Strings 排序/填充存在 {} 处字节差异）",
                        diffs.len()
                    ));
                }
                Ok(sem_issues) if sem_issues.is_empty() => {
                    compare_passed = Some(false);
                    compare_summary = Some(format!(
                        "存在 {} 处字节差异（功能字段与字符串引用语义一致，仅 Strings 排序/填充不同）",
                        diffs.len()
                    ));
                }
                Ok(sem_issues) => {
                    compare_passed = Some(false);
                    compare_summary = Some(format!(
                        "发现 {} 处字节差异，语义核验失败：{}",
                        diffs.len(),
                        sem_issues.join("；")
                    ));
                }
                Err(e) => {
                    compare_passed = Some(false);
                    compare_summary = Some(format!(
                        "发现 {} 处字节差异，语义解析出错：{}",
                        diffs.len(),
                        e
                    ));
                }
            }
        }
    }

    Ok(EsiConvertResult {
        device_name: meta.device_name,
        sii_size: image.len(),
        bin_out_path: bin_out.map(ToString::to_string),
        c_header_out_path: hdr_out.map(ToString::to_string),
        bin_sha256: sha256_hex(&image),
        compare_passed,
        compare_summary,
        compare_diffs,
    })
}
