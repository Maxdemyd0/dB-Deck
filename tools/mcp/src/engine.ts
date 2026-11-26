// Talking to the running dB-Deck engine over its named pipe (protocol v1, see shared/protocol/PROTOCOL.md):
// one JSON object per line; requests carry an id, events don't. The engine is started by the dB-Deck app,
// never from here: a process started by an agent may see a different (virtualized) %APPDATA% and would load
// the wrong settings.

import { execFileSync } from "node:child_process";
import { connect } from "node:net";
import type { Socket } from "node:net";
import { join } from "node:path";

export const PROTOCOL_VERSION = 1;
const REQUEST_TIMEOUT_MS = 10000;
const NOT_RUNNING =
  "dB-Deck's audio engine is not running. Open dB-Deck from the Start menu (it keeps running in the tray), then try again.";

export interface EngineEvent {
  event: string;
  data: unknown;
}

/** The per-user engine pipe, or DBDECK_PIPE (a bare name such as "dbdeck-test", or a full \\.\pipe\ path). */
export function pipePath(): string {
  const explicit = process.env.DBDECK_PIPE;
  if (explicit) return explicit.startsWith("\\\\") ? explicit : `\\\\.\\pipe\\${explicit}`;
  // Full path: Git Bash and MSYS put a GNU whoami first on PATH.
  const whoami = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "whoami.exe");
  const csv = execFileSync(whoami, ["/user", "/fo", "csv", "/nh"], { encoding: "utf8", windowsHide: true });
  const sid = csv.trim().split(",").pop()!.replace(/"/g, "");
  return `\\\\.\\pipe\\dB-Deck.Engine.v1.${sid}`;
}

export class EngineError extends Error {
  constructor(
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

type Pending = { resolve: (v: unknown) => void; reject: (e: Error) => void; timer: NodeJS.Timeout };

export class EngineClient {
  private sock: Socket | null = null;
  private connecting: Promise<void> | null = null;
  private buf = "";
  private nextId = 1;
  private pending = new Map<number, Pending>();
  private listeners = new Set<(e: EngineEvent) => void>();

  private pipe: string | null = null;

  /** Sends one command and resolves with its result; rejects with EngineError when the engine refuses it. */
  async request<T = unknown>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
    await this.ensureConnected();
    return this.send<T>(cmd, args);
  }

  /** Subscribes to pushed events (state, meters, windowsVolume). Returns the unsubscribe function. */
  onEvent(fn: (e: EngineEvent) => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  close() {
    this.sock?.destroy();
    this.sock = null;
  }

  private ensureConnected(): Promise<void> {
    if (this.sock) return Promise.resolve();
    this.connecting ??= this.open().finally(() => (this.connecting = null));
    return this.connecting;
  }

  private async open() {
    this.pipe ??= pipePath();
    const path = this.pipe;
    const sock = await new Promise<Socket>((resolve, reject) => {
      const s = connect(path);
      s.once("connect", () => resolve(s));
      s.once("error", (e: NodeJS.ErrnoException) =>
        reject(e.code === "ENOENT" ? new EngineError("not-running", NOT_RUNNING) : new EngineError("connect", e.message)),
      );
    });
    sock.setEncoding("utf8");
    sock.on("data", (chunk: string) => this.onData(chunk));
    sock.on("error", () => {});
    sock.on("close", () => {
      if (this.sock === sock) this.sock = null;
      this.buf = "";
      for (const [, p] of this.pending) {
        clearTimeout(p.timer);
        p.reject(new EngineError("disconnected", "The dB-Deck engine closed the connection."));
      }
      this.pending.clear();
    });
    this.sock = sock;
    try {
      await this.send("hello", { protocol: PROTOCOL_VERSION, client: "dB-Deck MCP" });
    } catch (e) {
      this.close();
      throw e;
    }
  }

  private send<T>(cmd: string, args: Record<string, unknown>): Promise<T> {
    const sock = this.sock;
    if (!sock) return Promise.reject(new EngineError("not-running", NOT_RUNNING));
    const id = this.nextId++;
    return new Promise<T>((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new EngineError("timeout", `The engine did not answer '${cmd}' within ${REQUEST_TIMEOUT_MS / 1000} s.`));
      }, REQUEST_TIMEOUT_MS);
      this.pending.set(id, { resolve: resolve as (v: unknown) => void, reject, timer });
      sock.write(JSON.stringify({ id, cmd, args }) + "\n");
    });
  }

  private onData(chunk: string) {
    this.buf += chunk;
    let nl: number;
    while ((nl = this.buf.indexOf("\n")) >= 0) {
      const line = this.buf.slice(0, nl);
      this.buf = this.buf.slice(nl + 1);
      if (!line.trim()) continue;
      let msg: { id?: number; ok?: boolean; result?: unknown; error?: { code: string; message: string }; event?: string; data?: unknown };
      try {
        msg = JSON.parse(line);
      } catch {
        continue;
      }
      if (typeof msg.id === "number") {
        const p = this.pending.get(msg.id);
        if (!p) continue;
        this.pending.delete(msg.id);
        clearTimeout(p.timer);
        if (msg.ok) p.resolve(msg.result);
        else p.reject(new EngineError(msg.error?.code ?? "internal", msg.error?.message ?? "Command failed"));
      } else if (msg.event) {
        for (const l of this.listeners) l({ event: msg.event, data: msg.data });
      }
    }
  }
}
