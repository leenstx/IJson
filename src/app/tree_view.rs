use eframe::egui;
use serde_json::Value;
use std::collections::HashSet;

use crate::i18n::tr;
use crate::icons::{draw_lucide_icon, LucideIcon};
use crate::model::{
    collapse_beyond_depth, collect_all_expandable_paths, is_path_descendant, value_at_path,
    ParseError, TreeAction,
};
use crate::tab::JsonTab;
use crate::theme::{ThemeColors, UiColors};
use crate::tree::{render_virtual_tree, FlatTreeCache, TREE_ROW_HEIGHT};

use super::editor::{draw_horiz_scrollbar, extract_snippet, read_horiz_wheel};
use super::JsonViewerApp;

impl JsonTab {
    pub(super) fn render_node_card(
        &mut self,
        ui: &mut egui::Ui,
        card_rect: egui::Rect,
        colors: ThemeColors,
    ) {
        let p = colors.ui;
        ui.set_clip_rect(ui.clip_rect().intersect(card_rect));
        egui::Frame::default()
            .inner_margin(egui::Margin::symmetric(4, 0))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                let hint = |ui: &mut egui::Ui, text: &str| {
                    ui.centered_and_justified(|ui| {
                        ui.label(egui::RichText::new(tr(ui.ctx(), text)).color(p.faint));
                    });
                };
                let Some(parsed) = self.parsed.take() else {
                    return;
                };
                let Some(path) = self.selected_path.clone() else {
                    self.node_root_path = None;
                    self.parsed = Some(parsed);
                    hint(ui, "Select a node on the left to view it here");
                    return;
                };
                let Some(value) = value_at_path(&parsed, &path) else {
                    self.node_root_path = None;
                    self.parsed = Some(parsed);
                    hint(ui, "This node no longer exists");
                    return;
                };

                let root_changed = self.node_root_path.as_deref() != Some(&path);
                if root_changed {
                    self.node_root_path = Some(path.clone());
                    self.node_collapsed.clear();
                    collapse_beyond_depth(value, &path, 0, 2, &mut self.node_collapsed);
                    self.bump_node_collapse();
                    self.node_scroll_x = 0.0;
                    self.node_content_width = 0.0;
                    self.node_selected_path = None;
                }

                if !(value.is_object() || value.is_array()) {
                    let color = match value {
                        Value::String(_) => colors.string,
                        Value::Number(_) => colors.number,
                        Value::Bool(_) => colors.boolean,
                        _ => colors.null,
                    };
                    let text = format_node_primitive(value, self.node_string_escaped);
                    self.parsed = Some(parsed);
                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt(("node_value_scroll", self.id))
                        .drag_to_scroll(false)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .auto_shrink([false; 2]);
                    if root_changed {
                        scroll = scroll.vertical_scroll_offset(0.0);
                    }
                    scroll.show(ui, |ui| {
                        egui::Frame::default()
                            .inner_margin(egui::Margin {
                                left: 12,
                                right: 8,
                                top: 0,
                                bottom: 0,
                            })
                            .show(ui, |ui| {
                                // Align the first line with the first row of the left tree.
                                ui.add_space(4.5);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(text)
                                            .font(egui::FontId::monospace(13.0))
                                            .line_height(Some(19.5))
                                            .color(color),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            });
                    });
                    if self.copy_notice_in_node {
                        self.draw_copy_notice(ui, card_rect, p);
                    }
                    return;
                }

                let tab: &mut JsonTab = self;
                let (action, _, _) = show_tree_pane(
                    ui,
                    card_rect,
                    colors,
                    TreePane {
                        salt: "node_tree",
                        id: tab.id,
                        revision: tab.revision,
                        collapse_version: &mut tab.node_collapse_version,
                        tree_cache: &mut tab.node_tree_cache,
                        root: value,
                        root_path: &path,
                        collapsed: &mut tab.node_collapsed,
                        scroll_x: &mut tab.node_scroll_x,
                        content_width: &mut tab.node_content_width,
                        search_query: &tab.search_query,
                        search_match_set: &tab.search_match_set,
                        cur_match_path: None,
                        selected_path: tab.node_selected_path.as_deref(),
                        indent_step: tab.indentation.tree_indent_step(),
                        reveal_match: false,
                        plain_json: true,
                        reset_scroll: root_changed,
                    },
                );
                self.parsed = Some(parsed);
                if let Some(act) = action {
                    self.apply_tree_action(ui.ctx(), act, true);
                }
                if self.copy_notice_in_node {
                    self.draw_copy_notice(ui, card_rect, p);
                }
            });
    }

    /// Transient "Copied …" badge at the top-right of a card.
    pub(super) fn draw_copy_notice(&mut self, ui: &egui::Ui, card_rect: egui::Rect, p: UiColors) {
        let now = std::time::Instant::now();
        let remaining = self
            .copy_notice
            .as_ref()
            .map(|(_, t)| 1.5 - now.duration_since(*t).as_secs_f32());
        let is_active_notice = remaining.is_some_and(|r| r > 0.0);

        if !is_active_notice && self.copy_notice.is_some() {
            self.copy_notice = None;
        }
        if let Some(rem) = remaining.filter(|r| *r > 0.0) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f32(rem.max(0.05)));
            if let Some((msg, _)) = &self.copy_notice {
                let green = if ui.visuals().dark_mode {
                    egui::Color32::from_rgb(74, 222, 128)
                } else {
                    egui::Color32::from_rgb(22, 163, 74)
                };
                let badge_text = format!("✓ {}", msg);
                let badge_font = egui::FontId::proportional(11.0);
                let galley = ui.fonts(|f| f.layout_no_wrap(badge_text, badge_font, green));
                let badge_size = egui::vec2(galley.rect.width() + 16.0, 20.0);
                let badge_pos = egui::pos2(
                    card_rect.right() - badge_size.x - 10.0,
                    card_rect.top() + 6.0,
                );
                let badge_rect = egui::Rect::from_min_size(badge_pos, badge_size);

                ui.painter()
                    .rect_filled(badge_rect, egui::CornerRadius::same(10), p.surface);
                ui.painter().rect_stroke(
                    badge_rect,
                    egui::CornerRadius::same(10),
                    egui::Stroke::new(1.0, green),
                    egui::StrokeKind::Inside,
                );
                ui.painter().galley(
                    egui::pos2(
                        badge_rect.left() + 8.0,
                        badge_rect.center().y - galley.rect.height() * 0.5,
                    ),
                    galley,
                    green,
                );
            }
        }
    }

    /// Handles a click or menu action from either tree. The right-hand tree keeps its
    /// own fold state and highlight, so it does not change the left tree's selection.
    fn apply_tree_action(&mut self, ctx: &egui::Context, act: TreeAction, node_panel: bool) {
        let copied = |tab: &mut Self, text: &str, msg: &str| {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                let _ = cb.set_text(text);
            }
            tab.copy_notice = Some((tr(ctx, msg).to_string(), std::time::Instant::now()));
            tab.copy_notice_in_node = node_panel;
            ctx.request_repaint();
        };
        let select = |tab: &mut Self, path: String| {
            if node_panel {
                tab.node_selected_path = Some(path);
            } else {
                tab.selected_path = Some(path);
            }
        };
        match act {
            TreeAction::Select(path) => select(self, path),
            TreeAction::CopyText(txt) => {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(txt);
                }
            }
            TreeAction::CopyValue(path, val) => {
                select(self, path);
                copied(self, &val, "Copied value");
            }
            TreeAction::CopyKey(path, key) => {
                select(self, path);
                copied(self, &key, "Copied key");
            }
            TreeAction::StartEdit(path, key, val) => self.open_edit_modal(&path, &key, &val),
            TreeAction::DeleteNode(path) => self.delete_node_at(&path),
            TreeAction::ExpandSubtree(path) => {
                if node_panel {
                    self.node_collapsed
                        .retain(|p| !is_path_descendant(p, &path));
                    self.bump_node_collapse();
                } else {
                    self.collapsed.retain(|p| !is_path_descendant(p, &path));
                    self.bump_collapse();
                    self.dirty = true;
                }
            }
            TreeAction::CollapseSubtree(path, val) => {
                if node_panel {
                    collect_all_expandable_paths(&val, &path, &mut self.node_collapsed);
                    self.bump_node_collapse();
                } else {
                    collect_all_expandable_paths(&val, &path, &mut self.collapsed);
                    self.bump_collapse();
                    self.dirty = true;
                }
            }
            TreeAction::DownloadImage(url) => crate::image_preview::save_image_dialog(&url),
        }
    }
}

impl JsonViewerApp {
    fn render_tree_syntax_error(
        &self,
        ui: &mut egui::Ui,
        err: &ParseError,
        colors: ThemeColors,
    ) -> bool {
        let p = colors.ui;
        ui.add_space(10.0);
        let mut switch_clicked = false;

        ui.vertical(|ui| {
            ui.set_width(ui.available_width());

            // 1. Header: Left-aligned Icon + Title + Location Badge
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                // Subtle Warning Icon
                ui.label(egui::RichText::new("⚠").size(14.0).strong().color(p.danger));

                // Title
                ui.label(
                    egui::RichText::new(tr(ui.ctx(), "Syntax Error"))
                        .size(13.0)
                        .strong()
                        .color(p.strong),
                );

                // Location Pill Badge: Ln X, Col Y
                let pill_frame = egui::Frame::default()
                    .fill(p.subtle)
                    .stroke(egui::Stroke::new(1.0, p.danger_border))
                    .corner_radius(egui::CornerRadius::same(4))
                    .inner_margin(egui::Margin::symmetric(7, 2));

                pill_frame.show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(format!("Ln {}, Col {}", err.line, err.column))
                            .size(11.0)
                            .monospace()
                            .color(p.danger),
                    );
                });
            });

            ui.add_space(8.0);

            // 2. Error Message Box (subtle background, clean border, no red fill)
            let msg_frame = egui::Frame::default()
                .fill(p.subtle)
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 8));

            msg_frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(&err.message)
                            .size(12.0)
                            .monospace()
                            .color(p.strong),
                    );
                });
            });

            // 3. Code context snippet preview
            if let Some(snippet) = extract_snippet(&self.input, err.line, err.column) {
                ui.add_space(8.0);
                let snippet_frame = egui::Frame::default()
                    .fill(p.subtle)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(10, 8));

                snippet_frame.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        egui::RichText::new(snippet)
                            .size(11.5)
                            .monospace()
                            .line_height(Some(16.0))
                            .color(p.text),
                    );
                });
            }

            ui.add_space(8.0);

            // 4. Subtle Hint Footer & Action Button
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "💡 {}",
                        tr(
                            ui.ctx(),
                            "Fix the syntax error in edit mode to restore the tree view."
                        )
                    ))
                    .size(11.0)
                    .color(p.faint),
                );
            });
            ui.add_space(8.0);
            if ui
                .button(
                    egui::RichText::new(format!("✏ {}", tr(ui.ctx(), "Switch to Edit Mode")))
                        .size(12.0)
                        .color(p.blue),
                )
                .clicked()
            {
                switch_clicked = true;
            }
        });
        switch_clicked
    }

    pub(super) fn render_tree_card(
        &mut self,
        ui: &mut egui::Ui,
        card_rect: egui::Rect,
        colors: ThemeColors,
    ) {
        let p = colors.ui;
        ui.set_clip_rect(ui.clip_rect().intersect(card_rect));
        let card_frame = egui::Frame::default().inner_margin(egui::Margin::symmetric(4, 0));

        // Remember how many tree rows fit, to decide how far a new paste expands.
        self.tree_fit_rows = ((card_rect.height() / TREE_ROW_HEIGHT).floor() as usize).max(1);

        card_frame.show(ui, |ui| {
            if let Some(err) = &self.parse_error {
                if !self.input.trim().is_empty() {
                    if self.render_tree_syntax_error(ui, err, colors) {
                        self.set_edit_mode(ui.ctx(), true);
                    }
                    ui.allocate_space(ui.available_size());
                    return;
                }
            }

            if self.parsed.is_none() {
                if self.request_loading.is_some() {
                    // The response replaces this card as soon as it arrives.
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            egui::RichText::new(tr(ui.ctx(), "Loading JSON from request..."))
                                .color(p.faint),
                        );
                    });
                    return;
                }
                if let Some(pending) = &self.pending_parse {
                    let mb = pending.byte_len as f64 / (1024.0 * 1024.0);
                    let label = format!("{} ({:.1} MB)", tr(ui.ctx(), "Parsing large JSON..."), mb);
                    ui.centered_and_justified(|ui| {
                        ui.label(egui::RichText::new(label).color(p.faint));
                    });
                    return;
                }
                // Nothing loaded yet: show a minimal, box-free welcome view.
                let rows = [
                    IntroRow::tip(LucideIcon::Braces, "Paste JSON from the clipboard"),
                    IntroRow::tip(LucideIcon::Download, "Drop a JSON file onto the window"),
                    IntroRow::tip(
                        LucideIcon::ExternalLink,
                        "Paste a URL or cURL command to load its response",
                    ),
                ];
                intro_panel(
                    ui,
                    p,
                    "welcome",
                    "IJson",
                    "A fast, native JSON viewer and editor",
                    &rows,
                );
                return;
            }

            // Borrow the document for this frame instead of deep-cloning it.
            let parsed = self.parsed.take().unwrap();
            let cur_match_path = self.search_matches.get(self.search_index).cloned();
            let reveal_match = self.reveal_search_match;
            if reveal_match {
                if let Some(path) = &cur_match_path {
                    self.expand_ancestors(path);
                }
                // Reset manual horizontal scrolling so the matched row's key is visible.
                self.tree_scroll_x = 0.0;
            }

            let tab: &mut JsonTab = self;
            let (action, revealed, collapse_changed) = show_tree_pane(
                ui,
                card_rect,
                colors,
                TreePane {
                    salt: "tree",
                    id: tab.id,
                    revision: tab.revision,
                    collapse_version: &mut tab.collapse_version,
                    tree_cache: &mut tab.tree_cache,
                    root: &parsed,
                    root_path: "$",
                    collapsed: &mut tab.collapsed,
                    scroll_x: &mut tab.tree_scroll_x,
                    content_width: &mut tab.tree_content_width,
                    search_query: &tab.search_query,
                    search_match_set: &tab.search_match_set,
                    cur_match_path: cur_match_path.as_deref(),
                    selected_path: tab.selected_path.as_deref(),
                    indent_step: tab.indentation.tree_indent_step(),
                    reveal_match,
                    plain_json: false,
                    reset_scroll: false,
                },
            );
            if revealed {
                tab.reveal_search_match = false;
            }
            if collapse_changed {
                tab.dirty = true;
            }
            self.parsed = Some(parsed);

            if let Some(act) = action {
                self.apply_tree_action(ui.ctx(), act, false);
            }

            if !self.copy_notice_in_node {
                self.draw_copy_notice(ui, card_rect, p);
            }
        });
    }
}

/// One line of an intro panel: an icon and a short description.
pub(super) struct IntroRow {
    icon: LucideIcon,
    text: &'static str,
}

impl IntroRow {
    pub(super) fn tip(icon: LucideIcon, text: &'static str) -> Self {
        Self { icon, text }
    }
}

/// Fills an empty tab with a left-aligned, box-free hero header and borderless hint list.
pub(super) fn intro_panel(
    ui: &mut egui::Ui,
    p: UiColors,
    salt: &'static str,
    title: &str,
    subtitle: &str,
    rows: &[IntroRow],
) {
    let avail = ui.available_size();
    let width = (avail.x - 48.0).clamp(200.0, 400.0);
    let height_id = egui::Id::new(("intro_height", salt));
    let last_h = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(height_id))
        .unwrap_or(0.0);

    egui::ScrollArea::vertical()
        .id_salt(("intro_scroll", salt))
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            ui.add_space(((avail.y - last_h) * 0.38).max(28.0));
            let side = ((ui.available_width() - width) * 0.5).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                let block = ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 0.0;

                    // Left-aligned hero: app icon on the left, title and subtitle on the right.
                    egui::Frame::default()
                        .inner_margin(egui::Margin::symmetric(4, 0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                let logo = JsonViewerApp::app_logo_texture(ui.ctx());
                                let (icon_rect, _) = ui.allocate_exact_size(
                                    egui::vec2(48.0, 48.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().add(
                                    egui::epaint::RectShape::filled(
                                        icon_rect,
                                        egui::CornerRadius::ZERO,
                                        egui::Color32::WHITE,
                                    )
                                    .with_texture(
                                        logo.id(),
                                        egui::Rect::from_min_max(
                                            egui::pos2(0.0, 0.0),
                                            egui::pos2(1.0, 1.0),
                                        ),
                                    ),
                                );
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    ui.add_space(2.0);
                                    ui.label(
                                        egui::RichText::new(tr(ui.ctx(), title))
                                            .size(22.0)
                                            .strong()
                                            .color(p.strong),
                                    );
                                    ui.add_space(3.0);
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(tr(ui.ctx(), subtitle))
                                                .size(13.0)
                                                .color(p.muted),
                                        )
                                        .wrap(),
                                    );
                                });
                            });
                        });

                    ui.add_space(22.0);

                    // Open, borderless hint list.
                    for row in rows {
                        intro_row(ui, p, row);
                    }
                });
                ui.ctx()
                    .data_mut(|d| d.insert_temp(height_id, block.response.rect.height()));
            });
            ui.add_space(28.0);
        });
}

fn intro_row(ui: &mut egui::Ui, p: UiColors, row: &IntroRow) {
    egui::Frame::default()
        .inner_margin(egui::Margin::symmetric(4, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(22.0);
                ui.spacing_mut().item_spacing.x = 10.0;
                let (icon_rect, _) =
                    ui.allocate_exact_size(egui::vec2(15.0, 15.0), egui::Sense::hover());
                draw_lucide_icon(ui.painter(), icon_rect, row.icon, p.muted);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(tr(ui.ctx(), row.text))
                            .size(13.0)
                            .color(p.text),
                    )
                    .wrap(),
                );
            });
        });
}

/// Per-panel state for a scrollable JSON tree. Both View-mode panels use this so
/// they scroll and respond to gestures the same way.
struct TreePane<'a> {
    salt: &'static str,
    id: u64,
    revision: u64,
    collapse_version: &'a mut u64,
    tree_cache: &'a mut FlatTreeCache,
    root: &'a Value,
    root_path: &'a str,
    collapsed: &'a mut HashSet<String>,
    scroll_x: &'a mut f32,
    content_width: &'a mut f32,
    search_query: &'a str,
    search_match_set: &'a HashSet<String>,
    cur_match_path: Option<&'a str>,
    selected_path: Option<&'a str>,
    indent_step: f32,
    reveal_match: bool,
    plain_json: bool,
    reset_scroll: bool,
}

/// Draws a virtualized tree with vertical scrolling and a custom horizontal scrollbar.
/// Returns `(action, revealed_search_match, collapse_changed)`.
fn show_tree_pane(
    ui: &mut egui::Ui,
    card_rect: egui::Rect,
    colors: ThemeColors,
    pane: TreePane<'_>,
) -> (Option<TreeAction>, bool, bool) {
    let p = colors.ui;
    let mut action: Option<TreeAction> = None;
    let mut revealed = false;
    let mut collapse_changed = false;

    pane.tree_cache.ensure(
        pane.revision,
        *pane.collapse_version,
        pane.plain_json,
        pane.root,
        pane.root_path,
        pane.collapsed,
    );

    let (manual_scroll_x, is_over_tree) = read_horiz_wheel(ui, card_rect);

    let visible_w = (card_rect.width() - 16.0).max(50.0);
    let text_exceeds_width = *pane.content_width > visible_w + 2.0;
    let scroll_content_w = if text_exceeds_width {
        *pane.content_width + 16.0
    } else {
        visible_w
    };
    let max_scroll_x = if text_exceeds_width {
        scroll_content_w - visible_w
    } else {
        0.0
    };

    if !text_exceeds_width {
        *pane.scroll_x = 0.0;
    } else if is_over_tree && manual_scroll_x != 0.0 {
        *pane.scroll_x = (*pane.scroll_x - manual_scroll_x).clamp(0.0, max_scroll_x);
    } else {
        *pane.scroll_x = (*pane.scroll_x).clamp(0.0, max_scroll_x);
    }

    // Keep the full horizontal track inside the clipped pane.
    let scrollbar_h = if text_exceeds_width {
        10.0 + ui.spacing().item_spacing.y
    } else {
        0.0
    };
    let available_h = ui.available_height();
    let sa_h = (available_h - scrollbar_h).max(30.0);

    let mut max_row_w = 0.0f32;
    let mut current_match_rect = None;

    // IDEA-style fold gutter: reveal expanded fold arrows only while hovering
    // the panel's left edge; collapsed nodes always keep their arrow visible.
    let gutter_rect = egui::Rect::from_min_max(
        card_rect.min,
        egui::pos2(
            (card_rect.left() + 4.0 + crate::tree::GUTTER_W + 4.0).min(card_rect.right()),
            card_rect.bottom(),
        ),
    );
    let gutter_hovered = ui.rect_contains_pointer(gutter_rect);

    let mut scroll = egui::ScrollArea::vertical()
        .id_salt((pane.salt, "vert", pane.id))
        .drag_to_scroll(false)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false; 2])
        .max_height(sa_h);
    if pane.reset_scroll {
        scroll = scroll.vertical_scroll_offset(0.0);
    } else if pane.reveal_match {
        if let Some(idx) = pane
            .cur_match_path
            .and_then(|path| pane.tree_cache.row_index_of(path))
        {
            let target_y = (idx as f32 * TREE_ROW_HEIGHT - sa_h * 0.4).max(0.0);
            scroll = scroll.vertical_scroll_offset(target_y);
            revealed = true;
        }
    }
    scroll.show(ui, |ui| {
        let horiz_offset = *pane.scroll_x;
        egui::ScrollArea::horizontal()
            .id_salt((pane.salt, "horiz", pane.id))
            .horizontal_scroll_offset(horiz_offset)
            .drag_to_scroll(false)
            .enable_scrolling(false)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if text_exceeds_width {
                    ui.set_min_width(scroll_content_w);
                }
                render_virtual_tree(
                    ui,
                    pane.root,
                    pane.root_path,
                    &pane.tree_cache.rows,
                    pane.collapsed,
                    &mut collapse_changed,
                    pane.search_query,
                    pane.search_match_set,
                    pane.cur_match_path,
                    pane.selected_path,
                    colors,
                    pane.indent_step,
                    pane.plain_json,
                    gutter_hovered,
                    &mut action,
                    &mut max_row_w,
                    &mut current_match_rect,
                );
            });
        // Fallback scroll reveal when match rect was rendered in-viewport.
        if pane.reveal_match && !revealed {
            if let Some(rect) = current_match_rect {
                ui.scroll_to_rect(rect, Some(egui::Align::Center));
                revealed = true;
            }
        }
    });

    if collapse_changed {
        *pane.collapse_version = pane.collapse_version.wrapping_add(1);
    }
    *pane.content_width = max_row_w;

    if text_exceeds_width {
        draw_horiz_scrollbar(ui, pane.scroll_x, visible_w, scroll_content_w, 0.0, p);
    }

    (action, revealed, collapse_changed)
}

/// Reads horizontal mouse-wheel / Shift+scroll delta while hovering `card_rect`,
fn format_node_primitive(value: &Value, string_escaped: bool) -> String {
    match value {
        Value::String(s) if !string_escaped => s.clone(),
        _ => value.to_string(),
    }
}

const ESCAPE_SWITCH_FONT_SIZE: f32 = 11.5;
const ESCAPE_SWITCH_TRACK_W: f32 = 26.0;
const ESCAPE_SWITCH_TRACK_H: f32 = 14.0;
const ESCAPE_SWITCH_GAP: f32 = 6.0;
const ESCAPE_SWITCH_PAD_X: f32 = 6.0;
const ESCAPE_SWITCH_HEIGHT: f32 = 22.0;

pub(super) fn escape_switch_width(ui: &egui::Ui) -> f32 {
    let label = tr(ui.ctx(), "Escape");
    let font = egui::FontId::proportional(ESCAPE_SWITCH_FONT_SIZE);
    let label_w = ui.fonts(|f| {
        f.layout_no_wrap(label.to_owned(), font, egui::Color32::WHITE)
            .size()
            .x
    });
    ESCAPE_SWITCH_PAD_X * 2.0 + label_w + ESCAPE_SWITCH_GAP + ESCAPE_SWITCH_TRACK_W
}

/// Draws a compact "Escape" toggle switch at the top-right corner of the node panel header.
pub(super) fn draw_escape_switch(
    ui: &mut egui::Ui,
    header: egui::Rect,
    tab_id: u64,
    escaped: &mut bool,
    p: UiColors,
) {
    let w = escape_switch_width(ui);
    let rect = egui::Rect::from_center_size(
        egui::pos2(header.right() - 10.0 - w * 0.5, header.center().y),
        egui::vec2(w, ESCAPE_SWITCH_HEIGHT),
    );
    let id = egui::Id::new(("node_escape_switch", tab_id));
    let tip = if *escaped {
        "Showing escaped string · click to unescape"
    } else {
        "Showing unescaped string · click to escape"
    };
    let resp = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr(ui.ctx(), tip));
    if resp.clicked() {
        *escaped = !*escaped;
    }

    let painter = ui
        .painter()
        .with_clip_rect(ui.clip_rect().intersect(header));

    let label_color = if *escaped || resp.hovered() {
        p.text
    } else {
        p.muted
    };
    let label = tr(ui.ctx(), "Escape");
    let font = egui::FontId::proportional(ESCAPE_SWITCH_FONT_SIZE);
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, label_color));
    painter.galley(
        egui::pos2(
            rect.left() + ESCAPE_SWITCH_PAD_X,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        label_color,
    );

    let track_rect = egui::Rect::from_center_size(
        egui::pos2(
            rect.right() - ESCAPE_SWITCH_PAD_X - ESCAPE_SWITCH_TRACK_W * 0.5,
            rect.center().y,
        ),
        egui::vec2(ESCAPE_SWITCH_TRACK_W, ESCAPE_SWITCH_TRACK_H),
    );
    let anim = ui.ctx().animate_bool_responsive(id, *escaped);
    let track_bg = if *escaped { p.primary } else { p.border };
    let track_radius = egui::CornerRadius::same((ESCAPE_SWITCH_TRACK_H * 0.5) as u8);
    painter.rect_filled(track_rect, track_radius, track_bg);

    let thumb_r = ESCAPE_SWITCH_TRACK_H * 0.5 - 2.0;
    let thumb_x = egui::lerp(
        (track_rect.left() + ESCAPE_SWITCH_TRACK_H * 0.5)
            ..=(track_rect.right() - ESCAPE_SWITCH_TRACK_H * 0.5),
        anim,
    );
    painter.circle_filled(
        egui::pos2(thumb_x, track_rect.center().y),
        thumb_r,
        egui::Color32::WHITE,
    );
}

/// Paints an icon + title header across the top of a card drawn by `draw_card`,
#[cfg(test)]
mod intro_tests {
    use super::*;

    /// Lays the intro out in a card of the given size and returns the block's height.
    fn intro_height(card: egui::Vec2) -> f32 {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, card)),
            ..Default::default()
        };
        // Two frames: the second one uses the height measured by the first.
        for _ in 0..2 {
            let _ = ctx.run(input.clone(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let p = UiColors::current(ui);
                    let rows = [
                        IntroRow::tip(LucideIcon::Braces, "Paste JSON from the clipboard"),
                        IntroRow::tip(LucideIcon::Download, "Drop a JSON file onto the window"),
                        IntroRow::tip(
                            LucideIcon::ExternalLink,
                            "Paste a URL or cURL command to load its response",
                        ),
                    ];
                    intro_panel(
                        ui,
                        p,
                        "test",
                        "IJson",
                        "A fast, native JSON viewer and editor",
                        &rows,
                    );
                });
            });
        }
        ctx.data(|d| d.get_temp::<f32>(egui::Id::new(("intro_height", "test"))))
            .unwrap()
    }

    #[test]
    fn intro_fits_wide_and_narrow_cards() {
        // Horizontal logo+title header + 3 borderless rows; narrow cards wrap onto extra lines.
        let wide = intro_height(egui::vec2(700.0, 500.0));
        assert!((160.0..260.0).contains(&wide), "wide: {wide}");
        let narrow = intro_height(egui::vec2(260.0, 500.0));
        assert!(
            narrow >= wide && narrow < 380.0,
            "narrow: {narrow}, wide: {wide}"
        );
    }

    #[test]
    fn format_node_primitive_toggles_string_escaping() {
        let s = serde_json::json!("line1\nline2\t\"quoted\"\\end");
        assert_eq!(
            format_node_primitive(&s, true),
            "\"line1\\nline2\\t\\\"quoted\\\"\\\\end\""
        );
        assert_eq!(
            format_node_primitive(&s, false),
            "line1\nline2\t\"quoted\"\\end"
        );

        assert_eq!(format_node_primitive(&serde_json::json!(42), false), "42");
        assert_eq!(
            format_node_primitive(&serde_json::json!(true), false),
            "true"
        );
        assert_eq!(
            format_node_primitive(&serde_json::json!(null), false),
            "null"
        );
    }
}
