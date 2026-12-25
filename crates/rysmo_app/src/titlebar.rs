//! Custom native desktop titlebar interactions and window controls.

/// What the title bar asked of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Action {
    pub drag: bool,
    pub zoom: bool,
    pub minimize: bool,
    pub close: bool,
}

fn actions_id() -> egui::Id {
    egui::Id::unique("rysmo-titlebar-actions")
}

fn request(ctx: &egui::Context, change: impl FnOnce(&mut Action)) {
    ctx.data_mut(|data| change(data.get_temp_mut_or_default(actions_id())));
}

/// Whose conventions the title bar follows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    /// The system draws its own buttons and resizes the window.
    Mac,
    Windows,
    Linux,
}

fn look(ctx: &egui::Context) -> Look {
    #[cfg(test)]
    if let Some(look) = ctx.data(|data| data.get_temp(egui::Id::unique("rysmo-titlebar-look"))) {
        return look;
    }
    let _ = ctx;
    if cfg!(target_os = "macos") {
        Look::Mac
    } else if cfg!(target_os = "windows") {
        Look::Windows
    } else {
        Look::Linux
    }
}

/// Width of the traffic-light buttons macOS draws over the title bar.
pub fn traffic_light_inset(ctx: &egui::Context) -> f32 {
    if look(ctx) == Look::Mac { 72. } else { 0. }
}

/// Make the empty portion of the header draggable and double-click zoomable.
pub fn drag_area(ui: &mut egui::Ui, rect: egui::Rect) {
    let response = ui.interact(rect, ui.scope_id().with("rysmo-titlebar-drag"), egui::Sense::click_and_drag());
    let drag = response.drag_started_by(egui::PointerButton::Primary);
    let zoom = response.double_clicked();
    if drag || zoom {
        request(ui.ctx(), |action| {
            action.drag |= drag;
            action.zoom |= zoom;
        });
    }
}

/// Draw compact window controls at the right edge. macOS keeps its native controls.
pub fn controls(ui: &mut egui::Ui, rect: egui::Rect, maximized: bool) -> f32 {
    let look = look(ui.ctx());
    if look == Look::Mac {
        return rect.right();
    }
    let windows = look == Look::Windows;
    let diameter = if windows { 46. } else { 24. };
    let gap = if windows { 0. } else { 10. };
    let margin = if windows { 0. } else { 10. };
    let mut right = rect.right() - margin;

    // Draw right-to-left to match the conventions of GNOME and Windows.
    for (index, kind) in ["close", "maximize", "minimize"].into_iter().enumerate() {
        let slot = if windows {
            egui::Rect::from_min_max(egui::pos2(right - diameter, rect.top()), egui::pos2(right, rect.bottom()))
        } else {
            egui::Rect::from_center_size(
                egui::pos2(right - diameter / 2., rect.center().y),
                egui::Vec2::splat(diameter),
            )
        };
        right -= diameter + gap;
        let response = ui.interact(slot, ui.scope_id().with(("window-control", index)), egui::Sense::click());
        response.widget_info(|| {
            let label = match kind {
                "close" => "Close window",
                "maximize" if maximized => "Restore window",
                "maximize" => "Maximize window",
                _ => "Minimize window",
            };
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label)
        });
        let close = kind == "close";
        let down = response.is_pointer_button_down_on();
        let ink = if close && windows && response.hovered() { egui::Color32::WHITE } else { ui.visuals().text_color() };
        if windows {
            if close && response.hovered() {
                ui.painter().rect_filled(
                    slot,
                    0.,
                    if down { egui::Color32::from_rgb(178, 41, 27) } else { egui::Color32::from_rgb(196, 43, 28) },
                );
            } else if response.hovered() {
                ui.painter().rect_filled(slot, 0., ui.visuals().widgets.hovered.bg_fill);
            }
        } else {
            let alpha = if down {
                0.28
            } else if response.hovered() {
                0.2
            } else {
                0.1
            };
            ui.painter().circle_filled(slot.center(), diameter / 2., ink.gamma_multiply(alpha));
        }
        let center = slot.center();
        let half = if windows { 5. } else { 4. };
        let stroke = egui::Stroke::new(if windows { 1. } else { 1.5 }, ink);
        match kind {
            "close" => {
                ui.painter().line_segment([center + egui::vec2(-half, -half), center + egui::vec2(half, half)], stroke);
                ui.painter().line_segment([center + egui::vec2(-half, half), center + egui::vec2(half, -half)], stroke);
            }
            "maximize" if maximized => {
                let square =
                    egui::Rect::from_center_size(center + egui::vec2(-1.5, 1.5), egui::Vec2::splat(2. * (half - 1.)));
                ui.painter().rect_stroke(square, 1., stroke, egui::StrokeKind::Inside);
                ui.painter().line_segment(
                    [center + egui::vec2(-half + 1., -half - 1.), center + egui::vec2(half, -half - 1.)],
                    stroke,
                );
                ui.painter().line_segment(
                    [center + egui::vec2(half, -half - 1.), center + egui::vec2(half, half - 1.)],
                    stroke,
                );
            }
            "maximize" => {
                ui.painter().rect_stroke(
                    egui::Rect::from_center_size(center, egui::Vec2::splat(2. * half)),
                    1.,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
            _ => {
                let y = if windows { 0. } else { half - 1. };
                ui.painter().line_segment([center + egui::vec2(-half, y), center + egui::vec2(half, y)], stroke);
            }
        }
        if response.clicked() {
            request(ui.ctx(), |action| match kind {
                "close" => action.close = true,
                "maximize" => action.zoom = true,
                _ => action.minimize = true,
            });
        }
    }
    right - gap
}

/// Resize the undecorated desktop window from its borders and corners.
pub fn resize_edges(ui: &egui::Ui, window: egui::Rect) {
    if look(ui.ctx()) == Look::Mac
        || ui.input(|input| input.viewport().maximized.unwrap_or(false) || input.viewport().fullscreen.unwrap_or(false))
    {
        return;
    }
    use egui::ResizeDirection as Direction;
    let edge = 5.;
    let corner = 12.;
    let (left, right, top, bottom) = (window.left(), window.right(), window.top(), window.bottom());
    let zones = [
        (
            Direction::North,
            egui::Rect::from_min_max(egui::pos2(left + corner, top), egui::pos2(right - corner, top + edge)),
            egui::CursorIcon::ResizeNorth,
        ),
        (
            Direction::South,
            egui::Rect::from_min_max(egui::pos2(left + corner, bottom - edge), egui::pos2(right - corner, bottom)),
            egui::CursorIcon::ResizeSouth,
        ),
        (
            Direction::West,
            egui::Rect::from_min_max(egui::pos2(left, top + corner), egui::pos2(left + edge, bottom - corner)),
            egui::CursorIcon::ResizeWest,
        ),
        (
            Direction::East,
            egui::Rect::from_min_max(egui::pos2(right - edge, top + corner), egui::pos2(right, bottom - corner)),
            egui::CursorIcon::ResizeEast,
        ),
        (
            Direction::NorthWest,
            egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(left + corner, top + corner)),
            egui::CursorIcon::ResizeNorthWest,
        ),
        (
            Direction::NorthEast,
            egui::Rect::from_min_max(egui::pos2(right - corner, top), egui::pos2(right, top + corner)),
            egui::CursorIcon::ResizeNorthEast,
        ),
        (
            Direction::SouthWest,
            egui::Rect::from_min_max(egui::pos2(left, bottom - corner), egui::pos2(left + corner, bottom)),
            egui::CursorIcon::ResizeSouthWest,
        ),
        (
            Direction::SouthEast,
            egui::Rect::from_min_max(egui::pos2(right - corner, bottom - corner), egui::pos2(right, bottom)),
            egui::CursorIcon::ResizeSouthEast,
        ),
    ];
    for (index, (direction, rect, cursor)) in zones.into_iter().enumerate() {
        let response = ui.interact(rect, ui.scope_id().with(("window-resize", index)), egui::Sense::drag());
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(cursor);
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }
}

/// Consume the requests made by the custom header this frame.
pub fn take_action(ctx: &egui::Context) -> Action {
    ctx.data_mut(|data| data.remove_temp(actions_id())).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::App3d;

    const SIZE: egui::Vec2 = egui::vec2(1280., 800.);

    struct Window {
        ctx: egui::Context,
        app: App3d,
        time: f64,
        commands: Vec<egui::ViewportCommand>,
        action: Action,
    }

    impl Window {
        fn open(look: Look, welcome: bool) -> Self {
            let ctx = egui::Context::default();
            ctx.data_mut(|data| data.insert_temp(egui::Id::unique("rysmo-titlebar-look"), look));
            crate::theme::install(&ctx);
            let mut app = App3d::new(rysmo_model::Editor::new());
            app.welcome = welcome;
            let mut window = Self { ctx, app, time: 0., commands: Vec::new(), action: Action::default() };
            for _ in 0..4 {
                window.frame(Vec::new());
            }
            window
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            self.time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let (app, action) = (&mut self.app, &mut self.action);
            let mut output = self.ctx.run_ui(input, |ui| {
                crate::ui::show(ui.ctx(), app, None, false);
                let new = take_action(ui.ctx());
                action.drag |= new.drag;
                action.zoom |= new.zoom;
                action.minimize |= new.minimize;
                action.close |= new.close;
            });
            output.textures_delta.clear();
            self.commands.extend(output.viewport_output.into_values().flat_map(|viewport| viewport.commands));
        }

        fn press(&mut self, pos: egui::Pos2, pressed: bool) {
            let button = egui::PointerButton::Primary;
            self.frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, button, pressed, modifiers: Default::default() },
            ]);
        }

        fn click(&mut self, pos: egui::Pos2) -> Action {
            self.action = Action::default();
            self.frame(vec![egui::Event::PointerMoved(pos)]);
            self.press(pos, true);
            self.press(pos, false);
            self.action
        }

        fn drag(&mut self, from: egui::Pos2, by: egui::Vec2) -> Action {
            self.action = Action::default();
            self.commands.clear();
            self.frame(vec![egui::Event::PointerMoved(from)]);
            self.press(from, true);
            self.frame(vec![egui::Event::PointerMoved(from + by)]);
            self.press(from + by, false);
            self.action
        }
    }

    /// An empty place in the title bar of the editor and of the welcome page.
    const EMPTY: egui::Pos2 = egui::pos2(1050., 20.);

    #[test]
    fn the_title_bar_moves_and_zooms_the_window() {
        for look in [Look::Mac, Look::Windows, Look::Linux] {
            for welcome in [false, true] {
                let mut window = Window::open(look, welcome);
                assert_eq!(window.drag(EMPTY, egui::vec2(40., 30.)), Action { drag: true, ..Action::default() });
                window.time += 2.;
                assert_eq!(window.click(EMPTY), Action::default());
                assert_eq!(window.click(EMPTY), Action { zoom: true, ..Action::default() });
            }
        }
    }

    #[test]
    fn each_window_control_asks_for_its_own_action() {
        for (look, places) in [(Look::Linux, [22., 56., 90.]), (Look::Windows, [23., 69., 115.])] {
            for (welcome, y) in [(false, 18.), (true, 21.)] {
                let mut window = Window::open(look, welcome);
                let [close, zoom, minimize] = places.map(|from_right| {
                    window.time += 2.;
                    window.click(egui::pos2(SIZE.x - from_right, y))
                });
                assert_eq!(close, Action { close: true, ..Action::default() });
                assert_eq!(zoom, Action { zoom: true, ..Action::default() });
                assert_eq!(minimize, Action { minimize: true, ..Action::default() });
            }
        }
    }

    #[test]
    fn the_window_resizes_from_its_borders() {
        use egui::ResizeDirection as Direction;
        for (look, welcome) in [(Look::Linux, false), (Look::Linux, true), (Look::Windows, false), (Look::Mac, false)] {
            let mut window = Window::open(look, welcome);
            for (from, direction) in [
                (egui::pos2(600., 1.), Direction::North),
                (egui::pos2(600., SIZE.y - 1.), Direction::South),
                (egui::pos2(1., 400.), Direction::West),
                (egui::pos2(SIZE.x - 1., 400.), Direction::East),
                (egui::pos2(2., 2.), Direction::NorthWest),
                (egui::pos2(SIZE.x - 2., SIZE.y - 2.), Direction::SouthEast),
            ] {
                window.time += 2.;
                window.drag(from, egui::vec2(20., 20.));
                let resized = window.commands.iter().any(|c| *c == egui::ViewportCommand::BeginResize(direction));
                assert_eq!(resized, look != Look::Mac, "welcome {welcome}, {direction:?}");
                assert!(look == Look::Mac || !window.action.drag, "a border does not move the window");
            }
        }
    }
}
