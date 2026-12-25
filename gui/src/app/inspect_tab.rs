use std::path::Path;

use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};

use embed_ldr_packager_lib::core::efw;

use super::theme;
use super::{NoticeKind, PackagerApp};

impl PackagerApp {
    pub(super) fn ui_inspect_body(&mut self, ui: &mut egui::Ui) {
        egui::Frame::NONE
            .fill(if self.inspect_efw_path.is_some() {
                theme::ACCENT_SOFT
            } else {
                theme::BG_SUBTLE
            })
            .stroke(Stroke::new(
                1.0,
                if self.inspect_efw_path.is_some() {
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
                let cur_efw = self.inspect_efw_path.clone();
                let mut picked_efw = None;
                ui.horizontal_centered(|ui| {
                    if let Some(path) = &cur_efw {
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
                            RichText::new("拖入 .efw 升级包到窗口，或点击右侧选择")
                                .size(13.5)
                                .color(theme::INK_MUTED),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("选择 .efw…").clicked() {
                            picked_efw = rfd::FileDialog::new()
                                .add_filter("EFW 升级包", &["efw"])
                                .pick_file();
                        }
                    });
                });
                if let Some(path) = picked_efw {
                    self.set_inspect_efw(path.to_string_lossy().into_owned());
                }
            });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .checkbox(&mut self.inspect_check_profile, "按当前模板核对元数据")
                .changed()
            {
                self.run_inspect();
            }
            ui.add_space(8.0);
            ui.label(RichText::new("受信公钥").size(13.0).color(theme::INK_MUTED));
            if ui.button("选择…").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("公钥文件", &["bin", "pub", "hex", "txt"])
                    .pick_file()
                {
                    self.inspect_pubkey_path = Some(path.to_string_lossy().into_owned());
                    self.run_inspect();
                }
            }
            if let Some(pk) = &self.inspect_pubkey_path.clone() {
                let name = Path::new(pk)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(pk);
                ui.label(
                    RichText::new(name)
                        .size(12.0)
                        .monospace()
                        .color(theme::INK_MUTED),
                );
                if ui.button("×").on_hover_text("清除公钥").clicked() {
                    self.inspect_pubkey_path = None;
                    self.run_inspect();
                }
            }
        });

        if let Some(res) = self.inspect_result.clone() {
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);
            {

                let profile_ok = res.profile_check.as_ref().map(|c| c.passed).unwrap_or(true);
                let sig_bad = res.signature_status == "invalid" || res.signature_status == "error";
                let all_ok = profile_ok && !sig_bad;

                let (bg, border, fg, headline) = if all_ok {
                    (theme::OK_BG, theme::OK_BORDER, theme::OK_TEXT, "结构与 CRC32 校验通过")
                } else {
                    (theme::ERR_BG, theme::ERR_BORDER, theme::ERR_TEXT, "校验未通过，请拦截")
                };
                theme::banner(ui, headline, bg, border, fg);

                if let Some(pc) = &res.profile_check {
                    if !pc.passed {
                        for m in &pc.mismatches {
                            ui.add_space(4.0);
                            theme::banner(ui, m, theme::ERR_BG, theme::ERR_BORDER, theme::ERR_TEXT);
                        }
                    }
                }

                ui.add_space(10.0);
                egui::Grid::new("inspect_grid")
                    .num_columns(4)
                    .spacing([16.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("文件名").color(theme::INK_MUTED));
                        ui.label(RichText::new(&res.actual_filename).monospace());
                        ui.label(RichText::new("命名核对").color(theme::INK_MUTED));
                        let match_fg = if res.filename_match_status == "match" {
                            theme::OK_TEXT
                        } else {
                            theme::WARN_TEXT
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(&res.filename_match_message).color(match_fg),
                            )
                            .wrap(),
                        );
                        ui.end_row();

                        ui.label(RichText::new("目标").color(theme::INK_MUTED));
                        ui.label(format!("{} ({})", res.target_canonical, res.target_id));
                        ui.label(RichText::new("固件版本").color(theme::INK_MUTED));
                        ui.label(RichText::new(format!("V{}", res.fw_version_formatted)).monospace());
                        ui.end_row();

                        ui.label(RichText::new("Project ID").color(theme::INK_MUTED));
                        ui.label(RichText::new(&res.project_id).monospace());
                        ui.label(RichText::new("Hardware ID").color(theme::INK_MUTED));
                        ui.label(RichText::new(&res.hardware_id).monospace());
                        ui.end_row();

                        ui.label(RichText::new("硬件版本范围").color(theme::INK_MUTED));
                        ui.label(format!("{} .. {}", res.hw_ver_min, res.hw_ver_max));
                        ui.label(RichText::new("防回滚下限").color(theme::INK_MUTED));
                        ui.label(RichText::new(format!("V{}", res.min_allow_version_formatted)).monospace());
                        ui.end_row();

                        ui.label(RichText::new("载荷 / 总大小").color(theme::INK_MUTED));
                        ui.label(format!("{} B / {} B", res.payload_length, res.total_size));
                        ui.label(RichText::new("签名状态").color(theme::INK_MUTED));
                        let (sbg, sbd, sfg) = match res.signature_status.as_str() {
                            "verified" => (theme::OK_BG, theme::OK_BORDER, theme::OK_TEXT),
                            "present_unverified" => (theme::WARN_BG, theme::WARN_BORDER, theme::WARN_TEXT),
                            "unsigned" => (theme::BG_SUBTLE, theme::BORDER, theme::INK_MUTED),
                            _ => (theme::ERR_BG, theme::ERR_BORDER, theme::ERR_TEXT),
                        };
                        theme::badge(ui, &res.signature_message, sbg, sbd, sfg);
                        ui.end_row();

                        ui.label(RichText::new("Header CRC32").color(theme::INK_MUTED));
                        ui.label(RichText::new(&res.header_crc32).monospace());
                        ui.label(RichText::new("Payload CRC32").color(theme::INK_MUTED));
                        ui.label(RichText::new(&res.payload_crc32).monospace());
                        ui.end_row();
                    });

                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("SHA-256：").color(theme::INK_MUTED).size(12.5));
                    let display_sha = if ui.available_width() >= 480.0 || res.file_sha256.len() <= 20
                    {
                        res.file_sha256.clone()
                    } else {
                        format!(
                            "{}…{}",
                            &res.file_sha256[..10],
                            &res.file_sha256[res.file_sha256.len() - 8..]
                        )
                    };
                    theme::copy_pill(
                        ui,
                        "inspect-sha256",
                        &display_sha,
                        &res.file_sha256,
                        &mut self.bounce_times,
                        true,
                        11.5,
                    );
                });

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("解包导出 .bin…").clicked() {
                        let default_name =
                            format!("{}.bin", res.actual_filename.trim_end_matches(".efw"));
                        if let Some(out) = rfd::FileDialog::new()
                            .set_file_name(&default_name)
                            .add_filter("固件二进制", &["bin"])
                            .save_file()
                        {
                            match efw::unpack_efw(
                                &res.efw_path,
                                &out.to_string_lossy(),
                                true,
                                self.inspect_pubkey_path.as_deref(),
                            ) {
                                Ok(u) => {
                                    let len = u.payload_length;
                                    self.unpack_result = Some(u);
                                    self.notify(NoticeKind::Ok, format!("已解包导出 {} B", len));
                                }
                                Err(e) => self.notify(NoticeKind::Err, e),
                            }
                        }
                    }
                    if let Some(u) = &self.unpack_result {
                        if ui.button("打开解包目录").clicked() {
                            if let Err(e) = theme::reveal_in_folder(&u.out_bin_path) {
                                self.notify(NoticeKind::Err, e);
                            }
                        }
                    }
                });
            }
        }
    }
}
