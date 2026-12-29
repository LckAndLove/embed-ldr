use std::path::Path;

use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};

use embed_ldr_packager_lib::core::esi2sii;
use embed_ldr_packager_lib::types::EsiConvertRequest;

use super::theme;
use super::{NoticeKind, PackagerApp};

impl PackagerApp {
    pub(super) fn ui_esi_body(&mut self, ui: &mut egui::Ui) {
        egui::Frame::NONE
            .fill(if self.esi_path.is_some() {
                theme::ACCENT_SOFT
            } else {
                theme::BG_SUBTLE
            })
            .stroke(Stroke::new(
                1.0,
                if self.esi_path.is_some() {
                    theme::ACCENT_BORDER
                } else {
                    theme::BORDER_STRONG
                },
            ))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(38.0);
                let cur_esi = self.esi_path.clone();
                let mut picked_esi = None;
                ui.horizontal_centered(|ui| {
                    if let Some(path) = &cur_esi {
                        let name = Path::new(path)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(path);
                        ui.add(
                            egui::Label::new(
                                RichText::new(name).size(14.0).strong().color(theme::INK),
                            )
                            .truncate(),
                        );
                    } else {
                        ui.label(
                            RichText::new("拖入 EtherCAT ESI .xml 文件，或点击右侧选择")
                                .size(13.5)
                                .color(theme::INK_MUTED),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("选择 ESI .xml…").clicked() {
                            picked_esi = rfd::FileDialog::new()
                                .add_filter("ESI XML", &["xml"])
                                .pick_file();
                        }
                    });
                });
                if let Some(path) = picked_esi {
                    self.set_esi_path(path.to_string_lossy().into_owned());
                }
            });

        if !self.esi_devices.is_empty() {
            ui.add_space(10.0);
            let combo_w = (ui.available_width() - 130.0).clamp(180.0, 460.0);
            egui::Grid::new("esi_grid")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label("设备");
                    let current = self
                        .esi_devices
                        .get(self.esi_selected_index)
                        .map(|d| format!("{} ({})", d.name, d.type_name))
                        .unwrap_or_else(|| "选择设备".to_string());
                    egui::ComboBox::from_id_salt("esi_dev_select")
                        .selected_text(current)
                        .width(combo_w)
                        .show_ui(ui, |ui| {
                            for (i, d) in self.esi_devices.iter().enumerate() {
                                let txt =
                                    format!("{} ({} / {})", d.name, d.type_name, d.product_code);
                                ui.selectable_value(&mut self.esi_selected_index, i, txt);
                            }
                        });
                    ui.end_row();

                    ui.label("EEPROM 容量(B)");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.esi_eeprom_size)
                            .desired_width(160.0)
                            .hint_text("留空按 ESI 自动"),
                    );
                    ui.end_row();

                    ui.label("序列号");
                    ui.add(egui::TextEdit::singleline(&mut self.esi_serial).desired_width(160.0));
                    ui.end_row();

                    ui.label("C 数组符号名");
                    ui.add(egui::TextEdit::singleline(&mut self.esi_symbol).desired_width(240.0));
                    ui.end_row();

                    ui.label("对拍参考 BIN");
                    ui.horizontal(|ui| {
                        let label = self
                            .esi_compare_bin
                            .as_deref()
                            .and_then(|p| Path::new(p).file_name().and_then(|s| s.to_str()))
                            .unwrap_or("可选");
                        ui.label(RichText::new(label).size(12.5).color(theme::INK_MUTED));
                        if ui.button("选择…").clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .add_filter("SII BIN", &["bin"])
                                .pick_file()
                            {
                                self.esi_compare_bin = Some(p.to_string_lossy().into_owned());
                            }
                        }
                        if self.esi_compare_bin.is_some() && ui.button("×").clicked() {
                            self.esi_compare_bin = None;
                        }
                    });
                    ui.end_row();
                });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.esi_ignore_serial, "对拍忽略序列号");
                ui.checkbox(&mut self.esi_semantic_compare, "语义对拍");
            });

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("导出 sii.bin…").clicked() {
                    if let Some(out) = rfd::FileDialog::new()
                        .set_file_name("sii.bin")
                        .add_filter("SII BIN", &["bin"])
                        .save_file()
                    {
                        self.run_esi_convert(Some(out.to_string_lossy().into_owned()), None);
                    }
                }
                if ui.button("导出 C 头文件…").clicked() {
                    if let Some(out) = rfd::FileDialog::new()
                        .set_file_name("ecat_sii_image.h")
                        .add_filter("C Header", &["h"])
                        .save_file()
                    {
                        self.run_esi_convert(None, Some(out.to_string_lossy().into_owned()));
                    }
                }
                if self.esi_compare_bin.is_some() && ui.button("仅执行对拍").clicked() {
                    self.run_esi_convert(None, None);
                }
            });
        }

        if let Some(res) = self.esi_result.clone() {
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            let head_color = if res.compare_passed == Some(false) {
                theme::ERR_TEXT
            } else {
                theme::OK_TEXT
            };
            ui.label(
                RichText::new(format!("{} · {} B", res.device_name, res.sii_size))
                    .size(13.5)
                    .strong()
                    .color(head_color),
            );
            if let Some(summary) = &res.compare_summary {
                let (bg, bd, fg) = if res.compare_passed == Some(true) {
                    (theme::OK_BG, theme::OK_BORDER, theme::OK_TEXT)
                } else {
                    (theme::ERR_BG, theme::ERR_BORDER, theme::ERR_TEXT)
                };
                ui.add_space(6.0);
                theme::banner(ui, summary, bg, bd, fg);
            }
            if !res.compare_diffs.is_empty() && res.compare_passed != Some(true) {
                ui.add_space(6.0);
                theme::subtle_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt("esi_compare_diffs")
                        .max_height(110.0)
                        .show(ui, |ui| {
                            for line in &res.compare_diffs {
                                ui.label(
                                    RichText::new(line)
                                        .monospace()
                                        .size(11.5)
                                        .color(theme::ERR_TEXT),
                                );
                            }
                            if res.compare_diffs.len() >= 64 {
                                ui.label(
                                    RichText::new("…（仅展示前 64 处字节偏移差异）")
                                        .size(11.5)
                                        .color(theme::INK_MUTED),
                                );
                            }
                        });
                });
            }
            if let Some(bin_path) = res.bin_out_path.clone() {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("带入上方生成 SII 包").clicked() {
                        self.cfg.target = "SII".to_string();
                        self.sii_confirmed = false;
                        self.set_bin_path(bin_path.clone());
                    }
                    if ui.button("打开目录").clicked() {
                        if let Err(e) = theme::reveal_in_folder(&bin_path) {
                            self.notify(NoticeKind::Err, e);
                        }
                    }
                });
            }
        }
    }

    fn run_esi_convert(&mut self, bin_out: Option<String>, header_out: Option<String>) {
        let Some(esi_path) = self.esi_path.clone() else {
            return;
        };
        let selector = self
            .esi_devices
            .get(self.esi_selected_index)
            .map(|d| d.name.clone());
        let eeprom_size = if self.esi_eeprom_size.trim().is_empty() {
            None
        } else {
            match embed_ldr_packager_lib::core::efw::parse_u32_flexible(
                &self.esi_eeprom_size,
                "EEPROM 容量",
            ) {
                Ok(v) => Some(v),
                Err(e) => {
                    self.notify(NoticeKind::Err, e);
                    return;
                }
            }
        };
        let serial = if self.esi_serial.trim().is_empty() {
            0
        } else {
            match embed_ldr_packager_lib::core::efw::parse_u32_flexible(
                &self.esi_serial,
                "序列号",
            ) {
                Ok(v) => v,
                Err(e) => {
                    self.notify(NoticeKind::Err, e);
                    return;
                }
            }
        };
        let req = EsiConvertRequest {
            esi_path,
            device_selector: selector,
            eeprom_size,
            serial,
            symbol: self.esi_symbol.trim().to_string(),
            bin_out_path: bin_out,
            c_header_out_path: header_out,
            compare_bin_path: self.esi_compare_bin.clone(),
            ignore_serial: self.esi_ignore_serial,
            semantic_compare: self.esi_semantic_compare,
        };
        match esi2sii::convert_esi_to_sii(&req) {
            Ok(res) => {
                let msg = format!("已处理 {}（{} B）", res.device_name, res.sii_size);
                self.esi_result = Some(res);
                self.notify(NoticeKind::Ok, msg);
            }
            Err(e) => {
                self.notify(NoticeKind::Err, e);
            }
        }
    }
}
