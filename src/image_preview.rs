use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui;

use crate::i18n::tr;
use crate::theme::UiColors;

const MAX_CACHE_ENTRIES: usize = 48;
const MAX_CACHE_BYTES: usize = 64 * 1024 * 1024;
const MAX_IMAGE_DOWNLOAD_BYTES: u64 = 25 * 1024 * 1024;

enum CacheEntry {
    Loading,
    /// Decoded on the background worker thread; ready for cheap GPU upload on the UI thread.
    Decoded {
        color_image: egui::ColorImage,
        dimensions: [usize; 2],
        bytes: Arc<Vec<u8>>,
    },
    Ready {
        texture: egui::TextureHandle,
        dimensions: [usize; 2],
        bytes: Arc<Vec<u8>>,
    },
    Failed(String),
}

impl CacheEntry {
    fn byte_len(&self) -> usize {
        match self {
            Self::Decoded { bytes, .. } | Self::Ready { bytes, .. } => bytes.len(),
            Self::Loading | Self::Failed(_) => 0,
        }
    }
}

struct BoundedImageCache {
    entries: HashMap<String, CacheEntry>,
    order: VecDeque<String>,
    total_bytes: usize,
}

impl BoundedImageCache {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            total_bytes: 0,
        }
    }

    fn touch(&mut self, key: &str) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.to_string());
    }

    fn insert(&mut self, key: String, entry: CacheEntry) {
        if let Some(old) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.byte_len());
        }
        self.total_bytes = self.total_bytes.saturating_add(entry.byte_len());
        self.touch(&key);
        self.entries.insert(key, entry);
        self.evict_if_needed();
    }

    fn evict_if_needed(&mut self) {
        while self.entries.len() > MAX_CACHE_ENTRIES || self.total_bytes > MAX_CACHE_BYTES {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.byte_len());
            }
        }
    }
}

static IMAGE_CACHE: OnceLock<Mutex<BoundedImageCache>> = OnceLock::new();

fn lock_cache() -> std::sync::MutexGuard<'static, BoundedImageCache> {
    IMAGE_CACHE
        .get_or_init(|| Mutex::new(BoundedImageCache::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn ends_with_ascii_ci(s: &str, suffix: &str) -> bool {
    let sb = s.as_bytes();
    let tb = suffix.as_bytes();
    sb.len() >= tb.len() && sb[sb.len() - tb.len()..].eq_ignore_ascii_case(tb)
}

fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return false;
    }
    hb.windows(nb.len()).any(|w| w.eq_ignore_ascii_case(nb))
}

/// Zero-allocation check if a string represents an image link.
pub(crate) fn is_image_url(s: &str) -> bool {
    let s = s.trim();
    if s.starts_with("data:image/") {
        return true;
    }
    if !s.starts_with("http://") && !s.starts_with("https://") {
        return false;
    }
    let path = s.split(['?', '#']).next().unwrap_or(s);
    const IMG_EXTS: &[&str] = &[
        ".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".ico", ".svg", ".avif", ".tiff", ".tif",
    ];
    if IMG_EXTS.iter().any(|ext| ends_with_ascii_ci(path, ext)) {
        return true;
    }
    const QUERY_HINTS: &[&str] = &[
        "format=png",
        "format=jpg",
        "format=jpeg",
        "format=webp",
        "f=png",
        "f=jpg",
        "f=webp",
    ];
    QUERY_HINTS.iter().any(|hint| contains_ascii_ci(s, hint))
}

fn sanitize_filename(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|&c| {
            !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()
        })
        .collect();
    let clean = clean.trim().trim_matches('.');
    if clean.is_empty() || clean.contains("..") {
        "image.png".to_string()
    } else {
        clean.to_string()
    }
}

/// Suggest a safe file name when downloading an image.
pub(crate) fn suggest_filename(url: &str) -> String {
    let trimmed = url.trim();
    if let Some(after_prefix) = trimmed.strip_prefix("data:image/") {
        let subtype = after_prefix.split(';').next().unwrap_or("png");
        let ext = match subtype {
            "jpeg" => "jpg",
            "svg+xml" => "svg",
            other => other,
        };
        return sanitize_filename(&format!("image.{ext}"));
    }

    let path = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    if let Some(last_seg) = path.rsplit('/').next() {
        let clean = last_seg.trim();
        if !clean.is_empty() && clean.contains('.') {
            return sanitize_filename(clean);
        }
    }
    "image.png".to_string()
}

fn fetch_bytes_sync(url: &str) -> Result<Vec<u8>, String> {
    let trimmed = url.trim();
    if trimmed.starts_with("data:image/") {
        let comma_pos = trimmed.find(',').ok_or("Invalid data URI: missing comma")?;
        let header = &trimmed[..comma_pos];
        let data = &trimmed[comma_pos + 1..];
        if header.contains(";base64") {
            use base64::Engine as _;
            base64::prelude::BASE64_STANDARD
                .decode(data.trim())
                .map_err(|e| format!("Base64 decode error: {e}"))
        } else {
            Ok(data.as_bytes().to_vec())
        }
    } else {
        let resp = ureq::get(trimmed)
            .timeout(std::time::Duration::from_secs(15))
            .call()
            .map_err(|e| format!("Network error: {e}"))?;
        let mut bytes = Vec::new();
        resp.into_reader()
            .take(MAX_IMAGE_DOWNLOAD_BYTES)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Read error: {e}"))?;
        Ok(bytes)
    }
}

pub(crate) fn get_cached_bytes(url: &str) -> Option<Vec<u8>> {
    let lock = lock_cache();
    match lock.entries.get(url)? {
        CacheEntry::Ready { bytes, .. } | CacheEntry::Decoded { bytes, .. } => {
            Some((**bytes).clone())
        }
        _ => None,
    }
}

/// Prompt save file dialog and download/save the image to disk.
pub(crate) fn save_image_dialog(url: &str) {
    let filename = suggest_filename(url);
    let mut dialog = rfd::FileDialog::new().set_file_name(&filename);
    if let Some(ext) = filename.rsplit('.').next() {
        dialog = dialog.add_filter("Image", &[ext]);
    }
    let Some(save_path) = dialog.save_file() else {
        return;
    };

    if let Some(bytes) = get_cached_bytes(url) {
        if let Err(err) = std::fs::write(&save_path, bytes) {
            eprintln!("Failed to save image to {}: {err}", save_path.display());
        }
        return;
    }

    let url_owned = url.to_string();
    std::thread::spawn(move || match fetch_bytes_sync(&url_owned) {
        Ok(bytes) => {
            if let Err(err) = std::fs::write(&save_path, bytes) {
                eprintln!("Failed to save image to {}: {err}", save_path.display());
            }
        }
        Err(err) => eprintln!("Failed to fetch image {url_owned}: {err}"),
    });
}

/// Render the image preview popup on hover.
/// Network I/O and image decoding both happen off the UI thread.
pub(crate) fn show_image_preview(ui: &mut egui::Ui, url: &str) {
    let url_str = url.to_string();

    // 1. Check cache or upload an already-decoded ColorImage to GPU texture.
    {
        let mut cache = lock_cache();
        if let Some(entry) = cache.entries.get_mut(url) {
            if matches!(entry, CacheEntry::Decoded { .. }) {
                let prev = std::mem::replace(entry, CacheEntry::Loading);
                if let CacheEntry::Decoded {
                    color_image,
                    dimensions,
                    bytes,
                } = prev
                {
                    let texture =
                        ui.ctx()
                            .load_texture(url, color_image, egui::TextureOptions::LINEAR);
                    *entry = CacheEntry::Ready {
                        texture,
                        dimensions,
                        bytes,
                    };
                }
            }
            cache.touch(url);
        } else {
            cache.insert(url_str.clone(), CacheEntry::Loading);
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let next_entry = match fetch_bytes_sync(&url_str) {
                    Ok(bytes) => match image::load_from_memory(&bytes) {
                        Ok(dyn_img) => {
                            let rgba = dyn_img.to_rgba8();
                            let dims = [rgba.width() as usize, rgba.height() as usize];
                            let color_image =
                                egui::ColorImage::from_rgba_unmultiplied(dims, &rgba.into_raw());
                            CacheEntry::Decoded {
                                color_image,
                                dimensions: dims,
                                bytes: Arc::new(bytes),
                            }
                        }
                        Err(err) => CacheEntry::Failed(format!("Decode error: {err}")),
                    },
                    Err(err) => CacheEntry::Failed(err),
                };
                let mut cache = lock_cache();
                cache.insert(url_str, next_entry);
                ctx.request_repaint();
            });
        }
    }

    // 2. Render content based on current cache state.
    let p = UiColors::current(ui);
    ui.set_max_width(380.0);
    egui::Frame::default()
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            let cache = lock_cache();
            match cache.entries.get(url) {
                Some(CacheEntry::Ready {
                    texture,
                    dimensions,
                    bytes,
                }) => {
                    let orig_w = dimensions[0] as f32;
                    let orig_h = dimensions[1] as f32;
                    let scale = (340.0 / orig_w).min(240.0 / orig_h).min(1.0);
                    let disp_w = (orig_w * scale).max(1.0);
                    let disp_h = (orig_h * scale).max(1.0);

                    egui::Frame::default()
                        .fill(p.subtle)
                        .stroke(egui::Stroke::new(1.0, p.border))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::same(2))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Image::new(egui::load::SizedTexture::new(
                                    texture.id(),
                                    egui::vec2(disp_w, disp_h),
                                ))
                                .corner_radius(egui::CornerRadius::same(6)),
                            );
                        });

                    ui.add_space(6.0);
                    let size_kb = bytes.len() as f64 / 1024.0;
                    let size_str = if size_kb >= 1024.0 {
                        format!("{:.1} MB", size_kb / 1024.0)
                    } else {
                        format!("{size_kb:.1} KB")
                    };
                    ui.label(
                        egui::RichText::new(format!(
                            "{} × {} px  •  {size_str}",
                            dimensions[0], dimensions[1]
                        ))
                        .size(11.0)
                        .color(p.muted),
                    );
                    ui.label(
                        egui::RichText::new(tr(ui.ctx(), "Right-click to download"))
                            .size(10.5)
                            .color(p.faint),
                    );
                }
                Some(CacheEntry::Loading) | Some(CacheEntry::Decoded { .. }) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            egui::RichText::new(tr(ui.ctx(), "Loading image..."))
                                .size(12.0)
                                .color(p.muted),
                        );
                    });
                }
                Some(CacheEntry::Failed(err)) => {
                    ui.label(
                        egui::RichText::new(tr(ui.ctx(), "Failed to load image"))
                            .size(12.0)
                            .color(p.danger),
                    );
                    ui.label(egui::RichText::new(err).size(10.5).color(p.muted));
                }
                None => {}
            }
        });
}
