use std::path::Path;

use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::core::{efw, esi2sii, merge, profiles};
use crate::types::{
    AppInfo, DerivedKeyInfo, EsiConvertRequest, EsiConvertResult, EsiDeviceSummary, InspectResult,
    MergeAnalysis, MergeConfig, MergeRequest, MergeResult, NearbyConfig, PackPreviewRequest,
    PackPreviewResult, PackRequest, PackResult, ProfileConfig, SavedProfile, UnpackResult,
};

fn resolve_config_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_config_dir()
        .map_err(|e| format!("无法获取应用配置目录：{}", e))
}

#[tauri::command]
pub fn list_profiles(app: AppHandle) -> Result<Vec<SavedProfile>, String> {
    let dir = resolve_config_dir(&app)?;
    profiles::list_profiles_in(&dir)
}

#[tauri::command]
pub fn save_profile(app: AppHandle, profile: SavedProfile) -> Result<SavedProfile, String> {
    let dir = resolve_config_dir(&app)?;
    profiles::save_profile_in(&dir, profile)
}

#[tauri::command]
pub fn delete_profile(app: AppHandle, id: String) -> Result<(), String> {
    let dir = resolve_config_dir(&app)?;
    profiles::delete_profile_in(&dir, &id)
}

#[tauri::command]
pub fn import_efw_json(path: String) -> Result<ProfileConfig, String> {
    efw::import_efw_json(&path)
}

#[tauri::command]
pub fn export_efw_json(
    path: String,
    config: ProfileConfig,
    overwrite: bool,
) -> Result<String, String> {
    efw::export_efw_json(&path, &config, overwrite)
}

#[tauri::command]
pub fn detect_nearby_efw_json(bin_path: String) -> Result<Option<NearbyConfig>, String> {
    efw::detect_nearby_efw_json(&bin_path)
}

#[tauri::command]
pub fn preview_pack(req: PackPreviewRequest) -> Result<PackPreviewResult, String> {
    Ok(efw::preview_pack(&req))
}

#[tauri::command]
pub fn pack_efw(req: PackRequest) -> Result<PackResult, String> {
    efw::pack_efw(&req)
}

#[tauri::command]
pub fn derive_public_key(
    signing_key_path: String,
    public_key_out_path: Option<String>,
) -> Result<DerivedKeyInfo, String> {
    efw::derive_public_key(&signing_key_path, public_key_out_path.as_deref())
}

#[tauri::command]
pub fn inspect_efw(
    efw_path: String,
    public_key_path: Option<String>,
    expected_profile: Option<ProfileConfig>,
) -> Result<InspectResult, String> {
    efw::inspect_efw(
        &efw_path,
        public_key_path.as_deref(),
        expected_profile.as_ref(),
    )
}

#[tauri::command]
pub fn unpack_efw(
    efw_path: String,
    out_bin_path: String,
    overwrite: bool,
    public_key_path: Option<String>,
) -> Result<UnpackResult, String> {
    efw::unpack_efw(
        &efw_path,
        &out_bin_path,
        overwrite,
        public_key_path.as_deref(),
    )
}

#[tauri::command]
pub fn import_merge_json(path: String) -> Result<MergeConfig, String> {
    merge::import_merge_json(&path)
}

#[tauri::command]
pub fn export_merge_json(
    path: String,
    config: MergeConfig,
    overwrite: bool,
) -> Result<String, String> {
    merge::export_merge_json(&path, &config, overwrite)
}

#[tauri::command]
pub fn analyze_merge(req: MergeRequest) -> Result<MergeAnalysis, String> {
    merge::analyze_merge(&req)
}

#[tauri::command]
pub fn execute_merge(req: MergeRequest) -> Result<MergeResult, String> {
    merge::execute_merge(&req)
}

#[tauri::command]
pub fn parse_esi_devices(esi_path: String) -> Result<Vec<EsiDeviceSummary>, String> {
    esi2sii::parse_esi_devices(&esi_path)
}

#[tauri::command]
pub fn convert_esi_to_sii(req: EsiConvertRequest) -> Result<EsiConvertResult, String> {
    esi2sii::convert_esi_to_sii(&req)
}

#[tauri::command]
pub fn reveal_in_folder(app: AppHandle, path: String) -> Result<(), String> {
    let target = Path::new(&path);
    if !target.exists() {
        return Err(format!("找不到要打开的路径：{}", path));
    }
    app.opener()
        .reveal_item_in_dir(target)
        .map_err(|e| format!("无法在系统文件管理器中显示路径：{}", e))
}

#[tauri::command]
pub fn get_app_info() -> AppInfo {
    AppInfo {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        efw_spec_version: "EFW v2 (148B + SIG2 / Ed25519ph)".to_string(),
        platform: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
    }
}
