# dB-Deck MCP server

`tools/mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server that lets a coding agent (Claude Code, Claude Desktop, or any MCP client) inspect and control the **running** dB-Deck mixer. It connects to the engine's named pipe as one more client, the same way the app's window does. It speaks MCP over stdio and opens no network port.

Every change goes through the engine's ordinary commands. The window updates at once, and changes can be undone, from the app with Ctrl+Z or from the agent with `dbd_command {cmd: "undo"}`.

## Setup

Requires Node.js 20+ and a running dB-Deck. Open dB-Deck from the Start menu; it keeps running in the tray.

```bash
cd tools/mcp && npm install && npm run build
```

The repository's `.mcp.json` registers the server for Claude Code opened in this folder. Elsewhere, add it yourself:

```json
{ "mcpServers": { "dbd": { "command": "node", "args": ["<repo>/tools/mcp/dist/server.mjs"] } } }
```

The server never starts the engine. An engine started by an agent can see a different, virtualized `%APPDATA%` (for example from the Claude desktop app) and would load the wrong settings. If dB-Deck isn't running, the tools say so.

## Tools

| Tool | What it does |
|---|---|
| `dbd_status` | Engine health, active profile, Main output, Windows volume and default devices, warnings, and current **problems** in plain words (disconnected devices, blocked sends, devices held by another app) |
| `dbd_mixer` | Every channel and bus: ID, source or device, status, level in dB (or % for app channels without capture), mute, solo, group, sends with their state, effects |
| `dbd_meters` | Listens to the live meters for 0.5–15 s and reports peak and RMS in dBFS per channel and bus. Use it to tell whether sound is really flowing |
| `dbd_devices` | Windows playback and recording devices with IDs, state, defaults, and which look virtual |
| `dbd_apps` | Apps with audio sessions, where they play, and which channel controls each |
| `dbd_set_level` | Level (dB, or % for app channels without capture), mute and solo of a channel, bus or group |
| `dbd_route` | Turns a send on or off and sets its level, channel → bus or bus → bus |
| `dbd_get_state` | One raw section of the engine state (shape: `apps/desktop/src/engine/types.ts`) |
| `dbd_commands` | The protocol reference (`shared/protocol/PROTOCOL.md`), bundled into the server |
| `dbd_command` | Runs any engine command: `createChannel`, `setMainOutput`, `addEffect`, `applyScene`, `undo`, `redo`, … `shutdown` is refused because it would stop the user's audio |

Targets (`target`, `from`, `to`) accept an ID or an exact name, case-insensitive. An unknown or ambiguous name returns the list of valid ones.

## Units

- **Faders:** dB, from −∞ to +20 dB, using the app's fader taper (`apps/desktop/src/engine/format.ts`).
- **App channels without capture:** these only set the app's Windows session volume, so they take `percent` (0–100).
- **Sends:** dB, up to +6.
- **Meters:** dBFS. Silence is `"-inf"`.

## Testing

```bash
cd tools/mcp && npm run build && npm test
```

The test starts a real engine from `build/engine-Release` with a temporary config, a private pipe and no output device, so it makes no sound and doesn't touch your settings. Through the built server it then:
- creates a test tone channel by command
- sets its level by name
- measures the tone on the meters
- routes it to a new bus, and undoes that
- checks the error messages

Set `DBDECK_PIPE` to point the server at a different engine pipe, for example in tests.
