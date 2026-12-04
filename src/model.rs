use eframe::egui;
use serde_json::Value;
use std::collections::HashSet;
use std::io::Read;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Indentation {
    #[default]
    Two = 2,
    Four = 4,
    Six = 6,
    Eight = 8,
}

impl Indentation {
    pub(crate) const ALL: [Indentation; 4] = [
        Indentation::Two,
        Indentation::Four,
        Indentation::Six,
        Indentation::Eight,
    ];

    pub(crate) fn spaces(self) -> usize {
        self as usize
    }

    pub(crate) fn from_spaces(n: usize) -> Self {
        match n {
            2 => Self::Two,
            4 => Self::Four,
            6 => Self::Six,
            8 => Self::Eight,
            _ => Self::Two,
        }
    }

    pub(crate) fn current(ctx: &egui::Context) -> Self {
        ctx.data(|data| {
            data.get_temp(egui::Id::new("indentation"))
                .unwrap_or_default()
        })
    }

    pub(crate) fn apply(self, ctx: &egui::Context) {
        ctx.data_mut(|data| data.insert_temp(egui::Id::new("indentation"), self));
    }

    pub(crate) fn tree_indent_step(self) -> f32 {
        10.0 + (self.spaces() as f32) * 5.0
    }
}

pub(crate) fn to_pretty_json(
    value: &Value,
    indent: Indentation,
) -> Result<String, serde_json::Error> {
    if indent == Indentation::Two {
        return serde_json::to_string_pretty(value);
    }
    let indent_bytes = vec![b' '; indent.spaces()];
    let mut buf = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(&indent_bytes);
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
    use serde::Serialize;
    value.serialize(&mut ser)?;
    Ok(String::from_utf8(buf).unwrap_or_default())
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SortMode {
    None,
    Asc,
    Desc,
}

#[derive(Clone)]
pub(crate) struct ParseError {
    pub(crate) message: String,
    pub(crate) line: usize,
    pub(crate) column: usize,
}

pub(crate) struct EditModalState {
    pub(crate) path: String,
    pub(crate) key_label: String,
    pub(crate) input_text: String,
    pub(crate) target_type: ValueTypeTag,
    pub(crate) error: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum ValueTypeTag {
    String,
    Number,
    Bool,
    Null,
    RawJson,
}

pub(crate) enum TreeAction {
    Select(String),
    CopyText(String),
    CopyValue(String, String),
    CopyKey(String, String),
    StartEdit(String, String, Value),
    DeleteNode(String),
    ExpandSubtree(String),
    CollapseSubtree(String, Value),
    DownloadImage(String),
}

// ---------------------------------------------------------------------------
// Safe JSONPath formatting, parsing & hierarchy helpers
// ---------------------------------------------------------------------------

fn is_simple_path_key(key: &str) -> bool {
    !key.is_empty()
        && !key.starts_with('$')
        && !key.chars().any(|c| {
            matches!(c, '.' | '[' | ']' | '\'' | '"' | '\\') || c.is_whitespace() || c.is_control()
        })
}

/// Formats a child object key path safely. Simple keys use dot notation (`$.user.name`);
/// keys containing `.`, `[`, `]`, quotes, whitespace, or leading `$` use `['...']`.
pub(crate) fn format_child_path(parent: &str, key: &str) -> String {
    if is_simple_path_key(key) {
        let mut out = String::with_capacity(parent.len() + 1 + key.len());
        out.push_str(parent);
        out.push('.');
        out.push_str(key);
        out
    } else {
        let mut out = String::with_capacity(parent.len() + key.len() + 4);
        out.push_str(parent);
        out.push_str("['");
        for c in key.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '\'' => out.push_str("\\'"),
                _ => out.push(c),
            }
        }
        out.push_str("']");
        out
    }
}

pub(crate) fn format_index_path(parent: &str, index: usize) -> String {
    format!("{parent}[{index}]")
}

/// Returns `true` if `candidate` is `ancestor` itself or a strict descendant of `ancestor`.
/// Prevents prefix collisions like `$.a` matching `$.ab`.
pub(crate) fn is_path_descendant(candidate: &str, ancestor: &str) -> bool {
    if candidate == ancestor {
        return true;
    }
    candidate
        .strip_prefix(ancestor)
        .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('['))
}

/// Returns the parent JSONPath of `path`, or `None` if `path` is root (`$`).
pub(crate) fn parent_path(path: &str) -> Option<String> {
    let segments = parse_json_path(path);
    if segments.is_empty() {
        return None;
    }
    let mut out = String::from("$");
    for seg in &segments[..segments.len() - 1] {
        match seg {
            PathSegment::Key(k) => out = format_child_path(&out, k),
            PathSegment::Index(i) => out = format_index_path(&out, *i),
        }
    }
    Some(out)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PathSegment {
    Key(String),
    Index(usize),
}

pub(crate) fn parse_json_path(path: &str) -> Vec<PathSegment> {
    let mut segments = Vec::new();
    let mut chars = path.chars().peekable();

    if chars.peek() == Some(&'$') {
        chars.next();
    }

    let mut cur_str = String::new();
    while let Some(c) = chars.next() {
        if c == '.' {
            if !cur_str.is_empty() {
                segments.push(PathSegment::Key(std::mem::take(&mut cur_str)));
            }
        } else if c == '[' {
            if !cur_str.is_empty() {
                segments.push(PathSegment::Key(std::mem::take(&mut cur_str)));
            }
            if matches!(chars.peek(), Some('\'') | Some('"')) {
                let quote = chars.next().unwrap();
                let mut key = String::new();
                while let Some(kc) = chars.next() {
                    if kc == '\\' {
                        if let Some(escaped) = chars.next() {
                            key.push(escaped);
                        }
                    } else if kc == quote {
                        break;
                    } else {
                        key.push(kc);
                    }
                }
                while let Some(&ic) = chars.peek() {
                    chars.next();
                    if ic == ']' {
                        break;
                    }
                }
                segments.push(PathSegment::Key(key));
            } else {
                let mut idx_str = String::new();
                while let Some(&ic) = chars.peek() {
                    chars.next();
                    if ic == ']' {
                        break;
                    }
                    idx_str.push(ic);
                }
                if let Ok(idx) = idx_str.parse::<usize>() {
                    segments.push(PathSegment::Index(idx));
                }
            }
        } else {
            cur_str.push(c);
        }
    }
    if !cur_str.is_empty() {
        segments.push(PathSegment::Key(cur_str));
    }
    segments
}

pub(crate) fn value_at_path<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    parse_json_path(path)
        .into_iter()
        .try_fold(root, |value, segment| match segment {
            PathSegment::Key(key) => value.get(key.as_str()),
            PathSegment::Index(index) => value.get(index),
        })
}

fn parent_value_mut<'a>(
    root: &'a mut Value,
    parent_segments: &[PathSegment],
) -> Option<&'a mut Value> {
    let mut current = root;
    for seg in parent_segments {
        current = match seg {
            PathSegment::Key(k) => current.as_object_mut()?.get_mut(k)?,
            PathSegment::Index(idx) => current.as_array_mut()?.get_mut(*idx)?,
        };
    }
    Some(current)
}

pub(crate) fn update_value_at_path(root: &mut Value, path: &str, new_val: Value) -> bool {
    let segments = parse_json_path(path);
    let Some((last, parent_segs)) = segments.split_last() else {
        *root = new_val;
        return true;
    };
    let Some(parent) = parent_value_mut(root, parent_segs) else {
        return false;
    };
    match last {
        PathSegment::Key(k) => {
            if let Value::Object(map) = parent {
                map.insert(k.clone(), new_val);
                return true;
            }
        }
        PathSegment::Index(idx) => {
            if let Value::Array(arr) = parent {
                if *idx < arr.len() {
                    arr[*idx] = new_val;
                    return true;
                }
            }
        }
    }
    false
}

pub(crate) fn delete_value_at_path(root: &mut Value, path: &str) -> bool {
    let segments = parse_json_path(path);
    let Some((last, parent_segs)) = segments.split_last() else {
        return false;
    };
    let Some(parent) = parent_value_mut(root, parent_segs) else {
        return false;
    };
    match last {
        PathSegment::Key(k) => parent
            .as_object_mut()
            .is_some_and(|map| map.remove(k).is_some()),
        PathSegment::Index(idx) => {
            if let Value::Array(arr) = parent {
                if *idx < arr.len() {
                    arr.remove(*idx);
                    return true;
                }
            }
            false
        }
    }
}

// ---------------------------------------------------------------------------
// Tree traversal, search, sorting & pruning
// ---------------------------------------------------------------------------

fn push_unique(matches: &mut Vec<String>, path: &str) {
    if matches.last().map(String::as_str) != Some(path) {
        matches.push(path.to_string());
    }
}

pub(crate) fn search_recursive(v: &Value, path: &str, query: &str, matches: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            for (k, val) in map {
                let child = format_child_path(path, k);
                if k.to_lowercase().contains(query) {
                    push_unique(matches, &child);
                }
                search_recursive(val, &child, query, matches);
            }
        }
        Value::Array(arr) => {
            for (i, val) in arr.iter().enumerate() {
                let child = format_index_path(path, i);
                search_recursive(val, &child, query, matches);
            }
        }
        Value::String(s) => {
            if s.to_lowercase().contains(query) {
                push_unique(matches, path);
            }
        }
        Value::Number(n) => {
            if n.to_string().contains(query) {
                push_unique(matches, path);
            }
        }
        Value::Bool(b) => {
            let s = if *b { "true" } else { "false" };
            if s.contains(query) {
                push_unique(matches, path);
            }
        }
        Value::Null => {
            if "null".contains(query) {
                push_unique(matches, path);
            }
        }
    }
}

pub(crate) fn collect_all_expandable_paths(v: &Value, path: &str, set: &mut HashSet<String>) {
    collapse_beyond_depth(v, path, 0, 0, set);
}

pub(crate) fn collapse_beyond_depth(
    v: &Value,
    path: &str,
    current_depth: usize,
    target_depth: usize,
    set: &mut HashSet<String>,
) {
    match v {
        Value::Object(map) => {
            if current_depth >= target_depth {
                set.insert(path.to_string());
            }
            for (k, v) in map {
                let child = format_child_path(path, k);
                collapse_beyond_depth(v, &child, current_depth + 1, target_depth, set);
            }
        }
        Value::Array(arr) => {
            if current_depth >= target_depth {
                set.insert(path.to_string());
            }
            for (i, v) in arr.iter().enumerate() {
                let child = format_index_path(path, i);
                collapse_beyond_depth(v, &child, current_depth + 1, target_depth, set);
            }
        }
        _ => {}
    }
}

pub(crate) fn sort_json_value(v: &Value, mode: SortMode) -> Value {
    match v {
        Value::Object(map) => {
            let mut pairs: Vec<(String, Value)> = map
                .iter()
                .map(|(k, v)| (k.clone(), sort_json_value(v, mode)))
                .collect();
            match mode {
                SortMode::Asc => pairs.sort_by_cached_key(|(k, _)| k.to_lowercase()),
                SortMode::Desc => {
                    pairs.sort_by_cached_key(|(k, _)| std::cmp::Reverse(k.to_lowercase()));
                }
                SortMode::None => {}
            }
            Value::Object(pairs.into_iter().collect())
        }
        Value::Array(arr) => Value::Array(arr.iter().map(|v| sort_json_value(v, mode)).collect()),
        other => other.clone(),
    }
}

/// Check if every array in the JSON has at most one element.
pub(crate) fn is_minimal_json_value(v: &Value) -> bool {
    match v {
        Value::Object(map) => map.values().all(is_minimal_json_value),
        Value::Array(arr) => arr.len() <= 1 && arr.iter().all(is_minimal_json_value),
        _ => true,
    }
}

fn prune_json_value(v: &Value, clear_leaves: bool) -> Value {
    match v {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, val)| (k.clone(), prune_json_value(val, clear_leaves)))
                .collect(),
        ),
        Value::Array(arr) => Value::Array(
            arr.first()
                .map(|first| prune_json_value(first, clear_leaves))
                .into_iter()
                .collect(),
        ),
        Value::Number(_) if clear_leaves => Value::from(0),
        Value::Bool(_) if clear_leaves => Value::Bool(false),
        Value::String(_) if clear_leaves => Value::String(String::new()),
        other => other.clone(),
    }
}

/// Keep field order and only the first array element, preserving leaf values.
pub(crate) fn to_minimal_json_value(v: &Value) -> Value {
    prune_json_value(v, false)
}

/// Keep field order and only the first array element as a structural template.
pub(crate) fn simplify_json_value(v: &Value) -> Value {
    prune_json_value(v, true)
}

// ---------------------------------------------------------------------------
// Escaped JSON unescaping
// ---------------------------------------------------------------------------

fn unescape_str(s: &str, include_ws: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.peek().copied() {
                Some(next @ ('"' | '\\' | '/')) => {
                    out.push(next);
                    chars.next();
                }
                Some('n') if include_ws => {
                    out.push('\n');
                    chars.next();
                }
                Some('r') if include_ws => {
                    out.push('\r');
                    chars.next();
                }
                Some('t') if include_ws => {
                    out.push('\t');
                    chars.next();
                }
                _ => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn strip_outer_quotes(s: &str) -> &str {
    let trimmed = s.trim();
    if trimmed.len() >= 4 && trimmed.starts_with(r#"\""#) && trimmed.ends_with(r#"\""#) {
        return &trimmed[2..trimmed.len() - 2];
    }
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        return &trimmed[1..trimmed.len() - 1];
    }
    trimmed
}

/// Try unescaping text that may be an escaped JSON string (e.g. `{\"a\":1}` or `"{\"a\":1}"`).
/// Returns the parsed `Value` and the unescaped JSON text if successful.
pub(crate) fn try_unescape_json(text: &str) -> Option<(Value, String)> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut candidates = Vec::new();
    let mut push_cand = |s: String| {
        if !candidates.contains(&s) {
            candidates.push(s);
        }
    };

    let unescaped_direct = unescape_str(trimmed, false);
    if unescaped_direct != trimmed {
        let double = unescape_str(&unescaped_direct, false);
        push_cand(unescaped_direct);
        push_cand(double);
    }

    let stripped = strip_outer_quotes(trimmed);
    if stripped != trimmed {
        push_cand(stripped.to_string());
        let unescaped = unescape_str(stripped, false);
        if unescaped != stripped {
            let double = unescape_str(&unescaped, false);
            push_cand(unescaped);
            push_cand(double);
        }
    }

    let full = unescape_str(stripped, true);
    if full != stripped {
        push_cand(full);
    }

    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        if let Ok(inner) = serde_json::from_str::<String>(trimmed) {
            let unescaped_inner = unescape_str(&inner, false);
            push_cand(inner);
            push_cand(unescaped_inner);
        }
    }

    for candidate in candidates {
        if let Ok(v) = serde_json::from_str::<Value>(&candidate) {
            if let Value::String(ref inner_str) = v {
                let inner_trimmed = inner_str.trim();
                if (inner_trimmed.starts_with('{') && inner_trimmed.ends_with('}'))
                    || (inner_trimmed.starts_with('[') && inner_trimmed.ends_with(']'))
                {
                    if let Ok(inner_v) = serde_json::from_str::<Value>(inner_trimmed) {
                        return Some((inner_v, inner_trimmed.to_string()));
                    }
                }
            }
            return Some((v, candidate));
        }
    }

    None
}

// ---------------------------------------------------------------------------
// cURL & HTTP request parsing
// ---------------------------------------------------------------------------

struct ParsedHttpRequest {
    url: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
}

fn push_header(headers: &mut Vec<(String, String)>, raw: &str) {
    if let Some((name, value)) = raw.split_once(':') {
        headers.push((name.trim().to_string(), value.trim().to_string()));
    }
}

fn parse_curl_command(args: &[String]) -> Option<ParsedHttpRequest> {
    let mut url: Option<String> = None;
    let mut method: Option<String> = None;
    let mut headers = Vec::new();
    let mut body_parts = Vec::new();

    let mut i = usize::from(args.first().is_some_and(|a| a == "curl" || a == "curl.exe"));

    while i < args.len() {
        let arg = args[i].as_str();
        let next = args.get(i + 1);
        match arg {
            "-X" | "--request" if next.is_some() => {
                method = Some(next.unwrap().to_ascii_uppercase());
                i += 2;
            }
            "-H" | "--header" if next.is_some() => {
                push_header(&mut headers, next.unwrap());
                i += 2;
            }
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-ascii"
            | "--data-urlencode"
                if next.is_some() =>
            {
                body_parts.push(next.unwrap().clone());
                i += 2;
            }
            "-A" | "--user-agent" if next.is_some() => {
                headers.push(("User-Agent".to_string(), next.unwrap().clone()));
                i += 2;
            }
            "-u" | "--user" if next.is_some() => {
                use base64::Engine as _;
                let encoded = base64::prelude::BASE64_STANDARD.encode(next.unwrap());
                headers.push(("Authorization".to_string(), format!("Basic {encoded}")));
                i += 2;
            }
            "-b" | "--cookie" if next.is_some() => {
                headers.push(("Cookie".to_string(), next.unwrap().clone()));
                i += 2;
            }
            "--url" if next.is_some() => {
                url = Some(next.unwrap().clone());
                i += 2;
            }
            "-o" | "--output" | "-m" | "--max-time" | "--connect-timeout" | "--retry" | "-e"
            | "--referer" | "--cacert" | "--cert" | "--key" | "-x" | "--proxy" => {
                i += 2;
            }
            _ => {
                if let Some(m) = arg.strip_prefix("-X").filter(|s| !s.is_empty()) {
                    method = Some(m.to_ascii_uppercase());
                } else if let Some(h) = arg
                    .strip_prefix("--header=")
                    .or_else(|| arg.strip_prefix("-H").filter(|s| !s.is_empty()))
                {
                    push_header(&mut headers, h);
                } else if let Some(d) = arg
                    .strip_prefix("--data=")
                    .or_else(|| arg.strip_prefix("--data-raw="))
                    .or_else(|| arg.strip_prefix("-d").filter(|s| !s.is_empty()))
                {
                    body_parts.push(d.to_string());
                } else if let Some(u) = arg.strip_prefix("--url=") {
                    url = Some(u.to_string());
                } else if !arg.starts_with('-') && url.is_none() {
                    url = Some(arg.to_string());
                }
                i += 1;
            }
        }
    }

    let mut url = url?;
    if !url.starts_with("http://") && !url.starts_with("https://") {
        url = format!("http://{url}");
    }

    let final_method = method.unwrap_or_else(|| {
        if body_parts.is_empty() {
            "GET".to_string()
        } else {
            "POST".to_string()
        }
    });
    let body = (!body_parts.is_empty()).then(|| body_parts.join("&"));

    Some(ParsedHttpRequest {
        url,
        method: final_method,
        headers,
        body,
    })
}

fn parse_http_url(text: &str) -> Option<ParsedHttpRequest> {
    let trimmed = text.trim();
    if (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        && !trimmed.contains(['\n', '\r', ' '])
    {
        return Some(ParsedHttpRequest {
            url: trimmed.to_string(),
            method: "GET".to_string(),
            headers: Vec::new(),
            body: None,
        });
    }

    let mut parts = trimmed.split_whitespace();
    if let (Some(m), Some(u), None) = (parts.next(), parts.next(), parts.next()) {
        let m_upper = m.to_ascii_uppercase();
        if matches!(
            m_upper.as_str(),
            "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "HEAD"
        ) && (u.starts_with("http://") || u.starts_with("https://"))
        {
            return Some(ParsedHttpRequest {
                url: u.to_string(),
                method: m_upper,
                headers: Vec::new(),
                body: None,
            });
        }
    }

    None
}

/// Check if a Content-Type string indicates JSON format.
pub(crate) fn is_json_content_type(ct: Option<&str>) -> bool {
    let Some(ct) = ct else {
        return false;
    };
    let mime = ct
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    mime == "application/json"
        || mime == "text/json"
        || mime == "text/x-json"
        || mime.ends_with("+json")
}

/// Check if text is a candidate for curl or HTTP request.
pub(crate) fn is_request_candidate(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.starts_with("curl ")
        || trimmed.starts_with("curl\n")
        || trimmed.starts_with("curl\r")
        || trimmed.starts_with("curl.exe ")
        || trimmed == "curl"
    {
        return true;
    }
    parse_http_url(trimmed).is_some()
}

/// Try parsing text as a curl command or HTTP request, execute it, and return JSON if response Content-Type is JSON.
pub(crate) fn try_request_json(text: &str) -> Option<(Value, String)> {
    let trimmed = text.trim();
    let req = if trimmed.starts_with("curl") {
        let args = shlex::split(trimmed)?;
        parse_curl_command(&args)?
    } else {
        parse_http_url(trimmed)?
    };

    let mut ureq_builder = match req.method.as_str() {
        "POST" => ureq::post(&req.url),
        "PUT" => ureq::put(&req.url),
        "DELETE" => ureq::delete(&req.url),
        "PATCH" => ureq::patch(&req.url),
        "HEAD" => ureq::head(&req.url),
        _ => ureq::get(&req.url),
    };

    ureq_builder = ureq_builder.timeout(std::time::Duration::from_secs(12));

    let mut has_accept = false;
    let mut has_content_type = false;
    for (k, v) in &req.headers {
        if k.eq_ignore_ascii_case("accept") {
            has_accept = true;
        }
        if k.eq_ignore_ascii_case("content-type") {
            has_content_type = true;
        }
        ureq_builder = ureq_builder.set(k, v);
    }
    if !has_accept {
        ureq_builder = ureq_builder.set("Accept", "application/json, */*;q=0.8");
    }
    if !has_content_type {
        if let Some(body) = &req.body {
            let b_trim = body.trim();
            let ct = if (b_trim.starts_with('{') && b_trim.ends_with('}'))
                || (b_trim.starts_with('[') && b_trim.ends_with(']'))
            {
                "application/json"
            } else {
                "application/x-www-form-urlencoded"
            };
            ureq_builder = ureq_builder.set("Content-Type", ct);
        }
    }

    let resp_result = if let Some(body) = &req.body {
        ureq_builder.send_string(body)
    } else {
        ureq_builder.call()
    };

    let response = match resp_result {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(_) => return None,
    };

    if !is_json_content_type(response.header("Content-Type")) {
        return None;
    }

    let mut body_bytes = Vec::new();
    response
        .into_reader()
        .take(25 * 1024 * 1024)
        .read_to_end(&mut body_bytes)
        .ok()?;

    let body_str = String::from_utf8(body_bytes).ok()?;
    let value = serde_json::from_str::<Value>(&body_str).ok()?;

    Some((value, body_str))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_indentation_spaces_and_mapping() {
        assert_eq!(Indentation::default().spaces(), 2);
        assert_eq!(Indentation::from_spaces(2), Indentation::Two);
        assert_eq!(Indentation::from_spaces(4), Indentation::Four);
        assert_eq!(Indentation::from_spaces(6), Indentation::Six);
        assert_eq!(Indentation::from_spaces(8), Indentation::Eight);
        assert_eq!(Indentation::from_spaces(99), Indentation::Two);

        assert_eq!(
            Indentation::ALL,
            [
                Indentation::Two,
                Indentation::Four,
                Indentation::Six,
                Indentation::Eight,
            ]
        );
    }

    #[test]
    fn test_to_pretty_json_indentation() {
        let val = serde_json::json!({ "key": "value" });
        assert_eq!(
            to_pretty_json(&val, Indentation::Two).unwrap(),
            "{\n  \"key\": \"value\"\n}"
        );
        assert_eq!(
            to_pretty_json(&val, Indentation::Four).unwrap(),
            "{\n    \"key\": \"value\"\n}"
        );
        assert_eq!(
            to_pretty_json(&val, Indentation::Eight).unwrap(),
            "{\n        \"key\": \"value\"\n}"
        );
    }

    #[test]
    fn test_collapse_beyond_depth_for_node_card() {
        let val = serde_json::json!({
            "name": "Alice",
            "profile": { "bio": "coder", "address": { "city": "Paris" } },
            "tags": ["rust", "json"]
        });

        let mut collapsed = HashSet::new();
        collapse_beyond_depth(&val, "$.user", 0, 2, &mut collapsed);

        assert!(!collapsed.contains("$.user"));
        assert!(!collapsed.contains("$.user.profile"));
        assert!(!collapsed.contains("$.user.tags"));
        assert!(collapsed.contains("$.user.profile.address"));
    }

    #[test]
    fn test_special_key_json_path_round_trip() {
        let mut val = serde_json::json!({
            "a.b": { "c[0]": 42, "$schema": "v1", "it's": "ok" }
        });
        let p_ab = format_child_path("$", "a.b");
        let p_c0 = format_child_path(&p_ab, "c[0]");
        let p_schema = format_child_path(&p_ab, "$schema");
        let p_quote = format_child_path(&p_ab, "it's");

        assert_eq!(value_at_path(&val, &p_c0), Some(&serde_json::json!(42)));
        assert_eq!(
            value_at_path(&val, &p_schema),
            Some(&serde_json::json!("v1"))
        );
        assert_eq!(
            value_at_path(&val, &p_quote),
            Some(&serde_json::json!("ok"))
        );
        assert_eq!(parent_path(&p_c0), Some(p_ab.clone()));
        assert!(update_value_at_path(&mut val, &p_c0, serde_json::json!(99)));
        assert_eq!(value_at_path(&val, &p_c0), Some(&serde_json::json!(99)));
        assert!(delete_value_at_path(&mut val, &p_quote));
        assert_eq!(value_at_path(&val, &p_quote), None);
    }

    #[test]
    fn test_is_path_descendant_prevents_prefix_collision() {
        assert!(is_path_descendant("$.a", "$.a"));
        assert!(is_path_descendant("$.a.b", "$.a"));
        assert!(is_path_descendant("$.a[0]", "$.a"));
        assert!(!is_path_descendant("$.ab", "$.a"));
        assert!(!is_path_descendant("$.address.city", "$.a"));
    }

    #[test]
    fn test_search_recursive_deduplicates_key_and_value_match() {
        let val = serde_json::json!({ "token": "my_token" });
        let mut matches = Vec::new();
        search_recursive(&val, "$", "token", &mut matches);
        assert_eq!(matches, vec!["$.token".to_string()]);
    }
}
