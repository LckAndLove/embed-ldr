pub mod commands;
pub mod core;
pub mod types;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            commands::list_profiles,
            commands::save_profile,
            commands::delete_profile,
            commands::import_efw_json,
            commands::export_efw_json,
            commands::detect_nearby_efw_json,
            commands::preview_pack,
            commands::pack_efw,
            commands::derive_public_key,
            commands::inspect_efw,
            commands::unpack_efw,
            commands::import_merge_json,
            commands::export_merge_json,
            commands::analyze_merge,
            commands::execute_merge,
            commands::parse_esi_devices,
            commands::convert_esi_to_sii,
            commands::reveal_in_folder,
            commands::get_app_info,
        ])
        .run(tauri::generate_context!())
        .expect("启动 embed-ldr 升级包工具失败");
}
