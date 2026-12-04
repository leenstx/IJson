//! Zero-dependency performance benchmark suite for IJson core hot paths.
//!
//! Run in release mode:
//! ```bash
//! cargo test --release bench_ -- --ignored --nocapture
//! ```

use std::collections::HashSet;
use std::time::Instant;

use eframe::egui;
use serde_json::Value;

use crate::compare::diff_json_values;
use crate::fold::build_view;
use crate::highlight::highlight_json;
use crate::model::{collapse_beyond_depth, to_pretty_json, Indentation};
use crate::theme::ThemeColors;
use crate::tree::FlatTreeCache;

fn generate_synthetic_json(records: usize) -> String {
    let mut out = String::with_capacity(records * 220);
    out.push_str("{\"meta\":{\"version\":\"1.0\",\"count\":");
    out.push_str(&records.to_string());
    out.push_str("},\"items\":[");
    for i in 0..records {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"id\":{i},\"name\":\"user_{i}\",\"active\":{},\"score\":{:.2},\"tags\":[\"alpha\",\"beta\",\"item-{i}\"],\"profile\":{{\"email\":\"u{i}@example.com\",\"role\":\"engineer\",\"nested\":{{\"level\":{},\"note\":\"hello world {i}\"}}}}}}",
            i % 2 == 0,
            (i as f64) * 1.25,
            i % 5
        ));
    }
    out.push_str("]}");
    out
}

fn report(label: &str, bytes: usize, elapsed: std::time::Duration) {
    let ms = elapsed.as_secs_f64() * 1000.0;
    let mb_s = (bytes as f64 / (1024.0 * 1024.0)) / elapsed.as_secs_f64().max(1e-9);
    eprintln!("[BENCH] {label:<34} | {:>8.2} ms | {:>8.1} MB/s", ms, mb_s);
}

#[test]
#[ignore = "Run explicitly via: cargo test --release bench_ -- --ignored --nocapture"]
fn bench_core_pipeline_1mb_and_5mb() {
    for (tag, records) in [("~1MB", 5_000usize), ("~5MB", 25_000usize)] {
        let raw = generate_synthetic_json(records);
        let raw_bytes = raw.len();
        eprintln!(
            "\n=== IJson Benchmark {tag} ({records} records, {:.2} MB raw) ===",
            raw_bytes as f64 / (1024.0 * 1024.0)
        );

        // 1. Parse
        let t0 = Instant::now();
        let val: Value = serde_json::from_str(&raw).expect("valid synthetic JSON");
        report("serde_json::from_str", raw_bytes, t0.elapsed());

        // 2. Pretty format
        let t0 = Instant::now();
        let pretty = to_pretty_json(&val, Indentation::default()).expect("pretty JSON");
        let pretty_bytes = pretty.len();
        report("to_pretty_json (2 spaces)", pretty_bytes, t0.elapsed());

        // 3. Syntax highlight (LayoutJob)
        let ctx = egui::Context::default();
        let colors = ThemeColors::current(&ctx);
        let t0 = Instant::now();
        let job = highlight_json(&pretty, egui::FontId::monospace(13.0), 19.5, colors);
        report(
            &format!("highlight_json ({} sections)", job.sections.len()),
            pretty_bytes,
            t0.elapsed(),
        );

        // 4. Fold spans + view projection
        let folded = HashSet::new();
        let t0 = Instant::now();
        let (_view, _map, spans) = build_view(&pretty, &folded);
        report(
            &format!("fold build_view ({} spans)", spans.len()),
            pretty_bytes,
            t0.elapsed(),
        );

        // 5. FlatTreeCache flatten (expanded to depth 2)
        let mut collapsed = HashSet::new();
        collapse_beyond_depth(&val, "$", 0, 2, &mut collapsed);
        let mut cache = FlatTreeCache::default();
        let t0 = Instant::now();
        cache.ensure(1, 1, false, &val, "$", &collapsed);
        report(
            &format!("FlatTreeCache::ensure ({} rows)", cache.rows.len()),
            raw_bytes,
            t0.elapsed(),
        );

        // 6. Structured JSON Diff (mutated clone)
        let mut mutated = val.clone();
        if let Some(items) = mutated.get_mut("items").and_then(Value::as_array_mut) {
            if let Some(first) = items.first_mut() {
                first["score"] = Value::from(9999.5);
            }
            if let Some(last) = items.last_mut() {
                last["active"] = Value::from(false);
            }
        }
        let mut diffs = Vec::new();
        let mut truncated = false;
        let t0 = Instant::now();
        diff_json_values(&val, &mutated, "$", &mut diffs, &mut truncated);
        report(
            &format!("diff_json_values ({} diffs)", diffs.len()),
            raw_bytes,
            t0.elapsed(),
        );
    }
}
