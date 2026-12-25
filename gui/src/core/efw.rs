use std::fs;
use std::path::{Path, PathBuf};

use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256, Sha512};
use zeroize::Zeroizing;

use crate::core::safe_io::{
    paths_refer_to_same_location, safe_write_file, write_new_file_strict,
};
use crate::types::{
    DerivedKeyInfo, InspectResult, NearbyConfig, PackPreviewRequest, PackPreviewResult,
    PackRequest, PackResult, ProfileConfig, ProfileMatchResult, UnpackResult,
};

pub const EFW_MAGIC: u32 = 0x5746_4345; // "ECFW" little-endian
pub const EFW_FORMAT_VERSION: u16 = 2;
pub const EFW_HEADER_LEN: u16 = 148;
pub const EFW_RESERVED_LEN: usize = 20;
pub const EFW_MAX_FILENAME_BYTES: usize = 31;

const SIG2_MAGIC: &[u8; 4] = b"SIG2";
const SIG2_VERSION: u16 = 1;
const SIG2_ALGO_UNSIGNED: u16 = 0;
const SIG2_ALGO_ED25519PH: u16 = 1;
const KEY_ID_DOMAIN: &[u8] = b"ECAT-EFW-KEY-ID-v1\0";
const SIG_V2_DOMAIN: &[u8] = b"ECAT-EFW-SIG-V2\0";

pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(data);
    hasher.finalize()
}

pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    hex::encode(digest)
}

pub fn compute_key_id(public_key: &[u8; 32]) -> [u8; 8] {
    let mut hasher = Sha256::new();
    hasher.update(KEY_ID_DOMAIN);
    hasher.update(public_key);
    let digest = hasher.finalize();
    let mut id = [0u8; 8];
    id.copy_from_slice(&digest[..8]);
    id
}

pub fn format_target_name(target_id: u16) -> Result<String, String> {
    match target_id {
        0 => Err("不支持的目标 ID：0（合法范围 1..65535）".to_string()),
        0x0001 => Ok("MCU".to_string()),
        0x0002 => Ok("FPGA".to_string()),
        0x0003 => Ok("SII".to_string()),
        0x0004 => Ok("EEPROM".to_string()),
        n => Ok(format!("T{:04X}", n)),
    }
}

pub fn parse_target_id(target_arg: &str) -> Result<u16, String> {
    let raw = target_arg.trim();
    match raw {
        "MCU" => return Ok(0x0001),
        "FPGA" => return Ok(0x0002),
        "SII" => return Ok(0x0003),
        "EEPROM" => return Ok(0x0004),
        _ => {}
    }

    let bytes = raw.as_bytes();
    if bytes.len() == 5
        && bytes[0] == b'T'
        && bytes[1..].iter().all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'))
    {
        let tid = u16::from_str_radix(&raw[1..], 16)
            .map_err(|_| format!("无效的目标标识：{}", target_arg))?;
        if tid >= 5 {
            return Ok(tid);
        }
        return Err(format!(
            "目标编码存在歧义：{}（1..4 请使用 MCU/FPGA/SII/EEPROM，5..65535 使用 T0005..TFFFF）",
            target_arg
        ));
    }

    if (raw.starts_with("0x") || raw.starts_with("0X"))
        && raw.len() > 2
        && raw[2..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        let tid = u64::from_str_radix(&raw[2..], 16)
            .map_err(|_| format!("目标 ID 超出合法范围 1..65535：{}", target_arg))?;
        if (1..=0xFFFF).contains(&tid) {
            return Ok(tid as u16);
        }
        return Err(format!("目标 ID 超出合法范围 1..65535：{}", target_arg));
    }

    if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) {
        let tid = raw
            .parse::<u64>()
            .map_err(|_| format!("目标 ID 超出合法范围 1..65535：{}", target_arg))?;
        if (1..=0xFFFF).contains(&tid) {
            return Ok(tid as u16);
        }
        return Err(format!("目标 ID 超出合法范围 1..65535：{}", target_arg));
    }

    Err(format!(
        "不支持的目标标识：{}（支持 MCU、FPGA、SII、EEPROM、T0005..TFFFF 或 1..65535）",
        target_arg
    ))
}

pub fn parse_u32_flexible(raw: &str, field_label: &str) -> Result<u32, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(format!("{}不能为空", field_label));
    }
    let val = if let Some(rest) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if rest.is_empty() {
            return Err(format!("{}格式无效：{}", field_label, raw));
        }
        u64::from_str_radix(rest, 16)
            .map_err(|_| format!("{}不是有效的十六进制整数：{}", field_label, raw))?
    } else if let Some(rest) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B")) {
        if rest.is_empty() {
            return Err(format!("{}格式无效：{}", field_label, raw));
        }
        u64::from_str_radix(rest, 2)
            .map_err(|_| format!("{}不是有效的二进制整数：{}", field_label, raw))?
    } else if let Some(rest) = s.strip_prefix("0o").or_else(|| s.strip_prefix("0O")) {
        if rest.is_empty() {
            return Err(format!("{}格式无效：{}", field_label, raw));
        }
        u64::from_str_radix(rest, 8)
            .map_err(|_| format!("{}不是有效的八进制整数：{}", field_label, raw))?
    } else {
        s.parse::<u64>()
            .map_err(|_| format!("{}不是有效的整数：{}", field_label, raw))?
    };

    if val > u32::MAX as u64 {
        return Err(format!("{}超出 32 位无符号整数范围：{}", field_label, raw));
    }
    Ok(val as u32)
}

pub fn parse_version_str(v_str: &str) -> Result<u32, String> {
    let mut s = v_str.trim();
    if s.is_empty() {
        return Err("版本号不能为空".to_string());
    }
    if let Some(rest) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        let val = u64::from_str_radix(rest, 16)
            .map_err(|_| format!("无效的十六进制版本号：{}", v_str))?;
        if val > u32::MAX as u64 {
            return Err(format!("版本号超出 32 位范围：{}", v_str));
        }
        return Ok(val as u32);
    }
    if s.bytes().all(|b| b.is_ascii_digit()) {
        let val = s
            .parse::<u64>()
            .map_err(|_| format!("版本号超出 32 位范围：{}", v_str))?;
        if val > u32::MAX as u64 {
            return Err(format!("版本号超出 32 位范围：{}", v_str));
        }
        return Ok(val as u32);
    }
    if let Some(rest) = s.strip_prefix('v').or_else(|| s.strip_prefix('V')) {
        s = rest;
    }
    let parts: Vec<&str> = s.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return Err(format!("版本号段数必须在 1~4 段之间：{}", v_str));
    }
    let mut vals = [0u32; 4];
    for (idx, part) in parts.iter().enumerate() {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("版本号包含非法字符：{}", v_str));
        }
        let n = part
            .parse::<u32>()
            .map_err(|_| format!("版本号分段数值无效：{}", v_str))?;
        if n > 255 {
            return Err(format!("版本号每段必须在 0..255 范围内：{}", v_str));
        }
        vals[idx] = n;
    }
    Ok((vals[0] << 24) | (vals[1] << 16) | (vals[2] << 8) | vals[3])
}

pub fn format_version_u32(val: u32) -> String {
    format!(
        "{}.{}.{}.{}",
        (val >> 24) & 0xFF,
        (val >> 16) & 0xFF,
        (val >> 8) & 0xFF,
        val & 0xFF
    )
}

pub fn validate_project_name(project_name: &str) -> Result<(), String> {
    if project_name.is_empty()
        || project_name == "."
        || project_name == ".."
        || project_name.contains('/')
        || project_name.contains('\\')
        || project_name.contains('\0')
    {
        return Err("工程名称不能为空，且不可包含路径分隔符或非法字符".to_string());
    }
    Ok(())
}

pub fn compute_padding_len(
    payload_len: u64,
    target_id: u16,
    foe_packet_size: u32,
) -> Result<usize, String> {
    if foe_packet_size == 0 {
        return Ok(0);
    }
    let total_len = (EFW_HEADER_LEN as u64)
        .checked_add(payload_len)
        .ok_or_else(|| "固件体积超出长度上限".to_string())?;
    if total_len.is_multiple_of(foe_packet_size as u64) {
        let pad_len: usize = if target_id == 0x0003 { 2 } else { 1 };
        if (pad_len as u32).is_multiple_of(foe_packet_size) {
            return Err(format!(
                "FoE 单包大小 {} 无法通过尾部补 {} 字节规避整数倍空包边界",
                foe_packet_size, pad_len
            ));
        }
        return Ok(pad_len);
    }
    Ok(0)
}

fn read_key_material(path: &Path, expected_len: usize, kind: &str) -> Result<Zeroizing<Vec<u8>>, String> {
    let raw = Zeroizing::new(
        fs::read(path).map_err(|e| format!("读取{}文件失败（{}）：{}", kind, path.display(), e))?,
    );
    if raw.len() == expected_len {
        return Ok(raw);
    }
    let trimmed = std::str::from_utf8(&raw)
        .map_err(|_| format!("{}必须为 {} 字节原始文件或 {} 位十六进制文本", kind, expected_len, expected_len * 2))?
        .trim();
    let decoded = Zeroizing::new(
        hex::decode(trimmed)
            .map_err(|_| format!("{}必须为 {} 字节原始文件或 {} 位十六进制文本", kind, expected_len, expected_len * 2))?,
    );
    if decoded.len() != expected_len {
        return Err(format!(
            "{}必须为 {} 字节原始文件或 {} 位十六进制文本",
            kind,
            expected_len,
            expected_len * 2
        ));
    }
    Ok(decoded)
}

pub fn derive_public_key(
    signing_key_path: &str,
    public_key_out_path: Option<&str>,
) -> Result<DerivedKeyInfo, String> {
    let seed_path = Path::new(signing_key_path);
    let seed_vec = read_key_material(seed_path, 32, "Ed25519 私钥种子")?;
    let mut seed_arr = Zeroizing::new([0u8; 32]);
    seed_arr.copy_from_slice(&seed_vec);

    let signing_key = SigningKey::from_bytes(&seed_arr);
    let verifying_key = signing_key.verifying_key();
    let pub_bytes: [u8; 32] = verifying_key.to_bytes();
    let key_id = compute_key_id(&pub_bytes);

    let saved_path = if let Some(out_str) = public_key_out_path.filter(|s| !s.trim().is_empty()) {
        let out_path = Path::new(out_str);
        write_new_file_strict(out_path, &pub_bytes, &[seed_path])?;
        Some(out_str.to_string())
    } else {
        None
    };

    Ok(DerivedKeyInfo {
        key_id_hex: hex::encode(key_id),
        public_key_hex: hex::encode(pub_bytes),
        saved_path,
    })
}

pub struct EfwBuildParams<'a> {
    pub project_id: u32,
    pub hardware_id: u32,
    pub hw_ver_min: u16,
    pub hw_ver_max: u16,
    pub target_id: u16,
    pub fw_version: u32,
    pub min_allow_version: u32,
    pub bin_data: &'a [u8],
    pub foe_packet_size: u32,
    pub signing_seed: Option<&'a [u8; 32]>,
}

pub struct BuiltEfw {
    pub bytes: Vec<u8>,
    pub padding_bytes: usize,
    pub header_crc: u32,
    pub payload_crc: u32,
    pub key_id: Option<[u8; 8]>,
    pub public_key: Option<[u8; 32]>,
}

pub fn build_efw_bytes(params: &EfwBuildParams<'_>) -> Result<BuiltEfw, String> {
    let EfwBuildParams {
        project_id,
        hardware_id,
        hw_ver_min,
        hw_ver_max,
        target_id,
        fw_version,
        min_allow_version,
        bin_data,
        foe_packet_size,
        signing_seed,
    } = *params;
    if hw_ver_min > hw_ver_max {
        return Err("硬件版本下限不能大于硬件版本上限".to_string());
    }
    if min_allow_version > fw_version {
        return Err("防回滚最低允许版本不能高于当前固件版本".to_string());
    }
    if target_id == 0 {
        return Err("目标 ID 必须在 1..65535 范围内".to_string());
    }
    if bin_data.is_empty() {
        return Err("固件载荷不能为空（0 字节）".to_string());
    }

    let pad_len = compute_padding_len(bin_data.len() as u64, target_id, foe_packet_size)?;
    let payload_len_u64 = (bin_data.len() as u64)
        .checked_add(pad_len as u64)
        .ok_or_else(|| "固件载荷长度溢出".to_string())?;
    if payload_len_u64 > u32::MAX as u64 {
        return Err("固件载荷超过 4 GiB 格式上限".to_string());
    }
    let payload_len = payload_len_u64 as u32;

    let mut payload = Vec::with_capacity(payload_len as usize);
    payload.extend_from_slice(bin_data);
    if pad_len > 0 {
        payload.resize(payload.len() + pad_len, 0xFF);
    }

    let payload_crc = crc32_ieee(&payload);
    let flags: u16 = 0;

    let mut header = [0u8; EFW_HEADER_LEN as usize];
    header[0..4].copy_from_slice(&EFW_MAGIC.to_le_bytes());
    header[4..6].copy_from_slice(&EFW_FORMAT_VERSION.to_le_bytes());
    header[6..8].copy_from_slice(&EFW_HEADER_LEN.to_le_bytes());
    header[8..12].copy_from_slice(&project_id.to_le_bytes());
    header[12..16].copy_from_slice(&hardware_id.to_le_bytes());
    header[16..18].copy_from_slice(&hw_ver_min.to_le_bytes());
    header[18..20].copy_from_slice(&hw_ver_max.to_le_bytes());
    header[20..22].copy_from_slice(&target_id.to_le_bytes());
    header[22..24].copy_from_slice(&flags.to_le_bytes());
    header[24..28].copy_from_slice(&fw_version.to_le_bytes());
    header[28..32].copy_from_slice(&min_allow_version.to_le_bytes());
    header[32..36].copy_from_slice(&payload_len.to_le_bytes());
    header[36..40].copy_from_slice(&payload_crc.to_le_bytes());
    // bytes 40..60 reserved (zero)

    header[60..64].copy_from_slice(SIG2_MAGIC);
    header[64..66].copy_from_slice(&SIG2_VERSION.to_le_bytes());

    let (key_id_opt, pub_key_opt) = if let Some(seed) = signing_seed {
        let signing_key = SigningKey::from_bytes(seed);
        let pub_bytes = signing_key.verifying_key().to_bytes();
        let key_id = compute_key_id(&pub_bytes);

        header[66..68].copy_from_slice(&SIG2_ALGO_ED25519PH.to_le_bytes());
        header[68..70].copy_from_slice(&64u16.to_le_bytes());
        header[70..72].copy_from_slice(&8u16.to_le_bytes());
        header[72..80].copy_from_slice(&key_id);

        let mut prehash = Sha512::new();
        prehash.update(SIG_V2_DOMAIN);
        prehash.update(&header[0..80]);
        prehash.update(&payload);

        let sig = signing_key
            .sign_prehashed(prehash, None)
            .map_err(|e| format!("Ed25519ph 签名计算失败：{}", e))?;
        header[80..144].copy_from_slice(&sig.to_bytes());
        (Some(key_id), Some(pub_bytes))
    } else {
        header[66..68].copy_from_slice(&SIG2_ALGO_UNSIGNED.to_le_bytes());
        header[68..70].copy_from_slice(&0u16.to_le_bytes());
        header[70..72].copy_from_slice(&0u16.to_le_bytes());
        // bytes 72..144 remain zero
        (None, None)
    };

    let header_crc = crc32_ieee(&header[0..144]);
    header[144..148].copy_from_slice(&header_crc.to_le_bytes());

    let mut out = Vec::with_capacity(header.len() + payload.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&payload);

    Ok(BuiltEfw {
        bytes: out,
        padding_bytes: pad_len,
        header_crc,
        payload_crc,
        key_id: key_id_opt,
        public_key: pub_key_opt,
    })
}

pub fn preview_pack(req: &PackPreviewRequest) -> PackPreviewResult {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    if let Err(e) = validate_project_name(&req.project_name) {
        errors.push(e);
    }

    if let Err(e) = parse_u32_flexible(&req.project_id, "工程 ID") {
        errors.push(e);
    }
    if let Err(e) = parse_u32_flexible(&req.hardware_id, "硬件 ID") {
        errors.push(e);
    }
    if req.hw_ver_min > req.hw_ver_max {
        errors.push("硬件版本下限不能大于上限".to_string());
    }

    let target_parsed = parse_target_id(&req.target);
    let (target_id, target_canonical) = match target_parsed {
        Ok(tid) => {
            let canon = format_target_name(tid).ok();
            (Some(tid), canon)
        }
        Err(e) => {
            errors.push(e);
            (None, None)
        }
    };

    let fw_ver_parsed = parse_version_str(&req.fw_version);
    let fw_version_formatted = match &fw_ver_parsed {
        Ok(v) => Some(format_version_u32(*v)),
        Err(e) => {
            errors.push(e.clone());
            None
        }
    };

    let min_ver_parsed = parse_version_str(&req.min_allow_version);
    match (&fw_ver_parsed, &min_ver_parsed) {
        (Ok(fw), Ok(min_v)) => {
            if *min_v > *fw {
                errors.push("防回滚最低允许版本不能高于当前固件版本".to_string());
            } else if *min_v > 0 {
                warnings.push(format!(
                    "已设置防回滚下限 V{}，刷入设备后低于此版本的固件将被拒绝",
                    format_version_u32(*min_v)
                ));
            }
        }
        (_, Err(e)) => errors.push(format!("防回滚版本号无效：{}", e)),
        _ => {}
    }

    let proj_display = if req.project_name.is_empty() {
        "PROJECT"
    } else {
        req.project_name.as_str()
    };
    let target_display = target_canonical.as_deref().unwrap_or(req.target.trim());
    let ver_display = fw_version_formatted
        .as_deref()
        .unwrap_or(req.fw_version.trim());
    let canonical_filename = format!("{}_{}_V{}.efw", proj_display, target_display, ver_display);
    let filename_bytes = canonical_filename.len();

    let custom_out = req
        .custom_out_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let filename_valid = validate_project_name(&req.project_name).is_ok()
        && target_canonical.is_some()
        && fw_version_formatted.is_some()
        && filename_bytes <= EFW_MAX_FILENAME_BYTES;

    if filename_bytes > EFW_MAX_FILENAME_BYTES && custom_out.is_none() {
        errors.push(format!(
            "规范 FoE 文件名长度为 {} 字节，超出 31 字节上限，请缩短工程名称",
            filename_bytes
        ));
    } else if filename_bytes > EFW_MAX_FILENAME_BYTES {
        warnings.push(format!(
            "规范文件名长度 {} 字节超出 31 字节，TwinCAT FoE 请求名将无法直接使用",
            filename_bytes
        ));
    }

    if let Some(custom) = custom_out {
        if let Some(name) = Path::new(custom).file_name().and_then(|s| s.to_str()) {
            if name.len() > EFW_MAX_FILENAME_BYTES {
                warnings.push(format!(
                    "自定义输出文件名长度为 {} 字节，超过 TwinCAT FoE 31 字节上限",
                    name.len()
                ));
            }
            if !name.ends_with(".efw") {
                warnings.push("自定义输出文件名未以 .efw 结尾，TwinCAT 升级时易导致文件名路由失败".to_string());
            }
        }
    }

    let resolved_out_path = if let Some(custom) = custom_out {
        Some(custom.to_string())
    } else if let Some(out_dir) = req
        .out_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(
            Path::new(out_dir)
                .join(&canonical_filename)
                .to_string_lossy()
                .into_owned(),
        )
    } else if let Some(bin_p) = req
        .bin_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let base_dir = Path::new(bin_p)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        Some(
            base_dir
                .join(&canonical_filename)
                .to_string_lossy()
                .into_owned(),
        )
    } else {
        None
    };

    let mut bin_size = None;
    let mut padding_bytes = 0usize;
    let mut final_payload_size = None;
    let mut final_total_size = None;

    if let Some(bin_p) = req
        .bin_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match fs::metadata(bin_p) {
            Ok(meta) if meta.is_file() => {
                let sz = meta.len();
                bin_size = Some(sz);
                if sz == 0 {
                    errors.push("输入固件文件为空（0 字节），无法打包".to_string());
                } else {
                    if let Some(max_sz) = req.max_size_bytes {
                        if max_sz > 0 && sz > max_sz {
                            warnings.push(format!(
                                "固件体积（{} B）超出模板分区上限（{} B）",
                                sz, max_sz
                            ));
                        }
                    }
                    if target_id == Some(0x0003) && !sz.is_multiple_of(2) {
                        warnings.push(
                            "SII EEPROM 载荷长度为奇数字节，建议确认是否满足 2 字节对齐要求"
                                .to_string(),
                        );
                    }
                    let tid_for_pad = target_id.unwrap_or(0x0001);
                    match compute_padding_len(sz, tid_for_pad, req.foe_packet_size) {
                        Ok(pad) => {
                            padding_bytes = pad;
                            let fp = sz + pad as u64;
                            let ft = EFW_HEADER_LEN as u64 + fp;
                            final_payload_size = Some(fp);
                            final_total_size = Some(ft);
                            if pad > 0 {
                                warnings.push(format!(
                                    "容器总长恰为 FoE 单包 {} 字节的整数倍，将在尾部自动补 {} 字节 0xFF 规避 SOES 零长度结束包",
                                    req.foe_packet_size, pad
                                ));
                            }
                        }
                        Err(e) => errors.push(e),
                    }
                }
            }
            Ok(_) => errors.push("所选固件路径不是普通文件".to_string()),
            Err(_) => errors.push(format!("找不到输入固件文件：{}", bin_p)),
        }
    }

    PackPreviewResult {
        canonical_filename,
        filename_bytes,
        filename_valid,
        resolved_out_path,
        bin_size,
        padding_bytes,
        final_payload_size,
        final_total_size,
        target_id,
        target_canonical,
        fw_version_formatted,
        errors,
        warnings,
    }
}

pub fn pack_efw(req: &PackRequest) -> Result<PackResult, String> {
    let bin_path_str = req.bin_path.trim();
    if bin_path_str.is_empty() {
        return Err("请先选择输入固件文件（.bin）".to_string());
    }
    let bin_path = Path::new(bin_path_str);
    let bin_data = fs::read(bin_path)
        .map_err(|e| format!("读取固件文件 {} 失败：{}", bin_path.display(), e))?;
    if bin_data.is_empty() {
        return Err("固件载荷不能为空（0 字节）".to_string());
    }

    let project_id = parse_u32_flexible(&req.project_id, "工程 ID")?;
    let hardware_id = parse_u32_flexible(&req.hardware_id, "硬件 ID")?;
    let target_id = parse_target_id(&req.target)?;
    let target_canonical = format_target_name(target_id)?;
    let fw_version = parse_version_str(&req.fw_version)?;
    let fw_version_formatted = format_version_u32(fw_version);
    let min_allow_version = parse_version_str(&req.min_allow_version)?;

    let signing_key_str = req
        .signing_key_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let public_key_out_str = req
        .public_key_out_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if public_key_out_str.is_some() && signing_key_str.is_none() {
        return Err("导出公钥路径必须配合 Ed25519 私钥文件使用".to_string());
    }

    let out_path_buf: PathBuf = if let Some(explicit) = req
        .out_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        PathBuf::from(explicit)
    } else {
        validate_project_name(&req.project_name)?;
        let auto_name = format!(
            "{}_{}_V{}.efw",
            req.project_name, target_canonical, fw_version_formatted
        );
        if auto_name.len() > EFW_MAX_FILENAME_BYTES {
            return Err(format!(
                "自动生成的 FoE 文件名长度为 {} 字节，超过 31 字节上限，请缩短工程名称",
                auto_name.len()
            ));
        }
        let dir = if let Some(od) = req
            .out_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            PathBuf::from(od)
        } else {
            bin_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .to_path_buf()
        };
        dir.join(auto_name)
    };

    if let Some(pk_out) = public_key_out_str {
        if paths_refer_to_same_location(Path::new(pk_out), &out_path_buf) {
            return Err("公钥输出路径不能与 .efw 固件输出路径指向同一文件".to_string());
        }
        if fs::symlink_metadata(pk_out).is_ok() {
            return Err(format!("拒绝覆盖已存在的公钥输出文件：{}", pk_out));
        }
    }

    let seed_holder: Option<Zeroizing<[u8; 32]>> = if let Some(sk_str) = signing_key_str {
        let seed_vec = read_key_material(Path::new(sk_str), 32, "Ed25519 私钥种子")?;
        let mut arr = Zeroizing::new([0u8; 32]);
        arr.copy_from_slice(&seed_vec);
        Some(arr)
    } else {
        None
    };

    let built = build_efw_bytes(&EfwBuildParams {
        project_id,
        hardware_id,
        hw_ver_min: req.hw_ver_min,
        hw_ver_max: req.hw_ver_max,
        target_id,
        fw_version,
        min_allow_version,
        bin_data: &bin_data,
        foe_packet_size: req.foe_packet_size,
        signing_seed: seed_holder.as_deref(),
    })?;
    let BuiltEfw {
        bytes: efw_bytes,
        padding_bytes,
        header_crc,
        payload_crc,
        key_id: key_id_opt,
        public_key: pub_key_opt,
    } = built;

    // Build protected inputs list
    let mut protected_inputs: Vec<&Path> = vec![bin_path];
    if let Some(sk_str) = signing_key_str {
        protected_inputs.push(Path::new(sk_str));
    }

    // Write optional public key first; roll it back if writing the .efw fails.
    let mut created_pub_key_path: Option<PathBuf> = None;
    if let (Some(pk_out_str), Some(pub_bytes)) = (public_key_out_str, pub_key_opt) {
        let pk_path = PathBuf::from(pk_out_str);
        write_new_file_strict(&pk_path, &pub_bytes, &protected_inputs)?;
        created_pub_key_path = Some(pk_path);
    }

    if let Err(e) = safe_write_file(&out_path_buf, &efw_bytes, req.overwrite, &protected_inputs) {
        if let Some(pk_path) = created_pub_key_path {
            let _ = fs::remove_file(pk_path);
        }
        return Err(e);
    }

    let foe_filename = out_path_buf
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let filename_bytes = foe_filename.len();
    let payload_size = (bin_data.len() + padding_bytes) as u64;
    let total_size = efw_bytes.len() as u64;
    let file_sha256 = sha256_hex(&efw_bytes);

    Ok(PackResult {
        out_path: out_path_buf.to_string_lossy().into_owned(),
        foe_filename,
        filename_bytes,
        target_canonical,
        target_id,
        fw_version_formatted,
        payload_size,
        padding_bytes,
        total_size,
        header_crc32: format!("0x{:08X}", header_crc),
        payload_crc32: format!("0x{:08X}", payload_crc),
        file_sha256,
        signed: key_id_opt.is_some(),
        key_id_hex: key_id_opt.map(hex::encode),
        public_key_out_path: public_key_out_str.map(ToString::to_string),
    })
}

struct ParsedEfw<'a> {
    format_version: u16,
    header_length: u16,
    project_id: u32,
    hardware_id: u32,
    hw_ver_min: u16,
    hw_ver_max: u16,
    target_id: u16,
    target_canonical: String,
    fw_version: u32,
    min_allow_version: u32,
    payload_length: u32,
    header_crc: u32,
    payload_crc: u32,
    is_signed: bool,
    key_id: [u8; 8],
    signature: [u8; 64],
    signed_prefix: &'a [u8],
    payload: &'a [u8],
}

fn parse_and_validate_efw(data: &[u8]) -> Result<ParsedEfw<'_>, String> {
    if data.len() < 8 {
        return Err(format!("文件过小（{} 字节），不是合法的 EFW 容器", data.len()));
    }
    let magic = u32::from_le_bytes(data[0..4].try_into().unwrap());
    let format_version = u16::from_le_bytes(data[4..6].try_into().unwrap());
    let header_length = u16::from_le_bytes(data[6..8].try_into().unwrap());

    if magic != EFW_MAGIC {
        return Err(format!(
            "魔数不匹配：期望 0x{:08X}（ECFW），实际 0x{:08X}",
            EFW_MAGIC, magic
        ));
    }
    if format_version != EFW_FORMAT_VERSION {
        return Err(format!(
            "不支持的 EFW 格式版本：v{}（当前仅支持 v{}）",
            format_version, EFW_FORMAT_VERSION
        ));
    }
    if header_length != EFW_HEADER_LEN {
        return Err(format!(
            "EFW v{} 头部长度必须为 {} 字节，实际 {} 字节",
            format_version, EFW_HEADER_LEN, header_length
        ));
    }
    let hdr_len = header_length as usize;
    if data.len() < hdr_len {
        return Err(format!(
            "文件长度（{} 字节）小于声明的头部长度（{} 字节）",
            data.len(),
            hdr_len
        ));
    }

    let expected_header_crc = u32::from_le_bytes(data[hdr_len - 4..hdr_len].try_into().unwrap());
    let calc_header_crc = crc32_ieee(&data[..hdr_len - 4]);
    if calc_header_crc != expected_header_crc {
        return Err(format!(
            "Header CRC32 校验失败：期望 0x{:08X}，实算 0x{:08X}",
            expected_header_crc, calc_header_crc
        ));
    }

    let project_id = u32::from_le_bytes(data[8..12].try_into().unwrap());
    let hardware_id = u32::from_le_bytes(data[12..16].try_into().unwrap());
    let hw_ver_min = u16::from_le_bytes(data[16..18].try_into().unwrap());
    let hw_ver_max = u16::from_le_bytes(data[18..20].try_into().unwrap());
    let target_id = u16::from_le_bytes(data[20..22].try_into().unwrap());
    let flags = u16::from_le_bytes(data[22..24].try_into().unwrap());
    let fw_version = u32::from_le_bytes(data[24..28].try_into().unwrap());
    let min_allow_version = u32::from_le_bytes(data[28..32].try_into().unwrap());
    let payload_length = u32::from_le_bytes(data[32..36].try_into().unwrap());
    let payload_crc = u32::from_le_bytes(data[36..40].try_into().unwrap());

    if data[40..60].iter().any(|&b| b != 0) {
        return Err("头部保留区（字节 40..59）存在非零字节".to_string());
    }
    if flags != 0 {
        return Err(format!("头部 flags 必须为 0，实际 0x{:04X}", flags));
    }

    let ext_magic = &data[60..64];
    let ext_version = u16::from_le_bytes(data[64..66].try_into().unwrap());
    let algorithm = u16::from_le_bytes(data[66..68].try_into().unwrap());
    let sig_len = u16::from_le_bytes(data[68..70].try_into().unwrap());
    let key_id_len = u16::from_le_bytes(data[70..72].try_into().unwrap());

    if ext_magic != SIG2_MAGIC
        || ext_version != SIG2_VERSION
        || (algorithm != SIG2_ALGO_UNSIGNED && algorithm != SIG2_ALGO_ED25519PH)
    {
        return Err("不支持的签名扩展头格式或签名算法".to_string());
    }
    if (algorithm == SIG2_ALGO_UNSIGNED
        && (sig_len != 0 || key_id_len != 0 || data[72..144].iter().any(|&b| b != 0)))
        || (algorithm == SIG2_ALGO_ED25519PH && (sig_len != 64 || key_id_len != 8))
    {
        return Err("签名扩展字段长度非法或未用区存在非零字节".to_string());
    }

    if hw_ver_min > hw_ver_max || min_allow_version > fw_version {
        return Err("头部硬件版本范围或防回滚版本号范围非法".to_string());
    }
    if target_id == 0 {
        return Err("不支持的目标 ID：0".to_string());
    }
    if payload_length == 0 {
        return Err("固件载荷不能为空（payload_length = 0）".to_string());
    }

    let expected_total = hdr_len
        .checked_add(payload_length as usize)
        .ok_or_else(|| "固件总长度计算溢出".to_string())?;
    if data.len() != expected_total {
        return Err(format!(
            "文件总长度不匹配：头部声明 {} 字节，实际 {} 字节",
            expected_total,
            data.len()
        ));
    }

    let payload = &data[hdr_len..];
    let calc_payload_crc = crc32_ieee(payload);
    if calc_payload_crc != payload_crc {
        return Err(format!(
            "Payload CRC32 校验失败：期望 0x{:08X}，实算 0x{:08X}",
            payload_crc, calc_payload_crc
        ));
    }

    let mut key_id = [0u8; 8];
    key_id.copy_from_slice(&data[72..80]);
    let mut signature = [0u8; 64];
    signature.copy_from_slice(&data[80..144]);
    let target_canonical = format_target_name(target_id)?;

    Ok(ParsedEfw {
        format_version,
        header_length,
        project_id,
        hardware_id,
        hw_ver_min,
        hw_ver_max,
        target_id,
        target_canonical,
        fw_version,
        min_allow_version,
        payload_length,
        header_crc: expected_header_crc,
        payload_crc,
        is_signed: algorithm == SIG2_ALGO_ED25519PH,
        key_id,
        signature,
        signed_prefix: &data[0..80],
        payload,
    })
}

fn verify_signature_status(
    parsed: &ParsedEfw<'_>,
    public_key_path: Option<&str>,
) -> Result<(String, String), String> {
    let pk_str = public_key_path.map(str::trim).filter(|s| !s.is_empty());
    match (parsed.is_signed, pk_str) {
        (false, None) => Ok((
            "unsigned".to_string(),
            "未签名（仅完成 EFW 结构与 CRC32 校验）".to_string(),
        )),
        (false, Some(_)) => Ok((
            "invalid".to_string(),
            "固件未签名，但已指定验签公钥（拒绝无签名降级）".to_string(),
        )),
        (true, None) => Ok((
            "present_unverified".to_string(),
            "包含 Ed25519ph 签名（尚未提供公钥验证）".to_string(),
        )),
        (true, Some(pk_p)) => {
            let pk_vec = read_key_material(Path::new(pk_p), 32, "Ed25519 公钥")?;
            let mut pk_arr = [0u8; 32];
            pk_arr.copy_from_slice(&pk_vec);
            let actual_key_id = compute_key_id(&pk_arr);
            if actual_key_id != parsed.key_id {
                return Ok((
                    "invalid".to_string(),
                    format!(
                        "公钥 Key ID 不匹配（固件 {}，公钥 {}）",
                        hex::encode(parsed.key_id),
                        hex::encode(actual_key_id)
                    ),
                ));
            }
            let vk = match VerifyingKey::from_bytes(&pk_arr) {
                Ok(v) => v,
                Err(_) => {
                    return Ok((
                        "invalid".to_string(),
                        "公钥编码无效，无法完成 Ed25519ph 验签".to_string(),
                    ))
                }
            };
            let sig = Signature::from_bytes(&parsed.signature);
            let mut prehash = Sha512::new();
            prehash.update(SIG_V2_DOMAIN);
            prehash.update(parsed.signed_prefix);
            prehash.update(parsed.payload);
            if vk.verify_prehashed(prehash, None, &sig).is_ok() {
                Ok((
                    "verified".to_string(),
                    "Ed25519ph 公钥验签通过".to_string(),
                ))
            } else {
                Ok((
                    "invalid".to_string(),
                    "Ed25519ph 签名验证失败（镜像被篡改或签名无效）".to_string(),
                ))
            }
        }
    }
}

/// Reverse-parse `<PROJECT>_<TARGET>_V<VER>.efw` filename.
fn parse_foe_filename(filename: &str) -> Option<(&str, &str, &str)> {
    let stem = filename.strip_suffix(".efw")?;
    let v_pos = stem.rfind("_V")?;
    let ver_part = &stem[v_pos + 2..];
    let before_v = &stem[..v_pos];
    let t_pos = before_v.rfind('_')?;
    let proj_part = &before_v[..t_pos];
    let target_part = &before_v[t_pos + 1..];
    if proj_part.is_empty() || target_part.is_empty() || ver_part.is_empty() {
        return None;
    }
    Some((proj_part, target_part, ver_part))
}

fn evaluate_filename_match(
    actual_filename: &str,
    parsed: &ParsedEfw<'_>,
    expected_profile: Option<&ProfileConfig>,
) -> (String, String, String) {
    let fw_ver_str = format_version_u32(parsed.fw_version);
    let expected_suffix = format!("_{}_V{}.efw", parsed.target_canonical, fw_ver_str);

    if actual_filename.len() > EFW_MAX_FILENAME_BYTES {
        return (
            expected_suffix,
            "error".to_string(),
            format!(
                "文件名长度 {} 字节，超出 TwinCAT/FoE 31 字节上限",
                actual_filename.len()
            ),
        );
    }
    if !actual_filename.ends_with(".efw") {
        return (
            expected_suffix,
            "error".to_string(),
            "文件名缺少 .efw 后缀，TwinCAT 下载时可能被设备拒绝".to_string(),
        );
    }

    let Some((proj_part, target_part, ver_part)) = parse_foe_filename(actual_filename) else {
        return (
            expected_suffix.clone(),
            "warn".to_string(),
            format!(
                "文件名不符合 <工程名>_<目标>_V<版本>.efw 规范（期望后缀 {}）",
                expected_suffix
            ),
        );
    };

    if target_part != parsed.target_canonical {
        return (
            expected_suffix,
            "error".to_string(),
            format!(
                "文件名目标（{}）与固件头目标（{}）不一致",
                target_part, parsed.target_canonical
            ),
        );
    }

    match parse_version_str(ver_part) {
        Ok(fn_ver) if fn_ver != parsed.fw_version => {
            return (
                expected_suffix,
                "error".to_string(),
                format!(
                    "文件名版本（V{}）与固件头版本（V{}）不一致",
                    format_version_u32(fn_ver),
                    fw_ver_str
                ),
            );
        }
        Err(_) => {
            return (
                expected_suffix,
                "error".to_string(),
                format!("文件名版本号段无法解析：V{}", ver_part),
            );
        }
        _ => {}
    }

    if let Some(prof) = expected_profile {
        if !prof.project_name.trim().is_empty() && proj_part != prof.project_name.trim() {
            return (
                expected_suffix,
                "error".to_string(),
                format!(
                    "文件名工程前缀（{}）与预期模板工程名（{}）不一致",
                    proj_part,
                    prof.project_name.trim()
                ),
            );
        }
    }

    if ver_part != fw_ver_str {
        return (
            expected_suffix.clone(),
            "warn".to_string(),
            format!(
                "文件名版本为简写形式 V{}，建议使用标准四段后缀 {}",
                ver_part, expected_suffix
            ),
        );
    }

    (
        expected_suffix,
        "ok".to_string(),
        format!(
            "文件名与固件头目标、版本及 31 字节限制一致（{}/31 B）",
            actual_filename.len()
        ),
    )
}

fn check_against_profile(
    parsed: &ParsedEfw<'_>,
    actual_filename: &str,
    prof: &ProfileConfig,
) -> ProfileMatchResult {
    let mut mismatches = Vec::new();

    if let Ok(exp_pid) = parse_u32_flexible(&prof.project_id, "模板工程 ID") {
        if exp_pid != parsed.project_id {
            mismatches.push(format!(
                "工程 ID 不一致：期望 0x{:08X}，实际 0x{:08X}",
                exp_pid, parsed.project_id
            ));
        }
    } else {
        mismatches.push(format!("模板工程 ID 格式无效：{}", prof.project_id));
    }

    if let Ok(exp_hid) = parse_u32_flexible(&prof.hardware_id, "模板硬件 ID") {
        if exp_hid != parsed.hardware_id {
            mismatches.push(format!(
                "硬件 ID 不一致：期望 0x{:08X}，实际 0x{:08X}",
                exp_hid, parsed.hardware_id
            ));
        }
    } else {
        mismatches.push(format!("模板硬件 ID 格式无效：{}", prof.hardware_id));
    }

    if parsed.hw_ver_min > prof.hw_ver_min || parsed.hw_ver_max < prof.hw_ver_max {
        mismatches.push(format!(
            "硬件兼容版本范围不覆盖模板要求：期望覆盖 [{}, {}]，固件声明 [{}, {}]",
            prof.hw_ver_min, prof.hw_ver_max, parsed.hw_ver_min, parsed.hw_ver_max
        ));
    }

    if let Ok(exp_tid) = parse_target_id(&prof.target) {
        if exp_tid != parsed.target_id {
            let exp_name = format_target_name(exp_tid).unwrap_or_else(|_| prof.target.clone());
            mismatches.push(format!(
                "目标分区不一致：期望 {} (0x{:04X})，实际 {} (0x{:04X})",
                exp_name, exp_tid, parsed.target_canonical, parsed.target_id
            ));
        }
    } else {
        mismatches.push(format!("模板目标配置无效：{}", prof.target));
    }

    if !prof.project_name.trim().is_empty() {
        if let Some((proj_part, _, _)) = parse_foe_filename(actual_filename) {
            if proj_part != prof.project_name.trim() {
                mismatches.push(format!(
                    "文件名工程前缀不一致：期望 {}，实际 {}",
                    prof.project_name.trim(),
                    proj_part
                ));
            }
        }
    }

    if let Ok(min_floor) = parse_version_str(&prof.min_allow_version) {
        if min_floor > 0 && parsed.fw_version < min_floor {
            mismatches.push(format!(
                "固件版本 V{} 低于模板最低允许版本 V{}",
                format_version_u32(parsed.fw_version),
                format_version_u32(min_floor)
            ));
        }
    }

    ProfileMatchResult {
        passed: mismatches.is_empty(),
        mismatches,
    }
}

pub fn inspect_efw(
    efw_path: &str,
    public_key_path: Option<&str>,
    expected_profile: Option<&ProfileConfig>,
) -> Result<InspectResult, String> {
    let path = Path::new(efw_path);
    let data =
        fs::read(path).map_err(|e| format!("读取 .efw 文件失败（{}）：{}", path.display(), e))?;
    let parsed = parse_and_validate_efw(&data)?;
    let (signature_status, signature_message) = verify_signature_status(&parsed, public_key_path)?;

    let actual_filename = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let (expected_suffix, filename_match_status, filename_match_message) =
        evaluate_filename_match(&actual_filename, &parsed, expected_profile);

    let profile_check = expected_profile.map(|p| check_against_profile(&parsed, &actual_filename, p));

    Ok(InspectResult {
        efw_path: efw_path.to_string(),
        actual_filename,
        expected_suffix,
        filename_match_status,
        filename_match_message,
        format_version: parsed.format_version,
        header_length: parsed.header_length,
        project_id: format!("0x{:08X}", parsed.project_id),
        hardware_id: format!("0x{:08X}", parsed.hardware_id),
        hw_ver_min: parsed.hw_ver_min,
        hw_ver_max: parsed.hw_ver_max,
        target_id: parsed.target_id,
        target_canonical: parsed.target_canonical,
        fw_version_formatted: format_version_u32(parsed.fw_version),
        fw_version_hex: format!("0x{:08X}", parsed.fw_version),
        min_allow_version_formatted: format_version_u32(parsed.min_allow_version),
        min_allow_version_hex: format!("0x{:08X}", parsed.min_allow_version),
        payload_length: parsed.payload_length as u64,
        total_size: data.len() as u64,
        header_crc32: format!("0x{:08X}", parsed.header_crc),
        payload_crc32: format!("0x{:08X}", parsed.payload_crc),
        file_sha256: sha256_hex(&data),
        signature_status,
        signature_message,
        key_id_hex: if parsed.is_signed {
            Some(hex::encode(parsed.key_id))
        } else {
            None
        },
        profile_check,
    })
}

pub fn unpack_efw(
    efw_path: &str,
    out_bin_path: &str,
    overwrite: bool,
    public_key_path: Option<&str>,
) -> Result<UnpackResult, String> {
    let efw_p = Path::new(efw_path);
    let data =
        fs::read(efw_p).map_err(|e| format!("读取 .efw 文件失败（{}）：{}", efw_p.display(), e))?;
    let parsed = parse_and_validate_efw(&data)?;
    let (sig_status, sig_msg) = verify_signature_status(&parsed, public_key_path)?;
    if public_key_path.map(str::trim).filter(|s| !s.is_empty()).is_some()
        && sig_status != "verified"
    {
        return Err(sig_msg);
    }

    let mut protected: Vec<&Path> = vec![efw_p];
    if let Some(pk) = public_key_path.map(str::trim).filter(|s| !s.is_empty()) {
        protected.push(Path::new(pk));
    }
    let out_p = Path::new(out_bin_path);
    safe_write_file(out_p, parsed.payload, overwrite, &protected)?;

    Ok(UnpackResult {
        out_bin_path: out_bin_path.to_string(),
        payload_length: parsed.payload.len() as u64,
        payload_sha256: sha256_hex(parsed.payload),
    })
}

fn value_as_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn value_as_u16(v: &Value, field: &str) -> Result<u16, String> {
    if let Some(u) = v.as_u64() {
        return u16::try_from(u).map_err(|_| format!("{} 超出 0..65535 范围", field));
    }
    if let Some(s) = v.as_str() {
        let n = parse_u32_flexible(s, field)?;
        return u16::try_from(n).map_err(|_| format!("{} 超出 0..65535 范围", field));
    }
    Err(format!("{} 字段类型无效", field))
}

fn value_as_u32(v: &Value, field: &str) -> Result<u32, String> {
    if let Some(u) = v.as_u64() {
        return u32::try_from(u).map_err(|_| format!("{} 超出 32 位整数范围", field));
    }
    if let Some(s) = v.as_str() {
        return parse_u32_flexible(s, field);
    }
    Err(format!("{} 字段类型无效", field))
}

pub fn import_efw_json(path: &str) -> Result<ProfileConfig, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("读取配置文件 {} 失败：{}", path, e))?;
    let val: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("解析 JSON 配置文件失败：{}", e))?;
    let obj = val
        .as_object()
        .ok_or_else(|| "ecat-efw.json 根节点必须为 JSON 对象".to_string())?;

    let project_name = obj
        .get("project_name")
        .and_then(value_as_string)
        .unwrap_or_else(|| "PROJECT".to_string());

    let project_id = match obj.get("project_id") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => {
            let v = n
                .as_u64()
                .and_then(|x| u32::try_from(x).ok())
                .ok_or_else(|| "project_id 超出 32 位无符号范围".to_string())?;
            format!("0x{:08X}", v)
        }
        Some(_) => return Err("project_id 类型无效".to_string()),
        None => "0x00000001".to_string(),
    };

    let hardware_id = match obj.get("hardware_id") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => {
            let v = n
                .as_u64()
                .and_then(|x| u32::try_from(x).ok())
                .ok_or_else(|| "hardware_id 超出 32 位无符号范围".to_string())?;
            format!("0x{:08X}", v)
        }
        Some(_) => return Err("hardware_id 类型无效".to_string()),
        None => "0x00000001".to_string(),
    };

    let hw_ver_default = match obj.get("hw_ver") {
        Some(v) => value_as_u16(v, "hw_ver")?,
        None => 1,
    };
    let hw_ver_min = match obj.get("hw_ver_min") {
        Some(v) => value_as_u16(v, "hw_ver_min")?,
        None => hw_ver_default,
    };
    let hw_ver_max = match obj.get("hw_ver_max") {
        Some(v) => value_as_u16(v, "hw_ver_max")?,
        None => hw_ver_default,
    };

    let target = match obj.get("target") {
        Some(v) => {
            let s = value_as_string(v).ok_or_else(|| "target 字段类型无效".to_string())?;
            let tid = parse_target_id(&s)?;
            format_target_name(tid)?
        }
        None => "MCU".to_string(),
    };

    let fw_version = match obj.get("fw_version") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => {
            let v = n
                .as_u64()
                .and_then(|x| u32::try_from(x).ok())
                .ok_or_else(|| "fw_version 超出 32 位范围".to_string())?;
            format_version_u32(v)
        }
        Some(_) => return Err("fw_version 字段类型无效".to_string()),
        None => "1.0.0.0".to_string(),
    };

    let min_allow_version = match obj.get("min_allow_version") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => {
            let v = n
                .as_u64()
                .and_then(|x| u32::try_from(x).ok())
                .ok_or_else(|| "min_allow_version 超出 32 位范围".to_string())?;
            if v == 0 {
                "0".to_string()
            } else {
                format_version_u32(v)
            }
        }
        Some(_) => return Err("min_allow_version 字段类型无效".to_string()),
        None => "0".to_string(),
    };

    let foe_packet_size = match obj.get("foe_packet_size") {
        Some(v) => value_as_u32(v, "foe_packet_size")?,
        None => 0,
    };

    Ok(ProfileConfig {
        project_name,
        project_id,
        hardware_id,
        hw_ver_min,
        hw_ver_max,
        target,
        fw_version,
        min_allow_version,
        foe_packet_size,
    })
}

/// Export ONLY official `ecat-efw.json` keys so `ecat-efw pack -c <file>` accepts it cleanly.
/// Never writes any signing key or GUI-only metadata.
pub fn export_efw_json(
    path: &str,
    config: &ProfileConfig,
    overwrite: bool,
) -> Result<String, String> {
    validate_project_name(&config.project_name)?;
    let pid = parse_u32_flexible(&config.project_id, "工程 ID")?;
    let hid = parse_u32_flexible(&config.hardware_id, "硬件 ID")?;
    if config.hw_ver_min > config.hw_ver_max {
        return Err("硬件版本下限不能大于上限".to_string());
    }
    let tid = parse_target_id(&config.target)?;
    let target_canon = format_target_name(tid)?;
    let fw_ver = parse_version_str(&config.fw_version)?;
    let min_ver = parse_version_str(&config.min_allow_version)?;
    if min_ver > fw_ver {
        return Err("防回滚最低允许版本不能高于当前固件版本".to_string());
    }

    let mut map = Map::new();
    map.insert(
        "project_id".to_string(),
        Value::String(format!("0x{:08X}", pid)),
    );
    map.insert(
        "project_name".to_string(),
        Value::String(config.project_name.clone()),
    );
    map.insert(
        "hardware_id".to_string(),
        Value::String(format!("0x{:08X}", hid)),
    );
    map.insert("hw_ver_min".to_string(), Value::from(config.hw_ver_min));
    map.insert("hw_ver_max".to_string(), Value::from(config.hw_ver_max));
    map.insert("target".to_string(), Value::String(target_canon));
    map.insert(
        "fw_version".to_string(),
        Value::String(format_version_u32(fw_ver)),
    );
    map.insert(
        "min_allow_version".to_string(),
        Value::String(if min_ver == 0 {
            "0".to_string()
        } else {
            format_version_u32(min_ver)
        }),
    );
    map.insert(
        "foe_packet_size".to_string(),
        Value::from(config.foe_packet_size),
    );

    let mut content = serde_json::to_string_pretty(&Value::Object(map))
        .map_err(|e| format!("序列化 ecat-efw.json 失败：{}", e))?;
    content.push('\n');

    safe_write_file(Path::new(path), content.as_bytes(), overwrite, &[])?;
    Ok(path.to_string())
}

pub fn detect_nearby_efw_json(bin_path: &str) -> Result<Option<NearbyConfig>, String> {
    let parent = match Path::new(bin_path).parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => return Ok(None),
    };
    let candidate = parent.join("ecat-efw.json");
    if !candidate.is_file() {
        return Ok(None);
    }
    let json_path = candidate.to_string_lossy().into_owned();
    match import_efw_json(&json_path) {
        Ok(config) => Ok(Some(NearbyConfig { json_path, config })),
        Err(_) => Ok(None),
    }
}
