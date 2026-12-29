use std::path::Path;

use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};

use embed_ldr_packager_lib::core::merge;
use embed_ldr_packager_lib::types::MergeRequest;

use super::theme;
use super::{NoticeKind, PackagerApp};

const SEG_COLORS: &[Color32] = &[
    Color32::from_rgb(13, 148, 136),
    Color32::from_rgb(59, 130, 246),
    Color32::from_rgb(99, 102, 241),
    Color32::from_rgb(245, 158, 11),
    Color32::from_rgb(16, 185, 129),
];

impl PackagerApp {
    pub(super) fn ui_merge_body(&mut self, ui: &mut egui::Ui) {
        let mut dirty = false;

        ui.horizontal_wrapped(|ui| {
                if ui.button("+ 添加 .bin / .hex").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("镜像文件", &["bin", "hex"])
                        .pick_file()
                    {
                        let p = path.to_string_lossy().into_owned();
                        let is_hex = p.to_ascii_lowercase().ends_with(".hex");
                        self.add_merge_segment(
                            p,
                            if is_hex {
                                String::new()
                            } else {
                                "0x08000000".to_string()
                            },
                        );
                    }
                }
                if ui.button("+ 添加 32 位写入字").clicked() {
                    self.add_merge_word("0x0807FFF0".to_string(), "0x55AA1234".to_string());
                }
                if ui.button("导入配置").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("JSON 配置", &["json"])
                        .pick_file()
                    {
                        self.import_merge_json_path(&path.to_string_lossy());
                    }
                }
                if ui.button("导出配置").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("ecat-merge.json")
                        .add_filter("JSON 配置", &["json"])
                        .save_file()
                    {
                        match merge::export_merge_json(&path.to_string_lossy(), &self.merge_cfg, true) {
                            Ok(saved) => self.notify(NoticeKind::Ok, format!("已导出：{}", saved)),
                            Err(e) => self.notify(NoticeKind::Err, e),
                        }
                    }
                }
            });

            ui.add_space(10.0);

            if self.merge_cfg.segments.is_empty() && self.merge_cfg.words.is_empty() {
                theme::subtle_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("尚未添加镜像段。可将 .bin / .hex 拖入窗口，或点击上方按钮添加。")
                            .size(13.0)
                            .color(theme::INK_MUTED),
                    );
                });
            } else {
                // Segments list with two-way delete
                let mut remove_seg: Option<usize> = None;
                for (idx, seg) in self.merge_cfg.segments.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        let name = Path::new(&seg.path)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&seg.path);
                        let color = SEG_COLORS[idx % SEG_COLORS.len()];
                        let name_w = (ui.available_width() - 210.0).max(80.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(name_w, 26.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                let (dot, _) = ui
                                    .allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                                ui.painter().circle_filled(dot.center(), 4.5, color);
                                ui.add(
                                    egui::Label::new(RichText::new(name).monospace().size(13.0))
                                        .truncate(),
                                )
                                .on_hover_text(&seg.path);
                            },
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("×").on_hover_text("删除此段").clicked() {
                                remove_seg = Some(idx);
                            }
                            let mut addr_str = seg.addr.clone().unwrap_or_default();
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut addr_str)
                                        .desired_width(120.0)
                                        .hint_text("HEX 自动/偏移"),
                                )
                                .changed()
                            {
                                seg.addr = if addr_str.trim().is_empty() {
                                    None
                                } else {
                                    Some(addr_str)
                                };
                                dirty = true;
                            }
                            ui.label(RichText::new("偏移").size(12.0).color(theme::INK_MUTED));
                        });
                    });
                }
                if let Some(i) = remove_seg {
                    self.merge_cfg.segments.remove(i);
                    dirty = true;
                }

                // 32-bit words list with two-way delete
                let mut remove_word: Option<usize> = None;
                for (idx, w) in self.merge_cfg.words.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        theme::badge(
                            ui,
                            "WORD",
                            theme::BG_SUBTLE,
                            theme::BORDER,
                            theme::INK_MUTED,
                        );
                        if ui
                            .add(egui::TextEdit::singleline(&mut w.addr).desired_width(120.0).hint_text("地址"))
                            .changed()
                        {
                            dirty = true;
                        }
                        ui.label("=");
                        if ui
                            .add(egui::TextEdit::singleline(&mut w.value).desired_width(120.0).hint_text("数值"))
                            .changed()
                        {
                            dirty = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("×").on_hover_text("删除此字").clicked() {
                                remove_word = Some(idx);
                            }
                        });
                    });
                }
                if let Some(i) = remove_word {
                    self.merge_cfg.words.remove(i);
                    dirty = true;
                }
            }

            // Flash Distribution Bar
            if let Some(analysis) = &self.merge_analysis {
                ui.add_space(12.0);
                let lo = analysis
                    .flash_base
                    .or(analysis.min_addr)
                    .unwrap_or(0);
                let hi = analysis
                    .flash_base
                    .zip(analysis.flash_size)
                    .map(|(b, s)| b.saturating_add(s))
                    .or(analysis.max_end)
                    .unwrap_or(lo.saturating_add(1))
                    .max(lo.saturating_add(1));
                let span = (hi - lo) as f32;

                ui.label(
                    RichText::new(format!("Flash 地址分布（0x{:08X} .. 0x{:08X}）", lo, hi))
                        .size(12.0)
                        .color(theme::INK_MUTED),
                );
                let desired = Vec2::new(ui.available_width(), 28.0);
                let (bar_rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
                ui.painter().rect(
                    bar_rect,
                    CornerRadius::same(6),
                    theme::BG_SUBTLE,
                    Stroke::new(1.0, theme::BORDER),
                    egui::StrokeKind::Inside,
                );

                let flash_bounds = analysis
                    .flash_base
                    .zip(analysis.flash_size)
                    .and_then(|(b, s)| b.checked_add(s).map(|e| (b, e)));

                for (idx, reg) in analysis.regions.iter().enumerate() {
                    let is_overlapping = analysis.regions.iter().enumerate().any(|(j, other)| {
                        j != idx
                            && other.start_addr < reg.end_addr
                            && reg.start_addr < other.end_addr
                    });
                    let is_oob = flash_bounds
                        .map(|(fb, fe)| reg.start_addr < fb || reg.end_addr > fe)
                        .unwrap_or(false);

                    let (px0, px1) = if reg.end_addr <= lo {
                        (bar_rect.left(), (bar_rect.left() + 6.0).min(bar_rect.right()))
                    } else if reg.start_addr >= hi {
                        ((bar_rect.right() - 6.0).max(bar_rect.left()), bar_rect.right())
                    } else {
                        let x0 = ((reg.start_addr.saturating_sub(lo)) as f32 / span).clamp(0.0, 1.0);
                        let x1 = ((reg.end_addr.saturating_sub(lo)) as f32 / span).clamp(0.0, 1.0);
                        let left = (bar_rect.left() + x0 * bar_rect.width())
                            .min(bar_rect.right() - 4.0)
                            .max(bar_rect.left());
                        let right = (bar_rect.left() + x1 * bar_rect.width())
                            .max(left + 4.0)
                            .min(bar_rect.right());
                        (left, right)
                    };

                    let r = egui::Rect::from_min_max(
                        egui::pos2(px0, bar_rect.top() + 3.0),
                        egui::pos2(px1, bar_rect.bottom() - 3.0),
                    );
                    let fill = if is_overlapping || is_oob {
                        theme::ERR_TEXT
                    } else {
                        SEG_COLORS[idx % SEG_COLORS.len()]
                    };
                    ui.painter().rect_filled(r, CornerRadius::same(3), fill);
                    let mut flags = Vec::new();
                    if is_overlapping {
                        flags.push("重叠");
                    }
                    if is_oob {
                        flags.push("越界");
                    }
                    let tip = if flags.is_empty() {
                        format!(
                            "{}\n0x{:08X} .. 0x{:08X} ({} B)",
                            reg.label, reg.start_addr, reg.end_addr, reg.size
                        )
                    } else {
                        format!(
                            "{} [{}]\n0x{:08X} .. 0x{:08X} ({} B)",
                            reg.label,
                            flags.join("/"),
                            reg.start_addr,
                            reg.end_addr,
                            reg.size
                        )
                    };
                    let resp = ui.interact(r, ui.scope_id().with(("reg", idx)), egui::Sense::hover());
                    resp.on_hover_text(tip);
                }
            }

            // Collapsible Flash parameters
            ui.add_space(10.0);
            let arrow = if self.merge_show_advanced { "▾" } else { "▸" };
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(format!("{} Flash 容量与字节序", arrow))
                            .size(12.5)
                            .color(theme::INK_MUTED),
                    )
                    .frame(false),
                )
                .clicked()
            {
                self.merge_show_advanced = !self.merge_show_advanced;
            }
            if self.merge_show_advanced {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("起始地址");
                    let mut fb = self.merge_cfg.flash_base.clone().unwrap_or_default();
                    if ui.add(egui::TextEdit::singleline(&mut fb).desired_width(110.0)).changed() {
                        self.merge_cfg.flash_base = if fb.trim().is_empty() { None } else { Some(fb) };
                        dirty = true;
                    }
                    ui.label("容量");
                    let mut fs = self.merge_cfg.flash_size.clone().unwrap_or_default();
                    if ui.add(egui::TextEdit::singleline(&mut fs).desired_width(110.0)).changed() {
                        self.merge_cfg.flash_size = if fs.trim().is_empty() { None } else { Some(fs) };
                        dirty = true;
                    }
                    ui.checkbox(&mut self.merge_cfg.big_endian, "大端序 (BE)");
                });
            }

            ui.add_space(14.0);
            let valid = self.merge_analysis.as_ref().map(|a| a.valid).unwrap_or(false);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(valid, |ui| {
                    if ui.button("导出 Intel HEX…").clicked() {
                        if let Some(out) = rfd::FileDialog::new()
                            .set_file_name("merged.hex")
                            .add_filter("Intel HEX", &["hex"])
                            .save_file()
                        {
                            self.execute_merge_export(Some(out.to_string_lossy().into_owned()), None);
                        }
                    }
                    if ui.button("导出平铺 BIN…").clicked() {
                        if let Some(out) = rfd::FileDialog::new()
                            .set_file_name("merged.bin")
                            .add_filter("二进制镜像", &["bin"])
                            .save_file()
                        {
                            self.execute_merge_export(None, Some(out.to_string_lossy().into_owned()));
                        }
                    }
                });
            });

        if dirty {
            self.refresh_merge_analysis();
        }
    }

    fn execute_merge_export(&mut self, hex_out: Option<String>, bin_out: Option<String>) {
        let mut cfg = self.merge_cfg.clone();
        cfg.hex_out = hex_out;
        cfg.bin_out = bin_out;
        let req = MergeRequest {
            config: cfg,
            overwrite: true,
        };
        match merge::execute_merge(&req) {
            Ok(res) => {
                let target = res.hex_out_path.or(res.bin_out_path).unwrap_or_default();
                self.notify(
                    NoticeKind::Ok,
                    format!(
                        "已导出：{}（{} .. {}）",
                        target, res.min_addr_hex, res.max_end_hex
                    ),
                );
            }
            Err(e) => self.notify(NoticeKind::Err, e),
        }
    }
}
