//! Rysmo: a simple 3D modeller.
//!
//! Usage: `rysmo [model.rysmo] [--mcp-port PORT]`, or `rysmo --mcp [model.rysmo]`
//! to serve MCP on stdio without a window (see docs/mcp.md).
//!
//! Environment variables, mostly for testing:
//! - `RYSMO_DEMO=1` starts with a small demo model;
//! - `RYSMO_TOUCH=1` uses the touch layout from the start;
//! - `RYSMO_SCREENSHOT=out.png` saves a screenshot after a moment and quits
//!   (`RYSMO_SCREENSHOT_FRAME=n` picks the frame, 90 by default);
//! - `RYSMO_TRACE=1` prints the clicks the tools receive.

#![forbid(unsafe_code)]

mod actions;
#[cfg(any(
    target_arch = "wasm32",
    target_os = "android",
    all(not(target_os = "android"), not(target_os = "ios")),
    test
))]
mod autosave;
mod brand;
mod command_search;
mod component_panel;
mod curve_points;
mod demo;
mod detail_tool;
mod divide;
mod documents;
mod drape_tool;
#[path = "environment_contract.rs"]
mod environment;
mod features;
mod files;
mod fillet;
mod flip_tool;
mod help;
pub mod host;
mod icons;
pub mod input;
#[cfg(all(feature = "live-mcp", not(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))))]
mod live_mcp;
#[cfg(target_os = "macos")]
pub mod macos;
mod menu;
mod mirror;
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
mod native_files;
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
mod native_recovery;
mod object_clipboard;
mod panels;
mod panorama;
mod path_array;
mod portable_files;
mod preferences;
mod print_check;
#[cfg(any(
    target_arch = "wasm32",
    target_os = "android",
    all(not(target_os = "android"), not(target_os = "ios")),
    test
))]
mod recovery_cache;
#[path = "render_contract.rs"]
mod render;
mod scene_panel;
mod section_panel;
mod similar;
mod smoove_tool;
mod solid_check;
mod solid_tools;
mod stamp_tool;
mod state;
mod tablet;
mod terrain_tool;
mod text3d_tool;
mod text_tool;
mod texture_pins;
mod texture_view;
mod theme;
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub mod titlebar;
mod tool_panel;
pub mod ui;
mod unsaved;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(any(target_arch = "wasm32", test))]
mod web_recovery;
#[cfg(target_arch = "wasm32")]
mod web_worker;
mod welcome;
mod widgets;

pub use demo::create as create_demo;
/// Application state and workflows shared by rendering hosts.
pub use state::App3d as EditorApp;
pub use welcome::should_show_at_startup;

/// Record one eframe browser update for the opt-in performance profile.
#[cfg(target_arch = "wasm32")]
pub fn profile_eframe_frame(app: &EditorApp) {
    web::profile_eframe_frame(app);
}

/// Record the first upload of a rebuilt eframe scene in the opt-in profile.
#[cfg(target_arch = "wasm32")]
pub fn profile_eframe_surfaces_uploaded(app: &EditorApp) {
    web::profile_mark("surfaces_uploaded", app.document_generation, app.editor.revision());
}

/// Record a fresh eframe render target in the opt-in profile.
#[cfg(target_arch = "wasm32")]
pub fn profile_eframe_surfaces_ready(app: &EditorApp) {
    web::profile_mark("surfaces_ready", app.document_generation, app.editor.revision());
}

/// Whether the current host was asked to start with the demo model.
pub fn demo_requested() -> bool {
    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    {
        std::env::var_os("RYSMO_DEMO").is_some()
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        false
    }
    #[cfg(target_arch = "wasm32")]
    {
        web::query_has("demo")
    }
}

pub use theme::install as install_ui;

#[cfg(target_arch = "wasm32")]
pub use web::{BrowserRuntime, query_has, set_repaint_context};
