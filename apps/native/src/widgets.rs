//! Controls drawn with egui's painter to the WebView2 build's CSS (`styles/app.css`): one egui
//! point per CSS pixel, the same paddings, radii, font sizes and line heights.

use crate::icons;
use crate::theme::{rgba, semibold, Palette};
use eframe::egui::{
    self, epaint, text::LayoutJob, Color32, CornerRadius, CursorIcon, FontId, Id, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    TextFormat, Ui, Vec2,
};

pub const LH: f32 = 1.4;

pub fn sans(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// CSS `opacity` on a colour (egui colours are premultiplied, so this scales every channel).
pub fn fade(c: Color32, opacity: f32) -> Color32 {
    c.gamma_multiply(opacity)
}

// --- text ----------------------------------------------------------------------

/// Letter spacing that makes egui's text as wide as Chromium's. Chromium draws `Segoe UI
/// Variable Text` (weight 600 for semibold) with fractional advances; egui loads the variable
/// font's default instance and the classic Segoe UI Semibold, which come out 0.7 % narrower and
/// 3 % wider. Measured on the same strings: +0.0031 em regular, −0.0155 em semibold.
pub fn tracking(font: &FontId) -> f32 {
    match &font.family {
        egui::FontFamily::Name(n) if n.as_ref() == "semibold" => -0.0155 * font.size,
        egui::FontFamily::Proportional => 0.0031 * font.size,
        _ => 0.0,
    }
}

pub fn format(font: &FontId, color: Color32) -> TextFormat {
    TextFormat { font_id: font.clone(), color, extra_letter_spacing: tracking(font), ..Default::default() }
}

pub fn galley(p: &Painter, text: &str, font: &FontId, color: Color32) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    job.append(text, 0.0, format(font, color));
    p.layout_job(job)
}

pub fn width(p: &Painter, text: &str, font: &FontId) -> f32 {
    galley(p, text, font, Color32::WHITE).size().x
}

/// One line of text vertically centred in a line box `lh` high whose top-left is `pos`; returns its width.
pub fn line(p: &Painter, pos: Pos2, lh: f32, text: &str, font: FontId, color: Color32) -> f32 {
    let g = galley(p, text, &font, color);
    let w = g.size().x;
    p.galley(Pos2::new(pos.x, pos.y + (lh - g.size().y) / 2.0), g, color);
    w
}

/// A line centred horizontally on `cx` (and vertically in its line box).
pub fn line_centered(p: &Painter, cx: f32, top: f32, lh: f32, text: &str, font: FontId, color: Color32) {
    let w = width(p, text, &font);
    line(p, Pos2::new(cx - w / 2.0, top), lh, text, font, color);
}

/// Right-aligned at `right`.
pub fn line_right(p: &Painter, right: f32, top: f32, lh: f32, text: &str, font: FontId, color: Color32) {
    let w = width(p, text, &font);
    line(p, Pos2::new(right - w, top), lh, text, font, color);
}

/// `text-transform: uppercase; letter-spacing` labels (11px, 0.06em unless given).
pub fn caps(p: &Painter, pos: Pos2, lh: f32, text: &str, size: f32, spacing_em: f32, color: Color32) -> f32 {
    let mut job = LayoutJob::default();
    job.append(&text.to_uppercase(), 0.0, TextFormat { font_id: sans(size), color, extra_letter_spacing: spacing_em * size, ..Default::default() });
    let g = p.layout_job(job);
    let w = g.size().x;
    p.galley(Pos2::new(pos.x, pos.y + (lh - g.size().y) / 2.0), g, color);
    w
}

pub fn caps_width(p: &Painter, text: &str, size: f32, spacing_em: f32) -> f32 {
    let mut job = LayoutJob::default();
    job.append(&text.to_uppercase(), 0.0, TextFormat { font_id: sans(size), extra_letter_spacing: spacing_em * size, ..Default::default() });
    p.layout_job(job).size().x
}

/// Text cut to `max` points with an ellipsis (`text-overflow: ellipsis`).
pub fn ellipsize(p: &Painter, text: &str, font: &FontId, max: f32) -> String {
    if width(p, text, font) <= max {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut n = chars.len();
    while n > 0 {
        n -= 1;
        let s: String = chars[..n].iter().collect::<String>() + "…";
        if width(p, &s, font) <= max {
            return s;
        }
    }
    "…".into()
}

#[derive(Clone)]
pub struct Run {
    pub text: String,
    pub font: FontId,
    pub color: Color32,
}

pub fn run(text: &str, font: FontId, color: Color32) -> Run {
    Run { text: text.to_string(), font, color }
}

fn merge(runs: Vec<Run>) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for r in runs {
        match out.last_mut() {
            Some(last) if last.font == r.font && last.color == r.color => last.text.push_str(&r.text),
            _ => out.push(r),
        }
    }
    out
}

pub fn line_width(p: &Painter, l: &[Run]) -> f32 {
    l.iter().map(|r| width(p, &r.text, &r.font)).sum()
}

/// Wraps styled runs into lines no wider than `max` (CSS `white-space: normal`).
pub fn wrap(p: &Painter, runs: &[Run], max: f32) -> Vec<Vec<Run>> {
    let mut lines: Vec<Vec<Run>> = vec![Vec::new()];
    for r in runs {
        for (i, para) in r.text.split('\n').enumerate() {
            if i > 0 {
                lines.push(Vec::new());
            }
            for word in para.split_inclusive(' ') {
                let cur = lines.last_mut().unwrap();
                if !cur.is_empty() {
                    let mut candidate = cur.clone();
                    candidate.push(run(word.trim_end(), r.font.clone(), r.color));
                    if line_width(p, &merge(candidate)) > max {
                        lines.push(Vec::new());
                    }
                }
                let cur = lines.last_mut().unwrap();
                cur.push(run(word, r.font.clone(), r.color));
                *cur = merge(std::mem::take(cur));
            }
        }
    }
    lines
}

/// Paints wrapped lines, each centred in its `lh`-high line box, from `pos` down; returns the height.
pub fn paint_lines(p: &Painter, pos: Pos2, lh: f32, lines: &[Vec<Run>]) -> f32 {
    for (i, l) in lines.iter().enumerate() {
        let mut job = LayoutJob::default();
        for r in l {
            job.append(&r.text, 0.0, format(&r.font, r.color));
        }
        let g = p.layout_job(job);
        let top = pos.y + i as f32 * lh;
        p.galley(Pos2::new(pos.x, top + (lh - g.size().y) / 2.0), g, Color32::WHITE);
    }
    lines.len() as f32 * lh
}

/// A paragraph of one style: wraps and paints, returns its height.
pub fn paragraph(p: &Painter, pos: Pos2, max: f32, text: &str, size: f32, color: Color32) -> f32 {
    let lines = wrap(p, &[run(text, sans(size), color)], max);
    paint_lines(p, pos, size * LH, &lines)
}

pub fn paragraph_height(p: &Painter, max: f32, text: &str, size: f32) -> f32 {
    wrap(p, &[run(text, sans(size), Color32::WHITE)], max).len() as f32 * size * LH
}

// --- buttons --------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// `.btn`
    #[default]
    Normal,
    /// `.btn.primary`
    Primary,
    /// `.btn.ghost`
    Ghost,
    /// `.btn.danger.solid`
    DangerSolid,
    /// `.btn.mute.on`
    MuteOn,
    /// `.btn.solo.on`
    SoloOn,
    /// `.btn.toggle.on`
    ToggleOn,
}

#[derive(Clone, Copy, Default)]
pub struct Btn<'a> {
    pub kind: Kind,
    pub small: bool,
    pub icon: Option<(&'a str, f32)>,
    pub mirrored: bool,
    pub text: &'a str,
    pub disabled: bool,
    /// `.btn.danger`: red text.
    pub danger_text: bool,
}

impl<'a> Btn<'a> {
    pub fn new(text: &'a str) -> Self {
        Btn { text, ..Default::default() }
    }
    pub fn kind(mut self, k: Kind) -> Self {
        self.kind = k;
        self
    }
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
    pub fn icon(mut self, name: &'a str, size: f32) -> Self {
        self.icon = Some((name, size));
        self
    }
    pub fn mirrored(mut self) -> Self {
        self.mirrored = true;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    pub fn height(&self) -> f32 {
        if self.small {
            24.0
        } else {
            30.0
        }
    }
    fn font(&self) -> FontId {
        let size = if self.small { 12.0 } else { 13.0 };
        match self.kind {
            Kind::Primary | Kind::DangerSolid | Kind::MuteOn | Kind::SoloOn => semibold(size),
            _ => sans(size),
        }
    }
    /// The width the button takes with its content (`inline-flex`, padding 0 12 / 0 8).
    pub fn width(&self, p: &Painter) -> f32 {
        let pad = if self.small { 8.0 } else { 12.0 };
        let tw = if self.text.is_empty() { 0.0 } else { width(p, self.text, &self.font()) };
        let iw = self.icon.map_or(0.0, |(_, s)| s);
        let gap = if self.icon.is_some() && !self.text.is_empty() { 6.0 } else { 0.0 };
        if self.text.is_empty() && self.icon.is_some() {
            return self.height(); // `.btn.icon`
        }
        2.0 * pad + iw + gap + tw + 2.0
    }

    pub fn show(&self, ui: &Ui, c: &Palette, rect: Rect, id: Id) -> Response {
        let enabled = !self.disabled;
        let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
        let hover = enabled && resp.hovered();
        let fg_base = if self.danger_text { c.danger } else { c.text };
        let (fill, stroke, fg) = match self.kind {
            Kind::Primary => {
                let f = if hover { c.accent_strong } else { c.accent };
                (f, f, c.accent_text)
            }
            Kind::Ghost => (if hover { c.surface_3 } else { Color32::TRANSPARENT }, Color32::TRANSPARENT, fg_base),
            Kind::DangerSolid => (c.danger, c.danger, Color32::from_rgb(0x1b, 0x06, 0x06)),
            Kind::MuteOn => (c.mute, c.mute, Color32::from_rgb(0x2a, 0x07, 0x03)),
            Kind::SoloOn => (Color32::from_rgb(0xfa, 0xcc, 0x15), Color32::from_rgb(0xfa, 0xcc, 0x15), Color32::from_rgb(0x2a, 0x20, 0x03)),
            Kind::ToggleOn => (c.accent_soft, c.accent, c.accent),
            Kind::Normal => (if hover { c.surface_4 } else { c.surface_3 }, if hover { c.border_strong } else { c.border }, fg_base),
        };
        let o = if enabled { 1.0 } else { 0.45 };
        let p = ui.painter();
        p.rect(rect, 6, fade(fill, o), Stroke::new(1.0_f32, fade(stroke, o)), StrokeKind::Inside);
        let font = self.font();
        let tw = if self.text.is_empty() { 0.0 } else { width(p, self.text, &font) };
        let iw = self.icon.map_or(0.0, |(_, s)| s);
        let gap = if self.icon.is_some() && !self.text.is_empty() { 6.0 } else { 0.0 };
        let mut x = rect.center().x - (iw + gap + tw) / 2.0;
        if let Some((name, s)) = self.icon {
            let center = Pos2::new(x + s / 2.0, rect.center().y);
            if self.mirrored {
                icons::paint_mirrored(p, center, s, name, fade(fg, o));
            } else {
                icons::paint(p, center, s, name, fade(fg, o));
            }
            x += s + gap;
        }
        if !self.text.is_empty() {
            line(p, Pos2::new(x, rect.top()), rect.height(), self.text, font, fade(fg, o));
        }
        if enabled {
            resp.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            resp
        }
    }
}

// --- badges and dots --------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Ok,
    Warn,
    Danger,
    Accent,
}

pub fn badge_width(p: &Painter, text: &str, icon: bool) -> f32 {
    14.0 + width(p, text, &sans(11.0)) + if icon { 15.0 } else { 0.0 }
}

/// `.badge`: 11px, padding 1px 7px, fully rounded; drawn with its left edge at `x`, centred on `cy`.
pub fn badge(p: &Painter, c: &Palette, x: f32, cy: f32, text: &str, tone: Tone, icon: Option<&str>) -> f32 {
    let (bg, fg) = match tone {
        Tone::Ok => (rgba(52, 211, 153, 0.14), c.ok),
        Tone::Warn => (c.warn_soft, c.warn),
        Tone::Danger => (c.danger_soft, c.danger),
        Tone::Accent => (c.accent_soft, c.accent),
        Tone::Plain => (c.surface_4, c.text_2),
    };
    let w = badge_width(p, text, icon.is_some());
    let r = Rect::from_min_size(Pos2::new(x, cy - 8.7), Vec2::new(w, 17.4));
    p.rect_filled(r, CornerRadius::same(9), bg);
    let mut tx = r.left() + 7.0;
    if let Some(name) = icon {
        icons::paint(p, Pos2::new(tx + 5.5, cy), 11.0, name, fg);
        tx += 15.0;
    }
    line(p, Pos2::new(tx, r.top() + 1.0), 15.4, text, sans(11.0), fg);
    w
}

/// `.dot` (8px; `.ok` has a 3px glow ring).
pub fn dot(p: &Painter, c: &Palette, center: Pos2, tone: Tone, size: f32) {
    let col = match tone {
        Tone::Ok => c.ok,
        Tone::Warn => c.warn,
        Tone::Danger => c.danger,
        _ => c.text_3,
    };
    if tone == Tone::Ok && size >= 8.0 {
        p.circle_filled(center, size / 2.0 + 3.0, rgba(52, 211, 153, 0.15));
    }
    p.circle_filled(center, size / 2.0, col);
}

// --- shapes ------------------------------------------------------------------------

pub fn rounded_outline(r: Rect, radius: f32) -> Vec<Pos2> {
    let mut pts = Vec::new();
    let corners = [
        (Pos2::new(r.right() - radius, r.top() + radius), -90.0),
        (Pos2::new(r.right() - radius, r.bottom() - radius), 0.0),
        (Pos2::new(r.left() + radius, r.bottom() - radius), 90.0),
        (Pos2::new(r.left() + radius, r.top() + radius), 180.0),
    ];
    for (c, start) in corners {
        for i in 0..=8 {
            let a = (start + i as f32 * 90.0 / 8.0_f32).to_radians();
            pts.push(c + Vec2::new(a.cos(), a.sin()) * radius);
        }
    }
    pts
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// A vertical gradient through `stops` (position 0..1, colour) in a rounded rectangle.
pub fn gradient_rect(p: &Painter, r: Rect, radius: f32, stops: &[(f32, Color32)]) {
    let at = |y: f32| {
        let t = ((y - r.top()) / r.height().max(1e-3)).clamp(0.0, 1.0);
        for w in stops.windows(2) {
            if t <= w[1].0 {
                let k = if w[1].0 > w[0].0 { (t - w[0].0) / (w[1].0 - w[0].0) } else { 0.0 };
                return lerp_color(w[0].1, w[1].1, k);
            }
        }
        stops.last().unwrap().1
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(r.center(), at(r.center().y));
    let outline = rounded_outline(r, radius.min(r.width() / 2.0).min(r.height() / 2.0));
    for q in &outline {
        mesh.colored_vertex(*q, at(q.y));
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(Shape::mesh(mesh));
}

/// A plain vertical gradient rectangle with exact stops (no rounding), via horizontal bands.
pub fn gradient_bands(p: &Painter, r: Rect, stops: &[(f32, Color32)]) {
    let mut mesh = Mesh::default();
    for (i, (t, col)) in stops.iter().enumerate() {
        let y = r.bottom() - t * r.height();
        mesh.colored_vertex(Pos2::new(r.left(), y), *col);
        mesh.colored_vertex(Pos2::new(r.right(), y), *col);
        if i > 0 {
            let b = (i as u32) * 2;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    p.add(Shape::mesh(mesh));
}

pub fn shadow(p: &Painter, r: Rect, radius: u8, offset_y: i8, blur: u8, color: Color32) {
    let s = epaint::Shadow { offset: [0, offset_y], blur, spread: 0, color };
    p.add(s.as_shape(r, CornerRadius::same(radius)));
}

/// `.card`: surface-2, 1px border, 14px corners.
pub fn card(p: &Painter, c: &Palette, r: Rect) {
    p.rect(r, 14, c.surface_2, Stroke::new(1.0_f32, c.border), StrokeKind::Inside);
}

// --- sliders -------------------------------------------------------------------------

/// `.hslider` (Chromium range input): a 4px track, a 14px thumb with a 2px accent ring. Returns
/// the new value while dragged or clicked; `None` otherwise. `rect` is the input's box.
pub fn hslider(ui: &Ui, c: &Palette, rect: Rect, id: Id, value: f32, min: f32, max: f32, step: f32, enabled: bool) -> (Response, Option<f32>) {
    let resp = ui.interact(rect.expand2(Vec2::new(0.0, 6.0)), id, if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let p = ui.painter();
    let o = if enabled { 1.0 } else { 0.4 };
    let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 4.0));
    p.rect_filled(track, 4, fade(c.surface_4, o));
    // the thumb travels inside the input, its centre 7px from each end
    let travel = (rect.width() - 14.0).max(1.0);
    let t = ((value - min) / (max - min)).clamp(0.0, 1.0);
    let cx = rect.left() + 7.0 + t * travel;
    let center = Pos2::new(cx, rect.center().y);
    p.circle_filled(center + Vec2::new(0.0, 1.0), 7.5, fade(rgba(0, 0, 0, 0.4), o));
    p.circle_filled(center, 7.0, fade(c.accent, o));
    p.circle_filled(center, 5.0, fade(c.text, o));
    let mut out = None;
    if enabled && (resp.dragged() || resp.clicked() || resp.drag_started()) {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - rect.left() - 7.0) / travel).clamp(0.0, 1.0);
            let mut v = min + t * (max - min);
            if step > 0.0 {
                v = (v / step).round() * step;
            }
            out = Some(v.clamp(min, max));
        }
    }
    let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    (resp, out)
}

// --- inputs ---------------------------------------------------------------------------

/// `<select>` closed: surface-1, 1px border, 6px corners, padding 6 9 (24 on the right) and a chevron.
/// The app's CSS sets `color: inherit` on selects, so a disabled one looks the same; it just
/// doesn't open.
pub fn select(ui: &Ui, c: &Palette, rect: Rect, id: Id, text: &str, enabled: bool) -> Response {
    let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    p.rect(rect, 6, c.surface_1, Stroke::new(1.0_f32, c.border), StrokeKind::Inside);
    let t = ellipsize(p, text, &sans(13.0), rect.width() - 14.0 - 34.0);
    line(p, Pos2::new(rect.left() + 14.0, rect.top()), rect.height(), &t, sans(13.0), c.text);
    icons::paint(p, Pos2::new(rect.right() - 17.0, rect.center().y), 16.0, "chevron", if enabled { c.text } else { c.text_2 });
    resp
}

/// A select's intrinsic width: its longest option plus 56 (border, padding, Chromium's inner
/// padding and arrow), measured in Chromium.
pub const SELECT_EXTRA: f32 = 56.0;

pub fn select_width(p: &Painter, longest: &str, min: f32, max: f32) -> f32 {
    (width(p, longest, &sans(13.0)) + SELECT_EXTRA).clamp(min, max)
}

/// A text input styled as `input[type=text]`. Returns the TextEdit's response.
pub fn text_input(ui: &mut Ui, c: &Palette, rect: Rect, id: Id, text: &mut String, hint: &str, accent_border: bool, font: FontId, center: bool) -> Response {
    let focused = ui.memory(|m| m.has_focus(id));
    let p = ui.painter().clone();
    let border = if accent_border || focused { c.accent } else { c.border };
    p.rect(rect, if center { 4 } else { 6 }, c.surface_1, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    if focused && !accent_border {
        p.rect_stroke(rect.expand(1.0), 7, Stroke::new(2.0_f32, c.accent), StrokeKind::Outside);
    }
    let pad_x = if center { 4.0 } else { 9.0 };
    let inner = Rect::from_min_max(Pos2::new(rect.left() + pad_x, rect.top() + 1.0), Pos2::new(rect.right() - pad_x, rect.bottom() - 1.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let mut edit = egui::TextEdit::singleline(text)
        .id(id)
        .font(font)
        .frame(false)
        .text_color(c.text)
        .desired_width(inner.width())
        .margin(egui::Margin::ZERO)
        .hint_text(egui::RichText::new(hint).color(c.text_3));
    if center {
        edit = edit.horizontal_align(egui::Align::Center);
    }
    child.add(edit)
}

// --- menus -----------------------------------------------------------------------------

/// What a menu entry does; the app runs it after the frame.
pub type Action = Box<dyn FnOnce(&mut crate::app::App)>;

pub enum Item {
    Button { label: String, checked: bool, disabled: bool, danger: bool, swatch: Option<Color32>, action: Option<Action> },
    Heading(String),
    Separator,
}

impl Item {
    pub fn button(label: impl Into<String>, action: impl FnOnce(&mut crate::app::App) + 'static) -> Item {
        Item::Button { label: label.into(), checked: false, disabled: false, danger: false, swatch: None, action: Some(Box::new(action)) }
    }
    pub fn checked(mut self, on: bool) -> Item {
        if let Item::Button { checked, .. } = &mut self {
            *checked = on;
        }
        self
    }
    pub fn danger(mut self) -> Item {
        if let Item::Button { danger, .. } = &mut self {
            *danger = true;
        }
        self
    }
    pub fn disabled(mut self, d: bool) -> Item {
        if let Item::Button { disabled, .. } = &mut self {
            *disabled = d;
        }
        self
    }
    pub fn swatch(mut self, col: Color32) -> Item {
        if let Item::Button { swatch, .. } = &mut self {
            *swatch = Some(col);
        }
        self
    }
}

/// An open `.menu`: at `pos` (its top-left, kept on screen), at least `min_width` wide.
pub struct Menu {
    pub pos: Pos2,
    pub min_width: f32,
    pub items: Vec<Item>,
    pub opened_frame: u64,
}

const MENU_ITEM_H: f32 = 7.0 + 13.0 * LH + 7.0;

/// Draws the menu; returns the chosen action and whether the menu should close.
pub fn show_menu(ctx: &egui::Context, c: &Palette, menu: &mut Menu, frame: u64) -> (Option<Action>, bool) {
    let screen = ctx.screen_rect();
    let measure = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("menu-measure")));
    let mut w: f32 = menu.min_width.max(200.0);
    let mut h = 5.0 + 5.0 + 2.0;
    for it in &menu.items {
        match it {
            Item::Button { label, swatch, .. } => {
                // border, padding 5, item padding 9, check slot 14 + gap 8, swatch 12 + gap 8
                let extra = if swatch.is_some() { 20.0 } else { 0.0 };
                w = w.max(2.0 + 10.0 + 9.0 + 22.0 + extra + width(&measure, label, &sans(13.0)) + 9.0);
                h += MENU_ITEM_H;
            }
            Item::Heading(_) => h += 6.0 + 11.0 * LH + 3.0,
            Item::Separator => h += 9.0,
        }
    }
    let max_h = screen.height() * 0.7;
    let h = h.min(max_h);
    let mut pos = menu.pos;
    pos.x = pos.x.min(screen.right() - w - 4.0).max(4.0);
    if pos.y + h > screen.bottom() - 4.0 {
        pos.y = (screen.bottom() - 4.0 - h).max(4.0);
    }
    let rect = Rect::from_min_size(pos, Vec2::new(w, h));
    let mut chosen = None;
    let mut close = false;
    egui::Area::new(Id::new("menu")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
        ui.allocate_exact_size(rect.size(), Sense::click());
        let p = ui.painter().clone();
        shadow(&p, rect, 10, 8, 28, c.shadow_2);
        p.rect(rect, 10, c.surface_3, Stroke::new(1.0_f32, c.border_strong), StrokeKind::Inside);
        let clip = rect.shrink(1.0);
        let p = p.with_clip_rect(clip);
        let mut y = rect.top() + 6.0; // border + padding
        let items = std::mem::take(&mut menu.items);
        let mut keep = Vec::new();
        for (i, it) in items.into_iter().enumerate() {
            match it {
                Item::Button { label, checked, disabled, danger, swatch, action } => {
                    let r = Rect::from_min_size(Pos2::new(rect.left() + 6.0, y), Vec2::new(w - 12.0, MENU_ITEM_H));
                    let resp = ui.interact(r.intersect(clip), Id::new(("menu-item", i)), if disabled { Sense::hover() } else { Sense::click() });
                    let o = if disabled { 0.45 } else { 1.0 };
                    if resp.hovered() && !disabled {
                        p.rect_filled(r, 5, c.surface_4);
                    }
                    let fg = fade(if danger { c.danger } else { c.text }, o);
                    let mut x = r.left() + 9.0;
                    // a 14px check slot, then the 8px gap
                    if checked {
                        icons::paint(&p, Pos2::new(x + 7.0, r.center().y), 14.0, "check", fg);
                    }
                    x += 22.0;
                    if let Some(col) = swatch {
                        p.rect_filled(Rect::from_center_size(Pos2::new(x + 6.0, r.center().y), Vec2::splat(12.0)), 3, col);
                        x += 20.0;
                    }
                    line(&p, Pos2::new(x, r.top()), r.height(), &label, sans(13.0), fg);
                    if resp.clicked() && !disabled {
                        chosen = action;
                        close = true;
                        keep.push(Item::Separator);
                    } else {
                        keep.push(Item::Button { label, checked, disabled, danger, swatch, action });
                    }
                    y += MENU_ITEM_H;
                }
                Item::Heading(t) => {
                    caps(&p, Pos2::new(rect.left() + 6.0 + 9.0, y + 6.0), 11.0 * LH, &t, 11.0, 0.05, c.text_3);
                    y += 6.0 + 11.0 * LH + 3.0;
                    keep.push(Item::Heading(t));
                }
                Item::Separator => {
                    p.rect_filled(Rect::from_min_size(Pos2::new(rect.left() + 6.0 + 2.0, y + 4.0), Vec2::new(w - 16.0, 1.0)), 0, c.border);
                    y += 9.0;
                    keep.push(Item::Separator);
                }
            }
        }
        menu.items = keep;
    });
    // a click anywhere else closes it (not the click that opened it)
    if frame > menu.opened_frame && ctx.input(|i| i.pointer.any_pressed()) {
        if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
            if !rect.contains(pos) {
                close = true;
            }
        }
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    (chosen, close)
}

// --- modal -------------------------------------------------------------------------------

/// The page under a modal: `.overlay` (black at 50 %), which also swallows clicks.
pub fn overlay(ctx: &egui::Context, id: &str) -> bool {
    let screen = ctx.screen_rect();
    let mut clicked_outside = false;
    egui::Area::new(Id::new(("overlay", id))).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        let resp = ui.allocate_rect(screen, Sense::click());
        ui.painter().rect_filled(screen, 0, rgba(0, 0, 0, 0.5));
        clicked_outside = resp.clicked();
    });
    clicked_outside
}

/// A `.modal` box centred on screen, `w` wide (560 or 820 for `.wide`) and `h` high. Returns its rect.
pub fn modal_frame(p: &Painter, c: &Palette, screen: Rect, w: f32, h: f32) -> Rect {
    let w = w.min(screen.width() - 32.0);
    let h = h.min(screen.height() - 60.0);
    let r = Rect::from_center_size(screen.center(), Vec2::new(w, h));
    // remembered so a press on the backdrop (outside this box) can close the dialog
    p.ctx().data_mut(|d| d.insert_temp(Id::new("modal-rect"), r));
    shadow(p, r, 14, 8, 28, c.shadow_2);
    p.rect(r, 14, c.surface_2, Stroke::new(1.0_f32, c.border_strong), StrokeKind::Inside);
    r
}

/// `.notice` (warn / danger / info / plain) behind `r`.
pub fn notice_box(p: &Painter, c: &Palette, r: Rect, tone: Tone) {
    let (bg, border) = match tone {
        Tone::Warn => (c.warn_soft, rgba(251, 191, 36, 0.35)),
        Tone::Danger => (c.danger_soft, rgba(248, 113, 113, 0.35)),
        Tone::Accent => (c.accent_soft, rgba(34, 199, 214, 0.3)),
        _ => (c.surface_3, c.border),
    };
    p.rect(r, 10, bg, Stroke::new(1.0_f32, border), StrokeKind::Inside);
}
