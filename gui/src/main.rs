#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

use eframe::egui;

fn app_config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("embed-ldr-packager")
}

/// Keep the returned File alive for the lifetime of the process to enforce single-instance.
fn acquire_single_instance_lock(config_dir: &Path) -> Option<File> {
    let _ = fs::create_dir_all(config_dir);
    let lock_path = config_dir.join("instance.lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)
        .ok()?;
    match file.try_lock() {
        Ok(()) => Some(file),
        Err(_) => None,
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
    let Some(_instance_lock) = acquire_single_instance_lock(&config_dir) else {
        let _ = rfd::MessageDialog::new()
            .set_title("embed-ldr 升级包工具")
            .set_description("程序已经在运行中，请直接切换到已打开的窗口。")
            .set_buttons(rfd::MessageButtons::Ok)
            .show();
        return Ok(());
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
        .with_inner_size([740.0, 540.0])
        .with_min_inner_size([600.0, 440.0]);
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
        Box::new(move |cc| Ok(Box::new(app::PackagerApp::new(cc, config_dir, icon_data)))),
    )
}
