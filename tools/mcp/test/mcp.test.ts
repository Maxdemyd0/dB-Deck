// End to end: a real engine (isolated: temporary config, private pipe, no output device, so it is silent)
// and the built server (dist/server.mjs, `npm run build` first), driven over MCP stdio.

import { spawn } from "node:child_process";
import type { ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { afterAll, beforeAll, describe, expect, it } from "vitest";

const root = resolve(__dirname, "../../..");
const engineExe = join(root, "build", "engine-Release", "dbdeck-engine.exe");
const serverJs = resolve(__dirname, "../dist/server.mjs");
const pipe = `dbdeck-mcp-test-${process.pid}`;

let engine: ChildProcess;
let configDir: string;
let client: Client;

type Result = { isError?: boolean; content: { type: string; text: string }[] };
async function call(name: string, args: Record<string, unknown> = {}) {
  const r = (await client.callTool({ name, arguments: args })) as Result;
  const text = r.content[0]?.text ?? "";
  if (r.isError) return { error: text };
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
}

async function waitForPipe(path: string) {
  for (let i = 0; i < 100; i++) {
    const ok = await new Promise<boolean>((done) => {
      const s = connect(path);
      s.once("connect", () => (s.destroy(), done(true)));
      s.once("error", () => done(false));
    });
    if (ok) return;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error("engine pipe did not appear");
}

beforeAll(async () => {
  if (!existsSync(engineExe)) throw new Error(`Build the engine first (scripts\\build-engine.cmd Release): ${engineExe}`);
  if (!existsSync(serverJs)) throw new Error("Build the server first: npm run build");
  configDir = mkdtempSync(join(tmpdir(), "dbd-mcp-"));
  engine = spawn(engineExe, ["--config-dir", configDir, "--pipe", pipe, "--quiet"], { stdio: "ignore" });
  await waitForPipe(`\\\\.\\pipe\\${pipe}`);
  client = new Client({ name: "dbd-mcp-test", version: "1.0.0" });
  await client.connect(new StdioClientTransport({ command: process.execPath, args: [serverJs], env: { ...process.env, DBDECK_PIPE: pipe } as Record<string, string> }));
});

afterAll(async () => {
  await client?.close();
  engine?.kill();
  await new Promise((r) => setTimeout(r, 300));
  if (configDir) rmSync(configDir, { recursive: true, force: true });
});

describe("dB-Deck MCP", () => {
  it("lists its tools", async () => {
    const names = (await client.listTools()).tools.map((t) => t.name);
    for (const n of ["dbd_status", "dbd_mixer", "dbd_meters", "dbd_devices", "dbd_apps", "dbd_set_level", "dbd_route", "dbd_get_state", "dbd_commands", "dbd_command"])
      expect(names).toContain(n);
  });

  it("reports status and the protocol reference", async () => {
    const s = await call("dbd_status");
    expect(s.engine.healthy).toBe(true);
    expect(s.profile.active).toBeTruthy();
    expect(Array.isArray(s.problems)).toBe(true);
    expect(await call("dbd_commands")).toContain("createChannel");
  });

  it("creates a channel, sets its level by name, and measures real signal", async () => {
    await call("dbd_command", { cmd: "createChannel", args: { type: "testTone", name: "MCP Tone", toneHz: 440 } });
    const set = await call("dbd_set_level", { target: "mcp tone", db: -6 });
    expect(set.levelDb).toBe(-6);
    const tone = (await call("dbd_mixer")).channels.find((c: { name: string }) => c.name === "MCP Tone");
    expect(tone.levelDb).toBe(-6);
    const m = await call("dbd_meters", { seconds: 1.5 });
    expect(m.meterUpdates).toBeGreaterThan(5);
    const meter = m.channels.find((c: { name: string }) => c.name === "MCP Tone");
    expect(typeof meter.peakDbfs).toBe("number"); // a generated tone, measured by the engine's meters
    expect(meter.peakDbfs).toBeLessThan(0);
  });

  it("routes to a bus and undoes", async () => {
    await call("dbd_command", { cmd: "createBus", args: { name: "MCP Bus" } });
    const r = await call("dbd_route", { from: "MCP Tone", to: "MCP Bus", enabled: true, gainDb: -3 });
    const send = r.sends.find((x: { bus: string }) => x.bus === "MCP Bus");
    expect(send.enabled).toBe(true);
    expect(send.gainDb).toBe(-3);
    await call("dbd_command", { cmd: "undo" });
    const after = (await call("dbd_mixer")).channels.find((c: { name: string }) => c.name === "MCP Tone");
    expect(after.sends.find((x: { bus: string }) => x.bus === "MCP Bus")?.enabled ?? false).toBe(false);
  });

  it("explains bad targets and refuses shutdown", async () => {
    expect((await call("dbd_set_level", { target: "nope", db: 0 })).error).toMatch(/No channel, bus or group named 'nope'/);
    expect((await call("dbd_command", { cmd: "shutdown" })).error).toMatch(/Refused/);
    expect((await call("dbd_command", { cmd: "bogus" })).error).toMatch(/unknown command/);
    expect((await call("dbd_status")).engine.healthy).toBe(true); // engine still up
  });
});
