//! dB-Deck's design tokens (`apps/desktop/src/styles/tokens.css`, dark and light) and the
//! system UI fonts (Segoe UI, Cascadia Mono), loaded from Windows at start-up rather than embedded.

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
}

pub struct Palette {
    pub bg: Color32,
    pub surface_1: Color32,
    pub surface_2: Color32,
    pub surface_3: Color32,
    pub surface_4: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_2: Color32,
    pub text_3: Color32,
    pub accent: Color32,
    pub accent_strong: Color32,
    pub accent_soft: Color32,
    pub accent_text: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub warn_soft: Color32,
    pub mute: Color32,
    pub meter_low: Color32,
    pub meter_mid: Color32,
    pub meter_high: Color32,
    pub meter_bg: Color32,
    /// `--shadow-1` / `--shadow-2` colours.
    pub shadow_1: Color32,
    pub shadow_2: Color32,
}

pub const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// `rgba(r, g, b, a)` as in CSS. Premultiplied in gamma space, as browsers blend
/// (egui's `from_rgba_unmultiplied` premultiplies in linear space, which comes out brighter).
pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    let m = |c: u8| (c as f32 * a).round() as u8;
    Color32::from_rgba_premultiplied(m(r), m(g), m(b), (a * 255.0).round() as u8)
}

pub fn palette(theme: Theme) -> Palette {
    // shared by both themes
    let ok = rgb(0x34d399);
    let warn = rgb(0xfbbf24);
    let danger = rgb(0xf87171);
    let danger_soft = rgba(248, 113, 113, 0.14);
    let warn_soft = rgba(251, 191, 36, 0.14);
    let mute = rgb(0xf97362);
    let (meter_low, meter_mid, meter_high) = (rgb(0x2dd4bf), rgb(0xfacc15), rgb(0xf87171));
    let shadow_1 = rgba(0, 0, 0, 0.4);
    match theme {
        Theme::Dark => Palette {
            bg: rgb(0x0f1114),
            surface_1: rgb(0x161a1e),
            surface_2: rgb(0x1c2126),
            surface_3: rgb(0x232930),
            surface_4: rgb(0x2b323a),
            border: rgb(0x2a3138),
            border_strong: rgb(0x38414b),
            text: rgb(0xe7ecf0),
            text_2: rgb(0xa9b3bd),
            text_3: rgb(0x6f7a85),
            accent: rgb(0x22c7d6),
            accent_strong: rgb(0x14b8a6),
            accent_soft: rgba(34, 199, 214, 0.14),
            accent_text: rgb(0x061317),
            ok,
            warn,
            danger,
            danger_soft,
            warn_soft,
            mute,
            meter_low,
            meter_mid,
            meter_high,
            meter_bg: rgb(0x0b0d10),
            shadow_1,
            shadow_2: rgba(0, 0, 0, 0.45),
        },
        Theme::Light => Palette {
            bg: rgb(0xeef1f4),
            surface_1: rgb(0xf7f9fa),
            surface_2: rgb(0xffffff),
            surface_3: rgb(0xf0f3f5),
            surface_4: rgb(0xe3e8ec),
            border: rgb(0xd9dfe4),
            border_strong: rgb(0xc3cbd2),
            text: rgb(0x15191d),
            text_2: rgb(0x4a5560),
            text_3: rgb(0x7d8893),
            accent: rgb(0x0e9fae),
            accent_strong: rgb(0x0d9488),
            accent_soft: rgba(14, 159, 174, 0.12),
            accent_text: rgb(0xffffff),
            ok,
            warn,
            danger,
            danger_soft,
            warn_soft,
            mute,
            meter_low,
            meter_mid,
            meter_high,
            meter_bg: rgb(0xdfe5ea),
            shadow_1,
            shadow_2: rgba(20, 30, 40, 0.16),
        },
    }
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

fn load_font(fonts: &mut FontDefinitions, name: &str, files: &[&str], family: FontFamily) -> bool {
    let dir = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    for f in files {
        if let Ok(bytes) = std::fs::read(format!("{dir}\\{f}")) {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            fonts.families.entry(family).or_default().insert(0, name.into());
            return true;
        }
    }
    false
}

/// Fonts: `--font-sans` (Segoe UI Variable, regular), `--font-mono` (Cascadia Mono) and the
/// 600 weight the headings and primary buttons use (Segoe UI Semibold).
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    load_font(&mut fonts, "segoe", &["SegUIVar.ttf", "segoeui.ttf"], FontFamily::Proportional);
    load_font(&mut fonts, "cascadia", &["CascadiaMono.ttf", "consola.ttf"], FontFamily::Monospace);
    let semibold = FontFamily::Name("semibold".into());
    let regular = fonts.families[&FontFamily::Proportional].clone();
    if load_font(&mut fonts, "segoe-sb", &["seguisb.ttf", "segoeuib.ttf"], semibold.clone()) {
        fonts.families.get_mut(&semibold).unwrap().extend(regular);
    } else {
        fonts.families.insert(semibold, regular);
    }
    ctx.set_fonts(fonts);
}

/// egui's own widgets (the scroll bar, tooltips) in the palette's colours.
pub fn apply(ctx: &egui::Context, theme: Theme) {
    let p = palette(theme);
    let mut style = (*ctx.style()).clone();
    style.visuals = if theme == Theme::Dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    // `::-webkit-scrollbar`: 10 px, a surface-4 thumb inset by a 2 px border, no track
    let mut scroll = egui::style::ScrollStyle::solid();
    scroll.bar_width = 6.0;
    scroll.bar_inner_margin = 2.0;
    scroll.bar_outer_margin = 2.0;
    scroll.dormant_background_opacity = 0.0;
    scroll.active_background_opacity = 0.0;
    scroll.interact_background_opacity = 0.0;
    scroll.dormant_handle_opacity = 1.0;
    scroll.active_handle_opacity = 1.0;
    scroll.interact_handle_opacity = 1.0;
    style.spacing.scroll = scroll;
    style.spacing.tooltip_width = 320.0;
    style.interaction.tooltip_delay = 0.5;
    let v = &mut style.visuals;
    v.override_text_color = Some(p.text);
    v.panel_fill = p.bg;
    v.window_fill = p.surface_3;
    v.window_stroke = Stroke::new(1.0_f32, p.border_strong);
    v.window_corner_radius = egui::CornerRadius::same(6);
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 4], blur: 12, spread: 0, color: p.shadow_2 };
    v.extreme_bg_color = p.bg;
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.bg_fill = p.surface_4;
        w.weak_bg_fill = p.surface_4;
        w.fg_stroke = Stroke::new(1.0_f32, p.text);
        w.corner_radius = egui::CornerRadius::same(5);
    }
    ctx.set_style(style);
}
