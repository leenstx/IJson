use eframe::egui;
use serde_json::Value;

use crate::cache::{json_editor_id, search_input_id};
use crate::fold::{draw_fold_chevron, folded_selection_source};
use crate::highlight::highlight_json;
use crate::i18n::tr;
use crate::icons::{draw_lucide_icon, LucideIcon};
use crate::model::{is_request_candidate, try_unescape_json, SortMode};
use crate::tab::{EditorGalleyCache, JsonTab};
use crate::theme::{ThemeColors, UiColors};
use crate::widgets::{
    btn_clear, btn_compare, btn_compress, btn_copy, btn_format, btn_redo, btn_simplify, btn_sort,
    btn_undo, mini_icon_button, toolbar_separator,
};

use super::JsonViewerApp;

impl JsonViewerApp {
    pub(super) fn handle_paste(&mut self, ctx: &egui::Context) {
        if let Some(rename) = &self.renaming {
            let rename_id = egui::Id::new("tab_rename").with(rename.id);
            if ctx.memory(|m| m.has_focus(rename_id)) {
                return;
            }
        }
        let tab_id = self.id;
        let search_has_focus = ctx.memory(|m| m.has_focus(search_input_id(tab_id)));
        if self.edit_modal.is_some() || search_has_focus {
            return;
        }

        let paste_text = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Paste(text) if !text.is_empty() => Some(text.clone()),
                _ => None,
            })
        });
        let cmd_v_pressed = ctx.input(|i| {
            i.key_pressed(egui::Key::V)
                && (i.modifiers.mac_cmd || i.modifiers.command || i.modifiers.ctrl)
        });
        if paste_text.is_none() && !cmd_v_pressed {
            return;
        }

        let text = paste_text.or_else(|| {
            arboard::Clipboard::new()
                .ok()
                .and_then(|mut cb| cb.get_text().ok())
                .filter(|text| !text.is_empty())
        });
        let Some(mut text) = text else {
            return;
        };

        // If converting to JSON fails (or wraps an escaped JSON string), try unescaping and parsing again.
        let needs_unescape = match serde_json::from_str::<Value>(&text) {
            Err(_) => true,
            Ok(Value::String(ref s)) => {
                let trimmed = s.trim();
                (trimmed.starts_with('{') && trimmed.ends_with('}'))
                    || (trimmed.starts_with('[') && trimmed.ends_with(']'))
            }
            Ok(_) => false,
        };
        let editor_has_focus = ctx.memory(|m| m.has_focus(json_editor_id(tab_id)));
        let for_editor_paste = self.edit_mode || self.editor_editing || editor_has_focus;
        if needs_unescape {
            if let Some((_, unescaped)) = try_unescape_json(&text) {
                text = unescaped;
            } else if is_request_candidate(&text) {
                self.start_request_loading(text, for_editor_paste, ctx);
                ctx.input_mut(|i| {
                    i.events.retain(|e| !matches!(e, egui::Event::Paste(_)));
                });
                return;
            }
        }

        if for_editor_paste {
            // Preserve insertion/selection semantics before formatting the document.
            if !text.is_empty() {
                self.paste_into_editor(ctx, &text);
            }
        } else if !text.trim().is_empty() {
            self.editor_editing = false;
            self.replace_document_auto(text, true, ctx);
        }

        ctx.input_mut(|i| {
            i.events.retain(|e| !matches!(e, egui::Event::Paste(_)));
        });
    }

    pub(super) fn handle_folded_copy_cut(&mut self, ctx: &egui::Context) {
        if self.edit_modal.is_some() {
            return;
        }
        let editor_id = json_editor_id(self.id);
        let focused = ctx.memory(|m| m.has_focus(editor_id));
        if !focused && !self.editor_editing {
            return;
        }
        let (copy, cut) = ctx.input(|i| {
            let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            let cut = i.events.iter().any(|e| matches!(e, egui::Event::Cut));
            (copy, cut)
        });
        if !copy && !cut {
            return;
        }
        let Some(mut state) = egui::text_edit::TextEditState::load(ctx, editor_id) else {
            return;
        };
        let Some(range) = state.cursor.char_range() else {
            return;
        };
        let [start, end] = range.sorted();
        let Some(text) = folded_selection_source(
            &self.input,
            &self.editor_map,
            &self.editor_view,
            start.index,
            end.index,
        ) else {
            return;
        };
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            let _ = clipboard.set_text(text);
        }
        ctx.input_mut(|i| {
            i.events
                .retain(|e| !matches!(e, egui::Event::Copy | egui::Event::Cut));
        });
        if cut {
            use egui::TextBuffer as _;
            let char_count = self.editor_view.chars().count();
            let start_idx = start.index.min(char_count);
            let end_idx = end.index.min(char_count);
            self.editor_view.delete_char_range(start_idx..end_idx);
            self.commit_editor_view(false);
            let max = self.editor_view.chars().count();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(start_idx.min(max)),
                )));
            state.store(ctx, editor_id);
        }
    }
}

impl JsonTab {
    fn paste_into_editor(&mut self, ctx: &egui::Context, text: &str) {
        let editor_id = json_editor_id(self.id);
        let mut state = egui::text_edit::TextEditState::load(ctx, editor_id).unwrap_or_default();
        let char_count = self.editor_view.chars().count();
        let range = state
            .cursor
            .char_range()
            .unwrap_or_else(|| egui::text::CCursorRange::one(egui::text::CCursor::new(char_count)));
        let [start, end] = range.sorted();
        let start_idx = start.index.min(char_count);
        let end_idx = end.index.min(char_count);

        use egui::TextBuffer as _;
        self.editor_view.delete_char_range(start_idx..end_idx);
        let mut ccursor = egui::text::CCursor::new(start_idx);
        self.editor_view
            .insert_text_at(&mut ccursor, text, usize::MAX);
        self.commit_editor_view(false);

        let max = self.editor_view.chars().count();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(ccursor.index.min(max)),
            )));
        state.store(ctx, editor_id);
        ctx.memory_mut(|mem| mem.request_focus(editor_id));
        self.editor_editing = true;
    }

    pub(crate) fn set_edit_mode(&mut self, ctx: &egui::Context, on: bool) {
        self.edit_mode = on;
        self.editor_editing = on;
        self.editor_card_rect = egui::Rect::NOTHING;
        let editor_id = json_editor_id(self.id);
        if on {
            ctx.memory_mut(|mem| mem.request_focus(editor_id));
        } else {
            ctx.memory_mut(|mem| mem.surrender_focus(editor_id));
        }
    }

    pub(super) fn sync_editor_editing(&mut self, ctx: &egui::Context) {
        let editor_id = json_editor_id(self.id);
        if ctx.input(|i| i.pointer.primary_clicked()) {
            let inside = ctx.input(|i| {
                i.pointer
                    .interact_pos()
                    .is_some_and(|p| self.editor_card_rect.contains(p))
            });
            if inside {
                self.editor_editing = true;
                ctx.memory_mut(|mem| mem.request_focus(editor_id));
            } else if self.edit_modal.is_none() {
                self.editor_editing = false;
                ctx.memory_mut(|mem| {
                    if mem.has_focus(editor_id) {
                        mem.surrender_focus(editor_id);
                    }
                });
            }
        } else if ctx.memory(|m| m.has_focus(editor_id)) {
            self.editor_editing = true;
        }
    }

    pub(super) fn render_editor_toolbar(&mut self, ui: &mut egui::Ui) -> bool {
        self.toolbar_reshape(ui);
        toolbar_separator(ui);
        self.toolbar_history(ui);
        toolbar_separator(ui);
        self.toolbar_output(ui);
        let compare = btn_compare(ui).clicked();
        toolbar_separator(ui);
        self.toolbar_clear(ui);
        compare
    }

    /// Buttons that rewrite the document's shape.
    /// Focuses the search box and selects its text.
    pub(super) fn focus_search(&mut self, ctx: &egui::Context) {
        let search_id = search_input_id(self.id);
        let editor_id = json_editor_id(self.id);
        ctx.memory_mut(|mem| {
            mem.surrender_focus(editor_id);
            mem.request_focus(search_id);
        });
        self.editor_editing = false;
        let mut state = egui::text_edit::TextEditState::load(ctx, search_id).unwrap_or_default();
        let len = self.search_query.chars().count();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(len),
            )));
        state.store(ctx, search_id);
    }

    /// Original -> A→Z -> Z→A -> original.
    pub(super) fn cycle_sort(&mut self) {
        self.sort_mode = match self.sort_mode {
            SortMode::None => SortMode::Asc,
            SortMode::Asc => SortMode::Desc,
            SortMode::Desc => SortMode::None,
        };
        self.apply_sort();
    }

    pub(super) fn copy_json(&mut self, ctx: &egui::Context) {
        if let Ok(mut cb) = arboard::Clipboard::new() {
            if cb.set_text(self.input.clone()).is_ok() {
                self.copy_notice = Some((
                    tr(ctx, "Copied JSON").to_string(),
                    std::time::Instant::now(),
                ));
                self.copied_full_at = Some(std::time::Instant::now());
                self.copy_notice_in_node = false;
            }
        }
    }

    pub(super) fn copy_minified_with_notice(&mut self, ctx: &egui::Context) {
        if self.copy_minified() {
            self.copy_notice = Some((
                tr(ctx, "Copied minified JSON").to_string(),
                std::time::Instant::now(),
            ));
            self.copied_minified_at = Some(std::time::Instant::now());
            self.copy_notice_in_node = false;
        }
    }

    pub(super) fn toolbar_reshape(&mut self, ui: &mut egui::Ui) {
        if btn_format(ui).clicked() {
            self.format_json(ui.ctx());
        }
        if btn_sort(ui, self.sort_mode).clicked() {
            self.cycle_sort();
        }
        if btn_simplify(ui, self.parsed.is_some()).clicked() {
            self.simplify_json();
        }
    }

    pub(super) fn toolbar_history(&mut self, ui: &mut egui::Ui) {
        if btn_undo(ui, self.can_undo()).clicked() {
            self.undo_edit();
        }
        if btn_redo(ui, self.can_redo()).clicked() {
            self.redo_edit();
        }
    }

    /// Buttons that copy the document out.
    pub(super) fn toolbar_output(&mut self, ui: &mut egui::Ui) {
        let now = std::time::Instant::now();
        let full_rem = self
            .copied_full_at
            .as_ref()
            .map(|t| 1.5 - now.duration_since(*t).as_secs_f32())
            .filter(|r| *r > 0.0);
        let min_rem = self
            .copied_minified_at
            .as_ref()
            .map(|t| 1.5 - now.duration_since(*t).as_secs_f32())
            .filter(|r| *r > 0.0);
        let copied_full = full_rem.is_some();
        let copied_min = min_rem.is_some();
        if let Some(rem) = [full_rem, min_rem].into_iter().flatten().reduce(f32::min) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f32(rem.max(0.05)));
        }
        if btn_copy(ui, copied_full).clicked() {
            self.copy_json(ui.ctx());
        }
        if btn_compress(ui, copied_min).clicked() {
            self.copy_minified_with_notice(ui.ctx());
        }
    }

    pub(super) fn toolbar_clear(&mut self, ui: &mut egui::Ui) {
        if btn_clear(ui).clicked() {
            self.clear_document();
        }
    }

    /// Search pill: icon, query, match count with previous/next, and clear.
    pub(super) fn render_search_box(&mut self, ui: &mut egui::Ui, pill_w: f32, p: UiColors) {
        let search_id = search_input_id(self.id);
        let focused = ui.memory(|mem| mem.has_focus(search_id));
        let (rect, bg_resp) =
            ui.allocate_exact_size(egui::vec2(pill_w, 26.0), egui::Sense::click());
        if bg_resp.clicked() {
            ui.memory_mut(|mem| mem.request_focus(search_id));
        }
        let hovered = ui.rect_contains_pointer(rect);
        let (fill, stroke) = if focused {
            (p.surface, egui::Stroke::new(1.5, p.blue))
        } else if hovered {
            (p.surface, egui::Stroke::new(1.0, p.blue_border))
        } else {
            (p.subtle, egui::Stroke::new(1.0, p.border))
        };
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(13), fill);
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(13),
            stroke,
            egui::StrokeKind::Inside,
        );

        let mut row = ui.new_child(
            egui::UiBuilder::default()
                .max_rect(rect.shrink2(egui::vec2(10.0, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        row.spacing_mut().item_spacing = egui::vec2(5.0, 0.0);

        let (icon_rect, _) = row.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
        draw_lucide_icon(
            row.painter(),
            icon_rect,
            LucideIcon::Search,
            if focused { p.blue } else { p.muted },
        );

        // Consume navigation before TextEdit handles Enter or moves its cursor.
        let (mut prev, mut next) = if focused {
            row.input_mut(|i| {
                let prev = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)
                    || i.consume_key(egui::Modifiers::SHIFT, egui::Key::Enter);
                let next = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
                    || i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
                (prev, next)
            })
        } else {
            (false, false)
        };

        // Size the text field so the trailing controls always fit inside the pill.
        if self.edit_mode {
            self.refresh_editor_hits();
        }
        let (match_count, match_index) = self.search_status();
        let has_query = !self.search_query.is_empty();
        let has_matches = match_count > 0;
        let count_font = egui::FontId::proportional(11.0);
        let count_text = has_query.then(|| {
            if has_matches {
                format!("{}/{}", match_index + 1, match_count)
            } else {
                tr(row.ctx(), "No matches").to_string()
            }
        });
        let gap = row.spacing().item_spacing.x;
        let count_w = count_text.as_ref().map_or(0.0, |t| {
            row.fonts(|f| {
                f.layout_no_wrap(t.clone(), count_font.clone(), p.muted)
                    .size()
                    .x
            }) + gap
        });
        let nav_w = if has_matches { 2.0 * (18.0 + gap) } else { 0.0 };
        let clear_w = if has_query { 18.0 + gap } else { 0.0 };
        let text_w = (row.available_width() - count_w - nav_w - clear_w - gap).max(30.0);

        let search_resp = row.add(
            egui::TextEdit::singleline(&mut self.search_query)
                .id(search_id)
                .hint_text(
                    egui::RichText::new(tr(row.ctx(), "Search keys and values")).color(p.faint),
                )
                .desired_width(text_w)
                .margin(egui::Margin::ZERO)
                .frame(false),
        );
        if search_resp.changed() {
            self.update_search();
        }

        if let Some(text) = count_text {
            row.label(
                egui::RichText::new(text)
                    .font(count_font)
                    .color(if has_matches { p.muted } else { p.danger }),
            );
        }
        if has_matches {
            prev |= mini_icon_button(&mut row, LucideIcon::ChevronUp, "Previous match").clicked();
            next |= mini_icon_button(&mut row, LucideIcon::ChevronDown, "Next match").clicked();
        }
        if has_query && mini_icon_button(&mut row, LucideIcon::X, "Clear search").clicked() {
            self.search_query.clear();
            self.update_search();
            row.memory_mut(|mem| mem.request_focus(search_id));
        }

        if prev {
            self.search_prev();
        } else if next {
            self.search_next();
        }
    }

    /// Edit mode: tints every search match in the editor, marks the current one more
    /// strongly, and returns the current match's rect when it should be scrolled to.
    fn paint_editor_hits(
        &mut self,
        ui: &mut egui::Ui,
        galley: &std::sync::Arc<egui::Galley>,
        text_rect: egui::Rect,
        visible_w: f32,
        max_scroll_x: f32,
    ) -> Option<egui::Rect> {
        self.refresh_editor_hits();
        if self.editor_hits.is_empty() {
            self.reveal_editor_hit = false;
            return None;
        }
        let dark = ui.visuals().dark_mode;
        let (fill, current_fill) = if dark {
            (
                egui::Color32::from_rgba_unmultiplied(250, 204, 21, 50),
                egui::Color32::from_rgba_unmultiplied(249, 115, 22, 120),
            )
        } else {
            (
                egui::Color32::from_rgba_unmultiplied(250, 204, 21, 90),
                egui::Color32::from_rgba_unmultiplied(249, 115, 22, 110),
            )
        };
        let clip = ui.clip_rect();
        let hit_rect = |start: usize, end: usize| {
            let a = galley.pos_from_cursor(&galley.from_ccursor(egui::text::CCursor::new(start)));
            let b = galley.pos_from_cursor(&galley.from_ccursor(egui::text::CCursor::new(end)));
            egui::Rect::from_min_max(
                text_rect.min + a.min.to_vec2(),
                text_rect.min + egui::vec2(b.max.x.max(a.min.x + 2.0), a.max.y),
            )
        };
        // Matches are sorted by position, so skip straight to the visible rows.
        let top_char = galley
            .cursor_from_pos(egui::vec2(0.0, clip.top() - text_rect.top()))
            .ccursor
            .index;
        let first = self.editor_hits.partition_point(|&(_, end)| end < top_char);
        for (i, &(start, end)) in self.editor_hits.iter().enumerate().skip(first) {
            let rect = hit_rect(start, end);
            if rect.top() > clip.bottom() {
                break;
            }
            let color = if i == self.editor_hit_index {
                current_fill
            } else {
                fill
            };
            ui.painter()
                .rect_filled(rect.expand2(egui::vec2(1.0, 0.0)), 3.0, color);
        }
        if std::mem::take(&mut self.reveal_editor_hit) {
            let (start, end) = self.editor_hits[self.editor_hit_index];
            let rect = hit_rect(start, end);
            // Horizontal offset is ours to drive; the vertical area scrolls itself.
            let x = rect.left() - text_rect.left();
            if x < self.editor_scroll_x || x + rect.width() > self.editor_scroll_x + visible_w {
                self.editor_scroll_x = (x - visible_w * 0.3).clamp(0.0, max_scroll_x.max(0.0));
            }
            ui.ctx().request_repaint();
            return Some(rect);
        }
        None
    }

    pub(super) fn render_editor_card(
        &mut self,
        ui: &mut egui::Ui,
        card_rect: egui::Rect,
        colors: ThemeColors,
        diff: Option<(&[usize], egui::Color32)>,
    ) {
        let p = colors.ui;
        ui.set_clip_rect(ui.clip_rect().intersect(card_rect));
        self.editor_card_rect = card_rect;
        if self.editor_map.is_empty() {
            self.rebuild_editor_view();
        }
        self.poll_request_loading(ui.ctx());
        self.poll_pending_parse(ui.ctx());
        let card_frame = egui::Frame::default().inner_margin(egui::Margin::symmetric(4, 0));

        card_frame.show(ui, |ui| {
            // Digits follow the source, so folding does not make the gutter jump.
            let source_line_count = self.editor_map.last().map_or(1, |l| l.source_end + 1);
            let digits = source_line_count.to_string().len().max(2);
            let fold_w = 16.0;

            // Relaxed line height (19.5pt) and letter spacing (0.15pt).
            // Use the galley's pixel-rounded row step so the gutter does not drift
            // away from the text as the document gets long.
            let requested_line_h = 19.5;
            let font_id = egui::FontId::monospace(13.0);
            let line_height_val = editor_row_height(ui, &font_id, requested_line_h);

            let digit_w = ui.fonts(|f| f.glyph_width(&font_id, '0')).max(7.2);

            let measured_content_w = std::rc::Rc::new(std::cell::Cell::new(None));
            let last_galley = std::rc::Rc::new(std::cell::RefCell::new(None));
            let galley_cache =
                std::rc::Rc::new(std::cell::RefCell::new(self.editor_galley_cache.take()));
            let mcw = measured_content_w.clone();
            let lg = last_galley.clone();
            let gc = galley_cache.clone();
            let layout_font_id = font_id.clone();
            let glyph_width = digit_w;
            let tab_revision = self.revision;
            let tab_fold_version = self.fold_version;
            let mut code_layouter = move |ui: &egui::Ui, text: &str, _wrap_width: f32| {
                // TextEdit calls this every frame; O(1) revision/fold_version/len check avoids
                // O(N) full-string comparisons and duplicate text allocations on large documents.
                let pixels_per_point = ui.ctx().pixels_per_point();
                let mut cache = gc.borrow_mut();
                let hit = cache.as_ref().is_some_and(|c: &EditorGalleyCache| {
                    c.revision == tab_revision
                        && c.fold_version == tab_fold_version
                        && c.text_len == text.len()
                        && c.colors == colors
                        && c.line_height == line_height_val
                        && c.glyph_width == glyph_width
                        && c.pixels_per_point == pixels_per_point
                });
                if !hit {
                    let job = highlight_json(text, layout_font_id.clone(), line_height_val, colors);
                    *cache = Some(EditorGalleyCache {
                        revision: tab_revision,
                        fold_version: tab_fold_version,
                        text_len: text.len(),
                        colors,
                        line_height: line_height_val,
                        glyph_width,
                        pixels_per_point,
                        galley: ui.fonts(|f| f.layout_job(job)),
                    });
                }
                let galley = cache.as_ref().unwrap().galley.clone();
                mcw.set(Some(galley.rect.width()));
                *lg.borrow_mut() = Some(galley.clone());
                galley
            };

            let gutter_width = (digits as f32 * digit_w + 12.0).max(28.0);
            let visible_editor_w = (card_rect.width() - gutter_width - fold_w - 22.0).max(100.0);
            let folded_now = self.editor_folds.clone();

            // Content width: use the measured width once known; estimate only on the first
            // frame, since scanning a large document every frame is slow.
            let approx_char_w = digit_w;
            let approx_w = if self.editor_content_width > 0.0 {
                0.0
            } else {
                self.editor_view
                    .lines()
                    .map(|l| {
                        let mut w = 0.0;
                        for c in l.chars() {
                            w += if c.is_ascii() {
                                approx_char_w
                            } else {
                                approx_char_w * 1.8
                            };
                        }
                        w
                    })
                    .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
                    .unwrap_or(0.0)
            };
            let content_w = self.editor_content_width.max(approx_w);
            let max_content_w = if content_w > 0.0 {
                content_w + 30.0
            } else {
                visible_editor_w
            };
            let text_exceeds_width = max_content_w > visible_editor_w + 4.0;
            let max_scroll_x = if text_exceeds_width {
                max_content_w - visible_editor_w
            } else {
                0.0
            };

            let (manual_scroll_x, is_over_editor) = read_horiz_wheel(ui, card_rect);

            let do_reset = self.reset_editor_scroll;
            if do_reset || !text_exceeds_width {
                self.editor_scroll_x = 0.0;
                self.reset_editor_scroll = false;
            } else if is_over_editor && manual_scroll_x != 0.0 {
                self.editor_scroll_x =
                    (self.editor_scroll_x - manual_scroll_x).clamp(0.0, max_scroll_x);
            } else {
                self.editor_scroll_x = self.editor_scroll_x.clamp(0.0, max_scroll_x);
            }

            let editor_scroll_id = self.id;
            // Keep the full horizontal track inside the clipped pane.
            let scrollbar_h = if text_exceeds_width {
                10.0 + ui.spacing().item_spacing.y
            } else {
                0.0
            };
            let error_bar_h = if self.parse_error.is_some() && !self.input.trim().is_empty() {
                36.0
            } else {
                0.0
            };
            let available_h = ui.available_height();
            let sa_h = (available_h - scrollbar_h - error_bar_h).max(30.0);

            let mut vert_sa = egui::ScrollArea::vertical()
                .id_salt(("editor_vert_scroll", editor_scroll_id))
                .drag_to_scroll(false)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .auto_shrink([false; 2])
                .max_height(sa_h);

            let sync_scroll = std::mem::take(&mut self.editor_sync_scroll);
            if do_reset {
                vert_sa = vert_sa.vertical_scroll_offset(0.0);
            } else if sync_scroll != 0.0 {
                // ScrollArea clamps the offset to the content height.
                vert_sa = vert_sa.vertical_scroll_offset(self.editor_scroll_y - sync_scroll);
            }

            // A search match to center. The request must be made outside the inner
            // horizontal area, which would otherwise swallow the vertical part of it.
            let mut reveal_rect: Option<egui::Rect> = None;
            let vert_out = vert_sa.show(ui, |ui| {
                if let Some((lines, color)) = diff {
                    // Glyphs sit at the top of each row with the extra line spacing
                    // below them, so shift the bars up to center them on the text.
                    let font_h = ui.fonts(|f| f.row_height(&font_id));
                    let top = ui.cursor().top() - ((line_height_val - font_h) * 0.5).max(0.0);
                    // Only paint visible rows, including folded rows that contain a change.
                    let first = ((ui.clip_rect().top() - top) / line_height_val)
                        .floor()
                        .max(0.0) as usize;
                    let end = (((ui.clip_rect().bottom() - top) / line_height_val)
                        .ceil()
                        .max(0.0) as usize)
                        .min(self.editor_map.len());
                    for row in first..end {
                        let line = self.editor_map[row];
                        let rect = egui::Rect::from_min_size(
                            egui::pos2(card_rect.left() + 8.0, top + row as f32 * line_height_val),
                            egui::vec2(card_rect.width() - 16.0, line_height_val),
                        );
                        let at = lines.partition_point(|&changed| changed < line.source_start);
                        if lines
                            .get(at)
                            .is_some_and(|&changed| changed <= line.source_end)
                        {
                            ui.painter()
                                .rect_filled(rect, egui::CornerRadius::ZERO, color);
                        }
                    }
                }
                if let Some(err) = &self.parse_error {
                    if err.line > 0 && !self.input.trim().is_empty() {
                        let err_line_idx = err.line - 1;
                        let font_h = ui.fonts(|f| f.row_height(&font_id));
                        let top = ui.cursor().top() - ((line_height_val - font_h) * 0.5).max(0.0);
                        if let Some(row_idx) = self.editor_map.iter().position(|l| {
                            l.source_start <= err_line_idx && err_line_idx <= l.source_end
                        }) {
                            let err_rect = egui::Rect::from_min_size(
                                egui::pos2(
                                    card_rect.left() + 4.0,
                                    top + row_idx as f32 * line_height_val,
                                ),
                                egui::vec2(card_rect.width() - 8.0, line_height_val),
                            );
                            let err_bg = if ui.visuals().dark_mode {
                                egui::Color32::from_rgba_unmultiplied(239, 68, 68, 35)
                            } else {
                                egui::Color32::from_rgba_unmultiplied(239, 68, 68, 25)
                            };
                            ui.painter()
                                .rect_filled(err_rect, egui::CornerRadius::same(3), err_bg);
                        }
                    }
                }
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);

                    // Only rows inside the viewport get fold arrows and line numbers;
                    // building widgets for every row froze the app on large documents.
                    let visible_lines = self.editor_map.len().max(1);
                    let clip = ui.clip_rect();
                    let row_count = self.editor_map.len();
                    let visible_rows = move |top: f32| {
                        let first =
                            ((clip.top() - top) / line_height_val).floor().max(0.0) as usize;
                        let end = (((clip.bottom() - top) / line_height_val).ceil().max(0.0)
                            as usize)
                            .min(row_count);
                        first..end.max(first)
                    };

                    let number_galley = |ui: &egui::Ui, n: usize| {
                        let mut job = egui::text::LayoutJob::single_section(
                            format!("{:>width$}", n, width = digits),
                            egui::TextFormat {
                                font_id: font_id.clone(),
                                color: p.muted,
                                line_height: Some(line_height_val),
                                ..Default::default()
                            },
                        );
                        job.wrap.max_width = f32::INFINITY;
                        ui.painter().layout_job(job)
                    };
                    // Every number is padded to the same width, so one sample sizes the column.
                    let numbers_w = number_galley(ui, 1).size().x;
                    let gutter_h = visible_lines as f32 * line_height_val;
                    ui.allocate_ui_with_layout(
                        egui::vec2(gutter_width, gutter_h),
                        egui::Layout::top_down(egui::Align::RIGHT),
                        |ui| {
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(numbers_w, gutter_h),
                                egui::Sense::hover(),
                            );
                            for row in visible_rows(rect.top()) {
                                let line = self.editor_map[row];
                                let is_err_line = self.parse_error.as_ref().is_some_and(|e| {
                                    e.line == line.source_start + 1 && !self.input.trim().is_empty()
                                });
                                let galley = if is_err_line {
                                    let mut job = egui::text::LayoutJob::single_section(
                                        format!(
                                            "{:>width$}",
                                            line.source_start + 1,
                                            width = digits
                                        ),
                                        egui::TextFormat {
                                            font_id: font_id.clone(),
                                            color: p.danger,
                                            line_height: Some(line_height_val),
                                            ..Default::default()
                                        },
                                    );
                                    job.wrap.max_width = f32::INFINITY;
                                    ui.painter().layout_job(job)
                                } else {
                                    number_galley(ui, line.source_start + 1)
                                };
                                let pos = egui::pos2(
                                    rect.right() - galley.size().x,
                                    rect.top() + row as f32 * line_height_val,
                                );
                                let color = if is_err_line { p.danger } else { p.muted };
                                ui.painter().galley(pos, galley, color);
                            }
                        },
                    );

                    let mut clicked_fold = None;
                    let (fold_rect, _) =
                        ui.allocate_exact_size(egui::vec2(fold_w, gutter_h), egui::Sense::hover());
                    for row in visible_rows(fold_rect.top()) {
                        let start = self.editor_map[row].source_start;
                        if !self.editor_fold_starts.contains(&start) {
                            continue;
                        }
                        let rect = egui::Rect::from_min_size(
                            egui::pos2(
                                fold_rect.left(),
                                fold_rect.top() + row as f32 * line_height_val,
                            ),
                            egui::vec2(fold_w, line_height_val),
                        );
                        let resp = ui.interact(
                            rect,
                            egui::Id::new(("editor_fold", editor_scroll_id, start)),
                            egui::Sense::click(),
                        );
                        let collapsed = folded_now.contains(&start);
                        let color = if resp.hovered() { p.strong } else { p.faint };
                        draw_fold_chevron(ui.painter(), rect.center(), collapsed, color);
                        let tip = if collapsed {
                            tr(ui.ctx(), "Expand")
                        } else {
                            tr(ui.ctx(), "Collapse")
                        };
                        if resp.clicked() {
                            clicked_fold = Some(start);
                        }
                        resp.on_hover_text(tip)
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                    if let Some(start) = clicked_fold {
                        self.toggle_editor_fold(start);
                    }

                    let sep_x = ui.cursor().min.x - 1.0;
                    let sep_h = (visible_lines as f32 * line_height_val).max(card_rect.height());
                    ui.painter().vline(
                        sep_x,
                        ui.cursor().min.y..=ui.cursor().min.y + sep_h,
                        egui::Stroke::new(1.0, p.border),
                    );

                    let horiz_offset = self.editor_scroll_x;
                    egui::ScrollArea::horizontal()
                        .id_salt(("editor_horiz_scroll", editor_scroll_id))
                        .horizontal_scroll_offset(horiz_offset)
                        .drag_to_scroll(false)
                        .enable_scrolling(false)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .auto_shrink([false, true])
                        .show(ui, |ui: &mut egui::Ui| {
                            ui.visuals_mut().text_cursor.stroke = egui::Stroke::NONE;

                            let min_rows = ((card_rect.height() / line_height_val).ceil() as usize)
                                .clamp(6, 200);
                            let editor_id = json_editor_id(editor_scroll_id);
                            let text_edit = egui::TextEdit::multiline(&mut self.editor_view)
                                .id(editor_id)
                                .layouter(&mut code_layouter)
                                .desired_width(max_content_w.max(visible_editor_w))
                                .desired_rows(min_rows)
                                .margin(egui::Margin::ZERO)
                                .frame(false)
                                .code_editor();

                            let resp = ui.add(text_edit);
                            if self.edit_mode {
                                if let Some(galley) = last_galley.borrow().clone() {
                                    reveal_rect = self.paint_editor_hits(
                                        ui,
                                        &galley,
                                        resp.rect,
                                        visible_editor_w,
                                        max_scroll_x,
                                    );
                                }
                            }
                            if resp.has_focus() || resp.clicked() || resp.dragged() {
                                self.editor_editing = true;
                            }
                            if resp.changed() {
                                self.commit_editor_view(false);
                            }

                            let now = ui.input(|i| i.time);
                            if resp.changed()
                                || resp.clicked()
                                || resp.dragged()
                                || (resp.has_focus() && ui.input(|i| !i.events.is_empty()))
                            {
                                self.editor_last_interaction = now;
                            }

                            // Custom refined editor cursor: reduced height (13.5px) and softer/lighter blue
                            let has_focus = ui.memory(|m| m.has_focus(editor_id));
                            let is_window_focused = ui.input(|i| i.focused);
                            if has_focus && is_window_focused {
                                let state_opt =
                                    egui::text_edit::TextEditState::load(ui.ctx(), editor_id);
                                let galley_opt = last_galley.borrow().clone();
                                if let (Some(state), Some(galley)) = (state_opt, galley_opt) {
                                    if let Some(cursor_range) = state.cursor.range(&galley) {
                                        let time_since_interaction =
                                            now - self.editor_last_interaction;
                                        let on_duration = 0.55_f32;
                                        let off_duration = 0.45_f32;
                                        let total = on_duration + off_duration;
                                        let time_in_cycle =
                                            (time_since_interaction % (total as f64)) as f32;
                                        let visible = time_in_cycle < on_duration;
                                        let wake_in = if visible {
                                            on_duration - time_in_cycle
                                        } else {
                                            total - time_in_cycle
                                        };
                                        ui.ctx().request_repaint_after_secs(wake_in);

                                        if visible {
                                            let cursor = cursor_range.primary;
                                            let cursor_pos = galley.pos_from_cursor(&cursor);
                                            let row_idx = cursor.rcursor.row;
                                            let baseline = galley
                                                .rows
                                                .get(row_idx)
                                                .and_then(|r| r.glyphs.first().map(|g| g.pos.y))
                                                .unwrap_or(cursor_pos.min.y + 13.0);
                                            let text_center_y = baseline - 5.0;

                                            let center_x = resp.rect.min.x + cursor_pos.min.x;
                                            let center_y = resp.rect.min.y + text_center_y;
                                            let cursor_rect = egui::Rect::from_center_size(
                                                egui::pos2(center_x, center_y),
                                                egui::vec2(1.2, 14.0),
                                            );
                                            ui.painter().rect_filled(
                                                cursor_rect,
                                                egui::CornerRadius::same(1),
                                                p.blue,
                                            );
                                        }
                                    }
                                }
                            }

                            if resp.double_clicked() {
                                let pointer_pos = ui.input(|i| i.pointer.interact_pos());
                                let galley_opt = last_galley.borrow().clone();
                                let char_idx = if let (Some(galley), Some(pos)) =
                                    (&galley_opt, pointer_pos)
                                {
                                    let rel_pos = pos - resp.rect.min;
                                    galley.cursor_from_pos(rel_pos).ccursor.index
                                } else {
                                    let state =
                                        egui::text_edit::TextEditState::load(ui.ctx(), editor_id);
                                    state
                                        .and_then(|s| s.cursor.char_range())
                                        .map(|r| r.primary.index)
                                        .unwrap_or(0)
                                };

                                let (sel_start, sel_end) =
                                    find_double_click_selection(&self.editor_view, char_idx);

                                let mut state =
                                    egui::text_edit::TextEditState::load(ui.ctx(), editor_id)
                                        .unwrap_or_default();
                                if let Some(galley) = &galley_opt {
                                    state.cursor.set_range(Some(
                                        egui::text_selection::CursorRange {
                                            primary: galley
                                                .from_ccursor(egui::text::CCursor::new(sel_end)),
                                            secondary: galley
                                                .from_ccursor(egui::text::CCursor::new(sel_start)),
                                        },
                                    ));
                                } else {
                                    state.cursor.set_char_range(Some(
                                        egui::text::CCursorRange::two(
                                            egui::text::CCursor::new(sel_start),
                                            egui::text::CCursor::new(sel_end),
                                        ),
                                    ));
                                }
                                state.store(ui.ctx(), editor_id);
                                ui.ctx().request_repaint();
                            }
                        });
                });
                if let Some(rect) = reveal_rect {
                    ui.scroll_to_rect(rect, Some(egui::Align::Center));
                }
            });
            self.editor_scroll_y = vert_out.state.offset.y;
            self.editor_scroll_max_y =
                (vert_out.content_size.y - vert_out.inner_rect.height()).max(0.0);

            if let Some(w) = measured_content_w.get() {
                self.editor_content_width = w;
            }
            self.editor_galley_cache = galley_cache.borrow_mut().take();

            if text_exceeds_width {
                draw_horiz_scrollbar(
                    ui,
                    &mut self.editor_scroll_x,
                    visible_editor_w,
                    max_content_w,
                    fold_w + gutter_width + 8.0,
                    p,
                );
            }

            self.render_syntax_error_bar(ui, line_height_val, sa_h, p);
        });

        self.render_loading_overlay(ui, card_rect, p);
    }

    fn render_syntax_error_bar(
        &mut self,
        ui: &mut egui::Ui,
        line_height_val: f32,
        sa_h: f32,
        p: UiColors,
    ) {
        let Some(err) = self.parse_error.clone() else {
            return;
        };
        if self.input.trim().is_empty() {
            return;
        }
        ui.add_space(3.0);
        let (bar_rect, bar_resp) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::click());
        let bar_bg = if ui.visuals().dark_mode {
            egui::Color32::from_rgba_unmultiplied(239, 68, 68, 24)
        } else {
            egui::Color32::from_rgba_unmultiplied(254, 242, 242, 255)
        };
        ui.painter()
            .rect_filled(bar_rect, egui::CornerRadius::same(6), bar_bg);
        ui.painter().rect_stroke(
            bar_rect,
            egui::CornerRadius::same(6),
            egui::Stroke::new(1.0, p.danger_border),
            egui::StrokeKind::Inside,
        );

        let mut bar_ui = ui.new_child(
            egui::UiBuilder::default()
                .max_rect(bar_rect.shrink2(egui::vec2(8.0, 2.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        bar_ui.spacing_mut().item_spacing.x = 6.0;
        bar_ui.label(egui::RichText::new("⚠").size(13.0).strong().color(p.danger));
        bar_ui.label(
            egui::RichText::new(tr(bar_ui.ctx(), "Syntax Error"))
                .size(12.0)
                .strong()
                .color(p.danger),
        );

        let pill_resp = bar_ui
            .add(
                egui::Button::new(
                    egui::RichText::new(format!("Ln {}, Col {}", err.line, err.column))
                        .size(11.0)
                        .monospace()
                        .color(p.danger),
                )
                .fill(p.subtle)
                .stroke(egui::Stroke::new(1.0, p.danger_border))
                .corner_radius(egui::CornerRadius::same(4)),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tr(bar_ui.ctx(), "Click to jump to error"));

        if pill_resp.clicked() || bar_resp.clicked() {
            let target_line = err.line.saturating_sub(1);
            let row_idx = self
                .editor_map
                .iter()
                .position(|l| l.source_start <= target_line && target_line <= l.source_end)
                .unwrap_or(target_line);
            let exact_line = self
                .editor_map
                .get(row_idx)
                .is_some_and(|l| l.source_start == target_line);
            let mut char_idx = 0;
            for (i, line_str) in self.editor_view.lines().enumerate() {
                if i == row_idx {
                    if exact_line {
                        char_idx += err.column.saturating_sub(1).min(line_str.chars().count());
                    }
                    break;
                }
                char_idx += line_str.chars().count() + 1;
            }
            let editor_id = json_editor_id(self.id);
            let mut state =
                egui::text_edit::TextEditState::load(ui.ctx(), editor_id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(char_idx),
                )));
            state.store(ui.ctx(), editor_id);
            ui.ctx().memory_mut(|mem| mem.request_focus(editor_id));
            self.editor_editing = true;
            let desired_scroll_y = (row_idx as f32 * line_height_val - sa_h * 0.4).max(0.0);
            self.editor_sync_scroll = self.editor_scroll_y - desired_scroll_y;
            ui.ctx().request_repaint();
        }

        bar_ui.label(
            egui::RichText::new(&err.message)
                .size(11.5)
                .monospace()
                .color(p.strong),
        );

        let snippet_opt = extract_snippet(&self.input, err.line, err.column);
        bar_resp.on_hover_ui(|ui| {
            ui.set_max_width(450.0);
            ui.label(
                egui::RichText::new(&err.message)
                    .size(12.0)
                    .strong()
                    .color(p.danger),
            );
            if let Some(snippet) = &snippet_opt {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(snippet)
                        .size(11.0)
                        .monospace()
                        .color(p.text),
                );
            }
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(tr(ui.ctx(), "Click to jump to error"))
                    .size(11.0)
                    .color(p.faint),
            );
        });
    }

    fn render_loading_overlay(&mut self, ui: &mut egui::Ui, card_rect: egui::Rect, p: UiColors) {
        let (title, subtitle, esc_cancels_request) = if let Some(loading) = &self.request_loading {
            let target = if loading.target_url.chars().count() > 34 {
                format!(
                    "{}...",
                    loading.target_url.chars().take(31).collect::<String>()
                )
            } else {
                loading.target_url.clone()
            };
            (tr(ui.ctx(), "Loading JSON from request..."), target, true)
        } else if let Some(pending) = &self.pending_parse {
            let mb = pending.byte_len as f64 / (1024.0 * 1024.0);
            (
                tr(ui.ctx(), "Parsing large JSON..."),
                format!("{mb:.1} MB"),
                false,
            )
        } else {
            return;
        };

        let dark = ui.visuals().dark_mode;
        ui.painter().rect_filled(
            card_rect,
            egui::CornerRadius::ZERO,
            egui::Color32::from_black_alpha(if dark { 120 } else { 40 }),
        );
        let overlay_rect =
            egui::Rect::from_center_size(card_rect.center(), egui::vec2(280.0, 110.0));
        let card_frame = egui::Frame::default()
            .fill(p.surface)
            .stroke(egui::Stroke::new(1.0, p.border))
            .corner_radius(egui::CornerRadius::same(10))
            .shadow(egui::epaint::Shadow {
                offset: [0, 8],
                blur: 20,
                spread: 0,
                color: egui::Color32::from_black_alpha(if dark { 80 } else { 30 }),
            })
            .inner_margin(egui::Margin::symmetric(20, 16));

        ui.allocate_new_ui(egui::UiBuilder::default().max_rect(overlay_rect), |ui| {
            card_frame.show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add(egui::Spinner::new().size(22.0));
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(title)
                            .size(13.0)
                            .strong()
                            .color(p.strong),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new(subtitle)
                            .size(11.0)
                            .monospace()
                            .color(p.muted),
                    );
                });
            });
        });

        if esc_cancels_request && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.request_loading = None;
        }
    }

    pub(super) fn poll_request_loading(&mut self, ctx: &egui::Context) {
        let Some(loading) = &self.request_loading else {
            return;
        };

        match loading.receiver.try_recv() {
            Ok(Ok(json_str)) => {
                let for_paste = loading.for_editor_paste;
                self.request_loading = None;
                if for_paste {
                    self.paste_into_editor(ctx, &json_str);
                } else {
                    self.replace_document_auto(json_str, true, ctx);
                }
            }
            Ok(Err(_)) => {
                let raw = loading.raw_text.clone();
                let for_paste = loading.for_editor_paste;
                self.request_loading = None;
                if for_paste {
                    self.paste_into_editor(ctx, &raw);
                } else {
                    self.replace_document_auto(raw, true, ctx);
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.request_loading = None;
            }
        }
    }
}

pub(super) fn read_horiz_wheel(ui: &egui::Ui, card_rect: egui::Rect) -> (f32, bool) {
    ui.input(|i| {
        let over = i.pointer.hover_pos().is_some_and(|p| card_rect.contains(p));
        let mut dx = 0.0;
        if over {
            for event in &i.events {
                if let egui::Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                } = event
                {
                    match unit {
                        egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => {
                            let factor = if *unit == egui::MouseWheelUnit::Line {
                                40.0
                            } else {
                                200.0
                            };
                            dx += if modifiers.shift {
                                (delta.x + delta.y) * factor
                            } else {
                                delta.x * factor
                            };
                        }
                        egui::MouseWheelUnit::Point => {
                            if modifiers.shift {
                                dx += delta.x + delta.y;
                            }
                        }
                    }
                }
            }
        }
        (dx, over)
    })
}

/// Draws a custom slim horizontal scrollbar shared by the editor and tree panes.
pub(super) fn draw_horiz_scrollbar(
    ui: &mut egui::Ui,
    scroll_x: &mut f32,
    visible_w: f32,
    content_w: f32,
    left_inset: f32,
    p: UiColors,
) {
    ui.add_space(2.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        if left_inset > 0.0 {
            ui.add_space(left_inset);
        }
        let track_w = (ui.available_width() - 4.0).max(20.0);
        let (track_rect, scroll_resp) =
            ui.allocate_exact_size(egui::vec2(track_w, 8.0), egui::Sense::click_and_drag());
        let scroll_resp = scroll_resp.on_hover_cursor(egui::CursorIcon::Default);

        let max_scroll_x = (content_w - visible_w).max(1.0);
        let thumb_w = ((visible_w / content_w) * track_w).clamp(24.0, track_w);
        let scrollable_track = (track_w - thumb_w).max(1.0);

        if scroll_resp.dragged() {
            let delta_scroll = scroll_resp.drag_delta().x * (max_scroll_x / scrollable_track);
            *scroll_x = (*scroll_x + delta_scroll).clamp(0.0, max_scroll_x);
        } else if scroll_resp.clicked() {
            if let Some(pos) = scroll_resp.interact_pointer_pos() {
                let target_ratio =
                    ((pos.x - track_rect.min.x - thumb_w * 0.5) / scrollable_track).clamp(0.0, 1.0);
                *scroll_x = (target_ratio * max_scroll_x).clamp(0.0, max_scroll_x);
            }
        }

        let scroll_ratio = (*scroll_x / max_scroll_x).clamp(0.0, 1.0);
        let thumb_x = track_rect.min.x + scroll_ratio * scrollable_track;
        let thumb_rect = egui::Rect::from_min_size(
            egui::pos2(thumb_x, track_rect.min.y + 1.0),
            egui::vec2(thumb_w, track_rect.height() - 2.0),
        );

        ui.painter()
            .rect_filled(track_rect, egui::CornerRadius::same(4), p.subtle);
        let thumb_color = if scroll_resp.is_pointer_button_down_on() {
            p.strong
        } else if scroll_resp.hovered() {
            p.muted
        } else {
            p.border
        };
        ui.painter()
            .rect_filled(thumb_rect, egui::CornerRadius::same(3), thumb_color);
    });
}

pub(super) fn editor_row_height(ui: &egui::Ui, font_id: &egui::FontId, requested: f32) -> f32 {
    ui.fonts(|fonts| {
        let mut job = egui::text::LayoutJob {
            break_on_newline: true,
            ..Default::default()
        };
        job.wrap.max_width = f32::INFINITY;
        job.append(
            "0\n0",
            0.0,
            egui::TextFormat {
                font_id: font_id.clone(),
                line_height: Some(requested),
                extra_letter_spacing: 0.15,
                ..Default::default()
            },
        );
        let galley = fonts.layout_job(job);
        if galley.rows.len() >= 2 {
            galley.rows[1].rect.min.y - galley.rows[0].rect.min.y
        } else {
            galley
                .rows
                .first()
                .map(|row| row.rect.height())
                .unwrap_or(requested)
        }
    })
}

/// Computes the selection range when double-clicking text in the editor.
/// Prioritizes selecting the content inside quotes (without the quotes),
/// never spans across line boundaries, and handles numbers/identifiers cleanly.
fn find_double_click_selection(text: &str, click_char_idx: usize) -> (usize, usize) {
    let mut line_start_char_idx = 0;
    let mut line_start_byte_idx = 0;
    let mut line_end_byte_idx = text.len();

    for (current_char_idx, (b_idx, c)) in text.char_indices().enumerate() {
        // A cursor at the newline still belongs to the line before it.
        if current_char_idx < click_char_idx && c == '\n' {
            line_start_char_idx = current_char_idx + 1;
            line_start_byte_idx = b_idx + 1;
        }
        if current_char_idx >= click_char_idx && (c == '\n' || c == '\r') {
            line_end_byte_idx = b_idx;
            break;
        }
    }

    let line = &text[line_start_byte_idx..line_end_byte_idx];
    let line_chars: Vec<char> = line.chars().collect();
    if line_chars.is_empty() {
        return (line_start_char_idx, line_start_char_idx);
    }

    let local_click = (click_char_idx.saturating_sub(line_start_char_idx)).min(line_chars.len());

    // Scan for quoted strings on this line
    let mut quotes = Vec::new();
    let mut i = 0;
    while i < line_chars.len() {
        if line_chars[i] == '"' {
            let open_q = i;
            let mut close_q = None;
            let mut j = i + 1;
            while j < line_chars.len() {
                if line_chars[j] == '\\' {
                    j += 2;
                    continue;
                }
                if line_chars[j] == '"' {
                    close_q = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(c) = close_q {
                quotes.push((open_q, c));
                i = c + 1;
            } else {
                quotes.push((open_q, line_chars.len()));
                break;
            }
        } else {
            i += 1;
        }
    }

    // Check if the click falls within or right on the quotes of a quoted string
    for (open_q, close_q) in quotes {
        if local_click >= open_q && local_click <= close_q {
            let sel_s = open_q + 1;
            let sel_e = close_q;
            if sel_s > sel_e {
                // Empty string: "" -> cursor between quotes
                return (
                    line_start_char_idx + open_q + 1,
                    line_start_char_idx + open_q + 1,
                );
            }
            return (line_start_char_idx + sel_s, line_start_char_idx + sel_e);
        }
        if local_click == close_q + 1 {
            let next_char = line_chars.get(local_click).copied();
            if next_char.is_none() || next_char == Some(' ') || next_char == Some('\t') {
                let sel_s = open_q + 1;
                let sel_e = close_q;
                if sel_s > sel_e {
                    return (
                        line_start_char_idx + open_q + 1,
                        line_start_char_idx + open_q + 1,
                    );
                }
                return (line_start_char_idx + sel_s, line_start_char_idx + sel_e);
            }
        }
    }

    // Outside quotes: select number, identifier/word, or single punctuation on this line
    let c_idx = local_click.min(line_chars.len().saturating_sub(1));
    let c = line_chars[c_idx];
    if c.is_ascii_digit()
        || (c == '-' && c_idx + 1 < line_chars.len() && line_chars[c_idx + 1].is_ascii_digit())
    {
        let mut s = c_idx;
        while s > 0
            && (line_chars[s - 1].is_ascii_digit()
                || matches!(line_chars[s - 1], '.' | '-' | '+' | 'e' | 'E'))
        {
            s -= 1;
        }
        let mut e = c_idx + 1;
        while e < line_chars.len()
            && (line_chars[e].is_ascii_digit()
                || matches!(line_chars[e], '.' | '-' | '+' | 'e' | 'E'))
        {
            e += 1;
        }
        (line_start_char_idx + s, line_start_char_idx + e)
    } else if c.is_alphanumeric()
        || c == '_'
        || (!c.is_ascii() && !c.is_whitespace() && !c.is_control())
    {
        let mut s = c_idx;
        while s > 0
            && (line_chars[s - 1].is_alphanumeric()
                || line_chars[s - 1] == '_'
                || (!line_chars[s - 1].is_ascii()
                    && !line_chars[s - 1].is_whitespace()
                    && !line_chars[s - 1].is_control()))
        {
            s -= 1;
        }
        let mut e = c_idx + 1;
        while e < line_chars.len()
            && (line_chars[e].is_alphanumeric()
                || line_chars[e] == '_'
                || (!line_chars[e].is_ascii()
                    && !line_chars[e].is_whitespace()
                    && !line_chars[e].is_control()))
        {
            e += 1;
        }
        (line_start_char_idx + s, line_start_char_idx + e)
    } else if c.is_whitespace() {
        let mut s = c_idx;
        while s > 0 && line_chars[s - 1].is_whitespace() {
            s -= 1;
        }
        let mut e = c_idx + 1;
        while e < line_chars.len() && line_chars[e].is_whitespace() {
            e += 1;
        }
        (line_start_char_idx + s, line_start_char_idx + e)
    } else {
        (
            line_start_char_idx + c_idx,
            line_start_char_idx + (c_idx + 1).min(line_chars.len()),
        )
    }
}

pub(super) fn extract_snippet(input: &str, err_line: usize, err_col: usize) -> Option<String> {
    if err_line == 0 {
        return None;
    }
    let lines: Vec<&str> = input.lines().collect();
    if lines.is_empty() {
        return None;
    }
    let target_idx = err_line.saturating_sub(1);
    if target_idx >= lines.len() {
        return None;
    }

    let start_idx = target_idx.saturating_sub(1);
    let end_idx = (target_idx + 1).min(lines.len() - 1);
    let width = (end_idx + 1).to_string().len().max(2);

    let mut out = String::new();
    for (i, &line_content) in lines.iter().enumerate().take(end_idx + 1).skip(start_idx) {
        let is_err = i == target_idx;
        let mark = if is_err { ">" } else { " " };
        out.push_str(&format!("{mark} {:>width$} | {line_content}\n", i + 1));
        if is_err {
            let col_offset = err_col.saturating_sub(1);
            let leading_chars = line_content.chars().take(col_offset);
            let mut indent_len = 0;
            for ch in leading_chars {
                if ch == '\t' {
                    indent_len += 4;
                } else if ch.is_ascii() {
                    indent_len += 1;
                } else {
                    indent_len += 2;
                }
            }
            let pointer_indent = " ".repeat(width + 4 + indent_len);
            out.push_str(&format!("{pointer_indent}^\n"));
        }
    }
    if out.ends_with('\n') {
        out.pop();
    }
    Some(out)
}
