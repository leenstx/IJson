// Icon definitions from Lucide (ISC): https://lucide.dev/icons/
// Outline icons, viewBox 0 0 24 24. Drawn as strokes so they stay sharp at toolbar size.
use std::cell::RefCell;
use std::collections::HashMap;

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke};

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum LucideIcon {
    Plus,
    WandSparkles,
    ArrowUpDown,
    ArrowDownAZ,
    ArrowDownZA,
    Undo,
    Redo,
    Minimize,
    FoldVertical,
    Eraser,
    Copy,
    Trash,
    Columns2,
    MoonStar,
    SunMoon,
    Sun,
    ChevronsUpDown,
    ChevronsDownUp,
    Search,
    Key,
    Braces,
    Brackets,
    Type,
    Route,
    ChevronsDown,
    ChevronsUp,
    Pencil,
    Eye,
    PencilLine,
    ChevronUp,
    X,
    ChevronRight,
    ChevronDown,
    Pin,
    PinOff,
    Bookmark,
    BookmarkOff,
    Download,
    PanelLeft,
    Languages,
    Command,
    MopSparkles,
    SlidersHorizontal,
    RefreshCw,
    Check,
    ExternalLink,
    TextAlignJustifyStart,
    ListTree,
    TextPen,
}

#[derive(Clone, Copy)]
pub(crate) enum LucideElem {
    Path(&'static str),
    Circle(f32, f32, f32),
    Rect(f32, f32, f32, f32, f32),
}

/// Pre-tessellated icon primitive in normalized 24x24 viewBox coordinates.
enum CachedElem {
    Polyline {
        pts: Vec<(f32, f32)>,
        closed: bool,
    },
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rx: f32,
    },
}

thread_local! {
    static ICON_CACHE: RefCell<HashMap<LucideIcon, Vec<CachedElem>>> = RefCell::new(HashMap::new());
}

fn icon_elements(icon: LucideIcon) -> &'static [LucideElem] {
    use LucideElem::*;
    use LucideIcon::*;
    match icon {
        SlidersHorizontal => &[Path("M10 5H3"), Path("M12 19H3"), Path("M14 3v4"), Path("M16 17v4"), Path("M21 12h-9"), Path("M21 19h-5"), Path("M21 5h-7"), Path("M8 10v4"), Path("M8 12H3")],
        RefreshCw => &[Path("M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"), Path("M21 3v5h-5"), Path("M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"), Path("M8 16H3v5")],
        Check => &[Path("M20 6 9 17l-5-5")],
        ExternalLink => &[Path("M15 3h6v6"), Path("M10 14 21 3"), Path("M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6")],
        TextAlignJustifyStart => &[Path("M3 5h18"), Path("M3 12h18"), Path("M3 19h10")],
        ListTree => &[Path("M8 5h13"), Path("M13 12h8"), Path("M13 19h8"), Path("M3 10a2 2 0 0 0 2 2h3"), Path("M3 5v12a2 2 0 0 0 2 2h3")],
        TextPen => &[Path("M12 12H3"), Path("M21 5H3"), Path("M21.377 14.626a1 1 0 1 0-3.004-3.004l-5.01 5.012a2 2 0 0 0-.506.854l-.837 2.87a.5.5 0 0 0 .62.62l2.87-.837a2 2 0 0 0 .854-.506z"), Path("M8 19H3")],
        MopSparkles => &[Path("M10 22a3 3 0 0 1 -3 -3"), Path("M10 22c2.761 0 5 -1.79 5 -4c-4.42 0 -4.08 -5 -8.5 -5a4.501 4.501 0 0 0 0 9z"), Path("M10 3H8"), Path("M12.5 11.5L22 2"), Path("M20 13v4"), Path("M22 15h-4"), Path("M4 5v4"), Path("M6 7H2"), Path("m6.98 13.02 2.665 -2.664a1.21 1.21 0 0 1 1.71 0l2.29 2.288a1.21 1.21 0 0 1 0 1.712l-2.088 2.087"), Path("M9 2v2")],
        Plus => &[Path("M5 12h14"), Path("M12 5v14")],
        WandSparkles => &[Path("m21.64 3.64-1.28-1.28a1.21 1.21 0 0 0-1.72 0L2.36 18.64a1.21 1.21 0 0 0 0 1.72l1.28 1.28a1.2 1.2 0 0 0 1.72 0L21.64 5.36a1.2 1.2 0 0 0 0-1.72"), Path("m14 7 3 3"), Path("M5 6v4"), Path("M19 14v4"), Path("M10 2v2"), Path("M7 8H3"), Path("M21 16h-4"), Path("M11 3H9")],
        ArrowUpDown => &[Path("m21 16-4 4-4-4"), Path("M17 20V4"), Path("m3 8 4-4 4 4"), Path("M7 4v16")],
        ArrowDownAZ => &[Path("m3 16 4 4 4-4"), Path("M7 20V4"), Path("M20 8h-5"), Path("M15 10V6.5a2.5 2.5 0 0 1 5 0V10"), Path("M15 14h5l-5 6h5")],
        ArrowDownZA => &[Path("m3 16 4 4 4-4"), Path("M7 4v16"), Path("M15 4h5l-5 6h5"), Path("M15 20v-3.5a2.5 2.5 0 0 1 5 0V20"), Path("M20 18h-5")],
        Undo => &[Path("M9 14 4 9l5-5"), Path("M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11")],
        Redo => &[Path("m15 14 5-5-5-5"), Path("M20 9H9.5A5.5 5.5 0 0 0 4 14.5A5.5 5.5 0 0 0 9.5 20H13")],
        Minimize => &[Path("m14 10 7-7"), Path("M20 10h-6V4"), Path("m3 21 7-7"), Path("M4 14h6v6")],
        FoldVertical => &[Path("M12 22v-6"), Path("M12 8V2"), Path("M4 12H2"), Path("M10 12H8"), Path("M16 12h-2"), Path("M22 12h-2"), Path("m15 19-3-3-3 3"), Path("m15 5-3 3-3-3")],
        Eraser => &[Path("M21 21H8a2 2 0 0 1-1.42-.587l-3.994-3.999a2 2 0 0 1 0-2.828l10-10a2 2 0 0 1 2.829 0l5.999 6a2 2 0 0 1 0 2.828L12.834 21"), Path("m5.082 11.09 8.828 8.828")],
        Copy => &[Rect(8.0, 8.0, 14.0, 14.0, 2.0), Path("M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2")],
        Trash => &[Path("M10 11v6"), Path("M14 11v6"), Path("M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"), Path("M3 6h18"), Path("M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2")],
        MoonStar => &[Path("M18 5h4"), Path("M20 3v4"), Path("M20.985 12.486a9 9 0 1 1-9.473-9.472c.405-.022.617.46.402.803a6 6 0 0 0 8.268 8.268c.344-.215.825-.004.803.401")],
        SunMoon => &[Path("M12 2v2"), Path("M14.837 16.385a6 6 0 1 1-7.223-7.222c.624-.147.97.66.715 1.248a4 4 0 0 0 5.26 5.259c.589-.255 1.396.09 1.248.715"), Path("M16 12a4 4 0 0 0-4-4"), Path("m19 5-1.256 1.256"), Path("M20 12h2")],
        Sun => &[Circle(12.0, 12.0, 4.0), Path("M12 2v2"), Path("M12 20v2"), Path("m4.93 4.93 1.41 1.41"), Path("m17.66 17.66 1.41 1.41"), Path("M2 12h2"), Path("M20 12h2"), Path("m6.34 17.66-1.41 1.41"), Path("m19.07 4.93-1.41 1.41")],
        Command => &[Path( "M15 6v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3V6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3", )],
        Languages => &[Path("m5 8 6 6"), Path("m4 14 6-6 2-3"), Path("M2 5h12"), Path("M7 2h1"), Path("m22 22-5-10-5 10"), Path("M14 18h6")],
        PanelLeft => &[Rect(3.0, 3.0, 18.0, 18.0, 2.0), Path("M9 3v18")],
        Columns2 => &[Rect(3.0, 3.0, 18.0, 18.0, 2.0), Path("M12 3v18")],
        ChevronsUpDown => &[Path("m7 15 5 5 5-5"), Path("m7 9 5-5 5 5")],
        ChevronsDownUp => &[Path("m7 20 5-5 5 5"), Path("m7 4 5 5 5-5")],
        Search => &[Path("m21 21-6.4-6.4"), Circle(10.0, 10.0, 6.5)],
        Key => &[Path("m2 21 9.6-9.6"), Path("m7.5 15.5 2.3 2.3a1 1 0 0 1 0 1.4l-2.1 2.1a1 1 0 0 1-1.4 0L4 19"), Circle(15.5, 7.5, 5.5)],
        Braces => &[Path("M8 3H7a2 2 0 0 0-2 2v5a2 2 0 0 1-2 2 2 2 0 0 1 2 2v5c0 1.1.9 2 2 2h1"), Path("M16 21h1a2 2 0 0 0 2-2v-5c0-1.1.9-2 2-2a2 2 0 0 1-2-2V5a2 2 0 0 0-2-2h-1")],
        Brackets => &[Path("M16 3h2a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1h-2"), Path("M8 21H6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h2")],
        Type => &[Path("M12 4v16"), Path("M4 7V5a1 1 0 0 1 1-1h14a1 1 0 0 1 1 1v2"), Path("M9 20h6")],
        Route => &[Circle(6.0, 19.0, 3.0), Path("M9 19h8.5a3.5 3.5 0 0 0 0-7h-11a3.5 3.5 0 0 1 0-7H15"), Circle(18.0, 5.0, 3.0)],
        ChevronsDown => &[Path("m7 6 5 5 5-5"), Path("m7 13 5 5 5-5")],
        ChevronsUp => &[Path("m17 11-5-5-5 5"), Path("m17 18-5-5-5 5")],
        Pencil => &[Path("M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"), Path("m15 5 4 4")],
        Eye => &[Path("M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"), Circle(12.0, 12.0, 3.0)],
        PencilLine => &[Path("M13 21h8"), Path("m15 5 4 4"), Path("M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z")],
        ChevronUp => &[Path("m18 15-6-6-6 6")],
        X => &[Path("M18 6 6 18"), Path("m6 6 12 12")],
        ChevronRight => &[Path("m9 18 6-6-6-6")],
        ChevronDown => &[Path("m6 9 6 6 6-6")],
        Pin => &[Path("M12 17v5"), Path("M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z")],
        PinOff => &[Path("M12 17v5"), Path("M15 9.34V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H7.89"), Path("m2 2 20 20"), Path("M9 9v1.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h11")],
        Bookmark => &[Path( "M17 3a2 2 0 0 1 2 2v15a1 1 0 0 1-1.496 0.868l-4.512-2.578a2 2 0 0 0-1.984 0l-4.512 2.578A1 1 0 0 1 5 20V5a2 2 0 0 1 2-2z", )],
        BookmarkOff => &[Path("M19 19v1a1 1 0 0 1-1.496 0.868l-4.512-2.578a2 2 0 0 0-1.984 0l-4.512 2.578A1 1 0 0 1 5 20V5"), Path("m2 2 20 20"), Path("M8.656 3H17a2 2 0 0 1 2 2v8.344")],
        Download => &[Path("M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"), Path("m7 10 5 5 5-5"), Path("M12 15V3")],
    }
}

fn build_cached_icon(icon: LucideIcon) -> Vec<CachedElem> {
    let mut cached = Vec::new();
    for elem in icon_elements(icon) {
        match *elem {
            LucideElem::Path(d) => {
                for (pts, closed) in flatten_path_unit(d) {
                    if pts.len() >= 2 {
                        cached.push(CachedElem::Polyline { pts, closed });
                    }
                }
            }
            LucideElem::Circle(cx, cy, r) => cached.push(CachedElem::Circle { cx, cy, r }),
            LucideElem::Rect(x, y, w, h, rx) => cached.push(CachedElem::Rect { x, y, w, h, rx }),
        }
    }
    cached
}

pub(crate) fn draw_lucide_icon(painter: &Painter, rect: Rect, icon: LucideIcon, color: Color32) {
    let size = rect.width().min(rect.height());
    if size < 2.0 {
        return;
    }
    let origin = rect.center() - egui::vec2(size, size) * 0.5;
    let scale = size / 24.0;
    let stroke = Stroke::new((2.0 * scale).max(1.15), color);

    ICON_CACHE.with(|cache_cell| {
        let mut cache = cache_cell.borrow_mut();
        let elems = cache.entry(icon).or_insert_with(|| build_cached_icon(icon));
        for elem in elems.iter() {
            match elem {
                CachedElem::Polyline { pts, closed } => {
                    let points: Vec<Pos2> = pts
                        .iter()
                        .map(|&(x, y)| egui::pos2(origin.x + x * scale, origin.y + y * scale))
                        .collect();
                    if *closed {
                        painter.add(Shape::closed_line(points, stroke));
                    } else {
                        painter.line(points, stroke);
                    }
                }
                CachedElem::Circle { cx, cy, r } => {
                    let center = egui::pos2(origin.x + cx * scale, origin.y + cy * scale);
                    painter.circle_stroke(center, r * scale, stroke);
                }
                CachedElem::Rect { x, y, w, h, rx } => {
                    let min = egui::pos2(origin.x + x * scale, origin.y + y * scale);
                    let r = Rect::from_min_size(min, egui::vec2(w * scale, h * scale));
                    let radius = (rx * scale).round().max(0.0) as u8;
                    painter.rect_stroke(
                        r,
                        egui::CornerRadius::same(radius),
                        stroke,
                        egui::StrokeKind::Middle,
                    );
                }
            }
        }
    });
}

fn flatten_path_unit(d: &str) -> Vec<(Vec<(f32, f32)>, bool)> {
    let bytes = d.as_bytes();
    let mut i = 0;
    let mut cmd = b'M';
    let mut cx = 0.0;
    let mut cy = 0.0;
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut sub = Vec::new();
    let mut closed = false;
    let mut out = Vec::new();

    let finish =
        |sub: &mut Vec<(f32, f32)>, closed: &mut bool, out: &mut Vec<(Vec<(f32, f32)>, bool)>| {
            if sub.len() >= 2 {
                out.push((std::mem::take(sub), *closed));
            } else {
                sub.clear();
            }
            *closed = false;
        };

    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i].is_ascii_alphabetic() {
            cmd = bytes[i];
            i += 1;
            if cmd == b'Z' || cmd == b'z' {
                if let Some(first) = sub.first().copied() {
                    sub.push(first);
                }
                closed = true;
                finish(&mut sub, &mut closed, &mut out);
                cx = sx;
                cy = sy;
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        match cmd.to_ascii_uppercase() {
            b'M' => {
                if !sub.is_empty() {
                    finish(&mut sub, &mut closed, &mut out);
                }
                let (x, y) = (read_num(bytes, &mut i), read_num(bytes, &mut i));
                if rel {
                    cx += x;
                    cy += y;
                } else {
                    cx = x;
                    cy = y;
                }
                sx = cx;
                sy = cy;
                sub.push((cx, cy));
                cmd = if rel { b'l' } else { b'L' };
            }
            b'L' => {
                let (x, y) = (read_num(bytes, &mut i), read_num(bytes, &mut i));
                if rel {
                    cx += x;
                    cy += y;
                } else {
                    cx = x;
                    cy = y;
                }
                sub.push((cx, cy));
            }
            b'H' => {
                let x = read_num(bytes, &mut i);
                cx = if rel { cx + x } else { x };
                sub.push((cx, cy));
            }
            b'V' => {
                let y = read_num(bytes, &mut i);
                cy = if rel { cy + y } else { y };
                sub.push((cx, cy));
            }
            b'C' => {
                let (x1, y1) = (read_num(bytes, &mut i), read_num(bytes, &mut i));
                let (x2, y2) = (read_num(bytes, &mut i), read_num(bytes, &mut i));
                let (x, y) = (read_num(bytes, &mut i), read_num(bytes, &mut i));
                let (mut p1x, mut p1y, mut p2x, mut p2y, mut px, mut py) = (x1, y1, x2, y2, x, y);
                if rel {
                    p1x += cx;
                    p1y += cy;
                    p2x += cx;
                    p2y += cy;
                    px += cx;
                    py += cy;
                }
                flatten_cubic(cx, cy, p1x, p1y, p2x, p2y, px, py, &mut sub);
                cx = px;
                cy = py;
            }
            b'A' => {
                let rx = read_num(bytes, &mut i);
                let ry = read_num(bytes, &mut i);
                let angle_deg = read_num(bytes, &mut i);
                let large_arc = read_num(bytes, &mut i) != 0.0;
                let sweep = read_num(bytes, &mut i) != 0.0;
                let x = read_num(bytes, &mut i);
                let y = read_num(bytes, &mut i);
                let (px, py) = if rel { (cx + x, cy + y) } else { (x, y) };
                flatten_arc(
                    cx, cy, rx, ry, angle_deg, large_arc, sweep, px, py, &mut sub,
                );
                cx = px;
                cy = py;
            }
            _ => break,
        }
    }
    finish(&mut sub, &mut closed, &mut out);
    out
}

#[allow(clippy::too_many_arguments)]
fn flatten_cubic(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    x3: f32,
    y3: f32,
    out: &mut Vec<(f32, f32)>,
) {
    const STEPS: i32 = 8;
    for step in 1..=STEPS {
        let t = step as f32 / STEPS as f32;
        let u = 1.0 - t;
        let x = u * u * u * x0 + 3.0 * u * u * t * x1 + 3.0 * u * t * t * x2 + t * t * t * x3;
        let y = u * u * u * y0 + 3.0 * u * u * t * y1 + 3.0 * u * t * t * y2 + t * t * t * y3;
        out.push((x, y));
    }
}

#[allow(clippy::too_many_arguments)]
fn flatten_arc(
    x0: f32,
    y0: f32,
    mut rx: f32,
    mut ry: f32,
    angle_deg: f32,
    large_arc: bool,
    sweep: bool,
    x: f32,
    y: f32,
    out: &mut Vec<(f32, f32)>,
) {
    if rx == 0.0 || ry == 0.0 {
        out.push((x, y));
        return;
    }
    rx = rx.abs();
    ry = ry.abs();
    let phi = angle_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();

    let dx = (x0 - x) * 0.5;
    let dy = (y0 - y) * 0.5;
    let x1p = cos_phi * dx + sin_phi * dy;
    let y1p = -sin_phi * dx + cos_phi * dy;

    let cr = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if cr > 1.0 {
        let s = cr.sqrt();
        rx *= s;
        ry *= s;
    }

    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let num = (rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p).max(0.0);
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let coef = if den == 0.0 {
        0.0
    } else {
        sign * (num / den).sqrt()
    };

    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * -(ry * x1p / rx);
    let cx_val = cos_phi * cxp - sin_phi * cyp + (x0 + x) * 0.5;
    let cy_val = sin_phi * cxp + cos_phi * cyp + (y0 + y) * 0.5;

    let vx1 = (x1p - cxp) / rx;
    let vy1 = (y1p - cyp) / ry;
    let vx2 = (-x1p - cxp) / rx;
    let vy2 = (-y1p - cyp) / ry;

    let angle_fn = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let dot = ux * vx + uy * vy;
        let len = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        if len == 0.0 {
            return 0.0;
        }
        let mut a = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            a = -a;
        }
        a
    };

    let theta1 = angle_fn(1.0, 0.0, vx1, vy1);
    let mut dtheta = angle_fn(vx1, vy1, vx2, vy2);
    if !sweep && dtheta > 0.0 {
        dtheta -= std::f32::consts::TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += std::f32::consts::TAU;
    }

    const STEPS: usize = 8;
    for step in 1..=STEPS {
        let th = theta1 + (dtheta * step as f32) / STEPS as f32;
        let (sth, cth) = th.sin_cos();
        let px = rx * cth;
        let py = ry * sth;
        out.push((
            cos_phi * px - sin_phi * py + cx_val,
            sin_phi * px + cos_phi * py + cy_val,
        ));
    }
}

fn read_num(bytes: &[u8], i: &mut usize) -> f32 {
    while *i < bytes.len() && (bytes[*i].is_ascii_whitespace() || bytes[*i] == b',') {
        *i += 1;
    }
    let start = *i;
    if *i < bytes.len() && (bytes[*i] == b'+' || bytes[*i] == b'-') {
        *i += 1;
    }
    let mut saw_dot = false;
    while *i < bytes.len() {
        let c = bytes[*i];
        if c.is_ascii_digit() {
            *i += 1;
        } else if c == b'.' && !saw_dot {
            saw_dot = true;
            *i += 1;
        } else {
            break;
        }
    }
    if start == *i {
        *i += 1;
        return 0.0;
    }
    std::str::from_utf8(&bytes[start..*i])
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_icons_flatten() {
        for icon in [
            LucideIcon::TextAlignJustifyStart,
            LucideIcon::ListTree,
            LucideIcon::TextPen,
            LucideIcon::Brackets,
        ] {
            for elem in icon_elements(icon) {
                if let LucideElem::Path(d) = elem {
                    let segments = flatten_path_unit(d);
                    assert!(
                        !segments.is_empty(),
                        "path for {:?} should yield segments",
                        icon
                    );
                    for (pts, _) in segments {
                        for (x, y) in pts {
                            assert!(x.is_finite() && y.is_finite());
                        }
                    }
                }
            }
        }
    }
}
