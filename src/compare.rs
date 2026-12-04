use serde_json::Value;
use similar::{Algorithm, ChangeTag, TextDiff};

use crate::model::{format_child_path, format_index_path};
use crate::tab::JsonTab;

const MAX_STRUCTURED_DIFFS: usize = 5_000;
const PREVIEW_MAX_BYTES: usize = 120;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DiffMode {
    #[default]
    Text,
    Structured,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DiffHunk {
    pub(crate) left_line: usize,
    pub(crate) right_line: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JsonDiffKind {
    Added,
    Removed,
    Modified,
    TypeChanged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct JsonDiffEntry {
    pub(crate) path: String,
    pub(crate) kind: JsonDiffKind,
    pub(crate) left_preview: Option<String>,
    pub(crate) right_preview: Option<String>,
}

/// The containing tab is the left document; the right document owns all its editor state.
pub(crate) struct Comparison {
    pub(crate) right: JsonTab,
    pub(crate) right_active: bool,
    pub(crate) mode: DiffMode,
    pub(crate) removed: Vec<usize>,
    pub(crate) added: Vec<usize>,
    pub(crate) hunks: Vec<DiffHunk>,
    pub(crate) current_hunk: usize,
    pub(crate) json_diffs: Vec<JsonDiffEntry>,
    pub(crate) json_diffs_truncated: bool,
    pub(crate) json_added: usize,
    pub(crate) json_removed: usize,
    pub(crate) json_modified: usize,
    pub(crate) filter_query: String,
    /// Mouse-wheel Cmd+scroll not yet applied, eased in over a few frames.
    pub(crate) pending_sync_scroll: f32,
    revisions: Option<(u64, u64)>,
}

impl Comparison {
    pub(crate) fn new(right: JsonTab) -> Self {
        Self {
            right,
            right_active: true,
            mode: DiffMode::Text,
            removed: Vec::new(),
            added: Vec::new(),
            hunks: Vec::new(),
            current_hunk: 0,
            json_diffs: Vec::new(),
            json_diffs_truncated: false,
            json_added: 0,
            json_removed: 0,
            json_modified: 0,
            filter_query: String::new(),
            pending_sync_scroll: 0.0,
            revisions: None,
        }
    }

    pub(crate) fn refresh(&mut self, left: &str, left_parsed: Option<&Value>, revision: u64) {
        let revisions = (revision, self.right.revision);
        if self.revisions == Some(revisions) {
            return;
        }
        self.revisions = Some(revisions);
        self.removed.clear();
        self.added.clear();
        self.hunks.clear();
        self.current_hunk = 0;
        self.json_diffs.clear();
        self.json_diffs_truncated = false;
        self.json_added = 0;
        self.json_removed = 0;
        self.json_modified = 0;

        if self.right.input.trim().is_empty() || left == self.right.input {
            return;
        }

        // 1. Myers line diff with hunk grouping for fast prev/next navigation.
        let diff = TextDiff::configure()
            .algorithm(Algorithm::Myers)
            .timeout(std::time::Duration::from_millis(25))
            .diff_lines(left, self.right.input.as_str());

        let mut in_hunk = false;
        let mut last_left: usize = 0;
        let mut last_right: usize = 0;
        for change in diff.iter_all_changes() {
            match change.tag() {
                ChangeTag::Delete => {
                    let line = change.old_index().unwrap_or(last_left);
                    self.removed.push(line);
                    if !in_hunk {
                        self.hunks.push(DiffHunk {
                            left_line: line,
                            right_line: last_right,
                        });
                        in_hunk = true;
                    }
                    last_left = line + 1;
                }
                ChangeTag::Insert => {
                    let line = change.new_index().unwrap_or(last_right);
                    self.added.push(line);
                    if !in_hunk {
                        self.hunks.push(DiffHunk {
                            left_line: last_left,
                            right_line: line,
                        });
                        in_hunk = true;
                    }
                    last_right = line + 1;
                }
                ChangeTag::Equal => {
                    in_hunk = false;
                    if let Some(l) = change.old_index() {
                        last_left = l + 1;
                    }
                    if let Some(r) = change.new_index() {
                        last_right = r + 1;
                    }
                }
            }
        }

        // 2. Semantic structured JSON diff (ignores key order & formatting differences).
        if let (Some(l_val), Some(r_val)) = (left_parsed, self.right.parsed.as_ref()) {
            diff_json_values(
                l_val,
                r_val,
                "$",
                &mut self.json_diffs,
                &mut self.json_diffs_truncated,
            );
            for entry in &self.json_diffs {
                match entry.kind {
                    JsonDiffKind::Added => self.json_added += 1,
                    JsonDiffKind::Removed => self.json_removed += 1,
                    JsonDiffKind::Modified | JsonDiffKind::TypeChanged => self.json_modified += 1,
                }
            }
        }
    }

    pub(crate) fn step_hunk(&mut self, forward: bool) -> Option<DiffHunk> {
        let len = self.hunks.len();
        if len == 0 {
            return None;
        }
        self.current_hunk = if forward {
            (self.current_hunk + 1) % len
        } else {
            (self.current_hunk + len - 1) % len
        };
        self.hunks.get(self.current_hunk).copied()
    }
}

fn value_preview(v: &Value) -> String {
    let raw = match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\"")),
        Value::Array(arr) => format!("[{} items]", arr.len()),
        Value::Object(map) => format!("{{{} keys}}", map.len()),
    };
    if raw.len() <= PREVIEW_MAX_BYTES {
        return raw;
    }
    let mut end = PREVIEW_MAX_BYTES;
    while end > 0 && !raw.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &raw[..end])
}

fn same_json_type(a: &Value, b: &Value) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

pub(crate) fn diff_json_values(
    left: &Value,
    right: &Value,
    path: &str,
    out: &mut Vec<JsonDiffEntry>,
    truncated: &mut bool,
) {
    if out.len() >= MAX_STRUCTURED_DIFFS {
        *truncated = true;
        return;
    }
    if left == right {
        return;
    }
    if !same_json_type(left, right) {
        out.push(JsonDiffEntry {
            path: path.to_string(),
            kind: JsonDiffKind::TypeChanged,
            left_preview: Some(value_preview(left)),
            right_preview: Some(value_preview(right)),
        });
        return;
    }
    match (left, right) {
        (Value::Object(l_map), Value::Object(r_map)) => {
            for (k, lv) in l_map {
                if out.len() >= MAX_STRUCTURED_DIFFS {
                    *truncated = true;
                    return;
                }
                let child = format_child_path(path, k);
                match r_map.get(k) {
                    Some(rv) => diff_json_values(lv, rv, &child, out, truncated),
                    None => out.push(JsonDiffEntry {
                        path: child,
                        kind: JsonDiffKind::Removed,
                        left_preview: Some(value_preview(lv)),
                        right_preview: None,
                    }),
                }
            }
            for (k, rv) in r_map {
                if out.len() >= MAX_STRUCTURED_DIFFS {
                    *truncated = true;
                    return;
                }
                if !l_map.contains_key(k) {
                    let child = format_child_path(path, k);
                    out.push(JsonDiffEntry {
                        path: child,
                        kind: JsonDiffKind::Added,
                        left_preview: None,
                        right_preview: Some(value_preview(rv)),
                    });
                }
            }
        }
        (Value::Array(l_arr), Value::Array(r_arr)) => {
            let common = l_arr.len().min(r_arr.len());
            for i in 0..common {
                if out.len() >= MAX_STRUCTURED_DIFFS {
                    *truncated = true;
                    return;
                }
                let child = format_index_path(path, i);
                diff_json_values(&l_arr[i], &r_arr[i], &child, out, truncated);
            }
            for (i, lv) in l_arr.iter().enumerate().skip(common) {
                if out.len() >= MAX_STRUCTURED_DIFFS {
                    *truncated = true;
                    return;
                }
                out.push(JsonDiffEntry {
                    path: format_index_path(path, i),
                    kind: JsonDiffKind::Removed,
                    left_preview: Some(value_preview(lv)),
                    right_preview: None,
                });
            }
            for (i, rv) in r_arr.iter().enumerate().skip(common) {
                if out.len() >= MAX_STRUCTURED_DIFFS {
                    *truncated = true;
                    return;
                }
                out.push(JsonDiffEntry {
                    path: format_index_path(path, i),
                    kind: JsonDiffKind::Added,
                    left_preview: None,
                    right_preview: Some(value_preview(rv)),
                });
            }
        }
        _ => {
            out.push(JsonDiffEntry {
                path: path.to_string(),
                kind: JsonDiffKind::Modified,
                left_preview: Some(value_preview(left)),
                right_preview: Some(value_preview(right)),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Indentation;

    #[test]
    fn structured_diff_ignores_key_order_and_whitespace() {
        let left: Value = serde_json::from_str(r#"{"b": 2, "a": {"y": true, "x": 1}}"#).unwrap();
        let right: Value = serde_json::from_str(r#"{"a": {"x": 1, "y": true}, "b": 2}"#).unwrap();
        let mut diffs = Vec::new();
        let mut truncated = false;
        diff_json_values(&left, &right, "$", &mut diffs, &mut truncated);
        assert!(diffs.is_empty());
        assert!(!truncated);
    }

    #[test]
    fn structured_diff_detects_added_removed_modified_and_type_changed() {
        let left: Value = serde_json::from_str(
            r#"{"keep": 1, "mod": "old", "drop": true, "type_chg": 42, "arr": [1, 2], "a.b": 1}"#,
        )
        .unwrap();
        let right: Value = serde_json::from_str(
            r#"{"keep": 1, "mod": "new", "add": [1], "type_chg": "42", "arr": [1, 2, 3], "a.b": 2}"#,
        )
        .unwrap();
        let mut diffs = Vec::new();
        let mut truncated = false;
        diff_json_values(&left, &right, "$", &mut diffs, &mut truncated);
        assert!(!truncated);
        assert!(diffs
            .iter()
            .any(|d| d.path == "$.mod" && d.kind == JsonDiffKind::Modified));
        assert!(diffs
            .iter()
            .any(|d| d.path == "$.drop" && d.kind == JsonDiffKind::Removed));
        assert!(diffs
            .iter()
            .any(|d| d.path == "$.add" && d.kind == JsonDiffKind::Added));
        assert!(diffs
            .iter()
            .any(|d| d.path == "$.type_chg" && d.kind == JsonDiffKind::TypeChanged));
        assert!(diffs
            .iter()
            .any(|d| d.path == "$.arr[2]" && d.kind == JsonDiffKind::Added));
        assert!(diffs
            .iter()
            .any(|d| d.path == "$['a.b']" && d.kind == JsonDiffKind::Modified));
    }

    #[test]
    fn myers_diff_groups_hunks_and_steps() {
        let mut right = JsonTab::empty(2, "R".into(), Indentation::default());
        right.input = "{\n  \"a\": 1,\n  \"b\": 99,\n  \"c\": 3,\n  \"d\": 4\n}".into();
        right.reparse();
        let left = "{\n  \"a\": 1,\n  \"b\": 2,\n  \"c\": 3\n}";
        let left_val: Value = serde_json::from_str(left).unwrap();

        let mut cmp = Comparison::new(right);
        cmp.refresh(left, Some(&left_val), 1);
        assert!(!cmp.removed.is_empty());
        assert!(!cmp.added.is_empty());
        assert!(!cmp.hunks.is_empty());
        assert_eq!(cmp.json_modified, 1);
        assert_eq!(cmp.json_added, 1);
        assert!(cmp.step_hunk(true).is_some());
    }
}
