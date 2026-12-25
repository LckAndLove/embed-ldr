use std::path::Path;

use eframe::egui::{self, Align, CornerRadius, Layout, Margin, RichText, Stroke, Vec2};

use embed_ldr_packager_lib::core::{efw, profiles};
use embed_ldr_packager_lib::types::{PackRequest, SavedProfile};

use super::theme;
use super::PackagerApp;

fn bump_version_string(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches(['V', 'v']);
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() == 4 {
        if let (Ok(mut a), Ok(mut b), Ok(mut c), Ok(mut d)) = (
            parts[0].parse::<u32>(),
            parts[1].parse::<u32>(),
            parts[2].parse::<u32>(),
            parts[3].parse::<u32>(),
        ) {
            if a <= 255 && b <= 255 && c <= 255 && d <= 255 {
                if d < 255 {
                    d += 1;
                } else if c < 255 {
                    d = 0;
                    c += 1;
                } else if b < 255 {
                    d = 0;
                    c = 0;
                    b += 1;
                } else if a < 255 {
                    d = 0;
                    c = 0;
                    b = 0;
                    a += 1;
                }
                return format!("{}.{}.{}.{}", a, b, c, d);
            }
        }
    }
    raw.to_string()
}

impl PackagerApp {
    pub(super) fn ui_pack_tab(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;

        // ── Main Card: Dead-simple 3-step workflow ──────────────────────────
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());

            // 1. Firmware .bin picker
            ui.label(RichText::new("1. 固件文件").size(13.0).color(theme::INK_MUTED));
            ui.add_space(4.0);

            egui::Frame::NONE
                .fill(if self.bin_path.is_some() {
                    theme::ACCENT_SOFT
                } else {
                    theme::BG_SUBTLE
                })
                .stroke(Stroke::new(
                    1.0,
                    if self.bin_path.is_some() {
                        theme::ACCENT_BORDER
                    } else {
                        theme::BORDER_STRONG
                    },
                ))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(14, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let cur_bin = self.bin_path.clone();
                    let cur_size = self.preview.bin_size;
                    let mut picked_bin = None;
                    theme::row_space_between(
                        ui,
                        |ui| {
                            ui.vertical(|ui| {
                                if let Some(path) = &cur_bin {
                                    let name = Path::new(path)
                                        .file_name()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or(path);
                                    ui.label(RichText::new(name).size(15.0).strong().color(theme::INK));
                                    let size_txt = cur_size
                                        .map(theme::format_bytes)
                                        .unwrap_or_else(|| "无法读取大小".to_string());
                                    ui.label(RichText::new(size_txt).size(12.0).color(theme::INK_MUTED));
                                } else {
                                    ui.label(
                                        RichText::new("拖入 .bin 固件文件到窗口，或点击右侧选择")
                                            .size(14.0)
                                            .color(theme::INK_MUTED),
                                    );
                                }
                            });
                        },
                        |ui| {
                            let label = if cur_bin.is_some() {
                                "更换…"
                            } else {
                                "选择 .bin…"
                            };
                            if ui.button(label).clicked() {
                                picked_bin = rfd::FileDialog::new()
                                    .add_filter("固件二进制", &["bin"])
                                    .pick_file();
                            }
                        },
                    );
                    if let Some(path) = picked_bin {
                        self.set_bin_path(path.to_string_lossy().into_owned());
                    }
                });

            if let Some(nearby) = self.nearby_config.clone() {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("检测到同目录存在 ecat-efw.json")
                            .size(12.0)
                            .color(theme::INK_MUTED),
                    );
                    if ui.small_button("加载配置").clicked() {
                        self.cfg = nearby.config;
                        self.nearby_config = None;
                        changed = true;
                    }
                    if ui.small_button("忽略").clicked() {
                        self.nearby_config = None;
                    }
                });
            }

            ui.add_space(16.0);

            // 2. Version number + live filename badge
            ui.label(RichText::new("2. 版本号").size(13.0).color(theme::INK_MUTED));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let edit = egui::TextEdit::singleline(&mut self.cfg.fw_version)
                    .font(egui::FontId::new(16.0, egui::FontFamily::Monospace))
                    .desired_width(160.0)
                    .hint_text("1.0.0.0");
                if ui.add(edit).changed() {
                    changed = true;
                }
                if ui
                    .add(egui::Button::new(RichText::new("+1").strong()).min_size(Vec2::new(42.0, 30.0)))
                    .on_hover_text("版本号末位自动 +1")
                    .clicked()
                {
                    self.cfg.fw_version = bump_version_string(&self.cfg.fw_version);
                    changed = true;
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let bytes = self.preview.filename_bytes;
                    let valid = self.preview.filename_valid;
                    let (bg, border, fg) = if valid {
                        (theme::OK_BG, theme::OK_BORDER, theme::OK_TEXT)
                    } else {
                        (theme::ERR_BG, theme::ERR_BORDER, theme::ERR_TEXT)
                    };
                    theme::badge(ui, &format!("{}/31 B", bytes), bg, border, fg);
                    if !self.preview.canonical_filename.is_empty() {
                        ui.label(
                            RichText::new(&self.preview.canonical_filename)
                                .monospace()
                                .size(13.0)
                                .color(if valid { theme::INK } else { theme::ERR_TEXT }),
                        );
                    }
                });
            });

            // SII safety check (only when SII target selected)
            let is_sii = self.preview.target_id == Some(3);
            if is_sii {
                ui.add_space(8.0);
                theme::banner(
                    ui,
                    "当前目标为 SII（EEPROM）：载荷须为偶数字节，且错误内容可能导致从站无法启动。",
                    theme::WARN_BG,
                    theme::WARN_BORDER,
                    theme::WARN_TEXT,
                );
                ui.checkbox(&mut self.sii_confirmed, "我已确认本次 SII 文件与目标设备匹配");
            }

            // Inline preview errors/warnings
            if !self.preview.errors.is_empty() {
                ui.add_space(10.0);
                for err in &self.preview.errors {
                    theme::banner(ui, err, theme::ERR_BG, theme::ERR_BORDER, theme::ERR_TEXT);
                }
            }
            for warn in &self.preview.warnings {
                ui.add_space(6.0);
                theme::banner(ui, warn, theme::WARN_BG, theme::WARN_BORDER, theme::WARN_TEXT);
            }

            ui.add_space(16.0);

            // 3. Primary Generate Button
            let out_exists = self
                .preview
                .resolved_out_path
                .as_ref()
                .map(|p| Path::new(p).exists())
                .unwrap_or(false);
            if out_exists && !self.overwrite_pack {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("输出位置已存在同名文件")
                            .size(12.5)
                            .color(theme::WARN_TEXT),
                    );
                    ui.checkbox(&mut self.overwrite_pack, "允许覆盖");
                });
                ui.add_space(4.0);
            }

            let can_pack = self.bin_path.is_some()
                && self.preview.errors.is_empty()
                && (!is_sii || self.sii_confirmed)
                && (!out_exists || self.overwrite_pack);

            if theme::primary_button(ui, "生成升级包 (.efw)", can_pack, 42.0).clicked() {
                self.do_pack();
            }

            if let Some(err) = &self.pack_error {
                ui.add_space(10.0);
                theme::banner(ui, err, theme::ERR_BG, theme::ERR_BORDER, theme::ERR_TEXT);
            }
        });

        // ── Result Card (shown only after successful pack) ──────────────────
        if let Some(res) = self.pack_result.clone() {
            ui.add_space(12.0);
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                theme::row_space_between(
                    ui,
                    |ui| {
                        ui.label(
                            RichText::new("已生成升级包")
                                .size(14.5)
                                .strong()
                                .color(theme::OK_TEXT),
                        );
                    },
                    |ui| {
                        if ui.button("打开所在目录").clicked() {
                            if let Err(e) = theme::reveal_in_folder(&res.out_path) {
                                self.pack_error = Some(e);
                            }
                        }
                    },
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("FoE 文件名：").size(13.0).color(theme::INK_MUTED));
                    theme::copy_pill(
                        ui,
                        "pack-foe-name",
                        &res.foe_filename,
                        &res.foe_filename,
                        &mut self.bounce_times,
                        true,
                        14.0,
                    );
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "总大小 {} · Header CRC {} · Payload CRC {}",
                            theme::format_bytes(res.total_size),
                            res.header_crc32,
                            res.payload_crc32
                        ))
                        .size(12.0)
                        .color(theme::INK_MUTED),
                    );
                    let short_sha = if res.file_sha256.len() > 12 {
                        format!("SHA-256 {}…", &res.file_sha256[..12])
                    } else {
                        format!("SHA-256 {}", res.file_sha256)
                    };
                    theme::copy_pill(
                        ui,
                        "pack-sha256",
                        &short_sha,
                        &res.file_sha256,
                        &mut self.bounce_times,
                        true,
                        11.5,
                    );
                });
                if res.signed {
                    if let Some(kid) = &res.key_id_hex {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("Ed25519ph 已签名 · Key ID: {}", kid))
                                .size(12.0)
                                .color(theme::ACCENT_HOVER),
                        );
                    }
                }
            });
        }

        // ── Collapsible Advanced Settings (closed by default) ───────────────
        ui.add_space(12.0);
        egui::Frame::NONE
            .fill(theme::BG_CARD)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(18, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let arrow = if self.show_advanced { "▾" } else { "▸" };
                let header_text = format!(
                    "{} 高级设置（项目 / 硬件 / 目标 / 签名 / 模板）",
                    arrow
                );
                if ui
                    .add(
                        egui::Button::new(RichText::new(header_text).size(13.0).color(theme::INK_MUTED))
                            .frame(false),
                    )
                    .clicked()
                {
                    self.show_advanced = !self.show_advanced;
                }

                if self.show_advanced {
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(10.0);

                    // Profile selector + two-way add / delete
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("机型模板").size(13.0).color(theme::INK_MUTED));
                        let current_label = self
                            .selected_profile_id
                            .as_ref()
                            .and_then(|id| self.profiles.iter().find(|p| &p.id == id))
                            .map(|p| p.label.as_str())
                            .unwrap_or("选择模板…");
                        egui::ComboBox::from_id_salt("profile_select")
                            .selected_text(current_label)
                            .width(220.0)
                            .show_ui(ui, |ui| {
                                let items: Vec<(String, String)> = self
                                    .profiles
                                    .iter()
                                    .map(|p| (p.id.clone(), p.label.clone()))
                                    .collect();
                                for (id, label) in items {
                                    let selected = self.selected_profile_id.as_deref() == Some(id.as_str());
                                    if ui.selectable_label(selected, label).clicked() {
                                        self.apply_profile(&id);
                                        changed = true;
                                    }
                                }
                            });

                        if let Some(sel_id) = self.selected_profile_id.clone() {
                            if ui.small_button("×").on_hover_text("删除当前模板").clicked() {
                                match profiles::delete_profile_in(&self.config_dir, &sel_id) {
                                    Ok(()) => {
                                        self.profiles.retain(|p| p.id != sel_id);
                                        self.selected_profile_id =
                                            self.profiles.first().map(|p| p.id.clone());
                                        self.profile_status = Some((true, "已删除模板".to_string()));
                                    }
                                    Err(e) => self.profile_status = Some((false, e)),
                                }
                            }
                        }

                        if ui.button("导入 ecat-efw.json").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("JSON 配置", &["json"])
                                .pick_file()
                            {
                                self.import_efw_json_path(&path.to_string_lossy());
                            }
                        }
                        if ui.button("导出 ecat-efw.json").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_file_name("ecat-efw.json")
                                .add_filter("JSON 配置", &["json"])
                                .save_file()
                            {
                                match efw::export_efw_json(&path.to_string_lossy(), &self.cfg, true) {
                                    Ok(saved) => {
                                        self.profile_status = Some((true, format!("已导出：{}", saved)));
                                    }
                                    Err(e) => self.profile_status = Some((false, e)),
                                }
                            }
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_profile_label)
                                .desired_width(220.0)
                                .hint_text("输入模板名称并保存…"),
                        );
                        if ui.button("保存为模板").clicked() {
                            let label = self.new_profile_label.trim().to_string();
                            if label.is_empty() {
                                self.profile_status = Some((false, "请先填写模板名称".to_string()));
                            } else {
                                let profile = SavedProfile {
                                    id: String::new(),
                                    label,
                                    stack_hint: if self.cfg.foe_packet_size > 0 {
                                        "soes".to_string()
                                    } else {
                                        "ssc".to_string()
                                    },
                                    max_size_bytes: self.max_size_bytes.trim().parse::<u64>().ok(),
                                    trusted_public_key_path: None,
                                    config: self.cfg.clone(),
                                };
                                match profiles::save_profile_in(&self.config_dir, profile) {
                                    Ok(saved) => {
                                        self.selected_profile_id = Some(saved.id.clone());
                                        self.profiles.push(saved);
                                        self.new_profile_label.clear();
                                        self.profile_status = Some((true, "模板已保存".to_string()));
                                    }
                                    Err(e) => self.profile_status = Some((false, e)),
                                }
                            }
                        }
                    });

                    if let Some((ok, msg)) = &self.profile_status {
                        ui.label(
                            RichText::new(msg)
                                .size(12.0)
                                .color(if *ok { theme::OK_TEXT } else { theme::ERR_TEXT }),
                        );
                    }

                    ui.add_space(10.0);

                    // Metadata grid
                    egui::Grid::new("pack_adv_grid")
                        .num_columns(4)
                        .spacing([14.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("项目名");
                            if ui
                                .add(egui::TextEdit::singleline(&mut self.cfg.project_name).desired_width(150.0))
                                .changed()
                            {
                                changed = true;
                            }
                            ui.label("目标");
                            if ui
                                .add(egui::TextEdit::singleline(&mut self.cfg.target).desired_width(150.0).hint_text("MCU / FPGA / SII"))
                                .changed()
                            {
                                self.sii_confirmed = false;
                                changed = true;
                            }
                            ui.end_row();

                            ui.label("Project ID");
                            if ui
                                .add(egui::TextEdit::singleline(&mut self.cfg.project_id).desired_width(150.0))
                                .changed()
                            {
                                changed = true;
                            }
                            ui.label("Hardware ID");
                            if ui
                                .add(egui::TextEdit::singleline(&mut self.cfg.hardware_id).desired_width(150.0))
                                .changed()
                            {
                                changed = true;
                            }
                            ui.end_row();

                            ui.label("硬件版本下限");
                            if ui.add(egui::DragValue::new(&mut self.cfg.hw_ver_min)).changed() {
                                changed = true;
                            }
                            ui.label("硬件版本上限");
                            if ui.add(egui::DragValue::new(&mut self.cfg.hw_ver_max)).changed() {
                                changed = true;
                            }
                            ui.end_row();

                            ui.label("防回滚下限");
                            if ui
                                .add(egui::TextEdit::singleline(&mut self.cfg.min_allow_version).desired_width(150.0))
                                .changed()
                            {
                                changed = true;
                            }
                            ui.label("SOES 包长规避");
                            if ui
                                .add(egui::DragValue::new(&mut self.cfg.foe_packet_size).suffix(" B"))
                                .on_hover_text("填 0 关闭；SOES 常见填 512 或 128")
                                .changed()
                            {
                                changed = true;
                            }
                            ui.end_row();

                            ui.label("容量上限(可选)");
                            if ui
                                .add(egui::TextEdit::singleline(&mut self.max_size_bytes).desired_width(150.0).hint_text("字节数，如 262144"))
                                .changed()
                            {
                                changed = true;
                            }
                            ui.label("");
                            ui.label("");
                            ui.end_row();
                        });

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label("输出目录");
                        let txt = self
                            .out_dir_override
                            .as_deref()
                            .unwrap_or("默认与输入 .bin 同目录");
                        ui.label(RichText::new(txt).size(12.5).color(theme::INK_MUTED));
                        if ui.small_button("选择…").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.out_dir_override = Some(dir.to_string_lossy().into_owned());
                                changed = true;
                            }
                        }
                        if self.out_dir_override.is_some() && ui.small_button("重置").clicked() {
                            self.out_dir_override = None;
                            changed = true;
                        }
                    });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Ed25519ph 私钥");
                        let txt = self
                            .signing_key_path
                            .as_deref()
                            .unwrap_or("未启用（仅本次内存签名，不持久化）");
                        ui.label(RichText::new(txt).size(12.5).color(theme::INK_MUTED));
                        if ui.small_button("选择…").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("密钥文件", &["bin", "hex", "txt", "key"])
                                .pick_file()
                            {
                                self.signing_key_path = Some(path.to_string_lossy().into_owned());
                            }
                        }
                        if self.signing_key_path.is_some() && ui.small_button("清除").clicked() {
                            self.signing_key_path = None;
                            self.public_key_out_path = None;
                        }
                    });

                    if self.signing_key_path.is_some() {
                        ui.horizontal(|ui| {
                            ui.label("同时导出公钥");
                            let txt = self.public_key_out_path.as_deref().unwrap_or("不导出");
                            ui.label(RichText::new(txt).size(12.5).color(theme::INK_MUTED));
                            if ui.small_button("路径…").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_file_name("device-trust-key.bin")
                                    .add_filter("公钥文件", &["bin", "pub"])
                                    .save_file()
                                {
                                    self.public_key_out_path =
                                        Some(path.to_string_lossy().into_owned());
                                }
                            }
                            if self.public_key_out_path.is_some() && ui.small_button("清除").clicked() {
                                self.public_key_out_path = None;
                            }
                        });
                    }
                }
            });

        if changed {
            self.refresh_preview();
        }
    }

    fn do_pack(&mut self) {
        let Some(bin_path) = self.bin_path.clone() else {
            return;
        };
        let out_dir = self.out_dir_override.clone().or_else(|| {
            Path::new(&bin_path)
                .parent()
                .map(|d| d.to_string_lossy().into_owned())
        });
        let req = PackRequest {
            bin_path,
            project_name: self.cfg.project_name.clone(),
            project_id: self.cfg.project_id.clone(),
            hardware_id: self.cfg.hardware_id.clone(),
            hw_ver_min: self.cfg.hw_ver_min,
            hw_ver_max: self.cfg.hw_ver_max,
            target: self.cfg.target.clone(),
            fw_version: self.cfg.fw_version.clone(),
            min_allow_version: self.cfg.min_allow_version.clone(),
            foe_packet_size: self.cfg.foe_packet_size,
            out_path: None,
            out_dir,
            overwrite: self.overwrite_pack,
            signing_key_path: self.signing_key_path.clone(),
            public_key_out_path: self.public_key_out_path.clone(),
        };
        match efw::pack_efw(&req) {
            Ok(res) => {
                self.pack_result = Some(res);
                self.pack_error = None;
                self.refresh_preview();
            }
            Err(e) => {
                self.pack_error = Some(e);
            }
        }
    }
}
