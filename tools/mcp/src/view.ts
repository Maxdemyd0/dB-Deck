// Compact, agent-readable views of the engine state: names next to IDs, levels in dB, problems spelled out.

import { faderToGain, gainToDb } from "../../../apps/desktop/src/engine/format";
import type { Channel, EngineState } from "../../../apps/desktop/src/engine/types";

const round1 = (x: number) => Math.round(x * 10) / 10;
const dbOrInf = (db: number): number | "-inf" => (isFinite(db) ? round1(db) : "-inf");

/** A fader position (0..1.5) as dB, using the app's taper. */
export const faderDb = (p: number) => dbOrInf(gainToDb(faderToGain(p)));
/** Send gains are linear (0..2). */
export const sendDb = (g: number) => dbOrInf(gainToDb(g));
export const sendGainFromDb = (db: number) => Math.min(2, Math.pow(10, db / 20));

/** An app channel without capture only sets the app's Windows session volume (a 0..1 scalar, shown as %). */
export const isSessionOnly = (c: Channel) => c.type === "app" && !c.appCapture;

export type TargetKind = "channel" | "bus" | "group";
export interface Target {
  kind: TargetKind;
  id: string;
  name: string;
  sessionOnly: boolean;
}

/** Finds a channel, bus or group by exact ID, then by case-insensitive name. */
export function resolveTarget(s: EngineState, ref: string, kinds: TargetKind[]): Target {
  const all: Target[] = [
    ...(kinds.includes("channel") ? s.profile.channels.map((c) => ({ kind: "channel" as const, id: c.id, name: c.name, sessionOnly: isSessionOnly(c) })) : []),
    ...(kinds.includes("bus") ? s.profile.buses.map((b) => ({ kind: "bus" as const, id: b.id, name: b.name, sessionOnly: false })) : []),
    ...(kinds.includes("group") ? s.profile.groups.map((g) => ({ kind: "group" as const, id: g.id, name: g.name, sessionOnly: false })) : []),
  ];
  const byId = all.find((t) => t.id === ref);
  if (byId) return byId;
  const byName = all.filter((t) => t.name.toLowerCase() === ref.trim().toLowerCase());
  if (byName.length === 1) return byName[0];
  const names = all.map((t) => `${t.name} (${t.kind}, ${t.id})`).join("; ");
  const what = kinds.length > 1 ? `${kinds.slice(0, -1).join(", ")} or ${kinds[kinds.length - 1]}` : kinds[0];
  if (byName.length > 1) throw new Error(`'${ref}' matches several of: ${names}. Use an ID.`);
  throw new Error(`No ${what} named '${ref}'. Available: ${names || "none"}`);
}

export function describeMixer(s: EngineState) {
  const busName = (id: string) => s.profile.buses.find((b) => b.id === id)?.name ?? id;
  const solo = new Set(s.engine.solo ?? []);
  const channels = s.profile.channels.map((c) => {
    const rt = s.runtime.channels[c.id];
    return {
      id: c.id,
      name: c.name,
      type: c.type,
      source:
        c.type === "app"
          ? { apps: c.match.exeNames, capture: c.appCapture, playsTo: [...new Set(rt?.sessions.map((x) => x.deviceName) ?? [])] }
          : c.type === "testTone"
            ? { toneHz: c.toneHz }
            : { device: c.deviceName },
      status: rt?.status ?? "unknown",
      error: rt?.error || undefined,
      ...(isSessionOnly(c) ? { levelPercent: Math.round(c.volume * 100) } : { levelDb: faderDb(c.volume) }),
      mute: c.mute,
      solo: solo.has(c.id),
      group: s.profile.groups.find((g) => g.id === c.groupId)?.name,
      sends: c.sends.map((x) => ({
        bus: busName(x.busId),
        busId: x.busId,
        enabled: x.enabled,
        gainDb: sendDb(x.gain),
        preFader: x.preFader,
        state: rt?.sends[x.busId]?.state,
        reason: rt?.sends[x.busId]?.reason || undefined,
      })),
      effects: c.effects.map((e) => `${e.type}${e.enabled ? "" : " (off)"}`),
    };
  });
  const buses = s.profile.buses.map((b) => {
    const rt = s.runtime.buses[b.id];
    return {
      id: b.id,
      name: b.name,
      isMain: b.isMain,
      device: rt?.activeDeviceName || b.deviceName || null,
      status: rt?.status ?? "unknown",
      usingFallback: rt?.usingFallback || undefined,
      error: rt?.error || undefined,
      levelDb: faderDb(b.volume),
      mute: b.mute,
      sends: b.busSends.map((x) => ({ bus: busName(x.busId), busId: x.busId, enabled: x.enabled, gainDb: sendDb(x.gain), preFader: x.preFader })),
      effects: b.effects.map((e) => `${e.type}${e.enabled ? "" : " (off)"}`),
    };
  });
  const groups = s.profile.groups.map((g) => ({ id: g.id, name: g.name, levelDb: faderDb(g.volume), mute: g.mute }));
  return { profile: s.profile.name, masterMute: s.engine.masterMute, channels, buses, groups };
}

/** Things that stop audio from flowing, in plain words. */
export function problems(s: EngineState): string[] {
  const out: string[] = [];
  if (s.engine.masterMute) out.push("Master mute is on: all managed audio is silent.");
  const c = s.engine.conflicts;
  if (c?.voicemeeterRunning) out.push("Voicemeeter is running and may hold audio devices.");
  for (const d of c?.devicesInUse ?? []) out.push(`${d} is held exclusively by another app.`);
  for (const b of s.profile.buses) {
    const rt = s.runtime.buses[b.id];
    if (!rt || rt.status === "connected") continue;
    if (rt.status === "no-destination") {
      if (b.isMain) out.push("Main has no output device.");
      continue;
    }
    out.push(`Bus '${b.name}' is ${rt.status}${rt.status === "fallback" ? ` (on ${rt.activeDeviceName})` : ` (${b.deviceName || "no device"})`}${rt.error ? `: ${rt.error}` : ""}.`);
  }
  for (const ch of s.profile.channels) {
    const rt = s.runtime.channels[ch.id];
    if (!rt) continue;
    if (rt.status === "disconnected" || rt.status === "error") out.push(`Channel '${ch.name}' is ${rt.status}${rt.error ? `: ${rt.error}` : ""}.`);
    for (const x of ch.sends) {
      const st = rt.sends[x.busId];
      if (x.enabled && st && st.state === "blocked") out.push(`Send '${ch.name}' → '${s.profile.buses.find((b) => b.id === x.busId)?.name ?? x.busId}' is blocked: ${st.reason}`);
    }
  }
  return out;
}

export function describeStatus(s: EngineState) {
  const main = s.profile.buses.find((b) => b.isMain);
  const mainRt = main ? s.runtime.buses[main.id] : undefined;
  const vol = (v: EngineState["windowsVolume"]["default"]) => (v.bound ? { device: v.deviceName, percent: v.percent, mute: v.mute } : null);
  return {
    engine: { version: s.engine.version, healthy: s.engine.healthy, clock: s.engine.clock, sampleRate: s.engine.sampleRate },
    profile: { active: s.profile.name, all: s.profiles.map((p) => p.name) },
    main: main ? { device: mainRt?.activeDeviceName || main.deviceName || null, status: mainRt?.status, levelDb: faderDb(main.volume), mute: main.mute } : null,
    masterMute: s.engine.masterMute,
    windowsVolume: { default: vol(s.windowsVolume.default), main: vol(s.windowsVolume.main) },
    windowsDefaults: {
      playback: s.devices.find((d) => d.flow === "render" && d.isDefault)?.name ?? null,
      communicationsPlayback: s.devices.find((d) => d.flow === "render" && d.isDefaultComms)?.name ?? null,
      recording: s.devices.find((d) => d.flow === "capture" && d.isDefault)?.name ?? null,
      communicationsRecording: s.devices.find((d) => d.flow === "capture" && d.isDefaultComms)?.name ?? null,
    },
    counts: { channels: s.profile.channels.length, buses: s.profile.buses.length, scenes: s.profile.scenes.length },
    undo: { undo: s.engine.undoDepth, redo: s.engine.redoDepth ?? 0 },
    solo: (s.engine.solo ?? []).map((id) => s.profile.channels.find((c) => c.id === id)?.name ?? id),
    warnings: s.engine.warnings,
    problems: problems(s),
  };
}

export function describeDevices(s: EngineState, flow: "render" | "capture" | "all", includeInactive: boolean) {
  return s.devices
    .filter((d) => (flow === "all" || d.flow === flow) && (includeInactive || d.state === "active"))
    .map((d) => ({
      id: d.id,
      name: d.name,
      flow: d.flow,
      state: d.state,
      default: d.isDefault || undefined,
      communicationsDefault: d.isDefaultComms || undefined,
      virtual: d.likelyVirtual || undefined,
      format: d.format,
    }));
}
