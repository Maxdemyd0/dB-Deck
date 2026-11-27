//! The engine's JSON state (protocol v1), as `apps/desktop/src/engine/types.ts` describes it. Every
//! field has a default so a newer or older engine still parses. The engine is authoritative: the UI
//! only draws what this says.

use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Send {
    pub bus_id: String,
    pub enabled: bool,
    pub gain: f32,
    pub pre_fader: bool,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Effect {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub enabled: bool,
    pub params: HashMap<String, f64>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Match {
    pub exe_names: Vec<String>,
    pub path_contains: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Channel {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "match")]
    pub matching: Match,
    pub app_capture: bool,
    pub device_id: String,
    pub device_name: String,
    pub tone_hz: f32,
    pub volume: f32,
    pub gain_db: f32,
    pub balance: f32,
    pub mute: bool,
    pub group_id: String,
    pub sends: Vec<Send>,
    pub effects: Vec<Effect>,
    pub reconnect: String,
    pub color: String,
}

impl Channel {
    /// Managed audio can boost to +20 dB; a session-only app channel stops at 100 %.
    pub fn can_boost(&self) -> bool {
        self.kind != "app" || self.app_capture
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub volume: f32,
    pub mute: bool,
    pub collapsed: bool,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Bus {
    pub id: String,
    pub name: String,
    pub is_main: bool,
    pub volume: f32,
    pub mute: bool,
    pub device_id: String,
    pub device_name: String,
    pub fallback_device_ids: Vec<String>,
    pub bus_sends: Vec<Send>,
    pub effects: Vec<Effect>,
    pub color: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Scene {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub channels: Vec<Channel>,
    pub groups: Vec<Group>,
    pub buses: Vec<Bus>,
    pub scenes: Vec<Scene>,
    pub layout: serde_json::Value,
}

impl Profile {
    pub fn main_bus(&self) -> Option<&Bus> {
        self.buses.iter().find(|b| b.is_main)
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct SendState {
    pub state: String,
    pub reason: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Session {
    pub pid: u32,
    pub device_id: String,
    pub device_name: String,
    pub state: String,
    pub volume: f32,
    pub mute: bool,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct StreamStats {
    pub underruns: f64,
    pub overruns: f64,
    pub resyncs: f64,
    pub fill_frames: f64,
    pub target_frames: f64,
    pub ratio: f64,
    pub starving: bool,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Capture {
    pub pid: u32,
    pub format: String,
    pub buffer_ms: f64,
    pub status: String,
    pub stream: StreamStats,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct ChannelRuntime {
    pub status: String,
    pub capability: String,
    pub error: String,
    pub sessions: Vec<Session>,
    pub icon_key: String,
    /// "" = Windows default; None = the app is not running.
    pub app_output_device_id: Option<String>,
    pub sends: HashMap<String, SendState>,
    pub captures: Vec<Capture>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct BusRuntime {
    pub status: String,
    pub active_device_id: String,
    pub active_device_name: String,
    pub using_fallback: bool,
    pub error: String,
    pub output_latency_ms: f64,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub adapter_name: String,
    pub flow: String,
    pub state: String,
    pub is_default: bool,
    pub is_default_comms: bool,
    pub likely_virtual: bool,
    pub dbdeck_driver: bool,
    pub format: String,
}

impl Device {
    pub fn active_render(&self) -> bool {
        self.flow == "render" && self.state == "active"
    }
    pub fn active_capture(&self) -> bool {
        self.flow == "capture" && self.state == "active"
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct AvailableApp {
    pub exe_name: String,
    pub display_name: String,
    pub icon_key: String,
    pub state: String,
    pub pids: Vec<u32>,
    pub devices: Vec<String>,
    pub system: bool,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct EndpointVolume {
    pub bound: bool,
    pub device_id: String,
    pub device_name: String,
    pub available: bool,
    pub unavailable_reason: String,
    pub volume: f32,
    pub percent: f32,
    pub mute: bool,
    pub level_db: f32,
    pub min_db: f32,
    pub max_db: f32,
    pub steps: f64,
    pub hardware_volume: bool,
    pub last_change_source: String,
    pub change_count: f64,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct WindowsVolume {
    pub default: EndpointVolume,
    pub main: EndpointVolume,
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Hotkey {
    pub accelerator: String,
    pub action: String,
    pub target_id: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Conflicts {
    pub voicemeeter_running: bool,
    pub devices_in_use: Vec<String>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct EngineInfo {
    pub version: String,
    pub protocol: f64,
    pub pid: u32,
    pub clock: String,
    pub sample_rate: f64,
    pub healthy: bool,
    pub master_mute: bool,
    pub warnings: Vec<String>,
    pub undo_depth: f64,
    pub redo_depth: f64,
    pub solo: Vec<String>,
    pub conflicts: Conflicts,
    pub icons_version: f64,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub buffer_mode: String,
    pub meter_rate_hz: f64,
    pub show_system_sounds: bool,
    pub hotkeys: Vec<Hotkey>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct ProfileRef {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct CablePair {
    pub recording: String,
    pub playback: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Driver {
    pub installed: bool,
    pub status: String,
    pub message: String,
    pub endpoints: Vec<Device>,
    pub cable_pairs: Vec<CablePair>,
    pub third_party_virtual_endpoints: Vec<Device>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Runtime {
    pub channels: HashMap<String, ChannelRuntime>,
    pub buses: HashMap<String, BusRuntime>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct EngineState {
    pub engine: EngineInfo,
    pub settings: Settings,
    pub profiles: Vec<ProfileRef>,
    pub active_profile_id: String,
    pub profile: Profile,
    pub runtime: Runtime,
    pub devices: Vec<Device>,
    pub available_apps: Vec<AvailableApp>,
    pub windows_volume: WindowsVolume,
    pub driver: Driver,
}

impl EngineState {
    pub fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.id == id)
    }
}

#[derive(Deserialize, Default, Clone, Copy, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct MeterValue {
    pub peak_l: f32,
    pub peak_r: f32,
    pub rms_l: f32,
    pub rms_r: f32,
    pub clip: bool,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Meters {
    pub channels: HashMap<String, MeterValue>,
    pub buses: HashMap<String, MeterValue>,
}
