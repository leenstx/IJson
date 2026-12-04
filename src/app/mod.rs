mod compare_view;
mod edit_modal;
mod editor;
mod settings;
mod tab_rail;
mod tree_view;

use eframe::egui;
use serde_json::Value;
use std::ops::{Deref, DerefMut};

use crate::cache::{
    json_editor_id, read_window_geom, search_input_id, session_cache_path, WindowGeom,
};
use crate::compare::Comparison;
use crate::fonts::AppFonts;
use crate::i18n::{tr, Language};
use crate::icons::{draw_lucide_icon, LucideIcon};
use crate::keymap::{Action, Keymap};
use crate::model::{is_request_candidate, value_at_path, Indentation};
use crate::tab::{
    local_stamp_now, next_compare_tab_name, next_day_tab_name, stamp_from_system_time,
    tab_from_value, JsonTab, TAB_RAIL_WIDTH,
};
use crate::theme::{ThemeColors, ThemeMode, UiColors};
use crate::updater::Updater;
use crate::widgets::{
    btn_collapse_all, btn_compare, btn_expand_all, btn_mode, btn_new_tab, btn_sidebar,
    toolbar_separator,
};

use self::tab_rail::TabRename;
use self::tree_view::{draw_escape_switch, escape_switch_width};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum SettingsTab {
    #[default]
    General,
    Font,
    Shortcuts,
    About,
}

pub(crate) struct JsonViewerApp {
    pub(super) tabs: Vec<JsonTab>,
    pub(super) active: usize,
    pub(super) next_id: u64,
    pub(super) renaming: Option<TabRename>,
    pub(super) reveal_active: bool,
    // Cmd+W also asks the window to close. Cancel that for a couple of frames.
    pub(super) suppress_close_frames: u8,

    pub(super) tab_rail_width: f32,
    pub(super) sidebar_hidden: bool,
    pub(super) keymap: Keymap,
    /// Settings panel state.
    pub(super) settings_open: bool,
    pub(super) settings_tab: SettingsTab,
    /// The action whose new shortcut is being recorded.
    pub(super) keymap_recording: Option<Action>,
    /// Message after a rebind took a shortcut from another action.
    pub(super) keymap_note: Option<String>,
    /// View mode: the right (selected node) card has focus instead of the tree.
    pub(super) node_focused: bool,
    pub(super) left_panel_width: f32,
    // False until the user drags the splitter. Then the saved width is restored.
    pub(super) split_customized: bool,
    pub(super) language: Language,
    pub(super) theme_mode: ThemeMode,
    pub(super) indentation: Indentation,
    pub(super) fonts: AppFonts,
    pub(super) updater: Updater,
    pub(super) auto_check_updates: bool,
    pub(super) update_viewed: bool,

    pub(super) cache_dirty: bool,
    pub(super) last_cache_save: Option<std::time::Instant>,
    pub(super) window_geom: Option<WindowGeom>,
    pub(super) window_pos_restored: bool,
    pub(super) window_settle_frames: u8,
}

impl JsonViewerApp {
    pub(crate) fn new(ctx: &egui::Context) -> Self {
        let mut app = Self {
            tabs: vec![JsonTab::empty(1, local_stamp_now(), Indentation::default())],
            active: 0,
            next_id: 2,
            renaming: None,
            reveal_active: false,
            suppress_close_frames: 0,
            tab_rail_width: TAB_RAIL_WIDTH,
            sidebar_hidden: false,
            keymap: Keymap::default(),
            settings_open: false,
            settings_tab: SettingsTab::default(),
            keymap_recording: None,
            keymap_note: None,
            node_focused: false,
            left_panel_width: 380.0,
            split_customized: false,
            language: Language::English,
            theme_mode: ThemeMode::Light,
            indentation: Indentation::default(),
            fonts: AppFonts::new(ctx),
            updater: Updater::new(),
            auto_check_updates: true,
            update_viewed: false,
            cache_dirty: false,
            last_cache_save: None,
            window_geom: read_window_geom(),
            window_pos_restored: false,
            window_settle_frames: 0,
        };
        app.load_cache();
        if app.auto_check_updates {
            app.updater.check(ctx.clone(), false);
        }
        // ⌘+ / ⌘- are ours (expand / collapse all), not egui's zoom.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        app.language.apply(ctx);
        app.theme_mode.apply(ctx);
        app.indentation.apply(ctx);
        let font_choice = app.fonts.selected;
        if font_choice != 0 && !app.fonts.apply(ctx, font_choice) {
            app.fonts.selected = 0;
        }
        app
    }

    fn harvest_tab_dirty(&mut self) {
        for tab in &mut self.tabs {
            self.cache_dirty |= tab.dirty;
            tab.dirty = false;
            if let Some(comparison) = &mut tab.comparison {
                self.cache_dirty |= comparison.right.dirty;
                comparison.right.dirty = false;
            }
        }
    }

    fn load_cache(&mut self) {
        let Some(path) = session_cache_path() else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            return;
        };
        if let Some(auto_check) = v.get("auto_check_updates").and_then(Value::as_bool) {
            self.auto_check_updates = auto_check;
        }
        if let Some(code) = v.get("language").and_then(Value::as_str) {
            self.language = match code {
                "zh" => Language::Chinese,
                _ => Language::English,
            };
        }
        if let Some(code) = v.get("theme_mode").and_then(Value::as_str) {
            self.theme_mode = match code {
                "dark" => ThemeMode::Dark,
                "system" => ThemeMode::System,
                _ => ThemeMode::Light,
            };
        }
        if let Some(code) = v.get("font_choice").and_then(Value::as_str) {
            self.fonts.restore(code);
        }
        if let Some(n) = v.get("indentation").and_then(Value::as_u64) {
            self.indentation = Indentation::from_spaces(n as usize);
            for tab in &mut self.tabs {
                tab.indentation = self.indentation;
            }
        }
        if let Some(width) = v.get("tab_rail_width").and_then(Value::as_f64) {
            if width.is_finite() {
                self.tab_rail_width = width.clamp(160.0, 400.0) as f32;
            }
        }
        self.sidebar_hidden = v
            .get("sidebar_hidden")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if let Some(keymap) = v.get("keymap") {
            self.keymap = Keymap::from_json(keymap);
        }
        self.split_customized = v
            .get("split_customized")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        if self.split_customized {
            if let Some(width) = v.get("left_panel_width").and_then(|x| x.as_f64()) {
                self.left_panel_width = width as f32;
            }
        }

        if let Some(loaded) = self.tabs_from_session(&v) {
            self.install_loaded_tabs(loaded, v.get("active_id").and_then(|x| x.as_u64()));
            if let Some(next_id) = v.get("next_id").and_then(|x| x.as_u64()) {
                self.next_id = self.next_id.max(next_id);
            }
            self.cache_dirty = false;
            return;
        }

        // v1 stored a single document at the top level.
        if v.get("input").and_then(|x| x.as_str()).is_some() {
            let stamp = std::fs::metadata(&path)
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(stamp_from_system_time)
                .unwrap_or_else(local_stamp_now);
            let mut legacy = v;
            legacy["name"] = Value::String(stamp.clone());
            legacy["auto_name"] = Value::String(stamp);
            legacy["id"] = Value::from(1_u64);
            if let Some(loaded) = tab_from_value(&legacy, 1) {
                self.install_loaded_tabs(vec![loaded], Some(1));
                self.cache_dirty = false;
            }
        }
    }

    fn tabs_from_session(&self, v: &Value) -> Option<Vec<crate::tab::LoadedTab>> {
        let tabs = v.get("tabs").and_then(|x| x.as_array())?;
        if tabs.is_empty() {
            return None;
        }
        let mut loaded = Vec::new();
        let mut next_fallback = 1_u64;
        for tab in tabs {
            let Some(item) = tab_from_value(tab, next_fallback) else {
                continue;
            };
            next_fallback = next_fallback.max(item.tab.id.saturating_add(1));
            loaded.push(item);
        }
        if loaded.is_empty() {
            None
        } else {
            Some(loaded)
        }
    }

    fn install_loaded_tabs(&mut self, loaded: Vec<crate::tab::LoadedTab>, active_id: Option<u64>) {
        let mut max_id = 0_u64;
        self.tabs = loaded
            .into_iter()
            .map(|mut item| {
                max_id = max_id.max(item.tab.id);
                if let Some(comparison) = &mut item.tab.comparison {
                    max_id = max_id.max(comparison.right.id);
                    comparison.right.indentation = self.indentation;
                }
                item.tab.indentation = self.indentation;
                item.tab.finish_load(item.collapsed, item.search_index);
                item.tab
            })
            .collect();
        if self.tabs.is_empty() {
            let tab = JsonTab::empty(1, local_stamp_now(), self.indentation);
            self.tabs.push(tab);
            max_id = max_id.max(1);
        }
        self.next_id = max_id.saturating_add(1).max(self.next_id);
        self.active = active_id
            .and_then(|id| self.tabs.iter().position(|tab| tab.id == id))
            .unwrap_or(0);
        if self.active >= self.tabs.len() {
            self.active = 0;
        }
    }

    fn flush_cache(&mut self, force: bool) {
        if !force {
            if !self.cache_dirty {
                return;
            }
            if let Some(saved_at) = self.last_cache_save {
                if saved_at.elapsed() < std::time::Duration::from_millis(800) {
                    return;
                }
            }
        }
        self.write_cache(force);
    }

    fn write_cache(&mut self, sync: bool) {
        let Some(path) = session_cache_path() else {
            return;
        };
        let active_id = self.tabs.get(self.active).map(|tab| tab.id);
        let tabs: Vec<Value> = self.tabs.iter().map(|tab| tab.to_json()).collect();
        let font_key = self
            .fonts
            .available
            .get(self.fonts.selected)
            .map(|f| f.key.as_str())
            .unwrap_or("default");
        let mut value = serde_json::json!({
            "v": 2,
            "active_id": active_id,
            "next_id": self.next_id,
            "tabs": tabs,
            "tab_rail_width": self.tab_rail_width,
            "sidebar_hidden": self.sidebar_hidden,
            "keymap": self.keymap.to_json(),
            "left_panel_width": self.left_panel_width,
            "split_customized": self.split_customized,
            "language": self.language.code(),
            "theme_mode": self.theme_mode.code(),
            "indentation": self.indentation.spaces(),
            "font_choice": font_key,
            "auto_check_updates": self.auto_check_updates,
        });
        if let Some(win) = &self.window_geom {
            value["window"] = win.to_json();
        }
        self.cache_dirty = false;
        self.last_cache_save = Some(std::time::Instant::now());

        let persist = move || {
            let Ok(text) = serde_json::to_string(&value) else {
                return;
            };
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        };
        if sync {
            persist();
        } else {
            std::thread::spawn(persist);
        }
    }

    pub(super) fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    fn index_of(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    fn surrender_focus(&mut self, ctx: &egui::Context, tab_id: u64) {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == tab_id) else {
            return;
        };
        tab.editor_editing = false;
        let right_id = tab.comparison.as_mut().map(|comparison| {
            comparison.right.editor_editing = false;
            comparison.right.id
        });
        ctx.memory_mut(|mem| {
            mem.surrender_focus(json_editor_id(tab_id));
            mem.surrender_focus(search_input_id(tab_id));
            mem.surrender_focus(egui::Id::new("tab_rename").with(tab_id));
            if let Some(right_id) = right_id {
                mem.surrender_focus(json_editor_id(right_id));
            }
        });
    }

    fn add_empty_tab(&mut self, ctx: &egui::Context) {
        self.commit_rename();
        let previous = self.tabs[self.active].id;
        self.surrender_focus(ctx, previous);
        let id = self.alloc_id();
        let name = next_day_tab_name(&self.tabs);
        let tab = JsonTab::empty(id, name, self.indentation);
        // New tabs are inserted at the top so they are visible immediately.
        self.tabs.insert(0, tab);
        self.active = 0;
        self.reveal_active = true;
        self.cache_dirty = true;
        ctx.request_repaint();
    }

    pub(super) fn add_tab(&mut self, ctx: &egui::Context) {
        self.add_empty_tab(ctx);
        let clipboard_text = arboard::Clipboard::new()
            .ok()
            .and_then(|mut cb| cb.get_text().ok())
            .filter(|text| !text.trim().is_empty());

        if let Some(text) = clipboard_text {
            let tab = &mut self.tabs[0];
            if is_request_candidate(&text) {
                tab.start_request_loading(text, false, ctx);
            } else {
                tab.replace_document_auto(text, true, ctx);
            }
        }
    }

    fn add_comparison_tab(&mut self, ctx: &egui::Context) {
        self.commit_rename();
        let source = &self.tabs[self.active];
        let input = source.input.clone();
        let name = next_compare_tab_name(&self.tabs);
        let previous = source.id;
        self.surrender_focus(ctx, previous);
        let id = self.alloc_id();
        let right_id = self.alloc_id();
        let mut tab = JsonTab::empty(id, name, self.indentation);
        // Keep an exact snapshot; later edits never change the source tab.
        tab.input = input;
        tab.reparse();
        tab.comparison = Some(Box::new(Comparison::new(JsonTab::empty(
            right_id,
            String::new(),
            self.indentation,
        ))));
        self.tabs.insert(0, tab);
        self.active = 0;
        self.reveal_active = true;
        self.cache_dirty = true;
        ctx.request_repaint();
    }

    pub(super) fn close_tab(&mut self, ctx: &egui::Context, index: usize) {
        if self.tabs.len() <= 1 || index >= self.tabs.len() {
            return;
        }
        let closing_id = self.tabs[index].id;
        let active_id = self.tabs[self.active].id;
        if self
            .renaming
            .as_ref()
            .is_some_and(|rename| rename.id == closing_id)
        {
            self.renaming = None;
        }
        self.surrender_focus(ctx, closing_id);
        self.tabs.remove(index);
        if closing_id == active_id {
            self.active = index.min(self.tabs.len() - 1);
            self.editor_editing = false;
        } else {
            self.active = self.index_of(active_id).unwrap_or(0);
        }
        self.cache_dirty = true;
    }

    pub(super) fn toggle_pin(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let active_id = self.tabs[self.active].id;
        let mut tab = self.tabs.remove(index);
        if tab.pinned {
            tab.pinned = false;
            let at = self
                .tabs
                .iter()
                .position(|item| !item.pinned)
                .unwrap_or(self.tabs.len());
            self.tabs.insert(at, tab);
        } else {
            tab.pinned = true;
            self.tabs.insert(0, tab);
        }
        self.active = self.index_of(active_id).unwrap_or(0);
        self.cache_dirty = true;
    }

    pub(super) fn activate_tab(&mut self, ctx: &egui::Context, index: usize) {
        if index >= self.tabs.len() || index == self.active {
            return;
        }
        self.commit_rename();
        let previous = self.tabs[self.active].id;
        self.surrender_focus(ctx, previous);
        self.active = index;
        self.editor_editing = false;
        self.cache_dirty = true;
    }

    pub(super) fn start_rename(&mut self, id: u64) {
        let Some(tab) = self.tabs.iter().find(|tab| tab.id == id) else {
            return;
        };
        self.renaming = Some(TabRename {
            id,
            buffer: tab.name.clone(),
            focus_requested: false,
        });
    }

    pub(super) fn cancel_rename(&mut self) {
        self.renaming = None;
    }

    pub(super) fn commit_rename(&mut self) {
        let Some(rename) = self.renaming.take() else {
            return;
        };
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == rename.id) else {
            return;
        };
        let next = rename.buffer.trim();
        if next.is_empty() {
            tab.name = tab.auto_name.clone();
        } else if next != tab.name {
            tab.name = next.to_string();
        } else {
            return;
        }
        self.cache_dirty = true;
    }
}

// Keyboard commands target the selected editor; tab metadata uses `tabs[active]`.
impl Deref for JsonViewerApp {
    type Target = JsonTab;

    fn deref(&self) -> &Self::Target {
        let tab = &self.tabs[self.active];
        if let Some(comparison) = &tab.comparison {
            if comparison.right_active {
                return &comparison.right;
            }
        }
        tab
    }
}

impl DerefMut for JsonViewerApp {
    fn deref_mut(&mut self) -> &mut Self::Target {
        let tab = &mut self.tabs[self.active];
        if tab
            .comparison
            .as_ref()
            .is_some_and(|comparison| comparison.right_active)
        {
            return &mut tab.comparison.as_mut().unwrap().right;
        }
        tab
    }
}

impl eframe::App for JsonViewerApp {
    /// Eliminate any background black bar by matching the active theme canvas
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let closing = ctx.input(|i| i.viewport().close_requested());
        self.note_window_geom(ctx);
        self.restore_window_outer_position(ctx);
        self.render_ui(ctx);
        self.harvest_tab_dirty();
        self.flush_cache(closing);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_cache(true);
    }
}

impl JsonViewerApp {
    fn note_window_geom(&mut self, ctx: &egui::Context) {
        let (inner, outer, maximized, fullscreen, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.inner_rect,
                v.outer_rect,
                v.maximized.unwrap_or(false),
                v.fullscreen.unwrap_or(false),
                v.minimized.unwrap_or(false),
            )
        });
        if minimized {
            return;
        }
        let (Some(inner), Some(outer)) = (inner, outer) else {
            return;
        };
        if inner.width() < 200.0 || inner.height() < 150.0 {
            return;
        }
        // Ignore the first frames so a not-yet-restored position is not written back.
        if self.window_settle_frames < 2 {
            self.window_settle_frames += 1;
            return;
        }
        let next = WindowGeom::from_rects(inner, outer, maximized, fullscreen);
        if self
            .window_geom
            .as_ref()
            .is_some_and(|g| g.approx_eq(&next))
        {
            return;
        }
        self.window_geom = Some(next);
        self.cache_dirty = true;
    }

    fn restore_window_outer_position(&mut self, ctx: &egui::Context) {
        if self.window_pos_restored {
            return;
        }
        let Some(saved) = self.window_geom.as_ref() else {
            self.window_pos_restored = true;
            return;
        };
        if saved.maximized || saved.fullscreen {
            self.window_pos_restored = true;
            return;
        }
        let Some(outer) = ctx.input(|i| i.viewport().outer_rect) else {
            return;
        };
        self.window_pos_restored = true;
        let saved_pos = egui::pos2(saved.outer_x, saved.outer_y);
        if (outer.min - saved_pos).length() > 2.0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(saved_pos));
        }
    }
}

impl JsonViewerApp {
    /// Drag handle in the gap between the two cards.
    pub(super) fn render_split_handle(&mut self, ui: &mut egui::Ui, cards_rect: egui::Rect) {
        let x = cards_rect.left() + self.left_panel_width;
        let handle_rect = egui::Rect::from_center_size(
            egui::pos2(x, cards_rect.center().y),
            egui::vec2(CARD_GAP + 4.0, cards_rect.height()),
        );
        let response = ui.interact(
            handle_rect,
            ui.id().with("split_handle"),
            egui::Sense::drag(),
        );
        if response.dragged() {
            self.split_customized = true;
            self.left_panel_width += response.drag_delta().x;
            self.cache_dirty = true;
        }
        if response.contains_pointer() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
    }

    fn render_ui(&mut self, ctx: &egui::Context) {
        self.language.apply(ctx);
        let colors = ThemeColors::current(ctx);

        self.handle_shortcuts(ctx);
        self.handle_tab_shortcuts(ctx);
        self.select_comparison_editor(ctx);
        // The settings panel owns the keyboard while it is open.
        if !self.settings_open {
            self.handle_edit_history(ctx);
            // Command+V replaces the whole document only when the editor is not being edited.
            // Insert at the selection, then format valid JSON as part of the same edit.
            self.handle_paste(ctx);
            self.handle_folded_copy_cut(ctx);
        }
        self.open_dropped_files(ctx);

        // Solid neutral canvas behind the sidebar and cards.
        ctx.layer_painter(egui::LayerId::background()).rect_filled(
            ctx.screen_rect(),
            egui::CornerRadius::ZERO,
            colors.ui.canvas,
        );
        // Slide the sidebar in and out instead of snapping.
        let sidebar_t = ctx.animate_bool_with_time_and_easing(
            egui::Id::new("sidebar_slide"),
            !self.sidebar_hidden,
            0.22,
            egui::emath::easing::cubic_out,
        );
        if sidebar_t > 0.0 {
            self.render_tab_rail(ctx, colors, sidebar_t);
        }

        let mut open_comparison = false;
        // Layout: a toolbar row level with the window controls, then floating cards.
        egui::CentralPanel::default()
            .frame(egui::Frame::default())
            .show(ctx, |ui| {
                let full = ui.available_rect_before_wrap();
                let p = colors.ui;
                let side_gap = snap_to_pixels(ctx, 8.0 - 4.0 * sidebar_t);
                // Whole-point edges keep both cards' borders equally crisp and level.
                let cards_rect = egui::Rect::from_min_max(
                    egui::pos2(
                        (full.left() + side_gap).round(),
                        (full.top() + TOP_ROW_H + 6.0).round(),
                    ),
                    egui::pos2((full.right() - 8.0).round(), (full.bottom() - 8.0).round()),
                );
                let bar_rect = egui::Rect::from_min_max(
                    egui::pos2(full.left() + side_gap, full.top()),
                    egui::pos2(cards_rect.right(), full.top() + TOP_ROW_H),
                );

                let mut tb = ui.new_child(
                    egui::UiBuilder::default()
                        .max_rect(bar_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                tb.spacing_mut().item_spacing = egui::vec2(3.0, 0.0);
                // Keep clear of the traffic lights whenever the sidebar is too narrow to hold them.
                if cfg!(target_os = "macos") {
                    tb.add_space((72.0 - bar_rect.left()).max(0.0));
                }
                if self.sidebar_hidden {
                    let resp = btn_sidebar(&mut tb, false);
                    if resp.clicked() {
                        self.sidebar_hidden = false;
                        self.cache_dirty = true;
                    }
                    if self.updater.has_update() && !self.update_viewed {
                        let dot_pos = egui::pos2(resp.rect.right() - 4.0, resp.rect.top() + 4.0);
                        tb.painter().circle_filled(
                            dot_pos,
                            3.5,
                            egui::Color32::from_rgb(239, 68, 68),
                        );
                        tb.painter().circle_stroke(
                            dot_pos,
                            3.5,
                            egui::Stroke::new(
                                1.2,
                                if resp.hovered() { p.hover } else { p.titlebar },
                            ),
                        );
                    }
                    if btn_new_tab(&mut tb).clicked() {
                        let ctx = tb.ctx().clone();
                        self.add_tab(&ctx);
                    }
                    toolbar_separator(&mut tb);
                }

                if self.tabs[self.active].comparison.is_some() {
                    let bar_left = tb.min_rect().right();
                    if self.render_comparison(ui, cards_rect, bar_rect, bar_left, colors) {
                        self.add_comparison_tab(ctx);
                    }
                    ui.allocate_rect(full, egui::Sense::hover());
                    return;
                }

                let total_w = cards_rect.width();
                let max_w = (total_w - 260.0).max(300.0);
                if !self.split_customized {
                    self.left_panel_width = total_w * 0.5;
                }
                self.left_panel_width = self.left_panel_width.clamp(260.0, max_w);
                let left_w = self.left_panel_width;
                let edit_mode = self.tabs[self.active].edit_mode;

                // Toolbar: actions grouped by feature
                // (mode | reshape | history | folding | output | clear), search on the right.
                if btn_mode(&mut tb, edit_mode).clicked() {
                    let ctx = tb.ctx().clone();
                    self.tabs[self.active].set_edit_mode(&ctx, !edit_mode);
                    self.cache_dirty = true;
                }
                let tab = &mut self.tabs[self.active];
                toolbar_separator(&mut tb);
                tab.toolbar_reshape(&mut tb);
                toolbar_separator(&mut tb);
                tab.toolbar_history(&mut tb);
                toolbar_separator(&mut tb);
                if btn_collapse_all(&mut tb).clicked() {
                    tab.collapse_all();
                }
                if btn_expand_all(&mut tb).clicked() {
                    tab.expand_all();
                }
                toolbar_separator(&mut tb);
                tab.toolbar_output(&mut tb);
                open_comparison = btn_compare(&mut tb).clicked();
                toolbar_separator(&mut tb);
                tab.toolbar_clear(&mut tb);

                let search_rect = egui::Rect::from_min_max(
                    egui::pos2(tb.min_rect().right() + 12.0, bar_rect.top() + 6.0),
                    bar_rect.max,
                );
                let mut search_ui = ui.new_child(
                    egui::UiBuilder::default()
                        .max_rect(search_rect)
                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                );
                let pill_w = search_rect
                    .width()
                    .clamp(120.0, 300.0)
                    .min(search_rect.width());
                tab.render_search_box(&mut search_ui, pill_w, p);

                // Register window drag strictly on the empty toolbar space between tb and search box
                let empty_left = tb.min_rect().right() + 4.0;
                let empty_right = search_rect.right() - pill_w - 6.0;
                if empty_right > empty_left {
                    let empty_rect = egui::Rect::from_min_max(
                        egui::pos2(empty_left, bar_rect.top()),
                        egui::pos2(empty_right, bar_rect.bottom()),
                    );
                    window_drag_area(ui, empty_rect, "toolbar_drag");
                }

                if edit_mode {
                    // EDIT MODE: one card with the editor.
                    let body = draw_card(ui, cards_rect, true);
                    let mut editor_ui = ui.new_child(
                        egui::UiBuilder::default()
                            .max_rect(body)
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                    );
                    self.tabs[self.active].render_editor_card(&mut editor_ui, body, colors, None);
                    self.draw_copy_notice(&editor_ui, body, p);
                } else {
                    // VIEW MODE: whole tree on the left, selected node on the right
                    // (selection panel is hidden when there is no parsed JSON yet).
                    let tab = &mut self.tabs[self.active];
                    // The editor is hidden, so clicks and pastes must not target it.
                    tab.editor_card_rect = egui::Rect::NOTHING;
                    tab.poll_request_loading(ui.ctx());
                    tab.poll_pending_parse(ui.ctx());

                    if self.tabs[self.active].parsed.is_none() {
                        self.node_focused = false;
                        let tab_name = self.tabs[self.active].name.clone();
                        draw_card(ui, cards_rect, true);
                        let tree_body = draw_card_header(
                            ui,
                            cards_rect,
                            LucideIcon::Braces,
                            p.blue,
                            &tab_name,
                            true,
                            0.0,
                            p,
                        );
                        let mut tree_ui = ui.new_child(
                            egui::UiBuilder::default()
                                .max_rect(tree_body)
                                .layout(egui::Layout::top_down(egui::Align::LEFT)),
                        );
                        self.render_tree_card(&mut tree_ui, tree_body, colors);
                    } else {
                        let (left_rect, right_rect) = split_cards(cards_rect, left_w);
                        // A click inside a card focuses it.
                        if let Some(pos) = ui.input(|i| {
                            i.pointer
                                .any_pressed()
                                .then(|| i.pointer.interact_pos())
                                .flatten()
                        }) {
                            if right_rect.contains(pos) {
                                self.node_focused = true;
                            } else if left_rect.contains(pos) {
                                self.node_focused = false;
                            }
                        }
                        let node_focused = self.node_focused;
                        let tab_name = self.tabs[self.active].name.clone();
                        let node_title = self.tabs[self.active]
                            .selected_path
                            .clone()
                            .unwrap_or_else(|| tr(ui.ctx(), "Selection").to_string());
                        let selected_is_string = self.tabs[self.active]
                            .selected_path
                            .as_deref()
                            .and_then(|path| {
                                self.tabs[self.active]
                                    .parsed
                                    .as_ref()
                                    .and_then(|parsed| value_at_path(parsed, path))
                            })
                            .is_some_and(Value::is_string);
                        draw_card(ui, left_rect, !node_focused);
                        let tree_body = draw_card_header(
                            ui,
                            left_rect,
                            LucideIcon::Braces,
                            p.blue,
                            &tab_name,
                            !node_focused,
                            0.0,
                            p,
                        );
                        let mut tree_ui = ui.new_child(
                            egui::UiBuilder::default()
                                .max_rect(tree_body)
                                .layout(egui::Layout::top_down(egui::Align::LEFT)),
                        );
                        self.render_tree_card(&mut tree_ui, tree_body, colors);

                        draw_card(ui, right_rect, node_focused);
                        let switch_reserve = if selected_is_string {
                            escape_switch_width(ui) + 12.0
                        } else {
                            0.0
                        };
                        let node_body = draw_card_header(
                            ui,
                            right_rect,
                            LucideIcon::Route,
                            p.purple,
                            &node_title,
                            node_focused,
                            switch_reserve,
                            p,
                        );
                        let mut node_ui = ui.new_child(
                            egui::UiBuilder::default()
                                .max_rect(node_body)
                                .layout(egui::Layout::top_down(egui::Align::LEFT)),
                        );
                        // Clicking the title copies the selected node's path.
                        let header = egui::Rect::from_min_size(
                            right_rect.min,
                            egui::vec2(right_rect.width(), CARD_HEADER_H),
                        );
                        if let Some(path) = self.tabs[self.active].selected_path.clone() {
                            let copy_rect = egui::Rect::from_min_max(
                                header.min,
                                egui::pos2(
                                    (header.right() - switch_reserve).max(header.left()),
                                    header.bottom(),
                                ),
                            );
                            let resp = ui
                                .interact(
                                    copy_rect,
                                    egui::Id::new("node_title_copy"),
                                    egui::Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(tr(ui.ctx(), "Click to copy path"));
                            if resp.clicked() {
                                if let Ok(mut cb) = arboard::Clipboard::new() {
                                    let _ = cb.set_text(path);
                                }
                                let tab = &mut self.tabs[self.active];
                                tab.copy_notice = Some((
                                    tr(ui.ctx(), "Copied path").to_string(),
                                    std::time::Instant::now(),
                                ));
                                tab.copy_notice_in_node = true;
                            }
                        }
                        if selected_is_string {
                            let tab = &mut self.tabs[self.active];
                            draw_escape_switch(ui, header, tab.id, &mut tab.node_string_escaped, p);
                        }
                        self.tabs[self.active].render_node_card(&mut node_ui, node_body, colors);

                        // Register last so the divider takes priority over both cards.
                        self.render_split_handle(ui, cards_rect);
                    }
                }

                // Consume the full panel rect so egui doesn't complain
                ui.allocate_rect(full, egui::Sense::hover());
            });

        self.render_edit_modal(ctx);
        self.render_settings_panel(ctx);
        let tab = &mut self.tabs[self.active];
        tab.sync_editor_editing(ctx);
        if let Some(comparison) = &mut tab.comparison {
            comparison.right.sync_editor_editing(ctx);
        }
        if open_comparison {
            self.add_comparison_tab(ctx);
        }
    }

    fn handle_edit_history(&mut self, ctx: &egui::Context) {
        if self.edit_modal.is_some() {
            return;
        }
        let tab_id = self.id;
        let blocked = ctx.memory(|mem| {
            mem.has_focus(search_input_id(tab_id))
                || self.renaming.as_ref().is_some_and(|rename| {
                    mem.has_focus(egui::Id::new("tab_rename").with(rename.id))
                })
        });
        if blocked {
            return;
        }
        let (undo, redo) = ctx.input(|i| {
            let cmd = i.modifiers.command || i.modifiers.mac_cmd || i.modifiers.ctrl;
            let z = i.key_pressed(egui::Key::Z);
            (
                cmd && z && !i.modifiers.shift,
                cmd && z && i.modifiers.shift,
            )
        });
        if !undo && !redo {
            return;
        }
        if undo {
            self.undo_edit();
        } else {
            self.redo_edit();
        }
        ctx.input_mut(|i| {
            i.events.retain(|event| {
                !matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::Z,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.command || modifiers.mac_cmd || modifiers.ctrl
                )
            });
        });
    }

    /// ⌘F focuses the search box and selects its text.
    /// Runs the action whose shortcut was pressed this frame, if any.
    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        self.keymap.publish(ctx);
        if self.settings_open {
            self.capture_keymap_keys(ctx);
            return;
        }
        // Typing in the edit dialog gets the keys instead.
        if self.edit_modal.is_some() {
            return;
        }
        if let Some(action) = self.keymap.take_pressed(ctx) {
            self.run_action(ctx, action);
        }
    }

    fn run_action(&mut self, ctx: &egui::Context, action: Action) {
        let comparing = self.tabs[self.active].comparison.is_some();
        match action {
            Action::ToggleSidebar => {
                self.sidebar_hidden = !self.sidebar_hidden;
                self.cache_dirty = true;
            }
            Action::NewTab => self.add_tab(ctx),
            Action::CloseTab => {
                if self.tabs.len() > 1 {
                    self.close_tab(ctx, self.active);
                    // Keep ⌘W from also closing the window.
                    self.suppress_close_frames = 3;
                }
            }
            Action::NextTab | Action::PrevTab => {
                let n = self.tabs.len();
                let step = if action == Action::NextTab { 1 } else { n - 1 };
                self.activate_tab(ctx, (self.active + step) % n);
            }
            Action::ToggleEditMode => {
                if !comparing {
                    let on = !self.tabs[self.active].edit_mode;
                    self.tabs[self.active].set_edit_mode(ctx, on);
                    self.cache_dirty = true;
                }
            }
            Action::Search => {
                if !comparing {
                    self.focus_search(ctx);
                }
            }
            Action::ExpandAll => self.expand_all(),
            Action::CollapseAll => self.collapse_all(),
            Action::Format => self.format_json(ctx),
            Action::Sort => self.cycle_sort(),
            Action::Simplify => {
                if self.parsed.is_some() {
                    self.simplify_json();
                }
            }
            Action::CopyJson => self.copy_json(ctx),
            Action::CopyMinified => self.copy_minified_with_notice(ctx),
            Action::Compare => self.add_comparison_tab(ctx),
            Action::Clear => self.clear_document(),
            Action::Settings => {
                self.settings_open = !self.settings_open;
                self.keymap_recording = None;
                self.keymap_note = None;
                if self.settings_open {
                    ctx.memory_mut(|m| {
                        if let Some(id) = m.focused() {
                            m.surrender_focus(id);
                        }
                    });
                }
            }
        }
    }

    /// After ⌘W closes a tab, ignore the window close request it can also trigger.
    fn handle_tab_shortcuts(&mut self, ctx: &egui::Context) {
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        if self.suppress_close_frames > 0 {
            if close_requested {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            self.suppress_close_frames -= 1;
        }
    }

    fn open_dropped_files(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.raw.dropped_files.is_empty()) {
            return;
        }
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        for file in files {
            let Some(path) = file.path else {
                continue;
            };
            let Ok(content) = std::fs::read_to_string(&path) else {
                continue;
            };
            self.add_empty_tab(ctx);
            self.tabs[self.active].replace_document_auto(content, true, ctx);
        }
    }
}

pub(super) const TOP_ROW_H: f32 = 32.0;
/// Space between the two cards; the split handle sits in it.
pub(super) const CARD_GAP: f32 = 8.0;
pub(super) const CARD_RADIUS: u8 = 10;

/// Splits the card area at `left_w`, leaving `CARD_GAP` between the two cards.
pub(super) fn split_cards(rect: egui::Rect, left_w: f32) -> (egui::Rect, egui::Rect) {
    let x = (rect.left() + left_w).round();
    let left = egui::Rect::from_min_max(rect.min, egui::pos2(x - CARD_GAP * 0.5, rect.bottom()));
    let right = egui::Rect::from_min_max(egui::pos2(x + CARD_GAP * 0.5, rect.top()), rect.max);
    (left, right)
}

/// Paints a clean solid card and returns its body rect.
pub(super) fn draw_card(ui: &egui::Ui, rect: egui::Rect, focused: bool) -> egui::Rect {
    let radius = egui::CornerRadius::same(CARD_RADIUS);
    let painter = ui.painter();
    let dark = ui.visuals().dark_mode;
    let p = UiColors::new(dark);

    // Subtle elevation shadow painted on the layer so it isn't clipped at panel edges.
    let shadow_painter = ui.ctx().layer_painter(ui.layer_id());
    let shadow_alpha = match (dark, focused) {
        (false, true) => 12,
        (false, false) => 6,
        (true, true) => 48,
        (true, false) => 28,
    };
    shadow_painter.add(
        egui::epaint::Shadow {
            offset: [0, 1],
            blur: 5,
            spread: 0,
            color: egui::Color32::from_black_alpha(shadow_alpha),
        }
        .as_shape(rect, radius),
    );

    let fill = match (dark, focused) {
        (false, true) => p.surface,
        (false, false) => egui::Color32::from_rgb(250, 251, 252),
        (true, true) => p.surface,
        (true, false) => egui::Color32::from_rgb(26, 27, 30),
    };
    let border = match (dark, focused) {
        (false, true) => egui::Color32::from_rgb(212, 216, 224),
        (false, false) => p.border,
        (true, true) => egui::Color32::from_rgb(60, 63, 72),
        (true, false) => p.border,
    };
    painter.rect(
        rect,
        radius,
        fill,
        egui::Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );

    // Inset the body so square content backgrounds stay clear of the rounded border.
    egui::Rect::from_min_max(
        egui::pos2(rect.left() + 2.0, rect.top() + 8.0),
        egui::pos2(rect.right() - 2.0, rect.bottom() - 6.0),
    )
}

pub(super) const CARD_HEADER_H: f32 = 32.0;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_card_header(
    ui: &egui::Ui,
    rect: egui::Rect,
    icon: LucideIcon,
    icon_color: egui::Color32,
    title: &str,
    focused: bool,
    right_reserve: f32,
    p: UiColors,
) -> egui::Rect {
    let painter = ui.painter();
    let title_color = if focused { p.text } else { p.muted };
    let icon_color = if focused {
        icon_color
    } else {
        icon_color.gamma_multiply(0.7)
    };

    let header = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), CARD_HEADER_H));
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(header.left() + 18.0, header.center().y),
        egui::vec2(14.0, 14.0),
    );
    draw_lucide_icon(painter, icon_rect, icon, icon_color);
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(icon_rect.right() + 8.0, header.top()),
        egui::pos2(
            (header.right() - 12.0 - right_reserve).max(icon_rect.right() + 8.0),
            header.bottom(),
        ),
    );
    let galley = ui.fonts(|f| {
        let mut job = egui::text::LayoutJob::simple_singleline(
            title.to_owned(),
            egui::FontId::proportional(13.0),
            title_color,
        );
        job.wrap.max_width = text_rect.width().max(0.0);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        f.layout_job(job)
    });
    painter.with_clip_rect(text_rect).galley(
        egui::pos2(
            text_rect.left(),
            text_rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        title_color,
    );

    // Inset the body so square content backgrounds stay clear of the rounded border.
    egui::Rect::from_min_max(
        egui::pos2(rect.left() + 2.0, header.bottom()),
        egui::pos2(rect.right() - 2.0, rect.bottom() - 6.0),
    )
}

/// Lets empty chrome move the window; double-click toggles maximize.
pub(super) fn window_drag_area(ui: &egui::Ui, rect: egui::Rect, salt: &str) {
    let resp = ui.interact(rect, egui::Id::new(salt), egui::Sense::click_and_drag());
    if resp.drag_started() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if resp.double_clicked() {
        let is_max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
    }
}

/// Rounds to whole physical pixels, so edges stay crisp while animating.
pub(super) fn snap_to_pixels(ctx: &egui::Context, v: f32) -> f32 {
    let ppp = ctx.pixels_per_point();
    (v * ppp).round() / ppp
}
