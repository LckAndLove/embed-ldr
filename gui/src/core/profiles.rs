use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::core::safe_io::write_idempotent_atomic;
use crate::types::{ProfileConfig, SavedProfile};

const PROFILES_FILENAME: &str = "profiles.json";

pub fn default_starter_profile() -> SavedProfile {
    SavedProfile {
        id: "default-servo-mcu".to_string(),
        label: "默认示例 · SERVO_DRV (MCU / SSC)".to_string(),
        stack_hint: "ssc".to_string(),
        max_size_bytes: Some(262_144),
        trusted_public_key_path: None,
        config: ProfileConfig {
            project_name: "SERVO_DRV".to_string(),
            project_id: "0x10010001".to_string(),
            hardware_id: "0x00000001".to_string(),
            hw_ver_min: 1,
            hw_ver_max: 1,
            target: "MCU".to_string(),
            fw_version: "1.0.0.0".to_string(),
            min_allow_version: "0".to_string(),
            foe_packet_size: 0,
        },
    }
}

fn profiles_file_path(config_dir: &Path) -> PathBuf {
    config_dir.join(PROFILES_FILENAME)
}

fn write_profiles(config_dir: &Path, profiles: &[SavedProfile]) -> Result<(), String> {
    let path = profiles_file_path(config_dir);
    let mut json = serde_json::to_string_pretty(profiles)
        .map_err(|e| format!("序列化模板列表失败：{}", e))?;
    json.push('\n');
    let _ = write_idempotent_atomic(&path, json.as_bytes(), true, &[])?;
    Ok(())
}

pub fn list_profiles_in(config_dir: &Path) -> Result<Vec<SavedProfile>, String> {
    let path = profiles_file_path(config_dir);
    if !path.exists() {
        let starter = vec![default_starter_profile()];
        write_profiles(config_dir, &starter)?;
        return Ok(starter);
    }

    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("读取本地模板配置失败：{}", e))?;
    let profiles: Vec<SavedProfile> = serde_json::from_str(&raw)
        .map_err(|e| format!("解析本地模板配置失败（{}）：{}", path.display(), e))?;
    Ok(profiles)
}

pub fn save_profile_in(
    config_dir: &Path,
    mut profile: SavedProfile,
) -> Result<SavedProfile, String> {
    if profile.label.trim().is_empty() {
        return Err("模板名称不能为空".to_string());
    }
    profile.label = profile.label.trim().to_string();

    if !matches!(profile.stack_hint.as_str(), "ssc" | "soes" | "other") {
        profile.stack_hint = "other".to_string();
    }

    let mut profiles = if profiles_file_path(config_dir).exists() {
        list_profiles_in(config_dir)?
    } else {
        vec![default_starter_profile()]
    };

    if profile.id.trim().is_empty() {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let base_id = format!("profile-{}", millis);
        let mut candidate = base_id.clone();
        let mut suffix = 1u32;
        while profiles.iter().any(|p| p.id == candidate) {
            candidate = format!("{}-{}", base_id, suffix);
            suffix += 1;
        }
        profile.id = candidate;
    }

    if let Some(existing) = profiles.iter_mut().find(|p| p.id == profile.id) {
        *existing = profile.clone();
    } else {
        profiles.push(profile.clone());
    }

    write_profiles(config_dir, &profiles)?;
    Ok(profile)
}

pub fn delete_profile_in(config_dir: &Path, id: &str) -> Result<(), String> {
    let mut profiles = list_profiles_in(config_dir)?;
    let before = profiles.len();
    profiles.retain(|p| p.id != id);
    if profiles.len() == before {
        return Err(format!("未找到要删除的模板：{}", id));
    }
    write_profiles(config_dir, &profiles)?;
    Ok(())
}
