//! Shared editor fonts, colours, spacing and control contrast.
use egui::{Color32, CornerRadius, FontId, Stroke, TextStyle};
#[cfg(not(target_os = "macos"))]
const BG: Color32 = Color32::from_rgb(0x1a, 0x1e, 0x25);
#[cfg(not(target_os = "macos"))]
pub const SURFACE: Color32 = Color32::from_rgb(0x24, 0x2a, 0x33);
#[cfg(not(target_os = "macos"))]
const BORDER: Color32 = Color32::from_rgb(0x66, 0x75, 0x8a);
#[cfg(not(target_os = "macos"))]
const TEXT: Color32 = Color32::from_rgb(0xf1, 0xf4, 0xf8);
pub use crate::ACCENT;
#[cfg(target_os = "macos")]
pub use crate::macos::SURFACE;
#[cfg(target_os = "macos")]
use crate::macos::{BG, BORDER, TEXT};

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    #[cfg(target_os = "macos")]
    crate::macos::fonts(&mut fonts);
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::ThemePreference::Dark);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.window_stroke = Stroke::new(1., Color32::from_rgb(0x48, 0x55, 0x68));
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.override_text_color = Some(TEXT);
    visuals.weak_text_color = Some(Color32::from_rgb(0xb6, 0xc2, 0xd3));
    visuals.extreme_bg_color = Color32::from_rgb(0x15, 0x1b, 0x23);
    visuals.text_edit_bg_color = Some(visuals.extreme_bg_color);
    visuals.faint_bg_color = Color32::from_rgb(0x2b, 0x33, 0x3e);
    visuals.selection.bg_fill = Color32::from_rgb(0x2c, 0x52, 0x84);
    visuals.selection.stroke = Stroke::new(1., ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1., Color32::from_rgb(0x40, 0x4b, 0x5b));
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1., TEXT);
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(5);
        widget.bg_stroke = Stroke::new(1., BORDER);
        widget.fg_stroke = Stroke::new(1., TEXT);
    }
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x3a, 0x46, 0x58);
    visuals.widgets.inactive.weak_bg_fill = visuals.widgets.inactive.bg_fill;
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x4b, 0x5f, 0x79);
    visuals.widgets.hovered.weak_bg_fill = visuals.widgets.hovered.bg_fill;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1., Color32::from_rgb(0x9b, 0xc0, 0xf2));
    visuals.widgets.active.bg_fill = Color32::from_rgb(0x2c, 0x52, 0x84);
    visuals.widgets.active.weak_bg_fill = visuals.widgets.active.bg_fill;
    visuals.widgets.active.bg_stroke = Stroke::new(1., ACCENT);
    visuals.widgets.open.bg_fill = Color32::from_rgb(0x35, 0x48, 0x64);
    visuals.widgets.open.weak_bg_fill = Color32::from_rgb(0x2c, 0x33, 0x3e);
    visuals.widgets.open.bg_stroke = Stroke::new(1., ACCENT);
    ctx.set_visuals(visuals);
    ctx.all_styles_mut(|style| {
        style.spacing.button_padding = egui::vec2(10., 7.);
        style.spacing.item_spacing = egui::vec2(9., 8.);
        style.spacing.interact_size = egui::vec2(44., 32.);
        style.spacing.window_margin = egui::Margin::same(12);
        style.spacing.menu_margin = egui::Margin::same(6);
        style.spacing.icon_spacing = 8.;
        style.spacing.menu_width = 340.;
        style.text_styles.insert(TextStyle::Body, FontId::proportional(15.));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(15.));
        style.text_styles.insert(TextStyle::Heading, FontId::proportional(19.));
        style.text_styles.insert(TextStyle::Small, FontId::proportional(12.));
    });
    #[cfg(target_os = "macos")]
    crate::macos::install(ctx);
}
