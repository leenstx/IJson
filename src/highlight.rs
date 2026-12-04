use eframe::egui;

use crate::theme::ThemeColors;

pub(crate) fn highlight_json(
    text: &str,
    font_id: egui::FontId,
    line_height: f32,
    colors: ThemeColors,
) -> egui::text::LayoutJob {
    if text.is_empty() {
        return egui::text::LayoutJob {
            sections: Vec::new(),
            text: String::new(),
            wrap: egui::text::TextWrapping {
                max_width: f32::INFINITY,
                ..Default::default()
            },
            break_on_newline: true,
            ..Default::default()
        };
    }

    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut sections: Vec<egui::text::LayoutSection> = Vec::with_capacity((len / 8).max(16));
    let mut i = 0;

    let punctuation_color = colors.punctuation;
    let default_color = colors.text;

    // Coalesce adjacent runs with identical (color, background) to drastically cut
    // LayoutSection allocations and FontId clones on large JSON files.
    let push_sec = |sections: &mut Vec<egui::text::LayoutSection>,
                    start: usize,
                    end: usize,
                    color: egui::Color32,
                    bg: egui::Color32| {
        if start >= end {
            return;
        }
        if let Some(last) = sections.last_mut() {
            if last.byte_range.end == start
                && last.format.color == color
                && last.format.background == bg
            {
                last.byte_range.end = end;
                return;
            }
        }
        sections.push(egui::text::LayoutSection {
            leading_space: 0.0,
            byte_range: start..end,
            format: egui::text::TextFormat {
                font_id: font_id.clone(),
                color,
                background: bg,
                line_height: Some(line_height),
                extra_letter_spacing: 0.15,
                ..Default::default()
            },
        });
    };

    let no_bg = egui::Color32::TRANSPARENT;

    while i < len {
        let b = bytes[i];

        // 1. Whitespace (spaces, tabs, newlines)
        if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
            let start = i;
            while i < len && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
                i += 1;
            }
            push_sec(&mut sections, start, i, default_color, no_bg);
            continue;
        }

        // 2. String literal: "..."
        if b == b'"' {
            let start = i;
            i += 1;
            let mut escaped = false;
            while i < len {
                let cb = bytes[i];
                if escaped {
                    escaped = false;
                } else if cb == b'\\' {
                    escaped = true;
                } else if cb == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }

            let mut peek = i;
            while peek < len && matches!(bytes[peek], b' ' | b'\t' | b'\r' | b'\n') {
                peek += 1;
            }
            let color = if peek < len && bytes[peek] == b':' {
                colors.key
            } else {
                colors.string
            };
            push_sec(&mut sections, start, i, color, no_bg);
            continue;
        }

        // 3. Numbers: starts with digit or '-'
        if b.is_ascii_digit() || b == b'-' {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_digit()
                    || matches!(bytes[i], b'.' | b'e' | b'E' | b'+' | b'-'))
            {
                i += 1;
            }
            push_sec(&mut sections, start, i, colors.number, no_bg);
            continue;
        }

        // 4. Identifiers: true, false, null
        if b.is_ascii_alphabetic() {
            let start = i;
            while i < len && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            let color = match &text[start..i] {
                "true" | "false" => colors.boolean,
                "null" => colors.null,
                _ => default_color,
            };
            push_sec(&mut sections, start, i, color, no_bg);
            continue;
        }

        // 5. Colon ':'
        if b == b':' {
            push_sec(&mut sections, i, i + 1, colors.colon, no_bg);
            i += 1;
            continue;
        }

        // Folded block chip: [...] or {...}
        if (b == b'[' || b == b'{')
            && (bytes[i..].starts_with(b"[...]") || bytes[i..].starts_with(b"{...}"))
        {
            push_sec(
                &mut sections,
                i,
                i + 5,
                colors.fold_chip_fg,
                colors.fold_chip_bg,
            );
            i += 5;
            continue;
        }

        // 6. Brackets & commas: '{', '}', '[', ']', ','
        if matches!(b, b'{' | b'}' | b'[' | b']' | b',') {
            push_sec(&mut sections, i, i + 1, punctuation_color, no_bg);
            i += 1;
            continue;
        }

        // 7. Any other UTF-8 character
        let start = i;
        i += text[start..].chars().next().map_or(1, char::len_utf8);
        push_sec(&mut sections, start, i, default_color, no_bg);
    }

    egui::text::LayoutJob {
        sections,
        text: text.to_string(),
        wrap: egui::text::TextWrapping {
            max_width: f32::INFINITY,
            ..Default::default()
        },
        break_on_newline: true,
        ..Default::default()
    }
}
