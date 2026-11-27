//! Global hotkeys (`engine/hotkeys.ts`, `components/HotkeysEditor.tsx`): the bindings live in the
//! engine's settings; this registers them with Windows through `global-hotkey` (the library the
//! Tauri plugin wraps, so accelerators such as "Ctrl+Alt+KeyM" mean the same) and runs them from
//! its event handler, which fires on the UI thread even while the window is hidden in the tray.

use crate::app::App;
use crate::engine::Engine;
use crate::format::{step_fader_db, FADER_MAX};
use crate::model::{EngineState, Hotkey};
use crate::theme::Palette;
use crate::widgets::{self as w, Btn, Item, Kind, Tone};
use eframe::egui::{self, Id, Pos2, Rect, Vec2};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{Arc, Mutex};

pub const ACTIONS: [(&str, &str, Target); 7] = [
    ("toggleMute", "Toggle mute", Target::Strip),
    ("pushToMute", "Mute while held", Target::Strip),
    ("volumeUp", "Volume +1 dB", Target::Strip),
    ("volumeDown", "Volume −1 dB", Target::Strip),
    ("masterMute", "Mute all managed audio", Target::None),
    ("applyScene", "Apply scene", Target::Scene),
    ("loadProfile", "Load profile", Target::Profile),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Strip,
    Scene,
    Profile,
    None,
}

fn target_of(action: &str) -> Target {
    ACTIONS.iter().find(|a| a.0 == action).map_or(Target::None, |a| a.2)
}

/// The engine command a hotkey runs, or None when there's nothing to do (or its target is gone).
pub fn command(s: &EngineState, k: &Hotkey, pressed: bool) -> Option<(&'static str, Value)> {
    match k.action.as_str() {
        "masterMute" => return pressed.then(|| ("setMasterMute", json!({ "mute": !s.engine.master_mute }))),
        "applyScene" => return (pressed && s.profile.scenes.iter().any(|x| x.id == k.target_id)).then(|| ("applyScene", json!({ "id": k.target_id }))),
        "loadProfile" => {
            return (pressed && k.target_id != s.active_profile_id && s.profiles.iter().any(|p| p.id == k.target_id)).then(|| ("loadProfile", json!({ "id": k.target_id })))
        }
        _ => {}
    }
    let (cmd, volume, mute, max) = if let Some(c) = s.profile.channels.iter().find(|c| c.id == k.target_id) {
        ("updateChannel", c.volume, c.mute, if c.can_boost() { FADER_MAX } else { 1.0 })
    } else if let Some(b) = s.profile.buses.iter().find(|b| b.id == k.target_id) {
        ("updateBus", b.volume, b.mute, FADER_MAX)
    } else {
        return None;
    };
    match k.action.as_str() {
        "pushToMute" => Some((cmd, json!({ "id": k.target_id, "mute": pressed }))),
        _ if !pressed => None,
        "toggleMute" => Some((cmd, json!({ "id": k.target_id, "mute": !mute }))),
        "volumeUp" | "volumeDown" => {
            let v = step_fader_db(volume, if k.action == "volumeUp" { 1.0 } else { -1.0 }, max);
            Some((cmd, json!({ "id": k.target_id, "volume": (v * 1000.0).round() / 1000.0 })))
        }
        _ => None,
    }
}

/// "Ctrl+Alt+KeyM" → "Ctrl + Alt + M".
pub fn format_accelerator(acc: &str) -> String {
    acc.split('+')
        .map(|p| {
            if let Some(k) = p.strip_prefix("Key").filter(|k| k.len() == 1) {
                k.to_string()
            } else if let Some(d) = p.strip_prefix("Digit") {
                d.to_string()
            } else if let Some(n) = p.strip_prefix("Numpad") {
                format!("Num {n}")
            } else if let Some(a) = p.strip_prefix("Arrow") {
                a.to_string()
            } else {
                p.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

/// The accelerator for a key press, or None while it isn't a valid global hotkey (it needs a
/// modifier, unless it is an F-key).
pub fn accelerator(key: egui::Key, m: egui::Modifiers) -> Option<String> {
    use egui::Key as K;
    let name = key.name();
    let code = match key {
        K::Num0 | K::Num1 | K::Num2 | K::Num3 | K::Num4 | K::Num5 | K::Num6 | K::Num7 | K::Num8 | K::Num9 => format!("Digit{}", &name[name.len() - 1..]),
        K::ArrowUp => "ArrowUp".into(),
        K::ArrowDown => "ArrowDown".into(),
        K::ArrowLeft => "ArrowLeft".into(),
        K::ArrowRight => "ArrowRight".into(),
        K::Space => "Space".into(),
        K::Enter => "Enter".into(),
        K::Tab => "Tab".into(),
        K::Backspace => "Backspace".into(),
        K::Delete => "Delete".into(),
        K::Insert => "Insert".into(),
        K::Home => "Home".into(),
        K::End => "End".into(),
        K::PageUp => "PageUp".into(),
        K::PageDown => "PageDown".into(),
        K::Minus => "Minus".into(),
        K::Equals | K::Plus => "Equal".into(),
        K::Comma => "Comma".into(),
        K::Period => "Period".into(),
        K::Semicolon => "Semicolon".into(),
        K::Slash => "Slash".into(),
        K::Backslash => "Backslash".into(),
        K::OpenBracket => "BracketLeft".into(),
        K::CloseBracket => "BracketRight".into(),
        K::Backtick => "Backquote".into(),
        K::Quote => "Quote".into(),
        _ if name.len() == 1 && name.chars().all(|c| c.is_ascii_alphabetic()) => format!("Key{}", name.to_uppercase()),
        _ if name.starts_with('F') && name[1..].parse::<u32>().is_ok() => name.to_string(),
        _ => return None,
    };
    let mut parts: Vec<&str> = Vec::new();
    if m.ctrl {
        parts.push("Ctrl");
    }
    if m.alt {
        parts.push("Alt");
    }
    if m.shift {
        parts.push("Shift");
    }
    if m.mac_cmd {
        parts.push("Super");
    }
    let fkey = code.starts_with('F') && code[1..].parse::<u32>().is_ok();
    if parts.is_empty() && !fkey {
        return None;
    }
    Some(parts.into_iter().map(str::to_string).chain([code]).collect::<Vec<_>>().join("+"))
}

/// The registration: what Windows accepted, what it refused, and the bindings each id runs.
pub struct Hotkeys {
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
    signature: String,
    pub failed: Vec<String>,
    bound: Arc<Mutex<HashMap<u32, Vec<Hotkey>>>>,
}

impl Hotkeys {
    pub fn new(engine: Arc<Engine>) -> Hotkeys {
        let bound: Arc<Mutex<HashMap<u32, Vec<Hotkey>>>> = Arc::default();
        let b = bound.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            let Some(state) = engine.snapshot().0 else { return };
            let pressed = e.state == HotKeyState::Pressed;
            if let Some(keys) = b.lock().unwrap().get(&e.id) {
                for k in keys {
                    if let Some((cmd, args)) = command(&state, k, pressed) {
                        engine.send_quiet(cmd, args);
                    }
                }
            }
        }));
        Hotkeys { manager: GlobalHotKeyManager::new().ok(), registered: Vec::new(), signature: String::new(), failed: Vec::new(), bound }
    }

    /// Registers the bindings with Windows, replacing the earlier ones, when they changed.
    pub fn sync(&mut self, keys: &[Hotkey]) {
        let sig = format!("{keys:?}");
        if sig == self.signature {
            return;
        }
        self.signature = sig;
        let Some(m) = &self.manager else { return };
        let _ = m.unregister_all(&self.registered);
        self.registered.clear();
        self.failed.clear();
        let mut by_acc: Vec<(String, Vec<Hotkey>)> = Vec::new();
        for k in keys {
            match by_acc.iter_mut().find(|(a, _)| *a == k.accelerator) {
                Some((_, v)) => v.push(k.clone()),
                None => by_acc.push((k.accelerator.clone(), vec![k.clone()])),
            }
        }
        let mut bound = HashMap::new();
        for (acc, ks) in by_acc {
            match HotKey::from_str(&acc) {
                Ok(hk) if m.register(hk).is_ok() => {
                    bound.insert(hk.id(), ks);
                    self.registered.push(hk);
                }
                _ => self.failed.push(acc),
            }
        }
        *self.bound.lock().unwrap() = bound;
    }
}

/// The Settings card's list of bindings; returns the y below it.
#[allow(clippy::too_many_arguments)]
pub fn editor(app: &mut App, ui: &mut egui::Ui, c: &Palette, s: &EngineState, x: f32, mut y: f32, width: f32) -> f32 {
    let p = ui.painter().clone();
    let keys = s.settings.hotkeys.clone();
    let failed = app.hotkeys.as_ref().map(|h| h.failed.clone()).unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let mut dups = std::collections::HashSet::new();
    for k in &keys {
        let a = k.accelerator.to_lowercase();
        if !seen.insert(a.clone()) {
            dups.insert(a);
        }
    }
    let strips: Vec<(String, String)> = s.profile.channels.iter().map(|c| (c.id.clone(), c.name.clone())).chain(s.profile.buses.iter().map(|b| (b.id.clone(), format!("{} (bus)", b.name)))).collect();
    let targets = |action: &str| -> Option<Vec<(String, String)>> {
        match target_of(action) {
            Target::Strip => Some(strips.clone()),
            Target::Scene => Some(s.profile.scenes.iter().map(|x| (x.id.clone(), x.name.clone())).collect()),
            Target::Profile => Some(s.profiles.iter().map(|x| (x.id.clone(), x.name.clone())).collect()),
            Target::None => None,
        }
    };
    // capture a key press for the binding being edited
    if let Some(idx) = app.hk_capture {
        let ev = ui.input(|i| i.events.iter().find_map(|e| if let egui::Event::Key { key, pressed: true, modifiers, .. } = e { Some((*key, *modifiers)) } else { None }));
        if let Some((key, m)) = ev {
            if key == egui::Key::Escape {
                app.hk_capture = None;
            } else if let Some(acc) = accelerator(key, m) {
                let mut next = keys.clone();
                if idx < 0 {
                    let action = if strips.is_empty() { "masterMute" } else { "toggleMute" };
                    let target = if action == "masterMute" { String::new() } else { strips[0].0.clone() };
                    next.push(Hotkey { accelerator: acc, action: action.into(), target_id: target });
                } else if let Some(k) = next.get_mut(idx as usize) {
                    k.accelerator = acc;
                }
                save(app, &next);
                app.hk_capture = None;
            }
        }
    }
    let key_button = |app: &mut App, ui: &egui::Ui, i: i64, acc: Option<&str>, x: f32, cy: f32| -> f32 {
        let capturing = app.hk_capture == Some(i);
        let label = if capturing {
            "Press keys…".to_string()
        } else {
            acc.map(format_accelerator).unwrap_or_else(|| "Set keys".into())
        };
        let mut b = Btn::new(&label).small();
        if capturing {
            b.kind = Kind::ToggleOn;
        }
        let bw = b.width(&p).max(120.0);
        let r = Rect::from_min_size(Pos2::new(x, cy - 12.0), Vec2::new(bw, 24.0));
        if b.show(ui, c, r, Id::new(("hk-key", i))).on_hover_text("Click, then press the key combination").clicked() {
            app.hk_capture = Some(i);
        }
        bw
    };
    for (i, k) in keys.iter().enumerate() {
        if i > 0 {
            p.rect_filled(Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, 1.0)), 0, c.border);
            y += 1.0;
        }
        let rh = 9.0 * 2.0 + 32.8;
        let cy = y + rh / 2.0;
        let mut cx = x + 4.0;
        cx += key_button(app, ui, i as i64, Some(&k.accelerator), cx, cy) + 8.0;
        // action select (max 200)
        let label = ACTIONS.iter().find(|a| a.0 == k.action).map_or(k.action.as_str(), |a| a.1);
        let aw = (ACTIONS.iter().map(|a| w::width(&p, a.1, &w::sans(13.0))).fold(0.0, f32::max) + w::SELECT_EXTRA).min(200.0);
        let ar = Rect::from_min_size(Pos2::new(cx, cy - 16.4), Vec2::new(aw, 32.8));
        if w::select(ui, c, ar, Id::new(("hk-action", i)), label, true).clicked() {
            let items = ACTIONS
                .iter()
                .map(|(a0, l, _)| {
                    let on = k.action == *a0;
                    let (a, idx, cur_target) = (a0.to_string(), i, k.target_id.clone());
                    let ts = targets(&a);
                    Item::button(*l, move |app: &mut App| {
                        let Some(s) = app.state.clone() else { return };
                        let mut next = s.settings.hotkeys.clone();
                        let target = match &ts {
                            None => String::new(),
                            Some(list) if list.iter().any(|t| t.0 == cur_target) => cur_target.clone(),
                            Some(list) => list.first().map(|t| t.0.clone()).unwrap_or_default(),
                        };
                        if let Some(k) = next.get_mut(idx) {
                            k.action = a.clone();
                            k.target_id = target;
                        }
                        save(app, &next);
                    })
                    .checked(on)
                })
                .collect();
            app.menu = Some(w::Menu { pos: Pos2::new(ar.left(), ar.bottom() + 2.0), min_width: aw, items, opened_frame: app.frame });
        }
        cx += aw + 8.0;
        let ts = targets(&k.action);
        if let Some(list) = &ts {
            let cur = list.iter().find(|t| t.0 == k.target_id).map(|t| t.1.clone()).unwrap_or_else(|| "(missing)".into());
            let tw = (list.iter().map(|t| w::width(&p, &t.1, &w::sans(13.0))).fold(w::width(&p, &cur, &w::sans(13.0)), f32::max) + w::SELECT_EXTRA).min(200.0);
            let tr = Rect::from_min_size(Pos2::new(cx, cy - 16.4), Vec2::new(tw, 32.8));
            if w::select(ui, c, tr, Id::new(("hk-target", i)), &cur, true).clicked() {
                let items = list
                    .iter()
                    .map(|(id, name)| {
                        let (id2, idx) = (id.clone(), i);
                        Item::button(name, move |app: &mut App| {
                            let Some(s) = app.state.clone() else { return };
                            let mut next = s.settings.hotkeys.clone();
                            if let Some(k) = next.get_mut(idx) {
                                k.target_id = id2.clone();
                            }
                            save(app, &next);
                        })
                        .checked(*id == k.target_id)
                    })
                    .collect();
                app.menu = Some(w::Menu { pos: Pos2::new(tr.left(), tr.bottom() + 2.0), min_width: tw, items, opened_frame: app.frame });
            }
            cx += tw + 8.0;
        }
        let problem = if failed.contains(&k.accelerator) {
            "Another app already uses this combination."
        } else if dups.contains(&k.accelerator.to_lowercase()) {
            "Used more than once; all its actions run."
        } else if ts.as_ref().is_some_and(|l| !l.iter().any(|t| t.0 == k.target_id)) {
            "Its target no longer exists."
        } else {
            ""
        };
        if !problem.is_empty() {
            w::badge(&p, c, cx, cy, problem, Tone::Warn, Some("warn"));
        }
        let rr = Rect::from_min_size(Pos2::new(x + width - 4.0 - 24.0, cy - 12.0), Vec2::splat(24.0));
        if Btn::new("").kind(Kind::Ghost).small().icon("close", 14.0).show(ui, c, rr, Id::new(("hk-rm", i))).on_hover_text("Remove").clicked() {
            let next: Vec<Hotkey> = keys.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, k)| k.clone()).collect();
            save(app, &next);
        }
        y += rh;
    }
    if !keys.is_empty() {
        p.rect_filled(Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, 1.0)), 0, c.border);
        y += 1.0;
    }
    let rh = 9.0 * 2.0 + 24.0;
    let cy = y + rh / 2.0;
    if app.hk_capture == Some(-1) {
        key_button(app, ui, -1, None, x + 4.0, cy);
    } else {
        let b = Btn::new("Add hotkey").small().icon("plus", 12.0);
        let bw = b.width(&p);
        if b.show(ui, c, Rect::from_min_size(Pos2::new(x + 4.0, cy - 12.0), Vec2::new(bw, 24.0)), Id::new("hk-add")).clicked() {
            app.hk_capture = Some(-1);
        }
    }
    y + rh
}

fn save(app: &App, keys: &[Hotkey]) {
    let list: Vec<Value> = keys.iter().map(|k| json!({ "accelerator": k.accelerator, "action": k.action, "targetId": k.target_id })).collect();
    app.send("updateSettings", json!({ "hotkeys": list }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accelerators_match_the_web_ui() {
        let m = egui::Modifiers { ctrl: true, alt: true, ..Default::default() };
        assert_eq!(accelerator(egui::Key::M, m).as_deref(), Some("Ctrl+Alt+KeyM"));
        assert_eq!(accelerator(egui::Key::M, egui::Modifiers::NONE), None);
        assert_eq!(accelerator(egui::Key::F9, egui::Modifiers::NONE).as_deref(), Some("F9"));
        assert_eq!(format_accelerator("Ctrl+Alt+KeyM"), "Ctrl + Alt + M");
        assert_eq!(format_accelerator("Shift+Digit1"), "Shift + 1");
        assert!(HotKey::from_str("Ctrl+Alt+KeyM").is_ok());
    }
}
