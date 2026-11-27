//! The tray icon and its menu, as the Tauri shell builds them (`src-tauri/src/lib.rs`): Open,
//! Mute All Managed Audio, Select Profile, the Main output's status, Settings, Exit dB-Deck.
//! Left-click opens the window.

use crate::engine::Engine;
use crate::model::EngineState;
use eframe::egui;
use serde_json::json;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub enum Event {
    Open,
    Settings,
    Exit,
    MuteAll,
    Profile(String),
}

pub struct Tray {
    icon: TrayIcon,
    signature: String,
    events: Arc<Mutex<Vec<Event>>>,
}

fn build_menu(state: Option<&EngineState>) -> Menu {
    let master_mute = state.is_some_and(|s| s.engine.master_mute);
    let main_status = state.and_then(|s| {
        let main = s.profile.main_bus()?;
        let rt = s.runtime.buses.get(&main.id)?;
        let name = &rt.active_device_name;
        Some(match rt.status.as_str() {
            "connected" => format!("Main: {name}"),
            "fallback" => format!("Main (fallback): {name}"),
            "no-destination" => "Main: no output selected".to_string(),
            _ => format!("Main: {name} — disconnected"),
        })
    });
    let menu = Menu::new();
    let profiles = Submenu::with_id("profiles", "Select Profile", true);
    if let Some(s) = state {
        for p in &s.profiles {
            let _ = profiles.append(&CheckMenuItem::with_id(format!("profile:{}", p.id), &p.name, true, p.id == s.active_profile_id, None));
        }
    }
    let _ = menu.append_items(&[
        &MenuItem::with_id("open", "Open dB-Deck", true, None),
        &PredefinedMenuItem::separator(),
        &CheckMenuItem::with_id("mute_all", "Mute All Managed Audio", true, master_mute, None),
        &profiles,
        &MenuItem::with_id("main_status", main_status.unwrap_or_else(|| "Audio engine not connected".into()), false, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id("settings", "Settings", true, None),
        &MenuItem::with_id("exit", "Exit dB-Deck", true, None),
    ]);
    menu
}

impl Tray {
    /// The handlers run on the UI thread as Windows delivers the clicks, even while the window is
    /// hidden (then it gets no frames): they show the window or send the command right away, and
    /// queue the rest for the next frame.
    pub fn new(engine: Arc<Engine>, ctx: egui::Context, hwnd: isize) -> Option<Tray> {
        let events: Arc<Mutex<Vec<Event>>> = Arc::default();
        let show = {
            let engine = engine.clone();
            let ctx = ctx.clone();
            move || {
                crate::app::show_window(hwnd, true);
                engine.visible.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            }
        };
        {
            let show = show.clone();
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    show();
                }
            }));
        }
        {
            let events = events.clone();
            MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
                let id = e.id().0.as_str();
                match id {
                    "open" => show(),
                    "settings" | "exit" => {
                        events.lock().unwrap().push(if id == "exit" { Event::Exit } else { Event::Settings });
                        show();
                    }
                    "mute_all" => {
                        let muted = engine.snapshot().0.is_some_and(|s| s.engine.master_mute);
                        engine.send("setMasterMute", json!({ "mute": !muted }));
                    }
                    other => {
                        if let Some(p) = other.strip_prefix("profile:") {
                            engine.send("loadProfile", json!({ "id": p }));
                        }
                    }
                }
            }));
        }
        let rgba = crate::icons::window_icon(32)?;
        let icon = tray_icon::Icon::from_rgba(rgba.rgba, rgba.width, rgba.height).ok()?;
        let tray = TrayIconBuilder::new()
            .with_tooltip("dB-Deck")
            .with_icon(icon)
            .with_menu(Box::new(build_menu(None)))
            .with_menu_on_left_click(false)
            .build()
            .ok()?;
        Some(Tray { icon: tray, signature: String::new(), events })
    }

    /// Rebuilds the menu only when something it shows changed.
    pub fn update(&mut self, s: &EngineState) {
        let mut buses: Vec<_> = s.runtime.buses.iter().map(|(k, v)| (k.clone(), v.status.clone(), v.active_device_name.clone())).collect();
        buses.sort();
        let sig = format!("{}|{:?}|{}|{:?}", s.engine.master_mute, s.profiles.iter().map(|p| (&p.id, &p.name)).collect::<Vec<_>>(), s.active_profile_id, buses);
        if sig == self.signature {
            return;
        }
        self.signature = sig;
        self.icon.set_menu(Some(Box::new(build_menu(Some(s)))));
    }

    pub fn poll(&self) -> Vec<Event> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
}
