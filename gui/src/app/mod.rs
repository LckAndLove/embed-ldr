mod esi_tab;
mod inspect_tab;
mod merge_tab;
mod pack_tab;
mod theme;

use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui::{self, Align, Color32, CornerRadius, Layout, Margin, RichText, Stroke};

use embed_ldr_packager_lib::core::{efw, profiles};
use embed_ldr_packager_lib::types::{
    EsiConvertResult, EsiDeviceSummary, InspectResult, MergeAnalysis, MergeConfig,
    MergeSegmentInput, MergeWordInput, NearbyConfig, PackPreviewResult, PackResult,
    ProfileConfig, SavedProfile, UnpackResult,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Pack,
    Inspect,
    Merge,
    Esi,
}

pub struct PackagerApp {
    pub tab: Tab,
    pub config_dir: PathBuf,
    pub bounce_times: HashMap<String, f64>,
    pub icon_texture: Option<egui::TextureHandle>,

    // Profiles
    pub profiles: Vec<SavedProfile>,
    pub selected_profile_id: Option<String>,
    pub new_profile_label: String,
    pub profile_status: Option<(bool, String)>,

    // Pack tab
    pub bin_path: Option<String>,
    pub nearby_config: Option<NearbyConfig>,
    pub cfg: ProfileConfig,
    pub max_size_bytes: String,
    pub out_dir_override: Option<String>,
    pub overwrite_pack: bool,
    pub sii_confirmed: bool,
    pub show_advanced: bool,
    pub signing_key_path: Option<String>,
    pub public_key_out_path: Option<String>,
    pub preview: PackPreviewResult,
    pub pack_result: Option<PackResult>,
    pub pack_error: Option<String>,

    // Inspect tab
    pub inspect_efw_path: Option<String>,
    pub inspect_pubkey_path: Option<String>,
    pub inspect_check_profile: bool,
    pub inspect_result: Option<InspectResult>,
    pub inspect_error: Option<String>,
    pub unpack_result: Option<UnpackResult>,

    // Merge tab
    pub merge_cfg: MergeConfig,
    pub merge_overwrite: bool,
    pub merge_show_advanced: bool,
    pub merge_next_id: u64,
    pub merge_analysis: Option<MergeAnalysis>,
    pub merge_status: Option<(bool, String)>,

    // ESI tab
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
    pub esi_error: Option<String>,
}

impl PackagerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, config_dir: PathBuf, icon_rgba: Option<(Vec<u8>, u32, u32)>) -> Self {
        theme::apply_theme(&cc.egui_ctx);

        let icon_texture = icon_rgba.map(|(rgba, w, h)| {
            let color_image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
            cc.egui_ctx
                .load_texture("app_icon", color_image, egui::TextureOptions::LINEAR)
        });

        let profiles_list = profiles::list_profiles_in(&config_dir)
            .unwrap_or_else(|_| vec![profiles::default_starter_profile()]);
        let first = profiles_list
            .first()
            .cloned()
            .unwrap_or_else(profiles::default_starter_profile);

        let mut app = Self {
            tab: Tab::Pack,
            config_dir,
            bounce_times: HashMap::new(),
            icon_texture,

            selected_profile_id: Some(first.id.clone()),
            profiles: profiles_list,
            new_profile_label: String::new(),
            profile_status: None,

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
            show_advanced: false,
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
            pack_error: None,

            inspect_efw_path: None,
            inspect_pubkey_path: None,
            inspect_check_profile: false,
            inspect_result: None,
            inspect_error: None,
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
            merge_overwrite: false,
            merge_show_advanced: false,
            merge_next_id: 1,
            merge_analysis: None,
            merge_status: None,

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
            esi_error: None,
        };

        app.refresh_preview();
        app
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
                    self.tab = Tab::Inspect;
                    self.set_inspect_efw(path_str);
                }
                "xml" => {
                    self.tab = Tab::Esi;
                    self.set_esi_path(path_str);
                }
                "hex" => {
                    self.tab = Tab::Merge;
                    self.add_merge_segment(path_str, String::new());
                }
                "bin" => match self.tab {
                    Tab::Merge => {
                        self.add_merge_segment(path_str, "0x08000000".to_string());
                    }
                    Tab::Esi => {
                        self.esi_compare_bin = Some(path_str);
                    }
                    _ => {
                        self.tab = Tab::Pack;
                        self.set_bin_path(path_str);
                    }
                },
                "json" => match self.tab {
                    Tab::Merge => {
                        self.import_merge_json_path(&path_str);
                    }
                    _ => {
                        self.tab = Tab::Pack;
                        self.import_efw_json_path(&path_str);
                    }
                },
                _ => {}
            }
        }
    }

    pub fn set_bin_path(&mut self, path: String) {
        self.nearby_config = efw::detect_nearby_efw_json(&path).ok().flatten();
        self.bin_path = Some(path);
        self.pack_error = None;
        self.pack_result = None;
        self.refresh_preview();
    }

    pub fn import_efw_json_path(&mut self, path: &str) {
        match efw::import_efw_json(path) {
            Ok(cfg) => {
                self.cfg = cfg;
                self.nearby_config = None;
                self.profile_status = Some((true, format!("已导入：{}", path)));
                self.refresh_preview();
            }
            Err(e) => {
                self.pack_error = Some(e);
            }
        }
    }

    pub fn apply_profile(&mut self, id: &str) {
        if let Some(p) = self.profiles.iter().find(|p| p.id == id).cloned() {
            self.selected_profile_id = Some(p.id);
            self.cfg = p.config;
            self.max_size_bytes = p.max_size_bytes.map(|v| v.to_string()).unwrap_or_default();
            self.profile_status = None;
            self.sii_confirmed = false;
            self.refresh_preview();
        }
    }

    pub fn refresh_preview(&mut self) {
        let max_bytes = self
            .max_size_bytes
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|&v| v > 0);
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
                self.inspect_error = None;
            }
            Err(e) => {
                self.inspect_result = None;
                self.inspect_error = Some(e);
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
            overwrite: self.merge_overwrite,
        };
        match embed_ldr_packager_lib::core::merge::analyze_merge(&req) {
            Ok(analysis) => self.merge_analysis = Some(analysis),
            Err(e) => {
                self.merge_analysis = None;
                self.merge_status = Some((false, e));
            }
        }
    }

    pub fn import_merge_json_path(&mut self, path: &str) {
        match embed_ldr_packager_lib::core::merge::import_merge_json(path) {
            Ok(cfg) => {
                self.merge_cfg = cfg;
                self.merge_status = Some((true, format!("已导入：{}", path)));
                self.refresh_merge_analysis();
            }
            Err(e) => self.merge_status = Some((false, e)),
        }
    }

    pub fn set_esi_path(&mut self, path: String) {
        match embed_ldr_packager_lib::core::esi2sii::parse_esi_devices(&path) {
            Ok(devices) => {
                self.esi_path = Some(path);
                self.esi_devices = devices;
                self.esi_selected_index = 0;
                self.esi_result = None;
                self.esi_error = None;
            }
            Err(e) => {
                self.esi_path = Some(path);
                self.esi_devices.clear();
                self.esi_error = Some(e);
            }
        }
    }
}

impl eframe::App for PackagerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_dropped_files(&ctx);

        // Top navigation bar
        egui::Panel::top("top_bar")
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG_CARD)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .inner_margin(Margin::symmetric(20, 12)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(tex) = &self.icon_texture {
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(egui::vec2(26.0, 26.0))
                                .corner_radius(CornerRadius::same(6)),
                        );
                        ui.add_space(4.0);
                    }
                    ui.label(
                        RichText::new("embed-ldr")
                            .size(16.0)
                            .strong()
                            .color(theme::INK),
                    );
                    ui.label(
                        RichText::new("升级包工具")
                            .size(14.0)
                            .color(theme::INK_MUTED),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let tabs = [
                            (Tab::Esi, "ESI"),
                            (Tab::Merge, "合包"),
                            (Tab::Inspect, "查验"),
                            (Tab::Pack, "生成"),
                        ];
                        for (t, label) in tabs {
                            let active = self.tab == t;
                            let btn = egui::Button::new(
                                RichText::new(label)
                                    .size(13.5)
                                    .color(if active {
                                        Color32::WHITE
                                    } else {
                                        theme::INK_MUTED
                                    }),
                            )
                            .fill(if active {
                                theme::ACCENT
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(7))
                            .min_size(egui::vec2(56.0, 28.0));
                            if ui.add(btn).clicked() {
                                self.tab = t;
                                if t == Tab::Inspect && self.inspect_efw_path.is_some() {
                                    self.run_inspect();
                                } else if t == Tab::Merge {
                                    self.refresh_merge_analysis();
                                }
                            }
                        }
                    });
                });
            });

        // Subtle drag overlay when hovering files over window
        let hovering_file = ctx.input(|i| !i.raw.hovered_files.is_empty());

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG_CANVAS)
                    .inner_margin(Margin::symmetric(24, 20)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        match self.tab {
                            Tab::Pack => self.ui_pack_tab(ui),
                            Tab::Inspect => self.ui_inspect_tab(ui),
                            Tab::Merge => self.ui_merge_tab(ui),
                            Tab::Esi => self.ui_esi_tab(ui),
                        }
                    });
            });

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
            let hint = match self.tab {
                Tab::Pack => "松开载入 .bin 固件（或 .efw 自动查验）",
                Tab::Inspect => "松开查验 .efw 升级包",
                Tab::Merge => "松开添加 .bin / .hex 镜像段",
                Tab::Esi => "松开载入 ESI .xml 或对比 .bin",
            };
            painter.text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                hint,
                egui::FontId::new(18.0, egui::FontFamily::Proportional),
                theme::ACCENT_HOVER,
            );
        }
    }
}
