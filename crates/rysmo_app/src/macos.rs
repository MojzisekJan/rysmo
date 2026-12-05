//! Native macOS titlebar behavior shared with the eframe host.
pub use rysmo_ui::macos::*;

/// What the title-bar area asked of the window this frame, kept in egui's memory.
#[derive(Clone, Copy, Default)]
struct Titlebar {
    drag: bool,
    zoom: bool,
}

/// Makes the empty part of `rect` behave like a title bar: dragging moves the window and
/// a double click zooms it. Call it before the row's widgets so they keep their clicks.
pub fn titlebar_area(ui: &mut egui::Ui, rect: egui::Rect) {
    let response = ui.interact(rect, ui.scope_id().with("macos-titlebar"), egui::Sense::click_and_drag());
    // Read the response before locking the context's data: these queries lock it too.
    let (drag, zoom) = (response.drag_started(), response.double_clicked());
    if drag || zoom {
        let id = egui::Id::unique("macos-titlebar");
        ui.ctx().data_mut(|d| {
            let t: &mut Titlebar = d.get_temp_mut_or_default(id);
            t.drag |= drag;
            t.zoom |= zoom;
        });
    }
}

/// Actions requested by the shared titlebar UI for the active native window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TitlebarAction {
    pub drag: bool,
    pub zoom: bool,
}

/// Consume titlebar gestures so each host can apply its native window commands.
pub fn take_titlebar_action(ctx: &egui::Context) -> TitlebarAction {
    ctx.data_mut(|d| d.remove_temp(egui::Id::unique("macos-titlebar")))
        .map(|action: Titlebar| TitlebarAction { drag: action.drag, zoom: action.zoom })
        .unwrap_or_default()
}
