//! Shared egui controls and command presentation for the Rysmo editor.
#![forbid(unsafe_code)]
pub mod actions;
pub mod icons;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod theme;
pub mod toolbar;
pub mod widgets;
pub const ACCENT: egui::Color32 = egui::Color32::from_rgb(0x73, 0xad, 0xff);
