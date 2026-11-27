//! dB-Deck's window drawn natively with egui (OpenGL) instead of a WebView2 page. Experimental:
//! the layout, sizes and colours are the WebView2 build's (`apps/desktop`), point for CSS pixel,
//! and it talks to the same audio engine over the same pipe.

// Debug builds keep a console for startup errors; release builds are a normal GUI app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod engine;
mod format;
mod hotkeys;
mod icons;
mod mixer;
mod model;
mod pages;
mod shell;
mod theme;
mod tray;
mod widgets;

fn main() -> eframe::Result<()> {
    // One window at a time: a second start shows the first one.
    let Some(instance) = app::Instance::acquire() else {
        return Ok(());
    };
    let minimized = std::env::args().any(|a| a == "--minimized");
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("dB-Deck")
        .with_inner_size([1320.0, 820.0])
        .with_min_inner_size([760.0, 520.0])
        .with_visible(!minimized);
    if let Some(icon) = icons::window_icon(64) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        // OpenGL: dB-Studio measured it far lighter than wgpu (Vulkan 340 MB, DirectX 12 did not start)
        renderer: eframe::Renderer::Glow,
        vsync: true,
        centered: true,
        ..Default::default()
    };
    eframe::run_native("dB-Deck", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, instance)))))
}
