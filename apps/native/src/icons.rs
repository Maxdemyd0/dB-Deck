//! The line icons (`src/components/Icon.tsx`: 24-unit grid, 1.8-unit round strokes) and the app
//! logo, rasterized with resvg at the screen's exact pixel size. Icons are white masks tinted when
//! painted, so one texture serves every colour.

use eframe::egui::{self, Color32, ColorImage, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub const LOGO: &str = include_str!("../../desktop/app-icon.svg");

fn path(name: &str) -> &'static str {
    match name {
        "mixer" => "M6 4v16M12 4v16M18 4v16M4 14h4M10 8h4M16 16h4",
        "input" | "mic" => "M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5 11a7 7 0 0 0 14 0M12 18v3",
        "output" => "M4 9v6h4l5 4V5L8 9H4zM16 9a4 4 0 0 1 0 6M18.5 6.5a8 8 0 0 1 0 11",
        "virtual" => "M4 6h16v10H4zM8 20h8M12 16v4M8 11h2M14 11h2",
        "profiles" => "M4 5h16v4H4zM4 11h16v4H4zM4 17h10v2H4z",
        "settings" => "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z",
        "diag" => "M3 12h4l3-8 4 16 3-8h4",
        "plus" => "M12 5v14M5 12h14",
        "close" => "M6 6l12 12M18 6L6 18",
        "more" => "M5 12h.01M12 12h.01M19 12h.01",
        "mute" => "M4 9v6h4l5 4V5L8 9H4zM17 9l5 6M22 9l-5 6",
        "volume" => "M4 9v6h4l5 4V5L8 9H4zM16 9a4 4 0 0 1 0 6",
        "loop" => "M17 2l4 4-4 4M3 11V9a4 4 0 0 1 4-4h14M7 22l-4-4 4-4M21 13v2a4 4 0 0 1-4 4H3",
        "tone" => "M2 12c2-6 4-6 6 0s4 6 6 0 4-6 6 0",
        "bus" => "M3 7h18M3 12h18M3 17h18",
        "warn" => "M12 9v4M12 17h.01M10.3 3.9L1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z",
        "info" => "M12 16v-4M12 8h.01M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z",
        "check" => "M5 12l5 5L20 7",
        "fx" => "M4 17l6-6 4 4 6-8M4 7h4",
        "search" => "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM21 21l-4.3-4.3",
        "folder" => "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
        "undo" => "M9 14L4 9l5-5M4 9h11a5 5 0 0 1 0 10h-3",
        "redo" => "M15 14l5-5-5-5M20 9H9a5 5 0 0 0 0 10h3",
        "power" => "M12 2v10M18.4 6.6a9 9 0 1 1-12.8 0",
        "group" => "M3 7h7v7H3zM14 7h7v7h-7zM3 18h18",
        "collapse" => "M6 9l6 6 6-6",
        "expand" => "M9 6l6 6-6 6",
        "link" => "M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7",
        "scene" => "M4 5h16v14H4zM4 15l4-4 4 4 3-3 5 5",
        "windows" => "M3 5l8-1v7H3zM13 4l8-1v8h-8zM3 13h8v7l-8-1zM13 13h8v8l-8-1z",
        "sidebar" => "M4 4h16v16H4zM9 4v16",
        // the select's chevron (Chromium draws its own; this matches its size and weight)
        "chevron" => "M7 10l5 5 5-5",
        _ => "M4 4h16v16H4zM4 9h16", // "app"
    }
}

type Cache = Mutex<HashMap<(String, u32), TextureHandle>>;

fn cache() -> &'static Cache {
    static C: OnceLock<Cache> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

fn rasterize(svg: &str, px: u32) -> Option<ColorImage> {
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
    let k = px as f32 / tree.size().width();
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(k, k), &mut pixmap.as_mut());
    Some(ColorImage::from_rgba_premultiplied([px as usize, px as usize], pixmap.data()))
}

fn texture(ctx: &egui::Context, key: &str, px: u32, svg: impl FnOnce() -> String) -> Option<TextureHandle> {
    let mut c = cache().lock().unwrap();
    if let Some(t) = c.get(&(key.to_string(), px)) {
        return Some(t.clone());
    }
    let img = rasterize(&svg(), px)?;
    let t = ctx.load_texture(format!("{key}@{px}"), img, TextureOptions::LINEAR);
    c.insert((key.to_string(), px), t.clone());
    Some(t)
}

/// Draws icon `name`, `size` points square, centred on `center`, in `color`. `stroke` is the
/// SVG stroke width (1.8 everywhere in the web UI).
pub fn paint(p: &Painter, center: Pos2, size: f32, name: &str, color: Color32) {
    let ppp = p.ctx().pixels_per_point();
    let px = (size * ppp).round().max(1.0) as u32;
    let d = path(name);
    let Some(tex) = texture(p.ctx(), &format!("icon-{name}"), px, || {
        format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="{d}" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"##)
    }) else {
        return;
    };
    // snap to whole pixels, as the browser places an inline SVG
    let min = ((center - Vec2::splat(size / 2.0)) * ppp).round() / ppp;
    let rect = Rect::from_min_size(min, Vec2::splat(px as f32 / ppp));
    p.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), color);
}

/// Mirrored horizontally (the redo button is the undo icon with `transform: scaleX(-1)`).
pub fn paint_mirrored(p: &Painter, center: Pos2, size: f32, name: &str, color: Color32) {
    let ppp = p.ctx().pixels_per_point();
    let px = (size * ppp).round().max(1.0) as u32;
    let d = path(name);
    let Some(tex) = texture(p.ctx(), &format!("icon-{name}"), px, || {
        format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="{d}" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"##)
    }) else {
        return;
    };
    let min = ((center - Vec2::splat(size / 2.0)) * ppp).round() / ppp;
    let rect = Rect::from_min_size(min, Vec2::splat(px as f32 / ppp));
    p.image(tex.id(), rect, Rect::from_min_max(Pos2::new(1.0, 0.0), Pos2::new(0.0, 1.0)), color);
}

/// The dB-Deck logo, `size` points square, at `min`.
pub fn logo(p: &Painter, min: Pos2, size: f32) {
    let ppp = p.ctx().pixels_per_point();
    let px = (size * ppp).round() as u32;
    if let Some(tex) = texture(p.ctx(), "logo", px, || LOGO.to_string()) {
        let min = (min.to_vec2() * ppp).round() / ppp;
        let rect = Rect::from_min_size(min.to_pos2(), Vec2::splat(px as f32 / ppp));
        p.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    }
}

/// The logo as straight RGBA for the window (title bar, taskbar).
pub fn window_icon(px: u32) -> Option<egui::IconData> {
    let tree = resvg::usvg::Tree::from_str(LOGO, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
    let k = px as f32 / tree.size().width();
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(k, k), &mut pixmap.as_mut());
    let mut rgba = pixmap.take();
    for p in rgba.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Some(egui::IconData { rgba, width: px, height: px })
}

/// An app's icon from the engine (PNG bytes), as a texture; cached by key.
pub fn app_icon(ctx: &egui::Context, key: &str, png: &[u8]) -> Option<TextureHandle> {
    let mut c = cache().lock().unwrap();
    if let Some(t) = c.get(&(format!("app-{key}"), 0)) {
        return Some(t.clone());
    }
    let decoder = png::Decoder::new(std::io::Cursor::new(png));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buf[..w * h * 4].to_vec(),
        png::ColorType::Rgb => buf[..w * h * 3].chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        _ => return None,
    };
    let img = ColorImage::from_rgba_unmultiplied([w, h], &rgba);
    let t = ctx.load_texture(format!("app-{key}"), img, TextureOptions::LINEAR);
    c.insert((format!("app-{key}"), 0), t.clone());
    Some(t)
}

/// Forgets app icons (the engine sent a new set).
pub fn clear_app_icons() {
    cache().lock().unwrap().retain(|(k, _), _| !k.starts_with("app-"));
}
