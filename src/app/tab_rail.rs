use eframe::egui;

use crate::icons::{draw_lucide_icon, LucideIcon};
use crate::theme::{ThemeColors, UiColors};
use crate::widgets::{btn_new_tab, btn_sidebar, menu_item, menu_separator};

use super::{snap_to_pixels, window_drag_area, JsonViewerApp, TOP_ROW_H};

pub(crate) struct TabRename {
    pub(super) id: u64,
    pub(super) buffer: String,
    pub(super) focus_requested: bool,
}

#[derive(Default)]
struct RailAction {
    add: bool,
    activate: Option<usize>,
    close: Option<usize>,
    pin: Option<usize>,
    start_rename: Option<u64>,
    commit_rename: bool,
    cancel_rename: bool,
}

impl JsonViewerApp {
    pub(super) fn render_tab_rail(&mut self, ctx: &egui::Context, colors: ThemeColors, slide: f32) {
        let mut action = RailAction::default();
        // Consume the flag before handling clicks, so a tab created this frame is revealed next frame.
        let reveal = self.reveal_active;
        self.reveal_active = false;
        // Leave enough room for the cards when the window is narrow.
        let max_width = (ctx.screen_rect().width() - 560.0).clamp(160.0, 400.0);
        self.tab_rail_width = snap_to_pixels(ctx, self.tab_rail_width.clamp(160.0, max_width));
        let p = colors.ui;
        // Not resizable by egui (it draws a line on hover); tab_rail_contents adds a handle.
        egui::SidePanel::left(egui::Id::new("json_tab_rail"))
            // While sliding, the panel narrows and the content moves out to the left.
            .exact_width(snap_to_pixels(ctx, self.tab_rail_width * slide))
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::default())
            .show(ctx, |ui| {
                action = self.tab_rail_contents(ui, reveal, p);
            });
        self.apply_rail_action(ctx, action);
    }

    /// Sidebar: window controls row, tab list, and settings footer.
    fn tab_rail_contents(&mut self, ui: &mut egui::Ui, reveal: bool, p: UiColors) -> RailAction {
        let mut action = RailAction::default();
        // Lay out at the full sidebar width, anchored to the panel's right edge, so the
        // content keeps its size and slides (clipped) when the panel narrows.
        let panel = ui.max_rect();
        ui.set_clip_rect(panel);
        let full = egui::Rect::from_min_max(
            egui::pos2(panel.right() - self.tab_rail_width + 8.0, panel.top()),
            egui::pos2(panel.right() - 6.0, panel.bottom() - 6.0),
        );
        let top = egui::Rect::from_min_size(full.min, egui::vec2(full.width(), TOP_ROW_H));
        let footer_h = 30.0;
        let footer =
            egui::Rect::from_min_max(egui::pos2(full.left(), full.bottom() - footer_h), full.max);
        let list = egui::Rect::from_min_max(
            egui::pos2(full.left(), top.bottom() + 8.0),
            egui::pos2(full.right(), footer.top() - 4.0),
        );

        // Top row: room for the traffic lights, sidebar toggle, and new tab on the right.
        let mut row = ui.new_child(
            egui::UiBuilder::default()
                .max_rect(top)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        row.spacing_mut().item_spacing = egui::vec2(3.0, 0.0);
        if cfg!(target_os = "macos") {
            row.add_space(64.0);
        }
        let sidebar_btn = btn_sidebar(&mut row, true);
        if sidebar_btn.clicked() {
            self.sidebar_hidden = true;
            self.cache_dirty = true;
        }
        let mut new_tab_resp = None;
        row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |row| {
            let resp = btn_new_tab(row);
            if resp.clicked() {
                action.add = true;
            }
            new_tab_resp = Some(resp);
        });

        // Register drag area strictly on the empty space between sidebar button and new tab button
        let empty_left = sidebar_btn.rect.right() + 2.0;
        let empty_right = new_tab_resp
            .map(|r| r.rect.left() - 2.0)
            .unwrap_or(top.right() - 30.0);
        if empty_right > empty_left {
            let empty_rect = egui::Rect::from_min_max(
                egui::pos2(empty_left, top.top()),
                egui::pos2(empty_right, top.bottom()),
            );
            window_drag_area(ui, empty_rect, "sidebar_drag");
        }

        let rows: Vec<(u64, String, bool)> = self
            .tabs
            .iter()
            .map(|tab| (tab.id, tab.name.clone(), tab.pinned))
            .collect();
        let active_id = self.tabs[self.active].id;
        let renaming_id = self.renaming.as_ref().map(|rename| rename.id);

        let mut list_ui = ui.new_child(
            egui::UiBuilder::default()
                .max_rect(list)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
        );
        egui::ScrollArea::vertical()
            .id_salt("tab_rail_scroll")
            .auto_shrink([false; 2])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(&mut list_ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (index, (id, name, pinned)) in rows.into_iter().enumerate() {
                    if renaming_id == Some(id) {
                        self.rename_row(ui, &mut action);
                    } else {
                        tab_row(
                            ui,
                            index,
                            id,
                            &name,
                            pinned,
                            id == active_id,
                            reveal && id == active_id,
                            &mut action,
                        );
                    }
                }
            });

        let mut footer_ui = ui.new_child(
            egui::UiBuilder::default()
                .max_rect(footer)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        footer_ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
        self.render_settings(&mut footer_ui, p);

        // Invisible resize handle in the sidebar's right margin.
        let clip = ui.clip_rect();
        let handle = egui::Rect::from_min_max(
            egui::pos2(full.right() + 1.0, clip.top() + TOP_ROW_H),
            egui::pos2(clip.right(), clip.bottom()),
        );
        let resp = ui.interact(handle, egui::Id::new("sidebar_resize"), egui::Sense::drag());
        if resp.dragged() {
            self.tab_rail_width += resp.drag_delta().x;
            self.cache_dirty = true;
        }
        if resp.contains_pointer() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }

        ui.allocate_rect(panel, egui::Sense::hover());
        action
    }

    fn rename_row(&mut self, ui: &mut egui::Ui, action: &mut RailAction) {
        let Some(rename) = &mut self.renaming else {
            return;
        };
        let p = UiColors::current(ui);
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(6), p.surface);
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(6),
            egui::Stroke::new(1.0, p.blue_border),
            egui::StrokeKind::Inside,
        );
        let mut edit_ui = ui.new_child(
            egui::UiBuilder::default()
                .max_rect(rect.shrink(4.0))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let resp = edit_ui.add(
            egui::TextEdit::singleline(&mut rename.buffer)
                .id(egui::Id::new("tab_rename").with(rename.id))
                .desired_width((rect.width() - 8.0).max(24.0))
                .frame(false),
        );
        if resp.has_focus() {
            rename.focus_requested = true;
        }
        let escape = edit_ui.input(|i| i.key_pressed(egui::Key::Escape));
        let enter = edit_ui.input(|i| i.key_pressed(egui::Key::Enter));
        if !rename.focus_requested {
            resp.request_focus();
        } else if escape {
            action.cancel_rename = true;
        } else if enter || resp.lost_focus() {
            action.commit_rename = true;
        }
    }

    fn apply_rail_action(&mut self, ctx: &egui::Context, action: RailAction) {
        if action.cancel_rename {
            self.cancel_rename();
        } else if action.commit_rename {
            self.commit_rename();
        }
        if let Some(index) = action.close {
            self.close_tab(ctx, index);
            return;
        }
        if let Some(index) = action.pin {
            self.toggle_pin(index);
        }
        if let Some(index) = action.activate {
            self.activate_tab(ctx, index);
        }
        if let Some(id) = action.start_rename {
            self.start_rename(id);
        }
        if action.add {
            self.add_tab(ctx);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn tab_row(
    ui: &mut egui::Ui,
    index: usize,
    id: u64,
    name: &str,
    pinned: bool,
    active: bool,
    reveal: bool,
    action: &mut RailAction,
) {
    let p = UiColors::current(ui);
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 34.0), egui::Sense::click());
    if reveal {
        ui.scroll_to_rect(rect, Some(egui::Align::TOP));
    }

    // Active tab floats like a card; hovered rows get a soft tint.
    let radius = egui::CornerRadius::same(12);
    if active {
        let shadow = egui::epaint::Shadow {
            offset: [0, 1],
            blur: 6,
            spread: 0,
            color: egui::Color32::from_black_alpha(if ui.visuals().dark_mode { 60 } else { 14 }),
        };
        ui.painter().add(shadow.as_shape(rect, radius));
        let fill = p.surface;
        ui.painter().rect(
            rect,
            radius,
            fill,
            egui::Stroke::new(1.0, p.border),
            egui::StrokeKind::Inside,
        );
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, radius, p.hover.gamma_multiply(0.6));
    }

    let show_actions = active || resp.hovered();
    let icon = 14.0;
    let text_left = rect.left() + 12.0;
    let pointer = resp.hover_pos().or(resp.interact_pointer_pos());
    let close_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 8.0 - icon * 0.5, rect.center().y),
        egui::vec2(icon, icon),
    )
    .expand(3.0);
    let star_rect = egui::Rect::from_center_size(
        egui::pos2(close_rect.center().x - icon - 8.0, rect.center().y),
        egui::vec2(icon, icon),
    )
    .expand(3.0);
    let name_right = if show_actions {
        star_rect.left() - 2.0
    } else {
        rect.right() - 8.0
    };
    let name_rect = egui::Rect::from_min_max(
        egui::pos2(text_left, rect.top()),
        egui::pos2(name_right.max(text_left + 8.0), rect.bottom()),
    );
    let name_color = if pinned {
        p.amber
    } else if active {
        p.strong
    } else {
        p.text
    };
    let over_pin = show_actions && pointer.is_some_and(|pos| star_rect.contains(pos));
    let over_close = show_actions && pointer.is_some_and(|pos| close_rect.contains(pos));
    if show_actions {
        let pin_color = if over_pin { p.strong } else { p.muted };
        let pin_icon = if pinned {
            LucideIcon::BookmarkOff
        } else {
            LucideIcon::Bookmark
        };
        draw_lucide_icon(ui.painter(), star_rect.shrink(3.0), pin_icon, pin_color);
        let close_color = if over_close { p.danger } else { p.muted };
        draw_lucide_icon(
            ui.painter(),
            close_rect.shrink(3.0),
            LucideIcon::X,
            close_color,
        );
    }
    let mut name_ui = ui.new_child(
        egui::UiBuilder::default()
            .max_rect(name_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    name_ui.set_clip_rect(name_rect);
    let name_text = egui::RichText::new(name).size(13.0).color(name_color);
    name_ui.add(
        egui::Label::new(name_text)
            .truncate()
            .selectable(false)
            .sense(egui::Sense::empty()),
    );

    if resp.clicked() || resp.double_clicked() {
        if over_pin {
            action.pin = Some(index);
        } else if over_close {
            action.close = Some(index);
        } else if resp.double_clicked() {
            action.start_rename = Some(id);
            action.activate = Some(index);
        } else if resp.clicked() {
            action.activate = Some(index);
        }
    }
    resp.context_menu(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 1.0);
        ui.set_width(112.0);
        if menu_item(ui, "Rename", LucideIcon::Pencil, false) {
            action.start_rename = Some(id);
        }
        if pinned {
            if menu_item(ui, "Unpin", LucideIcon::BookmarkOff, false) {
                action.pin = Some(index);
            }
        } else if menu_item(ui, "Pin", LucideIcon::Bookmark, false) {
            action.pin = Some(index);
        }
        menu_separator(ui);
        if menu_item(ui, "Close", LucideIcon::X, true) {
            action.close = Some(index);
        }
    });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
}
