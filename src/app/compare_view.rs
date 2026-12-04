use eframe::egui;

use crate::cache::json_editor_id;
use crate::compare::{Comparison, DiffMode, JsonDiffEntry, JsonDiffKind};
use crate::i18n::tr;
use crate::icons::{draw_lucide_icon, LucideIcon};
use crate::theme::{ThemeColors, UiColors};
use crate::widgets::{draw_button_bg, mini_icon_button, toolbar_separator};

use super::editor::editor_row_height;
use super::{draw_card, split_cards, window_drag_area, JsonViewerApp};

impl JsonViewerApp {
    pub(super) fn select_comparison_editor(&mut self, ctx: &egui::Context) {
        let tab = &mut self.tabs[self.active];
        let Some(comparison) = &mut tab.comparison else {
            return;
        };
        let mut right_active = comparison.right_active;
        if ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                let right_rect = comparison.right.editor_card_rect;
                let left_rect = tab.editor_card_rect;
                // Include the toolbars, so subsequent shortcuts use the last operated side.
                if right_rect.expand2(egui::vec2(0.0, 34.0)).contains(pos) {
                    right_active = true;
                } else if left_rect.expand2(egui::vec2(0.0, 34.0)).contains(pos) {
                    right_active = false;
                }
            }
        } else if ctx.memory(|mem| mem.has_focus(json_editor_id(comparison.right.id))) {
            right_active = true;
        } else if ctx.memory(|mem| mem.has_focus(json_editor_id(tab.id))) {
            right_active = false;
        }
        if comparison.right_active != right_active {
            let previous = if right_active {
                tab.editor_editing = false;
                tab.id
            } else {
                comparison.right.editor_editing = false;
                comparison.right.id
            };
            ctx.memory_mut(|mem| mem.surrender_focus(json_editor_id(previous)));
            comparison.right_active = right_active;
        }
    }

    pub(super) fn render_comparison(
        &mut self,
        ui: &mut egui::Ui,
        cards_rect: egui::Rect,
        bar_rect: egui::Rect,
        bar_left: f32,
        colors: ThemeColors,
    ) -> bool {
        let total_w = cards_rect.width();
        if !self.split_customized {
            self.left_panel_width = total_w * 0.5;
        }
        self.left_panel_width = self
            .left_panel_width
            .clamp(240.0, (total_w - 240.0).max(240.0));
        let (left_card, right_card) = split_cards(cards_rect, self.left_panel_width);
        let pane_rect = cards_rect;
        let p = colors.ui;

        // Temporarily detach the right document to reuse the same editor for both sides.
        let tab = &mut self.tabs[self.active];
        let mut comparison = tab.comparison.take().unwrap();
        comparison.refresh(&tab.input, tab.parsed.as_ref(), tab.revision);

        let mut open_comparison = false;
        let mut jump_hunk = None;

        let mut right_empty_left = right_card.left();
        // Top toolbar strip: left editor toolbar + right editor toolbar.
        for (i, (document, x, right)) in [
            (&mut *tab, left_card.left().max(bar_left), left_card.right()),
            (&mut comparison.right, right_card.left(), right_card.right()),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = egui::Rect::from_min_max(
                egui::pos2(x, bar_rect.top()),
                egui::pos2(right.max(x + 1.0), bar_rect.bottom()),
            );
            let mut toolbar = ui.new_child(
                egui::UiBuilder::default()
                    .id_salt(("editor_toolbar", document.id))
                    .max_rect(rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            toolbar.spacing_mut().item_spacing = egui::vec2(3.0, 0.0);
            if document.render_editor_toolbar(&mut toolbar) {
                open_comparison = true;
            }
            document.poll_request_loading(ui.ctx());
            document.poll_pending_parse(ui.ctx());

            let empty_left = toolbar.min_rect().right() + 4.0;
            if i == 0 {
                if right > empty_left + 8.0 {
                    let drag_rect = egui::Rect::from_min_max(
                        egui::pos2(empty_left, bar_rect.top()),
                        egui::pos2(right, bar_rect.bottom()),
                    );
                    window_drag_area(ui, drag_rect, "comp_drag_left");
                }
            } else {
                right_empty_left = empty_left;
            }
        }

        // Right-side flat toolbar controls matching IJson's borderless icon bar.
        let right_edge = right_card.right() - 2.0;
        let mut right_ctrl = ui.new_child(
            egui::UiBuilder::default()
                .id_salt(("compare_controls", comparison.right.id))
                .max_rect(egui::Rect::from_min_max(
                    egui::pos2(right_empty_left, bar_rect.top()),
                    egui::pos2(right_edge.max(right_empty_left + 1.0), bar_rect.bottom()),
                ))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        right_ctrl.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);

        // 1. Native 26x24 borderless icon toggle for Structured JSON Diff (matches btn_sort / btn_mode).
        if btn_structured_diff(&mut right_ctrl, comparison.mode == DiffMode::Structured).clicked() {
            comparison.mode = match comparison.mode {
                DiffMode::Text => DiffMode::Structured,
                DiffMode::Structured => DiffMode::Text,
            };
        }

        // 2. Inline borderless hunk prev/next navigation (only when Myers diff has hunks).
        if comparison.mode == DiffMode::Text && !comparison.hunks.is_empty() {
            toolbar_separator(&mut right_ctrl);
            if mini_icon_button(&mut right_ctrl, LucideIcon::ChevronDown, "Next diff").clicked() {
                jump_hunk = comparison.step_hunk(true);
            }
            if mini_icon_button(&mut right_ctrl, LucideIcon::ChevronUp, "Previous diff").clicked() {
                jump_hunk = comparison.step_hunk(false);
            }
            right_ctrl.add_space(2.0);
            let count_text = format!("{}/{}", comparison.current_hunk + 1, comparison.hunks.len());
            right_ctrl.label(egui::RichText::new(count_text).size(11.5).color(p.muted));
        }

        // 3. Quiet borderless inline diff status.
        if !comparison.right.input.trim().is_empty() {
            toolbar_separator(&mut right_ctrl);
            draw_diff_summary_inline(&mut right_ctrl, &comparison, p);
        }

        let drag_right = right_ctrl.min_rect().left() - 4.0;
        if drag_right > right_empty_left + 8.0 {
            let drag_rect = egui::Rect::from_min_max(
                egui::pos2(right_empty_left, bar_rect.top()),
                egui::pos2(drag_right, bar_rect.bottom()),
            );
            window_drag_area(ui, drag_rect, "comp_drag_right");
        }

        if let Some(hunk) = jump_hunk {
            let line_h = editor_row_height(ui, &egui::FontId::monospace(13.0), 19.5);
            let target_l = (hunk.left_line as f32 * line_h - cards_rect.height() * 0.25).max(0.0);
            let target_r = (hunk.right_line as f32 * line_h - cards_rect.height() * 0.25).max(0.0);
            tab.editor_sync_scroll = tab.editor_scroll_y - target_l;
            comparison.right.editor_sync_scroll = comparison.right.editor_scroll_y - target_r;
            ui.ctx().request_repaint();
        }

        match comparison.mode {
            DiffMode::Text => {
                let left_body = draw_card(ui, left_card, !comparison.right_active);
                let right_body = draw_card(ui, right_card, comparison.right_active);

                // Cmd+scroll moves both editors together with smooth easing.
                apply_synced_scroll(ui, pane_rect, tab, &mut comparison);

                for (document, rect, lines, color) in [
                    (
                        &mut *tab,
                        left_body,
                        comparison.removed.as_slice(),
                        p.danger_bg,
                    ),
                    (
                        &mut comparison.right,
                        right_body,
                        comparison.added.as_slice(),
                        p.added,
                    ),
                ] {
                    let mut editor_ui = ui.new_child(
                        egui::UiBuilder::default()
                            .id_salt(("compare_editor", document.id))
                            .max_rect(rect)
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                    );
                    document.render_editor_card(&mut editor_ui, rect, colors, Some((lines, color)));
                    document.draw_copy_notice(&editor_ui, rect, p);
                }

                if comparison.right.dirty || tab.dirty {
                    ui.ctx().request_repaint();
                }
                tab.comparison = Some(comparison);

                let sync_hint = ui.input(|i| {
                    i.modifiers.command
                        && i.pointer
                            .hover_pos()
                            .is_some_and(|pos| pane_rect.contains(pos))
                });
                if sync_hint {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                self.render_split_handle(ui, cards_rect);
            }
            DiffMode::Structured => {
                let body = draw_card(ui, cards_rect, true);
                let mut diff_ui = ui.new_child(
                    egui::UiBuilder::default()
                        .id_salt(("structured_diff", tab.id))
                        .max_rect(body)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                );
                let copied_path = render_structured_diff_panel(
                    &mut diff_ui,
                    tab.parsed.is_some(),
                    comparison.right.parsed.is_some(),
                    &mut comparison,
                    colors,
                );
                if let Some(path) = copied_path {
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        let _ = cb.set_text(path);
                    }
                    tab.copy_notice = Some((
                        tr(ui.ctx(), "Copied path").to_string(),
                        std::time::Instant::now(),
                    ));
                    tab.copy_notice_in_node = false;
                }
                tab.draw_copy_notice(&diff_ui, body, p);
                tab.comparison = Some(comparison);
            }
        }

        open_comparison
    }
}

/// Minimal 26x24 borderless toolbar toggle (subtle neutral fill + accent icon when active).
fn btn_structured_diff(ui: &mut egui::Ui, active: bool) -> egui::Response {
    let p = UiColors::current(ui);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(26.0, 24.0), egui::Sense::click());
    if active {
        let bg = if resp.hovered() { p.pressed } else { p.hover };
        ui.painter().rect_filled(rect, egui::CornerRadius::same(5), bg);
    } else {
        draw_button_bg(ui, rect, &resp);
    }
    let color = if active {
        p.blue
    } else if resp.hovered() {
        p.strong
    } else {
        p.text
    };
    let icon_rect = egui::Rect::from_center_size(rect.center(), egui::vec2(14.5, 14.5));
    draw_lucide_icon(ui.painter(), icon_rect, LucideIcon::Braces, color);
    let tip = if active {
        tr(ui.ctx(), "JSON Diff")
    } else {
        tr(ui.ctx(), "Text Diff")
    };
    resp.on_hover_text(tip)
}

/// Quiet, borderless inline diff status aligned directly in the toolbar.
/// Only displays non-zero diff counts to avoid visual noise like `+0 -0`.
fn draw_diff_summary_inline(ui: &mut egui::Ui, cmp: &Comparison, p: UiColors) {
    let dark = ui.visuals().dark_mode;
    let green = if dark {
        egui::Color32::from_rgb(74, 222, 128)
    } else {
        egui::Color32::from_rgb(22, 163, 74)
    };
    let is_clean = match cmp.mode {
        DiffMode::Text => cmp.removed.is_empty() && cmp.added.is_empty(),
        DiffMode::Structured => cmp.json_diffs.is_empty(),
    };

    if is_clean {
        let label = match cmp.mode {
            DiffMode::Text => tr(ui.ctx(), "Identical"),
            DiffMode::Structured => tr(ui.ctx(), "No semantic differences"),
        };
        ui.label(egui::RichText::new(label).size(11.5).color(p.muted));
        let (ic_rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
        draw_lucide_icon(ui.painter(), ic_rect, LucideIcon::Check, green);
        return;
    }

    // Parent layout is right-to-left, so emit non-zero counts in reverse visual order.
    let mut items: Vec<(String, egui::Color32)> = Vec::with_capacity(3);
    match cmp.mode {
        DiffMode::Text => {
            if !cmp.removed.is_empty() {
                items.push((format!("-{}", cmp.removed.len()), p.danger));
            }
            if !cmp.added.is_empty() {
                items.push((format!("+{}", cmp.added.len()), green));
            }
        }
        DiffMode::Structured => {
            if cmp.json_modified > 0 {
                items.push((format!("~{}", cmp.json_modified), p.amber));
            }
            if cmp.json_removed > 0 {
                items.push((format!("-{}", cmp.json_removed), p.danger));
            }
            if cmp.json_added > 0 {
                items.push((format!("+{}", cmp.json_added), green));
            }
        }
    }
    for (idx, (text, color)) in items.into_iter().enumerate() {
        if idx > 0 {
            ui.add_space(4.0);
        }
        ui.label(egui::RichText::new(text).size(11.5).color(color));
    }
}

fn apply_synced_scroll(
    ui: &egui::Ui,
    pane_rect: egui::Rect,
    tab: &mut crate::tab::JsonTab,
    comparison: &mut Comparison,
) {
    let line_scroll_speed = ui.ctx().options(|o| o.line_scroll_speed);
    let (immediate, wheel, dt) = ui.input(|i| {
        let hovered = i
            .pointer
            .hover_pos()
            .is_some_and(|pos| pane_rect.contains(pos));
        let (mut immediate, mut wheel) = (0.0, 0.0);
        for event in &i.events {
            let egui::Event::MouseWheel {
                unit,
                delta,
                modifiers,
            } = event
            else {
                continue;
            };
            if !hovered || !modifiers.command || modifiers.shift {
                continue;
            }
            match unit {
                egui::MouseWheelUnit::Point if delta.y.abs() < 8.0 => immediate += delta.y,
                egui::MouseWheelUnit::Point => wheel += delta.y,
                egui::MouseWheelUnit::Line => wheel += delta.y * line_scroll_speed,
                egui::MouseWheelUnit::Page => wheel += delta.y * i.screen_rect.height(),
            }
        }
        (immediate, wheel, i.stable_dt.min(0.1))
    });

    comparison.pending_sync_scroll += wheel;
    let pending = comparison.pending_sync_scroll;
    let eased = if pending.abs() < 1.0 {
        pending
    } else {
        pending * egui::emath::exponential_smooth_factor(0.90, 0.1, dt)
    };
    comparison.pending_sync_scroll -= eased;
    let requested = immediate + eased;
    if requested != 0.0 {
        let docs = [&*tab, &comparison.right];
        let room_up = docs
            .iter()
            .map(|d| d.editor_scroll_y)
            .fold(f32::INFINITY, f32::min);
        let room_down = docs
            .iter()
            .map(|d| d.editor_scroll_max_y - d.editor_scroll_y)
            .fold(f32::INFINITY, f32::min);
        let sync_scroll = requested.clamp(-room_down.max(0.0), room_up.max(0.0));
        if sync_scroll != requested {
            comparison.pending_sync_scroll = 0.0;
        }
        if sync_scroll != 0.0 {
            tab.editor_sync_scroll = sync_scroll;
            comparison.right.editor_sync_scroll = sync_scroll;
        }
    }
    if comparison.pending_sync_scroll != 0.0 {
        ui.ctx().request_repaint();
    }
}

fn render_structured_diff_panel(
    ui: &mut egui::Ui,
    left_valid: bool,
    right_valid: bool,
    cmp: &mut Comparison,
    colors: ThemeColors,
) -> Option<String> {
    let p = colors.ui;
    let mut copied_path = None;

    egui::Frame::default()
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());

            if cmp.right.input.trim().is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label(
                        egui::RichText::new(tr(ui.ctx(), "Paste JSON on the right to compare"))
                            .color(p.faint),
                    );
                });
                return;
            }
            if !left_valid || !right_valid {
                ui.centered_and_justified(|ui| {
                    ui.label(
                        egui::RichText::new(tr(
                            ui.ctx(),
                            "Both sides must be valid JSON for structured diff",
                        ))
                        .color(p.danger),
                    );
                });
                return;
            }

            // Filter bar + hint
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let filter_w = (ui.available_width() * 0.42).clamp(180.0, 340.0);
                egui::Frame::default()
                    .fill(p.subtle)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.set_width(filter_w);
                        ui.horizontal(|ui| {
                            let (ic_rect, _) = ui
                                .allocate_exact_size(egui::vec2(13.0, 13.0), egui::Sense::hover());
                            draw_lucide_icon(ui.painter(), ic_rect, LucideIcon::Search, p.muted);
                            ui.add(
                                egui::TextEdit::singleline(&mut cmp.filter_query)
                                    .frame(false)
                                    .desired_width(ui.available_width())
                                    .font(egui::FontId::proportional(12.0))
                                    .hint_text(tr(ui.ctx(), "Filter path or value…")),
                            );
                        });
                    });

                ui.label(
                    egui::RichText::new(tr(ui.ctx(), "Click any row to copy its JSONPath"))
                        .size(11.5)
                        .color(p.muted),
                );
                if cmp.json_diffs_truncated {
                    ui.label(
                        egui::RichText::new(tr(ui.ctx(), "Showing first 5,000 differences"))
                            .size(11.5)
                            .color(p.amber),
                    );
                }
            });

            ui.add_space(8.0);

            if cmp.json_diffs.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label(
                        egui::RichText::new(tr(
                            ui.ctx(),
                            "Same JSON · formatting / key order differs",
                        ))
                        .size(13.5)
                        .color(p.blue),
                    );
                });
                return;
            }

            let needle = cmp.filter_query.trim().to_lowercase();
            let filtered: Vec<&JsonDiffEntry> = cmp
                .json_diffs
                .iter()
                .filter(|e| {
                    if needle.is_empty() {
                        return true;
                    }
                    e.path.to_lowercase().contains(&needle)
                        || e.left_preview
                            .as_deref()
                            .is_some_and(|s| s.to_lowercase().contains(&needle))
                        || e.right_preview
                            .as_deref()
                            .is_some_and(|s| s.to_lowercase().contains(&needle))
                })
                .collect();

            let row_h = 28.0;
            let dark = ui.visuals().dark_mode;
            egui::ScrollArea::vertical()
                .id_salt("structured_diff_rows")
                .auto_shrink([false; 2])
                .show_rows(ui, row_h, filtered.len(), |ui, range| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for entry in &filtered[range] {
                        let (badge_label, badge_fg, row_bg) = match entry.kind {
                            JsonDiffKind::Added => (
                                tr(ui.ctx(), "Added"),
                                if dark {
                                    egui::Color32::from_rgb(74, 222, 128)
                                } else {
                                    egui::Color32::from_rgb(22, 163, 74)
                                },
                                p.added,
                            ),
                            JsonDiffKind::Removed => {
                                (tr(ui.ctx(), "Removed"), p.danger, p.danger_bg)
                            }
                            JsonDiffKind::Modified => (
                                tr(ui.ctx(), "Modified"),
                                p.amber,
                                egui::Color32::from_rgba_unmultiplied(
                                    245,
                                    158,
                                    11,
                                    if dark { 24 } else { 18 },
                                ),
                            ),
                            JsonDiffKind::TypeChanged => (
                                tr(ui.ctx(), "Type changed"),
                                p.purple,
                                egui::Color32::from_rgba_unmultiplied(
                                    168,
                                    85,
                                    247,
                                    if dark { 24 } else { 18 },
                                ),
                            ),
                        };

                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), row_h),
                            egui::Sense::click(),
                        );
                        let fill = if resp.hovered() { p.hover } else { row_bg };
                        ui.painter()
                            .rect_filled(rect, egui::CornerRadius::same(6), fill);

                        let mut row_ui = ui.new_child(
                            egui::UiBuilder::default()
                                .max_rect(rect.shrink2(egui::vec2(10.0, 0.0)))
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        row_ui.spacing_mut().item_spacing.x = 10.0;

                        row_ui.add_sized(
                            [72.0, 18.0],
                            egui::Label::new(
                                egui::RichText::new(badge_label)
                                    .size(11.0)
                                    .strong()
                                    .color(badge_fg),
                            )
                            .selectable(false),
                        );
                        row_ui.label(
                            egui::RichText::new(&entry.path)
                                .size(12.0)
                                .monospace()
                                .strong()
                                .color(colors.key),
                        );

                        match (&entry.left_preview, &entry.right_preview) {
                            (Some(l), Some(r)) => {
                                row_ui.label(
                                    egui::RichText::new(l)
                                        .size(12.0)
                                        .monospace()
                                        .color(p.danger),
                                );
                                row_ui.label(egui::RichText::new("→").size(12.0).color(p.muted));
                                row_ui.label(
                                    egui::RichText::new(r)
                                        .size(12.0)
                                        .monospace()
                                        .color(colors.string),
                                );
                            }
                            (Some(l), None) => {
                                row_ui.label(
                                    egui::RichText::new(l)
                                        .size(12.0)
                                        .monospace()
                                        .color(p.danger),
                                );
                            }
                            (None, Some(r)) => {
                                row_ui.label(
                                    egui::RichText::new(r)
                                        .size(12.0)
                                        .monospace()
                                        .color(colors.string),
                                );
                            }
                            (None, None) => {}
                        }

                        if resp.clicked() {
                            copied_path = Some(entry.path.clone());
                        }
                        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                });
        });

    copied_path
}
