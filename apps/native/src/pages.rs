//! The pages other than the Mixer (`pages/DevicePages.tsx`, `ProfilesPage.tsx`,
//! `SettingsPage.tsx`, `DiagnosticsPage.tsx`, `components/HotkeysEditor.tsx`). They are cards
//! of list rows; each card's background is reserved first and filled in once its content has
//! been laid out, so cards size to their content like the CSS.

use crate::app::{App, Modal, Page};
use crate::icons;
use crate::model::{Device, EngineState};
use crate::shell::bus_status;
use crate::theme::{semibold, Palette, Theme};
use crate::widgets::{self as w, Btn, Item, Kind, Tone, LH};
use eframe::egui::{self, layers::ShapeIdx, Color32, Id, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use serde_json::{json, Value};

const ROW_PAD: f32 = 9.0;
const H3: f32 = 18.6; // 600 14px, line-height normal

/// Lays out a page top to bottom.
struct Flow {
    x: f32,
    y: f32,
    w: f32,
}

/// `.card` started at the current y: a reserved shape slot for its background.
struct Card {
    idx: ShapeIdx,
    top: f32,
    x: f32,
    w: f32,
}

fn card_begin(p: &Painter, f: &mut Flow, first: bool) -> Card {
    if !first {
        f.y += 12.0;
    }
    let idx = p.add(Shape::Noop);
    Card { idx, top: f.y, x: f.x, w: f.w }
}

fn card_end(p: &Painter, c: &Palette, f: &mut Flow, card: Card, content_bottom: f32) {
    let r = Rect::from_min_max(Pos2::new(card.x, card.top), Pos2::new(card.x + card.w, content_bottom + 14.0 + 1.0));
    p.set(card.idx, Shape::Rect(egui::epaint::RectShape::new(r, 14, c.surface_2, Stroke::new(1.0_f32, c.border), StrokeKind::Inside)));
    f.y = r.bottom();
}

fn h3(p: &Painter, c: &Palette, x: f32, y: f32, text: &str) -> f32 {
    w::line(p, Pos2::new(x, y), H3, text, semibold(14.0), c.text);
    y + H3 + 10.0
}

fn page_head(p: &Painter, c: &Palette, f: &mut Flow, title: &str, sub: Option<&[w::Run]>) {
    w::line(p, Pos2::new(f.x, f.y), 24.0, title, semibold(20.0), c.text);
    f.y += 24.0 + 4.0;
    if let Some(runs) = sub {
        // max-width: 70ch (13px Segoe: "0" is about 7.1px)
        let max = 490.5_f32.min(f.w); // 70ch, measured in Chromium
        let lines = w::wrap(p, runs, max);
        f.y += w::paint_lines(p, Pos2::new(f.x, f.y), 13.0 * LH, &lines);
    }
    f.y += 18.0;
}

fn sub_runs(text: &str, c: &Palette) -> Vec<w::Run> {
    vec![w::run(text, w::sans(13.0), c.text_2)]
}

/// `.list-row`'s top border on every row but the first; returns where the row's box starts.
fn row_sep(p: &Painter, c: &Palette, x: f32, y: f32, width: f32, first: bool) -> f32 {
    if first {
        return y;
    }
    p.rect_filled(Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, 1.0)), 0, c.border);
    y + 1.0
}

/// A small button drawn right-aligned at `right`; returns (clicked, its left edge).
fn rbtn(ui: &Ui, c: &Palette, right: f32, cy: f32, b: Btn, id: impl std::hash::Hash) -> (bool, f32) {
    let p = ui.painter();
    let bw = b.width(p);
    let r = Rect::from_min_size(Pos2::new(right - bw, cy - b.height() / 2.0), Vec2::new(bw, b.height()));
    (b.show(ui, c, r, Id::new(id)).clicked(), r.left())
}

fn rbadge(p: &Painter, c: &Palette, right: f32, cy: f32, text: &str, tone: Tone) -> f32 {
    let bw = w::badge_width(p, text, false);
    w::badge(p, c, right - bw, cy, text, tone, None);
    right - bw
}

fn device_badges(p: &Painter, c: &Palette, mut right: f32, cy: f32, d: &Device) -> f32 {
    // drawn right to left: state, virtual, Windows default
    if d.state != "active" {
        right = rbadge(p, c, right, cy, &d.state, Tone::Warn) - 10.0;
    }
    if d.likely_virtual {
        right = rbadge(p, c, right, cy, "virtual", Tone::Plain) - 10.0;
    }
    if d.is_default {
        right = rbadge(p, c, right, cy, "Windows default", Tone::Accent) - 10.0;
    }
    right
}

/// The horizontal meter (`.meter.h`): two 5px bars, 3px apart, no hold line.
fn hmeter(p: &Painter, c: &Palette, r: Rect, m: Option<crate::model::MeterValue>) {
    let vals = m.map_or([0.0, 0.0], |m| [m.peak_l, m.peak_r]);
    let o = if m.is_none() { 0.4 } else { 1.0 };
    for (i, v) in vals.iter().enumerate() {
        let bar = Rect::from_min_size(Pos2::new(r.left(), r.top() + i as f32 * 8.0), Vec2::new(r.width(), 5.0));
        p.rect_filled(bar, 3, w::fade(c.meter_bg, o));
        let pos = crate::format::meter_position(*v);
        if pos > 0.0 {
            let lvl = Rect::from_min_size(bar.min, Vec2::new(bar.width() * pos, 5.0));
            let cp = p.with_clip_rect(lvl);
            // linear-gradient(to right, low 70%, mid 85%, high)
            let mut mesh = egui::Mesh::default();
            let stops = [(0.0, c.meter_low), (0.7, c.meter_low), (0.85, c.meter_mid), (1.0, c.meter_high)];
            for (k, (t, col)) in stops.iter().enumerate() {
                let x = bar.left() + t * bar.width();
                mesh.colored_vertex(Pos2::new(x, bar.top()), *col);
                mesh.colored_vertex(Pos2::new(x, bar.bottom()), *col);
                if k > 0 {
                    let b = k as u32 * 2;
                    mesh.add_triangle(b - 2, b - 1, b);
                    mesh.add_triangle(b - 1, b, b + 1);
                }
            }
            cp.add(Shape::mesh(mesh));
        }
    }
}

/// Chromium's checkbox (13px, `color-scheme` dark or light).
fn checkbox(ui: &Ui, c: &Palette, theme: Theme, r: Rect, id: Id, checked: bool, enabled: bool) -> bool {
    let resp = ui.interact(r.expand(3.0), id, if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let o = if enabled { 1.0 } else { 0.45 };
    let hover = enabled && resp.hovered();
    if checked {
        let fill = if theme == Theme::Dark { Color32::from_rgb(0x99, 0xc8, 0xff) } else { Color32::from_rgb(0x00, 0x75, 0xff) };
        p.rect_filled(r, 2, w::fade(fill, o));
        let k = r.width() / 13.0;
        let pts = vec![r.min + Vec2::new(2.8, 6.8) * k, r.min + Vec2::new(5.3, 9.3) * k, r.min + Vec2::new(10.3, 3.9) * k];
        let tick = if theme == Theme::Dark { Color32::from_rgb(0x10, 0x10, 0x10) } else { Color32::WHITE };
        p.add(Shape::line(pts, Stroke::new(1.8 * k, w::fade(tick, o))));
    } else {
        let (fill, border) = if theme == Theme::Dark {
            (Color32::from_rgb(0x3b, 0x3b, 0x3b), if hover { Color32::from_rgb(0xac, 0xac, 0xac) } else { Color32::from_rgb(0x85, 0x85, 0x85) })
        } else {
            (Color32::WHITE, if hover { Color32::from_rgb(0x4f, 0x4f, 0x4f) } else { Color32::from_rgb(0x76, 0x76, 0x76) })
        };
        p.rect(r, 2, w::fade(fill, o), Stroke::new(1.0_f32, w::fade(border, o)), StrokeKind::Inside);
    }
    enabled && resp.clicked()
}

/// A `.seg` control: returns the clicked option's index.
fn seg(ui: &Ui, c: &Palette, right: f32, cy: f32, options: &[&str], on: usize, id: &str) -> Option<usize> {
    let p = ui.painter();
    let bw: Vec<f32> = options.iter().map(|l| 22.0 + w::width(p, l, &w::sans(13.0))).collect();
    let total = 6.0 + bw.iter().sum::<f32>();
    let r = Rect::from_min_size(Pos2::new(right - total, cy - 15.9), Vec2::new(total, 31.8));
    p.rect(r, 6, c.surface_2, Stroke::new(1.0_f32, c.border), StrokeKind::Inside);
    let mut x = r.left() + 3.0;
    let mut out = None;
    for (i, l) in options.iter().enumerate() {
        let br = Rect::from_min_size(Pos2::new(x, r.top() + 2.8), Vec2::new(bw[i], 26.2));
        let resp = ui.interact(br, Id::new((id, i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if i == on {
            w::shadow(p, br, 4, 1, 2, c.shadow_1);
            p.rect_filled(br, 4, c.surface_4);
        }
        w::line_centered(p, br.center().x, br.top(), br.height(), l, w::sans(13.0), if i == on { c.text } else { c.text_2 });
        if resp.clicked() {
            out = Some(i);
        }
        x += bw[i];
    }
    out
}

pub fn page(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, area: Rect, page: Page) {
    egui::ScrollArea::vertical().id_salt(("page", page as u8)).auto_shrink([false, false]).show(ui, |ui| {
        let o = ui.max_rect().min;
        let wide = matches!(page, Page::Routing | Page::Diagnostics);
        let width = if wide { area.width() - 44.0 - 10.0 } else { (area.width() - 44.0 - 10.0).min(1200.0 - 44.0) };
        let mut f = Flow { x: o.x + 22.0, y: o.y + 18.0, w: width };
        match page {
            Page::Inputs => inputs(app, ui, c, s, &mut f),
            Page::Outputs => outputs(app, ui, c, s, &mut f),
            Page::Virtual => virtual_devices(app, ui, c, s, &mut f),
            Page::Profiles => profiles(app, ui, c, s, &mut f),
            Page::Routing => routing(app, ui, c, s, &mut f),
            Page::Diagnostics => diagnostics(app, ui, c, s, &mut f),
            Page::Settings => settings(app, ui, c, s, &mut f),
            Page::Mixer => {}
        }
        ui.allocate_rect(Rect::from_min_max(o, Pos2::new(o.x + area.width() - 12.0, f.y + 28.0)), Sense::hover());
    });
}

// --- Inputs ------------------------------------------------------------------------------------

fn inputs(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, f: &mut Flow) {
    let p = ui.painter().clone();
    page_head(&p, c, f, "Inputs", Some(&sub_runs("Microphones and other recording devices are captured by the engine, so their audio can be processed and routed to any bus.", c)));
    let ix = f.x + 17.0;
    let iw = f.w - 34.0;
    // input channels
    let card = card_begin(&p, f, true);
    let mut y = h3(&p, c, ix, card.top + 15.0, "Input channels in this profile");
    let chans: Vec<_> = s.profile.channels.iter().filter(|ch| ch.kind != "app").collect();
    if chans.is_empty() {
        w::line(&p, Pos2::new(ix, y), 18.2, "No input channels yet.", w::sans(13.0), c.text_3);
        y += 18.2;
    }
    for (i, ch) in chans.iter().enumerate() {
        let rt = s.runtime.channels.get(&ch.id);
        y = row_sep(&p, c, ix, y, iw, i == 0);
        let rh = ROW_PAD * 2.0 + 18.2 + 16.8;
        let cy = y + rh / 2.0;
        icons::paint(&p, Pos2::new(ix + 4.0 + 8.0, cy), 16.0, match ch.kind.as_str() {
            "hardwareInput" => "mic",
            "testTone" => "tone",
            _ => "loop",
        }, c.text);
        let status = rt.map(|r| r.status.as_str()).unwrap_or("—");
        let tone = match status {
            "connected" | "generated" => Tone::Ok,
            "disconnected" => Tone::Danger,
            _ => Tone::Plain,
        };
        let mut right = rbadge(&p, c, ix + iw - 4.0, cy, status, tone) - 10.0;
        hmeter(&p, c, Rect::from_min_size(Pos2::new(right - 120.0, cy - 6.5), Vec2::new(120.0, 13.0)), app.meters.channels.get(&ch.id).copied());
        right -= 120.0 + 10.0;
        let tx = ix + 4.0 + 16.0 + 10.0;
        let tw = right - tx;
        w::line(&p, Pos2::new(tx, y + ROW_PAD), 18.2, &w::ellipsize(&p, &ch.name, &w::sans(13.0), tw), w::sans(13.0), c.text);
        let mut detail = if ch.kind == "testTone" { format!("Generated {} Hz tone", ch.tone_hz) } else { ch.device_name.clone() };
        if let Some(cap) = rt.and_then(|r| r.captures.first()) {
            detail += &format!(" · {}", cap.format);
        }
        if let Some(r) = rt.filter(|r| !r.error.is_empty() && r.status != "connected") {
            detail += &format!(" · {}", r.error);
        }
        w::line(&p, Pos2::new(tx, y + ROW_PAD + 18.2), 16.8, &w::ellipsize(&p, &detail, &w::sans(12.0), tw), w::sans(12.0), c.text_3);
        y += rh;
    }
    card_end(&p, c, f, card, y);

    // recording devices
    let card = card_begin(&p, f, false);
    let mut y = h3(&p, c, ix, card.top + 15.0, "Recording devices");
    let used: std::collections::HashSet<&str> = s.profile.channels.iter().map(|ch| ch.device_id.as_str()).collect();
    for (i, d) in s.devices.iter().filter(|d| d.flow == "capture").enumerate() {
        y = row_sep(&p, c, ix, y, iw, i == 0);
        let rh = ROW_PAD * 2.0 + 24.0;
        let cy = y + rh / 2.0;
        icons::paint(&p, Pos2::new(ix + 12.0, cy), 16.0, "mic", c.text);
        let is_used = used.contains(d.id.as_str());
        let (clicked, mut right) = rbtn(ui, c, ix + iw - 4.0, cy, Btn::new(if is_used { "Added" } else { "Add channel" }).small().disabled(d.state != "active" || is_used), ("in-add", &d.id));
        if clicked {
            app.send("createChannel", json!({ "type": "hardwareInput", "deviceId": d.id }));
        }
        right -= 10.0;
        let fw = w::width(&p, &d.format, &w::sans(12.0));
        w::line(&p, Pos2::new(right - fw, cy - 8.4), 16.8, &d.format, w::sans(12.0), c.text_3);
        right = device_badges(&p, c, right - fw - 10.0, cy, d);
        let tx = ix + 30.0;
        w::line(&p, Pos2::new(tx, cy - 9.1), 18.2, &w::ellipsize(&p, &d.name, &w::sans(13.0), right - tx), w::sans(13.0), c.text);
        y += rh;
    }
    card_end(&p, c, f, card, y);
}

// --- Outputs -----------------------------------------------------------------------------------

/// A `<select>` with a popup of options (label, value); `on_pick` gets the value.
fn select_menu(app: &mut App, ui: &Ui, c: &Palette, r: Rect, id: &str, current: &str, options: Vec<(String, String, bool)>, enabled: bool, on_pick: impl Fn(&mut App, String) + Clone + 'static) {
    if w::select(ui, c, r, Id::new(id), current, enabled).clicked() {
        let items = options
            .into_iter()
            .map(|(label, value, checked)| {
                let f = on_pick.clone();
                Item::button(label, move |a: &mut App| f(a, value)).checked(checked)
            })
            .collect();
        app.menu = Some(w::Menu { pos: Pos2::new(r.left(), r.bottom() + 2.0), min_width: r.width(), items, opened_frame: app.frame });
    }
}

fn outputs(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, f: &mut Flow) {
    let p = ui.painter().clone();
    page_head(&p, c, f, "Outputs", Some(&sub_runs("Main is dB-Deck's primary mix. It plays on the device you choose here — independent of the Windows default — and never switches to another device unless you add it as a fallback.", c)));
    let ix = f.x + 17.0;
    let iw = f.w - 34.0;
    let Some(main) = s.profile.main_bus().cloned() else { return };
    let active: Vec<&Device> = s.devices.iter().filter(|d| d.active_render()).collect();
    let rt = s.runtime.buses.get(&main.id);
    let (st, tone) = bus_status(rt);

    // Main output
    let card = card_begin(&p, f, true);
    let mut y = h3(&p, c, ix, card.top + 15.0, "Main output");
    let label = if main.device_id.is_empty() {
        "— None (Main is silent) —".to_string()
    } else if active.iter().any(|d| d.id == main.device_id) {
        main.device_name.clone()
    } else {
        format!("{} (disconnected)", if main.device_name.is_empty() { "Saved device" } else { &main.device_name })
    };
    let longest = active.iter().map(|d| w::width(&p, &d.name, &w::sans(13.0))).fold(w::width(&p, &label, &w::sans(13.0)), f32::max);
    let sw = (longest + w::SELECT_EXTRA).max(320.0);
    let sr = Rect::from_min_size(Pos2::new(ix, y), Vec2::new(sw, 33.0));
    let mut opts = vec![("— None (Main is silent) —".to_string(), String::new(), main.device_id.is_empty())];
    opts.extend(active.iter().map(|d| (d.name.clone(), d.id.clone(), d.id == main.device_id)));
    select_menu(app, ui, c, sr, "out-main", &label, opts, true, |a, v| a.send("setMainOutput", json!({ "deviceId": v })));
    let cy = sr.center().y;
    let mut x = sr.right() + 10.0;
    w::dot(&p, c, Pos2::new(x + 4.0, cy), tone, 8.0);
    x += 8.0 + 4.0 + 10.0;
    x += w::line(&p, Pos2::new(x, cy - 9.1), 18.2, &st, w::sans(13.0), c.text_2) + 10.0;
    if let Some(ms) = rt.map(|r| r.output_latency_ms).filter(|m| *m > 0.0) {
        w::line(&p, Pos2::new(x, cy - 8.4), 16.8, &format!("output buffer ≈ {ms:.1} ms"), w::sans(12.0), c.text_3);
    }
    y = sr.bottom();
    if rt.is_some_and(|r| r.status == "disconnected") {
        y += 10.0;
        let text = format!(
            "{} is disconnected. Managed audio to Main is stopped and your routing is kept. It reconnects automatically when the device returns{}",
            if main.device_name.is_empty() { "The Main output" } else { &main.device_name },
            if main.fallback_device_ids.is_empty() { ". Add a fallback below if you want audio to continue elsewhere." } else { ", or plays on a fallback you authorised below." }
        );
        let th = w::paragraph_height(&p, iw - 24.0 - 26.0, &text, 13.0);
        let nr = Rect::from_min_size(Pos2::new(ix, y), Vec2::new(iw, th + 22.0));
        w::notice_box(&p, c, nr, Tone::Danger);
        icons::paint(&p, Pos2::new(nr.left() + 21.0, nr.top() + 20.0), 16.0, "warn", c.text);
        w::paragraph(&p, Pos2::new(nr.left() + 39.0, nr.top() + 11.0), iw - 50.0, &text, 13.0, c.text);
        y = nr.bottom();
    }
    y += 14.0;
    w::line(&p, Pos2::new(ix, y), 16.8, "Authorised fallbacks (used in order only while the Main device is unavailable)", w::sans(12.0), c.text_2);
    y += 16.8 + 6.0;
    for (i, id) in main.fallback_device_ids.iter().enumerate() {
        y = row_sep(&p, c, ix, y, iw, i == 0);
        let rh = ROW_PAD * 2.0 + 24.0;
        let cy = y + rh / 2.0;
        w::line(&p, Pos2::new(ix + 4.0, cy - 8.4), 16.8, &(i + 1).to_string(), w::mono(12.0), c.text_3);
        let name = s.devices.iter().find(|d| &d.id == id).map(|d| d.name.clone()).unwrap_or_else(|| "Unavailable device".into());
        let b = Btn { danger_text: true, ..Btn::new("Remove").kind(Kind::Ghost).small() };
        let (clicked, right) = rbtn(ui, c, ix + iw - 4.0, cy, b, ("fb-rm", id));
        if clicked {
            let rest: Vec<&String> = main.fallback_device_ids.iter().filter(|x| *x != id).collect();
            app.send("updateBus", json!({ "id": main.id, "fallbackDeviceIds": rest }));
        }
        w::line(&p, Pos2::new(ix + 24.0, cy - 9.1), 18.2, &w::ellipsize(&p, &name, &w::sans(13.0), right - 10.0 - ix - 24.0), w::sans(13.0), c.text);
        y += rh;
    }
    let candidates: Vec<(String, String, bool)> = active.iter().filter(|d| d.id != main.device_id && !main.fallback_device_ids.contains(&d.id)).map(|d| (d.name.clone(), d.id.clone(), false)).collect();
    let fw = candidates.iter().map(|o| w::width(&p, &o.0, &w::sans(13.0))).fold(w::width(&p, "Add fallback device…", &w::sans(13.0)), f32::max) + w::SELECT_EXTRA;
    let fr = Rect::from_min_size(Pos2::new(ix, y), Vec2::new(fw, 33.0));
    let (mid, fbs) = (main.id.clone(), main.fallback_device_ids.clone());
    select_menu(app, ui, c, fr, "out-fallback", "Add fallback device…", candidates, true, move |a, v| {
        let mut l = fbs.clone();
        l.push(v);
        a.send("updateBus", json!({ "id": mid, "fallbackDeviceIds": l }));
    });
    card_end(&p, c, f, card, fr.bottom());

    // Windows volume
    let card = card_begin(&p, f, false);
    let mut y = h3(&p, c, ix, card.top + 15.0, "Windows volume");
    y += w::paragraph(&p, Pos2::new(ix, y), iw, "These control the Windows endpoint volume (the same one as Quick Settings and the keyboard volume keys). They are separate from the Main bus level inside dB-Deck.", 12.0, c.text_2) + 12.0;
    for (i, (label, ep, target)) in [("Windows default device", &s.windows_volume.default, "default"), ("Main output device", &s.windows_volume.main, "main")].into_iter().enumerate() {
        if i > 0 {
            y += 8.0;
        }
        let cy = y + 16.8;
        w::line(&p, Pos2::new(ix, cy - 8.4), 16.8, label, w::sans(12.0), c.text_2);
        crate::shell::volume_widget(app, ui, c, ep, target, ix + 150.0 + 10.0, cy, false);
        y += 33.6;
    }
    card_end(&p, c, f, card, y);

    // Buses
    let card = card_begin(&p, f, false);
    let mut y = h3(&p, c, ix, card.top + 15.0, "Buses");
    for (i, b) in s.profile.buses.iter().enumerate() {
        y = row_sep(&p, c, ix, y, iw, i == 0);
        let rh = ROW_PAD * 2.0 + 33.0;
        let cy = y + rh / 2.0;
        let rt = s.runtime.buses.get(&b.id);
        let (st, tone) = bus_status(rt);
        icons::paint(&p, Pos2::new(ix + 12.0, cy), 16.0, if b.is_main { "output" } else { "bus" }, c.text);
        let mut x = ix + 30.0;
        w::line(&p, Pos2::new(x, cy - 9.1), 18.2, &w::ellipsize(&p, &b.name, &semibold(13.0), 120.0), semibold(13.0), c.text);
        x += 120.0 + 10.0;
        let label = if b.device_id.is_empty() {
            "— No output —".to_string()
        } else if active.iter().any(|d| d.id == b.device_id) {
            b.device_name.clone()
        } else {
            format!("{} (disconnected)", b.device_name)
        };
        let longest = active.iter().map(|d| w::width(&p, &d.name, &w::sans(13.0))).fold(w::width(&p, &label, &w::sans(13.0)), f32::max);
        let sw = (longest + w::SELECT_EXTRA).max(260.0);
        let sr = Rect::from_min_size(Pos2::new(x, cy - 16.4), Vec2::new(sw, 33.0));
        let mut opts = vec![("— No output —".to_string(), String::new(), b.device_id.is_empty())];
        opts.extend(active.iter().map(|d| (d.name.clone(), d.id.clone(), d.id == b.device_id)));
        let bid = b.id.clone();
        select_menu(app, ui, c, sr, &format!("bus-dev-{}", b.id), &label, opts, !b.is_main, move |a, v| a.send("updateBus", json!({ "id": bid, "deviceId": v })));
        x = sr.right() + 10.0;
        w::dot(&p, c, Pos2::new(x + 4.0, cy), tone, 8.0);
        x += 8.0 + 10.0;
        let mut right = ix + iw - 4.0;
        if !b.is_main {
            let del = Btn { danger_text: true, ..Btn::new("Delete").kind(Kind::Ghost).small() };
            let (clicked, l) = rbtn(ui, c, right, cy, del, ("bus-del", &b.id));
            if clicked {
                app.delete_with_undo("deleteBus", json!({ "id": b.id }), &format!("bus \"{}\"", b.name));
            }
            right = l - 10.0;
        }
        hmeter(&p, c, Rect::from_min_size(Pos2::new(right - 110.0, cy - 6.5), Vec2::new(110.0, 13.0)), app.meters.buses.get(&b.id).copied());
        right -= 110.0 + 10.0;
        w::line(&p, Pos2::new(x, cy - 8.4), 16.8, &w::ellipsize(&p, &st, &w::sans(12.0), (right - x).max(0.0)), w::sans(12.0), c.text_3);
        y += rh;
    }
    y += 10.0;
    let nb = Btn::new("New bus").small().icon("plus", 12.0);
    let nw = nb.width(&p);
    if nb.show(ui, c, Rect::from_min_size(Pos2::new(ix, y), Vec2::new(nw, 24.0)), Id::new("out-new-bus")).clicked() {
        app.send("createBus", json!({ "name": format!("Bus {}", s.profile.buses.len()) }));
    }
    card_end(&p, c, f, card, y + 24.0);

    // Playback devices
    let card = card_begin(&p, f, false);
    let mut y = h3(&p, c, ix, card.top + 15.0, "Playback devices");
    for (i, d) in s.devices.iter().filter(|d| d.flow == "render").enumerate() {
        y = row_sep(&p, c, ix, y, iw, i == 0);
        let rh = ROW_PAD * 2.0 + 18.2;
        let cy = y + rh / 2.0;
        icons::paint(&p, Pos2::new(ix + 12.0, cy), 16.0, "output", c.text);
        let fw = w::width(&p, &d.format, &w::sans(12.0));
        let right = ix + iw - 4.0;
        w::line(&p, Pos2::new(right - fw, cy - 8.4), 16.8, &d.format, w::sans(12.0), c.text_3);
        let r2 = device_badges(&p, c, right - fw - 10.0, cy, d);
        w::line(&p, Pos2::new(ix + 30.0, cy - 9.1), 18.2, &w::ellipsize(&p, &d.name, &w::sans(13.0), r2 - ix - 30.0), w::sans(13.0), c.text);
        y += rh;
    }
    card_end(&p, c, f, card, y);
}

// --- Virtual devices --------------------------------------------------------------------------------

fn virtual_row(app: &mut App, ui: &Ui, c: &Palette, d: &Device, used: &std::collections::HashSet<&str>, ix: f32, iw: f32, mut y: f32, first: bool) -> f32 {
    let p = ui.painter().clone();
    y = row_sep(&p, c, ix, y, iw, first);
    let rh = ROW_PAD * 2.0 + 24.0;
    let cy = y + rh / 2.0;
    let render = d.flow == "render";
    icons::paint(&p, Pos2::new(ix + 12.0, cy), 16.0, if render { "output" } else { "mic" }, c.text);
    let mut right = ix + iw - 4.0;
    let off = d.state != "active";
    if render {
        let (cl, l) = rbtn(ui, c, right, cy, Btn::new("New bus to it").small().disabled(off), ("v-bus", &d.id));
        if cl {
            app.send("createBus", json!({ "name": d.name.split(" (").next().unwrap_or(&d.name), "deviceId": d.id }));
        }
        let (cl, l) = rbtn(ui, c, l - 10.0, cy, Btn::new("Capture as input").small().disabled(used.contains(d.id.as_str()) || off), ("v-cap", &d.id));
        if cl {
            app.send("createChannel", json!({ "type": "endpointLoopback", "deviceId": d.id }));
        }
        right = l - 10.0;
    } else {
        let (cl, l) = rbtn(ui, c, right, cy, Btn::new("Add as input").small().disabled(used.contains(d.id.as_str()) || off), ("v-in", &d.id));
        if cl {
            app.send("createChannel", json!({ "type": "hardwareInput", "deviceId": d.id }));
        }
        right = l - 10.0;
    }
    if off {
        right = rbadge(&p, c, right, cy, &d.state, Tone::Warn) - 10.0;
    }
    right = rbadge(&p, c, right, cy, if render { "playback" } else { "recording" }, Tone::Plain) - 10.0;
    w::line(&p, Pos2::new(ix + 30.0, cy - 9.1), 18.2, &w::ellipsize(&p, &d.name, &w::sans(13.0), right - ix - 30.0), w::sans(13.0), c.text);
    y + rh
}

fn virtual_devices(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, f: &mut Flow) {
    let p = ui.painter().clone();
    page_head(&p, c, f, "Virtual Devices", Some(&sub_runs("Virtual devices let other apps send audio into dB-Deck, or record a dB-Deck bus (for example in OBS or Discord).", c)));
    let ix = f.x + 17.0;
    let iw = f.w - 34.0;
    let used: std::collections::HashSet<&str> = s.profile.channels.iter().map(|ch| ch.device_id.as_str()).collect();
    let drv = &s.driver;
    if drv.installed {
        let card = card_begin(&p, f, true);
        let ty = card.top + 15.0;
        icons::paint(&p, Pos2::new(ix + 7.0, ty + H3 / 2.0), 14.0, "virtual", c.text);
        let tw = w::line(&p, Pos2::new(ix + 18.0, ty), H3, "dB-Deck Virtual Cable", semibold(14.0), c.text);
        w::badge(&p, c, ix + 18.0 + tw + 4.0, ty + H3 / 2.0, "installed", Tone::Ok, None);
        let mut y = ty + H3 + 10.0;
        y += w::paragraph(&p, Pos2::new(ix, y), iw, &drv.message, 12.0, c.text_2) + 12.0;
        for (i, d) in drv.endpoints.iter().enumerate() {
            y = virtual_row(app, ui, c, d, &used, ix, iw, y, i == 0);
        }
        card_end(&p, c, f, card, y);
    } else {
        let runs = [w::run("dB-Deck's virtual cable driver is not installed. ", semibold(13.0), c.text), w::run(&drv.message, w::sans(13.0), c.text)];
        let lines = w::wrap(&p, &runs, f.w - 24.0 - 26.0);
        let h = lines.len() as f32 * 13.0 * LH + 20.0 + 2.0;
        let nr = Rect::from_min_size(Pos2::new(f.x, f.y), Vec2::new(f.w, h));
        w::notice_box(&p, c, nr, Tone::Warn);
        icons::paint(&p, Pos2::new(nr.left() + 21.0, nr.top() + 20.0), 16.0, "warn", c.text);
        w::paint_lines(&p, Pos2::new(nr.left() + 39.0, nr.top() + 11.0), 13.0 * LH, &lines);
        f.y = nr.bottom();
    }
    // how-to card
    let card = card_begin(&p, f, false);
    let mut y = h3(&p, c, ix, card.top + 15.0, "How to route with a virtual cable");
    let steps: [Vec<w::Run>; 2] = [
        vec![
            w::run("App → dB-Deck:", semibold(13.0), c.text_2),
            w::run(" in Windows Settings › Sound › Volume mixer, set the app's output to the cable's playback side. Then use ", w::sans(13.0), c.text_2),
            w::run("Capture as input", FontIdItalic::font(), c.text_2),
            w::run(" on that playback side.", w::sans(13.0), c.text_2),
        ],
        vec![
            w::run("dB-Deck → app:", semibold(13.0), c.text_2),
            w::run(" use ", w::sans(13.0), c.text_2),
            w::run("New bus to it", FontIdItalic::font(), c.text_2),
            w::run(" on the cable's playback side, and pick the cable's recording side in OBS or Discord.", w::sans(13.0), c.text_2),
        ],
    ];
    let lh = 13.0 * 1.7;
    for (i, st) in steps.iter().enumerate() {
        w::line(&p, Pos2::new(ix + 4.0, y), lh, &format!("{}.", i + 1), w::sans(13.0), c.text_2);
        let lines = w::wrap(&p, st, iw - 18.0);
        y += w::paint_lines(&p, Pos2::new(ix + 18.0, y), lh, &lines);
    }
    y += 4.0;
    if !drv.cable_pairs.is_empty() {
        let name = |id: &str| s.devices.iter().find(|d| d.id == id).map(|d| d.name.clone()).unwrap_or(id.to_string());
        let pairs: Vec<String> = drv.cable_pairs.iter().map(|pp| format!("{} → {}", name(&pp.playback), name(&pp.recording))).collect();
        y += 12.0;
        y += w::paragraph(&p, Pos2::new(ix, y), iw, &format!("Recognised cable pairs (used for feedback protection): {}", pairs.join("; ")), 12.0, c.text_3);
    }
    card_end(&p, c, f, card, y);
    // other endpoints
    let card = card_begin(&p, f, false);
    let mut y = h3(&p, c, ix, card.top + 15.0, &format!("Other virtual endpoints ({})", drv.third_party_virtual_endpoints.len()));
    if drv.third_party_virtual_endpoints.is_empty() {
        w::line(&p, Pos2::new(ix, y), 18.2, "No other virtual audio devices were detected.", w::sans(13.0), c.text_3);
        y += 18.2;
    }
    for (i, d) in drv.third_party_virtual_endpoints.iter().enumerate() {
        y = virtual_row(app, ui, c, d, &used, ix, iw, y, i == 0);
    }
    card_end(&p, c, f, card, y);
}

/// `<em>`: egui has no italic Segoe here, so emphasis keeps the regular face (the web's italic is
/// a synthesized slant).
struct FontIdItalic;
impl FontIdItalic {
    fn font() -> egui::FontId {
        w::sans(13.0)
    }
}

// --- Profiles & scenes ---------------------------------------------------------------------------

fn prompt(title: &str, initial: &str, submit: &str, run: impl Fn(&App, String) + 'static) -> Modal {
    Modal::Prompt { title: title.into(), label: "Name".into(), text: initial.into(), submit: submit.into(), on_submit: Box::new(run) }
}

fn profiles(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, f: &mut Flow) {
    let p = ui.painter().clone();
    let sub = [
        w::run("A ", w::sans(13.0), c.text_2),
        w::run("profile", semibold(13.0), c.text_2),
        w::run(" is a complete mixer setup — channels, groups, buses, routing, effects and outputs. A ", w::sans(13.0), c.text_2),
        w::run("scene", semibold(13.0), c.text_2),
        w::run(" is a quick snapshot of levels, mutes and send levels inside the current profile, and switches without restarting any device.", w::sans(13.0), c.text_2),
    ];
    page_head(&p, c, f, "Profiles & Scenes", Some(&sub));
    // .grid2: two columns when there is room for 340px each
    let cols = if f.w >= 340.0 * 2.0 + 12.0 { 2 } else { 1 };
    let col_w = (f.w - 12.0 * (cols - 1) as f32) / cols as f32;
    let top = f.y;
    let slots = [p.add(Shape::Noop), p.add(Shape::Noop)];
    let mut bottoms: Vec<f32> = vec![];
    for col in 0..2 {
        // `.card + .card { margin-top: 12px }` applies inside the grid too
        let (x, y0) = if cols == 2 { (f.x + col as f32 * (col_w + 12.0), top + col as f32 * 12.0) } else { (f.x, if col == 0 { top } else { bottoms[0] + 12.0 }) };
        let ix = x + 17.0;
        let iw = col_w - 34.0;
        let mut y = y0 + 15.0;
        // header row: title + buttons (row, margin-bottom 6)
        let cy = y + 12.0;
        if col == 0 {
            let mut right = ix + iw;
            let importing = false;
            let (cl, l) = rbtn(ui, c, right, cy, Btn::new(if importing { "Importing…" } else { "Import from Voicemeeter" }).small(), "prof-import");
            if cl {
                app.engine.send_with(
                    "importVoicemeeter",
                    json!({}),
                    false,
                    Some(Box::new(|r| {
                        let _ = r; // the new profile appears in the list; the web UI's summary dialog is not ported yet
                    })),
                );
            }
            right = l - 10.0;
            let name = s.profile.name.clone();
            let (cl, l) = rbtn(ui, c, right, cy, Btn::new("Duplicate").small(), "prof-dup");
            if cl {
                app.modal = Some(prompt("Duplicate current profile", &format!("{name} copy"), "Duplicate", |a, n| a.send("createProfile", json!({ "name": n, "copyCurrent": true }))));
            }
            right = l - 10.0;
            let (cl, l) = rbtn(ui, c, right, cy, Btn::new("New").small().icon("plus", 12.0), "prof-new");
            if cl {
                app.modal = Some(prompt("New profile", "Streaming", "Create", |a, n| a.send("createProfile", json!({ "name": n }))));
            }
            w::line(&p, Pos2::new(ix, cy - H3 / 2.0), H3, &w::ellipsize(&p, "Profiles", &semibold(14.0), l - 10.0 - ix), semibold(14.0), c.text);
            y += 24.0 + 6.0;
            for (i, pr) in s.profiles.iter().enumerate() {
                y = row_sep(&p, c, ix, y, iw, i == 0);
                let rh = ROW_PAD * 2.0 + 24.0;
                let cy = y + rh / 2.0;
                let active = pr.id == s.active_profile_id;
                w::dot(&p, c, Pos2::new(ix + 8.0, cy), if active { Tone::Ok } else { Tone::Plain }, 8.0);
                let mut right = ix + iw - 4.0;
                let del = Btn { danger_text: true, ..Btn::new("Delete").kind(Kind::Ghost).small().disabled(active || s.profiles.len() == 1) };
                let (cl, l) = rbtn(ui, c, right, cy, del, ("prof-del", &pr.id));
                if cl {
                    let (id, n) = (pr.id.clone(), pr.name.clone());
                    app.modal = Some(Modal::Confirm {
                        title: "Delete profile?".into(),
                        text: format!("“{n}” and all its channels, buses, routing and scenes will be deleted. This can't be undone."),
                        confirm: "Delete profile".into(),
                        on_confirm: Box::new(move |a| a.send("deleteProfile", json!({ "id": id }))),
                    });
                }
                right = l - 10.0;
                let (cl, l) = rbtn(ui, c, right, cy, Btn::new("Rename").kind(Kind::Ghost).small(), ("prof-ren", &pr.id));
                if cl {
                    let id = pr.id.clone();
                    app.modal = Some(prompt("Rename profile", &pr.name, "Rename", move |a, n| a.send("renameProfile", json!({ "id": id, "name": n }))));
                }
                right = l - 10.0;
                if active {
                    right = rbadge(&p, c, right, cy, "Active", Tone::Accent) - 10.0;
                } else {
                    let (cl, l) = rbtn(ui, c, right, cy, Btn::new("Load").kind(Kind::Primary).small(), ("prof-load", &pr.id));
                    if cl {
                        app.send("loadProfile", json!({ "id": pr.id }));
                    }
                    right = l - 10.0;
                }
                let tx = ix + 4.0 + 8.0 + 10.0;
                w::line(&p, Pos2::new(tx, cy - 9.1), 18.2, &w::ellipsize(&p, &pr.name, &w::sans(13.0), right - tx), w::sans(13.0), c.text);
                y += rh;
            }
        } else {
            let (cl, l) = rbtn(ui, c, ix + iw, cy, Btn::new("Save current").small().icon("plus", 12.0), "scene-save");
            if cl {
                app.modal = Some(prompt("Save current levels as a scene", "Late Night", "Save", |a, n| a.send("createScene", json!({ "name": n }))));
            }
            let title = format!("Scenes in “{}”", s.profile.name);
            w::line(&p, Pos2::new(ix, cy - H3 / 2.0), H3, &w::ellipsize(&p, &title, &semibold(14.0), l - 10.0 - ix), semibold(14.0), c.text);
            y += 24.0 + 6.0;
            if s.profile.scenes.is_empty() {
                y += w::paragraph(&p, Pos2::new(ix, y), iw, "No scenes yet. Set your levels, then save them as a scene.", 13.0, c.text_3);
            }
            for (i, sc) in s.profile.scenes.iter().enumerate() {
                y = row_sep(&p, c, ix, y, iw, i == 0);
                let rh = ROW_PAD * 2.0 + 24.0;
                let cy = y + rh / 2.0;
                icons::paint(&p, Pos2::new(ix + 12.0, cy), 16.0, "scene", c.text);
                let mut right = ix + iw - 4.0;
                let del = Btn { danger_text: true, ..Btn::new("Delete").kind(Kind::Ghost).small() };
                let (cl, l) = rbtn(ui, c, right, cy, del, ("sc-del", &sc.id));
                if cl {
                    app.delete_with_undo("deleteScene", json!({ "id": sc.id }), &format!("scene \"{}\"", sc.name));
                }
                right = l - 10.0;
                let (cl, l) = rbtn(ui, c, right, cy, Btn::new("Rename").kind(Kind::Ghost).small(), ("sc-ren", &sc.id));
                if cl {
                    let id = sc.id.clone();
                    app.modal = Some(prompt("Rename scene", &sc.name, "Rename", move |a, n| a.send("updateScene", json!({ "id": id, "name": n }))));
                }
                right = l - 10.0;
                let (cl, l) = rbtn(ui, c, right, cy, Btn::new("Update").kind(Kind::Ghost).small(), ("sc-up", &sc.id));
                if cl {
                    app.send("updateScene", json!({ "id": sc.id, "recapture": true }));
                }
                right = l - 10.0;
                let (cl, l) = rbtn(ui, c, right, cy, Btn::new("Apply").kind(Kind::Primary).small(), ("sc-apply", &sc.id));
                if cl {
                    app.send("applyScene", json!({ "id": sc.id }));
                }
                right = l - 10.0;
                w::line(&p, Pos2::new(ix + 30.0, cy - 9.1), 18.2, &w::ellipsize(&p, &sc.name, &w::sans(13.0), right - ix - 30.0), w::sans(13.0), c.text);
                y += rh;
            }
        }
        bottoms.push(y + 14.0 + 1.0);
        let _ = x;
    }
    // the grid stretches both cards to the taller one when they sit side by side
    let tallest = bottoms.iter().cloned().fold(0.0, f32::max);
    for (col, b) in bottoms.iter().enumerate() {
        let (x, y0, bottom) = if cols == 2 { (f.x + col as f32 * (col_w + 12.0), top + col as f32 * 12.0, tallest) } else { (f.x, if col == 0 { top } else { bottoms[0] + 12.0 }, *b) };
        let r = Rect::from_min_max(Pos2::new(x, y0), Pos2::new(x + col_w, bottom));
        p.set(slots[col], card_shape(c, r));
    }
    f.y = if cols == 2 { tallest } else { *bottoms.last().unwrap() };
}

fn card_shape(c: &Palette, r: Rect) -> Shape {
    Shape::Rect(egui::epaint::RectShape::new(r, 14, c.surface_2, Stroke::new(1.0_f32, c.border), StrokeKind::Inside))
}

// --- Routing ----------------------------------------------------------------------------------------

fn routing(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, f: &mut Flow) {
    let p = ui.painter().clone();
    page_head(&p, c, f, "Routing matrix", Some(&sub_runs("Every channel can feed any number of buses at its own level. Buses can also feed other buses. dB-Deck rejects routes that would form a loop.", c)));
    let theme = app.theme;
    let buses = &s.profile.buses;
    // `.matrix` cells: padding 6 10; a cell holds a checkbox (13 + 3/4px margins), a 70px range
    // input (16px high with 2px margins, so rows are 33px), the "pre" checkbox and a note
    let head_h = 32.0;
    let row_h = 33.0;
    let pre_w = 20.0 + w::width(&p, " pre", &w::sans(12.0));
    let cell_core = 20.0 + 6.0 + 74.0 + 6.0 + pre_w;
    let note_w = |ch: &crate::model::Channel, b: &crate::model::Bus| -> f32 {
        let st = s.runtime.channels.get(&ch.id).and_then(|r| r.sends.get(&b.id)).map(|x| x.state.clone()).unwrap_or_default();
        let on = ch.sends.iter().any(|x| x.bus_id == b.id && x.enabled);
        match st.as_str() {
            "blocked" => 6.0 + 13.0,
            "session-only" if on => 6.0 + w::width(&p, "logical", &w::sans(12.0)),
            _ => 0.0,
        }
    };
    let cell_w: Vec<f32> = buses
        .iter()
        .map(|b| {
            let content = s.profile.channels.iter().map(|ch| cell_core + note_w(ch, b)).fold(cell_core, f32::max);
            (content.max(110.0) + 20.0).max(w::width(&p, &b.name, &semibold(13.0)) + 20.0) + 1.0
        })
        .collect();
    let name_w = s
        .profile
        .channels
        .iter()
        .map(|ch| w::width(&p, &w::ellipsize(&p, &ch.name, &w::sans(13.0), 180.0), &w::sans(13.0)) + 10.0 + w::badge_width(&p, "Managed", false))
        .fold(w::width(&p, "Channel", &semibold(13.0)), f32::max)
        + 20.0
        + 1.0;
    let table_w = name_w + cell_w.iter().sum::<f32>();
    let rows = s.profile.channels.len();
    let tr = Rect::from_min_size(Pos2::new(f.x, f.y), Vec2::new(f.w, head_h + rows as f32 * row_h + 2.0));
    let shown = Rect::from_min_size(tr.min, Vec2::new((table_w + 2.0).min(f.w), tr.height()));
    p.rect(shown, 10, Color32::TRANSPARENT, Stroke::new(1.0_f32, c.border), StrokeKind::Inside);
    let clip = p.with_clip_rect(shown.shrink(1.0));
    let x = tr.left() + 1.0;
    let y0 = tr.top() + 1.0;
    clip.rect_filled(Rect::from_min_size(Pos2::new(x, y0), Vec2::new(table_w, head_h)), 0, c.surface_2);
    let mut cx = x;
    for (i, label) in std::iter::once("Channel".to_string()).chain(buses.iter().map(|b| b.name.clone())).enumerate() {
        let cw = if i == 0 { name_w } else { cell_w[i - 1] };
        w::line_centered(&clip, cx + cw / 2.0, y0 + 6.0, 19.0, &label, semibold(13.0), c.text);
        clip.rect_filled(Rect::from_min_size(Pos2::new(cx + cw - 1.0, y0), Vec2::new(1.0, head_h + rows as f32 * row_h)), 0, c.border);
        cx += cw;
    }
    clip.rect_filled(Rect::from_min_size(Pos2::new(x, y0 + head_h - 1.0), Vec2::new(table_w, 1.0)), 0, c.border);
    let mut y = y0 + head_h;
    for ch in &s.profile.channels {
        let rt = s.runtime.channels.get(&ch.id);
        let managed = rt.is_some_and(|r| r.capability == "managed");
        let cy = y + (row_h - 1.0) / 2.0;
        let name = w::ellipsize(&clip, &ch.name, &w::sans(13.0), 180.0);
        let nw = w::line(&clip, Pos2::new(x + 10.0, cy - 9.1), 18.2, &name, w::sans(13.0), c.text);
        w::badge(&clip, c, x + 10.0 + nw + 10.0, cy, if managed { "Managed" } else { "Windows" }, if managed { Tone::Accent } else { Tone::Plain }, None);
        let mut cx = x + name_w;
        for (bi, b) in buses.iter().enumerate() {
            let send = ch.sends.iter().find(|x| x.bus_id == b.id);
            let on = send.is_some_and(|x| x.enabled);
            let sr = rt.and_then(|r| r.sends.get(&b.id));
            let mut ex = cx + 10.0;
            if checkbox(ui, c, theme, Rect::from_min_size(Pos2::new(ex + 4.0, cy - 6.5), Vec2::splat(13.0)), Id::new(("rt-on", &ch.id, &b.id)), on, true) {
                app.send("setSend", json!({ "channelId": ch.id, "busId": b.id, "enabled": !on }));
            }
            ex += 20.0 + 6.0;
            let key = format!("rt-gain:{}:{}", ch.id, b.id);
            let g = send.map_or(1.0, |x| x.gain);
            let shown_v = app.drag.as_ref().filter(|d| d.key == key).map_or(g, |d| d.value);
            let (resp, v) = w::hslider(ui, c, Rect::from_min_size(Pos2::new(ex + 2.0, cy - 8.0), Vec2::new(70.0, 16.0)), Id::new(("rt-gain", &key)), shown_v, 0.0, 1.5, 0.01, on);
            if let Some(v) = v {
                app.drag = Some(crate::app::Drag { key: key.clone(), value: v, last_sent: std::time::Instant::now(), pending: false });
                app.send_quiet("setSend", json!({ "channelId": ch.id, "busId": b.id, "gain": v }));
            }
            if (resp.drag_stopped() || resp.clicked()) && app.drag.as_ref().is_some_and(|d| d.key == key) {
                app.drag = None;
            }
            ex += 74.0 + 6.0;
            let pre = send.is_some_and(|x| x.pre_fader);
            if checkbox(ui, c, theme, Rect::from_min_size(Pos2::new(ex + 4.0, cy - 6.5), Vec2::splat(13.0)), Id::new(("rt-pre", &ch.id, &b.id)), pre, on) {
                app.send("setSend", json!({ "channelId": ch.id, "busId": b.id, "preFader": !pre }));
            }
            ex += 20.0;
            // the label's text sits on the checkbox's baseline, a little below centre
            ex += w::line(&clip, Pos2::new(ex, cy - 6.4), 16.8, " pre", w::sans(12.0), c.text_3) + 6.0;
            match sr.map(|x| x.state.as_str()) {
                Some("blocked") => icons::paint(&clip, Pos2::new(ex + 6.5, cy), 13.0, "warn", c.text),
                Some("session-only") if on => {
                    w::line(&clip, Pos2::new(ex, cy - 8.4), 16.8, "logical", w::sans(12.0), c.text_3);
                }
                _ => {}
            }
            if let Some(reason) = sr.map(|x| x.reason.clone()).filter(|r| !r.is_empty()) {
                ui.interact(Rect::from_min_size(Pos2::new(cx, y), Vec2::new(cell_w[bi], row_h)).intersect(shown), Id::new(("rt-tip", &ch.id, &b.id)), Sense::hover()).on_hover_text(reason);
            }
            cx += cell_w[bi];
        }
        clip.rect_filled(Rect::from_min_size(Pos2::new(x, y + row_h - 1.0), Vec2::new(table_w, 1.0)), 0, c.border);
        y += row_h;
    }
    // an unstyled h3 (15.2px bold) with an inline 22px top margin and its 1em bottom margin
    f.y = tr.bottom() + 22.0;
    w::line(&p, Pos2::new(f.x, f.y), 20.2, "Bus to bus", semibold(15.21), c.text);
    f.y += 20.2 + 15.2;
    let from_w = buses.iter().map(|b| w::width(&p, &b.name, &semibold(13.0))).fold(w::width(&p, "From \\ To", &semibold(13.0)), f32::max) + 20.0 + 1.0;
    let bb_core: f32 = 20.0 + 6.0 + 74.0;
    let cws: Vec<f32> = buses.iter().map(|b| (bb_core.max(110.0) + 20.0).max(w::width(&p, &b.name, &semibold(13.0)) + 20.0) + 1.0).collect();
    let tw = from_w + cws.iter().sum::<f32>();
    let brow = 32.0;
    let tr = Rect::from_min_size(Pos2::new(f.x, f.y), Vec2::new(f.w, head_h + buses.len() as f32 * brow + 2.0));
    p.rect(tr, 10, Color32::TRANSPARENT, Stroke::new(1.0_f32, c.border), StrokeKind::Inside);
    let clip = p.with_clip_rect(tr.shrink(1.0));
    let x = tr.left() + 1.0;
    let y0 = tr.top() + 1.0;
    clip.rect_filled(Rect::from_min_size(Pos2::new(x, y0), Vec2::new(tw, head_h)), 0, c.surface_2);
    let mut cx = x;
    for (i, label) in std::iter::once("From \\ To".to_string()).chain(buses.iter().map(|b| b.name.clone())).enumerate() {
        let cw = if i == 0 { from_w } else { cws[i - 1] };
        w::line_centered(&clip, cx + cw / 2.0, y0 + 6.0, 19.0, &label, semibold(13.0), c.text);
        clip.rect_filled(Rect::from_min_size(Pos2::new(cx + cw - 1.0, y0), Vec2::new(1.0, head_h + buses.len() as f32 * brow)), 0, c.border);
        cx += cw;
    }
    clip.rect_filled(Rect::from_min_size(Pos2::new(x, y0 + head_h - 1.0), Vec2::new(tw, 1.0)), 0, c.border);
    let mut y = y0 + head_h;
    for from in buses {
        let cy = y + (brow - 1.0) / 2.0;
        w::line(&clip, Pos2::new(x + 10.0, cy - 9.1), 18.2, &from.name, semibold(13.0), c.text);
        let mut cx = x + from_w;
        for (ti, to) in buses.iter().enumerate() {
            if from.id == to.id {
                w::line_centered(&clip, cx + cws[ti] / 2.0, cy - 9.1, 18.2, "—", w::sans(13.0), c.text_3);
            } else {
                let send = from.bus_sends.iter().find(|x| x.bus_id == to.id);
                let on = send.is_some_and(|x| x.enabled);
                let ex = cx + 10.0;
                if checkbox(ui, c, theme, Rect::from_min_size(Pos2::new(ex + 4.0, cy - 6.5), Vec2::splat(13.0)), Id::new(("bb-on", &from.id, &to.id)), on, true) {
                    app.send("setBusSend", json!({ "fromBusId": from.id, "toBusId": to.id, "enabled": !on }));
                }
                let key = format!("bb:{}:{}", from.id, to.id);
                let g = send.map_or(1.0, |x| x.gain);
                let shown_v = app.drag.as_ref().filter(|d| d.key == key).map_or(g, |d| d.value);
                let (resp, v) = w::hslider(ui, c, Rect::from_min_size(Pos2::new(ex + 26.0 + 2.0, cy - 8.0), Vec2::new(70.0, 16.0)), Id::new(("bb-gain", &key)), shown_v, 0.0, 1.5, 0.01, on);
                if let Some(v) = v {
                    app.drag = Some(crate::app::Drag { key: key.clone(), value: v, last_sent: std::time::Instant::now(), pending: false });
                    app.send_quiet("setBusSend", json!({ "fromBusId": from.id, "toBusId": to.id, "gain": v }));
                }
                if (resp.drag_stopped() || resp.clicked()) && app.drag.as_ref().is_some_and(|d| d.key == key) {
                    app.drag = None;
                }
            }
            cx += cws[ti];
        }
        clip.rect_filled(Rect::from_min_size(Pos2::new(x, y + brow - 1.0), Vec2::new(tw, 1.0)), 0, c.border);
        y += brow;
    }
    f.y = tr.bottom() + 12.0;
    f.y += w::paragraph(&p, Pos2::new(f.x, f.y), f.w, "\"Windows\" channels only control Windows session volume; their sends are logical until app capture is enabled. Hover a cell for details.", 12.0, c.text_3);
}

// --- Diagnostics --------------------------------------------------------------------------------------

/// The engine's `getDiagnostics`, refreshed every second while the page is open.
fn diagnostics_data(app: &App, ctx: &egui::Context) -> Option<Value> {
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    static DATA: OnceLock<Mutex<(Option<Value>, Option<Instant>)>> = OnceLock::new();
    let cell = DATA.get_or_init(|| Mutex::new((None, None)));
    let mut g = cell.lock().unwrap();
    if g.1.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
        g.1 = Some(Instant::now());
        let ctx2 = ctx.clone();
        app.engine.send_with(
            "getDiagnostics",
            json!({}),
            true,
            Some(Box::new(move |r| {
                if let Ok(v) = r {
                    DATA.get().unwrap().lock().unwrap().0 = Some(v);
                    ctx2.request_repaint();
                }
            })),
        );
    }
    ctx.request_repaint_after(Duration::from_secs(1));
    g.0.clone()
}

/// A `.tbl`: header (11px caps) and rows of cells, columns sized to their widest content.
fn table(p: &Painter, c: &Palette, x: f32, y: f32, width: f32, head: &[&str], rows: &[Vec<(String, Color32, f32)>], fixed_first: Option<f32>) -> f32 {
    let ncol = head.len().max(rows.first().map_or(0, |r| r.len()));
    let mut cw = vec![0.0f32; ncol];
    for (i, h) in head.iter().enumerate() {
        cw[i] = cw[i].max(w::caps_width(p, h, 11.0, 0.05) + 16.0);
    }
    for r in rows {
        for (i, (t, _, size)) in r.iter().enumerate() {
            cw[i] = cw[i].max(w::width(p, t, &w::sans(*size)) + 16.0);
        }
    }
    if let Some(f0) = fixed_first {
        cw[0] = f0;
    }
    // spread leftover width like an auto table layout
    let total: f32 = cw.iter().sum();
    if total < width {
        let extra = (width - total) / ncol as f32;
        for v in &mut cw {
            *v += extra;
        }
    }
    let mut yy = y;
    if !head.is_empty() {
        let mut xx = x;
        for (i, h) in head.iter().enumerate() {
            w::caps(p, Pos2::new(xx + 8.0, yy + 6.0), 15.4, h, 11.0, 0.05, c.text_3);
            xx += cw[i];
        }
        yy += 6.0 + 15.4 + 6.0;
        p.rect_filled(Rect::from_min_size(Pos2::new(x, yy), Vec2::new(width, 1.0)), 0, c.border);
        yy += 1.0;
    }
    for r in rows {
        let mut xx = x;
        for (i, (t, col, size)) in r.iter().enumerate() {
            let lh = size * LH;
            let tt = w::ellipsize(p, t, &w::sans(*size), cw[i] - 16.0);
            w::line(p, Pos2::new(xx + 8.0, yy + 7.0 + (18.2 - lh) / 2.0), lh, &tt, w::sans(*size), *col);
            xx += cw[i];
        }
        yy += 7.0 + 18.2 + 7.0;
        p.rect_filled(Rect::from_min_size(Pos2::new(x, yy), Vec2::new(width, 1.0)), 0, c.border);
        yy += 1.0;
    }
    yy
}

fn diagnostics(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, f: &mut Flow) {
    let p = ui.painter().clone();
    let Some(d) = diagnostics_data(app, ui.ctx()) else {
        w::line(&p, Pos2::new(f.x, f.y), 24.0, "Diagnostics", semibold(20.0), c.text);
        w::line(&p, Pos2::new(f.x, f.y + 28.0 + 13.0), 18.2, "Loading…", w::sans(13.0), c.text_2);
        f.y += 60.0;
        return;
    };
    let num = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let st = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    page_head(&p, c, f, "Diagnostics", Some(&sub_runs(&format!("Live figures reported by the engine. {}", st(&d, "latencyNote")), c)));
    let cols = if f.w >= 692.0 { 2 } else { 1 };
    let col_w = (f.w - 12.0 * (cols - 1) as f32) / cols as f32;
    let top = f.y;
    let sr = num(&d, "sampleRate").max(1.0);
    let mixer = d.get("mixer").cloned().unwrap_or(json!({}));
    let rows: Vec<Vec<(String, Color32, f32)>> = vec![
        ("Version", st(&d, "engineVersion")),
        ("Process", format!("PID {}, up {} s", s.engine.pid, num(&d, "uptimeSec").round())),
        ("Mixer clock", if st(&d, "clock") == "main-output" { "Main output device".into() } else { "Internal timer (Main not playing)".into() }),
        ("Format", format!("{} Hz float32 stereo · buffering “{}”", sr, st(&d, "bufferMode"))),
        ("Blocks processed", format!("{} ({:.0} s of audio)", num(&mixer, "blocks") as u64, num(&mixer, "frames") / sr)),
        ("Mix time per block", format!("{:.1} µs (max {:.0} µs)", num(&mixer, "lastBlockUs"), num(&mixer, "maxBlockUs"))),
        ("UI connections", format!("{}", num(&d, "ipcClients"))),
        ("Settings folder", st(&d, "configDir")),
    ]
    .into_iter()
    .map(|(k, v)| vec![(k.to_string(), c.text_2, 13.0), (v, c.text, 13.0)])
    .collect();
    let ix = f.x + 17.0;
    let iw = col_w - 34.0;
    let slots = [p.add(Shape::Noop), p.add(Shape::Noop)];
    let y = h3(&p, c, ix, top + 15.0, "Engine");
    let b1 = table(&p, c, ix, y, iw, &[], &rows, None) + 14.0 + 1.0;
    let x2 = if cols == 2 { f.x + col_w + 12.0 } else { f.x };
    let top2 = if cols == 2 { top + 12.0 } else { b1 + 12.0 };
    let y = h3(&p, c, x2 + 17.0, top2 + 15.0, "Latency estimate");
    let outputs: Vec<Value> = d.get("outputs").and_then(Value::as_array).cloned().unwrap_or_default();
    let inputs: Vec<Value> = d.get("inputs").and_then(Value::as_array).cloned().unwrap_or_default();
    let main_out = outputs.iter().find(|o| o.get("master").and_then(Value::as_bool) == Some(true));
    let b2 = if let Some(mo) = main_out {
        let lat = num(mo, "latencyMs");
        let mut rows = vec![vec![("Main output buffer".to_string(), c.text_2, 13.0), (format!("{lat:.1} ms ({} frames, period {})", num(mo, "bufferFrames"), num(mo, "periodFrames")), c.text, 13.0)]];
        for i in &inputs {
            let (cap, ring) = (num(i, "deviceBufferMs"), num(i, "ringTargetMs"));
            rows.push(vec![(format!("{} → Main", st(i, "channelName")), c.text_2, 13.0), (format!("≈ {:.1} ms (capture {cap:.1} + ring {ring:.1} + output)", cap + ring + lat), c.text, 13.0)]);
        }
        table(&p, c, x2 + 17.0, y, iw, &[], &rows, None)
    } else {
        y + w::paragraph(&p, Pos2::new(x2 + 17.0, y + 13.0), iw, "Main is not playing on a device, so no output latency applies.", 13.0, c.text_2) + 26.0
    } + 14.0
        + 1.0;
    let bottom = if cols == 2 { b1.max(b2) } else { b2 };
    p.set(slots[0], card_shape(c, Rect::from_min_max(Pos2::new(f.x, top), Pos2::new(f.x + col_w, if cols == 2 { bottom } else { b1 }))));
    p.set(slots[1], card_shape(c, Rect::from_min_max(Pos2::new(x2, top2), Pos2::new(x2 + col_w, bottom))));
    f.y = bottom;

    let fx = f.x + 17.0;
    let fw = f.w - 34.0;
    // outputs
    let card = card_begin(&p, f, false);
    let y = h3(&p, c, fx, card.top + 15.0, "Outputs");
    let mut rows: Vec<Vec<(String, Color32, f32)>> = outputs
        .iter()
        .map(|o| {
            let ring = o.get("ring").map(|r| format!("fill {}/{}, ratio {:.5}, underruns {}", num(r, "fillFrames"), num(r, "targetFrames"), num(r, "ratio"), num(r, "underruns"))).unwrap_or("—".into());
            let status = if st(o, "error").is_empty() { st(o, "status") } else { format!("{} ({})", st(o, "status"), st(o, "error")) };
            vec![
                (st(o, "deviceName"), c.text, 13.0),
                (if o.get("master").and_then(Value::as_bool) == Some(true) { "Clock (Main)".into() } else { "Follower".into() }, c.text, 13.0),
                (status, c.text, 13.0),
                (st(o, "format"), c.text, 12.0),
                (if num(o, "latencyMs") > 0.0 { format!("{:.1} ms", num(o, "latencyMs")) } else { "—".into() }, c.text, 13.0),
                (ring, c.text, 12.0),
                (format!("{}", num(o, "glitches")), c.text, 13.0),
            ]
        })
        .collect();
    if rows.is_empty() {
        rows.push(vec![("No output devices are open.".into(), c.text_3, 13.0)]);
    }
    let y = table(&p, c, fx, y, fw, &["Device", "Role", "Status", "Format", "Buffer", "Drift ring", "Stalls"], &rows, None);
    card_end(&p, c, f, card, y);
    // inputs
    let card = card_begin(&p, f, false);
    let y = h3(&p, c, fx, card.top + 15.0, "Inputs");
    let mut rows: Vec<Vec<(String, Color32, f32)>> = inputs
        .iter()
        .map(|i| {
            let stream = i.get("stream").cloned().unwrap_or(json!({}));
            let pid = num(i, "pid");
            vec![
                (if pid > 0.0 { format!("{} (pid {pid})", st(i, "channelName")) } else { st(i, "channelName") }, c.text, 13.0),
                (st(i, "kind"), c.text, 13.0),
                (st(i, "format"), c.text, 12.0),
                (format!("{:.1} ms", num(i, "deviceBufferMs")), c.text, 13.0),
                (if stream.get("starving").and_then(Value::as_bool) == Some(true) { "waiting for audio".into() } else { format!("{}/{}", num(&stream, "fillFrames"), num(&stream, "targetFrames")) }, c.text, 12.0),
                (format!("{}", num(&stream, "underruns")), c.text, 13.0),
                (format!("{}", num(&stream, "overruns")), c.text, 13.0),
                (format!("{:.5}", num(&stream, "ratio")), c.text, 12.0),
            ]
        })
        .collect();
    if rows.is_empty() {
        rows.push(vec![("No inputs are being captured.".into(), c.text_3, 13.0)]);
    }
    let y = table(&p, c, fx, y, fw, &["Channel", "Kind", "Format", "Capture buffer", "Ring", "Underruns", "Overruns", "Ratio"], &rows, None);
    card_end(&p, c, f, card, y);
    // audio graph
    let card = card_begin(&p, f, false);
    let mut y = h3(&p, c, fx, card.top + 15.0, "Audio graph");
    w::line(&p, Pos2::new(fx, y), 16.8, "Bus processing order (senders before receivers):", w::sans(12.0), c.text_2);
    y += 16.8 + 12.0;
    let mut x = fx;
    for (i, b) in d.get("busOrder").and_then(Value::as_array).cloned().unwrap_or_default().iter().enumerate() {
        let label = format!("{}{}", st(b, "name"), if st(b, "device").is_empty() { " (no device)" } else { "" });
        if i > 0 {
            x += w::line(&p, Pos2::new(x, y), 18.2, "→", w::sans(13.0), c.text_3) + 6.0;
        }
        x += w::badge(&p, c, x, y + 9.1, &label, Tone::Plain, None) + 10.0;
    }
    card_end(&p, c, f, card, y + 18.2);
    // driver
    let card = card_begin(&p, f, false);
    let y = h3(&p, c, fx, card.top + 15.0, "Virtual driver");
    let y = y + w::paragraph(&p, Pos2::new(fx, y), fw, &s.driver.message, 13.0, c.text_2);
    card_end(&p, c, f, card, y);
}

// --- Settings ------------------------------------------------------------------------------------------

fn autostart_enabled() -> Option<bool> {
    // the Tauri autostart plugin writes HKCU\...\Run\dB-Deck; this experimental build only reads it
    let out = std::process::Command::new("reg")
        .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "dB-Deck"])
        .creation_flags_no_window()
        .output()
        .ok()?;
    Some(out.status.success())
}

trait NoWindow {
    fn creation_flags_no_window(&mut self) -> &mut Self;
}
impl NoWindow for std::process::Command {
    fn creation_flags_no_window(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.creation_flags(0x0800_0000)
    }
}

fn settings(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, f: &mut Flow) {
    let p = ui.painter().clone();
    let theme = app.theme;
    page_head(&p, c, f, "Settings", None);
    f.y -= 18.0; // no subtitle: the title's 4px margin only
    let ix = f.x + 17.0;
    let iw = f.w - 34.0;
    // General
    let card = card_begin(&p, f, true);
    let mut y = h3(&p, c, ix, card.top + 15.0, "General");
    if app.autostart.is_none() {
        app.autostart = Some(autostart_enabled().unwrap_or(false));
    }
    let rh2 = ROW_PAD * 2.0 + 18.2 + 16.8;
    let cy = y + rh2 / 2.0;
    w::line(&p, Pos2::new(ix + 4.0, y + ROW_PAD), 18.2, "Start with Windows", w::sans(13.0), c.text);
    w::line(&p, Pos2::new(ix + 4.0, y + ROW_PAD + 18.2), 16.8, "Starts minimized to the tray so your routing is ready after sign-in.", w::sans(12.0), c.text_3);
    let cb = Rect::from_min_size(Pos2::new(ix + iw - 4.0 - 3.0 - 13.0, cy - 6.5), Vec2::splat(13.0));
    if checkbox(ui, c, theme, cb, Id::new("autostart"), app.autostart == Some(true), true) {
        app.toast(crate::app::ToastKind::Info, "The native window is experimental: change “Start with Windows” in the regular dB-Deck, so your startup app stays the same.");
    }
    y += rh2;
    y = row_sep(&p, c, ix, y, iw, false);
    let rh = ROW_PAD * 2.0 + 31.8;
    let cy = y + rh / 2.0;
    w::line(&p, Pos2::new(ix + 4.0, cy - 9.1), 18.2, "Appearance", w::sans(13.0), c.text);
    if let Some(i) = seg(ui, c, ix + iw - 4.0, cy, &["Dark", "Light"], if theme == Theme::Dark { 0 } else { 1 }, "theme") {
        let t = if i == 0 { Theme::Dark } else { Theme::Light };
        let ctx = ui.ctx().clone();
        app.actions.push(Box::new(move |a: &mut App| a.set_theme(&ctx, t)));
    }
    y += rh;
    y = row_sep(&p, c, ix, y, iw, false);
    let rh = ROW_PAD * 2.0 + 18.2;
    let cy = y + rh / 2.0;
    w::line(&p, Pos2::new(ix + 4.0, cy - 9.1), 18.2, "Show “System Sounds” in Available Apps", w::sans(13.0), c.text);
    let sys = s.settings.show_system_sounds;
    if checkbox(ui, c, theme, Rect::from_min_size(Pos2::new(ix + iw - 4.0 - 3.0 - 13.0, cy - 6.5), Vec2::splat(13.0)), Id::new("sys-sounds"), sys, true) {
        app.send("updateSettings", json!({ "showSystemSounds": !sys }));
    }
    y += rh;
    card_end(&p, c, f, card, y);

    // Audio engine
    let card = card_begin(&p, f, false);
    let mut y = h3(&p, c, ix, card.top + 15.0, "Audio engine");
    let help = "Lower buffering reduces latency but needs a stable system. Changing it briefly restarts audio streams.";
    let seg_w = 6.0 + ["Low", "Normal", "Safe"].iter().map(|l| 22.0 + w::width(&p, l, &w::sans(13.0))).sum::<f32>();
    let help_lines = w::wrap(&p, &[w::run(help, w::sans(12.0), c.text_3)], iw - 8.0 - seg_w - 10.0);
    let rh = ROW_PAD * 2.0 + (18.2 + help_lines.len() as f32 * 16.8).max(31.8);
    let cy = y + rh / 2.0;
    w::line(&p, Pos2::new(ix + 4.0, y + ROW_PAD), 18.2, "Buffering", w::sans(13.0), c.text);
    w::paint_lines(&p, Pos2::new(ix + 4.0, y + ROW_PAD + 18.2), 16.8, &help_lines);
    let modes = ["low", "normal", "safe"];
    let on = modes.iter().position(|m| *m == s.settings.buffer_mode).unwrap_or(1);
    if let Some(i) = seg(ui, c, ix + iw - 4.0, cy, &["Low", "Normal", "Safe"], on, "buffer") {
        app.send("updateSettings", json!({ "bufferMode": modes[i] }));
    }
    y += rh;
    y = row_sep(&p, c, ix, y, iw, false);
    let rh = ROW_PAD * 2.0 + 33.0;
    let cy = y + rh / 2.0;
    w::line(&p, Pos2::new(ix + 4.0, cy - 9.1), 18.2, "Meter refresh rate", w::sans(13.0), c.text);
    let rate = s.settings.meter_rate_hz.round() as i32;
    let sw = w::width(&p, "60 Hz", &w::sans(13.0)) + w::SELECT_EXTRA;
    let sr = Rect::from_min_size(Pos2::new(ix + iw - 4.0 - sw, cy - 16.4), Vec2::new(sw, 33.0));
    let opts = [15, 30, 60].iter().map(|r| (format!("{r} Hz"), r.to_string(), *r == rate)).collect();
    select_menu(app, ui, c, sr, "meter-rate", &format!("{rate} Hz"), opts, true, |a, v| a.send("updateSettings", json!({ "meterRateHz": v.parse::<i32>().unwrap_or(30) })));
    y += rh;
    y = row_sep(&p, c, ix, y, iw, false);
    let rh = ROW_PAD * 2.0 + 18.2;
    let cy = y + rh / 2.0;
    w::line(&p, Pos2::new(ix + 4.0, cy - 9.1), 18.2, "Internal format", w::sans(13.0), c.text);
    w::line_right(&p, ix + iw - 4.0, cy - 9.1, 18.2, &format!("{} kHz · 32-bit float · stereo", s.engine.sample_rate / 1000.0), w::sans(13.0), c.text_2);
    y += rh;
    card_end(&p, c, f, card, y);

    // Global hotkeys
    let card = card_begin(&p, f, false);
    let mut y = h3(&p, c, ix, card.top + 15.0, "Global hotkeys");
    y += w::paragraph(&p, Pos2::new(ix, y), iw, "These work anywhere, even in a game or with dB-Deck in the tray. Use at least one modifier (Ctrl, Alt, Shift, Win), or an F-key.", 12.0, c.text_3) + 12.0;
    y = crate::hotkeys::editor(app, ui, c, s, ix, y, iw);
    card_end(&p, c, f, card, y);

    // Keyboard shortcuts
    let card = card_begin(&p, f, false);
    let mut y = h3(&p, c, ix, card.top + 15.0, "Keyboard shortcuts");
    let rows = [
        ("Ctrl+1 / 2 / 3", "Simple / Mixer / Advanced view"),
        ("Ctrl+M", "Mute all managed audio"),
        ("Ctrl+Z", "Undo last mixer change"),
        ("Ctrl+Y or Ctrl+Shift+Z", "Redo"),
        ("Ctrl+F", "Search Available Apps"),
        ("Ctrl+Shift+C", "Clear clip lights"),
        ("Wheel or arrow keys on a fader", "1 dB steps (Ctrl 0.1 dB, Shift 3 dB); Home = unity"),
        ("Double-click a fader", "Reset to unity"),
        ("Click the level under a fader", "Type an exact level (e.g. -6, +3.5, -inf)"),
        ("Right-click a strip", "Its menu"),
    ];
    for (k, v) in rows {
        let rh = 7.0 + 18.2 + 7.0;
        let cy = y + rh / 2.0;
        kbd(&p, c, ix + 8.0, cy, k);
        w::line(&p, Pos2::new(ix + 220.0 + 8.0, cy - 9.1), 18.2, v, w::sans(13.0), c.text_2);
        y += rh;
        p.rect_filled(Rect::from_min_size(Pos2::new(ix, y), Vec2::new(iw, 1.0)), 0, c.border);
        y += 1.0;
    }
    card_end(&p, c, f, card, y);

    // About
    let card = card_begin(&p, f, false);
    let y = h3(&p, c, ix, card.top + 15.0, "About");
    let text = format!("dB-Deck {} · protocol v{} · free and open source (MIT). No account, no telemetry.", s.engine.version, s.engine.protocol);
    let y = y + w::paragraph(&p, Pos2::new(ix, y), iw, &text, 13.0, c.text_2);
    card_end(&p, c, f, card, y);
}

/// `kbd`: 11px mono, padding 1px 6px, 4px corners, surface-4 with a border-strong outline.
pub fn kbd(p: &Painter, c: &Palette, x: f32, cy: f32, text: &str) -> f32 {
    let tw = w::width(p, text, &w::mono(11.0));
    let r = Rect::from_min_size(Pos2::new(x, cy - 9.0), Vec2::new(tw + 14.0, 18.0));
    p.rect(r, 4, c.surface_4, Stroke::new(1.0_f32, c.border_strong), StrokeKind::Inside);
    w::line(p, Pos2::new(x + 7.0, r.top()), r.height(), text, w::mono(11.0), c.text);
    r.width()
}
