use std::path::Path;

use eframe::egui::{self, Align, CornerRadius, Layout, Margin, RichText, Stroke, Vec2};

use embed_ldr_packager_lib::core::{efw, profiles};
use embed_ldr_packager_lib::types::{PackRequest, SavedProfile};

use super::theme;
use super::{NoticeKind, PackagerApp};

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
    pub(super) fn ui_pack_primary(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;

        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());

            // 1. Firmware .bin picker (fixed height, elastic width)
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
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_height(44.0);
                    let cur_bin = self.bin_path.clone();
                    let cur_size = self.preview.bin_size;
                    let has_nearby = self.nearby_config.is_some();
                    let mut apply_nearby = false;
                    let mut picked_bin = None;

                    ui.horizontal_centered(|ui| {
                        let right_reserve = if has_nearby { 210.0 } else { 108.0 };
                        let left_w = (ui.available_width() - right_reserve).max(120.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(left_w, 40.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                if let Some(path) = &cur_bin {
                                    ui.vertical(|ui| {
                                        let name = Path::new(path)
                                            .file_name()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or(path);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(name)
                                                    .size(15.0)
                                                    .strong()
                                                    .color(theme::INK),
                                            )
                                            .truncate(),
                                        );
                                        let size_txt = cur_size
                                            .map(theme::format_bytes)
                                            .unwrap_or_else(|| "无法读取大小".to_string());
                                        ui.label(
                                            RichText::new(size_txt)
                                                .size(12.0)
                                                .color(theme::INK_MUTED),
                                        );
                                    });
                                } else {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new("拖入 .bin 固件文件到窗口，或点击右侧选择")
                                                .size(14.0)
                                                .color(theme::INK_MUTED),
                                        )
                                        .truncate(),
                                    );
                                }
                            },
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
                            if has_nearby && ui.button("载入同目录配置").clicked() {
                                apply_nearby = true;
                            }
                        });
                    });

                    if let Some(path) = picked_bin {
                        self.set_bin_path(path.to_string_lossy().into_owned());
                    } else if apply_nearby {
                        if let Some(nearby) = self.nearby_config.take() {
                            self.cfg = nearby.config;
                            self.notify(NoticeKind::Ok, "已载入同目录 ecat-efw.json");
                            changed = true;
                        }
                    }
                });

            ui.add_space(12.0);

            // 2. Version number + live filename badge (elastic single row)
            ui.label(RichText::new("2. 版本号").size(13.0).color(theme::INK_MUTED));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let ver_w = (ui.available_width() * 0.25).clamp(118.0, 180.0);
                let edit = egui::TextEdit::singleline(&mut self.cfg.fw_version)
                    .font(egui::FontId::new(16.0, egui::FontFamily::Monospace))
                    .desired_width(ver_w)
                    .hint_text("1.0.0.0");
                if ui.add(edit).changed() {
                    changed = true;
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new("+1").strong())
                            .min_size(Vec2::new(42.0, 30.0)),
                    )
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
                        ui.add(
                            egui::Label::new(
                                RichText::new(&self.preview.canonical_filename)
                                    .monospace()
                                    .size(13.0)
                                    .color(if valid { theme::INK } else { theme::ERR_TEXT }),
                            )
                            .truncate(),
                        );
                    }
                });
            });

            // Fixed quiet helper row
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.overwrite_pack, "覆盖同名文件");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let out_hint = if self.out_dir_override.is_some() {
                        "自定义输出目录"
                    } else {
                        "默认输出到 .bin 同目录"
                    };
                    ui.label(RichText::new(out_hint).size(12.0).color(theme::INK_MUTED));
                });
            });

            ui.add_space(12.0);

            // 3. Primary Generate Button (Y position stays permanently locked)
            let is_sii = self.preview.target_id == Some(3);
            let out_exists = self
                .preview
                .resolved_out_path
                .as_ref()
                .map(|p| Path::new(p).exists())
                .unwrap_or(false);
            let can_pack = self.bin_path.is_some()
                && self.preview.errors.is_empty()
                && (!is_sii || self.sii_confirmed)
                && (!out_exists || self.overwrite_pack);

            if theme::primary_button(ui, "生成升级包 (.efw)", can_pack, 40.0).clicked() {
                self.do_pack();
            }

            // Reserved fixed-height result slot (never shifts elements below)
            ui.add_space(10.0);
            egui::Frame::NONE
                .fill(theme::BG_SUBTLE)
                .stroke(Stroke::new(
                    1.0,
                    if self.pack_result.is_some() {
                        theme::OK_BORDER
                    } else {
                        theme::BORDER
                    },
                ))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(14, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_height(42.0);

                    if let Some(res) = self.pack_result.clone() {
                        let slot_w = ui.available_width();
                        ui.horizontal_centered(|ui| {
                            theme::copy_pill(
                                ui,
                                "pack-foe-name",
                                &res.foe_filename,
                                &res.foe_filename,
                                &mut self.bounce_times,
                                true,
                                13.5,
                            );
                            if slot_w >= 470.0 {
                                let short_sha = if res.file_sha256.len() > 10 {
                                    format!("SHA {}", &res.file_sha256[..10])
                                } else {
                                    format!("SHA {}", res.file_sha256)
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
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("打开目录").clicked() {
                                    if let Err(e) = theme::reveal_in_folder(&res.out_path) {
                                        self.notify(NoticeKind::Err, e);
                                    }
                                }
                                if slot_w >= 560.0 {
                                    ui.label(
                                        RichText::new(format!("{} B", res.total_size))
                                            .size(12.0)
                                            .color(theme::INK_MUTED),
                                    );
                                }
                            });
                        });
                    } else {
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                RichText::new("生成后在此显示 FoE 文件名（点击复制）与打开目录入口")
                                    .size(12.5)
                                    .color(theme::INK_MUTED),
                            );
                        });
                    }
                });
        });

        if changed {
            self.refresh_preview();
        }
    }

    pub(super) fn ui_pack_advanced(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;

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
                .width(210.0)
                .show_ui(ui, |ui| {
                    let items: Vec<(String, String)> = self
                        .profiles
                        .iter()
                        .map(|p| (p.id.clone(), p.label.clone()))
                        .collect();
                    for (id, label) in items {
                        let selected =
                            self.selected_profile_id.as_deref() == Some(id.as_str());
                        if ui.selectable_label(selected, label).clicked() {
                            self.apply_profile(&id);
                            changed = true;
                        }
                    }
                });

            if let Some(sel_id) = self.selected_profile_id.clone() {
                if ui.button("×").on_hover_text("删除当前模板").clicked() {
                    match profiles::delete_profile_in(&self.config_dir, &sel_id) {
                        Ok(()) => {
                            self.profiles.retain(|p| p.id != sel_id);
                            self.selected_profile_id =
                                self.profiles.first().map(|p| p.id.clone());
                            self.notify(NoticeKind::Ok, "已删除模板");
                        }
                        Err(e) => self.notify(NoticeKind::Err, e),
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
                        Ok(saved) => self.notify(NoticeKind::Ok, format!("已导出：{}", saved)),
                        Err(e) => self.notify(NoticeKind::Err, e),
                    }
                }
            }
        });

        ui.horizontal(|ui| {
            let input_w = (ui.available_width() - 104.0).clamp(140.0, 280.0);
            ui.add(
                egui::TextEdit::singleline(&mut self.new_profile_label)
                    .desired_width(input_w)
                    .hint_text("输入模板名称并保存…"),
            );
            if ui.button("保存为模板").clicked() {
                let label = self.new_profile_label.trim().to_string();
                if label.is_empty() {
                    self.notify(NoticeKind::Warn, "请先填写模板名称");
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
                            self.notify(NoticeKind::Ok, "模板已保存");
                        }
                        Err(e) => self.notify(NoticeKind::Err, e),
                    }
                }
            }
        });

        ui.add_space(10.0);

        // Elastic 50/50 two-column metadata layout (never squishes one column!)
        let label_w = 96.0;
        let row_input = |ui: &mut egui::Ui, label: &str, text: &mut String, hint: &str| -> bool {
            let mut dirty = false;
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(label_w, 26.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(RichText::new(label).size(13.0).color(theme::INK_MUTED));
                    },
                );
                let w = ui.available_width().max(80.0);
                if ui
                    .add(
                        egui::TextEdit::singleline(text)
                            .desired_width(w)
                            .hint_text(hint),
                    )
                    .changed()
                {
                    dirty = true;
                }
            });
            dirty
        };

        ui.columns(2, |cols| {
            cols[0].spacing_mut().item_spacing.y = 8.0;
            cols[1].spacing_mut().item_spacing.y = 8.0;

            if row_input(&mut cols[0], "项目名", &mut self.cfg.project_name, "SERVO_DRV") {
                changed = true;
            }
            if row_input(&mut cols[1], "目标", &mut self.cfg.target, "MCU / FPGA / SII") {
                self.sii_confirmed = false;
                changed = true;
            }

            if row_input(&mut cols[0], "Project ID", &mut self.cfg.project_id, "0x10010001") {
                changed = true;
            }
            if row_input(&mut cols[1], "Hardware ID", &mut self.cfg.hardware_id, "0x00000001") {
                changed = true;
            }

            cols[0].horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(label_w, 26.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(RichText::new("硬件版本下限").size(13.0).color(theme::INK_MUTED));
                    },
                );
                if ui.add(egui::DragValue::new(&mut self.cfg.hw_ver_min)).changed() {
                    changed = true;
                }
            });
            cols[1].horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(label_w, 26.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(RichText::new("硬件版本上限").size(13.0).color(theme::INK_MUTED));
                    },
                );
                if ui.add(egui::DragValue::new(&mut self.cfg.hw_ver_max)).changed() {
                    changed = true;
                }
            });

            if row_input(
                &mut cols[0],
                "防回滚下限",
                &mut self.cfg.min_allow_version,
                "0 或 1.0.0.0",
            ) {
                changed = true;
            }
            cols[1].horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(label_w, 26.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(RichText::new("SOES 包长规避").size(13.0).color(theme::INK_MUTED));
                    },
                );
                if ui
                    .add(egui::DragValue::new(&mut self.cfg.foe_packet_size).suffix(" B"))
                    .on_hover_text("填 0 关闭；SOES 常见填 512 或 128")
                    .changed()
                {
                    changed = true;
                }
            });

            if row_input(
                &mut cols[0],
                "容量上限(可选)",
                &mut self.max_size_bytes,
                "字节数，如 262144",
            ) {
                changed = true;
            }
            if self.preview.target_id == Some(3) {
                cols[1].horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(label_w, 26.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.label(RichText::new("SII 安全确认").size(13.0).color(theme::WARN_TEXT));
                        },
                    );
                    ui.checkbox(&mut self.sii_confirmed, "已核对目标匹配");
                });
            }
        });

        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("输出目录");
            let txt = self
                .out_dir_override
                .as_deref()
                .unwrap_or("默认与输入 .bin 同目录");
            ui.add(
                egui::Label::new(RichText::new(txt).size(12.5).color(theme::INK_MUTED)).truncate(),
            );
            if ui.button("选择…").clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.out_dir_override = Some(dir.to_string_lossy().into_owned());
                    changed = true;
                }
            }
            if self.out_dir_override.is_some() && ui.button("重置").clicked() {
                self.out_dir_override = None;
                changed = true;
            }
        });

        ui.horizontal_wrapped(|ui| {
            ui.label("Ed25519ph 私钥");
            let txt = self
                .signing_key_path
                .as_deref()
                .unwrap_or("未启用（仅本次内存签名，不持久化）");
            ui.add(
                egui::Label::new(RichText::new(txt).size(12.5).color(theme::INK_MUTED)).truncate(),
            );
            if ui.button("选择…").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("密钥文件", &["bin", "hex", "txt", "key"])
                    .pick_file()
                {
                    self.signing_key_path = Some(path.to_string_lossy().into_owned());
                }
            }
            if self.signing_key_path.is_some() && ui.button("清除").clicked() {
                self.signing_key_path = None;
                self.public_key_out_path = None;
            }
        });

        if self.signing_key_path.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.label("同时导出公钥");
                let txt = self.public_key_out_path.as_deref().unwrap_or("不导出");
                ui.label(RichText::new(txt).size(12.5).color(theme::INK_MUTED));
                if ui.button("路径…").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("device-trust-key.bin")
                        .add_filter("公钥文件", &["bin", "pub"])
                        .save_file()
                    {
                        self.public_key_out_path = Some(path.to_string_lossy().into_owned());
                    }
                }
                if self.public_key_out_path.is_some() && ui.button("清除").clicked() {
                    self.public_key_out_path = None;
                }
            });
        }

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
                let name = res.foe_filename.clone();
                self.pack_result = Some(res);
                self.notify(NoticeKind::Ok, format!("已生成升级包：{}", name));
                self.refresh_preview();
            }
            Err(e) => {
                self.notify(NoticeKind::Err, e);
            }
        }
    }
}
