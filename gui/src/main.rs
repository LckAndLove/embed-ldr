#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use eframe::egui;

fn app_config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("embed-ldr-packager")
}

enum InstanceLockOutcome {
    Acquired(File),
    AlreadyRunning,
    IoError(String),
}

/// Keep the returned File alive for the lifetime of the process to enforce single-instance.
fn acquire_single_instance_lock(config_dir: &Path) -> InstanceLockOutcome {
    if let Err(e) = fs::create_dir_all(config_dir) {
        return InstanceLockOutcome::IoError(format!(
            "无法创建配置目录（{}）：{}",
            config_dir.display(),
            e
        ));
    }
    let lock_path = config_dir.join("instance.lock");
    let file = match OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
    {
        Ok(f) => f,
        Err(e) => {
            return InstanceLockOutcome::IoError(format!(
                "无法打开单实例锁文件（{}）：{}",
                lock_path.display(),
                e
            ));
        }
    };
    match file.try_lock() {
        Ok(()) => InstanceLockOutcome::Acquired(file),
        Err(TryLockError::WouldBlock) => InstanceLockOutcome::AlreadyRunning,
        Err(TryLockError::Error(e)) => InstanceLockOutcome::IoError(format!(
            "锁定单实例文件失败（{}）：{}",
            lock_path.display(),
            e
        )),
    }
}

fn load_embedded_icon() -> Option<(Vec<u8>, u32, u32)> {
    let png_bytes = include_bytes!("../icons/128x128.png");
    let img = image::load_from_memory(png_bytes).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Some((img.into_raw(), w, h))
}

fn main() -> eframe::Result<()> {
    let config_dir = app_config_dir();
    let _instance_lock = match acquire_single_instance_lock(&config_dir) {
        InstanceLockOutcome::Acquired(file) => Some(file),
        InstanceLockOutcome::AlreadyRunning => {
            let _ = rfd::MessageDialog::new()
                .set_title("embed-ldr 升级包工具")
                .set_description("程序已经在运行中，请直接切换到已打开的窗口。")
                .set_buttons(rfd::MessageButtons::Ok)
                .show();
            return Ok(());
        }
        InstanceLockOutcome::IoError(msg) => {
            let _ = rfd::MessageDialog::new()
                .set_title("embed-ldr 升级包工具")
                .set_description(format!("初始化配置目录失败（将降级继续运行）：\n{}", msg))
                .set_buttons(rfd::MessageButtons::Ok)
                .show();
            None
        }
    };

    let icon_data = load_embedded_icon();
    let viewport_icon = icon_data
        .as_ref()
        .map(|(rgba, w, h)| egui::IconData {
            rgba: rgba.clone(),
            width: *w,
            height: *h,
        });

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("embed-ldr 升级包工具")
        .with_inner_size([740.0, 680.0])
        .with_min_inner_size([560.0, 480.0]);
    if let Some(icon) = viewport_icon {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "embed-ldr 升级包工具",
        options,
        Box::new(move |cc| Ok(Box::new(app::PackagerApp::new(cc, config_dir)))),
    )
}
