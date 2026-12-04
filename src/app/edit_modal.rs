use eframe::egui;

use crate::i18n::tr;
use crate::icons::{draw_lucide_icon, LucideIcon};
use crate::model::ValueTypeTag;
use crate::theme::UiColors;
use crate::widgets::{modal_button, segmented, type_chip};

use super::JsonViewerApp;

impl JsonViewerApp {
    pub(super) fn render_edit_modal(&mut self, ctx: &egui::Context) {
        if self.edit_modal.is_none() {
            return;
        }

        let mut close_modal = false;
        let mut save_modal = false;
        let screen = ctx.screen_rect();
        let dark = ctx.theme() == egui::Theme::Dark;

        egui::Area::new(egui::Id::new("edit_modal_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .interactable(true)
            .show(ctx, |ui| {
                let resp = ui.allocate_rect(screen, egui::Sense::click());
                ui.painter().rect_filled(
                    screen,
                    0.0,
                    egui::Color32::from_black_alpha(if dark { 90 } else { 30 }),
                );
                if resp.clicked() {
                    close_modal = true;
                }
            });

        let p = UiColors::from_ctx(ctx);
        let roomy = self.edit_modal.as_ref().is_some_and(|m| {
            m.target_type == ValueTypeTag::RawJson
                || m.input_text.contains('\n')
                || m.input_text.chars().count() > 60
        });
        let width = if roomy { 600.0 } else { 480.0 };
        let max_h = (screen.height() - 240.0).clamp(120.0, 420.0);

        egui::Window::new("edit_value_modal")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .movable(true)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, -16.0))
            .default_width(width)
            .frame(egui::Frame::window(&ctx.style()).inner_margin(egui::Margin::same(20)))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                let Some(modal) = &mut self.edit_modal else {
                    return;
                };

                // Header: icon tile, title, path, close button.
                ui.horizontal(|ui| {
                    let (tile, _) =
                        ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(tile, egui::CornerRadius::same(9), p.blue_bg);
                    draw_lucide_icon(
                        ui.painter(),
                        tile.shrink(9.0),
                        LucideIcon::PencilLine,
                        p.blue,
                    );
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.set_width(width - 78.0);
                        ui.label(
                            egui::RichText::new(tr(ui.ctx(), "Edit Value"))
                                .size(15.0)
                                .strong()
                                .color(p.strong),
                        );
                        ui.add_space(3.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&modal.path)
                                    .monospace()
                                    .size(11.5)
                                    .color(p.muted),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&modal.path);
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::click());
                        if resp.hovered() {
                            ui.painter()
                                .rect_filled(rect, egui::CornerRadius::same(7), p.hover);
                        }
                        draw_lucide_icon(
                            ui.painter(),
                            rect.shrink(6.0),
                            LucideIcon::X,
                            if resp.hovered() { p.strong } else { p.muted },
                        );
                        if resp.clicked() {
                            close_modal = true;
                        }
                    });
                });

                ui.add_space(18.0);
                // Key badge + type selector.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if !modal.key_label.is_empty() {
                        egui::Frame::default()
                            .fill(p.subtle)
                            .stroke(egui::Stroke::new(1.0, p.border))
                            .corner_radius(egui::CornerRadius::same(9))
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_max_width(width * 0.4);
                                draw_lucide_icon(
                                    ui.painter(),
                                    egui::Rect::from_center_size(
                                        ui.cursor().min + egui::vec2(6.0, 9.0),
                                        egui::vec2(12.0, 12.0),
                                    ),
                                    LucideIcon::Key,
                                    p.faint,
                                );
                                ui.add_space(18.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&modal.key_label)
                                            .monospace()
                                            .size(12.5)
                                            .color(p.text),
                                    )
                                    .truncate(),
                                );
                            });
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        const CHOICES: &[(ValueTypeTag, &str)] = &[
                            (ValueTypeTag::String, "String"),
                            (ValueTypeTag::Number, "Number"),
                            (ValueTypeTag::Bool, "Bool"),
                            (ValueTypeTag::Null, "Null"),
                            (ValueTypeTag::RawJson, "JSON"),
                        ];
                        let labels: [&str; 5] = ["String", "Number", "Bool", "Null", "JSON"];
                        let selected = CHOICES
                            .iter()
                            .position(|(t, _)| *t == modal.target_type)
                            .unwrap_or(0);
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            if let Some(i) = segmented(ui, &labels, selected) {
                                let tag = CHOICES[i].0;
                                if tag != modal.target_type {
                                    modal.target_type = tag;
                                    modal.error = None;
                                    if tag == ValueTypeTag::Bool
                                        && modal.input_text != "true"
                                        && modal.input_text != "false"
                                    {
                                        modal.input_text = "true".to_string();
                                    }
                                }
                            }
                        });
                    });
                });

                ui.add_space(14.0);
                let input_id = egui::Id::new("edit_modal_input");
                let focused = ui.memory(|m| m.has_focus(input_id));
                let stroke = if modal.error.is_some() {
                    egui::Stroke::new(1.5, p.danger)
                } else if focused {
                    egui::Stroke::new(1.5, p.blue)
                } else {
                    egui::Stroke::new(1.0, p.border)
                };
                egui::Frame::default()
                    .fill(if focused { p.surface } else { p.subtle })
                    .stroke(stroke)
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        match modal.target_type {
                            ValueTypeTag::Bool => {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    for val in ["true", "false"] {
                                        if type_chip(ui, val, modal.input_text == val).clicked() {
                                            modal.input_text = val.to_string();
                                            modal.error = None;
                                        }
                                    }
                                });
                            }
                            ValueTypeTag::Null => {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(tr(
                                            ui.ctx(),
                                            "This value will be set to null",
                                        ))
                                        .size(13.0)
                                        .color(p.muted),
                                    )
                                    .selectable(false),
                                );
                            }
                            ValueTypeTag::Number => {
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut modal.input_text)
                                        .id(input_id)
                                        .font(egui::FontId::monospace(13.0))
                                        .desired_width(f32::INFINITY)
                                        .frame(false),
                                );
                                if !resp.has_focus() {
                                    resp.request_focus();
                                }
                                if resp.changed() {
                                    modal.error = None;
                                }
                                if resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                {
                                    save_modal = true;
                                }
                            }
                            ValueTypeTag::String | ValueTypeTag::RawJson => {
                                let lines = modal.input_text.lines().count().max(1);
                                let rows = if modal.target_type == ValueTypeTag::RawJson {
                                    lines.clamp(6, 18)
                                } else {
                                    lines.clamp(3, 14)
                                };
                                egui::ScrollArea::vertical()
                                    .id_salt("edit_modal_scroll")
                                    .max_height(max_h)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        let resp = ui.add(
                                            egui::TextEdit::multiline(&mut modal.input_text)
                                                .id(input_id)
                                                .font(egui::FontId::monospace(13.0))
                                                .desired_width(f32::INFINITY)
                                                .desired_rows(rows)
                                                .lock_focus(true)
                                                .frame(false),
                                        );
                                        if !resp.has_focus() && !resp.lost_focus() {
                                            resp.request_focus();
                                        }
                                        if resp.changed() {
                                            modal.error = None;
                                        }
                                    });
                            }
                        }
                    });

                if let Some(err) = &modal.error {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(err).size(12.0).color(p.danger));
                }

                ui.add_space(16.0);
                // Footer: size/shortcuts on the left, actions on the right.
                ui.horizontal(|ui| {
                    let multiline = matches!(
                        modal.target_type,
                        ValueTypeTag::String | ValueTypeTag::RawJson
                    );
                    let info = if multiline {
                        format!(
                            "{} {} · {} {}   ",
                            modal.input_text.chars().count(),
                            tr(ui.ctx(), "chars"),
                            modal.input_text.lines().count().max(1),
                            tr(ui.ctx(), "lines")
                        )
                    } else {
                        String::new()
                    };
                    let keys = if multiline {
                        "⌘↩ save · esc cancel"
                    } else {
                        "↩ save · esc cancel"
                    };
                    ui.label(
                        egui::RichText::new(format!("{info}{}", tr(ui.ctx(), keys)))
                            .size(11.0)
                            .color(p.faint),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if modal_button(ui, "Save", true).clicked() {
                            save_modal = true;
                        }
                        if modal_button(ui, "Cancel", false).clicked() {
                            close_modal = true;
                        }
                    });
                });
            });

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close_modal = true;
        }
        if ctx.input(|i| {
            i.key_pressed(egui::Key::Enter)
                && (i.modifiers.command || i.modifiers.mac_cmd || i.modifiers.ctrl)
        }) {
            save_modal = true;
        }

        if save_modal {
            self.commit_edit_modal();
        } else if close_modal {
            self.edit_modal = None;
        }
    }
}
