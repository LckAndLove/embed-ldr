use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Response,
    RichText, Sense, Stroke, StrokeKind, Vec2,
};

pub const BG_CANVAS: Color32 = Color32::from_rgb(244, 246, 249);
pub const BG_CARD: Color32 = Color32::from_rgb(255, 255, 255);
pub const BG_SUBTLE: Color32 = Color32::from_rgb(248, 250, 252);
pub const BORDER: Color32 = Color32::from_rgb(226, 232, 240);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(203, 213, 225);

pub const INK: Color32 = Color32::from_rgb(15, 23, 42);
pub const INK_MUTED: Color32 = Color32::from_rgb(100, 116, 139);

pub const ACCENT: Color32 = Color32::from_rgb(13, 148, 136);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(15, 118, 110);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(240, 253, 250);
pub const ACCENT_BORDER: Color32 = Color32::from_rgb(153, 246, 228);

pub const OK_TEXT: Color32 = Color32::from_rgb(21, 128, 61);
pub const OK_BG: Color32 = Color32::from_rgb(240, 253, 244);
pub const OK_BORDER: Color32 = Color32::from_rgb(187, 247, 208);

pub const WARN_TEXT: Color32 = Color32::from_rgb(161, 98, 7);
pub const WARN_BG: Color32 = Color32::from_rgb(254, 252, 232);
pub const WARN_BORDER: Color32 = Color32::from_rgb(254, 240, 138);

pub const ERR_TEXT: Color32 = Color32::from_rgb(185, 28, 28);
pub const ERR_BG: Color32 = Color32::from_rgb(254, 242, 242);
pub const ERR_BORDER: Color32 = Color32::from_rgb(254, 202, 202);

pub fn apply_theme(ctx: &egui::Context) {
    load_cjk_fallback_font(ctx);

    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = BG_CANVAS;
    visuals.window_fill = BG_CARD;
    visuals.extreme_bg_color = BG_SUBTLE;
    visuals.faint_bg_color = BG_SUBTLE;
    visuals.override_text_color = Some(INK);
    visuals.hyperlink_color = ACCENT;
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(13, 148, 136, 48);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.window_corner_radius = CornerRadius::same(12);

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, INK);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = BG_CARD;
    visuals.widgets.inactive.weak_bg_fill = BG_CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, INK);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = BG_SUBTLE;
    visuals.widgets.hovered.weak_bg_fill = BG_SUBTLE;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, INK);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = ACCENT_SOFT;
    visuals.widgets.active.weak_bg_fill = ACCENT_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.2, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, ACCENT_HOVER);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.widgets.open.bg_fill = BG_CARD;
    visuals.widgets.open.weak_bg_fill = BG_CARD;
    visuals.widgets.open.bg_stroke = Stroke::new(1.2, ACCENT);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, INK);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);

    visuals.text_edit_bg_color = Some(BG_CARD);

    let mut style = (*ctx.style_of(egui::Theme::Light)).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size = Vec2::new(40.0, 30.0);
    style.text_styles.insert(
        egui::TextStyle::Body,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        FontId::new(13.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        FontId::new(12.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        FontId::new(13.0, FontFamily::Monospace),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        FontId::new(18.0, FontFamily::Proportional),
    );
    ctx.set_style_of(egui::Theme::Light, style);
    ctx.set_theme(egui::Theme::Light);
}

fn load_cjk_fallback_font(ctx: &egui::Context) {
    let candidates: &[&str] = &[
        // macOS (Hiragino Sans GB renders noticeably sharper at 13-16px than STHeiti Medium)
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        // Windows
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\msyh.ttf",
        "C:\\Windows\\Fonts\\simhei.ttf",
        // Linux
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ];

    for path in candidates {
        if Path::new(path).is_file() {
            if let Ok(bytes) = std::fs::read(path) {
                let mut fonts = FontDefinitions::default();
                fonts
                    .font_data
                    .insert("cjk_fallback".to_owned(), FontData::from_owned(bytes).into());
                fonts
                    .families
                    .entry(FontFamily::Proportional)
                    .or_default()
                    .push("cjk_fallback".to_owned());
                fonts
                    .families
                    .entry(FontFamily::Monospace)
                    .or_default()
                    .push("cjk_fallback".to_owned());
                ctx.set_fonts(fonts);
                return;
            }
        }
    }
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(18))
}

pub fn subtle_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(BG_SUBTLE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 10))
}

pub fn banner(ui: &mut egui::Ui, text: &str, bg: Color32, border: Color32, fg: Color32) {
    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).color(fg).size(13.0)).wrap());
        });
}

pub fn primary_button(ui: &mut egui::Ui, label: &str, enabled: bool, min_height: f32) -> Response {
    let width = ui.available_width();
    let desired = Vec2::new(width, min_height);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);
    let fill = if !enabled {
        Color32::from_rgb(203, 213, 225)
    } else if resp.is_pointer_button_down_on() {
        Color32::from_rgb(17, 94, 89)
    } else if resp.hovered() {
        ACCENT_HOVER
    } else {
        ACCENT
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(9), fill);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::new(15.0, FontFamily::Proportional),
        Color32::WHITE,
    );
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn badge(ui: &mut egui::Ui, text: &str, bg: Color32, border: Color32, fg: Color32) {
    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).size(12.0).monospace());
        });
}

/// Click-to-copy pill using only a quiet elastic press-and-rebound scale animation.
/// Never displays green or English toast popups.
pub fn copy_pill(
    ui: &mut egui::Ui,
    id_key: &str,
    display_text: &str,
    copy_value: &str,
    bounce_times: &mut HashMap<String, f64>,
    monospace: bool,
    font_size: f32,
) -> Response {
    let font = if monospace {
        FontId::new(font_size, FontFamily::Monospace)
    } else {
        FontId::new(font_size, FontFamily::Proportional)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(display_text.to_owned(), font.clone(), INK);
    let pad = Vec2::new(12.0, 6.0);
    let desired = galley.size() + pad * 2.0;
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    let now = ui.ctx().input(|i| i.time);
    if resp.clicked() {
        ui.ctx().copy_text(copy_value.to_owned());
        bounce_times.insert(id_key.to_owned(), now);
    }

    let mut scale = 1.0_f32;
    if resp.is_pointer_button_down_on() {
        scale = 0.94;
    } else if let Some(&t0) = bounce_times.get(id_key) {
        let dt = (now - t0) as f32;
        if dt < 0.28 {
            // Subtle damped spring rebound: dip -> slight overshoot -> settle at 1.0
            let decay = (-dt * 12.0).exp();
            scale = 1.0 - 0.06 * decay * (dt * 24.0).cos();
            ui.ctx().request_repaint();
        }
    }

    let scaled_size = rect.size() * scale;
    let draw_rect = egui::Rect::from_center_size(rect.center(), scaled_size);
    let bg = if resp.hovered() {
        ACCENT_SOFT
    } else {
        BG_SUBTLE
    };
    let border = if resp.hovered() {
        ACCENT_BORDER
    } else {
        BORDER_STRONG
    };
    ui.painter().rect(
        draw_rect,
        CornerRadius::same(7),
        bg,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        draw_rect.center(),
        egui::Align2::CENTER_CENTER,
        display_text,
        font,
        INK,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text("点击复制")
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.2} KB ({} B)", bytes as f64 / 1024.0, bytes)
    } else {
        format!("{:.2} MB ({} B)", bytes as f64 / (1024.0 * 1024.0), bytes)
    }
}

pub fn reveal_in_folder(path: &str) -> Result<(), String> {
    let target = Path::new(path);
    if !target.exists() {
        return Err(format!("找不到路径：{}", path));
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg("-R")
            .arg(target)
            .spawn()
            .map_err(|e| format!("打开 Finder 失败：{}", e))?;
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(format!("/select,{}", target.display()))
            .spawn()
            .map_err(|e| format!("打开资源管理器失败：{}", e))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = if target.is_dir() {
            target
        } else {
            target.parent().unwrap_or(target)
        };
        Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("打开文件管理器失败：{}", e))?;
    }
    Ok(())
}
