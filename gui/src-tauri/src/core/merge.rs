use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::core::safe_io::safe_write_file;
use crate::types::{
    AnalyzedRegion, MergeAnalysis, MergeConfig, MergeRequest, MergeResult, MergeSegmentInput,
    MergeWordInput, OverlapIssue,
};

pub fn parse_u64_flexible(raw: &str, field_label: &str) -> Result<u64, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(format!("{}不能为空", field_label));
    }
    if let Some(rest) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if rest.is_empty() {
            return Err(format!("{}格式无效：{}", field_label, raw));
        }
        u64::from_str_radix(rest, 16)
            .map_err(|_| format!("{}不是有效的十六进制整数：{}", field_label, raw))
    } else if let Some(rest) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B")) {
        if rest.is_empty() {
            return Err(format!("{}格式无效：{}", field_label, raw));
        }
        u64::from_str_radix(rest, 2)
            .map_err(|_| format!("{}不是有效的二进制整数：{}", field_label, raw))
    } else if let Some(rest) = s.strip_prefix("0o").or_else(|| s.strip_prefix("0O")) {
        if rest.is_empty() {
            return Err(format!("{}格式无效：{}", field_label, raw));
        }
        u64::from_str_radix(rest, 8)
            .map_err(|_| format!("{}不是有效的八进制整数：{}", field_label, raw))
    } else {
        s.parse::<u64>()
            .map_err(|_| format!("{}不是有效的整数：{}", field_label, raw))
    }
}

/// Parse an Intel HEX file into sorted, coalesced contiguous `(start_addr, data)` segments.
/// Exact port of `tools/fw_merge.py::parse_intel_hex`.
pub fn parse_intel_hex(path: &Path) -> Result<Vec<(u64, Vec<u8>)>, String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("读取 HEX 文件 {} 失败：{}", path.display(), e))?;
    parse_intel_hex_str(&content, &path.display().to_string())
}

pub fn parse_intel_hex_str(content: &str, label: &str) -> Result<Vec<(u64, Vec<u8>)>, String> {
    let mut ext_linear: u64 = 0;
    let mut ext_seg: u64 = 0;
    let mut chunks: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut saw_eof = false;

    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Some(hex_part) = line.strip_prefix(':') else {
            return Err(format!("{}:{} 无效的 Intel HEX 记录（缺少 ':'）", label, line_no));
        };
        if !hex_part.is_ascii() {
            return Err(format!("{}:{} 包含非 ASCII 字符", label, line_no));
        }
        let raw = hex::decode(hex_part)
            .map_err(|_| format!("{}:{} 包含无效的十六进制字符", label, line_no))?;
        if raw.len() < 5 {
            return Err(format!("{}:{} Intel HEX 记录被截断", label, line_no));
        }
        let byte_count = raw[0] as usize;
        if raw.len() != byte_count + 5 {
            return Err(format!("{}:{} 记录字节数与声明不符", label, line_no));
        }
        let csum: u8 = raw.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
        if csum != 0 {
            return Err(format!("{}:{} Intel HEX 校验和错误", label, line_no));
        }

        let offset = ((raw[1] as u64) << 8) | (raw[2] as u64);
        let rec_type = raw[3];
        let payload = &raw[4..4 + byte_count];

        match rec_type {
            0x00 => {
                let abs_addr = ext_linear + ext_seg + offset;
                chunks.push((abs_addr, payload.to_vec()));
            }
            0x01 => {
                saw_eof = true;
                break;
            }
            0x02 => {
                if byte_count != 2 {
                    return Err(format!("{}:{} Type 02 扩展段地址记录长度必须为 2", label, line_no));
                }
                ext_seg = (((payload[0] as u64) << 8) | (payload[1] as u64)) << 4;
                ext_linear = 0;
            }
            0x04 => {
                if byte_count != 2 {
                    return Err(format!("{}:{} Type 04 扩展线性地址记录长度必须为 2", label, line_no));
                }
                ext_linear = (((payload[0] as u64) << 8) | (payload[1] as u64)) << 16;
                ext_seg = 0;
            }
            0x03 | 0x05 => {
                // Start address records ignored for image data
            }
            other => {
                return Err(format!(
                    "{}:{} 不支持的 Intel HEX 记录类型 0x{:02X}",
                    label, line_no, other
                ));
            }
        }
    }

    if !saw_eof {
        return Err(format!("{} 缺少 Intel HEX 结束记录 (:00000001FF)", label));
    }
    if chunks.is_empty() {
        return Err(format!("{} 不包含任何有效数据记录", label));
    }

    chunks.sort_by_key(|(addr, _)| *addr);
    let mut merged: Vec<(u64, Vec<u8>)> = Vec::new();
    for (addr, data) in chunks {
        if data.is_empty() {
            continue;
        }
        if let Some((prev_addr, prev_buf)) = merged.last_mut() {
            let prev_end = *prev_addr + prev_buf.len() as u64;
            if addr < prev_end {
                return Err(format!(
                    "{} 内部存在地址重叠（0x{:08X}）",
                    label, addr
                ));
            }
            if addr == prev_end {
                prev_buf.extend_from_slice(&data);
                continue;
            }
        }
        merged.push((addr, data));
    }

    Ok(merged)
}

fn format_ihex_line(byte_count: u8, addr16: u16, rec_type: u8, payload: &[u8]) -> String {
    let mut rec = Vec::with_capacity(4 + payload.len());
    rec.push(byte_count);
    rec.push(((addr16 >> 8) & 0xFF) as u8);
    rec.push((addr16 & 0xFF) as u8);
    rec.push(rec_type);
    rec.extend_from_slice(payload);

    let sum: u8 = rec.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    let csum = sum.wrapping_neg();

    let mut out = String::with_capacity(1 + rec.len() * 2 + 2);
    out.push(':');
    for b in rec {
        use std::fmt::Write;
        let _ = write!(&mut out, "{:02X}", b);
    }
    {
        use std::fmt::Write;
        let _ = write!(&mut out, "{:02X}", csum);
    }
    out
}

/// Encode non-overlapping `(addr, data)` segments into sparse Intel HEX (16B lines, 64KiB page splits).
/// Exact port of `tools/fw_merge.py::encode_intel_hex`.
pub fn encode_intel_hex(segments: &[(u64, Vec<u8>)], bytes_per_line: usize) -> Vec<u8> {
    let mut sorted: Vec<&(u64, Vec<u8>)> = segments.iter().collect();
    sorted.sort_by_key(|(a, _)| *a);

    let mut lines: Vec<String> = Vec::new();
    let mut cur_upper: Option<u16> = None;

    for (seg_addr, seg_data) in sorted {
        let mut pos: usize = 0;
        while pos < seg_data.len() {
            let addr = seg_addr + pos as u64;
            let upper = ((addr >> 16) & 0xFFFF) as u16;
            if cur_upper != Some(upper) {
                lines.push(format_ihex_line(2, 0x0000, 0x04, &upper.to_be_bytes()));
                cur_upper = Some(upper);
            }
            let low = (addr & 0xFFFF) as usize;
            let max_in_page = bytes_per_line
                .min(0x10000 - low)
                .min(seg_data.len() - pos);
            let chunk = &seg_data[pos..pos + max_in_page];
            lines.push(format_ihex_line(chunk.len() as u8, low as u16, 0x00, chunk));
            pos += max_in_page;
        }
    }
    lines.push(":00000001FF".to_string());
    let mut joined = lines.join("\n");
    joined.push('\n');
    joined.into_bytes()
}

pub fn render_flat_bin(
    segments: &[(u64, Vec<u8>)],
    flash_base: Option<u64>,
    flash_size: Option<u64>,
    fill_byte: u8,
) -> Result<Vec<u8>, String> {
    if segments.is_empty() {
        return Err("没有可输出的镜像段".to_string());
    }
    let min_addr = segments.iter().map(|(a, _)| *a).min().unwrap();
    let max_end = segments
        .iter()
        .map(|(a, d)| *a + d.len() as u64)
        .max()
        .unwrap();

    let base = flash_base.unwrap_or(min_addr);
    let end = match (flash_base, flash_size) {
        (Some(fb), Some(fsz)) => fb
            .checked_add(fsz)
            .ok_or_else(|| "Flash 地址范围计算溢出".to_string())?,
        _ => max_end,
    };
    if end < max_end || base > min_addr {
        return Err("镜像段超出平坦 BIN 输出地址边界".to_string());
    }
    let total_len = usize::try_from(end - base)
        .map_err(|_| "平坦 BIN 体积过大，超出内存上限".to_string())?;
    let mut buf = vec![fill_byte; total_len];
    for (addr, data) in segments {
        let off = (*addr - base) as usize;
        buf[off..off + data.len()].copy_from_slice(data);
    }
    Ok(buf)
}

struct LoadedRegion {
    region: AnalyzedRegion,
    data: Vec<u8>,
}

fn load_config_items(config: &MergeConfig) -> (Vec<LoadedRegion>, Option<u64>, Option<u64>, Vec<String>) {
    let mut loaded: Vec<LoadedRegion> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    let flash_base = match config
        .flash_base
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(s) => match parse_u64_flexible(s, "Flash 基地址") {
            Ok(v) => Some(v),
            Err(e) => {
                errors.push(e);
                None
            }
        },
        None => None,
    };

    let flash_size = match config
        .flash_size
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(s) => match parse_u64_flexible(s, "Flash 容量") {
            Ok(0) => {
                errors.push("Flash 容量必须大于 0".to_string());
                None
            }
            Ok(v) => Some(v),
            Err(e) => {
                errors.push(e);
                None
            }
        },
        None => None,
    };

    if config.segments.is_empty() && config.words.is_empty() {
        errors.push("请至少添加一个固件段（.bin/.hex）或 32 位魔数字".to_string());
        return (loaded, flash_base, flash_size, errors);
    }

    for seg in &config.segments {
        let p_str = seg.path.trim();
        if p_str.is_empty() {
            errors.push(format!("段 {} 未指定文件路径", seg.id));
            continue;
        }
        let path = Path::new(p_str);
        if !path.exists() {
            errors.push(format!("找不到镜像段文件：{}", p_str));
            continue;
        }
        let file_label = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(p_str)
            .to_string();

        let explicit_addr = match seg.addr.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(a_str) => match parse_u64_flexible(a_str, &format!("段 {} 基地址", file_label)) {
                Ok(v) => Some(v),
                Err(e) => {
                    errors.push(e);
                    continue;
                }
            },
            None => None,
        };

        let is_hex = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|e| e.eq_ignore_ascii_case("hex"))
            .unwrap_or(false);

        if is_hex {
            match parse_intel_hex(path) {
                Ok(mut hex_segs) => {
                    if let Some(addr) = explicit_addr {
                        let min_hex_addr = hex_segs[0].0;
                        if min_hex_addr == 0 {
                            for (a, _) in &mut hex_segs {
                                *a += addr;
                            }
                        } else if min_hex_addr != addr {
                            errors.push(format!(
                                "HEX 文件 {} 起始地址为 0x{:08X}，与手工指定的基地址 0x{:08X} 冲突",
                                file_label, min_hex_addr, addr
                            ));
                            continue;
                        }
                    }
                    let multi = hex_segs.len() > 1;
                    for (idx, (a, data)) in hex_segs.into_iter().enumerate() {
                        let size = data.len() as u64;
                        let r_id = if multi {
                            format!("{}#{}", seg.id, idx + 1)
                        } else {
                            seg.id.clone()
                        };
                        let r_label = if multi {
                            format!("{} [段 {}]", file_label, idx + 1)
                        } else {
                            file_label.clone()
                        };
                        loaded.push(LoadedRegion {
                            region: AnalyzedRegion {
                                id: r_id,
                                label: r_label,
                                kind: "hex".to_string(),
                                start_addr: a,
                                end_addr: a + size,
                                size,
                                source_path: Some(p_str.to_string()),
                            },
                            data,
                        });
                    }
                }
                Err(e) => errors.push(e),
            }
        } else {
            let Some(addr) = explicit_addr else {
                errors.push(format!("二进制文件 {} 必须指定基地址", file_label));
                continue;
            };
            match fs::read(path) {
                Ok(data) if data.is_empty() => {
                    errors.push(format!("镜像段文件为空（0 字节）：{}", file_label));
                }
                Ok(data) => {
                    let size = data.len() as u64;
                    loaded.push(LoadedRegion {
                        region: AnalyzedRegion {
                            id: seg.id.clone(),
                            label: file_label,
                            kind: "bin".to_string(),
                            start_addr: addr,
                            end_addr: addr + size,
                            size,
                            source_path: Some(p_str.to_string()),
                        },
                        data,
                    });
                }
                Err(e) => errors.push(format!("读取镜像段文件 {} 失败：{}", p_str, e)),
            }
        }
    }

    for word in &config.words {
        let w_addr = match parse_u64_flexible(&word.addr, "魔数字地址") {
            Ok(v) => v,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        let w_val_u64 = match parse_u64_flexible(&word.value, "32 位魔数字值") {
            Ok(v) if v <= u32::MAX as u64 => v,
            Ok(v) => {
                errors.push(format!("32 位魔数字超出范围：0x{:X}", v));
                continue;
            }
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        let w_val = w_val_u64 as u32;
        let bytes = if config.big_endian {
            w_val.to_be_bytes().to_vec()
        } else {
            w_val.to_le_bytes().to_vec()
        };
        loaded.push(LoadedRegion {
            region: AnalyzedRegion {
                id: word.id.clone(),
                label: format!("Word @ 0x{:08X} = 0x{:08X}", w_addr, w_val),
                kind: "word".to_string(),
                start_addr: w_addr,
                end_addr: w_addr + 4,
                size: 4,
                source_path: None,
            },
            data: bytes,
        });
    }

    loaded.sort_by_key(|item| item.region.start_addr);
    (loaded, flash_base, flash_size, errors)
}

fn evaluate_loaded(
    loaded: &[LoadedRegion],
    flash_base: Option<u64>,
    flash_size: Option<u64>,
    errors: Vec<String>,
) -> MergeAnalysis {
    let mut overlaps = Vec::new();
    let mut out_of_bounds = Vec::new();

    if let (Some(fb), Some(fsz)) = (flash_base, flash_size) {
        if let Some(flash_end) = fb.checked_add(fsz) {
            for item in loaded {
                let r = &item.region;
                if r.start_addr < fb || r.end_addr > flash_end {
                    out_of_bounds.push(format!(
                        "{} [0x{:08X}, 0x{:08X}) 超出 Flash 范围 [0x{:08X}, 0x{:08X})",
                        r.label, r.start_addr, r.end_addr, fb, flash_end
                    ));
                }
            }
        }
    }

    for i in 0..loaded.len() {
        let a = &loaded[i].region;
        for item_b in &loaded[i + 1..] {
            let b = &item_b.region;
            if b.start_addr < a.end_addr {
                let ov_start = b.start_addr;
                let ov_end = a.end_addr.min(b.end_addr);
                overlaps.push(OverlapIssue {
                    region_a: a.label.clone(),
                    region_b: b.label.clone(),
                    overlap_start_hex: format!("0x{:08X}", ov_start),
                    overlap_end_hex: format!("0x{:08X}", ov_end),
                    message: format!(
                        "地址重叠 [0x{:08X}, 0x{:08X})：{} 与 {}",
                        ov_start, ov_end, a.label, b.label
                    ),
                });
            } else {
                break;
            }
        }
    }

    let regions: Vec<AnalyzedRegion> = loaded.iter().map(|i| i.region.clone()).collect();
    let min_addr = regions.first().map(|r| r.start_addr);
    let max_end = regions.iter().map(|r| r.end_addr).max();
    let valid = errors.is_empty()
        && overlaps.is_empty()
        && out_of_bounds.is_empty()
        && !regions.is_empty();

    MergeAnalysis {
        regions,
        min_addr,
        max_end,
        flash_base,
        flash_size,
        overlaps,
        out_of_bounds,
        errors,
        valid,
    }
}

pub fn analyze_merge(req: &MergeRequest) -> Result<MergeAnalysis, String> {
    let (loaded, flash_base, flash_size, errors) = load_config_items(&req.config);
    Ok(evaluate_loaded(&loaded, flash_base, flash_size, errors))
}

pub fn execute_merge(req: &MergeRequest) -> Result<MergeResult, String> {
    let hex_out = req
        .config
        .hex_out
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let bin_out = req
        .config
        .bin_out
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if hex_out.is_none() && bin_out.is_none() {
        return Err("请至少指定 Intel HEX 或平坦 BIN 输出路径之一".to_string());
    }

    let (loaded, flash_base, flash_size, errors) = load_config_items(&req.config);
    let analysis = evaluate_loaded(&loaded, flash_base, flash_size, errors);
    if !analysis.valid {
        if let Some(err) = analysis.errors.first() {
            return Err(err.clone());
        }
        if let Some(ov) = analysis.overlaps.first() {
            return Err(ov.message.clone());
        }
        if let Some(oob) = analysis.out_of_bounds.first() {
            return Err(oob.clone());
        }
        return Err("合并配置校验未通过".to_string());
    }

    let segments: Vec<(u64, Vec<u8>)> = loaded
        .iter()
        .map(|item| (item.region.start_addr, item.data.clone()))
        .collect();

    let protected_bufs: Vec<PathBuf> = req
        .config
        .segments
        .iter()
        .map(|s| s.path.trim())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();
    let protected_refs: Vec<&Path> = protected_bufs.iter().map(PathBuf::as_path).collect();

    let mut hex_size = None;
    let mut hex_out_path = None;
    if let Some(ho) = hex_out {
        let hex_bytes = encode_intel_hex(&segments, 16);
        safe_write_file(Path::new(ho), &hex_bytes, req.overwrite, &protected_refs)?;
        hex_size = Some(hex_bytes.len() as u64);
        hex_out_path = Some(ho.to_string());
    }

    let mut bin_size = None;
    let mut bin_out_path = None;
    if let Some(bo) = bin_out {
        let bin_bytes = render_flat_bin(&segments, flash_base, flash_size, req.config.fill)?;
        safe_write_file(Path::new(bo), &bin_bytes, req.overwrite, &protected_refs)?;
        bin_size = Some(bin_bytes.len() as u64);
        bin_out_path = Some(bo.to_string());
    }

    let min_addr = analysis.min_addr.unwrap_or(0);
    let max_end = analysis.max_end.unwrap_or(0);

    Ok(MergeResult {
        hex_out_path,
        bin_out_path,
        hex_size,
        bin_size,
        segment_count: segments.len(),
        min_addr_hex: format!("0x{:08X}", min_addr),
        max_end_hex: format!("0x{:08X}", max_end),
    })
}

fn resolve_relative_to(base_dir: &Path, raw: &str) -> String {
    let p = Path::new(raw);
    if p.is_absolute() {
        raw.to_string()
    } else {
        base_dir.join(p).to_string_lossy().into_owned()
    }
}

fn value_as_opt_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub fn import_merge_json(path: &str) -> Result<MergeConfig, String> {
    let json_path = Path::new(path);
    let base_dir = json_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    let raw = fs::read_to_string(json_path)
        .map_err(|e| format!("读取合并配置 {} 失败：{}", path, e))?;
    let val: Value =
        serde_json::from_str(&raw).map_err(|e| format!("解析合并配置 JSON 失败：{}", e))?;
    let obj = val
        .as_object()
        .ok_or_else(|| "ecat-merge.json 根节点必须为 JSON 对象".to_string())?;

    let mut segments = Vec::new();
    if let Some(arr) = obj.get("segments").and_then(Value::as_array) {
        for (idx, entry) in arr.iter().enumerate() {
            let id = format!("seg-{}", idx + 1);
            if let Some(map) = entry.as_object() {
                let raw_path = map
                    .get("path")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("segments[{}] 缺少 path 字段", idx))?;
                let addr = map
                    .get("addr")
                    .and_then(value_as_opt_string)
                    .filter(|s| !s.trim().is_empty());
                segments.push(MergeSegmentInput {
                    id,
                    path: resolve_relative_to(base_dir, raw_path),
                    addr,
                });
            } else if let Some(spec) = entry.as_str() {
                if let Some((a, p)) = spec.split_once('=') {
                    segments.push(MergeSegmentInput {
                        id,
                        path: resolve_relative_to(base_dir, p),
                        addr: Some(a.trim().to_string()),
                    });
                } else {
                    segments.push(MergeSegmentInput {
                        id,
                        path: resolve_relative_to(base_dir, spec),
                        addr: None,
                    });
                }
            } else {
                return Err(format!("segments[{}] 格式无效", idx));
            }
        }
    }

    let mut words = Vec::new();
    if let Some(arr) = obj.get("words").and_then(Value::as_array) {
        for (idx, entry) in arr.iter().enumerate() {
            let id = format!("word-{}", idx + 1);
            if let Some(map) = entry.as_object() {
                let addr = map
                    .get("addr")
                    .and_then(value_as_opt_string)
                    .ok_or_else(|| format!("words[{}] 缺少 addr 字段", idx))?;
                let value = map
                    .get("value")
                    .and_then(value_as_opt_string)
                    .ok_or_else(|| format!("words[{}] 缺少 value 字段", idx))?;
                words.push(MergeWordInput { id, addr, value });
            } else if let Some(spec) = entry.as_str() {
                let (a, v) = spec
                    .split_once('=')
                    .ok_or_else(|| format!("words[{}] 必须为 <addr>=<value> 格式：{}", idx, spec))?;
                words.push(MergeWordInput {
                    id,
                    addr: a.trim().to_string(),
                    value: v.trim().to_string(),
                });
            } else {
                return Err(format!("words[{}] 格式无效", idx));
            }
        }
    }

    let big_endian = obj
        .get("big_endian")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let flash_base = obj.get("flash_base").and_then(value_as_opt_string);
    let flash_size = obj.get("flash_size").and_then(value_as_opt_string);
    let fill = match obj.get("fill") {
        Some(Value::Number(n)) => {
            let v = n
                .as_u64()
                .ok_or_else(|| "fill 字段必须为 0..255 的整数".to_string())?;
            u8::try_from(v).map_err(|_| "fill 字段必须为 0..255 的整数".to_string())?
        }
        Some(Value::String(s)) => {
            let v = parse_u64_flexible(s, "fill 填充字节")?;
            u8::try_from(v).map_err(|_| "fill 字段必须为 0..255 的整数".to_string())?
        }
        Some(_) => return Err("fill 字段类型无效".to_string()),
        None => 0xFF,
    };

    let hex_out = obj
        .get("hex_out")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|s| resolve_relative_to(base_dir, s));
    let bin_out = obj
        .get("bin_out")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|s| resolve_relative_to(base_dir, s));

    Ok(MergeConfig {
        segments,
        words,
        big_endian,
        flash_base,
        flash_size,
        fill,
        hex_out,
        bin_out,
    })
}

pub fn export_merge_json(
    path: &str,
    config: &MergeConfig,
    overwrite: bool,
) -> Result<String, String> {
    let mut map = Map::new();

    let seg_arr: Vec<Value> = config
        .segments
        .iter()
        .map(|s| {
            let mut m = Map::new();
            if let Some(a) = s.addr.as_deref().map(str::trim).filter(|x| !x.is_empty()) {
                m.insert("addr".to_string(), Value::String(a.to_string()));
            }
            m.insert("path".to_string(), Value::String(s.path.clone()));
            Value::Object(m)
        })
        .collect();
    map.insert("segments".to_string(), Value::Array(seg_arr));

    let word_arr: Vec<Value> = config
        .words
        .iter()
        .map(|w| {
            let mut m = Map::new();
            m.insert("addr".to_string(), Value::String(w.addr.clone()));
            m.insert("value".to_string(), Value::String(w.value.clone()));
            Value::Object(m)
        })
        .collect();
    map.insert("words".to_string(), Value::Array(word_arr));

    if let Some(fb) = config
        .flash_base
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        map.insert("flash_base".to_string(), Value::String(fb.to_string()));
    }
    if let Some(fsz) = config
        .flash_size
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        map.insert("flash_size".to_string(), Value::String(fsz.to_string()));
    }
    map.insert(
        "fill".to_string(),
        Value::String(format!("0x{:02X}", config.fill)),
    );
    map.insert("big_endian".to_string(), Value::Bool(config.big_endian));
    if let Some(ho) = config
        .hex_out
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        map.insert("hex_out".to_string(), Value::String(ho.to_string()));
    }
    if let Some(bo) = config
        .bin_out
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        map.insert("bin_out".to_string(), Value::String(bo.to_string()));
    }

    let mut content = serde_json::to_string_pretty(&Value::Object(map))
        .map_err(|e| format!("序列化合并配置失败：{}", e))?;
    content.push('\n');

    safe_write_file(Path::new(path), content.as_bytes(), overwrite, &[])?;
    Ok(path.to_string())
}
