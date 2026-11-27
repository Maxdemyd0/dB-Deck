//! The window around the pages (`App.tsx`): the 56px toolbar, the sidebar (208px, 60 collapsed),
//! the banners, the toasts, and the Close and Exit dialogs.

use crate::app::{App, Modal, Page, ToastKind, View};
use crate::format::{fader_label, FADER_MAX};
use crate::icons;
use crate::model::{EndpointVolume, EngineState};
use crate::theme::{palette, rgba, semibold, Palette};
use crate::widgets::{self as w, Btn, Item, Kind, Tone, LH};
use eframe::egui::{self, Color32, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use serde_json::json;

pub const TOOLBAR_H: f32 = 56.0;

pub fn draw(app: &mut App, ctx: &egui::Context) {
    let c = palette(app.theme);
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(c.bg)).show(ctx, |ui| {
        let full = ui.max_rect();
        let bar = Rect::from_min_size(full.min, Vec2::new(full.width(), TOOLBAR_H));
        let side_w = if app.collapsed { 60.0 } else { 208.0 };
        let side = Rect::from_min_max(Pos2::new(full.left(), bar.bottom()), Pos2::new(full.left() + side_w, full.bottom()));
        let main = Rect::from_min_max(Pos2::new(side.right(), bar.bottom()), full.max);
        toolbar(app, ui, &c, bar);
        sidebar(app, ui, &c, side);
        main_area(app, ui, &c, main);
    });
    toasts(app, ctx, &c);
    modals(app, ctx, &c);
}

// --- toolbar -----------------------------------------------------------------------------

fn seg(app: &mut App, ui: &Ui, c: &Palette, x: f32, cy: f32) -> f32 {
    let p = ui.painter().clone();
    let views = [(View::Simple, "Simple"), (View::Mixer, "Mixer"), (View::Advanced, "Advanced")];
    let bw: Vec<f32> = views.iter().map(|(_, l)| 22.0 + w::width(&p, l, &w::sans(13.0))).collect();
    let total = 2.0 + 4.0 + bw.iter().sum::<f32>();
    let h = 31.8;
    let r = Rect::from_min_size(Pos2::new(x, cy - h / 2.0), Vec2::new(total, h));
    p.rect(r, 6, c.surface_2, Stroke::new(1.0_f32, c.border), StrokeKind::Inside);
    let mut bx = r.left() + 3.0;
    for (i, (v, label)) in views.iter().enumerate() {
        let br = Rect::from_min_size(Pos2::new(bx, r.top() + 2.8), Vec2::new(bw[i], 26.2));
        let resp = ui.interact(br, Id::new(("view", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = app.view == *v;
        if on {
            w::shadow(&p, br, 4, 1, 2, c.shadow_1);
            p.rect_filled(br, 4, c.surface_4);
        }
        w::line_centered(&p, br.center().x, br.top(), br.height(), label, w::sans(13.0), if on { c.text } else { c.text_2 });
        if resp.clicked() {
            app.set_view(*v);
        }
        bx += bw[i];
    }
    total
}

/// A flex item of the toolbar: its natural width, how small it may get (`min-width: auto` is
/// the content for buttons and text, 0 for the `.tb-group`s), and whether it shrinks or grows.
struct Flex {
    basis: f32,
    min: f32,
    shrink: bool,
    grow: bool,
}

/// CSS flexbox along one line: when the items overflow, shrinkable ones give up space in
/// proportion to their basis (never below their minimum); spare space goes to the growers.
fn flex_layout(items: &[Flex], start: f32, avail: f32, gap: f32) -> Vec<(f32, f32)> {
    let gaps = gap * (items.len().saturating_sub(1)) as f32;
    let mut sizes: Vec<f32> = items.iter().map(|i| i.basis).collect();
    let free = avail - gaps - sizes.iter().sum::<f32>();
    if free > 0.0 {
        let growers = items.iter().filter(|i| i.grow).count().max(1);
        for (i, it) in items.iter().enumerate() {
            if it.grow {
                sizes[i] += free / growers as f32;
            }
        }
    } else if free < 0.0 {
        let mut frozen: Vec<bool> = items.iter().map(|i| !i.shrink || i.basis <= i.min).collect();
        loop {
            let over = sizes.iter().sum::<f32>() + gaps - avail;
            let weight: f32 = items.iter().zip(&frozen).filter(|(_, f)| !**f).map(|(i, _)| i.basis).sum();
            if over <= 0.01 || weight <= 0.0 {
                break;
            }
            let mut clamped = false;
            for (i, it) in items.iter().enumerate() {
                if !frozen[i] && sizes[i] - over * it.basis / weight < it.min {
                    sizes[i] = it.min;
                    frozen[i] = true;
                    clamped = true;
                }
            }
            if !clamped {
                for (i, it) in items.iter().enumerate() {
                    if !frozen[i] {
                        sizes[i] -= over * it.basis / weight;
                    }
                }
                break;
            }
        }
    }
    let mut x = start;
    sizes
        .into_iter()
        .map(|w| {
            let r = (x, w);
            x += w + gap;
            r
        })
        .collect()
}

fn toolbar(app: &mut App, ui: &mut Ui, c: &Palette, bar: Rect) {
    let p = ui.painter().clone();
    p.rect_filled(bar, 0, c.surface_1);
    p.rect_filled(Rect::from_min_max(Pos2::new(bar.left(), bar.bottom() - 1.0), bar.max), 0, c.border);
    let cy = bar.top() + (TOOLBAR_H - 1.0) / 2.0;
    // `@media (max-width: 1250px)`: no labels or device names, 80px sliders
    let narrow = bar.width() <= 1250.0;
    let state = app.state.clone();
    let compact = app.view == View::Simple;

    // measure every item (natural widths), then lay them out like the CSS flex row
    let brand_w = 26.0 + 9.0 + w::width(&p, "dB-Deck", &semibold(15.0));
    let seg_w = seg_width(&p);
    let mut items = vec![Flex { basis: brand_w, min: brand_w, shrink: true, grow: false }, Flex { basis: seg_w, min: seg_w, shrink: true, grow: false }];
    let main = state.as_ref().and_then(|s| s.profile.main_bus().cloned());
    let renders: Vec<_> = state.as_ref().map(|s| s.devices.iter().filter(|d| d.active_render()).cloned().collect()).unwrap_or_default();
    let mut profile_w = 0.0;
    let mut main_sel_w = 0.0;
    let mut current = String::new();
    let main_vol_label = if narrow { 0.0 } else { w::caps_width(&p, "Main", 11.0, 0.06) + 8.0 };
    let slider_w = if narrow { 80.0 } else { 110.0 };
    let main_vol_w = 2.0 + 20.0 + main_vol_label + 2.0 + slider_w + 2.0 + 8.0 + 54.0;
    let mut solo_label = String::new();
    let mut mute_label = "";
    let mut winvol_w = 0.0;
    if let Some(s) = &state {
        let longest = s.profiles.iter().map(|pr| w::width(&p, &pr.name, &w::sans(13.0))).fold(0.0, f32::max);
        profile_w = (longest + w::SELECT_EXTRA).clamp(110.0, 170.0);
        current = match &main {
            Some(m) if !m.device_id.is_empty() => {
                if renders.iter().any(|d| d.id == m.device_id) {
                    m.device_name.clone()
                } else {
                    format!("{} (disconnected)", m.device_name)
                }
            }
            _ => "Main: no output".into(),
        };
        let longest = renders.iter().map(|d| w::width(&p, &d.name, &w::sans(13.0))).fold(w::width(&p, &current, &w::sans(13.0)), f32::max);
        main_sel_w = (longest + w::SELECT_EXTRA).clamp(110.0, 210.0);
        items.push(Flex { basis: 1.0, min: 1.0, shrink: false, grow: false });
        items.push(Flex { basis: profile_w, min: 0.0, shrink: true, grow: false });
        items.push(Flex { basis: 16.0 + main_sel_w, min: 0.0, shrink: true, grow: false });
        if main.is_some() {
            items.push(Flex { basis: main_vol_w, min: main_vol_w, shrink: false, grow: false });
        }
    }
    items.push(Flex { basis: 0.0, min: 0.0, shrink: true, grow: true }); // .spacer
    if let Some(s) = &state {
        if !s.engine.solo.is_empty() {
            solo_label = format!("Solo ({}) ✕", s.engine.solo.len());
            let sw = Btn::new(&solo_label).kind(Kind::SoloOn).small().width(&p);
            items.push(Flex { basis: sw, min: sw, shrink: true, grow: false });
        }
        winvol_w = windows_volume_width(&p, &s.windows_volume.default, compact || narrow, slider_w);
        items.push(Flex { basis: winvol_w, min: winvol_w, shrink: false, grow: false });
        mute_label = if s.engine.master_mute { "Muted" } else { "Mute all" };
        let mw = Btn::new(mute_label).small().icon("mute", 14.0).width(&p);
        items.push(Flex { basis: mw, min: mw, shrink: true, grow: false });
        // `.btn.icon.small` is 24px but may shrink to its content: the 16px icon and borders
        items.push(Flex { basis: 24.0, min: 17.6, shrink: true, grow: false });
        items.push(Flex { basis: 24.0, min: 17.6, shrink: true, grow: false });
    }
    let (health, tone) = if !app.connected {
        ("Offline", Tone::Danger)
    } else if state.as_ref().is_some_and(|s| s.engine.healthy) {
        ("Engine OK", Tone::Ok)
    } else {
        ("Check outputs", Tone::Warn)
    };
    let health_w = 8.0 + 7.0 + w::width(&p, health, &w::sans(12.0));
    items.push(Flex { basis: health_w, min: health_w, shrink: true, grow: false });
    let pos = flex_layout(&items, bar.left() + 14.0, bar.width() - 28.0, 12.0);
    let mut it = pos.into_iter();

    // .brand: 26px logo, 9px gap, 650 15px
    let (bx, _) = it.next().unwrap();
    icons::logo(&p, Pos2::new(bx, cy - 13.0), 26.0);
    w::line(&p, Pos2::new(bx + 35.0, cy - 10.0), 20.0, "dB-Deck", semibold(15.0), c.text);
    let (sx, _) = it.next().unwrap();
    seg(app, ui, c, sx, cy);

    if let Some(s) = &state {
        let (sepx, _) = it.next().unwrap();
        p.rect_filled(Rect::from_min_size(Pos2::new(sepx, cy - 13.0), Vec2::new(1.0, 26.0)), 0, c.border);
        // the selects keep their width when their group shrinks (`flex-shrink: 0`), so at narrow
        // widths they run under the next item, exactly as in the WebView2 build
        let (gx, _) = it.next().unwrap();
        let active = s.profiles.iter().find(|pr| pr.id == s.active_profile_id).map(|pr| pr.name.clone()).unwrap_or_default();
        let sr = Rect::from_min_size(Pos2::new(gx, cy - 16.4), Vec2::new(profile_w, 32.8));
        if w::select(ui, c, sr, Id::new("profile-select"), &active, true).on_hover_text("Active profile").clicked() {
            let items = s
                .profiles
                .iter()
                .map(|pr| {
                    let id = pr.id.clone();
                    Item::button(&pr.name, move |a: &mut App| a.send("loadProfile", json!({ "id": id }))).checked(pr.id == s.active_profile_id)
                })
                .collect();
            app.menu = Some(w::Menu { pos: Pos2::new(sr.left(), sr.bottom() + 2.0), min_width: profile_w, items, opened_frame: app.frame });
        }
        // main output: dot + select (max 210)
        let (mx, _) = it.next().unwrap();
        let rt = main.as_ref().and_then(|m| s.runtime.buses.get(&m.id));
        let (st, tone) = bus_status(rt);
        w::dot(&p, c, Pos2::new(mx + 4.0, cy), tone, 8.0);
        let mr = Rect::from_min_size(Pos2::new(mx + 16.0, cy - 16.4), Vec2::new(main_sel_w, 32.8));
        if w::select(ui, c, mr, Id::new("main-select"), &current, true).on_hover_text(format!("Main output — {st}")).clicked() {
            let cur = main.as_ref().map(|m| m.device_id.clone()).unwrap_or_default();
            let mut items = vec![Item::button("Main: no output", |a: &mut App| a.send("setMainOutput", json!({ "deviceId": "" }))).checked(cur.is_empty())];
            for d in &renders {
                let id = d.id.clone();
                items.push(Item::button(&d.name, move |a: &mut App| a.send("setMainOutput", json!({ "deviceId": id }))).checked(cur == d.id));
            }
            app.menu = Some(w::Menu { pos: Pos2::new(mr.left(), mr.bottom() + 2.0), min_width: main_sel_w, items, opened_frame: app.frame });
        }
        // .vol-widget for the Main bus level: padding 4 10, 25px high
        if let Some(m) = &main {
            let (vx, ww) = it.next().unwrap();
            let r = Rect::from_min_size(Pos2::new(vx, cy - 12.5), Vec2::new(ww, 25.0));
            p.rect(r, 10, c.surface_2, Stroke::new(1.0_f32, c.border), StrokeKind::Inside);
            let mut ix = r.left() + 11.0;
            if !narrow {
                ix += w::caps(&p, Pos2::new(ix, cy - 7.7), 15.4, "Main", 11.0, 0.06, c.text_3) + 8.0;
            }
            let key = format!("mainbus:{}", m.id);
            let shown = app.drag.as_ref().filter(|d| d.key == key).map_or(m.volume, |d| d.value);
            let sr = Rect::from_min_size(Pos2::new(ix + 2.0, cy - 8.0), Vec2::new(slider_w, 16.0));
            let (resp, v) = w::hslider(ui, c, sr, Id::new("main-level"), shown, 0.0, FADER_MAX, 0.01, true);
            if resp.double_clicked() {
                app.send("updateBus", json!({ "id": m.id, "volume": 1 }));
            } else if let Some(v) = v {
                app.drag = Some(crate::app::Drag { key: key.clone(), value: v, last_sent: std::time::Instant::now(), pending: false });
                app.send_quiet("updateBus", json!({ "id": m.id, "volume": v }));
            }
            if resp.drag_stopped() || (resp.clicked() && v.is_some()) {
                app.drag = None;
            }
            resp.on_hover_text("dB-Deck Main bus level (managed audio)");
            w::line_right(&p, sr.right() + 2.0 + 8.0 + 54.0, cy - 7.2, 14.4, &fader_label(shown, true), w::mono(12.0), c.text_2);
        }
    }
    let _spacer = it.next();
    if let Some(s) = &state {
        if !s.engine.solo.is_empty() {
            let (x, sw) = it.next().unwrap();
            let r = Rect::from_min_size(Pos2::new(x, cy - 12.0), Vec2::new(sw, 24.0));
            if Btn::new(&solo_label).kind(Kind::SoloOn).small().show(ui, c, r, Id::new("solo-chip")).on_hover_text("Channels are soloed on Main. Click to clear solo.").clicked() {
                app.send("setSolo", json!({ "clear": true }));
            }
        }
        let (x, _) = it.next().unwrap();
        windows_volume(app, ui, c, &s.windows_volume.default, x, cy, compact || narrow, slider_w, winvol_w);
        let (x, mw) = it.next().unwrap();
        let muted = s.engine.master_mute;
        let r = Rect::from_min_size(Pos2::new(x, cy - 12.0), Vec2::new(mw, 24.0));
        if Btn::new(mute_label).kind(if muted { Kind::MuteOn } else { Kind::Normal }).small().icon("mute", 14.0).show(ui, c, r, Id::new("mute-all")).on_hover_text("Mute all managed audio (Ctrl+M)").clicked() {
            app.send("setMasterMute", json!({ "mute": !muted }));
        }
        let (x, uw) = it.next().unwrap();
        let undo = Btn::new("").kind(Kind::Ghost).small().icon("undo", 16.0).disabled(s.engine.undo_depth == 0.0);
        if undo.show(ui, c, Rect::from_min_size(Pos2::new(x, cy - 12.0), Vec2::new(uw, 24.0)), Id::new("undo")).on_hover_text("Undo (Ctrl+Z)").clicked() {
            app.send("undo", json!({}));
        }
        let (x, rw) = it.next().unwrap();
        let redo = Btn::new("").kind(Kind::Ghost).small().icon("undo", 16.0).mirrored().disabled(s.engine.redo_depth == 0.0);
        if redo.show(ui, c, Rect::from_min_size(Pos2::new(x, cy - 12.0), Vec2::new(rw, 24.0)), Id::new("redo")).on_hover_text("Redo (Ctrl+Y)").clicked() {
            app.send("redo", json!({}));
        }
    }
    let (hx, _) = it.next().unwrap();
    w::dot(&p, c, Pos2::new(hx + 4.0, cy), tone, 8.0);
    w::line(&p, Pos2::new(hx + 15.0, cy - 8.4), 16.8, health, w::sans(12.0), c.text_2);
}

fn seg_width(p: &egui::Painter) -> f32 {
    2.0 + 4.0 + ["Simple", "Mixer", "Advanced"].iter().map(|l| 22.0 + w::width(p, l, &w::sans(13.0))).sum::<f32>()
}

fn windows_volume_width(p: &egui::Painter, ep: &EndpointVolume, compact: bool, slider_w: f32) -> f32 {
    if !ep.bound || !ep.available {
        let text = if ep.bound { "No software volume" } else { "No device" };
        return 2.0 + 20.0 + 14.0 + 8.0 + w::width(p, text, &w::sans(12.0));
    }
    let name_w = if compact { 0.0 } else { 8.0 + w::width(p, &ep.device_name, &w::sans(11.5)).min(170.0) };
    2.0 + 20.0 + 24.0 + 8.0 + 2.0 + slider_w + 2.0 + 8.0 + 36.0 + name_w
}

/// `WindowsVolume`: the Windows endpoint volume (Quick Settings, volume keys), drawn right-aligned
/// ending at `right`. Returns its width.
/// The Windows volume widget for `target` ("default" or "main") with its left edge at `left`.
pub fn volume_widget(app: &mut App, ui: &Ui, c: &Palette, ep: &EndpointVolume, target: &str, left: f32, cy: f32, compact: bool) {
    let p = ui.painter().clone();
    let ww = windows_volume_width(&p, ep, compact, 110.0);
    windows_volume_for(app, ui, c, ep, target, left, cy, compact, 110.0, ww);
}

fn windows_volume(app: &mut App, ui: &Ui, c: &Palette, ep: &EndpointVolume, left: f32, cy: f32, compact: bool, slider_w: f32, ww: f32) {
    windows_volume_for(app, ui, c, ep, "default", left, cy, compact, slider_w, ww);
}

#[allow(clippy::too_many_arguments)]
fn windows_volume_for(app: &mut App, ui: &Ui, c: &Palette, ep: &EndpointVolume, target: &str, left: f32, cy: f32, compact: bool, slider_w: f32, ww: f32) {
    let right = left + ww;
    let p = ui.painter().clone();
    // a brief accent border when the change came from outside dB-Deck
    let now = std::time::Instant::now();
    match app.winvol_flash {
        Some((count, _)) if count == ep.change_count => {}
        _ => {
            let external = app.winvol_flash.is_some() && ep.last_change_source == "external";
            app.winvol_flash = Some((ep.change_count, if external { now + std::time::Duration::from_millis(500) } else { now }));
        }
    }
    let flash = app.winvol_flash.is_some_and(|(_, until)| until > now);
    if flash {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    }
    if !ep.bound || !ep.available {
        let text = if ep.bound { "No software volume" } else { "No device" };
        let r = Rect::from_min_size(Pos2::new(right - ww, cy - 12.5), Vec2::new(ww, 25.0));
        p.rect(r, 10, c.surface_2, Stroke::new(1.0_f32, c.border), StrokeKind::Inside);
        icons::paint(&p, Pos2::new(r.left() + 11.0 + 7.0, cy), 14.0, "windows", c.text);
        w::line(&p, Pos2::new(r.left() + 11.0 + 22.0, cy - 8.4), 16.8, text, w::sans(12.0), c.text_3);
        return;
    }
    // padding 4 10 around a 24px button: 33.6 high
    let r = Rect::from_min_size(Pos2::new(right - ww, cy - 16.8), Vec2::new(ww, 33.6));
    p.rect(r, 10, c.surface_2, Stroke::new(1.0_f32, if flash { c.accent } else { c.border }), StrokeKind::Inside);
    let mut x = r.left() + 11.0;
    let mb = Btn::new("").kind(if ep.mute { Kind::MuteOn } else { Kind::Ghost }).small().icon(if ep.mute { "mute" } else { "windows" }, 14.0);
    if mb.show(ui, c, Rect::from_min_size(Pos2::new(x, cy - 12.0), Vec2::splat(24.0)), Id::new(("winvol-mute", target, left as i32))).clicked() {
        app.send("setWindowsVolume", json!({ "target": target, "mute": !ep.mute }));
    }
    x += 24.0 + 8.0 + 2.0;
    let shown = app.winvol_drag.as_ref().filter(|(t, _)| t == target).map_or(ep.volume, |(_, v)| *v);
    let sr = Rect::from_min_size(Pos2::new(x, cy - 8.0), Vec2::new(slider_w, 16.0));
    let (resp, v) = w::hslider(ui, c, sr, Id::new(("winvol", target, left as i32)), shown, 0.0, 1.0, 0.01, true);
    if let Some(v) = v {
        app.winvol_drag = Some((target.to_string(), v));
        app.send_quiet("setWindowsVolume", json!({ "target": target, "volume": v }));
    }
    if resp.drag_stopped() || resp.clicked() {
        if let Some((_, v)) = app.winvol_drag.take().filter(|(t, _)| t == target) {
            app.send("setWindowsVolume", json!({ "target": target, "volume": v }));
        }
    }
    resp.on_hover_text(format!("Windows volume — {}{}", ep.device_name, if ep.hardware_volume { " (hardware volume)" } else { "" }));
    x += slider_w + 2.0 + 8.0;
    w::line_right(&p, x + 36.0, cy - 7.2, 14.4, &format!("{}%", (shown * 100.0).round() as i32), w::mono(12.0), c.text_2);
    x += 36.0;
    if !compact {
        let n = w::ellipsize(&p, &ep.device_name, &w::sans(11.5), 170.0);
        w::line(&p, Pos2::new(x + 8.0, cy - 8.0), 16.0, &n, w::sans(11.5), c.text_3);
    }
}

pub fn bus_status(rt: Option<&crate::model::BusRuntime>) -> (String, Tone) {
    match rt.map(|r| r.status.as_str()) {
        Some("connected") => {
            let r = rt.unwrap();
            (if r.active_device_name.is_empty() { "Connected".into() } else { r.active_device_name.clone() }, Tone::Ok)
        }
        Some("fallback") => (format!("Fallback: {}", rt.unwrap().active_device_name), Tone::Warn),
        Some("disconnected") => {
            let n = &rt.unwrap().active_device_name;
            (format!("{} disconnected", if n.is_empty() { "Output" } else { n }), Tone::Danger)
        }
        Some("error") => {
            let e = &rt.unwrap().error;
            (if e.is_empty() { "Output error".into() } else { e.clone() }, Tone::Danger)
        }
        _ => ("No output device".into(), Tone::Plain),
    }
}

// --- sidebar -------------------------------------------------------------------------------

fn nav_item(app: &mut App, ui: &Ui, c: &Palette, r: Rect, page: Option<Page>, icon: &str, label: &str, badge: Option<usize>) -> bool {
    let p = ui.painter().clone();
    let resp = ui.interact(r, Id::new(("nav", label)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let active = page.is_some_and(|pg| pg == app.page);
    let fg = if active {
        c.accent
    } else if resp.hovered() {
        c.text
    } else {
        c.text_2
    };
    if active {
        p.rect_filled(r, 6, c.accent_soft);
    } else if resp.hovered() {
        p.rect_filled(r, 6, c.surface_3);
    }
    icons::paint(&p, Pos2::new(r.left() + 10.0 + 8.0, r.center().y), 16.0, icon, fg);
    if !app.collapsed {
        w::line(&p, Pos2::new(r.left() + 10.0 + 16.0 + 10.0, r.top()), r.height(), label, w::sans(13.0), fg);
        if let Some(n) = badge {
            let t = n.to_string();
            let bw = w::badge_width(&p, &t, false);
            w::badge(&p, c, r.right() - 10.0 - bw, r.center().y, &t, Tone::Plain, None);
        }
    }
    if !app.collapsed {
        resp.clicked()
    } else {
        resp.on_hover_text(label).clicked()
    }
}

fn sidebar(app: &mut App, ui: &mut Ui, c: &Palette, side: Rect) {
    let p = ui.painter().clone();
    p.rect_filled(side, 0, c.surface_1);
    p.rect_filled(Rect::from_min_max(Pos2::new(side.right() - 1.0, side.top()), side.max), 0, c.border);
    let item_h = 16.0 + 13.0 * LH;
    let inner_w = side.width() - 1.0 - 16.0;
    let mut y = side.top() + 10.0;
    let mut nav = vec![
        (Page::Mixer, "Mixer", "mixer"),
        (Page::Inputs, "Inputs", "input"),
        (Page::Outputs, "Outputs", "output"),
        (Page::Virtual, "Virtual Devices", "virtual"),
        (Page::Profiles, "Profiles", "profiles"),
    ];
    if app.view == View::Advanced {
        nav.push((Page::Routing, "Routing", "link"));
        nav.push((Page::Diagnostics, "Diagnostics", "diag"));
    }
    let apps = app.state.as_ref().map_or(0, |s| s.available_apps.len());
    for (page, label, icon) in nav {
        let r = Rect::from_min_size(Pos2::new(side.left() + 8.0, y), Vec2::new(inner_w, item_h));
        let badge = if page == Page::Mixer && apps > 0 { Some(apps) } else { None };
        if nav_item(app, ui, c, r, Some(page), icon, label, badge) {
            app.page = page;
        }
        y += item_h + 2.0;
    }
    // .sidebar-foot: pinned to the bottom
    let foot = side.bottom() - 10.0 - item_h * 2.0;
    let collapsed = app.collapsed;
    let fit = |label: &str| if collapsed { inner_w } else { (10.0 + 16.0 + 10.0 + w::width(&p, label, &w::sans(13.0)) + 10.0).min(inner_w) };
    let r = Rect::from_min_size(Pos2::new(side.left() + 8.0, foot.max(y + 8.0)), Vec2::new(fit("Settings"), item_h));
    if nav_item(app, ui, c, r, Some(Page::Settings), "settings", "Settings", None) {
        app.page = Page::Settings;
    }
    let r2 = Rect::from_min_size(Pos2::new(r.left(), r.bottom()), Vec2::new(fit("Collapse"), item_h));
    let tip = if app.collapsed { "Expand sidebar" } else { "Collapse sidebar" };
    if nav_item(app, ui, c, r2, None, "sidebar", "Collapse", None) {
        app.collapsed = !app.collapsed;
    }
    let _ = tip;
}

// --- main area -------------------------------------------------------------------------------

fn banner(p: &egui::Painter, c: &Palette, r: Rect, tone: Tone, text: &str, extra: Option<&str>) {
    let (bg, border) = if tone == Tone::Warn { (c.warn_soft, rgba(251, 191, 36, 0.3)) } else { (c.danger_soft, rgba(248, 113, 113, 0.3)) };
    p.rect_filled(r, 0, bg);
    p.rect_filled(Rect::from_min_max(Pos2::new(r.left(), r.bottom() - 1.0), r.max), 0, border);
    icons::paint(p, Pos2::new(r.left() + 18.0 + 8.0, r.center().y), 16.0, "warn", c.text);
    let mut right = r.right() - 18.0;
    if let Some(e) = extra {
        let ew = w::width(p, e, &w::sans(12.0));
        w::line(p, Pos2::new(right - ew, r.top()), r.height(), e, w::sans(12.0), c.text_3);
        right -= ew + 10.0;
    }
    let t = w::ellipsize(p, text, &w::sans(13.0), right - (r.left() + 18.0 + 26.0));
    w::line(p, Pos2::new(r.left() + 18.0 + 26.0, r.top()), r.height(), &t, w::sans(13.0), c.text);
}

fn main_area(app: &mut App, ui: &mut Ui, c: &Palette, main: Rect) {
    let p = ui.painter().clone();
    let mut top = main.top();
    let bh = 8.0 + 13.0 * LH + 8.0 + 1.0;
    if !app.connected {
        let r = Rect::from_min_size(Pos2::new(main.left(), top), Vec2::new(main.width(), bh));
        let msg = if app.message.is_empty() { "Audio engine disconnected — reconnecting…".to_string() } else { app.message.clone() };
        banner(&p, c, r, Tone::Danger, &msg, app.state.as_ref().map(|_| "Showing the last known state; controls resume when the engine is back."));
        top += bh;
    }
    let state = app.state.clone();
    if let Some(s) = &state {
        if !s.engine.conflicts.devices_in_use.is_empty() {
            let r = Rect::from_min_size(Pos2::new(main.left(), top), Vec2::new(main.width(), bh + 4.0));
            in_use_banner(app, ui, c, r, s);
            top += bh + 4.0;
        }
        if !s.engine.warnings.is_empty() {
            let r = Rect::from_min_size(Pos2::new(main.left(), top), Vec2::new(main.width(), bh));
            banner(&p, c, r, Tone::Warn, &s.engine.warnings.join(" "), None);
            top += bh;
        }
    }
    let area = Rect::from_min_max(Pos2::new(main.left(), top), main.max);
    let Some(s) = state else {
        // .empty: connecting
        let cx = area.center().x;
        let y = area.top() + 30.0 + 50.0;
        let art = Rect::from_center_size(Pos2::new(cx, y + 32.0), Vec2::splat(64.0));
        p.rect_filled(art, 18, c.accent_soft);
        icons::paint(&p, art.center(), 30.0, "power", c.accent);
        w::line_centered(&p, cx, art.bottom() + 12.0, 18.0 * 1.2, "Connecting to the dB-Deck audio engine", semibold(18.0), c.text);
        w::line_centered(&p, cx, art.bottom() + 12.0 + 21.6 + 6.0 + 13.0, 18.2, &app.message, w::sans(13.0), c.text_2);
        return;
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    child.set_clip_rect(area);
    match app.page {
        Page::Mixer => crate::mixer::page(app, &mut child, c, &s, area),
        page => crate::pages::page(app, &mut child, c, &s, area, page),
    }
}

/// Another app (usually Voicemeeter) holds devices dB-Deck needs.
fn in_use_banner(app: &mut App, ui: &Ui, c: &Palette, r: Rect, s: &EngineState) {
    let p = ui.painter().clone();
    let k = &s.engine.conflicts;
    let devices = k.devices_in_use.join(", ");
    let text = if k.voicemeeter_running {
        format!("Voicemeeter is running and holding {devices}. Close it so dB-Deck can use {}.", if k.devices_in_use.len() > 1 { "them" } else { "it" })
    } else {
        format!("Another app is using {devices} exclusively. dB-Deck will connect when it's free.")
    };
    let mut rr = r;
    if k.voicemeeter_running {
        let b = Btn::new("Close Voicemeeter").small();
        let bw = b.width(&p);
        let br = Rect::from_min_size(Pos2::new(r.right() - 18.0 - bw, r.center().y - 12.0), Vec2::new(bw, 24.0));
        rr.max.x = br.left() - 10.0 + 18.0;
        banner(&p, c, rr, Tone::Warn, &text, None);
        p.rect_filled(Rect::from_min_max(Pos2::new(rr.right(), r.top()), r.max), 0, c.warn_soft);
        if b.show(ui, c, br, Id::new("close-vm")).clicked() {
            app.send("closeVoicemeeter", json!({}));
        }
    } else {
        banner(&p, c, rr, Tone::Warn, &text, None);
    }
}

// --- toasts ----------------------------------------------------------------------------------

fn toasts(app: &mut App, ctx: &egui::Context, c: &Palette) {
    if app.toasts.is_empty() {
        return;
    }
    let screen = ctx.screen_rect();
    let measure = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("toast-measure")));
    let max_w = 420.0_f32.min(screen.width() - 32.0);
    let laid: Vec<_> = app
        .toasts
        .iter()
        .map(|t| {
            let action_w = t.action.as_ref().map_or(0.0, |(l, _)| Btn::new(l).small().width(&measure) + 10.0);
            let text_max = max_w - (2.0 + 24.0 + 16.0 + 10.0 + 10.0 + 24.0) - action_w;
            let lines = w::wrap(&measure, &[w::run(&t.text, w::sans(13.0), c.text)], text_max);
            let tw = lines.iter().map(|l| w::line_width(&measure, l)).fold(0.0, f32::max).min(text_max);
            let h = 2.0 + 20.0 + (lines.len() as f32 * 13.0 * LH).max(24.0);
            (t.id, t.kind, lines, Vec2::new(tw + max_w - text_max, h), t.action.clone())
        })
        .collect();
    let total: f32 = laid.iter().map(|l| l.3.y).sum::<f32>() + 8.0 * (laid.len() - 1) as f32;
    let mut y = screen.bottom() - 16.0 - total;
    let widest = laid.iter().map(|l| l.3.x).fold(0.0, f32::max);
    let region = Rect::from_min_max(Pos2::new(screen.right() - 16.0 - widest, y), Pos2::new(screen.right() - 16.0, screen.bottom() - 16.0));
    let mut dismiss = None;
    let mut run = None;
    egui::Area::new(Id::new("toasts")).order(egui::Order::Foreground).fixed_pos(region.min).show(ctx, |ui| {
        ui.allocate_exact_size(region.size(), Sense::hover());
        let p = ui.painter().clone();
        for (id, kind, lines, size, action) in &laid {
            let r = Rect::from_min_size(Pos2::new(screen.right() - 16.0 - size.x, y), *size);
            w::shadow(&p, r, 10, 8, 28, c.shadow_2);
            let border = match kind {
                ToastKind::Error => rgba(248, 113, 113, 0.5),
                ToastKind::Warn => rgba(251, 191, 36, 0.5),
                ToastKind::Info => c.border_strong,
            };
            p.rect(r, 10, c.surface_3, Stroke::new(1.0_f32, border), StrokeKind::Inside);
            icons::paint(&p, Pos2::new(r.left() + 13.0 + 8.0, r.top() + 11.0 + 9.0), 16.0, if *kind == ToastKind::Info { "info" } else { "warn" }, c.text);
            w::paint_lines(&p, Pos2::new(r.left() + 13.0 + 26.0, r.top() + 11.0), 13.0 * LH, lines);
            let close = Rect::from_min_size(Pos2::new(r.right() - 13.0 - 24.0, r.top() + 11.0), Vec2::splat(24.0));
            if Btn::new("").kind(Kind::Ghost).small().icon("close", 14.0).show(ui, c, close, Id::new(("toast", *id))).clicked() {
                dismiss = Some(*id);
            }
            if let Some((label, cmd)) = action {
                let b = Btn::new(label).small();
                let bw = b.width(&p);
                let br = Rect::from_min_size(Pos2::new(close.left() - 10.0 - bw, r.top() + 11.0), Vec2::new(bw, 24.0));
                if b.show(ui, c, br, Id::new(("toast-action", *id))).clicked() {
                    dismiss = Some(*id);
                    run = Some(cmd.clone());
                }
            }
            y += size.y + 8.0;
        }
    });
    if let Some(id) = dismiss {
        app.toasts.retain(|t| t.id != id);
    }
    if let Some(cmd) = run {
        if let Some(name) = cmd.get("cmd").and_then(|v| v.as_str()) {
            app.send(name, cmd.get("args").cloned().unwrap_or(json!({})));
        }
    }
}

// --- dialogs -----------------------------------------------------------------------------------

/// The modal's title row (h2 17px semibold + a ghost close button); returns the y below it.
pub fn modal_head(ui: &Ui, c: &Palette, r: Rect, title: &str) -> (f32, bool) {
    let p = ui.painter();
    let top = r.top() + 18.0;
    w::line(p, Pos2::new(r.left() + 20.0, top), 24.0, title, semibold(17.0), c.text);
    let close = Rect::from_min_size(Pos2::new(r.right() - 20.0 - 24.0, top), Vec2::splat(24.0));
    let clicked = Btn::new("").kind(Kind::Ghost).small().icon("close", 16.0).show(ui, c, close, Id::new(("modal-close", title))).clicked();
    (top + 24.0 + 6.0, clicked)
}

/// `.modal-actions`: buttons right-aligned at the bottom (18px above the box's padding).
pub fn modal_actions(ui: &Ui, c: &Palette, r: Rect, buttons: &[Btn]) -> Option<usize> {
    let p = ui.painter();
    let mut x = r.right() - 20.0;
    let y = r.bottom() - 18.0 - 30.0;
    let mut clicked = None;
    for (i, b) in buttons.iter().enumerate().rev() {
        let bw = b.width(p);
        let br = Rect::from_min_size(Pos2::new(x - bw, y), Vec2::new(bw, 30.0));
        if b.show(ui, c, br, Id::new(("modal-action", i, b.text))).clicked() {
            clicked = Some(i);
        }
        x -= bw + 8.0;
    }
    clicked
}

fn modals(app: &mut App, ctx: &egui::Context, c: &Palette) {
    let Some(modal) = app.modal.take() else { return };
    w::overlay(ctx, "modal");
    let opened = ctx.data(|d| d.get_temp::<Rect>(Id::new("modal-rect")));
    let outside = match (opened, ctx.input(|i| i.pointer.press_origin().filter(|_| i.pointer.any_pressed()))) {
        (Some(r), Some(pos)) => !r.contains(pos) && app.menu.is_none(),
        _ => false,
    };
    let screen = ctx.screen_rect();
    let mut keep = true;
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape)) && app.menu.is_none();
    let mut modal = Some(modal);
    egui::Area::new(Id::new("modal")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        ui.set_min_size(screen.size());
        let m = modal.take().unwrap();
        let (k, back) = match m {
            Modal::Close => close_dialog(app, ui, c, screen),
            Modal::Exit => exit_dialog(app, ui, c, screen),
            other => crate::mixer::dialog(app, ui, c, screen, other),
        };
        keep = k;
        modal = back;
    });
    // `.overlay` mousedown on the backdrop closes, as does Escape
    if outside || esc {
        keep = false;
    }
    if keep {
        app.modal = modal;
    } else {
        app.modal = modal;
        app.close_modal();
    }
}

fn close_dialog(app: &mut App, ui: &mut Ui, c: &Palette, screen: Rect) -> (bool, Option<Modal>) {
    let p = ui.painter().clone();
    let text = "Hiding keeps your audio running in the tray. Turning off stops the audio engine, so mics, virtual cables and routed apps go silent.";
    let inner_w = 560.0_f32.min(screen.width() - 32.0) - 40.0 - 2.0;
    let th = w::paragraph_height(&p, inner_w, text, 13.0);
    let h = 2.0 + 18.0 + 30.0 + 4.0 + th + 18.0 + 30.0 + 18.0;
    let r = w::modal_frame(&p, c, screen, 560.0, h);
    let (y, x) = modal_head(ui, c, r, "Close dB-Deck?");
    w::paragraph(&p, Pos2::new(r.left() + 21.0, y + 4.0), inner_w, text, 13.0, c.text_2);
    let pick = modal_actions(ui, c, r, &[Btn::new("Hide to tray").kind(Kind::Primary), Btn::new("Turn off").kind(Kind::DangerSolid)]);
    match pick {
        Some(0) => {
            app.close_modal();
            app.hide_window();
            (false, None)
        }
        Some(1) => {
            app.exit(ui.ctx(), true);
            (false, None)
        }
        _ => (!x, Some(Modal::Close)),
    }
}

fn exit_dialog(app: &mut App, ui: &mut Ui, c: &Palette, screen: Rect) -> (bool, Option<Modal>) {
    let p = ui.painter().clone();
    let s = app.state.clone();
    let inner_w = 560.0_f32.min(screen.width() - 32.0) - 42.0;
    let mut lines: Vec<String> = Vec::new();
    if let Some(s) = &s {
        for ch in &s.profile.channels {
            if s.runtime.channels.get(&ch.id).is_some_and(|r| r.capability == "managed") {
                lines.push(format!("{} (routed through dB-Deck)", ch.name));
            }
        }
        for b in &s.profile.buses {
            if let Some(rt) = s.runtime.buses.get(&b.id).filter(|r| r.status == "connected" || r.status == "fallback") {
                lines.push(format!("{} bus → {}", b.name, rt.active_device_name));
            }
        }
    }
    let foot = "To keep audio running, close the window instead — dB-Deck stays in the system tray.";
    let notice_text_w = inner_w - 24.0 - 26.0;
    let body_h = if lines.is_empty() {
        13.0 + w::paragraph_height(&p, inner_w, "No managed audio is playing. App volume levels stay as they are in Windows.", 13.0) + 13.0
    } else {
        8.0 + 22.0
            + w::paragraph_height(&p, notice_text_w, "Exiting stops the dB-Deck audio engine. These will stop working:", 13.0)
            + 6.0
            + lines.iter().map(|l| w::paragraph_height(&p, notice_text_w - 18.0, l, 13.0)).sum::<f32>()
            + w::paragraph_height(&p, notice_text_w, "Application volume levels you set stay as they are in Windows.", 13.0)
            + 12.0
    };
    let foot_h = w::paragraph_height(&p, inner_w, foot, 12.0);
    let h = 2.0 + 18.0 + 30.0 + body_h + foot_h + 18.0 + 30.0 + 18.0;
    let r = w::modal_frame(&p, c, screen, 560.0, h);
    let (mut y, x) = modal_head(ui, c, r, "Exit dB-Deck?");
    let left = r.left() + 21.0;
    if lines.is_empty() {
        y += 13.0;
        y += w::paragraph(&p, Pos2::new(left, y), inner_w, "No managed audio is playing. App volume levels stay as they are in Windows.", 13.0, c.text_2) + 13.0;
    } else {
        y += 8.0;
        let nh = body_h - 8.0 - 12.0 - 2.0;
        let nr = Rect::from_min_size(Pos2::new(left, y), Vec2::new(inner_w, nh));
        w::notice_box(&p, c, nr, Tone::Warn);
        icons::paint(&p, Pos2::new(nr.left() + 13.0 + 8.0, nr.top() + 11.0 + 9.0), 16.0, "warn", c.text);
        let tx = nr.left() + 13.0 + 26.0;
        let mut ty = nr.top() + 11.0;
        ty += w::paragraph(&p, Pos2::new(tx, ty), notice_text_w, "Exiting stops the dB-Deck audio engine. These will stop working:", 13.0, c.text) + 6.0;
        for l in &lines {
            p.circle_filled(Pos2::new(tx + 8.0, ty + 9.5), 2.2, c.text);
            ty += w::paragraph(&p, Pos2::new(tx + 18.0, ty), notice_text_w - 18.0, l, 13.0, c.text);
        }
        w::paragraph(&p, Pos2::new(tx, ty), notice_text_w, "Application volume levels you set stay as they are in Windows.", 13.0, c.text);
        y = nr.bottom() + 12.0;
    }
    w::paragraph(&p, Pos2::new(left, y), inner_w, foot, 12.0, c.text_3);
    match modal_actions(ui, c, r, &[Btn::new("Cancel"), Btn::new("Exit and stop audio").kind(Kind::DangerSolid)]) {
        Some(0) => (false, Some(Modal::Exit)),
        Some(1) => {
            app.exit(ui.ctx(), true);
            (false, None)
        }
        _ => (!x, Some(Modal::Exit)),
    }
}

#[allow(dead_code)]
fn _unused(_: Color32) {}
