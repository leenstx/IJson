use eframe::egui;

use crate::i18n::{tr, Language};
use crate::icons::{draw_lucide_icon, LucideIcon};
use crate::keymap::{record_key, tip_with_shortcut, Action, Keymap, Recorded};
use crate::model::Indentation;
use crate::theme::UiColors;
use crate::updater::{UpdateStatus, CURRENT_VERSION};
use crate::widgets::{compact_button, segmented, settings_tab_bar};

use super::{JsonViewerApp, SettingsTab};

impl JsonViewerApp {
    /// Theme toggle (left) and Settings button (right) shown in the sidebar footer.
    pub(super) fn render_settings(&mut self, controls_ui: &mut egui::Ui, p: UiColors) {
        // 1. Theme toggle button (left edge)
        let theme_icon = self.theme_mode.icon();
        let theme_tip = self.theme_mode.hint();
        let (btn_rect, resp) =
            controls_ui.allocate_exact_size(egui::vec2(24.0, 22.0), egui::Sense::click());
        if resp.hovered() {
            controls_ui
                .painter()
                .rect_filled(btn_rect, egui::CornerRadius::same(4), p.hover);
        }
        let color = if resp.hovered() { p.strong } else { p.muted };
        let icon_rect = egui::Rect::from_center_size(btn_rect.center(), egui::vec2(15.0, 15.0));
        draw_lucide_icon(controls_ui.painter(), icon_rect, theme_icon, color);
        if resp.clicked() {
            self.theme_mode = self.theme_mode.next();
            self.theme_mode.apply(controls_ui.ctx());
            self.cache_dirty = true;
        }
        resp.on_hover_text(tr(controls_ui.ctx(), theme_tip))
            .on_hover_cursor(egui::CursorIcon::PointingHand);

        // 2. Settings button (bottom-right edge)
        let mut right_ui = controls_ui.new_child(
            egui::UiBuilder::default()
                .max_rect(controls_ui.max_rect())
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        right_ui.spacing_mut().item_spacing = controls_ui.spacing().item_spacing;
        let controls_ui = &mut right_ui;

        let (btn_rect, resp) =
            controls_ui.allocate_exact_size(egui::vec2(24.0, 22.0), egui::Sense::click());
        if resp.hovered() || self.settings_open {
            controls_ui
                .painter()
                .rect_filled(btn_rect, egui::CornerRadius::same(4), p.hover);
        }
        let color = if resp.hovered() || self.settings_open {
            p.strong
        } else {
            p.muted
        };
        draw_lucide_icon(
            controls_ui.painter(),
            egui::Rect::from_center_size(btn_rect.center(), egui::vec2(15.0, 15.0)),
            LucideIcon::SlidersHorizontal,
            color,
        );
        if resp.clicked() {
            self.settings_open = !self.settings_open;
            self.keymap_recording = None;
            self.keymap_note = None;
            if self.settings_open {
                controls_ui.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
            }
        }
        let has_update = self.updater.has_update();
        if has_update && !self.update_viewed {
            let dot_pos = egui::pos2(btn_rect.right() - 4.0, btn_rect.top() + 4.0);
            controls_ui
                .painter()
                .circle_filled(dot_pos, 3.5, egui::Color32::from_rgb(239, 68, 68));
            controls_ui.painter().circle_stroke(
                dot_pos,
                3.5,
                egui::Stroke::new(
                    1.2,
                    if resp.hovered() || self.settings_open {
                        p.hover
                    } else {
                        p.sidebar
                    },
                ),
            );
        }
        let tip_base = tip_with_shortcut(
            controls_ui.ctx(),
            tr(controls_ui.ctx(), "Settings"),
            Action::Settings,
        );
        let tip = if has_update {
            format!(
                "{} · {}",
                tip_base,
                tr(controls_ui.ctx(), "Update available")
            )
        } else {
            tip_base
        };
        resp.on_hover_text(tip)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
    }

    /// While the settings panel is open: records the next key press for the selected row
    /// (or closes the panel on Esc). Runs before other handlers so they never see the keys.
    pub(super) fn capture_keymap_keys(&mut self, ctx: &egui::Context) {
        // Read the next key press for the row being recorded, before anything else sees it.
        if let Some(action) = self.keymap_recording {
            match record_key(ctx) {
                Some(Recorded::Shortcut(sc)) => {
                    self.keymap_note = self.keymap.set(action, Some(sc)).map(|other| {
                        format!(
                            "{} {} “{}”",
                            sc.label(),
                            tr(ctx, "was removed from"),
                            tr(ctx, other.label())
                        )
                    });
                    self.keymap_recording = None;
                    self.cache_dirty = true;
                }
                Some(Recorded::Clear) => {
                    self.keymap.set(action, None);
                    self.keymap_recording = None;
                    self.keymap_note = None;
                    self.cache_dirty = true;
                }
                Some(Recorded::Cancel) => self.keymap_recording = None,
                None => {}
            }
        } else if ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma)
        }) {
            self.settings_open = false;
            self.keymap_recording = None;
            self.keymap_note = None;
        }
    }

    /// Settings General tab: Language and JSON Indentation.
    fn render_settings_general(
        &mut self,
        ui: &mut egui::Ui,
        p: &UiColors,
        dark: bool,
        card_h: f32,
    ) {
        settings_card(ui, p, dark, card_h, |ui| {
            settings_row(ui, p, "Language", "Interface language", |ui| {
                let cur_idx = usize::from(self.language != Language::English);
                if let Some(idx) = segmented(ui, &["English", "中文"], cur_idx) {
                    let new_lang = if idx == 0 {
                        Language::English
                    } else {
                        Language::Chinese
                    };
                    if new_lang != self.language {
                        self.language = new_lang;
                        self.language.apply(ui.ctx());
                        self.cache_dirty = true;
                    }
                }
            });
            settings_divider(ui, p, 14.0, 14.0);

            // 2. JSON Indentation setting
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(tr(ui.ctx(), "JSON Indentation"))
                        .size(13.0)
                        .strong()
                        .color(p.strong),
                );
                ui.label(
                    egui::RichText::new(tr(
                        ui.ctx(),
                        "Number of spaces used for indentation when formatting",
                    ))
                    .size(11.5)
                    .color(p.muted),
                );
            });
            ui.add_space(12.0);

            // Pills for 2, 4, 6, 8
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                for &indent in &Indentation::ALL {
                    let spaces = indent.spaces();
                    let is_sel = self.indentation == indent;
                    let text = format!("{}", spaces);
                    let font = egui::FontId::proportional(12.5);
                    let (rect, resp) =
                        ui.allocate_exact_size(egui::vec2(44.0, 26.0), egui::Sense::click());
                    let (bg, fg) = if is_sel {
                        (p.primary, egui::Color32::WHITE)
                    } else if resp.hovered() {
                        (p.hover, p.strong)
                    } else {
                        (p.subtle, p.text)
                    };
                    ui.painter()
                        .rect_filled(rect, egui::CornerRadius::same(6), bg);
                    if !is_sel {
                        ui.painter().rect_stroke(
                            rect,
                            egui::CornerRadius::same(6),
                            egui::Stroke::new(1.0, p.border),
                            egui::StrokeKind::Inside,
                        );
                    }
                    ui.painter()
                        .text(rect.center(), egui::Align2::CENTER_CENTER, text, font, fg);
                    if resp.clicked() && !is_sel {
                        self.indentation = indent;
                        self.indentation.apply(ui.ctx());
                        for tab in &mut self.tabs {
                            tab.set_indentation(indent);
                        }
                        self.cache_dirty = true;
                    }
                    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!("{} {}", spaces, tr(ui.ctx(), "spaces")));
                }
            });
        });
    }

    /// Settings Font tab: Search and choose global application font.
    /// Settings Font tab: Search and choose global application font.
    fn render_settings_font(&mut self, ui: &mut egui::Ui, p: &UiColors, dark: bool, card_h: f32) {
        settings_card(ui, p, dark, card_h, |ui| {
            // 1. Header
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(tr(ui.ctx(), "Global font"))
                        .size(13.0)
                        .strong()
                        .color(p.strong),
                );
                ui.label(
                    egui::RichText::new(tr(ui.ctx(), "Choose the font used throughout the app"))
                        .size(11.5)
                        .color(p.muted),
                );
            });
            ui.add_space(10.0);

            // 2. Search bar with search icon and clear button
            let search_w = ui.available_width();
            let (search_rect, search_box_resp) =
                ui.allocate_exact_size(egui::vec2(search_w, 28.0), egui::Sense::click());
            let search_id = ui.id().with("font_search_input");
            if search_box_resp.clicked() {
                ui.ctx().memory_mut(|m| m.request_focus(search_id));
            }
            let is_focused = ui.ctx().memory(|m| m.has_focus(search_id));

            ui.painter()
                .rect_filled(search_rect, egui::CornerRadius::same(7), p.subtle);
            ui.painter().rect_stroke(
                search_rect,
                egui::CornerRadius::same(7),
                egui::Stroke::new(1.0, if is_focused { p.blue } else { p.border }),
                egui::StrokeKind::Inside,
            );
            draw_lucide_icon(
                ui.painter(),
                egui::Rect::from_center_size(
                    egui::pos2(search_rect.left() + 14.0, search_rect.center().y),
                    egui::vec2(13.0, 13.0),
                ),
                LucideIcon::Search,
                if is_focused { p.blue } else { p.muted },
            );

            let has_query = !self.fonts.search.is_empty();
            let edit_right = search_rect.right() - if has_query { 28.0 } else { 8.0 };
            let edit_rect = egui::Rect::from_min_max(
                egui::pos2(search_rect.left() + 26.0, search_rect.top()),
                egui::pos2(edit_right, search_rect.bottom()),
            );
            let mut search_ui = ui.new_child(
                egui::UiBuilder::default()
                    .max_rect(edit_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let search_resp = search_ui.add(
                egui::TextEdit::singleline(&mut self.fonts.search)
                    .id(search_id)
                    .hint_text(egui::RichText::new(tr(ui.ctx(), "Search fonts…")).color(p.faint))
                    .desired_width(edit_rect.width())
                    .margin(egui::Margin::ZERO)
                    .frame(false),
            );

            if has_query {
                let clear_rect = egui::Rect::from_center_size(
                    egui::pos2(search_rect.right() - 14.0, search_rect.center().y),
                    egui::vec2(16.0, 16.0),
                );
                let clear_resp = ui.interact(
                    clear_rect,
                    ui.id().with("font_search_clear"),
                    egui::Sense::click(),
                );
                if clear_resp.hovered() {
                    ui.painter()
                        .circle_filled(clear_rect.center(), 8.0, p.hover);
                }
                draw_lucide_icon(
                    ui.painter(),
                    egui::Rect::from_center_size(clear_rect.center(), egui::vec2(10.0, 10.0)),
                    LucideIcon::X,
                    if clear_resp.hovered() {
                        p.strong
                    } else {
                        p.muted
                    },
                );
                if clear_resp.clicked() {
                    self.fonts.search.clear();
                    ui.ctx().memory_mut(|m| m.request_focus(search_id));
                }
                clear_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            ui.add_space(8.0);

            let query = self.fonts.search.trim().to_lowercase();
            let mut filtered: Vec<usize> = self
                .fonts
                .available
                .iter()
                .enumerate()
                .filter(|(_, choice)| choice.search_name.contains(&query))
                .map(|(index, _)| index)
                .collect();
            if let Some(position) = filtered
                .iter()
                .position(|&index| index == self.fonts.selected)
            {
                filtered[..=position].rotate_right(1);
            }

            let row_h = 28.0;
            let list_h = 138.0;
            let mut picked = None;
            let list_start_y = ui.cursor().top();
            let track_rect = egui::Rect::from_min_max(
                egui::pos2(ui.available_rect_before_wrap().left(), list_start_y + 11.0),
                egui::pos2(
                    ui.available_rect_before_wrap().right(),
                    list_start_y + list_h - 11.0,
                ),
            );
            let mut list = egui::ScrollArea::vertical()
                .id_salt("settings_font_list")
                .max_height(list_h)
                .min_scrolled_height(list_h)
                .auto_shrink([false, false])
                .scroll_bar_rect(track_rect);
            if search_resp.changed() {
                list = list.vertical_scroll_offset(0.0);
            }
            let avail_w = ui.available_width();
            let scroll_pad = 18.0;
            let row_w = avail_w - scroll_pad;
            list.show_rows(ui, row_h, filtered.len(), |ui, rows| {
                for row in rows {
                    let index = filtered[row];
                    let choice = &self.fonts.available[index];
                    let is_sel = self.fonts.selected == index;
                    let (row_rect, row_resp) =
                        ui.allocate_exact_size(egui::vec2(row_w, row_h), egui::Sense::click());
                    let pill = egui::Rect::from_min_max(
                        egui::pos2(row_rect.left() - 2.0, row_rect.top() + 1.0),
                        egui::pos2(row_rect.right(), row_rect.bottom() - 1.0),
                    );
                    if row_resp.hovered() {
                        let hover_bg = if dark {
                            egui::Color32::from_white_alpha(14)
                        } else {
                            egui::Color32::from_black_alpha(10)
                        };
                        ui.painter()
                            .rect_filled(pill, egui::CornerRadius::same(6), hover_bg);
                    }
                    let font_name = tr(ui.ctx(), &choice.label);
                    let color = if is_sel {
                        p.primary
                    } else if row_resp.hovered() {
                        p.strong
                    } else {
                        p.text
                    };
                    ui.painter().text(
                        egui::pos2(row_rect.left() + 2.0, row_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        font_name,
                        egui::FontId::proportional(12.5),
                        color,
                    );
                    if row_resp.clicked() {
                        picked = Some(index);
                    }
                    row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
            });
            if filtered.is_empty() {
                ui.label(
                    egui::RichText::new(tr(ui.ctx(), "No matching fonts"))
                        .size(12.0)
                        .color(p.muted),
                );
            }
            if let Some(index) = picked {
                if self.fonts.apply(ui.ctx(), index) {
                    for tab in &mut self.tabs {
                        tab.editor_content_width = 0.0;
                        tab.tree_content_width = 0.0;
                        if let Some(comparison) = &mut tab.comparison {
                            comparison.right.editor_content_width = 0.0;
                            comparison.right.tree_content_width = 0.0;
                        }
                    }
                    self.cache_dirty = true;
                }
            }

            ui.add_space(8.0);
            ui.painter().hline(
                ui.available_rect_before_wrap().x_range(),
                ui.cursor().top(),
                egui::Stroke::new(1.0, p.border.gamma_multiply(0.6)),
            );
            ui.add_space(8.0);

            // 3. Preview section (no background box)
            ui.label(
                egui::RichText::new(tr(ui.ctx(), "Preview"))
                    .size(10.5)
                    .color(p.muted),
            );
            ui.add_space(3.0);
            ui.label(
                egui::RichText::new("AaBbCc 0123456789  { \"json\": true }  中文字体效果")
                    .size(12.5)
                    .color(p.strong),
            );
            if let Some(error) = &self.fonts.error {
                ui.add_space(4.0);
                ui.colored_label(p.danger, tr(ui.ctx(), "Unable to load font"));
                ui.label(egui::RichText::new(error).small().color(p.muted));
            }
        });
    }

    /// Settings Shortcuts tab: Keyboard shortcuts remapping.
    fn render_settings_shortcuts(
        &mut self,
        ui: &mut egui::Ui,
        p: &UiColors,
        dark: bool,
        card_h: f32,
    ) {
        settings_card(ui, p, dark, card_h, |ui| {
            // Header
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(tr(ui.ctx(), "Shortcuts"))
                            .size(13.0)
                            .strong()
                            .color(p.strong),
                    );
                    ui.label(
                        egui::RichText::new(tr(
                            ui.ctx(),
                            "Click any action to reassign its key combination",
                        ))
                        .size(11.5)
                        .color(p.muted),
                    );
                });
            });
            ui.add_space(10.0);

            let row_h = 32.0;
            let list_h = 208.0;
            let list_start_y = ui.cursor().top();
            let track_rect = egui::Rect::from_min_max(
                egui::pos2(ui.available_rect_before_wrap().left(), list_start_y + 11.0),
                egui::pos2(
                    ui.available_rect_before_wrap().right(),
                    list_start_y + list_h - 11.0,
                ),
            );
            egui::ScrollArea::vertical()
                .id_salt("settings_keymap_list")
                .max_height(list_h)
                .min_scrolled_height(list_h)
                .auto_shrink([false, false])
                .scroll_bar_rect(track_rect)
                .show(ui, |ui| {
                    let avail_w = ui.available_width();
                    let scroll_pad = 18.0;
                    let row_w = avail_w - scroll_pad;
                    let mut prev_active = false;
                    for (i, action) in Action::ALL.iter().copied().enumerate() {
                        let (row, row_resp) =
                            ui.allocate_exact_size(egui::vec2(row_w, row_h), egui::Sense::click());
                        let hovered = row_resp.hovered();
                        let recording = self.keymap_recording == Some(action);
                        let is_active = hovered || recording;

                        let pill = egui::Rect::from_min_max(
                            egui::pos2(row.left() - 2.0, row.top() + 1.0),
                            egui::pos2(row.right(), row.bottom() - 1.0),
                        );
                        if recording {
                            ui.painter().rect_filled(
                                pill,
                                egui::CornerRadius::same(6),
                                if dark {
                                    p.primary.gamma_multiply(0.18)
                                } else {
                                    p.primary.gamma_multiply(0.10)
                                },
                            );
                            ui.painter().rect_stroke(
                                pill,
                                egui::CornerRadius::same(6),
                                egui::Stroke::new(1.0, p.primary.gamma_multiply(0.35)),
                                egui::StrokeKind::Inside,
                            );
                        } else if hovered {
                            let hover_bg = if dark {
                                egui::Color32::from_white_alpha(14)
                            } else {
                                egui::Color32::from_black_alpha(10)
                            };
                            ui.painter()
                                .rect_filled(pill, egui::CornerRadius::same(6), hover_bg);
                        }

                        let left = row.left() + 2.0;
                        let right = row.right() - 6.0;

                        if i > 0 && !is_active && !prev_active {
                            ui.painter().hline(
                                egui::Rangef::new(left, right),
                                row.top(),
                                egui::Stroke::new(0.5, p.border.gamma_multiply(0.5)),
                            );
                        }
                        prev_active = is_active;
                        ui.painter().text(
                            egui::pos2(left, row.center().y),
                            egui::Align2::LEFT_CENTER,
                            tr(ui.ctx(), action.label()),
                            egui::FontId::proportional(12.5),
                            if recording {
                                p.primary
                            } else if hovered {
                                p.strong
                            } else {
                                p.text
                            },
                        );

                        let cy = row.center().y;
                        if recording {
                            let text = tr(ui.ctx(), "Press keys…");
                            let font = egui::FontId::proportional(12.0);
                            let w = ui
                                .painter()
                                .layout_no_wrap(text.to_owned(), font.clone(), p.primary)
                                .size()
                                .x
                                + 20.0;
                            let field = egui::Rect::from_min_max(
                                egui::pos2(right - w, cy - 11.0),
                                egui::pos2(right, cy + 11.0),
                            );
                            ui.painter().rect_filled(
                                field,
                                egui::CornerRadius::same(6),
                                p.primary.gamma_multiply(0.15),
                            );
                            ui.painter().rect_stroke(
                                field,
                                egui::CornerRadius::same(6),
                                egui::Stroke::new(1.5, p.primary),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().text(
                                field.center(),
                                egui::Align2::CENTER_CENTER,
                                text,
                                font,
                                p.primary,
                            );
                        } else if let Some(sc) = self.keymap.get(action) {
                            let font = egui::FontId::proportional(11.5);
                            let mut x = right;
                            for key in sc.keys().iter().rev() {
                                let galley = ui.painter().layout_no_wrap(
                                    key.clone(),
                                    font.clone(),
                                    p.strong,
                                );
                                let w = (galley.size().x + 10.0).max(22.0);
                                let cap = egui::Rect::from_min_max(
                                    egui::pos2(x - w, cy - 10.5),
                                    egui::pos2(x, cy + 10.5),
                                );
                                let shadow_col =
                                    egui::Color32::from_black_alpha(if dark { 50 } else { 20 });
                                ui.painter().rect_filled(
                                    cap.translate(egui::vec2(0.0, 1.0)),
                                    egui::CornerRadius::same(5),
                                    shadow_col,
                                );
                                ui.painter().rect_filled(
                                    cap,
                                    egui::CornerRadius::same(5),
                                    if dark {
                                        egui::Color32::from_rgb(38, 44, 58)
                                    } else {
                                        egui::Color32::WHITE
                                    },
                                );
                                ui.painter().rect_stroke(
                                    cap,
                                    egui::CornerRadius::same(5),
                                    egui::Stroke::new(
                                        1.0,
                                        if hovered { p.pressed } else { p.border },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                ui.painter().galley(
                                    cap.center() - galley.size() * 0.5,
                                    galley,
                                    if hovered { p.strong } else { p.text },
                                );
                                x -= w + 4.0;
                            }
                        } else {
                            ui.painter().text(
                                egui::pos2(right, cy),
                                egui::Align2::RIGHT_CENTER,
                                tr(ui.ctx(), "Not set"),
                                egui::FontId::proportional(12.0),
                                if hovered { p.muted } else { p.faint },
                            );
                        }

                        if row_resp.clicked() {
                            self.keymap_recording = if recording { None } else { Some(action) };
                            self.keymap_note = None;
                        }
                        row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                });

            ui.add_space(8.0);
            ui.painter().hline(
                ui.available_rect_before_wrap().x_range(),
                ui.cursor().top(),
                egui::Stroke::new(1.0, p.border.gamma_multiply(0.6)),
            );
            ui.add_space(6.0);
            if let Some(note) = &self.keymap_note {
                ui.label(egui::RichText::new(note).size(11.5).color(p.amber));
                ui.add_space(2.0);
            }
            ui.label(
                egui::RichText::new(tr(
                    ui.ctx(),
                    "Click a row, then press the new keys. Delete clears, Esc cancels.",
                ))
                .size(11.5)
                .color(p.muted),
            );
        });
    }

    pub(super) fn app_logo_texture(ctx: &egui::Context) -> egui::TextureHandle {
        let id = egui::Id::new("app_logo_texture");
        ctx.data(|d| d.get_temp::<egui::TextureHandle>(id))
            .unwrap_or_else(|| {
                let bytes = include_bytes!("../../assets/logo.png");
                let decoder = png::Decoder::new(std::io::Cursor::new(bytes.as_slice()));
                let mut reader = decoder.read_info().expect("IJson logo");
                let mut rgba = vec![0; reader.output_buffer_size()];
                let info = reader.next_frame(&mut rgba).expect("IJson logo frame");
                rgba.truncate(info.buffer_size());
                let color_image = egui::ColorImage::from_rgba_unmultiplied(
                    [info.width as usize, info.height as usize],
                    &rgba,
                );
                let texture =
                    ctx.load_texture("app_logo", color_image, egui::TextureOptions::LINEAR);
                ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
                texture
            })
    }

    /// Settings About tab: App info, update status, and auto-updater.
    fn render_settings_about(&mut self, ui: &mut egui::Ui, p: &UiColors, dark: bool, card_h: f32) {
        settings_card(ui, p, dark, card_h, |ui| {
            // 1. App identity with genuine app logo
            ui.horizontal(|ui| {
                let logo = Self::app_logo_texture(ui.ctx());
                let icon_size = egui::vec2(44.0, 44.0);
                let (icon_rect, _) = ui.allocate_exact_size(icon_size, egui::Sense::hover());
                ui.painter().add(
                    egui::epaint::RectShape::filled(
                        icon_rect,
                        egui::CornerRadius::same(10),
                        egui::Color32::WHITE,
                    )
                    .with_texture(
                        logo.id(),
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    ),
                );

                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("IJson")
                                .size(16.0)
                                .strong()
                                .color(p.strong),
                        );
                        let font = egui::FontId::proportional(11.0);
                        let text = format!("v{}", CURRENT_VERSION);
                        let galley =
                            ui.painter()
                                .layout_no_wrap(text.clone(), font.clone(), p.muted);
                        let (v_rect, _) = ui.allocate_exact_size(
                            egui::vec2(galley.size().x + 12.0, 18.0),
                            egui::Sense::hover(),
                        );
                        ui.painter()
                            .rect_filled(v_rect, egui::CornerRadius::same(9), p.subtle);
                        ui.painter().text(
                            v_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            text,
                            font,
                            p.muted,
                        );
                    });
                    ui.label(
                        egui::RichText::new(tr(ui.ctx(), "A fast, native JSON viewer and editor"))
                            .size(11.5)
                            .color(p.muted),
                    );
                });
            });

            settings_divider(ui, p, 14.0, 14.0);

            // 2. Software update section
            let green = if dark {
                egui::Color32::from_rgb(74, 222, 128)
            } else {
                egui::Color32::from_rgb(22, 163, 74)
            };
            let status = self.updater.status();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(tr(ui.ctx(), "Software Update"))
                            .size(13.0)
                            .strong()
                            .color(p.strong),
                    );
                    ui.add_space(1.0);
                    match &status {
                        UpdateStatus::Available(r) => status_row_dot(
                            ui,
                            p.primary,
                            format!("{} · v{}", tr(ui.ctx(), "New version available"), r.version),
                            p.text,
                        ),
                        UpdateStatus::Downloading { version, .. } => {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} v{}",
                                    tr(ui.ctx(), "Downloading…"),
                                    version
                                ))
                                .size(11.5)
                                .color(p.muted),
                            );
                        }
                        UpdateStatus::Installing { version } => status_row_spinner(
                            ui,
                            format!(
                                "{} (v{})…",
                                tr(ui.ctx(), "Installing update and restarting"),
                                version
                            ),
                            p.muted,
                        ),
                        UpdateStatus::Downloaded { version, .. } => status_row_icon(
                            ui,
                            LucideIcon::Check,
                            green,
                            format!("{} · v{}", tr(ui.ctx(), "Update ready to install"), version),
                            p.text,
                        ),
                        UpdateStatus::Checking => {
                            status_row_spinner(ui, tr(ui.ctx(), "Checking for updates…"), p.muted)
                        }
                        UpdateStatus::UpToDate => status_row_icon(
                            ui,
                            LucideIcon::Check,
                            green,
                            tr(ui.ctx(), "You're up to date"),
                            p.muted,
                        ),
                        UpdateStatus::Error(_) => {
                            ui.label(
                                egui::RichText::new(tr(ui.ctx(), "Failed to check for updates"))
                                    .size(11.5)
                                    .color(p.danger),
                            );
                        }
                        UpdateStatus::Idle => {
                            ui.label(
                                egui::RichText::new(tr(ui.ctx(), "Check for the latest release"))
                                    .size(11.5)
                                    .color(p.muted),
                            );
                        }
                    }
                });
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| match &status {
                        UpdateStatus::Available(r)
                            if settings_action_button(
                                ui,
                                Some(LucideIcon::Download),
                                "Update & Restart",
                                true,
                                p,
                            )
                            .clicked() =>
                        {
                            self.updater.download(ui.ctx().clone(), r.clone(), true)
                        }
                        UpdateStatus::Downloaded { file_path, .. }
                            if settings_action_button(ui, None, "Restart & Install", true, p)
                                .clicked() =>
                        {
                            self.updater.apply_and_restart(file_path)
                        }
                        UpdateStatus::UpToDate | UpdateStatus::Idle
                            if settings_action_button(
                                ui,
                                Some(LucideIcon::RefreshCw),
                                "Check for Updates",
                                false,
                                p,
                            )
                            .clicked() =>
                        {
                            self.updater.check(ui.ctx().clone(), true)
                        }
                        UpdateStatus::Error(_)
                            if settings_action_button(
                                ui,
                                Some(LucideIcon::RefreshCw),
                                "Retry",
                                false,
                                p,
                            )
                            .clicked() =>
                        {
                            self.updater.check(ui.ctx().clone(), true)
                        }
                        _ => {}
                    },
                );
            });

            // Optional detail banner for active update states
            match &status {
                UpdateStatus::Available(release) => {
                    settings_banner(ui, 10.0, p.subtle, p.border, 7, |ui| {
                        let note = if !release.name.is_empty() && release.name != release.tag {
                            release.name.as_str()
                        } else {
                            release.tag.as_str()
                        };
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(note).size(11.5).color(p.muted),
                                )
                                .truncate(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if link_label(
                                        ui,
                                        format!("{} ↗", tr(ui.ctx(), "Release Notes")),
                                        p.blue,
                                    ) {
                                        ui.ctx()
                                            .open_url(egui::OpenUrl::new_tab(&release.html_url));
                                    }
                                },
                            );
                        });
                    })
                }
                UpdateStatus::Downloading {
                    downloaded_bytes,
                    total_bytes,
                    progress,
                    ..
                } => settings_banner(ui, 10.0, p.subtle, p.border, 8, |ui| {
                    let pct = (progress.clamp(0.0, 1.0) * 100.0).round() as u32;
                    let size_text = match total_bytes {
                        Some(tot) => format!(
                            "{:.1} MB / {:.1} MB",
                            *downloaded_bytes as f64 / 1_048_576.0,
                            *tot as f64 / 1_048_576.0
                        ),
                        None => format!("{:.1} MB", *downloaded_bytes as f64 / 1_048_576.0),
                    };
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(size_text).size(11.0).color(p.muted));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!("{pct}%"))
                                    .size(11.0)
                                    .strong()
                                    .color(p.text),
                            );
                        });
                    });
                    ui.add_space(5.0);
                    let (bar_rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 5.0),
                        egui::Sense::hover(),
                    );
                    let radius = egui::CornerRadius::same(3);
                    ui.painter().rect_filled(bar_rect, radius, p.border);
                    let fill_w = (bar_rect.width() * progress.clamp(0.0, 1.0)).max(0.0);
                    if fill_w > 0.0 {
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                bar_rect.min,
                                egui::vec2(fill_w, bar_rect.height()),
                            ),
                            radius,
                            p.primary,
                        );
                    }
                }),
                UpdateStatus::Downloaded { file_path, .. } => {
                    settings_banner(ui, 10.0, p.subtle, p.border, 7, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(tr(
                                        ui.ctx(),
                                        "The update has been downloaded. Restart to apply.",
                                    ))
                                    .size(11.5)
                                    .color(p.muted),
                                )
                                .truncate(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if link_label(ui, tr(ui.ctx(), "Open Installer"), p.blue) {
                                        self.updater.open_installer(file_path);
                                    }
                                },
                            );
                        });
                    })
                }
                UpdateStatus::Error(err) => {
                    settings_banner(ui, 8.0, p.danger_bg, p.danger_border, 6, |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(err).size(11.0).color(p.danger))
                                .wrap(),
                        );
                    })
                }
                _ => {}
            }

            settings_divider(ui, p, 14.0, 14.0);

            // 3. Auto-check preference row
            settings_row(
                ui,
                p,
                "Automatically check for updates",
                "Check for new versions on startup",
                |ui| {
                    if settings_toggle_switch(
                        ui,
                        egui::Id::new("settings_auto_check_updates"),
                        &mut self.auto_check_updates,
                        p,
                    ) {
                        self.cache_dirty = true;
                    }
                },
            );

            settings_divider(ui, p, 14.0, 10.0);

            // 4. GitHub repository link row
            let (row_rect, row_resp) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::click());
            let row_resp = row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let hover_rect = row_rect.expand2(egui::vec2(6.0, 0.0));
            if row_resp.is_pointer_button_down_on() {
                ui.painter()
                    .rect_filled(hover_rect, egui::CornerRadius::same(7), p.pressed);
            } else if row_resp.hovered() {
                ui.painter()
                    .rect_filled(hover_rect, egui::CornerRadius::same(7), p.subtle);
            }
            ui.painter().text(
                egui::pos2(row_rect.left(), row_rect.center().y),
                egui::Align2::LEFT_CENTER,
                tr(ui.ctx(), "View on GitHub"),
                egui::FontId::proportional(12.5),
                if row_resp.hovered() { p.strong } else { p.text },
            );
            let icon_rect = egui::Rect::from_center_size(
                egui::pos2(row_rect.right() - 6.5, row_rect.center().y),
                egui::vec2(13.0, 13.0),
            );
            draw_lucide_icon(
                ui.painter(),
                icon_rect,
                LucideIcon::ExternalLink,
                if row_resp.hovered() { p.blue } else { p.muted },
            );
            ui.painter().text(
                egui::pos2(icon_rect.left() - 6.0, row_rect.center().y),
                egui::Align2::RIGHT_CENTER,
                "github.com/leenstx/IJson",
                egui::FontId::proportional(11.5),
                if row_resp.hovered() { p.text } else { p.muted },
            );
            if row_resp.clicked() {
                ui.ctx()
                    .open_url(egui::OpenUrl::new_tab("https://github.com/leenstx/IJson"));
            }
        });
    }

    /// Unified settings panel: General, Font, Shortcuts tabs.
    pub(super) fn render_settings_panel(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let p = UiColors::from_ctx(ctx);
        let dark = ctx.theme() == egui::Theme::Dark;
        let screen = ctx.screen_rect();
        let mut close = false;

        egui::Area::new(egui::Id::new("settings_backdrop"))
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
                    close = true;
                }
            });

        let width = 520.0;
        let card_h = 320.0;
        let window_height = 474.0;
        egui::Window::new("settings_panel")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .movable(true)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, -8.0))
            .fixed_size(egui::vec2(width, window_height))
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(p.canvas)
                    .inner_margin(egui::Margin::symmetric(18, 16)),
            )
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;

                // Header: title and close.
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(tr(ui.ctx(), "Settings"))
                            .size(15.0)
                            .strong()
                            .color(p.strong),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
                        if resp.hovered() {
                            ui.painter()
                                .rect_filled(rect, egui::CornerRadius::same(6), p.hover);
                        }
                        draw_lucide_icon(
                            ui.painter(),
                            rect.shrink(6.0),
                            LucideIcon::X,
                            if resp.hovered() { p.strong } else { p.muted },
                        );
                        if resp.clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(12.0);

                // Segmented tab bar: General, Font, Shortcuts, About
                let tab_idx = match self.settings_tab {
                    SettingsTab::General => 0,
                    SettingsTab::Font => 1,
                    SettingsTab::Shortcuts => 2,
                    SettingsTab::About => 3,
                };
                let badge_idx = if self.updater.has_update() && !self.update_viewed {
                    Some(3)
                } else {
                    None
                };
                if self.settings_tab == SettingsTab::About {
                    self.update_viewed = true;
                }
                if let Some(clicked) = settings_tab_bar(
                    ui,
                    &["General", "Font", "Shortcuts", "About"],
                    tab_idx,
                    badge_idx,
                ) {
                    self.settings_tab = match clicked {
                        0 => SettingsTab::General,
                        1 => SettingsTab::Font,
                        2 => SettingsTab::Shortcuts,
                        _ => {
                            self.update_viewed = true;
                            SettingsTab::About
                        }
                    };
                    self.keymap_recording = None;
                }
                ui.add_space(14.0);

                // Tab content: exactly card_h across all tabs
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), card_h),
                    egui::Layout::top_down_justified(egui::Align::Min),
                    |ui| match self.settings_tab {
                        SettingsTab::General => self.render_settings_general(ui, &p, dark, card_h),
                        SettingsTab::Font => self.render_settings_font(ui, &p, dark, card_h),
                        SettingsTab::Shortcuts => {
                            self.render_settings_shortcuts(ui, &p, dark, card_h)
                        }
                        SettingsTab::About => self.render_settings_about(ui, &p, dark, card_h),
                    },
                );

                // Footer
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if self.settings_tab == SettingsTab::Shortcuts && !self.keymap.is_default() {
                        let reset = ui.add(
                            egui::Label::new(
                                egui::RichText::new(tr(ui.ctx(), "Restore defaults"))
                                    .size(12.5)
                                    .color(p.blue),
                            )
                            .sense(egui::Sense::click()),
                        );
                        if reset.clicked() {
                            self.keymap = Keymap::default();
                            self.keymap_recording = None;
                            self.keymap_note = None;
                            self.cache_dirty = true;
                        }
                        reset.on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if compact_button(ui, "Done", true).clicked() {
                            close = true;
                        }
                    });
                });
            });

        if close {
            self.settings_open = false;
            self.keymap_recording = None;
            self.keymap_note = None;
        }
    }
}

fn settings_divider(ui: &mut egui::Ui, p: &UiColors, before: f32, after: f32) {
    ui.add_space(before);
    ui.painter().hline(
        ui.available_rect_before_wrap().x_range(),
        ui.cursor().top(),
        egui::Stroke::new(1.0, p.border.gamma_multiply(0.6)),
    );
    ui.add_space(after);
}

fn settings_row(
    ui: &mut egui::Ui,
    p: &UiColors,
    title: &str,
    subtitle: &str,
    right: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(tr(ui.ctx(), title))
                    .size(13.0)
                    .strong()
                    .color(p.strong),
            );
            ui.label(
                egui::RichText::new(tr(ui.ctx(), subtitle))
                    .size(11.5)
                    .color(p.muted),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
    });
}

fn settings_banner(
    ui: &mut egui::Ui,
    top_space: f32,
    fill: egui::Color32,
    border: egui::Color32,
    margin_y: i8,
    body: impl FnOnce(&mut egui::Ui),
) {
    ui.add_space(top_space);
    egui::Frame::default()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, border))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(10, margin_y))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
}

fn status_row_dot(
    ui: &mut egui::Ui,
    dot_color: egui::Color32,
    text: impl Into<String>,
    text_color: egui::Color32,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 14.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 3.5, dot_color);
        ui.label(
            egui::RichText::new(text.into())
                .size(11.5)
                .color(text_color),
        );
    });
}

fn status_row_icon(
    ui: &mut egui::Ui,
    icon: LucideIcon,
    icon_color: egui::Color32,
    text: impl Into<String>,
    text_color: egui::Color32,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(13.0, 14.0), egui::Sense::hover());
        draw_lucide_icon(ui.painter(), rect, icon, icon_color);
        ui.label(
            egui::RichText::new(text.into())
                .size(11.5)
                .color(text_color),
        );
    });
}

fn status_row_spinner(ui: &mut egui::Ui, text: impl Into<String>, text_color: egui::Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.add(egui::Spinner::new().size(11.0));
        ui.label(
            egui::RichText::new(text.into())
                .size(11.5)
                .color(text_color),
        );
    });
}

fn link_label(ui: &mut egui::Ui, text: impl Into<String>, color: egui::Color32) -> bool {
    ui.add(
        egui::Label::new(egui::RichText::new(text.into()).size(11.5).color(color))
            .sense(egui::Sense::click()),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

fn settings_card(
    ui: &mut egui::Ui,
    p: &UiColors,
    dark: bool,
    card_h: f32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::default()
        .fill(p.surface)
        .stroke(egui::Stroke::new(
            0.5,
            if dark {
                egui::Color32::from_white_alpha(28)
            } else {
                egui::Color32::from_rgba_unmultiplied(15, 23, 42, 30)
            },
        ))
        .corner_radius(egui::CornerRadius::same(10))
        .shadow(egui::epaint::Shadow {
            offset: [0, 1],
            blur: 6,
            spread: 0,
            color: egui::Color32::from_black_alpha(if dark { 60 } else { 10 }),
        })
        .inner_margin(egui::Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(card_h - 28.0);
            add_contents(ui);
        });
}

fn settings_toggle_switch(ui: &mut egui::Ui, id: egui::Id, value: &mut bool, p: &UiColors) -> bool {
    let track_w = 34.0;
    let track_h = 18.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(track_w, track_h), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut changed = false;
    if resp.clicked() {
        *value = !*value;
        changed = true;
    }

    let anim = ui.ctx().animate_bool_responsive(id, *value);
    let track_bg = if *value { p.primary } else { p.border };
    let radius = egui::CornerRadius::same((track_h * 0.5) as u8);
    ui.painter().rect_filled(rect, radius, track_bg);

    let thumb_r = track_h * 0.5 - 2.0;
    let thumb_x = egui::lerp(
        (rect.left() + track_h * 0.5)..=(rect.right() - track_h * 0.5),
        anim,
    );
    ui.painter().circle_filled(
        egui::pos2(thumb_x, rect.center().y),
        thumb_r,
        egui::Color32::WHITE,
    );
    changed
}

/// Compact settings row action button with an optional leading Lucide icon.
fn settings_action_button(
    ui: &mut egui::Ui,
    icon: Option<LucideIcon>,
    label: &str,
    primary: bool,
    p: &UiColors,
) -> egui::Response {
    let text = tr(ui.ctx(), label);
    let font = egui::FontId::proportional(12.0);
    let text_w = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), p.text)
        .size()
        .x;
    let icon_size = 12.5;
    let icon_gap = if icon.is_some() { 5.0 } else { 0.0 };
    let pad_x = 11.0;
    let w = pad_x * 2.0 + if icon.is_some() { icon_size } else { 0.0 } + icon_gap + text_w;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 26.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

    let (bg, fg, stroke) = if primary {
        let bg = if resp.is_pointer_button_down_on() {
            p.primary.gamma_multiply(0.85)
        } else {
            p.primary
        };
        (bg, egui::Color32::WHITE, egui::Stroke::NONE)
    } else if resp.is_pointer_button_down_on() {
        (p.pressed, p.strong, egui::Stroke::new(1.0, p.border))
    } else if resp.hovered() {
        (p.hover, p.strong, egui::Stroke::new(1.0, p.border))
    } else {
        (p.subtle, p.text, egui::Stroke::new(1.0, p.border))
    };

    ui.painter().rect(
        rect,
        egui::CornerRadius::same(6),
        bg,
        stroke,
        egui::StrokeKind::Inside,
    );

    let mut x = rect.left() + pad_x;
    if let Some(ic) = icon {
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(x + icon_size * 0.5, rect.center().y),
            egui::vec2(icon_size, icon_size),
        );
        draw_lucide_icon(ui.painter(), icon_rect, ic, fg);
        x += icon_size + icon_gap;
    }
    ui.painter().text(
        egui::pos2(x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        font,
        fg,
    );
    resp
}
