//! Mouse, keyboard and touch input for the 3D view.
//!
//! Default mouse controls: middle drag orbits, Shift+middle drag pans, the wheel zooms
//! towards the cursor, the left button drives the tool, the right button opens the
//! context menu. Typing goes to the VCB without clicking it; a letter typed into an
//! empty VCB is a tool shortcut instead.
//!
//! Touch: see `rysmo_tools::gesture`. A one-finger drag orbits with Select and
//! Orbit and drives the tool otherwise, or always while an on-screen modifier is on.

use rysmo_math::DVec2;
use rysmo_model::{Command, Element};
use rysmo_tools::gesture::Gesture;
use rysmo_tools::{Key, Pointer, ToolKind};

use crate::state::App3d;
use crate::state::CameraDrag;

/// Sends a pointer event to the active tool.
pub fn tool_pointer(app: &mut App3d, at: DVec2, ev: Pointer) {
    #[cfg(target_arch = "wasm32")]
    let _profile =
        crate::web::ProfileSpan::new("pointer_event", app.document_generation, app.editor.content_revision());
    if matches!(ev, Pointer::Move) {
        app.hover_at = Some(at);
    }
    if app.mirror.is_some() {
        crate::mirror::pointer(app, at, ev);
        return;
    }
    if app.paste_place.is_some() {
        crate::object_clipboard::pointer(app, at, ev);
        return;
    }
    if app.texture_session.is_some() {
        crate::texture_view::pointer(app, at, ev);
        return;
    }
    if matches!(ev, Pointer::Down { .. }) {
        app.terrain_last = None;
    }
    if app.component_place.is_some() {
        crate::component_panel::pointer(app, at, ev);
        return;
    }
    if app.section_placing.is_some() {
        crate::section_panel::pointer(app, at, ev);
        return;
    }
    if app.drape.is_some() {
        crate::drape_tool::pointer(app, at, ev);
        return;
    }
    if app.stamp.is_some() {
        crate::stamp_tool::pointer(app, at, ev);
        return;
    }
    if app.detail.is_some() {
        crate::detail_tool::pointer(app, at, ev);
        return;
    }
    if app.flip.is_some() {
        crate::flip_tool::pointer(app, at, ev);
        return;
    }
    if app.smoove.is_some() {
        crate::smoove_tool::pointer(app, at, ev);
        return;
    }
    if app.terrain.is_some() {
        crate::terrain_tool::pointer(app, at, ev);
        return;
    }
    if app.text3d.is_some() {
        crate::text3d_tool::pointer(app, at, ev);
        return;
    }
    if app.tools.active() == ToolKind::Text {
        crate::text_tool::pointer(app, at, ev);
        return;
    }

    if app.tools.active() == ToolKind::Walk {
        match ev {
            Pointer::Down { .. } => {
                app.remember_view();
                app.camera.parallel = false;
                app.walking = Some((at, at));
            }
            Pointer::Move => {
                if let Some((_, current)) = &mut app.walking {
                    *current = at;
                }
            }
            Pointer::Up => app.walking = None,
        }
        return;
    }
    if app.tools.active() == ToolKind::PositionCamera {
        app.with_ctx(at, |tools, editor, ctx| tools.pointer(editor, ctx, Pointer::Move));
        let point =
            app.tools.preview(&app.editor).inference.map(|i| app.editor.context_transform().transform_point3(i.point));
        match ev {
            Pointer::Down { .. } => {
                if let Some(point) = point {
                    app.positioning = Some((at, point));
                }
            }
            Pointer::Up => {
                if let Some((start, point)) = app.positioning.take() {
                    let dragged = start.distance(at) > 6.0 * app.pick_scale();
                    let direct = dragged || app.modifiers().shift;
                    let eye = point + rysmo_math::DVec3::Z * if direct { 0.0 } else { app.eye_height };
                    let mut camera = app.camera;
                    // Target is the current inferred point, distinct from the placement anchor.
                    let target = if dragged {
                        app.tools
                            .preview(&app.editor)
                            .inference
                            .map(|i| app.editor.context_transform().transform_point3(i.point))
                    } else {
                        None
                    };
                    if camera.place_eye(eye, target) {
                        app.remember_view();
                        camera.eye_base_z = point.z;
                        app.camera = camera;
                        app.eye_height = eye.z - point.z;
                        app.set_tool(ToolKind::LookAround);
                    }
                }
            }
            _ => {}
        }
        return;
    }
    if app.tools.active() == ToolKind::ZoomWindow {
        match ev {
            Pointer::Down { .. } => {
                app.zoom_window = Some((at, at));
                app.message = None;
            }
            Pointer::Move => {
                if let Some((_, end)) = &mut app.zoom_window {
                    *end = at;
                }
            }
            Pointer::Up => {
                if let Some((start, _)) = app.zoom_window.take() {
                    let mut camera = app.camera;
                    if camera.zoom_window(start - app.canvas_origin(), at - app.canvas_origin(), app.canvas_size()) {
                        app.remember_view();
                        app.camera = camera;
                    }
                }
            }
        }
        return;
    }
    if std::env::var_os("RYSMO_TRACE").is_some() && !matches!(ev, Pointer::Move) {
        eprintln!("pointer {ev:?} at {at:?} tool {:?} busy {}", app.tools.active(), app.tools.busy());
    }
    let annotation =
        if matches!(app.tools.active(), ToolKind::Select | ToolKind::Move | ToolKind::Rotate | ToolKind::Scale)
            && matches!(ev, Pointer::Down { .. })
        {
            app.pick_annotation(at)
        } else {
            None
        };
    let boxed = if app.tools.active() == ToolKind::Select && matches!(ev, Pointer::Up) {
        app.tools
            .preview(&app.editor)
            .select_box
            .filter(|(from, _, _)| from.distance(at) > 6.0 * app.pick_scale())
            .map(|(from, _, _)| app.annotation_box(from, at))
    } else {
        None
    };
    app.with_ctx(at, |tools, editor, ctx| {
        if let Some(pick) = annotation {
            tools.pointer_with_pick(editor, ctx, ev, pick);
        } else if let Some(hits) = boxed {
            tools.pointer_with_box_hits(editor, ctx, ev, hits);
        } else {
            tools.pointer(editor, ctx, ev);
        }
    });
    if matches!(ev, Pointer::Down { .. }) {
        app.message = None;
    }
    if matches!(ev, Pointer::Down { clicks: 2.. })
        && matches!(annotation, Some(rysmo_infer::Pick::Element(Element::Dimension(_) | Element::Text(_))))
    {
        app.show_entity_info = true;
        app.inspector_tab = 1;
    }
}

pub fn tool_key(app: &mut App3d, key: Key) {
    if key == Key::Escape && (app.similar.is_some() || app.solid_check.is_some()) {
        app.similar = None;
        app.solid_check = None;
        return;
    }
    if key == Key::Escape && (app.divide.is_some() || app.path_array.is_some() || app.curve_points.is_some()) {
        app.divide = None;
        app.path_array = None;
        app.curve_points = None;
        return;
    }
    if app.fillet.is_some() && key == Key::Escape {
        app.fillet = None;
        return;
    }
    if app.print_check.is_some() && key == Key::Escape {
        app.print_check = None;
        return;
    }
    if app.solid_tools.is_some() && key == Key::Escape {
        app.solid_tools = None;
        return;
    }
    if app.mirror.is_some() {
        crate::mirror::key(app, key);
        return;
    }
    if app.paste_place.is_some() {
        if key == Key::Escape {
            app.paste_place = None;
            app.message = None;
        }
        return;
    }
    if app.texture_session.is_some() {
        if key == Key::Escape {
            crate::texture_view::finish(app, true);
        }
        return;
    }
    if app.component_place.is_some() {
        if key == Key::Escape {
            app.component_place = None;
            app.message = None;
        }
        return;
    }
    if app.section_placing.is_some() {
        if key == Key::Escape {
            app.section_placing = None;
        }
        return;
    }
    if app.drape.is_some() {
        if key == Key::Escape {
            app.drape = None;
        }
        return;
    }
    if app.stamp.is_some() {
        if key == Key::Escape {
            app.stamp = None;
        }
        return;
    }
    if app.detail.is_some() {
        if key == Key::Escape {
            app.detail = None;
        } else if let Some(at) = app.cursor {
            crate::detail_tool::pointer(app, at, Pointer::Move);
        }
        return;
    }
    if app.flip.is_some() {
        if key == Key::Escape {
            app.flip = None;
        }
        return;
    }
    if app.terrain.is_some() {
        crate::terrain_tool::key(app, key);
        return;
    }
    if app.smoove.is_some() {
        if key == Key::Escape {
            app.smoove = None;
        } else if let Some(at) = app.cursor {
            crate::smoove_tool::pointer(app, at, Pointer::Move);
        }
        return;
    }
    if key == Key::Escape {
        app.terrain_last = None;
        app.terrain = None;
        app.text3d = None;
        app.text_creation = None;
        app.zoom_window = None;
        app.positioning = None;
        app.walking = None;
        app.camera_drag = None;
    }
    let at = app.cursor.unwrap_or(app.canvas_centre());
    app.with_ctx(at, |tools, editor, ctx| tools.key(editor, ctx, key));
}

pub fn apply_vcb(app: &mut App3d) {
    let text = app.vcb.trim().to_string();
    if text.is_empty() {
        return;
    }
    if app.stamp.is_some() {
        app.message = crate::stamp_tool::value(app, &text).err();
        app.vcb.clear();
        return;
    }
    if app.detail.is_some() {
        app.message = crate::detail_tool::value(app, &text).err();
        app.vcb.clear();
        return;
    }
    if app.smoove.is_some() {
        app.message = crate::smoove_tool::value(app, &text).err();
        app.vcb.clear();
        return;
    }
    if app.terrain.is_some() {
        app.message = crate::terrain_tool::value(app, &text).err();
        app.vcb.clear();
        return;
    }
    if app.terrain_last.is_some() {
        app.message = crate::terrain_tool::correct(app, &text).err();
        app.vcb.clear();
        return;
    }
    if app.text3d.is_some() {
        app.message = crate::text3d_tool::distance(app, &text).err();
        app.vcb.clear();
        return;
    }
    if matches!(app.tools.active(), ToolKind::PositionCamera | ToolKind::LookAround | ToolKind::Walk) {
        let result = rysmo_model::parse_length(&text, app.editor.doc().units).map_err(|e| e.to_string());
        match result {
            Ok(height) if height.is_finite() => {
                if matches!(app.tools.active(), ToolKind::LookAround | ToolKind::Walk) {
                    app.remember_view();
                    let base_z = app.camera.eye_base_z;
                    app.camera.set_eye_height(base_z, height);
                }
                app.eye_height = height;
                app.message = None;
            }
            _ => app.message = Some("Enter a finite eye height.".into()),
        }
        app.vcb.clear();
        return;
    }
    if app.tools.active() == ToolKind::Zoom {
        let mut camera = app.camera;
        match camera.set_zoom_value(&text) {
            Ok(focal) => {
                app.remember_view();
                app.camera = camera;
                app.zoom_focal = focal;
                app.message = None;
            }
            Err(e) => app.message = Some(e),
        }
        app.vcb.clear();
        return;
    }
    if app.component_place.is_some() {
        app.message = crate::component_panel::distance(app, &text).err();
        app.vcb.clear();
        return;
    }
    let at = app.cursor.unwrap_or(app.canvas_centre());
    match app.with_ctx(at, |tools, editor, ctx| tools.vcb_enter(editor, ctx, &text)) {
        Ok(()) => {
            app.vcb.clear();
            app.message = None;
            // Show the inference for the new state at once, not at the next mouse move.
            tool_pointer(app, at, Pointer::Move);
        }
        Err(e) => {
            // Clear the text so the next letters work as shortcuts again.
            app.message = Some(format!("{e} ({text})"));
            app.vcb.clear();
        }
    }
}

pub fn undo(app: &mut App3d) {
    if app.texture_session.is_some() {
        crate::texture_view::finish(app, true);
        return;
    }
    app.zoom_window = None;
    app.tools.set_tool(app.tools.active());
    let camera = app.editor.doc().camera;
    if !app.editor.undo() {
        app.message = Some("Nothing to undo.".into());
    } else if camera != app.editor.doc().camera {
        app.camera = app.editor.doc().camera.unwrap_or_default();
    }
}

pub fn redo(app: &mut App3d) {
    app.zoom_window = None;
    app.tools.set_tool(app.tools.active());
    let camera = app.editor.doc().camera;
    if !app.editor.redo() {
        app.message = Some("Nothing to redo.".into());
    } else if camera != app.editor.doc().camera {
        app.camera = app.editor.doc().camera.unwrap_or_default();
    }
}

pub fn erase_selection(app: &mut App3d) {
    let elements = app.editor.selected();
    if elements.is_empty() {
        return;
    }
    if let Err(e) = app.editor.apply(Command::Erase { elements }) {
        app.message = Some(e.to_string());
    }
}

pub fn select_all(app: &mut App3d) {
    app.editor.select_all();
}

pub fn shortcut(c: char) -> Option<ToolKind> {
    Some(match c.to_ascii_lowercase() {
        ' ' => ToolKind::Select,
        'e' => ToolKind::Eraser,
        'l' => ToolKind::Line,
        'a' => ToolKind::Arc,
        'r' => ToolKind::Rectangle,
        'c' => ToolKind::Circle,
        'p' => ToolKind::PushPull,
        'f' => ToolKind::Offset,
        'm' => ToolKind::Move,
        'q' => ToolKind::Rotate,
        's' => ToolKind::Scale,
        't' => ToolKind::TapeMeasure,
        'b' => ToolKind::PaintBucket,
        'o' => ToolKind::Orbit,
        'h' => ToolKind::Pan,
        'z' => ToolKind::Zoom,
        _ => return None,
    })
}

// Native Open/Save panels must run on the AppKit thread.

pub fn enter(app: &mut App3d) {
    if app.paste_place.is_some() {
        crate::object_clipboard::finish(app);
    } else if app.texture_session.is_some() {
        crate::texture_view::finish(app, false);
    } else {
        apply_vcb(app);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Middle,
    Right,
}
#[derive(Clone, Copy, Debug)]
pub enum ViewportEvent {
    Move(DVec2),
    Leave,
    Wheel(f64),
    Button { button: PointerButton, pressed: bool },
}

/// Ordered input shared by desktop and browser hosts. Coordinates are window points.
pub fn mouse_events(app: &mut App3d, events: impl IntoIterator<Item = ViewportEvent>, ui_busy: bool, time: f64) {
    if app.unsaved.active() || app.welcome {
        return;
    }
    for ev in events {
        let over_ui =
            |app: &App3d, p: DVec2| (ui_busy || app.over_panel(p)) && app.camera_drag.is_none() && !app.left_down;
        match ev {
            ViewportEvent::Move(p) => {
                let delta = app.cursor.map(|l| p - l).unwrap_or_default() * app.preferences.orbit_sensitivity;
                app.cursor = Some(p);
                if let Some(drag) = app.camera_drag {
                    let viewport = app.canvas_size();
                    match drag {
                        CameraDrag::Middle if app.held.shift != app.preferences.shift_middle_orbits => {
                            app.camera.pan(delta, viewport)
                        }
                        CameraDrag::Orbit if app.held.shift => app.camera.pan(delta, viewport),
                        CameraDrag::Orbit | CameraDrag::Middle => {
                            let pivot = app.orbit_pivot.unwrap_or(app.camera.target);
                            app.camera.orbit_about(pivot, delta);
                        }
                        CameraDrag::LookAround => app.camera.look_around(delta),
                        CameraDrag::Pan => app.camera.pan(delta, viewport),
                        CameraDrag::Zoom => {
                            let shift = app.held.shift;
                            app.zoom_drag(delta, shift);
                        }
                    }
                } else if !over_ui(app, p) {
                    tool_pointer(app, p, Pointer::Move);
                }
            }
            ViewportEvent::Leave => app.cursor = None,
            ViewportEvent::Wheel(lines) => {
                let Some(p) = app.cursor else { continue };
                if over_ui(app, p) {
                    continue;
                }
                let viewport = app.canvas_size();
                let now = time;
                if app.last_wheel_time.is_none_or(|last| now - last > 0.4) {
                    app.remember_view();
                }
                app.last_wheel_time = Some(now);
                let origin = app.canvas_origin();
                let lines =
                    lines * app.preferences.zoom_sensitivity * if app.preferences.reverse_zoom { -1. } else { 1. };
                app.camera.zoom_at(0.85f64.powf(lines), p - origin, viewport);
            }
            ViewportEvent::Button { button, pressed } => {
                if !pressed && button == PointerButton::Left {
                    app.walking = None;
                }
                let Some(p) = app.cursor else {
                    if !pressed {
                        app.camera_drag = None;
                        app.left_down = false;
                    }
                    continue;
                };
                match (button, pressed) {
                    (PointerButton::Middle, true) if !over_ui(app, p) => {
                        crate::texture_view::pause_drag(app);
                        app.zoom_window = None;
                        app.remember_view();
                        app.orbit_pivot = Some(app.pick_orbit_pivot(p));
                        app.camera_drag = Some(if app.tools.active() == ToolKind::Walk {
                            CameraDrag::LookAround
                        } else {
                            CameraDrag::Middle
                        });
                    }
                    (PointerButton::Middle, false) => app.camera_drag = None,
                    (PointerButton::Right, true) if !over_ui(app, p) => open_context(app, p),
                    (PointerButton::Left, true) if app.context_menu.is_some() && !over_ui(app, p) => {
                        app.context_menu = None;
                    }
                    (PointerButton::Left, true) if !over_ui(app, p) => {
                        app.context_menu = None;
                        if matches!(
                            app.tools.active(),
                            ToolKind::Orbit | ToolKind::Pan | ToolKind::Zoom | ToolKind::LookAround
                        ) {
                            app.remember_view();
                        }
                        match app.tools.active() {
                            ToolKind::Orbit => {
                                app.orbit_pivot = Some(app.pick_orbit_pivot(p));
                                app.camera_drag = Some(CameraDrag::Orbit);
                            }
                            ToolKind::LookAround => app.camera_drag = Some(CameraDrag::LookAround),
                            ToolKind::Pan => app.camera_drag = Some(CameraDrag::Pan),
                            ToolKind::Zoom => app.camera_drag = Some(CameraDrag::Zoom),
                            _ => {
                                let now = time;
                                let clicks = match app.last_click {
                                    Some((t, q, n)) if now - t < 0.4 && q.distance(p) < 6.0 => (n + 1).min(3),
                                    _ => 1,
                                };
                                app.last_click = Some((now, p, clicks));
                                app.left_down = true;
                                tool_pointer(app, p, Pointer::Move);
                                tool_pointer(app, p, Pointer::Down { clicks });
                            }
                        }
                    }
                    (PointerButton::Left, false) => {
                        if app.camera_drag.is_some() {
                            app.camera_drag = None;
                        }
                        if app.left_down {
                            app.left_down = false;
                            tool_pointer(app, p, Pointer::Up);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    // A menu or dialog can close over the model without a pointer move; refresh the hover
    // so the snap marker is not drawn at a stale position.
    if let Some(p) = app.cursor
        && app.hover_at != Some(p)
        && app.camera_drag.is_none()
        && !(ui_busy || app.over_panel(p))
    {
        tool_pointer(app, p, Pointer::Move);
    }
}

pub fn handle_gesture(app: &mut App3d, g: Gesture) {
    let tool = app.tools.active();
    let viewport = app.canvas_size();
    match g {
        Gesture::Tap { pos, count } => {
            app.context_menu = None;
            if !matches!(tool, ToolKind::Orbit | ToolKind::Pan | ToolKind::Zoom | ToolKind::LookAround) {
                tool_pointer(app, pos, Pointer::Move);
                tool_pointer(app, pos, Pointer::Down { clicks: count });
                tool_pointer(app, pos, Pointer::Up);
            }
        }
        Gesture::LongPress(pos) => open_context(app, pos),
        Gesture::DragStart(pos) => {
            let navigation = matches!(tool, ToolKind::Orbit | ToolKind::Pan | ToolKind::Zoom | ToolKind::LookAround);
            let to_tool = app.texture_session.is_some()
                || (!navigation && (tool.takes_drags() || app.touch.shift || app.touch.ctrl));
            app.touch.orbiting = !to_tool;
            if !to_tool {
                if !app.touch.navigation_started {
                    app.remember_view();
                }
                app.touch.navigation_started = true;
                app.orbit_pivot = Some(app.pick_orbit_pivot(pos));
            }
            if to_tool {
                tool_pointer(app, pos, Pointer::Move);
                tool_pointer(app, pos, Pointer::Down { clicks: 1 });
            }
        }
        Gesture::DragMove { pos, delta } => {
            if app.touch.orbiting {
                match tool {
                    ToolKind::LookAround => app.camera.look_around(delta),
                    ToolKind::Pan => app.camera.pan(delta, viewport),
                    ToolKind::Orbit if app.touch.shift => app.camera.pan(delta, viewport),
                    ToolKind::Zoom => {
                        let shift = app.touch.shift;
                        app.zoom_drag(delta, shift);
                    }
                    _ => {
                        let pivot = app.orbit_pivot.unwrap_or(app.camera.target);
                        app.camera.orbit_about(pivot, delta);
                    }
                }
            } else {
                tool_pointer(app, pos, Pointer::Move);
            }
        }
        Gesture::DragEnd(pos) => {
            if !app.touch.orbiting {
                tool_pointer(app, pos, Pointer::Up);
            }
            app.touch.orbiting = false;
        }
        Gesture::DragCancel => {
            if app.texture_session.is_some() {
                crate::texture_view::pause_drag(app);
            } else if !app.touch.orbiting {
                tool_key(app, Key::Escape);
            }
            app.touch.orbiting = false;
        }
        // Two fingers tapping undo, three redo, as in other tablet editors.
        Gesture::MultiTap { fingers: 2 } => undo(app),
        Gesture::MultiTap { fingers: 3 } => redo(app),
        Gesture::MultiTap { .. } => {}
        Gesture::PanZoom { pan, zoom, centre } => {
            app.zoom_window = None;
            if !app.touch.navigation_started {
                app.remember_view();
            }
            app.touch.navigation_started = true;
            app.camera.pan(pan, viewport);
            app.camera.zoom_at(zoom, centre - app.canvas_origin(), viewport);
        }
    }
}

/// Advance collision-aware walking while its pointer gesture is active.
pub fn walk(app: &mut App3d, delta_seconds: f64) {
    if app.tools.active() != ToolKind::Walk || app.camera_drag.is_some() {
        return;
    }
    let Some((anchor, cursor)) = app.walking else {
        return;
    };
    if app.cursor.is_none() && !app.touch.gestures.active() {
        return;
    }
    let offset = cursor - anchor;
    let input = offset / (app.canvas_size().min_element() * 0.25).max(1.0);
    let input = input.clamp(rysmo_math::DVec2::splat(-2.0), rysmo_math::DVec2::splat(2.0));
    let mods = app.modifiers();
    let forward = rysmo_math::DVec3::new(-app.camera.yaw.cos(), -app.camera.yaw.sin(), 0.0);
    let right = forward.cross(rysmo_math::DVec3::Z);
    let vertical = if mods.shift { rysmo_math::DVec3::Z } else { forward };
    let speed = if mods.ctrl { 6.0 } else { 1.5 };
    let delta = (right * input.x - vertical * input.y) * speed * delta_seconds.min(0.1);
    let mut camera = app.camera;
    app.editor.doc().walk_camera(&mut camera, delta, mods.alt, mods.shift);
    app.camera = camera;
    app.eye_height = camera.eye().z - camera.eye_base_z;
}

/// Right-click preserves an existing multi-selection when its target is already selected.
fn open_context(app: &mut App3d, at: DVec2) {
    if app.texture_session.is_none() {
        let hit = app
            .pick_annotation(at)
            .unwrap_or_else(|| app.with_ctx(at, |tools, editor, ctx| tools.pick_full(editor, ctx)));
        if let rysmo_infer::Pick::Element(element) = hit {
            if !app.editor.selection().contains(&element) {
                app.editor.set_selection(vec![element]);
            }
        } else {
            app.editor.set_selection(Vec::new());
        }
    }
    app.context_menu = Some(at);
    app.context_menu_armed = false;
}

#[cfg(test)]
mod context_tests {
    use super::*;
    #[test]
    fn right_click_selects_its_target_without_running_the_active_tool() {
        use rysmo_math::DVec3;
        let mut app = App3d::new(rysmo_model::Editor::new());
        app.editor
            .apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: None })
            .unwrap();
        let face = app.editor.mesh().faces().next().unwrap().0;
        let edge = app.editor.mesh().edges().next().unwrap().0;
        app.set_tool(ToolKind::PushPull);
        let at = app.view().project(DVec3::new(0.45, 0.5, 0.)).unwrap();
        let before = app.editor.doc().clone();
        open_context(&mut app, at);
        assert_eq!(app.editor.selected(), vec![Element::Face(face)]);
        assert_eq!(app.tools.active(), ToolKind::PushPull);
        app.editor.set_selection(vec![Element::Face(face), Element::Edge(edge)]);
        open_context(&mut app, at);
        assert_eq!(app.editor.selection().len(), 2);
        assert_eq!(&before, app.editor.doc());
    }
}

/// Keyboard events from egui hosts, preserving event order and each chord's modifiers.
pub fn egui_keyboard(app: &mut App3d, events: &[egui::Event], held: egui::Modifiers, wants_keyboard: bool) {
    let was = app.held;
    app.held = rysmo_tools::Modifiers { shift: held.shift, ctrl: held.command || held.ctrl, alt: held.alt };
    if app.unsaved.active() || app.welcome {
        return;
    }
    if events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::F1, pressed: true, .. })) {
        crate::help::open_current(app);
    }
    let save_as = egui_save_shortcut(events);
    if let Some(save_as) = save_as {
        // Saving is global in desktop editors, including immediately after a
        // menu command leaves an egui widget holding keyboard focus.
        crate::files::save(app, save_as);
    }
    if wants_keyboard {
        if app.command_search.open && was.shift && !held.shift {
            app.tools.release_shift_lock();
        }
        return;
    }
    let command_shortcut = egui_command_shortcut(events);
    if was.shift != held.shift {
        tool_key(app, Key::Shift(held.shift));
    }
    for event in events {
        match event {
            egui::Event::Copy => crate::object_clipboard::copy(app, false),
            egui::Event::Cut => crate::object_clipboard::copy(app, true),
            egui::Event::Paste(_) => crate::object_clipboard::paste(app, held.shift),
            egui::Event::Key { key, pressed: true, modifiers, repeat, .. } => {
                if save_as.is_some() && *key == egui::Key::S && !modifiers.alt && !repeat {
                    continue;
                }
                if modifiers.command && !modifiers.alt && !repeat {
                    // Some hosts send both a key and a semantic clipboard event.
                    if events.iter().any(|event| {
                        matches!(
                            (key, event),
                            (egui::Key::C, egui::Event::Copy)
                                | (egui::Key::X, egui::Event::Cut)
                                | (egui::Key::V, egui::Event::Paste(_))
                        )
                    }) {
                        continue;
                    }
                    match key {
                        egui::Key::C => crate::object_clipboard::copy(app, false),
                        egui::Key::X => crate::object_clipboard::copy(app, true),
                        egui::Key::V => crate::object_clipboard::paste(app, modifiers.shift),
                        egui::Key::D => crate::object_clipboard::duplicate(app),
                        egui::Key::Z if modifiers.shift => redo(app),
                        egui::Key::Z => undo(app),
                        egui::Key::Y => redo(app),
                        egui::Key::A => select_all(app),
                        egui::Key::S => crate::files::save(app, modifiers.shift),
                        egui::Key::O => crate::unsaved::request(app, crate::unsaved::Action::Open),
                        egui::Key::N => crate::unsaved::request(app, crate::unsaved::Action::New),
                        egui::Key::W if modifiers.shift => app.set_tool(ToolKind::ZoomWindow),
                        _ => {}
                    }
                    continue;
                }
                if modifiers.command || modifiers.alt {
                    continue;
                }
                match key {
                    egui::Key::S if modifiers.shift && app.vcb.is_empty() => crate::command_search::open(app),
                    egui::Key::Escape => {
                        if app.vcb.is_empty() {
                            tool_key(app, Key::Escape);
                            app.context_menu = None;
                        }
                        app.vcb.clear();
                        app.message = None;
                    }
                    egui::Key::Enter => enter(app),
                    egui::Key::Backspace => {
                        app.vcb.pop();
                    }
                    egui::Key::Delete if app.vcb.is_empty() => erase_selection(app),
                    egui::Key::ArrowRight => tool_key(app, Key::Right),
                    egui::Key::ArrowLeft => tool_key(app, Key::Left),
                    egui::Key::ArrowUp => tool_key(app, Key::Up),
                    egui::Key::ArrowDown => tool_key(app, Key::Down),
                    _ => {}
                }
            }
            egui::Event::Text(text) if !held.command && !held.alt => {
                for c in text.chars().filter(|c| !c.is_control()) {
                    if app.vcb.is_empty() {
                        if c == 'S' {
                            continue;
                        } // Shift+S opens command search above.
                        if c == 'Z' {
                            app.zoom_extents();
                            continue;
                        }
                        if c.eq_ignore_ascii_case(&'g') {
                            crate::actions::run(app, crate::actions::Action::MakeComponent);
                            continue;
                        }
                        if let Some(kind) = shortcut(c) {
                            app.set_tool(kind);
                            continue;
                        }
                        if c == ' ' {
                            continue;
                        }
                    }
                    app.vcb.push(c);
                }
            }
            _ => {}
        }
    }
    // Handle command shortcuts before toggling the modelling modifier so Ctrl+Z,
    // Ctrl+S, and similar commands cannot arm copy mode.
    if !was.ctrl && app.held.ctrl && !command_shortcut && !app.unsaved.active() && !app.welcome {
        app.ctrl_toggle = !app.ctrl_toggle;
    }
}

fn egui_command_shortcut(events: &[egui::Event]) -> bool {
    if egui_save_shortcut(events).is_some() {
        return true;
    }
    events.iter().any(|event| match event {
        egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) => true,
        egui::Event::Key { key, pressed: true, modifiers, repeat: false, .. }
            if modifiers.command && !modifiers.alt =>
        {
            matches!(
                key,
                egui::Key::C
                    | egui::Key::X
                    | egui::Key::V
                    | egui::Key::D
                    | egui::Key::Z
                    | egui::Key::Y
                    | egui::Key::A
                    | egui::Key::S
                    | egui::Key::O
                    | egui::Key::N
            ) || (*key == egui::Key::W && modifiers.shift)
        }
        _ => false,
    })
}

fn egui_save_shortcut(events: &[egui::Event]) -> Option<bool> {
    events.iter().find_map(|event| match event {
        egui::Event::Key { key: egui::Key::S, pressed: true, modifiers, repeat: false, .. }
            if (modifiers.command || modifiers.ctrl) && !modifiers.alt =>
        {
            Some(modifiers.shift)
        }
        _ => None,
    })
}

#[cfg(test)]
mod egui_host_tests {
    use super::*;

    #[test]
    fn advertised_tool_shortcuts_route_to_the_matching_tool() {
        let mut app = App3d::new(rysmo_model::Editor::new());
        app.welcome = false;
        for tool in ToolKind::ALL {
            match tool.shortcut() {
                "Space" => {
                    egui_keyboard(&mut app, &[egui::Event::Text(" ".into())], egui::Modifiers::NONE, false);
                }
                shortcut_text if shortcut_text.len() == 1 => {
                    let key = shortcut_text.chars().next().unwrap().to_ascii_lowercase();
                    egui_keyboard(&mut app, &[egui::Event::Text(key.to_string())], egui::Modifiers::NONE, false);
                }
                "Ctrl+Shift+W" => {
                    let command = egui::Modifiers { ctrl: true, command: true, shift: true, ..Default::default() };
                    egui_keyboard(&mut app, &[press(egui::Key::W, command)], command, false);
                }
                "" => continue,
                other => panic!("unhandled shortcut label {other:?} for {tool:?}"),
            }
            assert_eq!(app.tools.active(), tool, "shortcut {} for {tool:?}", tool.shortcut());
        }
    }

    fn press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }
    #[test]
    fn queued_command_chords_work_after_modifiers_are_released() {
        let mut app = App3d::new(rysmo_model::Editor::new());
        app.welcome = false;
        app.editor
            .apply(Command::DrawRectangle {
                corner: rysmo_math::DVec3::ZERO,
                u: rysmo_math::DVec3::X,
                v: rysmo_math::DVec3::Y,
                facing: None,
            })
            .unwrap();
        let doc = app.editor.doc().clone();
        let command = egui::Modifiers { command: true, ctrl: true, ..Default::default() };
        egui_keyboard(&mut app, &[press(egui::Key::Z, command)], egui::Modifiers::NONE, false);
        assert_ne!(app.editor.doc(), &doc);
        egui_keyboard(&mut app, &[press(egui::Key::Y, command)], egui::Modifiers::NONE, false);
        assert_eq!(app.editor.doc(), &doc);
        egui_keyboard(&mut app, &[press(egui::Key::A, command)], egui::Modifiers::NONE, false);
        assert!(!app.editor.selection().is_empty());
        egui_keyboard(&mut app, &[press(egui::Key::C, command)], egui::Modifiers::NONE, false);
        assert!(app.object_clipboard.is_some());
        // Native egui emits semantic clipboard events instead of key presses;
        // browser hosts can emit both. Cutting must preserve the first snapshot.
        egui_keyboard(&mut app, &[press(egui::Key::X, command), egui::Event::Cut], egui::Modifiers::NONE, false);
        assert!(app.object_clipboard.is_some());
        assert_ne!(app.editor.doc(), &doc);
        egui_keyboard(&mut app, &[press(egui::Key::Z, command)], egui::Modifiers::NONE, false);
        assert_eq!(app.editor.doc(), &doc);
    }
    #[test]
    fn text_focus_prevents_editor_shortcuts() {
        let mut app = App3d::new(rysmo_model::Editor::new());
        app.welcome = false;
        egui_keyboard(&mut app, &[egui::Event::Text("r".into())], egui::Modifiers::NONE, true);
        assert_eq!(app.tools.active(), ToolKind::Select);
        egui_keyboard(&mut app, &[egui::Event::Text("r".into())], egui::Modifiers::NONE, false);
        assert_eq!(app.tools.active(), ToolKind::Rectangle);
        egui_keyboard(&mut app, &[egui::Event::Text("2,1".into())], egui::Modifiers::NONE, false);
        assert_eq!(app.vcb, "2,1");
    }

    #[test]
    fn save_shortcut_remains_global_while_an_egui_text_widget_has_focus() {
        let command = egui::Modifiers { command: true, ctrl: true, ..Default::default() };
        let save = [press(egui::Key::S, command)];
        let save_as = [press(egui::Key::S, egui::Modifiers { shift: true, ..command })];
        let control_only = [press(egui::Key::S, egui::Modifiers { ctrl: true, ..Default::default() })];
        let alt_save = [press(egui::Key::S, egui::Modifiers { alt: true, ..command })];

        assert_eq!(egui_save_shortcut(&save), Some(false));
        assert_eq!(egui_save_shortcut(&save_as), Some(true));
        assert_eq!(egui_save_shortcut(&control_only), Some(false));
        assert_eq!(egui_save_shortcut(&alt_save), None);
    }

    #[test]
    fn standalone_ctrl_toggles_modelling_modifier_but_command_shortcuts_do_not() {
        let mut app = App3d::new(rysmo_model::Editor::new());
        app.welcome = false;
        egui_keyboard(&mut app, &[], egui::Modifiers { ctrl: true, command: true, ..Default::default() }, false);
        assert!(app.ctrl_toggle, "a standalone Ctrl press enables the model modifier");

        app.ctrl_toggle = false;
        let command = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        egui_keyboard(&mut app, &[press(egui::Key::Z, command)], command, false);
        assert!(!app.ctrl_toggle, "Ctrl+Z must not arm the modelling modifier");
    }

    #[test]
    fn ctrl_pressed_while_text_input_has_focus_does_not_toggle_modelling_modifier() {
        let mut app = App3d::new(rysmo_model::Editor::new());
        app.welcome = false;
        let command = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        egui_keyboard(&mut app, &[], command, true);
        assert!(app.held.ctrl, "modifier state remains available to the host");
        assert!(!app.ctrl_toggle, "focused text input keeps Ctrl away from modelling mode");
    }
}
