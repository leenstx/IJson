use eframe::egui;
use serde_json::Value;
use std::collections::HashSet;

use crate::compare::Comparison;
use crate::fold::{apply_view_edit, build_view, shift_folds, FoldSpan, ViewCommit, ViewLine};
use crate::model::{
    collapse_beyond_depth, collect_all_expandable_paths, delete_value_at_path,
    is_minimal_json_value, is_request_candidate, parent_path, search_recursive,
    simplify_json_value, sort_json_value, to_minimal_json_value, to_pretty_json, try_request_json,
    try_unescape_json, update_value_at_path, EditModalState, Indentation, ParseError, SortMode,
    ValueTypeTag,
};
use crate::tree::FlatTreeCache;

pub(crate) const TAB_RAIL_WIDTH: f32 = 200.0;

pub(crate) struct RequestLoadingState {
    pub(crate) target_url: String,
    pub(crate) raw_text: String,
    pub(crate) for_editor_paste: bool,
    pub(crate) receiver: std::sync::mpsc::Receiver<Result<String, String>>,
}

/// Documents at or above this byte size are parsed, pretty-printed, and collapsed
/// on a background thread so the UI thread stays responsive on multi-megabyte JSON.
pub(crate) const ASYNC_PARSE_THRESHOLD_BYTES: usize = 512 * 1024;

pub(crate) struct ParseJobResult {
    pub(crate) generation: u64,
    pub(crate) parsed: Option<Value>,
    pub(crate) parse_error: Option<ParseError>,
    pub(crate) final_text: String,
    pub(crate) collapsed: HashSet<String>,
    pub(crate) auto_switch_edit_on_err: bool,
}

pub(crate) struct PendingParse {
    pub(crate) generation: u64,
    pub(crate) byte_len: usize,
    pub(crate) receiver: std::sync::mpsc::Receiver<ParseJobResult>,
}

/// Key and result of the last editor layout. Uses O(1) version keys (`revision`,
/// `fold_version`, `text_len`) instead of O(N) full-string equality on every frame.
pub(crate) struct EditorGalleyCache {
    pub(crate) revision: u64,
    pub(crate) fold_version: u64,
    pub(crate) text_len: usize,
    pub(crate) colors: crate::theme::ThemeColors,
    pub(crate) line_height: f32,
    pub(crate) glyph_width: f32,
    pub(crate) pixels_per_point: f32,
    pub(crate) galley: std::sync::Arc<eframe::egui::Galley>,
}

pub(crate) struct JsonTab {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) auto_name: String,
    pub(crate) pinned: bool,
    /// Set by document edits. The app folds this into the session dirty flag.
    pub(crate) dirty: bool,
    pub(crate) comparison: Option<Box<Comparison>>,
    pub(crate) revision: u64,
    pub(crate) fold_version: u64,
    pub(crate) collapse_version: u64,
    pub(crate) node_collapse_version: u64,

    pub(crate) input: String,
    // User text before key sorting, so "Original" can restore editor and tree together.
    pub(crate) source_input: String,
    pub(crate) applying_sort: bool,
    pub(crate) parsed: Option<Value>,
    pub(crate) parse_error: Option<ParseError>,

    pub(crate) collapsed: HashSet<String>,
    pub(crate) current_depth: usize,
    pub(crate) sort_mode: SortMode,
    pub(crate) tree_cache: FlatTreeCache,
    pub(crate) node_tree_cache: FlatTreeCache,

    pub(crate) search_query: String,
    pub(crate) search_matches: Vec<String>,
    pub(crate) search_match_set: HashSet<String>,
    pub(crate) search_index: usize,
    /// Edit mode: match ranges (char indices) in `editor_view`, the current one, and
    /// what they were computed from `(query, view_len, revision, fold_version)`.
    pub(crate) editor_hits: Vec<(usize, usize)>,
    pub(crate) editor_hit_index: usize,
    pub(crate) editor_hits_key: Option<(String, usize, u64, u64)>,
    /// Scroll the current editor match into view on the next frame.
    pub(crate) reveal_editor_hit: bool,
    pub(crate) reveal_search_match: bool,

    pub(crate) selected_path: Option<String>,
    pub(crate) edit_modal: Option<EditModalState>,
    pub(crate) editor_scroll_x: f32,
    /// Vertical editor offset from the last frame.
    pub(crate) editor_scroll_y: f32,
    /// Largest vertical editor offset from the last frame.
    pub(crate) editor_scroll_max_y: f32,
    /// Vertical scroll requested by compare mode's Cmd+scroll sync.
    pub(crate) editor_sync_scroll: f32,
    pub(crate) reset_editor_scroll: bool,
    pub(crate) editor_content_width: f32,
    pub(crate) tree_scroll_x: f32,
    pub(crate) tree_content_width: f32,
    /// Tree rows that fit in the tree card, measured while drawing; 0 until measured.
    pub(crate) tree_fit_rows: usize,
    pub(crate) editor_last_interaction: f64,
    // True after the user clicks into the editor, until they click outside it.
    pub(crate) editor_editing: bool,
    pub(crate) editor_card_rect: egui::Rect,
    // Folded projection of `input`. TextEdit edits this, then the change is mapped back.
    pub(crate) editor_view: String,
    pub(crate) editor_built: String,
    pub(crate) editor_map: Vec<ViewLine>,
    pub(crate) editor_spans: Vec<FoldSpan>,
    pub(crate) editor_folds: HashSet<usize>,
    /// Source lines where a foldable block starts (from `editor_spans`).
    pub(crate) editor_fold_starts: HashSet<usize>,
    /// Highlighted editor layout, reused while the text and style are unchanged.
    pub(crate) editor_galley_cache: Option<EditorGalleyCache>,
    /// Edit mode shows only the text editor; View mode shows the tree and the selected node.
    pub(crate) edit_mode: bool,
    pub(crate) indentation: Indentation,
    /// Right-hand tree in View mode: its own fold state and highlighted row.
    pub(crate) node_root_path: Option<String>,
    pub(crate) node_collapsed: HashSet<String>,
    pub(crate) node_selected_path: Option<String>,
    pub(crate) node_scroll_x: f32,
    pub(crate) node_content_width: f32,
    /// When the right-hand panel displays a primitive string, whether to show it JSON-escaped.
    pub(crate) node_string_escaped: bool,
    /// Whether the copy badge belongs to the right-hand panel.
    pub(crate) copy_notice_in_node: bool,
    pub(crate) request_loading: Option<RequestLoadingState>,
    pub(crate) parse_generation: u64,
    pub(crate) pending_parse: Option<PendingParse>,
    pub(crate) copy_notice: Option<(String, std::time::Instant)>,
    pub(crate) copied_full_at: Option<std::time::Instant>,
    pub(crate) copied_minified_at: Option<std::time::Instant>,

    undo_past: Vec<String>,
    undo_future: Vec<String>,
    undo_pending: Option<String>,
    undo_coalesce: bool,
    undo_at: Option<std::time::Instant>,
}

impl JsonTab {
    pub(crate) fn empty(id: u64, name: String, indentation: Indentation) -> Self {
        let mut tab = Self {
            id,
            auto_name: name.clone(),
            name,
            pinned: false,
            dirty: false,
            comparison: None,
            revision: 0,
            fold_version: 0,
            collapse_version: 0,
            node_collapse_version: 0,
            input: String::new(),
            source_input: String::new(),
            applying_sort: false,
            parsed: None,
            parse_error: None,
            collapsed: HashSet::new(),
            current_depth: 1,
            sort_mode: SortMode::None,
            tree_cache: FlatTreeCache::default(),
            node_tree_cache: FlatTreeCache::default(),
            search_query: String::new(),
            search_matches: Vec::new(),
            search_match_set: HashSet::new(),
            search_index: 0,
            editor_hits: Vec::new(),
            editor_hit_index: 0,
            editor_hits_key: None,
            reveal_editor_hit: false,
            reveal_search_match: false,
            selected_path: None,
            edit_modal: None,
            editor_scroll_x: 0.0,
            editor_scroll_y: 0.0,
            editor_scroll_max_y: 0.0,
            editor_sync_scroll: 0.0,
            reset_editor_scroll: false,
            editor_content_width: 0.0,
            tree_scroll_x: 0.0,
            tree_content_width: 0.0,
            tree_fit_rows: 0,
            editor_last_interaction: 0.0,
            editor_editing: false,
            editor_card_rect: egui::Rect::NOTHING,
            editor_view: String::new(),
            editor_built: String::new(),
            editor_map: Vec::new(),
            editor_spans: Vec::new(),
            editor_folds: HashSet::new(),
            editor_fold_starts: HashSet::new(),
            editor_galley_cache: None,
            edit_mode: false,
            indentation,
            node_root_path: None,
            node_collapsed: HashSet::new(),
            node_selected_path: None,
            node_scroll_x: 0.0,
            node_content_width: 0.0,
            node_string_escaped: true,
            copy_notice_in_node: false,
            request_loading: None,
            parse_generation: 0,
            pending_parse: None,
            copy_notice: None,
            copied_full_at: None,
            copied_minified_at: None,
            undo_past: Vec::new(),
            undo_future: Vec::new(),
            undo_pending: None,
            undo_coalesce: false,
            undo_at: None,
        };
        tab.parse_input(true);
        tab.dirty = false;
        tab
    }

    pub(crate) fn bump_collapse(&mut self) {
        self.collapse_version = self.collapse_version.wrapping_add(1);
    }

    pub(crate) fn bump_node_collapse(&mut self) {
        self.node_collapse_version = self.node_collapse_version.wrapping_add(1);
    }

    pub(crate) fn reparse(&mut self) {
        self.parse_input(true);
        self.note_source_input();
        self.dirty = true;
    }

    pub(crate) fn note_source_input(&mut self) {
        if !self.applying_sort {
            self.source_input = self.input.clone();
        }
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo_past.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.undo_future.is_empty()
    }

    /// Snapshot the current text before a change. Typing within 800ms shares one step.
    fn remember_before_edit(&mut self, coalesce_typing: bool) {
        let now = std::time::Instant::now();
        let burst = coalesce_typing
            && self.undo_coalesce
            && self
                .undo_at
                .is_some_and(|at| now.duration_since(at) < std::time::Duration::from_millis(800));
        self.undo_at = Some(now);
        if burst {
            return;
        }
        self.undo_pending = Some(self.input.clone());
        self.undo_coalesce = coalesce_typing;
    }

    fn note_edit_applied(&mut self) {
        let Some(prev) = self.undo_pending.take() else {
            return;
        };
        if prev == self.input {
            return;
        }
        self.undo_past.push(prev);
        if self.undo_past.len() > 40 {
            let extra = self.undo_past.len() - 40;
            self.undo_past.drain(0..extra);
        }
        self.undo_future.clear();
    }

    pub(crate) fn undo_edit(&mut self) {
        self.undo_coalesce = false;
        self.undo_pending = None;
        let Some(prev) = self.undo_past.pop() else {
            return;
        };
        self.undo_future.push(self.input.clone());
        self.restore_input(prev);
    }

    pub(crate) fn redo_edit(&mut self) {
        self.undo_coalesce = false;
        self.undo_pending = None;
        let Some(next) = self.undo_future.pop() else {
            return;
        };
        self.undo_past.push(self.input.clone());
        self.restore_input(next);
    }

    fn restore_input(&mut self, text: String) {
        self.input = text;
        self.applying_sort = false;
        self.parse_input(false);
        self.note_source_input();
        self.dirty = true;
    }

    pub(crate) fn clear_document(&mut self) {
        self.remember_before_edit(false);
        self.editor_folds.clear();
        self.input.clear();
        self.reparse();
        self.editor_scroll_x = 0.0;
        self.reset_editor_scroll = true;
        self.note_edit_applied();
    }

    fn apply_parsed_value(&mut self, value: Value, text: String, reset_collapse: bool) {
        self.parse_generation = self.parse_generation.wrapping_add(1);
        self.pending_parse = None;
        self.revision = self.revision.wrapping_add(1);
        self.input = text;
        self.parsed = Some(value);
        self.parse_error = None;
        if reset_collapse {
            self.node_root_path = None;
            self.node_collapsed.clear();
            self.bump_node_collapse();
            let fit = if self.tree_fit_rows > 0 {
                self.tree_fit_rows
            } else {
                39
            };
            let fits = self
                .parsed
                .as_ref()
                .is_some_and(|v| tree_row_count(v, fit + 1) <= fit);
            if fits {
                self.collapsed.clear();
                self.bump_collapse();
            } else {
                self.expand_to_depth(self.current_depth);
            }
        }
        self.note_source_input();
        self.rebuild_editor_view();
        self.dirty = true;
    }

    pub(crate) fn replace_document(&mut self, text: String) {
        self.remember_before_edit(false);
        let parsed = match serde_json::from_str::<Value>(&text) {
            Ok(Value::String(ref s)) => {
                let trimmed = s.trim();
                if (trimmed.starts_with('{') && trimmed.ends_with('}'))
                    || (trimmed.starts_with('[') && trimmed.ends_with(']'))
                {
                    try_unescape_json(&text).or_else(|| {
                        serde_json::from_str::<Value>(trimmed)
                            .ok()
                            .map(|v| (v, trimmed.to_string()))
                    })
                } else {
                    Some((Value::String(s.clone()), text.clone()))
                }
            }
            Ok(v) => Some((v, text.clone())),
            Err(_) => try_unescape_json(&text),
        };

        self.editor_folds.clear();
        if let Some((v, unescaped)) = parsed {
            let pretty = to_pretty_json(&v, self.indentation).unwrap_or(unescaped);
            self.apply_parsed_value(v, pretty, true);
        } else {
            self.input = text;
            self.reparse();
        }
        self.editor_scroll_x = 0.0;
        self.reset_editor_scroll = true;
        self.note_edit_applied();
    }

    pub(crate) fn parse_input(&mut self, reset_collapse: bool) {
        self.parse_generation = self.parse_generation.wrapping_add(1);
        self.pending_parse = None;
        self.revision = self.revision.wrapping_add(1);
        if self.input.trim().is_empty() {
            self.parsed = None;
            self.parse_error = None;
            if reset_collapse {
                self.collapsed.clear();
                self.node_root_path = None;
                self.node_collapsed.clear();
                self.bump_collapse();
                self.bump_node_collapse();
            }
            self.rebuild_editor_view();
            return;
        }

        match serde_json::from_str::<Value>(&self.input) {
            Ok(v) => {
                self.parsed = Some(v);
                self.parse_error = None;
                if reset_collapse {
                    self.node_root_path = None;
                    self.node_collapsed.clear();
                    self.bump_node_collapse();
                    let fit = if self.tree_fit_rows > 0 {
                        self.tree_fit_rows
                    } else {
                        39
                    };
                    let fits = self
                        .parsed
                        .as_ref()
                        .is_some_and(|v| tree_row_count(v, fit + 1) <= fit);
                    if fits {
                        self.collapsed.clear();
                        self.bump_collapse();
                        self.dirty = true;
                    } else {
                        self.expand_to_depth(self.current_depth);
                    }
                }
            }
            Err(e) => {
                self.parse_error = Some(ParseError {
                    message: e.to_string(),
                    line: e.line(),
                    column: e.column(),
                });
                self.parsed = None;
                self.node_root_path = None;
                self.node_collapsed.clear();
                self.bump_node_collapse();
            }
        }
        self.rebuild_editor_view();
    }

    pub(crate) fn rebuild_editor_view(&mut self) {
        let (view, map, spans) = build_view(&self.input, &self.editor_folds);
        self.editor_spans = spans;
        self.editor_fold_starts = self.editor_spans.iter().map(|s| s.start_line).collect();
        let starts = &self.editor_fold_starts;
        self.editor_folds.retain(|start| starts.contains(start));
        self.editor_map = map;
        self.editor_view = view.clone();
        self.editor_built = view;
        self.fold_version = self.fold_version.wrapping_add(1);
    }

    pub(crate) fn toggle_editor_fold(&mut self, start_line: usize) {
        if !self.editor_folds.remove(&start_line) {
            self.editor_folds.insert(start_line);
        }
        self.rebuild_editor_view();
        self.dirty = true;
    }

    pub(crate) fn commit_editor_view(&mut self, format_after_paste: bool) {
        if self.editor_view == self.editor_built {
            return;
        }
        self.remember_before_edit(!format_after_paste);
        match apply_view_edit(
            &self.input,
            &self.editor_map,
            &self.editor_built,
            &self.editor_view,
        ) {
            ViewCommit::Unchanged => {}
            ViewCommit::Restore => {
                self.editor_view = self.editor_built.clone();
            }
            ViewCommit::Applied {
                source,
                src_lo,
                src_hi,
                new_line_count,
                expand,
            } => {
                shift_folds(
                    &mut self.editor_folds,
                    src_lo,
                    src_hi,
                    new_line_count,
                    &expand,
                );
                if source != self.input {
                    self.input = source;
                    self.reparse();
                    if format_after_paste {
                        if self.parsed.is_none() {
                            if let Some((v, unescaped)) = try_unescape_json(&self.input) {
                                let pretty =
                                    to_pretty_json(&v, self.indentation).unwrap_or(unescaped);
                                self.apply_parsed_value(v, pretty, true);
                            }
                        } else {
                            self.format_current();
                        }
                    }
                } else {
                    self.rebuild_editor_view();
                }
            }
        }
        self.note_edit_applied();
    }

    pub(crate) fn format_json(&mut self, ctx: &egui::Context) {
        if self.input.trim().is_empty() {
            return;
        }
        self.indentation = Indentation::current(ctx);
        self.remember_before_edit(false);
        if self.parsed.is_none() {
            if let Some((v, unescaped)) = try_unescape_json(&self.input) {
                let pretty = to_pretty_json(&v, self.indentation).unwrap_or(unescaped);
                self.editor_folds.clear();
                self.apply_parsed_value(v, pretty, true);
                self.editor_scroll_x = 0.0;
                self.reset_editor_scroll = true;
                self.note_edit_applied();
                return;
            } else if is_request_candidate(&self.input) {
                self.start_request_loading(self.input.clone(), false, ctx);
                return;
            }
        }
        self.format_current();
        self.note_edit_applied();
    }

    pub(crate) fn set_indentation(&mut self, indent: Indentation) {
        if self.indentation == indent {
            return;
        }
        self.indentation = indent;
        self.tree_content_width = 0.0;
        self.editor_content_width = 0.0;
        let formatted_opt = self
            .parsed
            .as_ref()
            .and_then(|v| to_pretty_json(v, self.indentation).ok())
            .or_else(|| {
                serde_json::from_str::<Value>(&self.input)
                    .ok()
                    .and_then(|v| to_pretty_json(&v, self.indentation).ok())
            });
        if let Some(formatted) = formatted_opt {
            if formatted != self.input {
                self.editor_folds.clear();
                self.input = formatted;
                self.revision = self.revision.wrapping_add(1);
                self.note_source_input();
                self.rebuild_editor_view();
                self.dirty = true;
            }
        }
        if let Some(comp) = &mut self.comparison {
            comp.right.set_indentation(indent);
        }
    }

    fn format_current(&mut self) {
        if let Some(v) = &self.parsed {
            if let Ok(formatted) = to_pretty_json(v, self.indentation) {
                if formatted != self.input {
                    self.editor_folds.clear();
                    self.input = formatted;
                    self.revision = self.revision.wrapping_add(1);
                    self.note_source_input();
                    self.rebuild_editor_view();
                    self.dirty = true;
                    self.editor_scroll_x = 0.0;
                    self.reset_editor_scroll = true;
                }
            }
        }
    }

    /// Copies the document as minified JSON without changing the editor.
    pub(crate) fn copy_minified(&mut self) -> bool {
        let Some(minified) = self
            .parsed
            .as_ref()
            .and_then(|v| serde_json::to_string(v).ok())
        else {
            return false;
        };
        arboard::Clipboard::new()
            .and_then(|mut cb| cb.set_text(minified))
            .is_ok()
    }

    pub(crate) fn simplify_json(&mut self) {
        let Some(value) = &self.parsed else {
            return;
        };
        let target = if is_minimal_json_value(value) {
            simplify_json_value(value)
        } else {
            to_minimal_json_value(value)
        };
        if let Ok(text) = to_pretty_json(&target, self.indentation) {
            if text != self.input {
                self.remember_before_edit(false);
                self.editor_folds.clear();
                self.apply_parsed_value(target, text, true);
                self.editor_scroll_x = 0.0;
                self.reset_editor_scroll = true;
                self.selected_path = None;
                self.update_search();
                self.note_edit_applied();
            }
        }
    }

    pub(crate) fn apply_sort(&mut self) {
        let source = if self.source_input.trim().is_empty() {
            self.input.clone()
        } else {
            self.source_input.clone()
        };
        if source.trim().is_empty() {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(&source) else {
            return;
        };

        self.remember_before_edit(false);
        self.applying_sort = true;
        self.editor_folds.clear();
        let (final_val, formatted) = if self.sort_mode == SortMode::None {
            let text = to_pretty_json(&v, self.indentation).unwrap_or(source);
            (v, text)
        } else {
            let sorted = sort_json_value(&v, self.sort_mode);
            let text = to_pretty_json(&sorted, self.indentation).unwrap_or_default();
            (sorted, text)
        };
        self.input = formatted;
        self.parsed = Some(final_val);
        self.parse_error = None;
        self.revision = self.revision.wrapping_add(1);
        self.rebuild_editor_view();
        self.editor_scroll_x = 0.0;
        self.reset_editor_scroll = true;
        self.dirty = true;
        self.applying_sort = false;
        self.note_edit_applied();
    }

    pub(crate) fn expand_all(&mut self) {
        if !self.collapsed.is_empty() {
            self.collapsed.clear();
            self.bump_collapse();
            self.dirty = true;
        }
    }

    pub(crate) fn collapse_all(&mut self) {
        if let Some(v) = &self.parsed {
            self.collapsed.clear();
            collect_all_expandable_paths(v, "$", &mut self.collapsed);
            self.bump_collapse();
            self.dirty = true;
        }
    }

    pub(crate) fn expand_to_depth(&mut self, target_depth: usize) {
        self.current_depth = target_depth;
        if let Some(v) = &self.parsed {
            self.collapsed.clear();
            collapse_beyond_depth(v, "$", 0, target_depth, &mut self.collapsed);
            self.bump_collapse();
            self.dirty = true;
        }
    }

    pub(crate) fn expand_ancestors(&mut self, path: &str) {
        let mut cur = parent_path(path);
        let mut changed = false;
        while let Some(p) = cur {
            if self.collapsed.remove(&p) {
                changed = true;
            }
            cur = parent_path(&p);
        }
        if changed {
            self.bump_collapse();
        }
    }

    pub(crate) fn update_search(&mut self) {
        self.search_matches.clear();
        self.search_match_set.clear();
        self.search_index = 0;
        self.reveal_search_match = false;
        self.dirty = true;
        let q = self.search_query.trim().to_lowercase();
        if q.is_empty() {
            return;
        }

        if let Some(v) = &self.parsed {
            search_recursive(v, "$", &q, &mut self.search_matches);
            self.search_match_set = self.search_matches.iter().cloned().collect();

            let mut changed = false;
            for path in &self.search_matches {
                let mut cur = parent_path(path);
                while let Some(p) = cur {
                    if self.collapsed.remove(&p) {
                        changed = true;
                    }
                    cur = parent_path(&p);
                }
            }
            if changed {
                self.bump_collapse();
            }

            if !self.search_matches.is_empty() {
                self.selected_path = Some(self.search_matches[0].clone());
                self.reveal_search_match = true;
            }
        }
    }

    /// Recomputes editor matches when the query, text, or fold state changed.
    pub(crate) fn refresh_editor_hits(&mut self) {
        let query = self.search_query.trim().to_lowercase();
        let key = (
            query.clone(),
            self.editor_view.len(),
            self.revision,
            self.fold_version,
        );
        if self.editor_hits_key.as_ref() == Some(&key) {
            return;
        }
        let query_changed = self.editor_hits_key.as_ref().map(|k| &k.0) != Some(&query);
        self.editor_hits_key = Some(key);
        self.editor_hits.clear();
        if query.is_empty() {
            self.editor_hit_index = 0;
            return;
        }

        // Fast zero-allocation ASCII path (handles >99% of JSON search queries).
        if self.editor_view.is_ascii() && query.is_ascii() {
            let hay = self.editor_view.as_bytes();
            let needle = query.as_bytes();
            let nlen = needle.len();
            if nlen <= hay.len() {
                let first = needle[0];
                let mut i = 0;
                let limit = hay.len() - nlen;
                while i <= limit && self.editor_hits.len() < 10_000 {
                    if hay[i].to_ascii_lowercase() == first
                        && hay[i..i + nlen].eq_ignore_ascii_case(needle)
                    {
                        self.editor_hits.push((i, i + nlen));
                        i += nlen;
                    } else {
                        i += 1;
                    }
                }
            }
        } else {
            let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
            let text: Vec<char> = self.editor_view.chars().map(lower).collect();
            let needle: Vec<char> = query.chars().map(lower).collect();
            let mut i = 0;
            while i + needle.len() <= text.len() && self.editor_hits.len() < 10_000 {
                if text[i..i + needle.len()] == needle[..] {
                    self.editor_hits.push((i, i + needle.len()));
                    i += needle.len();
                } else {
                    i += 1;
                }
            }
        }

        if query_changed || self.editor_hit_index >= self.editor_hits.len() {
            self.editor_hit_index = 0;
            self.reveal_editor_hit = query_changed && !self.editor_hits.is_empty();
        }
    }

    /// Number of matches and the current one, for whichever view is showing.
    pub(crate) fn search_status(&self) -> (usize, usize) {
        if self.edit_mode {
            (self.editor_hits.len(), self.editor_hit_index)
        } else {
            (self.search_matches.len(), self.search_index)
        }
    }

    pub(crate) fn search_next(&mut self) {
        if self.edit_mode {
            if !self.editor_hits.is_empty() {
                self.editor_hit_index = (self.editor_hit_index + 1) % self.editor_hits.len();
                self.reveal_editor_hit = true;
            }
            return;
        }
        if self.search_matches.is_empty() {
            return;
        }
        self.search_index = (self.search_index + 1) % self.search_matches.len();
        self.selected_path = Some(self.search_matches[self.search_index].clone());
        self.reveal_search_match = true;
        self.dirty = true;
    }

    pub(crate) fn search_prev(&mut self) {
        if self.edit_mode {
            let n = self.editor_hits.len();
            if n > 0 {
                self.editor_hit_index = (self.editor_hit_index + n - 1) % n;
                self.reveal_editor_hit = true;
            }
            return;
        }
        if self.search_matches.is_empty() {
            return;
        }
        self.search_index = if self.search_index == 0 {
            self.search_matches.len() - 1
        } else {
            self.search_index - 1
        };
        self.selected_path = Some(self.search_matches[self.search_index].clone());
        self.reveal_search_match = true;
        self.dirty = true;
    }

    pub(crate) fn open_edit_modal(&mut self, path: &str, key_label: &str, val: &Value) {
        let (input_text, target_type) = match val {
            Value::String(s) => (string_to_editable(s), ValueTypeTag::String),
            Value::Number(n) => (n.to_string(), ValueTypeTag::Number),
            Value::Bool(b) => (b.to_string(), ValueTypeTag::Bool),
            Value::Null => ("null".to_string(), ValueTypeTag::Null),
            _ => (
                serde_json::to_string_pretty(val).unwrap_or_default(),
                ValueTypeTag::RawJson,
            ),
        };

        self.edit_modal = Some(EditModalState {
            path: path.to_string(),
            key_label: key_label.to_string(),
            input_text,
            target_type,
            error: None,
        });
    }

    pub(crate) fn commit_edit_modal(&mut self) -> bool {
        let Some(modal) = self.edit_modal.as_ref() else {
            return false;
        };
        let path = modal.path.clone();
        let parsed_val: Result<Value, String> = match modal.target_type {
            ValueTypeTag::String => Ok(Value::String(editable_to_string(&modal.input_text))),
            ValueTypeTag::Number => {
                let s = modal.input_text.trim();
                if let Ok(n) = s.parse::<i64>() {
                    Ok(Value::Number(n.into()))
                } else if let Ok(n) = s.parse::<u64>() {
                    Ok(Value::Number(n.into()))
                } else if let Ok(f) = s.parse::<f64>() {
                    serde_json::Number::from_f64(f)
                        .map(Value::Number)
                        .ok_or_else(|| "Invalid float number".to_string())
                } else {
                    Err("Enter a valid number".to_string())
                }
            }
            ValueTypeTag::Bool => match modal.input_text.trim().to_lowercase().as_str() {
                "true" | "1" => Ok(Value::Bool(true)),
                "false" | "0" => Ok(Value::Bool(false)),
                _ => Err("Choose true or false".to_string()),
            },
            ValueTypeTag::Null => Ok(Value::Null),
            ValueTypeTag::RawJson => serde_json::from_str::<Value>(&modal.input_text)
                .or_else(|_| {
                    try_unescape_json(&modal.input_text)
                        .map(|(v, _)| v)
                        .ok_or_else(|| "Invalid JSON".to_string())
                })
                .map_err(|e| e.to_string()),
        };

        match parsed_val {
            Ok(new_val) => {
                if let Some(mut root) = self.parsed.take() {
                    let ok = update_value_at_path(&mut root, &path, new_val);
                    if ok {
                        self.remember_before_edit(false);
                        self.editor_folds.clear();
                        self.input = to_pretty_json(&root, self.indentation).unwrap_or_default();
                        self.parsed = Some(root);
                        self.revision = self.revision.wrapping_add(1);
                        self.note_source_input();
                        self.rebuild_editor_view();
                        self.dirty = true;
                        self.edit_modal = None;
                        self.note_edit_applied();
                        return true;
                    }
                    self.parsed = Some(root);
                }
                if let Some(modal) = &mut self.edit_modal {
                    modal.error = Some("Could not update this node".to_string());
                }
                false
            }
            Err(err) => {
                if let Some(modal) = &mut self.edit_modal {
                    modal.error = Some(err);
                }
                false
            }
        }
    }

    pub(crate) fn delete_node_at(&mut self, path: &str) {
        if let Some(mut root) = self.parsed.take() {
            let ok = delete_value_at_path(&mut root, path);
            if ok {
                self.remember_before_edit(false);
                self.editor_folds.clear();
                self.input = to_pretty_json(&root, self.indentation).unwrap_or_default();
                self.parsed = Some(root);
                self.revision = self.revision.wrapping_add(1);
                self.note_source_input();
                self.rebuild_editor_view();
                self.dirty = true;
                self.note_edit_applied();
            } else {
                self.parsed = Some(root);
            }
        }
    }

    pub(crate) fn start_request_loading(
        &mut self,
        text: String,
        for_editor_paste: bool,
        ctx: &egui::Context,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        let trimmed = text.trim();
        let target_url = if trimmed.starts_with("curl") {
            shlex::split(trimmed)
                .and_then(|args| {
                    args.into_iter()
                        .find(|a| a.starts_with("http://") || a.starts_with("https://"))
                })
                .unwrap_or_else(|| "curl request".to_string())
        } else {
            trimmed.to_string()
        };

        let text_clone = text.clone();
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            let res = try_request_json(&text_clone)
                .map(|(_, s)| s)
                .ok_or_else(|| "Failed".to_string());
            let _ = tx.send(res);
            ctx_clone.request_repaint();
        });

        self.request_loading = Some(RequestLoadingState {
            target_url,
            raw_text: text,
            for_editor_paste,
            receiver: rx,
        });
    }

    /// Replaces the document synchronously for small payloads (<512KB) or parses,
    /// unescapes, pretty-prints, and computes initial fold state on a background thread
    /// for large payloads so the UI thread never freezes.
    pub(crate) fn replace_document_auto(
        &mut self,
        text: String,
        auto_switch_edit_on_err: bool,
        ctx: &egui::Context,
    ) {
        if text.len() < ASYNC_PARSE_THRESHOLD_BYTES {
            self.replace_document(text);
            if auto_switch_edit_on_err && self.parse_error.is_some() {
                self.set_edit_mode(ctx, true);
            }
            return;
        }

        self.remember_before_edit(false);
        self.editor_folds.clear();
        self.parse_generation = self.parse_generation.wrapping_add(1);
        let generation = self.parse_generation;
        let byte_len = text.len();
        self.parsed = None;
        self.parse_error = None;
        self.editor_scroll_x = 0.0;
        self.reset_editor_scroll = true;

        let (tx, rx) = std::sync::mpsc::channel();
        let indentation = self.indentation;
        let fit_rows = if self.tree_fit_rows > 0 {
            self.tree_fit_rows
        } else {
            39
        };
        let depth = self.current_depth;
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            let res = parse_document_off_thread(
                text,
                indentation,
                fit_rows,
                depth,
                generation,
                auto_switch_edit_on_err,
            );
            let _ = tx.send(res);
            ctx_clone.request_repaint();
        });

        self.pending_parse = Some(PendingParse {
            generation,
            byte_len,
            receiver: rx,
        });
        ctx.request_repaint();
    }

    /// Polls any in-flight background JSON parse job and applies its result on completion.
    pub(crate) fn poll_pending_parse(&mut self, ctx: &egui::Context) -> bool {
        let Some(pending) = &self.pending_parse else {
            return false;
        };
        match pending.receiver.try_recv() {
            Ok(res) => {
                let expected_gen = pending.generation;
                self.pending_parse = None;
                if res.generation != self.parse_generation || res.generation != expected_gen {
                    return false;
                }
                self.revision = self.revision.wrapping_add(1);
                self.input = res.final_text;
                self.parsed = res.parsed;
                self.parse_error = res.parse_error;
                self.node_root_path = None;
                self.node_collapsed.clear();
                self.bump_node_collapse();
                self.collapsed = res.collapsed;
                self.bump_collapse();
                self.note_source_input();
                self.rebuild_editor_view();
                if !self.search_query.is_empty() {
                    self.update_search();
                }
                self.dirty = true;
                self.note_edit_applied();
                if res.auto_switch_edit_on_err && self.parse_error.is_some() {
                    self.set_edit_mode(ctx, true);
                }
                ctx.request_repaint();
                true
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
                false
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.pending_parse = None;
                false
            }
        }
    }

    /// Rebuild derived state after fields were restored from session.
    pub(crate) fn finish_load(&mut self, collapsed: HashSet<String>, search_index: usize) {
        self.parse_input(false);
        self.collapsed = collapsed;
        self.bump_collapse();
        self.update_search();
        if !self.search_matches.is_empty() {
            self.search_index = search_index.min(self.search_matches.len() - 1);
            self.selected_path = Some(self.search_matches[self.search_index].clone());
        }
        self.dirty = false;
    }

    pub(crate) fn to_json(&self) -> Value {
        let collapsed: Vec<&String> = self.collapsed.iter().collect();
        let mut editor_folds: Vec<usize> = self.editor_folds.iter().copied().collect();
        editor_folds.sort_unstable();
        let sort_mode = match self.sort_mode {
            SortMode::None => "none",
            SortMode::Asc => "asc",
            SortMode::Desc => "desc",
        };
        serde_json::json!({
            "id": self.id,
            "name": self.name,
            "auto_name": self.auto_name,
            "pinned": self.pinned,
            "edit_mode": self.edit_mode,
            "indentation": self.indentation.spaces(),
            "input": self.input,
            "source_input": self.source_input,
            "collapsed": collapsed,
            "current_depth": self.current_depth,
            "sort_mode": sort_mode,
            "search_query": self.search_query,
            "search_index": self.search_index,
            "selected_path": self.selected_path,
            "editor_folds": editor_folds,
            "comparison_right": self.comparison.as_ref().map(|comparison| comparison.right.to_json()),
        })
    }
}

pub(crate) struct LoadedTab {
    pub(crate) tab: JsonTab,
    pub(crate) collapsed: HashSet<String>,
    pub(crate) search_index: usize,
}

pub(crate) fn tab_from_value(v: &Value, fallback_id: u64) -> Option<LoadedTab> {
    let input = v.get("input").and_then(|x| x.as_str())?.to_string();
    let id = v.get("id").and_then(|x| x.as_u64()).unwrap_or(fallback_id);
    let auto_name = v
        .get("auto_name")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| auto_name.clone())
        .unwrap_or_else(local_stamp_now);
    let auto_name = auto_name.unwrap_or_else(|| name.clone());
    let indent = v
        .get("indentation")
        .and_then(|x| x.as_u64())
        .map(|n| Indentation::from_spaces(n as usize))
        .unwrap_or_default();
    let mut tab = JsonTab::empty(id, name, indent);
    tab.auto_name = auto_name;
    tab.pinned = v.get("pinned").and_then(|x| x.as_bool()).unwrap_or(false);
    tab.edit_mode = v
        .get("edit_mode")
        .and_then(|x| x.as_bool())
        .unwrap_or(false);
    tab.input = input;
    if let Some(lines) = v.get("editor_folds").and_then(|x| x.as_array()) {
        tab.editor_folds = lines
            .iter()
            .filter_map(|n| n.as_u64().map(|n| n as usize))
            .collect();
    }
    tab.source_input = v
        .get("source_input")
        .and_then(|x| x.as_str())
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| tab.input.clone());
    if let Some(depth) = v.get("current_depth").and_then(|x| x.as_u64()) {
        tab.current_depth = (depth as usize).clamp(1, 64);
    }
    tab.sort_mode = match v.get("sort_mode").and_then(|x| x.as_str()) {
        Some("asc") => SortMode::Asc,
        Some("desc") => SortMode::Desc,
        _ => SortMode::None,
    };
    tab.search_query = v
        .get("search_query")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    tab.selected_path = v
        .get("selected_path")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let collapsed = v
        .get("collapsed")
        .and_then(|x| x.as_array())
        .map(|paths| {
            paths
                .iter()
                .filter_map(|p| p.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let search_index = v.get("search_index").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
    if let Some(right) = v.get("comparison_right").filter(|right| {
        right.is_object() && right.get("comparison_right").is_none_or(Value::is_null)
    }) {
        if let Some(mut loaded) = tab_from_value(right, id.saturating_add(1)) {
            loaded
                .tab
                .finish_load(loaded.collapsed, loaded.search_index);
            tab.comparison = Some(Box::new(Comparison::new(loaded.tab)));
        }
    }
    Some(LoadedTab {
        tab,
        collapsed,
        search_index,
    })
}

fn next_numbered_tab_name(
    existing: &[JsonTab],
    day: &str,
    parse: fn(&str) -> Option<u32>,
    format: fn(u32) -> String,
) -> String {
    let prefix = format!("{day}.");
    let max_num = existing
        .iter()
        .filter_map(|tab| {
            let from_name = tab.name.strip_prefix(&prefix).and_then(parse);
            let from_auto = tab.auto_name.strip_prefix(&prefix).and_then(parse);
            from_name.max(from_auto)
        })
        .max()
        .unwrap_or(0);
    let mut n = max_num.saturating_add(1);
    loop {
        let candidate = format!("{day}.{}", format(n));
        if !existing.iter().any(|tab| tab.name == candidate) {
            return candidate;
        }
        n = n.saturating_add(1);
    }
}

pub(crate) fn next_day_tab_name(existing: &[JsonTab]) -> String {
    next_day_tab_name_for_day(existing, &local_day_now())
}

pub(crate) fn next_compare_tab_name(existing: &[JsonTab]) -> String {
    next_compare_tab_name_for_day(existing, &local_day_now())
}

fn next_compare_tab_name_for_day(existing: &[JsonTab], day: &str) -> String {
    next_numbered_tab_name(existing, day, parse_roman_lower, to_roman_lower)
}

fn next_day_tab_name_for_day(existing: &[JsonTab], day: &str) -> String {
    next_numbered_tab_name(
        existing,
        day,
        |s| s.parse::<u32>().ok(),
        |n| format!("{n:03}"),
    )
}

fn to_roman_lower(mut n: u32) -> String {
    const TABLE: &[(u32, &str)] = &[
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut out = String::new();
    for &(val, sym) in TABLE {
        while n >= val {
            out.push_str(sym);
            n -= val;
        }
    }
    out
}

fn parse_roman_lower(s: &str) -> Option<u32> {
    if s.is_empty() {
        return None;
    }
    let mut total = 0u32;
    let mut prev = 0u32;
    for b in s.bytes().rev() {
        let v = match b {
            b'i' => 1,
            b'v' => 5,
            b'x' => 10,
            b'l' => 50,
            b'c' => 100,
            b'd' => 500,
            b'm' => 1000,
            _ => return None,
        };
        if v < prev {
            total = total.checked_sub(v)?;
        } else {
            total = total.checked_add(v)?;
            prev = v;
        }
    }
    (total > 0 && to_roman_lower(total) == s).then_some(total)
}

fn local_day_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_local_day(secs)
}

pub(crate) fn local_stamp_now() -> String {
    format!("{}.001", local_day_now())
}

pub(crate) fn stamp_from_system_time(time: std::time::SystemTime) -> Option<String> {
    let secs = time.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some(format!("{}.001", format_local_day(secs)))
}

#[cfg(unix)]
fn format_local_day(secs: i64) -> String {
    #[repr(C)]
    struct LibcTm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        tm_gmtoff: i64,
        tm_zone: *const i8,
    }

    extern "C" {
        fn localtime_r(time: *const i64, result: *mut LibcTm) -> *mut LibcTm;
    }

    unsafe {
        let mut tm = std::mem::zeroed();
        if localtime_r(&secs, &mut tm).is_null() {
            return "00".to_string();
        }
        format!("{:02}", tm.tm_mday)
    }
}

#[cfg(windows)]
fn format_local_day(secs: i64) -> String {
    #[repr(C)]
    struct WinTm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
    }

    extern "C" {
        fn _localtime64_s(result: *mut WinTm, time: *const i64) -> i32;
    }

    unsafe {
        let mut tm = std::mem::zeroed();
        if _localtime64_s(&mut tm, &secs) != 0 {
            return "00".to_string();
        }
        format!("{:02}", tm.tm_mday)
    }
}

#[cfg(not(any(unix, windows)))]
fn format_local_day(secs: i64) -> String {
    let day = (secs / 86400) % 31 + 1;
    format!("{:02}", day)
}

/// Rows the fully expanded tree needs (one per value), counting at most up to `limit`.
fn tree_row_count(v: &Value, limit: usize) -> usize {
    fn walk(v: &Value, count: &mut usize, limit: usize) {
        *count += 1;
        if *count >= limit {
            return;
        }
        match v {
            Value::Object(map) => {
                for child in map.values() {
                    walk(child, count, limit);
                    if *count >= limit {
                        return;
                    }
                }
            }
            Value::Array(arr) => {
                for child in arr {
                    walk(child, count, limit);
                    if *count >= limit {
                        return;
                    }
                }
            }
            _ => {}
        }
    }
    let mut count = 0;
    walk(v, &mut count, limit);
    count
}

/// A string as shown in the edit dialog. Newlines and tabs stay real (the text area
/// shows them as line breaks and indentation); other control characters, which would
/// be invisible, become their Unicode "control picture" (e.g. CR -> U+240D).
pub(crate) fn string_to_editable(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\n' | '\t' => c,
            '\u{0}'..='\u{1f}' => char::from_u32(0x2400 + c as u32).unwrap_or(c),
            '\u{7f}' => '\u{2421}',
            _ => c,
        })
        .collect()
}

/// Inverse of [`string_to_editable`]. serde_json escapes the result when saving.
pub(crate) fn editable_to_string(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{2400}'..='\u{241f}' => char::from_u32(c as u32 - 0x2400).unwrap_or(c),
            '\u{2421}' => '\u{7f}',
            _ => c,
        })
        .collect()
}

fn parse_document_off_thread(
    text: String,
    indentation: Indentation,
    fit_rows: usize,
    depth: usize,
    generation: u64,
    auto_switch_edit_on_err: bool,
) -> ParseJobResult {
    let parsed_opt = match serde_json::from_str::<Value>(&text) {
        Ok(Value::String(ref s)) => {
            let trimmed = s.trim();
            if (trimmed.starts_with('{') && trimmed.ends_with('}'))
                || (trimmed.starts_with('[') && trimmed.ends_with(']'))
            {
                try_unescape_json(&text).or_else(|| {
                    serde_json::from_str::<Value>(trimmed)
                        .ok()
                        .map(|v| (v, trimmed.to_string()))
                })
            } else {
                Some((Value::String(s.clone()), text.clone()))
            }
        }
        Ok(v) => Some((v, text.clone())),
        Err(_) => try_unescape_json(&text),
    };

    if let Some((value, unescaped)) = parsed_opt {
        let final_text = to_pretty_json(&value, indentation).unwrap_or(unescaped);
        let mut collapsed = HashSet::new();
        if tree_row_count(&value, fit_rows + 1) > fit_rows {
            collapse_beyond_depth(&value, "$", 0, depth, &mut collapsed);
        }
        return ParseJobResult {
            generation,
            parsed: Some(value),
            parse_error: None,
            final_text,
            collapsed,
            auto_switch_edit_on_err,
        };
    }

    let parse_error = if text.trim().is_empty() {
        None
    } else {
        serde_json::from_str::<Value>(&text)
            .err()
            .map(|e| ParseError {
                message: e.to_string(),
                line: e.line(),
                column: e.column(),
            })
    };
    ParseJobResult {
        generation,
        parsed: None,
        parse_error,
        final_text: text,
        collapsed: HashSet::new(),
        auto_switch_edit_on_err,
    }
}

#[cfg(test)]
mod edit_string_tests {
    use super::{
        editable_to_string, egui, next_compare_tab_name_for_day, next_day_tab_name_for_day,
        parse_document_off_thread, string_to_editable, HashSet, JsonTab, ParseJobResult,
        PendingParse, ASYNC_PARSE_THRESHOLD_BYTES,
    };
    use crate::model::Indentation;

    #[test]
    fn day_tab_names_increment_sequentially() {
        let mut tabs = Vec::new();
        assert_eq!(next_day_tab_name_for_day(&tabs, "24"), "24.001");
        tabs.push(JsonTab::empty(
            1,
            "24.001".to_string(),
            Indentation::default(),
        ));
        assert_eq!(next_day_tab_name_for_day(&tabs, "24"), "24.002");
        let mut renamed = JsonTab::empty(2, "24.002".to_string(), Indentation::default());
        renamed.name = "custom".to_string();
        tabs.push(renamed);
        assert_eq!(next_day_tab_name_for_day(&tabs, "24"), "24.003");
        assert_eq!(next_day_tab_name_for_day(&tabs, "25"), "25.001");
    }

    #[test]
    fn compare_tab_names_increment_in_roman_numerals() {
        let mut tabs = Vec::new();
        tabs.push(JsonTab::empty(
            1,
            "24.001".to_string(),
            Indentation::default(),
        ));
        assert_eq!(next_compare_tab_name_for_day(&tabs, "24"), "24.i");
        tabs.push(JsonTab::empty(
            2,
            "24.i".to_string(),
            Indentation::default(),
        ));
        assert_eq!(next_compare_tab_name_for_day(&tabs, "24"), "24.ii");
        tabs.push(JsonTab::empty(
            3,
            "24.ii".to_string(),
            Indentation::default(),
        ));
        assert_eq!(next_compare_tab_name_for_day(&tabs, "24"), "24.iii");
        let mut renamed = JsonTab::empty(4, "24.iii".to_string(), Indentation::default());
        renamed.name = "diff".to_string();
        tabs.push(renamed);
        assert_eq!(next_compare_tab_name_for_day(&tabs, "24"), "24.iv");
        assert_eq!(next_compare_tab_name_for_day(&tabs, "25"), "25.i");
    }

    #[test]
    fn round_trips_control_characters() {
        let original = "a\nb\tc\r\u{1}\u{7f} \\n literal backslash-n";
        let shown = string_to_editable(original);
        assert!(shown.contains('\n') && shown.contains('\t'));
        assert!(!shown.contains('\r') && !shown.contains('\u{1}'));
        assert_eq!(editable_to_string(&shown), original);
    }

    #[test]
    fn async_parse_off_thread_formats_and_collapses() {
        let raw = r#"{"a":1,"nested":{"x":[1,2,3]}}"#.to_string();
        let res = parse_document_off_thread(raw, Indentation::default(), 2, 1, 7, true);
        assert_eq!(res.generation, 7);
        assert!(res.parsed.is_some());
        assert!(res.parse_error.is_none());
        assert!(res.final_text.contains('\n'));
        assert!(res.collapsed.contains("$.nested"));
    }

    #[test]
    fn async_parse_discards_stale_generation() {
        let ctx = egui::Context::default();
        let mut tab = JsonTab::empty(1, "t".into(), Indentation::default());
        let (tx, rx) = std::sync::mpsc::channel();
        tab.parse_generation = 5;
        tab.pending_parse = Some(PendingParse {
            generation: 5,
            byte_len: ASYNC_PARSE_THRESHOLD_BYTES,
            receiver: rx,
        });
        // A newer synchronous edit bumps parse_generation and clears pending_parse.
        tab.replace_document(r#"{"fresh":true}"#.into());
        let _ = tx.send(ParseJobResult {
            generation: 5,
            parsed: Some(serde_json::json!({"stale": true})),
            parse_error: None,
            final_text: r#"{"stale":true}"#.into(),
            collapsed: HashSet::new(),
            auto_switch_edit_on_err: false,
        });
        assert!(!tab.poll_pending_parse(&ctx));
        assert_eq!(tab.parsed, Some(serde_json::json!({"fresh": true})));
    }
}
