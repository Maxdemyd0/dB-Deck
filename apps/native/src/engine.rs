//! The connection to the audio engine (`dbdeck-engine.exe`) over its per-user named pipe: NDJSON,
//! protocol v1 (`shared/protocol/PROTOCOL.md`). Ported from the Tauri shell's `src-tauri/src/engine.rs`:
//! it starts the engine when it isn't running (rate-limited), reconnects forever, and keeps the
//! latest state and meters for the UI. Commands are sent without waiting; a refused command
//! becomes an error toast, as in the web UI's `request()`.

use crate::model::{EngineState, Meters};
use eframe::egui;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::sync::mpsc;

pub const PROTOCOL_VERSION: i64 = 1;

type Callback = Box<dyn FnOnce(Result<Value, Value>) + Send>;

/// What the UI reads each frame.
#[derive(Default)]
pub struct Snapshot {
    pub state: Option<Arc<EngineState>>,
    pub connected: bool,
    pub message: String,
}

pub struct Engine {
    tx: Mutex<Option<mpsc::UnboundedSender<String>>>,
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, (bool, Option<Callback>)>>,
    snapshot: Mutex<Snapshot>,
    /// Bumped on every new state, so the UI can tell when it changed.
    pub state_seq: AtomicU64,
    pub meters: Mutex<Arc<Meters>>,
    pub meters_seq: AtomicU64,
    /// Refused commands and other errors, drained into toasts by the UI.
    pub errors: Mutex<Vec<String>>,
    /// Icon key → PNG bytes (the engine sends data URLs).
    pub icons: Mutex<HashMap<String, Vec<u8>>>,
    pub icons_seq: AtomicU64,
    icons_version: Mutex<f64>,
    connected: AtomicBool,
    /// While false (window hidden), meter events don't wake the UI.
    pub visible: AtomicBool,
    ctx: egui::Context,
}

impl Engine {
    pub fn start(ctx: egui::Context) -> Arc<Engine> {
        let e = Arc::new(Engine {
            tx: Mutex::new(None),
            next_id: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
            snapshot: Mutex::new(Snapshot { state: None, connected: false, message: "Connecting to audio engine…".into() }),
            state_seq: AtomicU64::new(0),
            meters: Mutex::new(Arc::new(Meters::default())),
            meters_seq: AtomicU64::new(0),
            errors: Mutex::new(Vec::new()),
            icons: Mutex::new(HashMap::new()),
            icons_seq: AtomicU64::new(0),
            icons_version: Mutex::new(-1.0),
            connected: AtomicBool::new(false),
            visible: AtomicBool::new(true),
            ctx,
        });
        // DBDECK_SAMPLE=<file>: a saved engine snapshot ({state, meters, icons}) shown without
        // connecting, for comparing the two UIs on the same data. Commands are not sent.
        if let Some(path) = std::env::var_os("DBDECK_SAMPLE") {
            let data: Value = std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
            *e.icons_version.lock().unwrap() = data["state"]["engine"]["iconsVersion"].as_f64().unwrap_or(0.0);
            e.apply_state(&data["state"]);
            if let Ok(m) = serde_json::from_value::<Meters>(data["meters"].clone()) {
                *e.meters.lock().unwrap() = Arc::new(m);
            }
            e.store_icons(&json!({ "icons": data["icons"] }));
            e.set_status(true, "Connected");
            return e;
        }
        let me = e.clone();
        std::thread::Builder::new()
            .name("engine".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
                rt.block_on(supervise(me));
            })
            .expect("engine thread");
        e
    }

    pub fn snapshot(&self) -> (Option<Arc<EngineState>>, bool, String) {
        let s = self.snapshot.lock().unwrap();
        (s.state.clone(), s.connected, s.message.clone())
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    /// Sends a command; a refusal becomes an error toast.
    pub fn send(&self, cmd: &str, args: Value) {
        self.send_with(cmd, args, false, None);
    }

    /// Sends a command whose refusal is not shown (live fader moves, which repeat).
    pub fn send_quiet(&self, cmd: &str, args: Value) {
        self.send_with(cmd, args, true, None);
    }

    pub fn send_with(&self, cmd: &str, args: Value, quiet: bool, on_result: Option<Callback>) {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let line = json!({ "id": id, "cmd": cmd, "args": args }).to_string();
        let sent = self.tx.lock().unwrap().as_ref().map(|tx| tx.send(line).is_ok()).unwrap_or(false);
        if !sent {
            let err = json!({ "code": "disconnected", "message": "The audio engine is not connected" });
            if !quiet {
                self.errors.lock().unwrap().push("The audio engine is not connected".into());
                self.ctx.request_repaint();
            }
            if let Some(cb) = on_result {
                cb(Err(err));
            }
            return;
        }
        self.pending.lock().unwrap().insert(id, (quiet, on_result));
    }

    fn set_status(&self, connected: bool, message: &str) {
        self.connected.store(connected, Ordering::SeqCst);
        let mut s = self.snapshot.lock().unwrap();
        s.connected = connected;
        s.message = message.to_string();
        drop(s);
        self.ctx.request_repaint();
    }

    fn apply_state(self: &Arc<Self>, v: &Value) {
        let Ok(state) = serde_json::from_value::<EngineState>(v.clone()) else { return };
        let icons_version = state.engine.icons_version;
        self.snapshot.lock().unwrap().state = Some(Arc::new(state));
        self.state_seq.fetch_add(1, Ordering::SeqCst);
        self.ctx.request_repaint();
        let mut known = self.icons_version.lock().unwrap();
        if *known != icons_version {
            *known = icons_version;
            let me = self.clone();
            self.send_with(
                "getIcons",
                json!({}),
                true,
                Some(Box::new(move |r| {
                    if let Ok(r) = r {
                        me.store_icons(&r);
                    }
                })),
            );
        }
    }

    fn store_icons(&self, r: &Value) {
        use base64::Engine as _;
        let mut out = HashMap::new();
        if let Some(map) = r.get("icons").and_then(Value::as_object) {
            for (k, v) in map {
                let Some(url) = v.as_str() else { continue };
                let Some(b64) = url.split_once("base64,").map(|x| x.1) else { continue };
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
                    out.insert(k.clone(), bytes);
                }
            }
        }
        *self.icons.lock().unwrap() = out;
        self.icons_seq.fetch_add(1, Ordering::SeqCst);
        self.ctx.request_repaint();
    }

    fn on_message(self: &Arc<Self>, msg: Value) {
        if let Some(id) = msg.get("id").and_then(Value::as_u64) {
            let Some((quiet, cb)) = self.pending.lock().unwrap().remove(&id) else { return };
            let ok = msg.get("ok").and_then(Value::as_bool).unwrap_or(false);
            let result = if ok { Ok(msg.get("result").cloned().unwrap_or(Value::Null)) } else { Err(msg.get("error").cloned().unwrap_or(Value::Null)) };
            if let Err(e) = &result {
                if !quiet {
                    let text = e.get("message").and_then(Value::as_str).unwrap_or("Command failed").to_string();
                    self.errors.lock().unwrap().push(text);
                    self.ctx.request_repaint();
                }
            }
            if let Some(cb) = cb {
                cb(result);
            }
            return;
        }
        match msg.get("event").and_then(Value::as_str) {
            Some("state") => {
                if let Some(d) = msg.get("data") {
                    self.apply_state(d);
                }
            }
            Some("meters") => {
                if let Some(Ok(m)) = msg.get("data").map(|d| serde_json::from_value::<Meters>(d.clone())) {
                    *self.meters.lock().unwrap() = Arc::new(m);
                    self.meters_seq.fetch_add(1, Ordering::SeqCst);
                    if self.visible.load(Ordering::Relaxed) {
                        self.ctx.request_repaint();
                    }
                }
            }
            Some("windowsVolume") => {
                if let Some(Ok(wv)) = msg.get("data").map(|d| serde_json::from_value(d.clone())) {
                    let mut s = self.snapshot.lock().unwrap();
                    if let Some(st) = &s.state {
                        let mut next = (**st).clone();
                        next.windows_volume = wv;
                        s.state = Some(Arc::new(next));
                    }
                    drop(s);
                    self.state_seq.fetch_add(1, Ordering::SeqCst);
                    self.ctx.request_repaint();
                }
            }
            _ => {}
        }
    }
}

/// Supervises the engine connection forever.
async fn supervise(engine: Arc<Engine>) {
    let name = pipe_name();
    let mut last_spawn: Option<Instant> = None;
    loop {
        let pipe = match ClientOptions::new().open(&name) {
            Ok(p) => p,
            Err(e) => {
                const ERROR_PIPE_BUSY: i32 = 231;
                if e.raw_os_error() != Some(ERROR_PIPE_BUSY) && last_spawn.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
                    // Not running: start it (rate-limited so a crashing engine is not hammered).
                    last_spawn = Some(Instant::now());
                    match spawn_engine() {
                        Ok(()) => engine.set_status(false, "Starting audio engine…"),
                        Err(err) => engine.set_status(false, &err),
                    }
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            }
        };
        let (reader, mut writer) = tokio::io::split(pipe);
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        *engine.tx.lock().unwrap() = Some(tx);
        let writer_task = tokio::spawn(async move {
            while let Some(mut line) = rx.recv().await {
                line.push('\n');
                if writer.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
            }
        });
        let reader_engine = engine.clone();
        let reader_task = tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(msg) = serde_json::from_str::<Value>(&line) {
                    reader_engine.on_message(msg);
                }
            }
        });

        let (htx, hrx) = tokio::sync::oneshot::channel();
        engine.send_with(
            "hello",
            json!({ "protocol": PROTOCOL_VERSION, "client": "dB-Deck native UI" }),
            true,
            Some(Box::new(move |r| {
                let _ = htx.send(r);
            })),
        );
        match hrx.await {
            Ok(Ok(_)) => {
                engine.set_status(true, "Connected");
                let me = engine.clone();
                engine.send_with(
                    "getState",
                    json!({}),
                    true,
                    Some(Box::new(move |r| {
                        if let Ok(s) = r {
                            me.apply_state(&s);
                        }
                    })),
                );
            }
            Ok(Err(e)) => {
                let msg = e.get("message").and_then(Value::as_str).unwrap_or("handshake failed").to_string();
                engine.set_status(false, &msg);
            }
            Err(_) => {}
        }

        let _ = reader_task.await;
        writer_task.abort();
        *engine.tx.lock().unwrap() = None;
        let pending: Vec<_> = engine.pending.lock().unwrap().drain().collect();
        for (_, (_, cb)) in pending {
            if let Some(cb) = cb {
                cb(Err(json!({ "code": "disconnected", "message": "The audio engine disconnected" })));
            }
        }
        engine.set_status(false, "Audio engine disconnected — reconnecting…");
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

/// `DBDECK_PIPE` (a bare name or a full path) for testing against an isolated engine; otherwise
/// the per-user engine pipe.
pub fn pipe_name() -> String {
    if let Ok(p) = std::env::var("DBDECK_PIPE") {
        return if p.starts_with(r"\\") { p } else { format!(r"\\.\pipe\{p}") };
    }
    format!(r"\\.\pipe\dB-Deck.Engine.v1.{}", current_user_sid().unwrap_or_default())
}

fn current_user_sid() -> Option<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // SAFETY: standard token query on our own process; buffers are sized by the first call.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut size = 0u32;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut size);
        let mut buf = vec![0u8; size as usize];
        let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr() as *mut _, size, &mut size);
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut wide: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut wide) == 0 {
            return None;
        }
        let mut len = 0;
        while *wide.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(wide, len));
        LocalFree(wide as _);
        Some(s)
    }
}

/// The engine executable: `DBDECK_ENGINE_PATH`, next to this exe (installed beside the Tauri
/// build), the installed dB-Deck, or the CMake build output during development.
pub fn engine_path() -> Option<PathBuf> {
    let candidates = [
        std::env::var("DBDECK_ENGINE_PATH").ok().map(PathBuf::from),
        std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("dbdeck-engine.exe"))),
        std::env::var("LOCALAPPDATA").ok().map(|d| PathBuf::from(d).join("dB-Deck").join("dbdeck-engine.exe")),
        Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/engine-Release/dbdeck-engine.exe")),
    ];
    candidates.into_iter().flatten().find(|p| p.exists())
}

fn spawn_engine() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let path = engine_path().ok_or_else(|| "dbdeck-engine.exe was not found".to_string())?;
    let mut cmd = std::process::Command::new(&path);
    cmd.arg("--quiet").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Ok(p) = std::env::var("DBDECK_PIPE") {
        cmd.args(["--pipe", p.trim_start_matches(r"\\.\pipe\")]);
    }
    if let Ok(d) = std::env::var("DBDECK_CONFIG_DIR") {
        cmd.args(["--config-dir", &d]);
    }
    // Break away from any job object so the engine survives a UI crash.
    match cmd.creation_flags(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB).spawn() {
        Ok(_) => Ok(()),
        Err(_) => cmd.creation_flags(CREATE_NO_WINDOW).spawn().map(|_| ()).map_err(|e| format!("failed to start {}: {e}", path.display())),
    }
}
