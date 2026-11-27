//! The app's state and actions (the WebView2 build's `App.tsx` and `engine/store.ts` logic):
//! pages, views, preferences, toasts, menus and dialogs, the window's X (ask, then hide to the
//! tray), and the ticker thread that keeps an idle window from redrawing.

use crate::engine::Engine;
use crate::model::{EngineState, Meters};
use crate::theme::{self, Theme};
use crate::tray::Tray;
use crate::widgets::{Action, Menu};
use eframe::egui::{self, Id};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Mixer,
    Inputs,
    Outputs,
    Virtual,
    Profiles,
    Settings,
    Routing,
    Diagnostics,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Simple,
    Mixer,
    Advanced,
}

impl View {
    pub fn name(self) -> &'static str {
        match self {
            View::Simple => "simple",
            View::Mixer => "mixer",
            View::Advanced => "advanced",
        }
    }
    fn parse(s: &str) -> View {
        match s {
            "mixer" => View::Mixer,
            "advanced" => View::Advanced,
            _ => View::Simple,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Warn,
    Error,
}

pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub text: String,
    pub until: Instant,
    /// An optional button (Undo after a delete).
    pub action: Option<(String, Value)>,
}

/// Dialogs (`Modal` and the pages' prompts). One at a time, like the web UI.
pub enum Modal {
    Close,
    Exit,
    AddChannel,
    Prompt { title: String, label: String, text: String, submit: String, on_submit: Box<dyn Fn(&App, String)> },
    Confirm { title: String, text: String, confirm: String, on_confirm: Box<dyn Fn(&App)> },
    MatchRules { id: String, names: String, path: String },
    Effects { target: String, id: String },
}

/// Single-instance guard: a named mutex; a second start signals the first through a named event
/// and exits.
pub struct Instance {
    _mutex: isize,
    pub show_event: isize,
}

impl Instance {
    pub fn acquire() -> Option<Instance> {
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent};
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        // SAFETY: plain kernel object creation with NUL-terminated names.
        unsafe {
            let event = CreateEventW(std::ptr::null(), 0, 0, wide("Local\\dB-Deck.NativeUI.Show").as_ptr());
            let mutex = CreateMutexW(std::ptr::null(), 1, wide("Local\\dB-Deck.NativeUI").as_ptr());
            if GetLastError() == ERROR_ALREADY_EXISTS {
                SetEvent(event);
                return None;
            }
            Some(Instance { _mutex: mutex as isize, show_event: event as isize })
        }
    }
}

/// Fader moves are sent at most every 33 ms while dragging, and once more on release.
pub struct Drag {
    pub key: String,
    pub value: f32,
    pub last_sent: Instant,
    pub pending: bool,
}

pub struct App {
    pub engine: Arc<Engine>,
    pub state: Option<Arc<EngineState>>,
    state_seq: u64,
    pub connected: bool,
    pub message: String,
    pub meters: Arc<Meters>,
    pub page: Page,
    pub view: View,
    pub theme: Theme,
    pub collapsed: bool,
    pub toasts: Vec<Toast>,
    next_toast: u64,
    pub menu: Option<Menu>,
    pub modal: Option<Modal>,
    /// Actions chosen this frame (menus, dialogs), run after drawing.
    pub actions: Vec<Action>,
    pub frame: u64,
    pub drag: Option<Drag>,
    /// The text being typed into a strip's level, keyed by the strip.
    pub value_edit: Option<(String, String)>,
    /// A strip being renamed in place.
    pub rename: Option<(String, String)>,
    pub search: String,
    pub focus_search: bool,
    /// Meter peak holds and latched clip lights, per meter key.
    pub holds: HashMap<String, [(f32, Instant); 2]>,
    pub clipped: HashSet<String>,
    /// Channel / bus being dragged to reorder, and where it would drop.
    pub strip_drag: Option<(String, bool)>,
    pub drop_before: Option<String>,
    pub icons_seq: u64,
    /// The Windows volume widget's own drag value.
    pub winvol_drag: Option<(String, f32)>,
    pub winvol_flash: Option<(f64, Instant)>,
    pub autostart: Option<bool>,
    pub hotkeys: Option<crate::hotkeys::Hotkeys>,
    /// The hotkey binding waiting for a key press (-1: a new one).
    pub hk_capture: Option<i64>,
    tray: Option<Tray>,
    hwnd: isize,
    close_prompt: bool,
    pub exiting: bool,
}

/// Preferences the web UI kept in localStorage.
fn prefs_path() -> Option<std::path::PathBuf> {
    std::env::var("LOCALAPPDATA").ok().map(|d| std::path::PathBuf::from(d).join("dB-Deck").join("native-ui.json"))
}

fn read_prefs() -> Value {
    prefs_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, instance: Instance) -> App {
        theme::install_fonts(&cc.egui_ctx);
        let prefs = read_prefs();
        let theme = if prefs.get("theme").and_then(Value::as_str) == Some("light") { Theme::Light } else { Theme::Dark };
        theme::apply(&cc.egui_ctx, theme);
        let view = View::parse(prefs.get("view").and_then(Value::as_str).unwrap_or("simple"));
        let engine = Engine::start(cc.egui_ctx.clone());
        let hotkeys = Some(crate::hotkeys::Hotkeys::new(engine.clone()));
        let hwnd = window_handle(cc);
        let tray = Tray::new(engine.clone(), cc.egui_ctx.clone(), hwnd);
        let ctx = cc.egui_ctx.clone();
        let eng = engine.clone();
        let show_event = instance.show_event;
        std::thread::Builder::new().name("ticker".into()).spawn(move || ticker(ctx, eng, hwnd, show_event)).ok();
        std::mem::forget(instance); // held for the life of the process
        App {
            engine,
            state: None,
            state_seq: 0,
            connected: false,
            message: "Connecting to audio engine…".into(),
            meters: Arc::new(Meters::default()),
            // DBDECK_PAGE opens a page directly (for comparing screenshots with the web UI)
            page: match std::env::var("DBDECK_PAGE").as_deref() {
                Ok("inputs") => Page::Inputs,
                Ok("outputs") => Page::Outputs,
                Ok("virtual") => Page::Virtual,
                Ok("profiles") => Page::Profiles,
                Ok("settings") => Page::Settings,
                Ok("routing") => Page::Routing,
                Ok("diagnostics") => Page::Diagnostics,
                _ => Page::Mixer,
            },
            view,
            theme,
            collapsed: false,
            toasts: Vec::new(),
            next_toast: 1,
            menu: None,
            modal: None,
            actions: Vec::new(),
            frame: 0,
            drag: None,
            value_edit: None,
            rename: None,
            search: String::new(),
            focus_search: false,
            holds: HashMap::new(),
            clipped: HashSet::new(),
            strip_drag: None,
            drop_before: None,
            icons_seq: 0,
            winvol_drag: None,
            winvol_flash: None,
            autostart: None,
            hotkeys,
            hk_capture: None,
            tray,
            hwnd,
            close_prompt: false,
            exiting: false,
        }
    }

    pub fn send(&self, cmd: &str, args: Value) {
        self.engine.send(cmd, args);
    }

    pub fn send_quiet(&self, cmd: &str, args: Value) {
        self.engine.send_quiet(cmd, args);
    }

    /// An undoable delete, then Undo in a toast instead of asking first.
    pub fn delete_with_undo(&mut self, cmd: &str, args: Value, what: &str) {
        self.send(cmd, args);
        self.toast_with(ToastKind::Info, format!("Deleted {what}"), Some(("Undo".into(), json!({ "cmd": "undo" }))));
    }

    pub fn toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        self.toast_with(kind, text, None);
    }

    pub fn toast_with(&mut self, kind: ToastKind, text: impl Into<String>, action: Option<(String, Value)>) {
        let text = text.into();
        self.toasts.retain(|t| t.text != text);
        let life = if kind == ToastKind::Error || action.is_some() { 7 } else { 4 };
        self.toasts.push(Toast { id: self.next_toast, kind, text, until: Instant::now() + Duration::from_secs(life), action });
        self.next_toast += 1;
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn open_menu(&mut self, pos: egui::Pos2, items: Vec<crate::widgets::Item>) {
        self.menu = Some(Menu { pos, min_width: 200.0, items, opened_frame: self.frame });
    }

    pub fn set_view(&mut self, v: View) {
        self.view = v;
        self.save_prefs();
        if let Some(s) = &self.state {
            let mut layout = s.profile.layout.clone();
            if !layout.is_object() {
                layout = json!({});
            }
            layout["view"] = json!(v.name());
            self.send_quiet("setLayout", json!({ "layout": layout }));
        }
    }

    pub fn set_theme(&mut self, ctx: &egui::Context, t: Theme) {
        self.theme = t;
        theme::apply(ctx, t);
        self.save_prefs();
    }

    fn save_prefs(&self) {
        if let Some(p) = prefs_path() {
            let _ = std::fs::create_dir_all(p.parent().unwrap());
            let v = json!({ "view": self.view.name(), "theme": if self.theme == Theme::Light { "light" } else { "dark" } });
            let _ = std::fs::write(p, v.to_string());
        }
    }

    pub fn hide_window(&mut self) {
        show_window(self.hwnd, false);
        self.engine.visible.store(false, Ordering::Relaxed);
    }

    /// Quits the window; with `stop_engine`, asks the engine to shut down first (Turn off).
    pub fn exit(&mut self, ctx: &egui::Context, stop_engine: bool) {
        if stop_engine {
            self.engine.send_quiet("shutdown", json!({}));
            std::thread::sleep(Duration::from_millis(150));
        }
        self.exiting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// The window's X: ask first; X again while the question is open just hides to the tray.
    fn on_close_requested(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        if self.close_prompt {
            self.close_prompt = false;
            self.modal = None;
            self.hide_window();
        } else {
            self.close_prompt = true;
            self.modal = Some(Modal::Close);
        }
    }

    pub fn close_modal(&mut self) {
        if matches!(self.modal, Some(Modal::Close)) {
            self.close_prompt = false;
        }
        self.modal = None;
    }

    fn sync(&mut self, ctx: &egui::Context) {
        let seq = self.engine.state_seq.load(Ordering::SeqCst);
        if seq != self.state_seq {
            self.state_seq = seq;
            let (state, connected, message) = self.engine.snapshot();
            // toasts for devices that went away or came back (store.ts deviceChanges)
            if let (Some(prev), Some(next)) = (&self.state, &state) {
                for (kind, text) in device_changes(prev, next) {
                    self.toast(kind, text);
                }
            }
            self.state = state;
            self.connected = connected;
            self.message = message;
            if let (Some(t), Some(s)) = (&mut self.tray, &self.state) {
                t.update(s);
            }
            if let (Some(h), Some(s)) = (&mut self.hotkeys, &self.state) {
                // a sample snapshot must not claim the user's real hotkeys
                if std::env::var_os("DBDECK_SAMPLE").is_none() {
                    h.sync(&s.settings.hotkeys);
                }
            }
        } else {
            let (_, connected, message) = self.engine.snapshot();
            self.connected = connected;
            self.message = message;
        }
        self.meters = self.engine.meters.lock().unwrap().clone();
        let icons_seq = self.engine.icons_seq.load(Ordering::SeqCst);
        if icons_seq != self.icons_seq {
            self.icons_seq = icons_seq;
            crate::icons::clear_app_icons();
        }
        let errors: Vec<String> = std::mem::take(&mut *self.engine.errors.lock().unwrap());
        for e in errors {
            self.toast(ToastKind::Error, e);
        }
        if let Some(t) = &self.tray {
            for ev in t.poll() {
                self.on_tray(ctx, ev);
            }
        }
    }

    fn on_tray(&mut self, ctx: &egui::Context, ev: crate::tray::Event) {
        use crate::tray::Event;
        match ev {
            Event::Open => self.show(),
            Event::Settings => {
                self.show();
                self.page = Page::Settings;
            }
            Event::Exit => {
                self.show();
                self.modal = Some(Modal::Exit);
            }
            Event::MuteAll => {
                let muted = self.state.as_ref().is_some_and(|s| s.engine.master_mute);
                self.send("setMasterMute", json!({ "mute": !muted }));
            }
            Event::Profile(id) => self.send("loadProfile", json!({ "id": id })),
        }
        ctx.request_repaint();
    }

    pub fn show(&mut self) {
        show_window(self.hwnd, true);
        self.engine.visible.store(true, Ordering::Relaxed);
    }

    /// Keyboard shortcuts (App.tsx): Ctrl+1/2/3 views, Ctrl+M mute all, Ctrl+Z / Ctrl+Y undo and
    /// redo, Ctrl+F search, Ctrl+Shift+C clears clip lights.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.memory(|m| m.focused().is_some());
        let (ctrl, shift, alt) = ctx.input(|i| (i.modifiers.ctrl, i.modifiers.shift, i.modifiers.alt));
        if !ctrl || alt {
            return;
        }
        let pressed = |k: egui::Key| ctx.input_mut(|i| i.consume_key(i.modifiers, k));
        if shift && pressed(egui::Key::C) {
            self.clipped.clear();
            return;
        }
        if pressed(egui::Key::Num1) {
            self.set_view(View::Simple);
        } else if pressed(egui::Key::Num2) {
            self.set_view(View::Mixer);
        } else if pressed(egui::Key::Num3) {
            self.set_view(View::Advanced);
        } else if pressed(egui::Key::M) {
            if let Some(s) = &self.state {
                self.send("setMasterMute", json!({ "mute": !s.engine.master_mute }));
            }
        } else if !typing && shift && pressed(egui::Key::Z) {
            self.send("redo", json!({}));
        } else if !typing && pressed(egui::Key::Z) {
            self.send("undo", json!({}));
        } else if !typing && pressed(egui::Key::Y) {
            self.send("redo", json!({}));
        } else if pressed(egui::Key::F) {
            self.page = Page::Mixer;
            self.focus_search = true;
        }
    }
}

/// Device events worth a toast: an output or input that was working went away, or came back.
fn device_changes(prev: &EngineState, next: &EngineState) -> Vec<(ToastKind, String)> {
    let mut out = Vec::new();
    if prev.active_profile_id != next.active_profile_id {
        return out;
    }
    for b in &next.profile.buses {
        let was = prev.runtime.buses.get(&b.id).map(|r| r.status.as_str());
        let rt = next.runtime.buses.get(&b.id);
        let now = rt.map(|r| r.status.as_str());
        let name = rt.map(|r| r.active_device_name.as_str()).filter(|s| !s.is_empty()).unwrap_or(if b.device_name.is_empty() { &b.name } else { &b.device_name });
        if was == Some("connected") && now == Some("disconnected") {
            out.push((ToastKind::Warn, format!("{name} disconnected ({})", b.name)));
        }
        if was == Some("disconnected") && now == Some("connected") {
            out.push((ToastKind::Info, format!("{name} reconnected ({})", b.name)));
        }
    }
    for c in &next.profile.channels {
        if c.kind != "hardwareInput" && c.kind != "endpointLoopback" {
            continue;
        }
        let was = prev.runtime.channels.get(&c.id).map(|r| r.status.as_str());
        let now = next.runtime.channels.get(&c.id).map(|r| r.status.as_str());
        let name = if c.device_name.is_empty() { &c.name } else { &c.device_name };
        if was == Some("connected") && now == Some("disconnected") {
            out.push((ToastKind::Warn, format!("{name} disconnected")));
        }
        if was == Some("disconnected") && now == Some("connected") {
            out.push((ToastKind::Info, format!("{name} reconnected")));
        }
    }
    out
}

fn window_handle(cc: &eframe::CreationContext<'_>) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

/// Shows or hides the window with Win32 directly: a hidden winit window gets no frames, so it
/// couldn't show itself again through egui.
pub fn show_window(hwnd: isize, show: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, SetForegroundWindow, ShowWindow, SW_HIDE, SW_RESTORE, SW_SHOW};
    if hwnd == 0 {
        return;
    }
    // SAFETY: the handle is our own top-level window.
    unsafe {
        let h = hwnd as _;
        if show {
            ShowWindow(h, if IsIconic(h) != 0 { SW_RESTORE } else { SW_SHOW });
            SetForegroundWindow(h);
        } else {
            ShowWindow(h, SW_HIDE);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame += 1;
        if ctx.input(|i| i.viewport().close_requested()) && !self.exiting {
            self.on_close_requested(ctx);
        }
        self.sync(ctx);
        let now = Instant::now();
        self.toasts.retain(|t| t.until > now);
        self.shortcuts(ctx);

        crate::shell::draw(self, ctx);

        if let Some(menu) = &mut self.menu {
            let c = theme::palette(self.theme);
            let (chosen, close) = crate::widgets::show_menu(ctx, &c, menu, self.frame);
            if close {
                self.menu = None;
            }
            if let Some(a) = chosen {
                self.actions.push(a);
            }
        }
        for a in std::mem::take(&mut self.actions) {
            a(self);
        }
        // timed changes (toasts expiring, a fader send still pending) need a frame of their own
        if let Some(t) = self.toasts.iter().map(|t| t.until).min() {
            ctx.request_repaint_after(t.saturating_duration_since(now));
        }
        if self.drag.as_ref().is_some_and(|d| d.pending) {
            ctx.request_repaint_after(Duration::from_millis(34));
        }
        let _ = Id::NULL;
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::palette(self.theme).bg.to_normalized_gamma_f32()
    }
}

/// Shows the window when a second start signals, and trims memory once the window has been idle.
fn ticker(ctx: egui::Context, engine: Arc<Engine>, hwnd: isize, show_event: isize) {
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    let mut hidden_since: Option<Instant> = None;
    let mut trimmed = false;
    loop {
        // SAFETY: our own event handle, alive for the process.
        let signalled = unsafe { WaitForSingleObject(show_event as _, 500) } == 0;
        if signalled {
            show_window(hwnd, true);
            engine.visible.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        }
        // hand memory (fonts, the GL driver's shader compiler) back once the window is in the tray
        if engine.visible.load(Ordering::Relaxed) {
            hidden_since = None;
            trimmed = false;
        } else if !trimmed && hidden_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(3) {
            trim();
            trimmed = true;
        }
    }
}

pub fn trim() {
    use windows_sys::Win32::System::ProcessStatus::EmptyWorkingSet;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: the current-process pseudo-handle is always valid.
    unsafe {
        EmptyWorkingSet(GetCurrentProcess());
    }
}
