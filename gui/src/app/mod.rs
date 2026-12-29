mod esi_tab;
mod inspect_tab;
mod merge_tab;
mod pack_tab;
mod theme;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{self, Align, Color32, CornerRadius, Layout, Margin, RichText, Stroke};

use embed_ldr_packager_lib::core::{efw, profiles};
use embed_ldr_packager_lib::types::{
    EsiConvertResult, EsiDeviceSummary, InspectResult, MergeAnalysis, MergeConfig,
    MergeSegmentInput, MergeWordInput, NearbyConfig, PackPreviewResult, PackResult,
    ProfileConfig, SavedProfile, UnpackResult,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Ok,
    Warn,
    Err,
}

#[derive(Debug, Clone)]
pub struct Notice {
    pub kind: NoticeKind,
    pub message: String,
    pub expires_at: Option<f64>,
}

pub struct PackagerApp {
    pub config_dir: PathBuf,
    pub bounce_times: HashMap<String, f64>,
    pub notice: Option<Notice>,
    pub last_time: f64,

    // Collapsible single-page sections (all closed by default for ultra-clean launch)
    pub show_advanced: bool,
    pub show_inspect: bool,
    pub show_merge: bool,
    pub show_esi: bool,

    // Profiles
    pub profiles: Vec<SavedProfile>,
    pub selected_profile_id: Option<String>,
    pub new_profile_label: String,

    // Pack section
    pub bin_path: Option<String>,
    pub nearby_config: Option<NearbyConfig>,
    pub cfg: ProfileConfig,
    pub max_size_bytes: String,
    pub out_dir_override: Option<String>,
    pub overwrite_pack: bool,
    pub sii_confirmed: bool,
    pub signing_key_path: Option<String>,
    pub public_key_out_path: Option<String>,
    pub preview: PackPreviewResult,
    pub pack_result: Option<PackResult>,

    // Inspect section
    pub inspect_efw_path: Option<String>,
    pub inspect_pubkey_path: Option<String>,
    pub inspect_check_profile: bool,
    pub inspect_result: Option<InspectResult>,
    pub unpack_result: Option<UnpackResult>,

    // Merge section
    pub merge_cfg: MergeConfig,
    pub merge_show_advanced: bool,
    pub merge_next_id: u64,
    pub merge_analysis: Option<MergeAnalysis>,

    // ESI section
    pub esi_path: Option<String>,
    pub esi_devices: Vec<EsiDeviceSummary>,
    pub esi_selected_index: usize,
    pub esi_eeprom_size: String,
    pub esi_serial: String,
    pub esi_symbol: String,
    pub esi_compare_bin: Option<String>,
    pub esi_ignore_serial: bool,
    pub esi_semantic_compare: bool,
    pub esi_result: Option<EsiConvertResult>,
}

impl PackagerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, config_dir: PathBuf) -> Self {
        theme::apply_theme(&cc.egui_ctx);

        let profiles_list = profiles::list_profiles_in(&config_dir)
            .unwrap_or_else(|_| vec![profiles::default_starter_profile()]);
        let first = profiles_list
            .first()
            .cloned()
            .unwrap_or_else(profiles::default_starter_profile);

        let mut app = Self {
            config_dir,
            bounce_times: HashMap::new(),
            notice: None,
            last_time: 0.0,

            show_advanced: false,
            show_inspect: false,
            show_merge: false,
            show_esi: false,

            selected_profile_id: Some(first.id.clone()),
            profiles: profiles_list,
            new_profile_label: String::new(),

            bin_path: None,
            nearby_config: None,
            cfg: first.config.clone(),
            max_size_bytes: first
                .max_size_bytes
                .map(|v| v.to_string())
                .unwrap_or_default(),
            out_dir_override: None,
            overwrite_pack: false,
            sii_confirmed: false,
            signing_key_path: None,
            public_key_out_path: None,
            preview: PackPreviewResult {
                canonical_filename: String::new(),
                filename_bytes: 0,
                filename_valid: true,
                resolved_out_path: None,
                bin_size: None,
                padding_bytes: 0,
                final_payload_size: None,
                final_total_size: None,
                target_id: None,
                target_canonical: None,
                fw_version_formatted: None,
                errors: Vec::new(),
                warnings: Vec::new(),
            },
            pack_result: None,

            inspect_efw_path: None,
            inspect_pubkey_path: None,
            inspect_check_profile: false,
            inspect_result: None,
            unpack_result: None,

            merge_cfg: MergeConfig {
                segments: Vec::new(),
                words: Vec::new(),
                big_endian: false,
                flash_base: Some("0x08000000".to_string()),
                flash_size: Some("0x00080000".to_string()),
                fill: 0xFF,
                hex_out: None,
                bin_out: None,
            },
            merge_show_advanced: false,
            merge_next_id: 1,
            merge_analysis: None,

            esi_path: None,
            esi_devices: Vec::new(),
            esi_selected_index: 0,
            esi_eeprom_size: String::new(),
            esi_serial: "0".to_string(),
            esi_symbol: "g_ecat_sii_image".to_string(),
            esi_compare_bin: None,
            esi_ignore_serial: false,
            esi_semantic_compare: false,
            esi_result: None,
        };

        app.refresh_preview();
        app
    }

    /// Show a temporary notice inside the fixed-height bottom status bar (zero layout shift).
    pub fn notify(&mut self, kind: NoticeKind, message: impl Into<String>) {
        let expires_at = match kind {
            NoticeKind::Ok => Some(self.last_time + 4.0),
            NoticeKind::Warn => Some(self.last_time + 6.0),
            NoticeKind::Err => None,
        };
        self.notice = Some(Notice {
            kind,
            message: message.into(),
            expires_at,
        });
    }

    pub fn next_merge_id(&mut self, prefix: &str) -> String {
        let id = format!("{}-{}", prefix, self.merge_next_id);
        self.merge_next_id += 1;
        id
    }

    pub fn add_merge_segment(&mut self, path: String, addr: String) {
        let id = self.next_merge_id("seg");
        self.merge_cfg.segments.push(MergeSegmentInput {
            id,
            path,
            addr: if addr.trim().is_empty() {
                None
            } else {
                Some(addr)
            },
        });
        self.refresh_merge_analysis();
    }

    pub fn add_merge_word(&mut self, addr: String, value: String) {
        let id = self.next_merge_id("word");
        self.merge_cfg.words.push(MergeWordInput { id, addr, value });
        self.refresh_merge_analysis();
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        for file in dropped {
            let path = file.path();
            if path.as_os_str().is_empty() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let path_str = path.to_string_lossy().into_owned();

            match ext.as_str() {
                "efw" => {
                    self.show_inspect = true;
                    self.set_inspect_efw(path_str);
                }
                "xml" => {
                    self.show_esi = true;
                    self.set_esi_path(path_str);
                }
                "hex" => {
                    self.show_merge = true;
                    self.add_merge_segment(path_str, String::new());
                }
                "bin" => {
                    self.set_bin_path(path_str);
                }
                "json" => {
                    // Auto-detect ecat-merge.json vs ecat-efw.json by JSON shape
                    let is_merge = std::fs::read_to_string(&path_str)
                        .ok()
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                        .map(|v| v.get("segments").is_some() || v.get("words").is_some())
                        .unwrap_or(false);
                    if is_merge {
                        self.show_merge = true;
                        self.import_merge_json_path(&path_str);
                    } else {
                        self.import_efw_json_path(&path_str);
                    }
                }
                _ => {
                    if ext.is_empty() {
                        self.notify(NoticeKind::Warn, "不支持识别无扩展名文件");
                    } else {
                        self.notify(
                            NoticeKind::Warn,
                            format!("不支持自动识别的文件类型：.{}", ext),
                        );
                    }
                }
            }
        }
    }

    pub fn set_bin_path(&mut self, path: String) {
        self.nearby_config = efw::detect_nearby_efw_json(&path).ok().flatten();
        self.bin_path = Some(path);
        self.pack_result = None;
        self.notice = None;
        self.refresh_preview();
    }

    pub fn import_efw_json_path(&mut self, path: &str) {
        match efw::import_efw_json(path) {
            Ok(cfg) => {
                self.cfg = cfg;
                self.nearby_config = None;
                self.sii_confirmed = false;
                self.notify(NoticeKind::Ok, format!("已导入配置：{}", path));
                self.refresh_preview();
            }
            Err(e) => {
                self.notify(NoticeKind::Err, e);
            }
        }
    }

    pub fn apply_profile(&mut self, id: &str) {
        if let Some(p) = self.profiles.iter().find(|p| p.id == id).cloned() {
            self.selected_profile_id = Some(p.id);
            self.cfg = p.config;
            self.max_size_bytes = p.max_size_bytes.map(|v| v.to_string()).unwrap_or_default();
            self.sii_confirmed = false;
            self.refresh_preview();
        }
    }

    pub fn refresh_preview(&mut self) {
        let max_bytes = if self.max_size_bytes.trim().is_empty() {
            None
        } else {
            embed_ldr_packager_lib::core::merge::parse_u64_flexible(
                &self.max_size_bytes,
                "容量上限",
            )
            .ok()
            .filter(|&v| v > 0)
        };
        let default_out_dir = self.out_dir_override.clone().or_else(|| {
            self.bin_path.as_ref().and_then(|p| {
                PathBuf::from(p)
                    .parent()
                    .map(|d| d.to_string_lossy().into_owned())
            })
        });
        let req = embed_ldr_packager_lib::types::PackPreviewRequest {
            bin_path: self.bin_path.clone(),
            project_name: self.cfg.project_name.clone(),
            project_id: self.cfg.project_id.clone(),
            hardware_id: self.cfg.hardware_id.clone(),
            hw_ver_min: self.cfg.hw_ver_min,
            hw_ver_max: self.cfg.hw_ver_max,
            target: self.cfg.target.clone(),
            fw_version: self.cfg.fw_version.clone(),
            min_allow_version: self.cfg.min_allow_version.clone(),
            foe_packet_size: self.cfg.foe_packet_size,
            max_size_bytes: max_bytes,
            out_dir: default_out_dir,
            custom_out_path: None,
        };
        self.preview = efw::preview_pack(&req);
    }

    pub fn set_inspect_efw(&mut self, path: String) {
        self.inspect_efw_path = Some(path);
        self.unpack_result = None;
        self.run_inspect();
    }

    pub fn run_inspect(&mut self) {
        let Some(path) = self.inspect_efw_path.clone() else {
            return;
        };
        let profile = if self.inspect_check_profile {
            Some(&self.cfg)
        } else {
            None
        };
        match efw::inspect_efw(&path, self.inspect_pubkey_path.as_deref(), profile) {
            Ok(res) => {
                self.inspect_result = Some(res);
                self.notice = None;
            }
            Err(e) => {
                self.inspect_result = None;
                self.notify(NoticeKind::Err, e);
            }
        }
    }

    pub fn refresh_merge_analysis(&mut self) {
        if self.merge_cfg.segments.is_empty() && self.merge_cfg.words.is_empty() {
            self.merge_analysis = None;
            return;
        }
        let req = embed_ldr_packager_lib::types::MergeRequest {
            config: self.merge_cfg.clone(),
            overwrite: true,
        };
        match embed_ldr_packager_lib::core::merge::analyze_merge(&req) {
            Ok(analysis) => self.merge_analysis = Some(analysis),
            Err(e) => {
                self.merge_analysis = None;
                self.notify(NoticeKind::Err, e);
            }
        }
    }

    pub fn import_merge_json_path(&mut self, path: &str) {
        match embed_ldr_packager_lib::core::merge::import_merge_json(path) {
            Ok(cfg) => {
                self.merge_cfg = cfg;
                self.notify(NoticeKind::Ok, format!("已导入合并配置：{}", path));
                self.refresh_merge_analysis();
            }
            Err(e) => self.notify(NoticeKind::Err, e),
        }
    }

    pub fn set_esi_path(&mut self, path: String) {
        match embed_ldr_packager_lib::core::esi2sii::parse_esi_devices(&path) {
            Ok(devices) => {
                self.esi_path = Some(path);
                self.esi_devices = devices;
                self.esi_selected_index = 0;
                self.esi_result = None;
                self.notice = None;
            }
            Err(e) => {
                self.esi_path = Some(path);
                self.esi_devices.clear();
                self.notify(NoticeKind::Err, e);
            }
        }
    }

    fn ambient_status(&self) -> Option<(NoticeKind, String)> {
        if let Some(err) = self.preview.errors.first() {
            return Some((NoticeKind::Err, err.clone()));
        }
        if let Some(a) = &self.merge_analysis {
            if let Some(ov) = a.overlaps.first() {
                return Some((NoticeKind::Err, ov.message.clone()));
            }
            if let Some(oob) = a.out_of_bounds.first() {
                return Some((NoticeKind::Err, oob.clone()));
            }
            if let Some(err) = a.errors.first() {
                return Some((NoticeKind::Err, err.clone()));
            }
        }
        if !self.max_size_bytes.trim().is_empty() {
            match embed_ldr_packager_lib::core::merge::parse_u64_flexible(
                &self.max_size_bytes,
                "容量上限",
            ) {
                Ok(0) => {
                    return Some((NoticeKind::Warn, "容量上限须为大于 0 的整数".to_string()));
                }
                Err(e) => {
                    return Some((NoticeKind::Warn, e));
                }
                Ok(_) => {}
            }
        }
        if self.preview.target_id == Some(3) && !self.sii_confirmed {
            return Some((
                NoticeKind::Warn,
                "当前目标为 SII（EEPROM）：请在高级设置中确认匹配后生成".to_string(),
            ));
        }
        if let Some(warn) = self.preview.warnings.first() {
            return Some((NoticeKind::Warn, warn.clone()));
        }
        let out_exists = self
            .preview
            .resolved_out_path
            .as_ref()
            .map(|p| std::path::Path::new(p).exists())
            .unwrap_or(false);
        if out_exists && !self.overwrite_pack {
            return Some((
                NoticeKind::Warn,
                "输出位置已存在同名文件，请勾选“覆盖同名文件”后再生成".to_string(),
            ));
        }
        None
    }

    fn section_card(
        ui: &mut egui::Ui,
        open: &mut bool,
        title: &str,
        summary: Option<&str>,
        content: impl FnOnce(&mut egui::Ui),
    ) {
        egui::Frame::NONE
            .fill(theme::BG_CARD)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(16, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let arrow = if *open { "▾" } else { "▸" };
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{}  {}", arrow, title))
                                    .size(13.5)
                                    .color(if *open { theme::INK } else { theme::INK_MUTED }),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        *open = !*open;
                    }
                    if let Some(s) = summary {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(s).size(12.0).color(theme::INK_MUTED),
                                )
                                .truncate(),
                            );
                        });
                    }
                });
                if *open {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(10.0);
                    content(ui);
                }
            });
    }
}

impl eframe::App for PackagerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.last_time = ctx.input(|i| i.time);

        // Expire transient notices automatically without touching layout height
        if let Some(exp) = self.notice.as_ref().and_then(|n| n.expires_at) {
            if self.last_time >= exp {
                self.notice = None;
            } else {
                let remain = (exp - self.last_time).max(0.05);
                ctx.request_repaint_after(Duration::from_secs_f64(remain));
            }
        }

        self.handle_dropped_files(&ctx);

        // Fixed-height bottom status bar: ALL transient notices & validation hints live here
        // so the single page never jumps or reflows by even a single pixel.
        egui::Panel::bottom("status_bar")
            .exact_size(36.0)
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG_CARD)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .inner_margin(Margin::symmetric(20, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let active_transient =
                        self.notice.as_ref().map(|n| (n.kind, n.message.clone(), true));
                    let display = active_transient
                        .or_else(|| self.ambient_status().map(|(k, m)| (k, m, false)));

                    match display {
                        Some((kind, msg, dismissible)) => {
                            let color = match kind {
                                NoticeKind::Ok => theme::OK_TEXT,
                                NoticeKind::Warn => theme::WARN_TEXT,
                                NoticeKind::Err => theme::ERR_TEXT,
                            };
                            let (dot, _) = ui
                                .allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot.center(), 3.5, color);
                            let resp = ui.add(
                                egui::Label::new(RichText::new(&msg).size(12.5).color(color))
                                    .truncate(),
                            );
                            resp.on_hover_text(&msg);
                            if dismissible {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("×")
                                                    .size(14.0)
                                                    .color(theme::INK_MUTED),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_text("关闭提示")
                                        .clicked()
                                    {
                                        self.notice = None;
                                    }
                                });
                            }
                        }
                        None => {
                            ui.label(
                                RichText::new("就绪 · 拖入 .bin / .efw / .hex / .xml 可自动识别")
                                    .size(12.0)
                                    .color(theme::INK_MUTED),
                            );
                        }
                    }
                });
            });

        // Elastic single-page content (centered max-width 860px, smoothly flexes down to min width)
        let pad_x = ((ctx.content_rect().width() - 560.0) * 0.04).clamp(14.0, 28.0) as i8;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG_CANVAS)
                    .inner_margin(Margin::symmetric(pad_x, 12)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let avail_w = ui.available_width();
                        let max_w = 860.0_f32;
                        let content_w = avail_w.min(max_w);
                        let side_gap = ((avail_w - content_w) * 0.5).max(0.0);

                        ui.horizontal(|ui| {
                            if side_gap > 0.0 {
                                ui.add_space(side_gap);
                            }
                            ui.allocate_ui_with_layout(
                                egui::vec2(content_w, ui.available_height()),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(content_w);

                                    // 1. Always-visible primary Pack card
                                    self.ui_pack_primary(ui);

                                    ui.add_space(8.0);

                                    // 2. Collapsible Advanced settings
                                    let mut open_adv = self.show_advanced;
                                    let adv_summary = format!(
                                        "{} · {}",
                                        self.cfg.project_name, self.cfg.target
                                    );
                                    Self::section_card(
                                        ui,
                                        &mut open_adv,
                                        "高级设置",
                                        Some(&adv_summary),
                                        |ui| self.ui_pack_advanced(ui),
                                    );
                                    self.show_advanced = open_adv;

                                    ui.add_space(6.0);

                                    // 3. Collapsible Inspect / Unpack (.efw)
                                    let mut open_ins = self.show_inspect;
                                    let ins_summary = self
                                        .inspect_efw_path
                                        .as_deref()
                                        .and_then(|p| {
                                            std::path::Path::new(p)
                                                .file_name()
                                                .and_then(|s| s.to_str())
                                        })
                                        .unwrap_or("核验 CRC / 签名 / 解包 .bin")
                                        .to_string();
                                    Self::section_card(
                                        ui,
                                        &mut open_ins,
                                        "查验 / 解包 (.efw)",
                                        Some(&ins_summary),
                                        |ui| self.ui_inspect_body(ui),
                                    );
                                    self.show_inspect = open_ins;

                                    ui.add_space(6.0);

                                    // 4. Collapsible Merge (.bin / .hex)
                                    let mut open_mrg = self.show_merge;
                                    let mrg_summary = if self.merge_cfg.segments.is_empty()
                                        && self.merge_cfg.words.is_empty()
                                    {
                                        "多段合并导出 .hex / .bin".to_string()
                                    } else {
                                        format!(
                                            "{} 段 · {} 字",
                                            self.merge_cfg.segments.len(),
                                            self.merge_cfg.words.len()
                                        )
                                    };
                                    Self::section_card(
                                        ui,
                                        &mut open_mrg,
                                        "产线合包 (.bin / .hex)",
                                        Some(&mrg_summary),
                                        |ui| self.ui_merge_body(ui),
                                    );
                                    self.show_merge = open_mrg;

                                    ui.add_space(6.0);

                                    // 5. Collapsible ESI -> SII (.xml)
                                    let mut open_esi = self.show_esi;
                                    let esi_summary = self
                                        .esi_path
                                        .as_deref()
                                        .and_then(|p| {
                                            std::path::Path::new(p)
                                                .file_name()
                                                .and_then(|s| s.to_str())
                                        })
                                        .unwrap_or("转换 sii.bin / C 头文件 / 对拍")
                                        .to_string();
                                    Self::section_card(
                                        ui,
                                        &mut open_esi,
                                        "ESI 转 SII (.xml)",
                                        Some(&esi_summary),
                                        |ui| self.ui_esi_body(ui),
                                    );
                                    self.show_esi = open_esi;
                                },
                            );
                        });
                    });
            });

        // Subtle drag overlay when hovering files over window
        let hovering_file = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if hovering_file {
            let screen = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("drop_overlay"),
            ));
            painter.rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(13, 148, 136, 26),
            );
            painter.rect_stroke(
                screen.shrink(14.0),
                CornerRadius::same(14),
                Stroke::new(2.0, theme::ACCENT),
                egui::StrokeKind::Inside,
            );
            painter.text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                "松开载入：.bin 打包 / .efw 查验 / .hex 合包 / .xml 转 SII",
                egui::FontId::new(17.0, egui::FontFamily::Proportional),
                theme::ACCENT_HOVER,
            );
        }
    }
}
