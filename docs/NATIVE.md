# Native UI (experimental)

`apps/native` is dB-Deck's window drawn natively with [egui](https://github.com/emilk/egui) (OpenGL) instead of a WebView2 page, like the dB-Launcher and the dB-Studio native experiments. It is a second front end for the same audio engine: it talks the same pipe protocol (`shared/protocol/PROTOCOL.md`) as the Tauri app. It doesn't replace `apps/desktop`, which stays the shipped UI and the visual reference.

## Goal

The native UI should look exactly like the WebView2 UI while using a fraction of its memory. Every control is drawn with egui's painter to the web build's CSS (`apps/desktop/src/styles`), one egui point per CSS pixel. That means the same paddings, radii, font sizes, line heights and colours, and the same flexbox and grid outcomes. Those outcomes include two layout overflows in the web UI:
- At 1320 px the toolbar's profile and output selects run under the next item.
- In Advanced view the Trim and Balance sliders spill past the strip.

## What it covers

- **Window:** toolbar, sidebar (collapsible), banners (engine offline, device held by another app or Voicemeeter, warnings) and toasts, including Undo after a delete.
- **Mixer** in all three views:
  - channel strips with fader, stereo peak meter with hold and latched clip light, click-to-type level, mute, solo and FX, sends, and Trim/Balance
  - groups with group faders, bus strips, Add channel
  - drag-to-reorder for channels and buses, rename in place, colour and right-click menus
  - the Available Apps panel with search (Ctrl+F)
- **Dialogs:** Add channel, Effects, matching rules, prompts, confirmations, Close (Hide to tray / Turn off) and Exit.
- **Pages:** Inputs, Outputs (with fallbacks and Windows volume), Virtual Devices, Profiles & Scenes, Routing matrix, Diagnostics (live, every second), Settings (theme, system sounds, buffering, meter rate, global hotkey editor, shortcuts, about).
- **Background:**
  - tray icon and menu
  - global hotkeys, through `global-hotkey`, the library the Tauri plugin wraps
  - keyboard shortcuts (Ctrl+1/2/3, Ctrl+M, Ctrl+Z/Y, Ctrl+Shift+C)
  - single instance
  - starting the engine if it isn't running.

## Not yet

- **"Start with Windows":** shown but not changed from here. The native window is experimental and must not replace your startup entry; the toggle explains this in a toast.
- **"Import from Voicemeeter":** runs the import, but the summary dialog isn't ported. The new profile appears in the list.
- **Text:** egui can't select the variable font's "Text" optical size or its 600 weight. Letter spacing compensates (`widgets::tracking`, measured against Chromium), so widths, wrapping and truncation match, but glyph shapes are slightly different.

## Run

Build the engine first (`scripts\build-engine.cmd Release`), then:

```bash
cd apps/native && cargo run --release
```

It connects to the running engine, or starts the installed one (`%LOCALAPPDATA%\dB-Deck\dbdeck-engine.exe`). Start it from Explorer or the Start menu rather than from an agent's terminal, for the same reason as the Tauri app: a process started inside the Claude desktop app sees a virtualized `%APPDATA%`.

Testing hooks:
- `DBDECK_PIPE`, `DBDECK_CONFIG_DIR` and `DBDECK_ENGINE_PATH` point it at an isolated engine (it passes `--pipe` and `--config-dir` when it starts one).
- `DBDECK_SAMPLE=<file>` shows a saved snapshot (`{state, meters, icons}`) without connecting, and doesn't register hotkeys.
- `DBDECK_PAGE=<page>` opens a page directly.

Together these let both UIs be screenshotted on identical data.

## How it was compared

Both UIs were rendered from the same snapshot at 1320×820:
- **Web:** headless Chrome (the same Blink engine as WebView2) loading the real web UI with Tauri's IPC replaced by the snapshot.
- **Native:** `DBDECK_SAMPLE`, captured with `PrintWindow`.
- **Geometry:** read from the DOM with `getBoundingClientRect` and matched in code.

Checked so far: the Mixer in Simple, Mixer and Advanced views (dark and light), and the Inputs, Outputs, Profiles, Settings and Routing pages.
