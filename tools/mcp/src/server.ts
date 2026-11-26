// dB-Deck MCP: lets a coding agent inspect and control the running dB-Deck mixer through the engine's named
// pipe (src/engine.ts): read levels, routing, devices and live meters, change levels and sends, and run any
// protocol command. Every mixer edit goes through the same engine commands as the app's own controls, so the
// window updates at once and edits can be undone (dbd_command undo). It talks MCP over stdio and opens no
// port. See docs/MCP.md.

import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";
import { z } from "zod";
import protocolDoc from "../../../shared/protocol/PROTOCOL.md";
import { EngineClient } from "./engine";
import { describeDevices, describeMixer, describeStatus, faderDb, resolveTarget, sendGainFromDb } from "./view";
import { FADER_MAX, dbToFader } from "../../../apps/desktop/src/engine/format";
import type { EngineState, Meters } from "../../../apps/desktop/src/engine/types";

type Content = { type: "text"; text: string };
const reply = (v: unknown) => ({ content: [{ type: "text", text: typeof v === "string" ? v : JSON.stringify(v, null, 1) } as Content] });
const failure = (e: unknown) => ({ isError: true, content: [{ type: "text" as const, text: e instanceof Error ? e.message : String(e) }] });
/** Wraps a tool body: its value becomes text content, a thrown error becomes an MCP error result. */
const guard = <A>(fn: (a: A) => unknown | Promise<unknown>) => async (a: A) => {
  try {
    return reply(await fn(a));
  } catch (e) {
    return failure(e);
  }
};

const engine = new EngineClient();
const getState = () => engine.request<EngineState>("getState");

const server = new McpServer(
  { name: "dbd", version: "1.0.0" },
  {
    instructions:
      "Controls dB-Deck, the user's live Windows audio mixer: what they hear and what their microphone sends. Start with dbd_status (problems, outputs) and dbd_mixer (channels, buses, routing). " +
      "dbd_meters measures real signal levels, which is how to check whether audio actually flows. Targets can be given by ID or by name. " +
      "Levels are in dB (faders go up to +20 dB; app channels without capture to 0 dB). Edits apply to the user's audio immediately; undo with dbd_command {cmd:'undo'}. " +
      "dbd_commands lists every engine command for dbd_command. Prefer small, explained changes: this is someone's live setup.",
  },
);

server.registerTool(
  "dbd_status",
  {
    title: "Status",
    description: "Engine health, the active profile, the Main output, Windows volume, warnings, and a list of current problems (disconnected devices, blocked sends, devices held by another app).",
    inputSchema: {},
    annotations: { readOnlyHint: true },
  },
  guard(async () => describeStatus(await getState())),
);

server.registerTool(
  "dbd_mixer",
  {
    title: "Mixer",
    description: "Every channel (inputs, apps, captured devices) and bus (outputs, virtual mics) with its ID, source or device, status, level in dB, mute, solo, group, and sends with their state.",
    inputSchema: {},
    annotations: { readOnlyHint: true },
  },
  guard(async () => describeMixer(await getState())),
);

server.registerTool(
  "dbd_meters",
  {
    title: "Measure levels",
    description: "Listens to the live meters for a few seconds and reports each channel's and bus's peak and RMS in dBFS. Use it to check whether sound is actually reaching a channel or output (silence reads -inf). App channels without capture report Windows' session peak.",
    inputSchema: { seconds: z.number().min(0.5).max(15).default(3).describe("How long to listen") },
    annotations: { readOnlyHint: true },
  },
  guard(async ({ seconds }: { seconds: number }) => {
    const state = await getState();
    const peak = new Map<string, number>(), rms = new Map<string, number>();
    let frames = 0;
    const off = engine.onEvent((e) => {
      if (e.event !== "meters") return;
      frames++;
      const m = e.data as Meters;
      for (const [id, v] of [...Object.entries(m.channels), ...Object.entries(m.buses)]) {
        peak.set(id, Math.max(peak.get(id) ?? 0, v.peakL, v.peakR));
        rms.set(id, Math.max(rms.get(id) ?? 0, v.rmsL, v.rmsR));
      }
    });
    await new Promise((r) => setTimeout(r, seconds * 1000));
    off();
    const dbfs = (x: number | undefined) => (x && x > 1e-6 ? Math.round(20 * Math.log10(x) * 10) / 10 : "-inf");
    const row = (id: string, name: string) => ({ id, name, peakDbfs: dbfs(peak.get(id)), rmsDbfs: dbfs(rms.get(id)), clipping: (peak.get(id) ?? 0) >= 1 });
    return {
      seconds,
      meterUpdates: frames,
      channels: state.profile.channels.map((c) => row(c.id, c.name)),
      buses: state.profile.buses.map((b) => row(b.id, b.name)),
    };
  }),
);

server.registerTool(
  "dbd_devices",
  {
    title: "Devices",
    description: "Windows playback (render) and recording (capture) devices with IDs, state, which are the Windows defaults, and which look virtual (VB-CABLE, Voicemeeter, ...). Use the IDs for channel inputs and bus outputs.",
    inputSchema: {
      flow: z.enum(["render", "capture", "all"]).default("all"),
      includeInactive: z.boolean().default(false).describe("Also list unplugged or disabled devices"),
    },
    annotations: { readOnlyHint: true },
  },
  guard(async ({ flow, includeInactive }: { flow: "render" | "capture" | "all"; includeInactive: boolean }) => describeDevices(await getState(), flow, includeInactive)),
);

server.registerTool(
  "dbd_apps",
  {
    title: "Apps playing audio",
    description: "Apps with Windows audio sessions, the devices they play to, and which dB-Deck channel (if any) controls each.",
    inputSchema: {},
    annotations: { readOnlyHint: true },
  },
  guard(async () => {
    const s = await getState();
    return s.availableApps.map((a) => ({
      exeName: a.exeName,
      name: a.displayName,
      state: a.state,
      playsTo: a.devices,
      channel: s.profile.channels.find((c) => c.type === "app" && c.match.exeNames.some((e) => e.toLowerCase() === a.exeName.toLowerCase()))?.name ?? null,
    }));
  }),
);

server.registerTool(
  "dbd_set_level",
  {
    title: "Set level, mute or solo",
    description:
      "Sets a channel's, bus's or group's level, and/or its mute, and/or a channel's solo (solo only affects Main). Level is in dB, except app channels without capture (dbd_mixer shows levelPercent): they set the app's Windows volume, given as percent. Target by ID or name. Undoable.",
    inputSchema: {
      target: z.string().describe("Channel, bus or group ID or name"),
      db: z.union([z.number().max(20), z.literal("-inf")]).optional().describe("Level in dB (max +20), or '-inf' for silence"),
      percent: z.number().min(0).max(100).optional().describe("Windows volume for app channels without capture"),
      mute: z.boolean().optional(),
      solo: z.boolean().optional().describe("Channels only"),
    },
  },
  guard(async ({ target, db, percent, mute, solo }: { target: string; db?: number | "-inf"; percent?: number; mute?: boolean; solo?: boolean }) => {
    const t = resolveTarget(await getState(), target, ["channel", "bus", "group"]);
    const args: Record<string, unknown> = { id: t.id };
    if (t.sessionOnly && db !== undefined) throw new Error(`'${t.name}' sets the app's Windows volume; give percent (0-100) instead of db.`);
    if (!t.sessionOnly && percent !== undefined) throw new Error(`'${t.name}' takes a level in dB, not percent.`);
    if (db !== undefined) args.volume = Math.round(Math.min(db === "-inf" ? 0 : dbToFader(db), FADER_MAX) * 10000) / 10000;
    if (percent !== undefined) args.volume = Math.round(percent * 10) / 1000;
    if (mute !== undefined) args.mute = mute;
    if (Object.keys(args).length > 1) await engine.request(t.kind === "channel" ? "updateChannel" : t.kind === "bus" ? "updateBus" : "updateGroup", args);
    if (solo !== undefined) {
      if (t.kind !== "channel") throw new Error("Only channels can be soloed.");
      await engine.request("setSolo", { id: t.id, solo });
    }
    const after = await getState();
    const strip = [...after.profile.channels, ...after.profile.buses, ...after.profile.groups].find((x) => x.id === t.id)!;
    const level = t.sessionOnly ? { levelPercent: Math.round(strip.volume * 100) } : { levelDb: faderDb(strip.volume) };
    return { target: t.name, kind: t.kind, ...level, mute: strip.mute, solo: (after.engine.solo ?? []).includes(t.id) };
  }),
);

server.registerTool(
  "dbd_route",
  {
    title: "Route (send)",
    description: "Turns a send on or off and sets its level: from a channel to a bus, or from a bus to another bus. Example: send the 'Mic' channel to the 'Gaming Mic (B1)' bus. Rejected if it would create feedback or a loop. Undoable.",
    inputSchema: {
      from: z.string().describe("Channel or bus ID or name"),
      to: z.string().describe("Destination bus ID or name"),
      enabled: z.boolean().optional(),
      gainDb: z.number().max(6).optional().describe("Send level in dB (max +6)"),
      preFader: z.boolean().optional(),
    },
  },
  guard(async ({ from, to, enabled, gainDb, preFader }: { from: string; to: string; enabled?: boolean; gainDb?: number; preFader?: boolean }) => {
    const s = await getState();
    const src = resolveTarget(s, from, ["channel", "bus"]);
    const dst = resolveTarget(s, to, ["bus"]);
    const args: Record<string, unknown> = {};
    if (enabled !== undefined) args.enabled = enabled;
    if (gainDb !== undefined) args.gain = sendGainFromDb(gainDb);
    if (preFader !== undefined) args.preFader = preFader;
    if (src.kind === "channel") await engine.request("setSend", { channelId: src.id, busId: dst.id, ...args });
    else await engine.request("setBusSend", { fromBusId: src.id, toBusId: dst.id, ...args });
    const after = describeMixer(await getState());
    const strip = [...after.channels, ...after.buses].find((x) => x.id === src.id)!;
    return { from: src.name, to: dst.name, sends: strip.sends };
  }),
);

server.registerTool(
  "dbd_get_state",
  {
    title: "Raw state",
    description: "One section of the engine's raw state as JSON (the shape is apps/desktop/src/engine/types.ts). Prefer dbd_status / dbd_mixer; use this for details they leave out.",
    inputSchema: { section: z.enum(["engine", "settings", "profiles", "profile", "runtime", "devices", "availableApps", "windowsVolume", "driver"]) },
    annotations: { readOnlyHint: true },
  },
  guard(async ({ section }: { section: keyof EngineState }) => (await getState())[section]),
);

server.registerTool(
  "dbd_commands",
  {
    title: "Engine commands",
    description: "The engine protocol reference: every command dbd_command accepts, with its arguments, plus undo and state notes.",
    inputSchema: {},
    annotations: { readOnlyHint: true },
  },
  guard(() => protocolDoc),
);

server.registerTool(
  "dbd_command",
  {
    title: "Run engine command",
    description: "Runs one engine protocol command (see dbd_commands), e.g. createChannel, setMainOutput, addEffect, applyScene, undo, redo. Returns the engine's result or its error. 'shutdown' is refused: it would stop the user's audio.",
    inputSchema: { cmd: z.string(), args: z.record(z.string(), z.unknown()).default({}) },
    annotations: { destructiveHint: true },
  },
  guard(async ({ cmd, args }: { cmd: string; args: Record<string, unknown> }) => {
    if (cmd === "shutdown") throw new Error("Refused: shutdown stops all of the user's dB-Deck audio. Ask the user to use Turn off in the app.");
    if (cmd === "hello") throw new Error("The connection is already set up.");
    return (await engine.request(cmd, args)) ?? { ok: true };
  }),
);

await server.connect(new StdioServerTransport());
