//! The Mixer page (`pages/MixerPage.tsx`, `components/ChannelStrip.tsx`, `BusStrip.tsx`,
//! `Fader.tsx`, `Meter.tsx`, `StripValue.tsx`, `pages/AvailableApps.tsx`) and its dialogs (Add
//! channel, Effects, matching rules, prompts). Strips are laid out like the CSS: a wrapping row
//! with 10px gaps where every strip in a line stretches to the tallest.

use crate::app::{App, Drag, Modal, View};
use crate::format::{self, clamp, db_to_fader, fader_label, meter_position, step_fader_db, FADER_MAX};
use crate::icons;
use crate::model::{AvailableApp, Bus, Channel, EngineState, Group};
use crate::shell::{bus_status, modal_actions, modal_head};
use crate::theme::{rgba, semibold, Palette};
use crate::widgets::{self as w, Btn, Item, Kind, Tone, LH};
use eframe::egui::{self, Color32, CursorIcon, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const STRIP_PAD: f32 = 10.0;
const HEAD_H: f32 = 30.0;
const SUB_H: f32 = 16.0;
const VALUE_H: f32 = 18.0;
const FOOT_H: f32 = 24.0;
const GAP: f32 = 8.0;
const SEND_ROW: f32 = 11.0 * LH + 4.0 + 2.0;
const KNOB_ROW: f32 = 16.8;
/// Chromium's intrinsic `input[type=range]` width: the knob rows' 1fr column is narrower, so the
/// slider overflows the strip exactly as in the WebView2 build.
const RANGE_W: f32 = 129.0;

pub const STRIP_COLORS: [(&str, u32); 8] = [
    ("Red", 0xef4444),
    ("Orange", 0xf97316),
    ("Yellow", 0xeab308),
    ("Green", 0x22c55e),
    ("Teal", 0x14b8a6),
    ("Blue", 0x3b82f6),
    ("Purple", 0xa855f7),
    ("Pink", 0xec4899),
];

pub fn parse_color(hex: &str) -> Option<Color32> {
    let h = hex.strip_prefix('#')?;
    let v = u32::from_str_radix(h, 16).ok()?;
    (h.len() == 6).then(|| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// "Color" menu items; `set` builds the command for a colour ("" = none).
fn color_items(current: &str, set: impl Fn(&str) -> (String, Value) + Clone + 'static) -> Vec<Item> {
    let mut out = vec![Item::Heading("Color".into())];
    let s = set.clone();
    out.push(Item::button("None", move |a: &mut App| {
        let (cmd, args) = s("");
        a.send(&cmd, args);
    })
    .checked(current.is_empty()));
    for (name, v) in STRIP_COLORS {
        let hex = format!("#{v:06x}");
        let s = set.clone();
        let h2 = hex.clone();
        out.push(
            Item::button(name, move |a: &mut App| {
                let (cmd, args) = s(&h2);
                a.send(&cmd, args);
            })
            .swatch(parse_color(&hex).unwrap())
            .checked(current == hex),
        );
    }
    out
}

fn strip_width(view: View) -> f32 {
    if view == View::Simple {
        112.0
    } else {
        132.0
    }
}

fn body_h(view: View) -> f32 {
    if view == View::Simple {
        190.0
    } else {
        210.0
    }
}

fn status_info(c: &Channel, rt: Option<&crate::model::ChannelRuntime>) -> (String, Tone) {
    let s = rt.map(|r| r.status.as_str()).unwrap_or("offline");
    if c.kind == "app" {
        return match s {
            "active" => ("Playing".into(), Tone::Ok),
            "idle" => ("Idle".into(), Tone::Plain),
            _ => ("Not running".into(), Tone::Warn),
        };
    }
    match s {
        "connected" => ("Connected".into(), Tone::Ok),
        "generated" => ("Generated tone".into(), Tone::Ok),
        "disconnected" => ("Disconnected".into(), Tone::Danger),
        "error" => ("Error".into(), Tone::Danger),
        other => (other.to_string(), Tone::Plain),
    }
}

fn managed(s: &EngineState, id: &str) -> bool {
    s.runtime.channels.get(id).is_some_and(|r| r.capability == "managed")
}

fn sends_h(s: &EngineState, ch: &Channel, detailed: bool) -> f32 {
    let n = s.profile.buses.len();
    if n == 0 {
        return 1.0 + 7.0;
    }
    let mut h = 1.0 + 7.0 + n as f32 * SEND_ROW + (n - 1) as f32 * 3.0;
    if detailed {
        for b in &s.profile.buses {
            if ch.sends.iter().any(|x| x.bus_id == b.id && x.enabled) {
                h += 4.0 + 8.0; // grid gap, then the slider with its 2px margins
            }
        }
    }
    h
}

/// `.strip-sub` is 16px, or the badge's 17.4 when it shows (Mixer and Advanced).
fn sub_h(view: View) -> f32 {
    if view == View::Simple {
        SUB_H
    } else {
        17.4
    }
}

fn channel_h(s: &EngineState, ch: &Channel, view: View) -> f32 {
    let m = managed(s, &ch.id);
    let mut h = 1.0 + STRIP_PAD + HEAD_H + GAP + sub_h(view) + GAP + body_h(view) + GAP + VALUE_H;
    if view == View::Advanced && m {
        h += GAP + KNOB_ROW * 2.0 + 4.0;
    }
    h += GAP + FOOT_H;
    if view != View::Simple {
        h += GAP + sends_h(s, ch, view == View::Advanced);
    }
    h + STRIP_PAD + 1.0
}

fn bus_h(view: View) -> f32 {
    1.0 + STRIP_PAD + HEAD_H + GAP + SUB_H + GAP + body_h(view) + GAP + VALUE_H + GAP + FOOT_H + STRIP_PAD + 1.0
}

fn group_strip_h(view: View) -> f32 {
    1.0 + STRIP_PAD + SUB_H + GAP + body_h(view) + GAP + VALUE_H + GAP + FOOT_H + STRIP_PAD + 1.0
}

enum Flow<'a> {
    Group(&'a Group, Vec<&'a Channel>),
    Strip(&'a Channel),
    Add,
}

fn flow_size(s: &EngineState, view: View, item: &Flow) -> Vec2 {
    let sw = strip_width(view);
    match item {
        Flow::Strip(ch) => Vec2::new(sw, channel_h(s, ch, view)),
        Flow::Add => Vec2::new(sw, 200.0),
        Flow::Group(g, members) => {
            let shown: Vec<_> = if g.collapsed { vec![] } else { members.clone() };
            let mut wdt = 1.0 + 8.0 + 84.0;
            let mut h = group_strip_h(view);
            for m in &shown {
                wdt += 10.0 + sw;
                h = h.max(channel_h(s, m, view));
            }
            if members.is_empty() {
                wdt += 10.0 + 120.0 + 24.0;
            }
            wdt += 8.0 + 1.0;
            Vec2::new(wdt, 1.0 + 8.0 + 2.0 + 24.0 + 8.0 + h + 8.0 + 1.0)
        }
    }
}

/// Lays `sizes` out in wrapping lines `max_w` wide with `gap`; returns each rect (stretched to
/// its line's height) and the total height.
fn wrap_layout(origin: Pos2, max_w: f32, gap: f32, sizes: &[Vec2]) -> (Vec<Rect>, f32) {
    let mut rects = Vec::new();
    let mut lines: Vec<(usize, usize, f32)> = Vec::new();
    let (mut start, mut x, mut lh) = (0, 0.0, 0.0f32);
    for (i, s) in sizes.iter().enumerate() {
        if i > start && x + s.x > max_w {
            lines.push((start, i, lh));
            start = i;
            x = 0.0;
            lh = 0.0;
        }
        x += s.x + gap;
        lh = lh.max(s.y);
    }
    if start < sizes.len() {
        lines.push((start, sizes.len(), lh));
    }
    let mut y = origin.y;
    for (a, b, h) in &lines {
        let mut x = origin.x;
        for s in &sizes[*a..*b] {
            rects.push(Rect::from_min_size(Pos2::new(x, y), Vec2::new(s.x, *h)));
            x += s.x + gap;
        }
        y += h + gap;
    }
    (rects, (y - origin.y - gap).max(0.0))
}

// --- page -------------------------------------------------------------------------------------

pub fn page(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, area: Rect) {
    let show_apps = area.width() > 980.0;
    let ws = if show_apps { Rect::from_min_max(area.min, Pos2::new(area.right() - 280.0, area.bottom())) } else { area };
    if show_apps {
        apps_panel(app, ui, c, s, Rect::from_min_max(Pos2::new(ws.right(), area.top()), area.max));
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ws));
    child.set_clip_rect(ws);
    egui::ScrollArea::both().id_salt("workspace").auto_shrink([false, false]).show(&mut child, |ui| {
        let origin = ui.max_rect().min;
        let inner_w = ws.width() - 36.0;
        let used = workspace(app, ui, c, s, Pos2::new(origin.x + 18.0, origin.y + 16.0), inner_w);
        ui.allocate_rect(Rect::from_min_size(origin, Vec2::new(ws.width() - 12.0, used + 16.0 + 24.0)), Sense::hover());
    });
}

fn workspace(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, o: Pos2, width: f32) -> f32 {
    let p = ui.painter().clone();
    let view = app.view;
    if app.strip_drag.is_some() {
        app.drop_before = None; // the strip under the pointer claims it again below
    }
    // .workspace-head: the title (600 20px/1.2), then the buttons on the right; 24px high
    let head_h = 24.0;
    w::line(&p, Pos2::new(o.x, o.y), head_h, "Mixer", semibold(20.0), c.text);
    let mut rx = o.x + width;
    let add = Btn::new("Add channel").kind(Kind::Primary).small().icon("plus", 14.0);
    let aw = add.width(&p);
    let ar = Rect::from_min_size(Pos2::new(rx - aw, o.y), Vec2::new(aw, 24.0));
    if add.show(ui, c, ar, Id::new("add-channel")).clicked() {
        app.modal = Some(Modal::AddChannel);
    }
    rx -= aw + 10.0;
    let ng = Btn::new("New group").small().icon("group", 14.0);
    let nw = ng.width(&p);
    let nr = Rect::from_min_size(Pos2::new(rx - nw, o.y), Vec2::new(nw, 24.0));
    if ng.show(ui, c, nr, Id::new("new-group")).clicked() {
        app.modal = Some(new_group_prompt(None));
    }
    rx -= nw + 10.0;
    if !s.profile.scenes.is_empty() {
        let sb = Btn::new("").small().icon("scene", 16.0);
        let sr = Rect::from_min_size(Pos2::new(rx - 24.0, o.y), Vec2::splat(24.0));
        if sb.show(ui, c, sr, Id::new("apply-scene")).on_hover_text("Apply scene").clicked() {
            let mut items = vec![Item::Heading("Apply scene".into())];
            for sc in &s.profile.scenes {
                let id = sc.id.clone();
                items.push(Item::button(&sc.name, move |a: &mut App| a.send("applyScene", json!({ "id": id }))));
            }
            app.open_menu(Pos2::new(sr.left(), sr.bottom() + 4.0), items);
        }
    }
    let mut y = o.y + head_h + 12.0;

    if s.profile.channels.is_empty() {
        y += empty_state(app, ui, c, Pos2::new(o.x, y), width);
    } else {
        let p_ = &s.profile;
        let mut flow: Vec<Flow> = Vec::new();
        for g in &p_.groups {
            flow.push(Flow::Group(g, p_.channels.iter().filter(|ch| ch.group_id == g.id).collect()));
        }
        for ch in &p_.channels {
            if ch.group_id.is_empty() || !p_.groups.iter().any(|g| g.id == ch.group_id) {
                flow.push(Flow::Strip(ch));
            }
        }
        flow.push(Flow::Add);
        let sizes: Vec<Vec2> = flow.iter().map(|f| flow_size(s, view, f)).collect();
        let (rects, h) = wrap_layout(Pos2::new(o.x, y), width, 10.0, &sizes);
        for (f, r) in flow.iter().zip(rects) {
            match f {
                Flow::Strip(ch) => channel_strip(app, ui, c, s, ch, r),
                Flow::Add => add_strip(app, ui, c, r),
                Flow::Group(g, members) => group_block(app, ui, c, s, g, members, r),
            }
        }
        y += h;
    }

    if view != View::Simple {
        // .section-label: margin 18 0 8
        y += 18.0;
        let lw = w::caps(&p, Pos2::new(o.x, y), 24.0, "Buses", 11.0, 0.06, c.text_3);
        let n = format!("({})", s.profile.buses.len());
        let nw = w::width(&p, &n, &w::sans(11.0));
        w::line(&p, Pos2::new(o.x + lw + 8.0, y), 24.0, &n, w::sans(11.0), c.text_3);
        let nb = Btn::new("New bus").kind(Kind::Ghost).small().icon("plus", 12.0);
        let br = Rect::from_min_size(Pos2::new(o.x + lw + 8.0 + nw + 8.0, y), Vec2::new(nb.width(&p), 24.0));
        if nb.show(ui, c, br, Id::new("new-bus")).clicked() {
            app.send("createBus", json!({ "name": format!("Bus {}", s.profile.buses.len()) }));
        }
        y += 24.0 + 8.0;
        let sizes: Vec<Vec2> = s.profile.buses.iter().map(|_| Vec2::new(strip_width(view), bus_h(view))).collect();
        let (rects, h) = wrap_layout(Pos2::new(o.x, y), width, 10.0, &sizes);
        for (b, r) in s.profile.buses.iter().zip(rects) {
            bus_strip(app, ui, c, s, b, r);
        }
        y += h;
    }
    finish_strip_drag(app, ui, s);
    y - o.y
}

fn empty_state(app: &mut App, ui: &Ui, c: &Palette, o: Pos2, width: f32) -> f32 {
    let p = ui.painter().clone();
    let cx = o.x + width / 2.0;
    let mut y = o.y + 30.0 + 50.0;
    let art = Rect::from_center_size(Pos2::new(cx, y + 32.0), Vec2::splat(64.0));
    p.rect_filled(art, 18, c.accent_soft);
    icons::paint(&p, art.center(), 30.0, "mixer", c.accent);
    y = art.bottom() + 12.0;
    w::line_centered(&p, cx, y, 21.6, "Your mixer is empty", semibold(18.0), c.text);
    y += 21.6 + 6.0 + 13.0;
    let runs = [
        w::run("Pick an app from ", w::sans(13.0), c.text_2),
        w::run("Available Apps", semibold(13.0), c.text_2),
        w::run(" to control its volume, or add a microphone or other input with ", w::sans(13.0), c.text_2),
        w::run("Add channel", semibold(13.0), c.text_2),
        w::run(". New channels go to the Main bus.", w::sans(13.0), c.text_2),
    ];
    let max = 520.0_f32.min(width) - 40.0;
    let lines = w::wrap(&p, &runs, max);
    for (i, l) in lines.iter().enumerate() {
        let lw = w::line_width(&p, l);
        w::paint_lines(&p, Pos2::new(cx - lw / 2.0, y + i as f32 * 18.2), 18.2, std::slice::from_ref(l));
    }
    y += lines.len() as f32 * 18.2 + 13.0;
    let b = Btn::new("Add channel").kind(Kind::Primary).icon("plus", 14.0);
    let bw = b.width(&p);
    if b.show(ui, c, Rect::from_min_size(Pos2::new(cx - bw / 2.0, y), Vec2::new(bw, 30.0)), Id::new("empty-add")).clicked() {
        app.modal = Some(Modal::AddChannel);
    }
    y + 30.0 + 50.0 - o.y
}

fn add_strip(app: &mut App, ui: &Ui, c: &Palette, r: Rect) {
    let resp = ui.interact(r, Id::new("add-strip"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let hover = resp.hovered() || (app.strip_drag.is_some() && resp.contains_pointer());
    let col = if hover { c.accent } else { c.text_3 };
    if hover {
        p.rect_filled(r, 14, c.accent_soft);
    }
    dashed_rect(p, r.shrink(0.75), 14.0, Stroke::new(1.5_f32, if hover { c.accent } else { c.border_strong }));
    icons::paint(p, Pos2::new(r.center().x, r.center().y - 11.0), 22.0, "plus", col);
    w::line_centered(p, r.center().x, r.center().y + 6.0, 16.8, "Add channel", w::sans(12.0), col);
    if resp.clicked() {
        app.modal = Some(Modal::AddChannel);
    }
    if app.strip_drag.as_ref().is_some_and(|(_, bus)| !bus) && resp.contains_pointer() {
        app.drop_before = Some("end".into());
    }
}

/// A dashed rounded border (CSS `border-style: dashed`).
fn dashed_rect(p: &egui::Painter, r: Rect, radius: f32, stroke: Stroke) {
    let mut pts = w::rounded_outline(r, radius);
    pts.push(pts[0]);
    p.extend(Shape::dashed_line(&pts, stroke, 4.0, 3.0));
}

// --- strips -------------------------------------------------------------------------------------

/// The strip's box: surface-2 (buses: a surface-2 → surface-1 gradient), a 1px border that
/// brightens on hover, and the colour stripe.
fn strip_box(ui: &Ui, c: &Palette, r: Rect, bus: bool, main: bool, color: &str, faded: bool) -> f32 {
    let p = ui.painter();
    let hover = ui.rect_contains_pointer(r);
    if bus {
        w::gradient_rect(p, r, 14.0, &[(0.0, c.surface_2), (1.0, c.surface_1)]);
    } else {
        p.rect_filled(r, 14, c.surface_2);
    }
    let border = if main {
        rgba(34, 199, 214, 0.45)
    } else if hover {
        c.border_strong
    } else {
        c.border
    };
    if let Some(col) = parse_color(color) {
        // `box-shadow: inset 0 3px 0 var(--strip-color)`
        let clip = p.with_clip_rect(Rect::from_min_max(r.min, Pos2::new(r.right(), r.top() + 4.0)));
        clip.rect_filled(r.shrink(1.0), 13, col);
        let mask = Rect::from_min_max(Pos2::new(r.left() + 1.0, r.top() + 4.0), Pos2::new(r.right() - 1.0, r.top() + 30.0));
        let _ = mask;
    }
    p.rect_stroke(r, 14, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    if faded {
        0.62
    } else {
        1.0
    }
}

/// `.strip-icon`: 26px, 7px corners, surface-4, the type icon in text-2 (or the strip colour), or
/// the app's own icon at 22px.
fn strip_icon(app: &App, ui: &Ui, c: &Palette, r: Rect, icon: &str, app_icon: Option<&str>, color: Option<Color32>) {
    let p = ui.painter();
    p.rect_filled(r, 7, c.surface_4);
    if let Some(key) = app_icon.filter(|k| !k.is_empty()) {
        let png = app.engine.icons.lock().unwrap().get(key).cloned();
        if let Some(png) = png {
            if let Some(t) = icons::app_icon(ui.ctx(), key, &png) {
                let s = r.width() - 4.0 * r.width() / 26.0 - 4.0 * r.width() / 26.0 + 0.0;
                let ir = Rect::from_center_size(r.center(), Vec2::splat(s.min(22.0 * r.width() / 26.0)));
                p.image(t.id(), ir, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                return;
            }
        }
    }
    icons::paint(p, r.center(), 16.0, icon, color.unwrap_or(c.text_2));
}

/// Name (or its rename input) between the icon and the menu button.
fn strip_name(app: &mut App, ui: &mut Ui, c: &Palette, r: Rect, key: &str, name: &str, commit: impl Fn(&App, &str)) {
    let editing = app.rename.as_ref().is_some_and(|(k, _)| k == key);
    if editing {
        let id = Id::new(("rename", key));
        let mut text = app.rename.as_ref().unwrap().1.clone();
        let ir = Rect::from_min_size(Pos2::new(r.left(), r.center().y - 11.0), Vec2::new(r.width(), 22.0));
        let resp = w::text_input(ui, c, ir, id, &mut text, "", false, semibold(12.5), false);
        if !resp.has_focus() && !resp.lost_focus() && app.rename.as_ref().is_some_and(|(_, t)| t == name) {
            resp.request_focus();
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if esc {
            app.rename = None;
        } else if resp.lost_focus() || enter {
            let t = text.trim().to_string();
            if !t.is_empty() && t != name {
                commit(app, &t);
            }
            app.rename = None;
        } else {
            app.rename = Some((key.to_string(), text));
        }
        return;
    }
    let p = ui.painter();
    let t = w::ellipsize(p, name, &semibold(12.5), r.width());
    w::line(p, Pos2::new(r.left(), r.top()), r.height(), &t, semibold(12.5), c.text);
    let resp = ui.interact(r, Id::new(("name", key)), Sense::click());
    if resp.double_clicked() {
        app.rename = Some((key.to_string(), name.to_string()));
    }
    if t != name {
        resp.on_hover_text(name);
    }
}

fn channel_menu(app: &App, s: &EngineState, ch: &Channel) -> Vec<Item> {
    let id = ch.id.clone();
    let mut m = vec![];
    {
        let (key, name) = (ch.id.clone(), ch.name.clone());
        m.push(Item::button("Rename", move |a: &mut App| a.rename = Some((key, name))));
    }
    m.push(Item::Heading("Group".into()));
    for g in &s.profile.groups {
        let (id, gid) = (id.clone(), g.id.clone());
        m.push(Item::button(&g.name, move |a: &mut App| a.send("updateChannel", json!({ "id": id, "groupId": gid }))).checked(ch.group_id == g.id));
    }
    {
        let id = id.clone();
        m.push(Item::button("New group…", move |a: &mut App| a.modal = Some(new_group_prompt(Some(id)))));
    }
    if !ch.group_id.is_empty() {
        let id = id.clone();
        m.push(Item::button("Remove from group", move |a: &mut App| a.send("updateChannel", json!({ "id": id, "groupId": "" }))));
    }
    m.push(Item::Separator);
    let is_managed = managed(s, &ch.id);
    if ch.kind == "app" {
        let (id2, cap) = (id.clone(), ch.app_capture);
        m.push(
            Item::button(if cap { "Stop capturing app audio" } else { "Capture app audio (managed routing)" }, move |a: &mut App| {
                a.send("updateChannel", json!({ "id": id2, "appCapture": !cap }))
            })
            .checked(cap),
        );
        let (id3, names, path) = (id.clone(), ch.matching.exe_names.join(", "), ch.matching.path_contains.clone());
        m.push(Item::button("Matching rules…", move |a: &mut App| a.modal = Some(Modal::MatchRules { id: id3, names, path })));
        m.push(Item::Separator);
        match s.runtime.channels.get(&ch.id).and_then(|r| r.app_output_device_id.clone()) {
            None => m.push(Item::Heading("Output device (start the app to change)".into())),
            Some(current) => {
                m.push(Item::Heading("App output device".into()));
                let id4 = id.clone();
                m.push(Item::button("Windows default", move |a: &mut App| a.send("setAppOutput", json!({ "channelId": id4, "deviceId": "" }))).checked(current.is_empty()));
                for d in s.devices.iter().filter(|d| d.active_render()) {
                    let (id5, did) = (id.clone(), d.id.clone());
                    m.push(Item::button(&d.name, move |a: &mut App| a.send("setAppOutput", json!({ "channelId": id5, "deviceId": did }))).checked(current == d.id));
                }
            }
        }
    }
    {
        let id6 = id.clone();
        m.push(
            Item::button(if is_managed { "Effects…" } else { "Effects… (needs managed audio)" }, move |a: &mut App| {
                a.modal = Some(Modal::Effects { target: "channel".into(), id: id6 })
            })
            .disabled(!is_managed),
        );
    }
    m.push(Item::Separator);
    let id7 = id.clone();
    m.extend(color_items(&ch.color, move |col| ("updateChannel".into(), json!({ "id": id7, "color": col }))));
    m.push(Item::Separator);
    let (id8, name) = (id.clone(), ch.name.clone());
    m.push(Item::button("Remove channel", move |a: &mut App| a.delete_with_undo("deleteChannel", json!({ "id": id8 }), &format!("\"{name}\""))).danger());
    let _ = app;
    m
}

fn channel_strip(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, ch: &Channel, r: Rect) {
    let view = app.view;
    let rt = s.runtime.channels.get(&ch.id);
    let is_managed = managed(s, &ch.id);
    let can_boost = ch.can_boost();
    let offline = rt.is_some_and(|r| r.status == "offline" || r.status == "disconnected");
    let dragging = app.strip_drag.as_ref().is_some_and(|(id, _)| id == &ch.id);
    let opacity = if dragging { 0.35 } else if offline { 0.62 } else { 1.0 };
    // CSS opacity on the whole strip: draw into a faded layer by tinting via a sub-painter
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(r));
    ui.set_opacity(opacity);
    let ui = &mut ui;
    if app.strip_drag.as_ref().is_some_and(|(d, b)| !b && d != &ch.id) && ui.rect_contains_pointer(r) {
        app.drop_before = Some(ch.id.clone());
    }
    strip_box(ui, c, r, false, false, &ch.color, false);
    if app.drop_before.as_deref() == Some(ch.id.as_str()) && !dragging {
        ui.painter().rect_filled(Rect::from_min_max(Pos2::new(r.left() - 7.0, r.top() + 8.0), Pos2::new(r.left() - 4.0, r.bottom() - 8.0)), 3, c.accent);
    }
    let x0 = r.left() + 1.0 + 8.0;
    let iw = r.width() - 2.0 - 16.0;
    let mut y = r.top() + 1.0 + STRIP_PAD;

    // head: icon, name, menu; dragging the head reorders
    let head = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, HEAD_H));
    let type_icon = match ch.kind.as_str() {
        "app" => "app",
        "hardwareInput" => "mic",
        "endpointLoopback" => "loop",
        _ => "tone",
    };
    let head_resp = ui.interact(head, Id::new(("strip-head", &ch.id)), Sense::click_and_drag());
    strip_drag_source(app, &head_resp, &ch.id, false);
    strip_icon(app, ui, c, Rect::from_min_size(Pos2::new(x0, head.center().y - 13.0), Vec2::splat(26.0)), type_icon, rt.map(|r| r.icon_key.as_str()), parse_color(&ch.color));
    let menu_r = Rect::from_min_size(Pos2::new(head.right() - 24.0, head.center().y - 12.0), Vec2::splat(24.0));
    let name_r = Rect::from_min_max(Pos2::new(x0 + 26.0 + 6.0, head.top()), Pos2::new(menu_r.left() - 6.0, head.bottom()));
    let (cid, cname) = (ch.id.clone(), ch.name.clone());
    strip_name(app, ui, c, name_r, &ch.id, &cname, move |a, t| a.send("updateChannel", json!({ "id": cid, "name": t })));
    if Btn::new("").kind(Kind::Ghost).small().icon("more", 16.0).show(ui, c, menu_r, Id::new(("strip-menu", &ch.id))).on_hover_text(format!("{} options", ch.name)).clicked() {
        let items = channel_menu(app, s, ch);
        app.open_menu(Pos2::new(menu_r.left(), menu_r.bottom() + 4.0), items);
    }
    if ui.interact(r, Id::new(("strip-ctx", &ch.id)), Sense::click()).secondary_clicked() || head_resp.secondary_clicked() {
        let items = channel_menu(app, s, ch);
        let pos = ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.center());
        app.open_menu(pos, items);
    }
    y += HEAD_H + GAP;

    // sub: status dot, status text, Managed / Windows badge
    let p = ui.painter().clone();
    let (status, tone) = status_info(ch, rt);
    let mut right = x0 + iw;
    if view != View::Simple {
        let label = if is_managed {
            "Managed"
        } else if ch.kind == "app" {
            "Windows"
        } else {
            "—"
        };
        let bw = w::badge_width(&p, label, false);
        w::badge(&p, c, right - bw, y + sub_h(view) / 2.0, label, if is_managed { Tone::Accent } else { Tone::Plain }, None);
        right -= bw + 5.0;
    }
    let sh = sub_h(view);
    w::dot(&p, c, Pos2::new(x0 + 4.0, y + sh / 2.0), tone, 8.0);
    let st = w::ellipsize(&p, &status, &w::sans(11.0), right - (x0 + 13.0));
    w::line(&p, Pos2::new(x0 + 13.0, y), sh, &st, w::sans(11.0), c.text_3);
    if let Some(e) = rt.map(|r| r.error.as_str()).filter(|e| !e.is_empty()) {
        ui.interact(Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, sh)), Id::new(("sub", &ch.id)), Sense::hover()).on_hover_text(e);
    }
    y += sh + GAP;

    // body: meter + fader
    let bh = body_h(view);
    let body = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, bh));
    let mx = body.center().x - (15.0 + 8.0 + 30.0) / 2.0;
    meter(app, ui, c, &format!("c:{}", ch.id), s_meter(app, true, &ch.id), Rect::from_min_size(Pos2::new(mx, y), Vec2::new(15.0, bh)));
    let max = if can_boost { FADER_MAX } else { 1.0 };
    let id = ch.id.clone();
    let fr = Rect::from_min_size(Pos2::new(mx + 15.0 + 8.0, y), Vec2::new(30.0, bh));
    fader(app, ui, c, fr, &format!("ch:{}", ch.id), ch.volume, max, can_boost.then_some(1.0), ch.mute, can_boost, move |v| ("updateChannel".into(), json!({ "id": id, "volume": v })));
    y += bh + GAP;

    // the level, click to type
    let id = ch.id.clone();
    strip_value(app, ui, c, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, VALUE_H)), &format!("ch:{}", ch.id), ch.volume, max, can_boost, move |v| ("updateChannel".into(), json!({ "id": id, "volume": v })));
    y += VALUE_H + GAP;

    if view == View::Advanced && is_managed {
        knob_row(app, ui, c, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, KNOB_ROW)), "Trim", &format!("trim:{}", ch.id), ch.gain_db, -24.0, 24.0, 0.5, None, &ch.id, "gainDb");
        y += KNOB_ROW + 4.0;
        knob_row(app, ui, c, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, KNOB_ROW)), "Balance", &format!("bal:{}", ch.id), ch.balance, -1.0, 1.0, 0.05, Some(0.0), &ch.id, "balance");
        y += KNOB_ROW + GAP;
    }

    // foot: M, S, FX (flex: 1 each, 6px gaps)
    let soloed = s.engine.solo.contains(&ch.id);
    let mut btns: Vec<(&str, Kind, u8)> = vec![("M", if ch.mute { Kind::MuteOn } else { Kind::Normal }, 0)];
    if is_managed {
        btns.push(("S", if soloed { Kind::SoloOn } else { Kind::Normal }, 1));
    }
    if view != View::Simple && is_managed {
        btns.push(("FX", if ch.effects.iter().any(|e| e.enabled) { Kind::ToggleOn } else { Kind::Normal }, 2));
    }
    let bw = (iw - 6.0 * (btns.len() - 1) as f32) / btns.len() as f32;
    for (i, (label, kind, what)) in btns.iter().enumerate() {
        let br = Rect::from_min_size(Pos2::new(x0 + i as f32 * (bw + 6.0), y), Vec2::new(bw, FOOT_H));
        let resp = Btn::new(label).kind(*kind).small().show(ui, c, br, Id::new(("foot", &ch.id, *what)));
        if resp.clicked() {
            match what {
                0 => app.send("updateChannel", json!({ "id": ch.id, "mute": !ch.mute })),
                1 => app.send("setSolo", json!({ "id": ch.id, "solo": !soloed })),
                _ => app.modal = Some(Modal::Effects { target: "channel".into(), id: ch.id.clone() }),
            }
        }
    }
    y += FOOT_H + GAP;

    if view != View::Simple {
        sends(app, ui, c, s, ch, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, 0.0)), view == View::Advanced);
    }
}

fn knob_row(app: &mut App, ui: &Ui, c: &Palette, r: Rect, label: &str, key: &str, value: f32, min: f32, max: f32, step: f32, reset: Option<f32>, id: &str, field: &str) {
    let p = ui.painter().clone();
    // grid: 54px label, slider, 46px value, 6px gaps; the slider keeps its 129px intrinsic width
    w::line(&p, Pos2::new(r.left(), r.top() + 0.7), 15.4, label, w::sans(11.0), c.text_3);
    let shown = app.drag.as_ref().filter(|d| d.key == key).map_or(value, |d| d.value);
    let sr = Rect::from_min_size(Pos2::new(r.left() + 54.0 + 6.0 + 2.0, r.top()), Vec2::new(RANGE_W, r.height()));
    let (resp, v) = w::hslider(ui, c, sr, Id::new(("knob", key)), shown, min, max, step, true);
    if resp.double_clicked() {
        if let Some(rv) = reset {
            app.send("updateChannel", json!({ "id": id, field: rv }));
        }
    } else if let Some(v) = v {
        app.drag = Some(Drag { key: key.into(), value: v, last_sent: Instant::now(), pending: false });
        app.send_quiet("updateChannel", json!({ "id": id, field: v }));
    }
    if resp.drag_stopped() || resp.clicked() {
        if app.drag.as_ref().is_some_and(|d| d.key == key) {
            app.drag = None;
        }
    }
    let text = if field == "balance" {
        if shown == 0.0 {
            "C".to_string()
        } else if shown < 0.0 {
            format!("L{}", (-shown * 100.0).round())
        } else {
            format!("R{}", (shown * 100.0).round())
        }
    } else {
        format!("{}{:.1}", if shown > 0.0 { "+" } else { "" }, shown)
    };
    w::line(&p, Pos2::new(sr.right() + 2.0 + 6.0, r.top()), r.height(), &text, w::mono(12.0), c.text_3);
}

fn sends(app: &mut App, ui: &Ui, c: &Palette, s: &EngineState, ch: &Channel, r: Rect, detailed: bool) {
    let p = ui.painter().clone();
    p.rect_filled(Rect::from_min_size(r.min, Vec2::new(r.width(), 1.0)), 0, c.border);
    let rt = s.runtime.channels.get(&ch.id);
    let mut y = r.top() + 1.0 + 7.0;
    for b in &s.profile.buses {
        let send = ch.sends.iter().find(|x| x.bus_id == b.id);
        let st = rt.and_then(|r| r.sends.get(&b.id));
        let on = send.is_some_and(|x| x.enabled);
        let state = st.map(|x| x.state.as_str()).unwrap_or("");
        let tr = Rect::from_min_size(Pos2::new(r.left(), y), Vec2::new(r.width() - 34.0 - 4.0, SEND_ROW));
        let resp = ui.interact(tr, Id::new(("send", &ch.id, &b.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let (bg, border, fg, dashed) = if !on {
            (c.surface_1, c.border, c.text_3, false)
        } else if state == "blocked" {
            (c.warn_soft, rgba(251, 191, 36, 0.5), c.warn, false)
        } else if state == "session-only" {
            (c.surface_1, c.border, c.text_2, true)
        } else {
            (c.accent_soft, c.accent, c.text, false)
        };
        p.rect_filled(tr, 5, bg);
        if dashed {
            dashed_rect(&p, tr.shrink(0.5), 5.0, Stroke::new(1.0_f32, border));
        } else {
            p.rect_stroke(tr, 5, Stroke::new(1.0_f32, border), StrokeKind::Inside);
        }
        let mut tx = tr.left() + 6.0;
        if on && state == "blocked" {
            icons::paint(&p, Pos2::new(tx + 5.5, tr.center().y), 11.0, "warn", fg);
            tx += 11.0 + 5.0;
        }
        let nm = w::ellipsize(&p, &b.name, &w::sans(11.0), tr.right() - 6.0 - tx);
        w::line(&p, Pos2::new(tx, tr.top()), tr.height(), &nm, w::sans(11.0), fg);
        let pct = if on { format!("{}%", (send.map_or(1.0, |x| x.gain) * 100.0).round() as i32) } else { "off".into() };
        w::line_right(&p, r.right(), y, SEND_ROW, &pct, w::mono(10.5), c.text_3);
        let tip = st.map(|x| x.reason.clone()).filter(|x| !x.is_empty()).unwrap_or_else(|| {
            if on {
                format!("Sends to {}{}", b.name, if send.is_some_and(|x| x.pre_fader) { " (pre-fader)" } else { "" })
            } else {
                format!("Not routed to {}. Click to route.", b.name)
            }
        });
        if resp.on_hover_text(tip).clicked() {
            app.send("setSend", json!({ "channelId": ch.id, "busId": b.id, "enabled": !on }));
        }
        y += SEND_ROW;
        if detailed && on {
            y += 4.0 + 2.0;
            let key = format!("send:{}:{}", ch.id, b.id);
            let g = send.map_or(1.0, |x| x.gain);
            let shown = app.drag.as_ref().filter(|d| d.key == key).map_or(g, |d| d.value);
            let sr = Rect::from_min_size(Pos2::new(r.left() + 2.0, y), Vec2::new(r.width(), 4.0));
            let (resp, v) = w::hslider(ui, c, sr, Id::new(("send-gain", &key)), shown, 0.0, 1.5, 0.01, true);
            if let Some(v) = v {
                app.drag = Some(Drag { key: key.clone(), value: v, last_sent: Instant::now(), pending: false });
                app.send_quiet("setSend", json!({ "channelId": ch.id, "busId": b.id, "gain": v }));
            }
            if (resp.drag_stopped() || resp.clicked()) && app.drag.as_ref().is_some_and(|d| d.key == key) {
                app.drag = None;
            }
            y += 4.0 + 2.0;
        }
        y += 3.0;
    }
}

fn group_block(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, g: &Group, members: &[&Channel], r: Rect) {
    let p = ui.painter().clone();
    let drop_here = app.drop_before.as_deref() == Some(&format!("group:{}", g.id));
    if drop_here {
        p.rect_filled(r, 14, c.accent_soft);
    } else {
        p.rect_filled(r, 14, rgba(255, 255, 255, 0.012));
    }
    dashed_rect(&p, r.shrink(0.5), 14.0, Stroke::new(1.0_f32, if drop_here { c.accent } else { c.border_strong }));
    let x0 = r.left() + 1.0 + 8.0;
    let iw = r.width() - 2.0 - 16.0;
    let hy = r.top() + 1.0 + 8.0 + 2.0;
    // head: collapse, name, count, menu
    let cb = Btn::new("").kind(Kind::Ghost).small().icon(if g.collapsed { "expand" } else { "collapse" }, 14.0);
    if cb.show(ui, c, Rect::from_min_size(Pos2::new(x0 + 4.0, hy), Vec2::splat(24.0)), Id::new(("grp-collapse", &g.id))).clicked() {
        app.send("updateGroup", json!({ "id": g.id, "collapsed": !g.collapsed }));
    }
    let menu_r = Rect::from_min_size(Pos2::new(x0 + iw - 4.0 - 24.0, hy), Vec2::splat(24.0));
    let count = members.len().to_string();
    let cw = w::width(&p, &count, &w::sans(12.0));
    w::line(&p, Pos2::new(menu_r.left() - 8.0 - cw, hy), 24.0, &count, w::sans(12.0), c.text_3);
    let nm = w::ellipsize(&p, &g.name, &semibold(13.0), menu_r.left() - 16.0 - cw - (x0 + 4.0 + 24.0 + 8.0));
    w::line(&p, Pos2::new(x0 + 4.0 + 24.0 + 8.0, hy), 24.0, &nm, semibold(13.0), c.text);
    let open_menu = Btn::new("").kind(Kind::Ghost).small().icon("more", 16.0).show(ui, c, menu_r, Id::new(("grp-menu", &g.id))).clicked();
    let head_r = Rect::from_min_size(Pos2::new(x0, hy - 2.0), Vec2::new(iw, 34.0));
    let ctx_click = ui.interact(head_r, Id::new(("grp-head", &g.id)), Sense::click()).secondary_clicked();
    if open_menu || ctx_click {
        let (gid, gname, gid2, gname2) = (g.id.clone(), g.name.clone(), g.id.clone(), g.name.clone());
        let items = vec![
            Item::button("Rename", move |a: &mut App| {
                let id = gid.clone();
                a.modal = Some(Modal::Prompt {
                    title: "Rename group".into(),
                    label: "Group name".into(),
                    text: gname.clone(),
                    submit: "Save".into(),
                    on_submit: Box::new(move |a, name| a.send("updateGroup", json!({ "id": id, "name": name }))),
                });
            }),
            Item::button("Delete group (keeps channels)", move |a: &mut App| a.delete_with_undo("deleteGroup", json!({ "id": gid2 }), &format!("group \"{gname2}\""))).danger(),
        ];
        let pos = if ctx_click { ui.input(|i| i.pointer.interact_pos()).unwrap_or(menu_r.min) } else { Pos2::new(menu_r.left(), menu_r.bottom() + 4.0) };
        app.open_menu(pos, items);
    }
    if app.strip_drag.as_ref().is_some_and(|(_, bus)| !bus) && ui.rect_contains_pointer(r) && app.drop_before.is_none() {
        app.drop_before = Some(format!("group:{}", g.id));
    }

    // body: the group fader strip, then the members
    let by = hy + 24.0 + 8.0;
    let view = app.view;
    let gh = r.bottom() - 1.0 - 8.0 - by;
    let gr = Rect::from_min_size(Pos2::new(x0, by), Vec2::new(84.0, gh));
    {
        let mut gui = ui.new_child(egui::UiBuilder::new().max_rect(gr));
        gui.set_opacity(if g.mute { 0.62 } else { 1.0 });
        strip_box(&gui, c, gr, false, false, "", false);
        let gp = gui.painter().clone();
        let gx = gr.left() + 9.0;
        let giw = 84.0 - 18.0;
        let mut y = gr.top() + 1.0 + STRIP_PAD;
        icons::paint(&gp, Pos2::new(gx + 6.0, y + SUB_H / 2.0), 12.0, "group", c.text_3);
        w::line(&gp, Pos2::new(gx + 17.0, y), SUB_H, "Group", w::sans(11.0), c.text_3);
        y += SUB_H + GAP;
        let bh = body_h(view);
        let id = g.id.clone();
        let fr = Rect::from_min_size(Pos2::new(gx + giw / 2.0 - 15.0, y), Vec2::new(30.0, bh));
        fader(app, &mut gui, c, fr, &format!("grp:{}", g.id), g.volume, 1.0, None, g.mute, true, move |v| ("updateGroup".into(), json!({ "id": id, "volume": v })));
        y += bh + GAP;
        let id = g.id.clone();
        strip_value(app, &mut gui, c, Rect::from_min_size(Pos2::new(gx, y), Vec2::new(giw, VALUE_H)), &format!("grp:{}", g.id), g.volume, 1.0, true, move |v| ("updateGroup".into(), json!({ "id": id, "volume": v })));
        y += VALUE_H + GAP;
        let mb = Btn::new("M").kind(if g.mute { Kind::MuteOn } else { Kind::Normal }).small();
        let mw = mb.width(&gp);
        if mb.show(&gui, c, Rect::from_min_size(Pos2::new(gx + giw / 2.0 - mw / 2.0, y), Vec2::new(mw, FOOT_H)), Id::new(("grp-mute", &g.id))).clicked() {
            app.send("updateGroup", json!({ "id": g.id, "mute": !g.mute }));
        }
    }
    let mut x = gr.right() + 10.0;
    if !g.collapsed {
        let sw = strip_width(view);
        for m in members {
            channel_strip(app, ui, c, s, m, Rect::from_min_size(Pos2::new(x, by), Vec2::new(sw, gh)));
            x += sw + 10.0;
        }
    }
    if members.is_empty() {
        w::line(&p, Pos2::new(x + 12.0, gr.center().y - 9.0), 18.0, "Drag channels here", w::sans(12.0), c.text_3);
    }
}

fn bus_menu(s: &EngineState, b: &Bus) -> Vec<Item> {
    let mut m = vec![];
    let (key, name) = (b.id.clone(), b.name.clone());
    m.push(Item::button("Rename", move |a: &mut App| a.rename = Some((key, name))));
    m.push(Item::Heading("Output device".into()));
    let set = |id: String, main: bool, dev: String| -> Box<dyn FnOnce(&mut App)> {
        Box::new(move |a: &mut App| {
            if main {
                a.send("setMainOutput", json!({ "deviceId": dev }))
            } else {
                a.send("updateBus", json!({ "id": id, "deviceId": dev }))
            }
        })
    };
    let f = set(b.id.clone(), b.is_main, String::new());
    m.push(Item::button("None", move |a: &mut App| f(a)).checked(b.device_id.is_empty()));
    for d in s.devices.iter().filter(|d| d.active_render()) {
        let f = set(b.id.clone(), b.is_main, d.id.clone());
        m.push(Item::button(&d.name, move |a: &mut App| f(a)).checked(b.device_id == d.id));
    }
    m.push(Item::Separator);
    let id = b.id.clone();
    m.push(Item::button("Effects…", move |a: &mut App| a.modal = Some(Modal::Effects { target: "bus".into(), id })));
    m.push(Item::Separator);
    let id2 = b.id.clone();
    m.extend(color_items(&b.color, move |col| ("updateBus".into(), json!({ "id": id2, "color": col }))));
    if !b.is_main {
        m.push(Item::Separator);
        let (id3, name) = (b.id.clone(), b.name.clone());
        m.push(Item::button("Delete bus", move |a: &mut App| a.delete_with_undo("deleteBus", json!({ "id": id3 }), &format!("bus \"{name}\""))).danger());
    }
    m
}

fn bus_strip(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, b: &Bus, r: Rect) {
    let view = app.view;
    let rt = s.runtime.buses.get(&b.id);
    let dragging = app.strip_drag.as_ref().is_some_and(|(id, _)| id == &b.id);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(r));
    ui.set_opacity(if dragging { 0.35 } else { 1.0 });
    let ui = &mut ui;
    if !b.is_main && app.strip_drag.as_ref().is_some_and(|(d, bus)| *bus && d != &b.id) && ui.rect_contains_pointer(r) {
        app.drop_before = Some(b.id.clone());
    }
    strip_box(ui, c, r, true, b.is_main, &b.color, false);
    if app.drop_before.as_deref() == Some(b.id.as_str()) && !dragging {
        ui.painter().rect_filled(Rect::from_min_max(Pos2::new(r.left() - 7.0, r.top() + 8.0), Pos2::new(r.left() - 4.0, r.bottom() - 8.0)), 3, c.accent);
    }
    let x0 = r.left() + 1.0 + 8.0;
    let iw = r.width() - 2.0 - 16.0;
    let mut y = r.top() + 1.0 + STRIP_PAD;
    let head = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, HEAD_H));
    let head_resp = ui.interact(head, Id::new(("bus-head", &b.id)), if b.is_main { Sense::click() } else { Sense::click_and_drag() });
    if !b.is_main {
        strip_drag_source(app, &head_resp, &b.id, true);
    }
    strip_icon(app, ui, c, Rect::from_min_size(Pos2::new(x0, head.center().y - 13.0), Vec2::splat(26.0)), if b.is_main { "output" } else { "bus" }, None, parse_color(&b.color));
    let menu_r = Rect::from_min_size(Pos2::new(head.right() - 24.0, head.center().y - 12.0), Vec2::splat(24.0));
    let name_r = Rect::from_min_max(Pos2::new(x0 + 32.0, head.top()), Pos2::new(menu_r.left() - 6.0, head.bottom()));
    let (bid, bname) = (b.id.clone(), b.name.clone());
    strip_name(app, ui, c, name_r, &b.id, &bname, move |a, t| a.send("updateBus", json!({ "id": bid, "name": t })));
    let open = Btn::new("").kind(Kind::Ghost).small().icon("more", 16.0).show(ui, c, menu_r, Id::new(("bus-menu", &b.id))).on_hover_text(format!("{} options", b.name)).clicked();
    let ctx_click = ui.interact(r, Id::new(("bus-ctx", &b.id)), Sense::click()).secondary_clicked() || head_resp.secondary_clicked();
    if open || ctx_click {
        let pos = if ctx_click { ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.center()) } else { Pos2::new(menu_r.left(), menu_r.bottom() + 4.0) };
        app.open_menu(pos, bus_menu(s, b));
    }
    y += HEAD_H + GAP;
    let p = ui.painter().clone();
    let (st, tone) = bus_status(rt);
    w::dot(&p, c, Pos2::new(x0 + 4.0, y + SUB_H / 2.0), tone, 8.0);
    let t = w::ellipsize(&p, &st, &w::sans(11.0), iw - 13.0);
    w::line(&p, Pos2::new(x0 + 13.0, y), SUB_H, &t, w::sans(11.0), c.text_3);
    let tip = rt.map(|r| r.error.clone()).filter(|e| !e.is_empty()).unwrap_or(st.clone());
    ui.interact(Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, SUB_H)), Id::new(("bus-sub", &b.id)), Sense::hover()).on_hover_text(tip);
    y += SUB_H + GAP;
    let bh = body_h(view);
    let mx = x0 + iw / 2.0 - (15.0 + 8.0 + 30.0) / 2.0;
    meter(app, ui, c, &format!("b:{}", b.id), s_meter(app, false, &b.id), Rect::from_min_size(Pos2::new(mx, y), Vec2::new(15.0, bh)));
    let id = b.id.clone();
    fader(app, ui, c, Rect::from_min_size(Pos2::new(mx + 23.0, y), Vec2::new(30.0, bh)), &format!("bus:{}", b.id), b.volume, FADER_MAX, Some(1.0), b.mute, true, move |v| ("updateBus".into(), json!({ "id": id, "volume": v })));
    y += bh + GAP;
    let id = b.id.clone();
    strip_value(app, ui, c, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, VALUE_H)), &format!("bus:{}", b.id), b.volume, FADER_MAX, true, move |v| ("updateBus".into(), json!({ "id": id, "volume": v })));
    y += VALUE_H + GAP;
    let bw = (iw - 6.0) / 2.0;
    if Btn::new("M").kind(if b.mute { Kind::MuteOn } else { Kind::Normal }).small().show(ui, c, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(bw, FOOT_H)), Id::new(("bus-m", &b.id))).clicked() {
        app.send("updateBus", json!({ "id": b.id, "mute": !b.mute }));
    }
    let fx_on = b.effects.iter().any(|e| e.enabled);
    if Btn::new("FX").kind(if fx_on { Kind::ToggleOn } else { Kind::Normal }).small().show(ui, c, Rect::from_min_size(Pos2::new(x0 + bw + 6.0, y), Vec2::new(bw, FOOT_H)), Id::new(("bus-fx", &b.id))).clicked() {
        app.modal = Some(Modal::Effects { target: "bus".into(), id: b.id.clone() });
    }
}

// --- reordering by dragging the strip head --------------------------------------------------------

fn strip_drag_source(app: &mut App, head: &egui::Response, id: &str, bus: bool) {
    if head.drag_started() {
        app.strip_drag = Some((id.to_string(), bus));
        app.drop_before = None;
    }
    if head.hovered() && app.strip_drag.is_none() {
        head.ctx.set_cursor_icon(CursorIcon::Grab);
    }
    if app.strip_drag.as_ref().is_some_and(|(d, _)| d == id) {
        head.ctx.set_cursor_icon(CursorIcon::Grabbing);
    }
}

/// While dragging, the strip under the pointer is the drop target; on release, reorder.
fn finish_strip_drag(app: &mut App, ui: &Ui, s: &EngineState) {
    let Some((id, bus)) = app.strip_drag.clone() else { return };
    let ctx = ui.ctx().clone();
    let released = ctx.input(|i| i.pointer.any_released());
    if !released {
        ctx.request_repaint();
        return;
    }
    let target = app.drop_before.take();
    app.strip_drag = None;
    let Some(target) = target else { return };
    if bus {
        let mut ids: Vec<String> = s.profile.buses.iter().map(|b| b.id.clone()).filter(|b| *b != id).collect();
        let idx = ids.iter().position(|b| *b == target).unwrap_or(ids.len());
        ids.insert(idx, id);
        app.send("reorderBuses", json!({ "ids": ids }));
        return;
    }
    let mut ids: Vec<String> = s.profile.channels.iter().map(|c| c.id.clone()).filter(|c| *c != id).collect();
    let (before, group) = if let Some(g) = target.strip_prefix("group:") {
        (None, Some(g.to_string()))
    } else if target == "end" {
        (None, Some(String::new()))
    } else {
        (Some(target.clone()), s.profile.channels.iter().find(|c| c.id == target).map(|c| c.group_id.clone()))
    };
    let idx = before.and_then(|b| ids.iter().position(|c| *c == b)).unwrap_or(ids.len());
    ids.insert(idx, id.clone());
    if let Some(g) = group {
        if s.profile.channels.iter().find(|c| c.id == id).is_some_and(|c| c.group_id != g) {
            app.send("updateChannel", json!({ "id": id, "groupId": g }));
        }
    }
    app.send("reorderChannels", json!({ "ids": ids }));
}

// --- fader, value, meter ----------------------------------------------------------------------------

/// The vertical fader: a 4px track 10px in from each end, the accent fill, the unity mark and the
/// cap (28×18, a light gradient with a dark line). Drag, scroll (1 dB; Ctrl 0.1, Shift 3; or 2 % /
/// 1 % / 10 % for session volume) and double-click to reset.
#[allow(clippy::too_many_arguments)]
fn fader(app: &mut App, ui: &mut Ui, c: &Palette, r: Rect, key: &str, value: f32, max: f32, unity: Option<f32>, muted: bool, db: bool, cmd: impl Fn(f32) -> (String, Value)) {
    let id = Id::new(("fader", key));
    let resp = ui.interact(r, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeVertical);
    let travel = r.height() - 20.0;
    let pos_from = |y: f32| clamp(1.0 - (y - r.top() - 10.0) / travel, 0.0, 1.0) * max;
    let send = |app: &mut App, v: f32, force: bool| {
        let v = (v * 1000.0).round() / 1000.0;
        let now = Instant::now();
        let d = app.drag.get_or_insert(Drag { key: key.into(), value: v, last_sent: now - Duration::from_secs(1), pending: false });
        d.key = key.into();
        d.value = v;
        if force || now.duration_since(d.last_sent) > Duration::from_millis(33) {
            d.last_sent = now;
            d.pending = false;
            let (c, a) = cmd(v);
            if force {
                app.send(&c, a);
            } else {
                app.send_quiet(&c, a);
            }
        } else {
            d.pending = true;
        }
    };
    if resp.double_clicked() {
        send(app, 1.0f32.min(max), true);
        app.drag = None;
    } else if resp.drag_started() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            send(app, pos_from(pos.y), false);
        }
    } else if resp.drag_stopped() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            send(app, pos_from(pos.y), true);
        }
        app.drag = None;
    } else if app.drag.as_ref().is_some_and(|d| d.key == key && d.pending && d.last_sent.elapsed() > Duration::from_millis(34)) {
        let v = app.drag.as_ref().unwrap().value;
        send(app, v, false);
    }
    if resp.hovered() {
        let (scroll, ctrl, shift) = ui.input(|i| (i.raw_scroll_delta.y, i.modifiers.ctrl, i.modifiers.shift));
        if scroll != 0.0 {
            // the page must not scroll (or zoom) while the wheel moves a fader
            ui.input_mut(|i| {
                i.raw_scroll_delta = Vec2::ZERO;
                i.smooth_scroll_delta = Vec2::ZERO;
            });
            let dir = if scroll > 0.0 { 1.0 } else { -1.0 };
            let v = if db {
                step_fader_db(value, dir * if ctrl { 0.1 } else if shift { 3.0 } else { 1.0 }, max)
            } else {
                clamp(value + dir * if ctrl { 0.01 } else if shift { 0.1 } else { 0.02 }, 0.0, max)
            };
            let (c, a) = cmd((v * 1000.0).round() / 1000.0);
            app.send(&c, a);
        }
    }
    let shown = app.drag.as_ref().filter(|d| d.key == key).map_or(value, |d| d.value);
    let t = clamp(shown / max, 0.0, 1.0);
    let p = ui.painter();
    let cx = r.center().x;
    p.rect_filled(Rect::from_min_max(Pos2::new(cx - 2.0, r.top() + 10.0), Pos2::new(cx + 2.0, r.bottom() - 10.0)), 4, c.surface_4);
    let fill_top = r.bottom() - 10.0 - travel * t;
    if t > 0.0 {
        p.rect_filled(Rect::from_min_max(Pos2::new(cx - 2.0, fill_top), Pos2::new(cx + 2.0, r.bottom() - 10.0)), 4, if muted { c.text_3 } else { c.accent });
    }
    if let Some(u) = unity {
        let uy = r.bottom() - 10.0 - travel * (u / max);
        p.rect_filled(Rect::from_min_max(Pos2::new(r.left() + 4.0, uy - 1.0), Pos2::new(r.right() - 4.0, uy)), 0, w::fade(c.text_3, 0.6));
    }
    let cap = Rect::from_center_size(Pos2::new(cx, fill_top), Vec2::new(28.0, 18.0));
    w::shadow(p, cap.translate(Vec2::new(0.0, 0.0)), 5, 2, 6, rgba(0, 0, 0, 0.5));
    w::gradient_rect(p, cap, 5.0, &[(0.0, Color32::from_rgb(0xf3, 0xf6, 0xf8)), (1.0, Color32::from_rgb(0xc9, 0xd1, 0xd8))]);
    // inset 0 -2px 0 rgba(0,0,0,.15)
    let clip = p.with_clip_rect(Rect::from_min_max(Pos2::new(cap.left(), cap.bottom() - 2.0), cap.max));
    clip.rect_filled(cap, 5, rgba(0, 0, 0, 0.15));
    p.rect_filled(Rect::from_min_size(Pos2::new(cap.left() + 5.0, cap.top() + 8.0), Vec2::new(18.0, 2.0)), 1, Color32::from_rgb(0x59, 0x63, 0x6d));
}

/// The level under a fader: click to type a value (-6, +3.5, -inf, or 50 for percent).
#[allow(clippy::too_many_arguments)]
fn strip_value(app: &mut App, ui: &mut Ui, c: &Palette, r: Rect, key: &str, value: f32, max: f32, db: bool, cmd: impl Fn(f32) -> (String, Value)) {
    let shown = app.drag.as_ref().filter(|d| d.key == key).map_or(value, |d| d.value);
    let label = fader_label(shown, db);
    let editing = app.value_edit.as_ref().is_some_and(|(k, _)| k == key);
    if editing {
        let id = Id::new(("value-edit", key));
        let mut text = app.value_edit.as_ref().unwrap().1.clone();
        let resp = w::text_input(ui, c, r, id, &mut text, "", true, w::mono(12.0), true);
        if !resp.has_focus() && !resp.lost_focus() {
            resp.request_focus();
            // select all, as the web UI does on focus
            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) {
                let ccursor = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
                st.cursor.set_char_range(Some(ccursor));
                st.store(ui.ctx(), id);
            }
        }
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if esc {
            app.value_edit = None;
            return;
        }
        if resp.lost_focus() {
            let v = if db { format::parse_db(&text).map(|d| clamp(db_to_fader(d), 0.0, max)) } else { format::parse_percent(&text).map(|p| clamp(p / 100.0, 0.0, max)) };
            if let Some(v) = v {
                let (c, a) = cmd((v * 1000.0).round() / 1000.0);
                app.send(&c, a);
            }
            app.value_edit = None;
        } else {
            app.value_edit = Some((key.to_string(), text));
        }
        return;
    }
    let resp = ui.interact(r, Id::new(("value", key)), Sense::click()).on_hover_cursor(CursorIcon::Text);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_stroke(r, 4, Stroke::new(1.0_f32, c.border), StrokeKind::Inside);
    }
    w::line_centered(p, r.center().x, r.top(), r.height(), &label, w::mono(12.0), if resp.hovered() { c.text } else { c.text_2 });
    let tip = if db { if max > 1.0 { "Up to +20 dB\nClick to type a level" } else { "Click to type a level" } } else { "Windows app volume (max 100%). Enable app capture to boost.\nClick to type a level" };
    if resp.on_hover_text(tip).clicked() {
        let t = if db { label.trim_end_matches(" dB").replace('−', "-").replace('∞', "inf") } else { ((shown * 100.0).round() as i32).to_string() };
        app.value_edit = Some((key.to_string(), t));
    }
}

fn s_meter(app: &App, channel: bool, id: &str) -> Option<crate::model::MeterValue> {
    if channel {
        app.meters.channels.get(id).copied()
    } else {
        app.meters.buses.get(id).copied()
    }
}

/// The stereo peak meter: two 6px bars with 3px between, 10px padding top and bottom, a fixed
/// gradient (teal to 70 %, yellow at 85 %, red at the top), a 1.2 s peak hold and a latched clip
/// light. Draws nothing moving when no measurement arrives.
fn meter(app: &mut App, ui: &Ui, c: &Palette, key: &str, m: Option<crate::model::MeterValue>, r: Rect) {
    let p = ui.painter();
    let now = Instant::now();
    let values = m.map_or([0.0, 0.0], |m| [m.peak_l, m.peak_r]);
    let holds = app.holds.entry(key.to_string()).or_insert([(0.0, now); 2]);
    if m.is_some_and(|m| m.clip) {
        app.clipped.insert(key.to_string());
    }
    let none = m.is_none();
    for (i, v) in values.iter().enumerate() {
        let bar = Rect::from_min_size(Pos2::new(r.left() + i as f32 * 9.0, r.top() + 10.0), Vec2::new(6.0, r.height() - 20.0));
        let o = if none { 0.4 } else { 1.0 };
        p.rect_filled(bar, 3, w::fade(c.meter_bg, o));
        let pos = meter_position(*v);
        if pos >= holds[i].0 || now.duration_since(holds[i].1) > Duration::from_millis(1200) {
            holds[i] = (pos, now);
        }
        let clip_rect = Rect::from_min_max(Pos2::new(bar.left(), bar.bottom() - bar.height() * pos), bar.max);
        if pos > 0.0 {
            // the gradient spans 190px from the bottom (`background-size: 100% var(--meter-h, 190px)`)
            let gh = 190.0;
            let g = Rect::from_min_max(Pos2::new(bar.left(), bar.bottom() - gh), bar.max);
            let cp = p.with_clip_rect(clip_rect.intersect(bar));
            w::gradient_bands(&cp, g, &[(0.0, c.meter_low), (0.7, c.meter_low), (0.85, c.meter_mid), (1.0, c.meter_high)]);
        }
        let hy = bar.bottom() - bar.height() * holds[i].0;
        p.rect_filled(Rect::from_min_max(Pos2::new(bar.left(), (hy - 2.0).max(bar.top())), Pos2::new(bar.right(), hy.max(bar.top() + 2.0))), 0, w::fade(c.text, 0.8 * o));
        if m.is_some_and(|m| m.clip) {
            p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(6.0, 3.0)), 0, c.danger);
        }
    }
    if app.clipped.contains(key) {
        let led = Rect::from_min_size(r.min, Vec2::new(r.width(), 6.0));
        w::shadow(p, led, 2, 0, 6, c.danger);
        p.rect_filled(led, 2, c.danger);
        let resp = ui.interact(led.expand(2.0), Id::new(("clip", key)), Sense::click()).on_hover_text("Clipped. Click to reset (Ctrl+Shift+C resets all).");
        if resp.clicked() {
            app.clipped.remove(key);
        }
    }
}

// --- available apps ---------------------------------------------------------------------------------

fn apps_panel(app: &mut App, ui: &mut Ui, c: &Palette, s: &EngineState, r: Rect) {
    let p = ui.painter().clone();
    p.rect_filled(r, 0, c.surface_1);
    p.rect_filled(Rect::from_min_size(r.min, Vec2::new(1.0, r.height())), 0, c.border);
    let x0 = r.left() + 1.0 + 14.0;
    let iw = r.width() - 1.0 - 28.0;
    let mut y = r.top() + 14.0;
    let tw = w::line(&p, Pos2::new(x0, y), 17.6, "Available Apps", semibold(13.0), c.text);
    w::badge(&p, c, x0 + tw + 8.0, y + 8.8, &s.available_apps.len().to_string(), Tone::Plain, None);
    y += 17.6 + 8.0;
    let sr = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(iw, 31.8));
    let sid = Id::new("apps-search");
    if app.focus_search {
        ui.memory_mut(|m| m.request_focus(sid));
        app.focus_search = false;
    }
    let mut q = app.search.clone();
    w::text_input(ui, c, sr, sid, &mut q, "Search apps  (Ctrl+F)", false, w::sans(13.0), false);
    app.search = q;
    y += 31.8 + 8.0;
    let ql = app.search.to_lowercase();
    let apps: Vec<&AvailableApp> = s.available_apps.iter().filter(|a| ql.is_empty() || a.display_name.to_lowercase().contains(&ql) || a.exe_name.contains(&ql)).collect();
    let list = Rect::from_min_max(Pos2::new(r.left() + 1.0, y), r.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.set_clip_rect(list);
    egui::ScrollArea::vertical().id_salt("apps-list").auto_shrink([false, false]).show(&mut child, |ui| {
        let o = ui.max_rect().min;
        let lx = o.x + 8.0;
        let lw = list.width() - 16.0;
        let mut ly = o.y;
        let row_h = 7.0 + 13.0 * LH + 11.0 * LH + 7.0;
        for a in &apps {
            let rr = Rect::from_min_size(Pos2::new(lx, ly), Vec2::new(lw, row_h));
            app_item(app, ui, c, a, rr);
            ly += row_h + 2.0;
        }
        let p = ui.painter();
        if s.available_apps.is_empty() {
            ly += 16.0;
            ly += w::paragraph(p, Pos2::new(lx + 8.0, ly), lw - 16.0, "Apps appear here when they open an audio stream in Windows. Start playing something and it will show up.", 12.0, c.text_3);
        } else if apps.is_empty() {
            ly += 8.0;
            w::line(p, Pos2::new(lx + 8.0, ly), 16.8, "No matches.", w::sans(12.0), c.text_3);
            ly += 16.8;
        }
        ui.allocate_rect(Rect::from_min_max(o, Pos2::new(o.x + list.width() - 12.0, ly + 12.0)), Sense::hover());
    });
}

fn app_item(app: &mut App, ui: &Ui, c: &Palette, a: &AvailableApp, r: Rect) {
    let p = ui.painter().clone();
    if ui.rect_contains_pointer(r) {
        p.rect_filled(r, 6, c.surface_3);
    }
    let ir = Rect::from_min_size(Pos2::new(r.left() + 8.0, r.center().y - 15.0), Vec2::splat(30.0));
    strip_icon(app, ui, c, ir, "app", Some(&a.icon_key), None);
    let br = Rect::from_min_size(Pos2::new(r.right() - 8.0 - 24.0, r.center().y - 12.0), Vec2::splat(24.0));
    let tx = ir.right() + 9.0;
    let tw = br.left() - 9.0 - tx;
    let nm = w::ellipsize(&p, &a.display_name, &semibold(13.0), tw);
    w::line(&p, Pos2::new(tx, r.top() + 7.0), 18.2, &nm, semibold(13.0), c.text);
    let playing = a.state == "active";
    let my = r.top() + 7.0 + 18.2;
    w::dot(&p, c, Pos2::new(tx + 3.0, my + 7.7), if playing { Tone::Ok } else { Tone::Plain }, 6.0);
    let meta = format!("{} · {}", if playing { "Playing" } else { "Idle" }, a.devices.first().cloned().unwrap_or_default());
    let mt = w::ellipsize(&p, &meta, &w::sans(11.0), tw - 11.0);
    w::line(&p, Pos2::new(tx + 11.0, my), 15.4, &mt, w::sans(11.0), c.text_3);
    if Btn::new("").small().icon("plus", 14.0).show(ui, c, br, Id::new(("add-app", &a.exe_name))).on_hover_text(format!("Add {} to the mixer", a.display_name)).clicked() {
        app.send("createChannel", json!({ "type": "app", "exeName": a.exe_name, "name": a.display_name }));
    }
}

// --- dialogs ----------------------------------------------------------------------------------------

pub fn new_group_prompt(channel: Option<String>) -> Modal {
    Modal::Prompt {
        title: "New group".into(),
        label: "Group name".into(),
        text: "Games".into(),
        submit: "Create".into(),
        on_submit: Box::new(move |a, name| {
            let ids: Vec<String> = channel.clone().into_iter().collect();
            a.send("createGroup", json!({ "name": name, "channelIds": ids }));
        }),
    }
}

/// Draws a dialog other than Close/Exit; returns whether it stays open, and the modal back.
pub fn dialog(app: &mut App, ui: &mut Ui, c: &Palette, screen: Rect, m: Modal) -> (bool, Option<Modal>) {
    match m {
        Modal::Prompt { title, label, mut text, submit, on_submit } => {
            let p = ui.painter().clone();
            let h = 2.0 + 18.0 + 30.0 + 10.0 + 12.0 * LH + 8.0 + 32.0 + 18.0 + 30.0 + 18.0;
            let r = w::modal_frame(&p, c, screen, 560.0, h);
            let (y, x) = modal_head(ui, c, r, &title);
            let y = y + 10.0;
            w::line(&p, Pos2::new(r.left() + 21.0, y), 12.0 * LH, &label, w::sans(12.0), c.text_2);
            let id = Id::new(("prompt", &title));
            let ir = Rect::from_min_size(Pos2::new(r.left() + 21.0, y + 12.0 * LH + 8.0), Vec2::new(r.width() - 42.0, 32.0));
            let resp = w::text_input(ui, c, ir, id, &mut text, "", false, w::sans(13.0), false);
            if ui.ctx().memory(|mm| mm.focused().is_none()) {
                resp.request_focus();
            }
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let ok = !text.trim().is_empty();
            let pick = modal_actions(ui, c, r, &[Btn::new("Cancel"), Btn::new(&submit).kind(Kind::Primary).disabled(!ok)]);
            if (pick == Some(1) || enter) && ok {
                on_submit(app, text.trim().to_string());
                return (false, None);
            }
            if pick == Some(0) || x {
                return (false, None);
            }
            (true, Some(Modal::Prompt { title, label, text, submit, on_submit }))
        }
        Modal::Confirm { title, text, confirm, on_confirm } => {
            let p = ui.painter().clone();
            let inner = 560.0_f32.min(screen.width() - 32.0) - 42.0;
            let th = w::paragraph_height(&p, inner, &text, 13.0);
            let h = 2.0 + 18.0 + 30.0 + 13.0 + th + 13.0 + 18.0 + 30.0 + 18.0;
            let r = w::modal_frame(&p, c, screen, 560.0, h);
            let (y, x) = modal_head(ui, c, r, &title);
            w::paragraph(&p, Pos2::new(r.left() + 21.0, y + 13.0), inner, &text, 13.0, c.text);
            match modal_actions(ui, c, r, &[Btn::new("Cancel"), Btn::new(&confirm).kind(Kind::DangerSolid)]) {
                Some(1) => {
                    on_confirm(app);
                    (false, None)
                }
                Some(0) => (false, None),
                _ => (!x, Some(Modal::Confirm { title, text, confirm, on_confirm })),
            }
        }
        Modal::MatchRules { id, mut names, mut path } => {
            let s = app.state.clone();
            let name = s.as_ref().and_then(|s| s.profile.channels.iter().find(|ch| ch.id == id)).map(|ch| ch.name.clone()).unwrap_or_default();
            let p = ui.painter().clone();
            let inner = 560.0_f32.min(screen.width() - 32.0) - 42.0;
            let intro = "This channel controls every Windows audio session whose executable matches. Apps that use several processes (browsers, Discord) are covered automatically. When the app restarts, the channel reconnects by these rules.";
            let ih = w::paragraph_height(&p, inner, intro, 12.0);
            let field = 12.0 * LH + 8.0 + 32.0;
            let h = 2.0 + 18.0 + 30.0 + 12.0 + ih + 12.0 + field + 10.0 + field + 18.0 + 30.0 + 18.0;
            let r = w::modal_frame(&p, c, screen, 560.0, h);
            let (mut y, x) = modal_head(ui, c, r, &format!("Matching rules — {name}"));
            let left = r.left() + 21.0;
            y += 12.0;
            y += w::paragraph(&p, Pos2::new(left, y), inner, intro, 12.0, c.text_2) + 12.0;
            w::line(&p, Pos2::new(left, y), 12.0 * LH, "Executable names (comma separated)", w::sans(12.0), c.text_2);
            w::text_input(ui, c, Rect::from_min_size(Pos2::new(left, y + 12.0 * LH + 8.0), Vec2::new(inner, 32.0)), Id::new("rules-names"), &mut names, "discord.exe", false, w::sans(13.0), false);
            y += field + 10.0;
            w::line(&p, Pos2::new(left, y), 12.0 * LH, "Only if the path contains (optional)", w::sans(12.0), c.text_2);
            w::text_input(ui, c, Rect::from_min_size(Pos2::new(left, y + 12.0 * LH + 8.0), Vec2::new(inner, 32.0)), Id::new("rules-path"), &mut path, "e.g. DiscordPTB", false, w::sans(13.0), false);
            match modal_actions(ui, c, r, &[Btn::new("Cancel"), Btn::new("Save").kind(Kind::Primary)]) {
                Some(1) => {
                    let exe: Vec<String> = names.split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect();
                    app.send("updateChannel", json!({ "id": id, "exeNames": exe, "pathContains": path }));
                    (false, None)
                }
                Some(0) => (false, None),
                _ => (!x, Some(Modal::MatchRules { id, names, path })),
            }
        }
        Modal::AddChannel => add_channel(app, ui, c, screen),
        Modal::Effects { target, id } => effects(app, ui, c, screen, target, id),
        other => (false, Some(other)),
    }
}

fn add_channel(app: &mut App, ui: &mut Ui, c: &Palette, screen: Rect) -> (bool, Option<Modal>) {
    let Some(s) = app.state.clone() else { return (false, None) };
    let p = ui.painter().clone();
    let width = 820.0_f32.min(screen.width() - 32.0);
    let inner = width - 42.0;
    // .grid2: auto-fit columns of at least 340px, 12px gaps
    let cols = (((inner + 12.0) / (340.0 + 12.0)).floor() as usize).max(1);
    let col_w = (inner - 12.0 * (cols - 1) as f32) / cols as f32;
    let captures: Vec<_> = s.devices.iter().filter(|d| d.active_capture()).collect();
    let renders: Vec<_> = s.devices.iter().filter(|d| d.active_render()).collect();
    let used: std::collections::HashSet<&str> = s.profile.channels.iter().map(|ch| ch.device_id.as_str()).collect();
    let main_dev = s.profile.main_bus().map(|b| b.device_id.clone()).unwrap_or_default();
    let card_text = |t: &str| w::paragraph_height(&p, col_w - 34.0, t, 12.0);
    let t1 = "Captured by the engine (managed audio): volume, effects and routing to any bus.";
    let t2 = "Records what plays on an output (loopback). Ideal for virtual cables: set an app's output to the cable in Windows, then capture the cable here. A device cannot be captured and played back into itself.";
    let t3 = "A generated sine wave for checking routing and levels. Starts at a low level.";
    let row = 9.0 + 24.0 + 9.0 + 1.0;
    let card_h = |text: &str, rows: usize| 2.0 + 14.0 + 20.0 + 10.0 + 12.0 + card_text(text) + 12.0 + rows as f32 * row + 14.0;
    let heights = [card_h(t1, captures.len().max(1)), card_h(t2, renders.len()), 2.0 + 14.0 + 20.0 + 10.0 + 12.0 + card_text(t3) + 12.0 + 24.0 + 14.0];
    let intro = "New channels are routed to the Main bus. Applications are added from the Available Apps panel.";
    let mut grid_h = 0.0;
    for r in 0..3usize.div_ceil(cols) {
        // each card after the first carries the 12px `.card + .card` margin
        grid_h += (r * cols..((r + 1) * cols).min(3)).map(|i| heights[i] + if i > 0 { 12.0 } else { 0.0 }).fold(0.0, f32::max) + 12.0;
    }
    let h = 2.0 + 18.0 + 30.0 + w::paragraph_height(&p, inner, intro, 12.0) + 12.0 + grid_h - 12.0 + 18.0;
    let r = w::modal_frame(&p, c, screen, 820.0, h);
    let (mut y, x) = modal_head(ui, c, r, "Add channel");
    let left = r.left() + 21.0;
    // the dialog scrolls when the screen is short
    let body = Rect::from_min_max(Pos2::new(r.left() + 1.0, y), Pos2::new(r.right() - 1.0, r.bottom() - 1.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    child.set_clip_rect(body);
    let mut close = x;
    egui::ScrollArea::vertical().id_salt("add-channel").auto_shrink([false, false]).show(&mut child, |ui| {
        let p = ui.painter().clone();
        y = ui.max_rect().top();
        y += w::paragraph(&p, Pos2::new(left, y), inner, intro, 12.0, c.text_2) + 12.0;
        // `.card + .card { margin-top: 12px }` applies in the grid: every card after the first is
        // pushed down 12px; a row is as tall as its tallest card plus margin, and every card
        // stretches to the row's bottom
        let margin = |i: usize| if i > 0 { 12.0 } else { 0.0 };
        let row_h: Vec<f32> = (0..3usize.div_ceil(cols)).map(|r| (r * cols..((r + 1) * cols).min(3)).map(|i| heights[i] + margin(i)).fold(0.0, f32::max)).collect();
        let mut rects = Vec::new();
        for i in 0..3 {
            let (col, line) = (i % cols, i / cols);
            let ly = y + row_h[..line].iter().map(|h| h + 12.0).sum::<f32>();
            rects.push(Rect::from_min_size(Pos2::new(left + col as f32 * (col_w + 12.0), ly + margin(i)), Vec2::new(col_w, row_h[line] - margin(i))));
        }
        let mut add: Option<Value> = None;
        let card_head = |p: &egui::Painter, r: Rect, icon: &str, title: &str, text: &str| -> f32 {
            w::card(p, c, r);
            let x = r.left() + 17.0;
            icons::paint(p, Pos2::new(x + 7.0, r.top() + 15.0 + 10.0), 14.0, icon, c.text);
            w::line(p, Pos2::new(x + 14.0 + 4.0, r.top() + 15.0), 20.0, title, semibold(14.0), c.text);
            let mut yy = r.top() + 15.0 + 20.0 + 10.0 + 12.0;
            yy += w::paragraph(p, Pos2::new(x, yy), r.width() - 34.0, text, 12.0, c.text_2) + 12.0;
            yy
        };
        // inputs
        let mut yy = card_head(&p, rects[0], "mic", "Microphone or input device", t1);
        for (i, d) in captures.iter().enumerate() {
            let rr = Rect::from_min_size(Pos2::new(rects[0].left() + 17.0, yy), Vec2::new(col_w - 34.0, row));
            if i > 0 {
                p.rect_filled(Rect::from_min_size(rr.min, Vec2::new(rr.width(), 1.0)), 0, c.border);
            }
            let is_used = used.contains(d.id.as_str());
            if device_row(ui, c, rr, &d.name, d.likely_virtual, if is_used { "Added" } else { "Add" }, is_used, ("in", &d.id)) {
                add = Some(json!({ "type": "hardwareInput", "deviceId": d.id }));
            }
            yy += row;
        }
        if captures.is_empty() {
            w::line(&p, Pos2::new(rects[0].left() + 17.0, yy), 18.2, "No recording devices found.", w::sans(13.0), c.text_3);
        }
        let mut yy = card_head(&p, rects[1], "loop", "Capture a playback device", t2);
        for (i, d) in renders.iter().enumerate() {
            let rr = Rect::from_min_size(Pos2::new(rects[1].left() + 17.0, yy), Vec2::new(col_w - 34.0, row));
            if i > 0 {
                p.rect_filled(Rect::from_min_size(rr.min, Vec2::new(rr.width(), 1.0)), 0, c.border);
            }
            let dis = used.contains(d.id.as_str()) || main_dev == d.id;
            if device_row(ui, c, rr, &d.name, d.likely_virtual, "Add", dis, ("out", &d.id)) {
                add = Some(json!({ "type": "endpointLoopback", "deviceId": d.id }));
            }
            yy += row;
        }
        let yy = card_head(&p, rects[2], "tone", "Test tone", t3);
        let b1 = Btn::new("440 Hz").small();
        let w1 = b1.width(&p);
        if b1.show(ui, c, Rect::from_min_size(Pos2::new(rects[2].left() + 17.0, yy), Vec2::new(w1, 24.0)), Id::new("tone-440")).clicked() {
            add = Some(json!({ "type": "testTone", "toneHz": 440 }));
        }
        let b2 = Btn::new("1 kHz").small();
        if b2.show(ui, c, Rect::from_min_size(Pos2::new(rects[2].left() + 17.0 + w1 + 10.0, yy), Vec2::new(b2.width(&p), 24.0)), Id::new("tone-1k")).clicked() {
            add = Some(json!({ "type": "testTone", "toneHz": 1000 }));
        }
        if let Some(a) = add {
            app.send("createChannel", a);
            close = true;
        }
        let bottom = rects.iter().map(|r| r.bottom()).fold(0.0, f32::max);
        ui.allocate_rect(Rect::from_min_max(ui.max_rect().min, Pos2::new(ui.max_rect().right() - 12.0, bottom + 18.0)), Sense::hover());
    });
    if close {
        (false, None)
    } else {
        (true, Some(Modal::AddChannel))
    }
}

/// `.list-row` with a name, an optional "virtual" badge and a small button; true when clicked.
fn device_row(ui: &Ui, c: &Palette, r: Rect, name: &str, virt: bool, label: &str, disabled: bool, id: (&str, &str)) -> bool {
    let p = ui.painter();
    let b = Btn::new(label).small().disabled(disabled);
    let bw = b.width(p);
    let br = Rect::from_min_size(Pos2::new(r.right() - 4.0 - bw, r.center().y - 12.0), Vec2::new(bw, 24.0));
    let mut right = br.left() - 10.0;
    if virt {
        let vw = w::badge_width(p, "virtual", false);
        w::badge(p, c, right - vw, r.center().y, "virtual", Tone::Plain, None);
        right -= vw + 10.0;
    }
    let n = w::ellipsize(p, name, &w::sans(13.0), right - r.left() - 4.0);
    w::line(p, Pos2::new(r.left() + 4.0, r.top()), r.height(), &n, w::sans(13.0), c.text);
    b.show(ui, c, br, Id::new(("devrow", id.0, id.1))).clicked()
}

fn effect_title(t: &str) -> &str {
    match t {
        "gain" => "Input gain",
        "eq" => "3-band EQ",
        "gate" => "Noise gate",
        "compressor" => "Compressor",
        "limiter" => "Limiter",
        other => other,
    }
}

fn param_label(n: &str) -> &str {
    match n {
        "gainDb" => "Gain",
        "lowFreq" => "Low freq",
        "lowGainDb" => "Low gain",
        "midFreq" => "Mid freq",
        "midGainDb" => "Mid gain",
        "midQ" => "Mid Q",
        "highFreq" => "High freq",
        "highGainDb" => "High gain",
        "thresholdDb" => "Threshold",
        "rangeDb" => "Range",
        "attackMs" => "Attack",
        "holdMs" => "Hold",
        "releaseMs" => "Release",
        "ratio" => "Ratio",
        "kneeDb" => "Knee",
        "makeupDb" => "Makeup",
        "ceilingDb" => "Ceiling",
        other => other,
    }
}

/// The engine's effect types and their parameters (`getEffectTypes`), fetched once.
fn effect_types(app: &App) -> Option<Value> {
    use std::sync::{Mutex, OnceLock};
    static TYPES: OnceLock<Mutex<Option<Value>>> = OnceLock::new();
    let cell = TYPES.get_or_init(|| Mutex::new(None));
    let have = cell.lock().unwrap().clone();
    if have.is_none() {
        static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !ASKED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            app.engine.send_with(
                "getEffectTypes",
                json!({}),
                true,
                Some(Box::new(move |r| {
                    if let Ok(v) = r {
                        *TYPES.get().unwrap().lock().unwrap() = Some(v);
                    } else {
                        ASKED.store(false, std::sync::atomic::Ordering::SeqCst);
                    }
                })),
            );
        }
    }
    have
}

fn effects(app: &mut App, ui: &mut Ui, c: &Palette, screen: Rect, target: String, id: String) -> (bool, Option<Modal>) {
    let Some(s) = app.state.clone() else { return (false, None) };
    let (name, list) = if target == "channel" {
        match s.profile.channels.iter().find(|ch| ch.id == id) {
            Some(ch) => (ch.name.clone(), ch.effects.clone()),
            None => return (false, None),
        }
    } else {
        match s.profile.buses.iter().find(|b| b.id == id) {
            Some(b) => (b.name.clone(), b.effects.clone()),
            None => return (false, None),
        }
    };
    let types = effect_types(app).unwrap_or(json!([]));
    let types = types.as_array().cloned().unwrap_or_default();
    let spec = |t: &str| types.iter().find(|x| x.get("type").and_then(Value::as_str) == Some(t)).and_then(|x| x.get("params")).and_then(Value::as_array).cloned().unwrap_or_default();
    let p = ui.painter().clone();
    let width = 820.0_f32.min(screen.width() - 32.0);
    let inner = width - 42.0;
    let intro = format!("Effects run in the dB-Deck engine on this {target}'s audio, in order from top to bottom.");
    let param_h = 13.0 * LH + 6.0;
    let mut h = 2.0 + 18.0 + 30.0 + w::paragraph_height(&p, inner, &intro, 12.0) + 12.0;
    if list.is_empty() {
        h += 2.0 + 20.0 + 13.0 * LH;
    }
    for (i, e) in list.iter().enumerate() {
        h += 2.0 + 20.0 + 24.0 + 6.0 + spec(&e.kind).len() as f32 * param_h + if i > 0 { 8.0 } else { 0.0 };
    }
    h += 14.0 + 24.0 + 18.0;
    let r = w::modal_frame(&p, c, screen, 820.0, h);
    let (y0, x) = modal_head(ui, c, r, &format!("Effects — {name}"));
    let left = r.left() + 21.0;
    let body = Rect::from_min_max(Pos2::new(r.left() + 1.0, y0), Pos2::new(r.right() - 1.0, r.bottom() - 1.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    child.set_clip_rect(body);
    egui::ScrollArea::vertical().id_salt("fx").auto_shrink([false, false]).show(&mut child, |ui| {
        let p = ui.painter().clone();
        let mut y = ui.max_rect().top();
        y += w::paragraph(&p, Pos2::new(left, y), inner, &intro, 12.0, c.text_2) + 12.0;
        if list.is_empty() {
            let nr = Rect::from_min_size(Pos2::new(left, y), Vec2::new(inner, 2.0 + 20.0 + 13.0 * LH));
            w::notice_box(&p, c, nr, Tone::Plain);
            w::line(&p, Pos2::new(nr.left() + 13.0, nr.top() + 11.0), 13.0 * LH, "No effects yet. Add one below.", w::sans(13.0), c.text_2);
            y = nr.bottom();
        }
        let base = |extra: Value| {
            let mut v = json!({ "target": target, "id": id });
            for (k, val) in extra.as_object().unwrap() {
                v[k] = val.clone();
            }
            v
        };
        for (i, e) in list.iter().enumerate() {
            if i > 0 {
                y += 8.0;
            }
            let params = spec(&e.kind);
            let ch = 2.0 + 20.0 + 24.0 + 6.0 + params.len() as f32 * param_h;
            let cr = Rect::from_min_size(Pos2::new(left, y), Vec2::new(inner, ch));
            p.rect(cr, 10, c.surface_1, Stroke::new(1.0_f32, c.border), StrokeKind::Inside);
            let cx = cr.left() + 13.0;
            let cw = cr.width() - 26.0;
            let ry = cr.top() + 11.0;
            w::line(&p, Pos2::new(cx, ry), 24.0, effect_title(&e.kind), semibold(13.0), c.text);
            // right to left: remove, down, up, on/bypassed
            let mut bx = cx + cw;
            let rm = Btn::new("").kind(Kind::Ghost).small().icon("close", 14.0);
            let rm = Btn { danger_text: true, ..rm };
            if rm.show(ui, c, Rect::from_min_size(Pos2::new(bx - 24.0, ry), Vec2::splat(24.0)), Id::new(("fx-rm", &e.id))).on_hover_text("Remove").clicked() {
                app.send("removeEffect", base(json!({ "effectId": e.id })));
            }
            bx -= 24.0 + 10.0;
            for (label, idx, dis) in [("↓", i + 1, i + 1 == list.len()), ("↑", i.wrapping_sub(1), i == 0)] {
                let b = Btn::new(label).kind(Kind::Ghost).small().disabled(dis);
                let bw = b.width(&p);
                if b.show(ui, c, Rect::from_min_size(Pos2::new(bx - bw, ry), Vec2::new(bw, 24.0)), Id::new(("fx-mv", &e.id, label))).clicked() {
                    app.send("moveEffect", base(json!({ "effectId": e.id, "index": idx })));
                }
                bx -= bw + 10.0;
            }
            let tb = Btn::new(if e.enabled { "On" } else { "Bypassed" }).kind(if e.enabled { Kind::ToggleOn } else { Kind::Normal }).small();
            let tw = tb.width(&p);
            if tb.show(ui, c, Rect::from_min_size(Pos2::new(bx - tw, ry), Vec2::new(tw, 24.0)), Id::new(("fx-on", &e.id))).clicked() {
                app.send("updateEffect", base(json!({ "effectId": e.id, "enabled": !e.enabled })));
            }
            let mut py = ry + 24.0 + 6.0;
            for ps in &params {
                let pname = ps.get("name").and_then(Value::as_str).unwrap_or("");
                let min = ps.get("min").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let max = ps.get("max").and_then(Value::as_f64).unwrap_or(1.0) as f32;
                let def = ps.get("default").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let unit = ps.get("unit").and_then(Value::as_str).unwrap_or("");
                let v = e.params.get(pname).map(|v| *v as f32).unwrap_or(def);
                let step = if max - min > 100.0 { 1.0 } else if max - min > 10.0 { 0.1 } else { 0.01 };
                let row = Rect::from_min_size(Pos2::new(cx, py + 3.0), Vec2::new(cw, 13.0 * LH));
                // grid: 110px label, slider, 70px value, 10px gaps
                w::line(&p, row.min, row.height(), param_label(pname), w::sans(12.0), c.text_2);
                let key = format!("fx:{}:{}", e.id, pname);
                let shown = app.drag.as_ref().filter(|d| d.key == key).map_or(v, |d| d.value);
                let sr = Rect::from_min_max(Pos2::new(row.left() + 120.0, row.top()), Pos2::new(row.right() - 80.0, row.bottom()));
                let (resp, nv) = w::hslider(ui, c, sr, Id::new(("fx-param", &key)), shown, min, max, step, true);
                if resp.double_clicked() {
                    app.send("updateEffect", base(json!({ "effectId": e.id, "params": { pname: def } })));
                } else if let Some(nv) = nv {
                    app.drag = Some(Drag { key: key.clone(), value: nv, last_sent: Instant::now(), pending: false });
                    app.send_quiet("updateEffect", base(json!({ "effectId": e.id, "params": { pname: nv } })));
                }
                if (resp.drag_stopped() || resp.clicked()) && app.drag.as_ref().is_some_and(|d| d.key == key) {
                    app.drag = None;
                }
                let digits = if step < 1.0 { if step < 0.1 { 2 } else { 1 } } else { 0 };
                w::line(&p, Pos2::new(row.right() - 70.0, row.top()), row.height(), &format!("{:.*} {}", digits, shown, unit), w::mono(12.0), c.text);
                py += param_h;
            }
            y = cr.bottom();
        }
        y += 14.0;
        let aw = w::line(&p, Pos2::new(left, y), 24.0, "Add:", w::sans(12.0), c.text_2);
        let mut bx = left + aw + 10.0;
        for t in &types {
            let tname = t.get("type").and_then(Value::as_str).unwrap_or("");
            let b = Btn::new(effect_title(tname)).small().icon("plus", 12.0);
            let bw = b.width(&p);
            if bx + bw > left + inner {
                bx = left + aw + 10.0;
                y += 24.0 + 10.0;
            }
            if b.show(ui, c, Rect::from_min_size(Pos2::new(bx, y), Vec2::new(bw, 24.0)), Id::new(("fx-add", tname))).clicked() {
                app.send("addEffect", base(json!({ "type": tname })));
            }
            bx += bw + 10.0;
        }
        ui.allocate_rect(Rect::from_min_max(ui.max_rect().min, Pos2::new(ui.max_rect().right() - 12.0, y + 24.0 + 18.0)), Sense::hover());
    });
    (!x, Some(Modal::Effects { target, id }))
}
