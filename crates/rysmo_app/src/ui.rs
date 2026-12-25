//! Editor chrome: top menus, the left tool shelf, the status bar with the VCB,
//! the inference marker and tooltip by the cursor, the context menu, and
//! on touch screens the Shift and Ctrl toggles.

use rysmo_infer::Kind;
use rysmo_math::DVec2;
use rysmo_model::Command;
use rysmo_tools::{Key, ToolKind};

use crate::actions::{self, Action};
use crate::files;
use crate::input::{apply_vcb, redo, tool_key, undo};
use crate::menu::{self, glyph as g};
use crate::panels;
use crate::state::App3d;

/// The system that lays out the editor's panels and windows.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Panels;

pub(crate) use rysmo_ui::toolbar::{LEFT_TOOLS, Slot, TOP_TOOLS};

/// A shared button implementation keeps selection and hover consistent in both toolbars.
pub(crate) fn slot_button(ui: &mut egui::Ui, app: &mut App3d, slot: &Slot, icon_size: f32) {
    match slot {
        Slot::Tool(kind) => {
            let active = app.tools.active() == *kind
                && app.smoove.is_none()
                && app.terrain.is_none()
                && app.flip.is_none()
                && app.detail.is_none()
                && app.stamp.is_none()
                && app.drape.is_none()
                && app.section_placing.is_none()
                && app.text3d.is_none()
                && app.text_creation.is_none();
            let r = crate::icons::button(ui, crate::icons::Icon::Tool(*kind), active, icon_size)
                .on_hover_text(format!("{} ({})", kind.name(), kind.shortcut()));
            if r.clicked() {
                app.set_tool(*kind);
            }
        }
        Slot::Action(action) => {
            let active = (*action == Action::Drape && app.drape.is_some())
                || (*action == Action::Stamp && app.stamp.is_some())
                || (*action == Action::SectionPlane && app.section_placing.is_some())
                || (*action == Action::AddDetail && app.detail.is_some())
                || (*action == Action::FlipEdge && app.flip.is_some())
                || (*action == Action::Smoove && app.smoove.is_some())
                || (*action == Action::TerrainGrid && app.terrain.is_some());
            if crate::icons::button(ui, crate::icons::Icon::Action(*action), active, icon_size)
                .on_hover_text(action.label())
                .clicked()
            {
                actions::run(app, *action);
            }
        }
        Slot::Extents => {
            if crate::icons::button(ui, crate::icons::Icon::Extents, false, icon_size)
                .on_hover_text("Zoom Extents (Shift+Z)")
                .clicked()
            {
                app.zoom_extents();
            }
        }
        Slot::Gap => {
            ui.add_space(8.);
        }
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
fn fill_native_backdrop(ctx: &egui::Context, root: &egui::Ui) {
    let viewport = ctx.viewport_rect();
    ctx.layer_painter(egui::LayerId::background()).with_clip_rect(viewport).rect_filled(
        viewport,
        0.,
        root.visuals().panel_fill,
    );
}

/// The brand mark and the menus in one row.
fn menu_bar(ui: &mut egui::Ui, app: &mut App3d) {
    if crate::brand::image(ui, 18.).interact(egui::Sense::click()).on_hover_text("About Rysmo").clicked() {
        app.show_about = true;
    }
    egui::MenuBar::new()
        .style(|style: &mut egui::Style| {
            menu::style(style);
            style.spacing.button_padding = egui::vec2(8., 3.);
            style.spacing.item_spacing.x = 2.;
            style.spacing.interact_size = egui::vec2(0., 26.);
            style.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(14.));
            let visuals = &mut style.visuals.widgets;
            visuals.inactive.bg_fill = egui::Color32::TRANSPARENT;
            visuals.inactive.bg_stroke = egui::Stroke::NONE;
            visuals.inactive.corner_radius = egui::CornerRadius::same(4);
            visuals.hovered.bg_fill = style.visuals.faint_bg_color;
            visuals.hovered.bg_stroke = egui::Stroke::NONE;
            visuals.hovered.corner_radius = egui::CornerRadius::same(4);
            visuals.open.bg_fill = style.visuals.faint_bg_color;
            visuals.open.bg_stroke = egui::Stroke::NONE;
            visuals.open.corner_radius = egui::CornerRadius::same(4);
        })
        .config(egui::containers::menu::MenuConfig::new().style(menu::style))
        .ui(ui, |ui| menus(ui, app));
}

/// Whether the editor draws the title bar of its window; a browser page and a phone have none.
fn draws_titlebar(ctx: &egui::Context) -> bool {
    #[cfg(test)]
    if ctx.data(|data| data.get_temp::<()>(egui::Id::unique("rysmo-no-titlebar"))).is_some() {
        return false;
    }
    let _ = ctx;
    !cfg!(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
fn native_titlebar(root: &mut egui::Ui, app: &mut App3d) {
    egui::Panel::top("native-titlebar")
        .show_separator_line(false)
        .frame(egui::Frame::new().fill(egui::Color32::TRANSPARENT).inner_margin(egui::Margin::ZERO))
        .show(root, |ui| {
            let height = 36.;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0., ui.visuals().panel_fill);
            painter.line_segment(
                [egui::pos2(rect.left(), rect.bottom() - 0.5), egui::pos2(rect.right(), rect.bottom() - 0.5)],
                egui::Stroke::new(1., ui.visuals().widgets.noninteractive.bg_stroke.color.gamma_multiply(0.38)),
            );

            // Register the drag surface first so menu and window-control widgets drawn
            // later keep their own clicks. Double-click zoom works across the whole bar.
            crate::titlebar::drag_area(ui, rect);
            let maximized = ui.ctx().input(|input| input.viewport().maximized.unwrap_or(false));
            let right_edge = crate::titlebar::controls(ui, rect, maximized);
            let left_edge = rect.left() + 10. + crate::titlebar::traffic_light_inset(ui.ctx());
            let menu_rect = egui::Rect::from_min_max(
                egui::pos2(left_edge, rect.top()),
                egui::pos2((right_edge - 88.).max(left_edge), rect.bottom()),
            );
            let mut menu_ui = ui.new_child(
                egui::UiBuilder::new().max_rect(menu_rect).layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            menu_ui.set_clip_rect(menu_rect);
            menu_bar(&mut menu_ui, app);

            // Keep the title centred in the actual free span. Long names are clipped
            // before reaching the menus or controls, never painted over them.
            let room_left = left_edge + 390.;
            let room = egui::Rect::from_min_max(
                egui::pos2(room_left, rect.top()),
                egui::pos2(right_edge - 12., rect.bottom()),
            );
            if room.width() > 80. {
                let title = app.document_title();
                let galley =
                    painter.layout_no_wrap(title, egui::FontId::proportional(12.), ui.visuals().weak_text_color());
                let width = galley.size().x.min(room.width());
                let x = (rect.center().x - width / 2.).clamp(room.left(), room.right() - width);
                painter.with_clip_rect(room).galley(
                    egui::pos2(x, rect.center().y - galley.size().y / 2.),
                    galley,
                    ui.visuals().weak_text_color(),
                );
            }
        });
}

/// Inner height of toolbar trays: a 20-point icon button.
const TRAY_HEIGHT: f32 = 34.;

/// A frameless icon button for search and sidebar controls.
fn tray_icon(ui: &mut egui::Ui, glyph: &str, label: &str, icon_size: f32, selected: bool) -> egui::Response {
    let response = ui.add(egui::Button::new("").frame(false).min_size(egui::Vec2::splat(TRAY_HEIGHT)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let color = crate::icons::chrome(ui, &response, selected);
    let font = egui::FontId::new(icon_size, egui::FontFamily::Name("phosphor".into()));
    let galley = ui.painter().layout_no_wrap(glyph.to_owned(), font, color);
    // Center the visible glyph rather than the font's line box.
    let origin = response.rect.center() - galley.mesh_bounds.center().to_vec2();
    ui.painter().galley(origin, galley, color);
    response.on_hover_text(label)
}

/// Width of the left tool shelf: its icon grid plus modest side insets.
fn palette_tray_width(columns: usize, touch: bool) -> f32 {
    let icon = if touch { 26. } else { 22. } + 14.;
    columns as f32 * icon + (columns - 1) as f32 * 2. + 8.
}

/// Compact two-column tool shelf with separators between tool families.
fn tool_palette(ui: &mut egui::Ui, app: &mut App3d, columns: usize) {
    let icon_size = if app.touch.enabled { 26. } else { 22. };
    for (group, slots) in LEFT_TOOLS.split(|slot| matches!(slot, Slot::Gap)).enumerate() {
        if group > 0 {
            ui.add_space(5.);
            let rect = ui.available_rect_before_wrap();
            ui.painter().hline(
                rect.x_range().shrink(4.),
                ui.cursor().min.y + 0.5,
                egui::Stroke::new(1., ui.visuals().widgets.noninteractive.bg_stroke.color.gamma_multiply(0.35)),
            );
            ui.add_space(7.);
        }
        egui::Grid::new(("tool-group", group))
            .num_columns(columns)
            .min_col_width(icon_size + 14.)
            .spacing(egui::vec2(2., 2.))
            .show(ui, |ui| {
                for (index, slot) in slots.iter().enumerate() {
                    slot_button(ui, app, slot, icon_size);
                    if (index + 1) % columns == 0 {
                        ui.end_row();
                    }
                }
                if slots.len() % columns != 0 {
                    ui.end_row();
                }
            });
    }
}

/// The frame of the editor's chrome panels: one fill, no edge lines.
fn chrome_frame(ui: &egui::Ui, x: i8, y: i8) -> egui::Frame {
    egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(egui::Margin::symmetric(x, y))
}

fn selection_status(ui: &mut egui::Ui, app: &mut App3d) {
    let status_button_size = egui::vec2(0., 24.);
    let selected = app.editor.selection().len();
    if ui.add(egui::Button::new(format!("{selected} selected")).min_size(status_button_size)).clicked() {
        app.show_entity_info = true;
        app.inspector_tab = 1;
    }
    if ui
        .add(egui::Button::new(app.editor.doc().units.suffix()).min_size(status_button_size))
        .on_hover_text("Model units")
        .clicked()
    {
        app.show_settings = true;
        app.settings_tab = 1;
    }
}

// Native Open/Save panels must run on the AppKit thread.

/// Draw the shared editor chrome with an optional viewport texture below its overlays.
pub fn show(ctx: &egui::Context, app: &mut App3d, viewport_texture: Option<egui::TextureId>, preparing: bool) {
    if !crate::theme::fonts_ready(ctx) {
        ctx.request_repaint();
        return;
    }
    crate::preferences::begin(ctx, app);
    if crate::welcome::show(ctx, app) {
        #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
        {
            let root = egui::Ui::new(
                ctx.clone(),
                egui::Id::unique("welcome-chrome-root"),
                egui::UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(ctx.content_rect()),
            );
            fill_native_backdrop(ctx, &root);
        }
        crate::preferences::end(ctx, app);
        return;
    }
    let touch = app.touch.enabled;
    // egui panels live in a parent Ui; this one spans the window.
    let mut root = egui::Ui::new(
        ctx.clone(),
        egui::Id::unique("root"),
        egui::UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(ctx.content_rect()),
    );
    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    fill_native_backdrop(ctx, &root);
    let mut rects = Vec::new();

    if touch {
        crate::tablet::chrome(ctx, &mut root, app, &mut rects);
    } else {
        crate::theme::undock(ctx);
        let titlebar = draws_titlebar(ctx);
        #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
        if titlebar {
            native_titlebar(&mut root, app);
        }
        let top = egui::Panel::top("menu")
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(root.visuals().panel_fill).inner_margin(egui::Margin::symmetric(10, 4)))
            .show(&mut root, |ui| {
                if !titlebar {
                    ui.horizontal(|ui| menu_bar(ui, app));
                }
                crate::documents::panel(ui, app);
                ui.add_space(2.);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    let controls_width = 2. * TRAY_HEIGHT + 4.;
                    let tools_width = (ui.available_width() - controls_width - ui.spacing().item_spacing.x).max(0.);
                    let tools_size = egui::vec2(tools_width, TRAY_HEIGHT + 6.);
                    ui.allocate_ui_with_layout(
                        tools_size,
                        egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
                        |ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(0., 2.);
                            ui.set_min_width(tools_width);
                            let slot_width = TRAY_HEIGHT;
                            let row_capacity = ((ui.available_width() / slot_width) as usize).max(1);
                            for (group, slots) in TOP_TOOLS.split(|slot| matches!(slot, Slot::Gap)).enumerate() {
                                if group > 0 {
                                    ui.add_space(3.);
                                    ui.separator();
                                    ui.add_space(3.);
                                }
                                for row in slots.chunks(row_capacity) {
                                    let width = row.len() as f32 * slot_width;
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(width, TRAY_HEIGHT + 6.),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 0.;
                                            for slot in row {
                                                slot_button(ui, app, slot, 20.);
                                            }
                                        },
                                    );
                                }
                            }
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(controls_width, TRAY_HEIGHT + 6.),
                        egui::Layout::right_to_left(egui::Align::Min),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 0.;
                            if tray_icon(ui, menu::glyph::MAGNIFYING_GLASS, "Search commands (Shift+S)", 20., false)
                                .clicked()
                            {
                                crate::command_search::open(app);
                            }
                            let panel_open = crate::tablet::sidebar_open(app);
                            let text = if panel_open { "Hide panel" } else { "Show panel" };
                            if tray_icon(ui, menu::glyph::SIDEBAR_SIMPLE, text, 23., panel_open).clicked() {
                                crate::tablet::toggle_sidebar(app, ui.ctx());
                            }
                        },
                    );
                });
            });
        rects.push(top.response.rect);
        if !app.editor.doc().scenes.is_empty() {
            let tabs = egui::Panel::top("scenes")
                .show_separator_line(false)
                .frame(chrome_frame(&root, 10, 4))
                .show(&mut root, |ui| crate::scene_panel::tabs(ui, app));
            rects.push(tabs.response.rect);
        }

        if app.preferences.tool_panel && crate::tool_panel::has_options(app) {
            let options = egui::Panel::top("tool-options")
                .show_separator_line(false)
                .frame(chrome_frame(&root, 10, 4))
                .show(&mut root, |ui| crate::tool_panel::panel(ui, app));
            rects.push(options.response.rect);
        }
        let bottom = egui::Panel::bottom("status").show_separator_line(false).frame(chrome_frame(&root, 10, 5)).show(
            &mut root,
            |ui| {
                if touch {
                    ui.horizontal(|ui| {
                        for (label, which) in [("Shift", 0), ("Ctrl", 1), ("Alt", 2)] {
                            let on = [app.touch.shift, app.touch.ctrl, app.touch.alt][which];
                            let b = egui::Button::new(egui::RichText::new(label).size(16.0))
                                .selected(on)
                                .min_size(egui::vec2(56.0, 32.0));
                            if ui.add(b).clicked() {
                                match which {
                                    0 => {
                                        app.touch.shift = !on;
                                        tool_key(app, Key::Shift(!on));
                                    }
                                    1 => app.touch.ctrl = !on,
                                    _ => app.touch.alt = !on,
                                }
                            }
                        }
                    });
                }
                let mut selection_in_row = false;
                // A row of its own height: `horizontal_centered` would fill the panel's height
                // from the last frame, so a panel grown by a wrapped second row never shrank back.
                let row = egui::vec2(ui.available_width(), 30.);
                ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_height(30.);
                    let status = app.status();
                    let (vcb_label, hint) = measurement_label(app);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let field_width: f32 =
                            if matches!(app.tools.active(), ToolKind::Rectangle | ToolKind::RotatedRectangle) {
                                270.
                            } else {
                                170.
                            };
                        let edit = crate::theme::singleline(&mut app.vcb)
                            .background_color(ui.visuals().extreme_bg_color)
                            .hint_text(hint)
                            .desired_width(field_width.min((ui.available_width() * 0.4).max(90.)))
                            .font(egui::TextStyle::Monospace);
                        let r = ui.add(edit);
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            apply_vcb(app);
                        }
                        ui.label(vcb_label);
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.label(app.tools.active().name());
                            if ui.available_width() > 420. {
                                selection_status(ui, app);
                                selection_in_row = true;
                            }
                            if app.editor.is_dirty() {
                                ui.label(egui::RichText::new("●").color(crate::theme::ACCENT))
                                    .on_hover_text("Unsaved changes");
                            }
                            if app.message.is_some()
                                && ui
                                    .add(egui::Button::new("×").min_size(egui::vec2(24., 24.)))
                                    .on_hover_text("Dismiss message")
                                    .clicked()
                            {
                                app.message = None;
                            }
                            #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
                            crate::native_files::indicator(ui, app);
                            #[cfg(target_arch = "wasm32")]
                            crate::web::open_indicator(ui, app);
                            if preparing {
                                ui.spinner();
                                ui.label("Preparing surfaces…");
                            }
                            ui.add(egui::Label::new(&status).truncate()).on_hover_text(&status);
                        });
                    });
                });
                if !selection_in_row {
                    ui.horizontal(|ui| selection_status(ui, app));
                }
            },
        );
        rects.push(bottom.response.rect);
        let columns = if root.available_rect_before_wrap().height() < if touch { 410. } else { 370. } { 4 } else { 2 };
        let palette_width = palette_tray_width(columns, touch) + 12.;
        let palette = egui::Panel::left("tool-palette")
            .show_separator_line(false)
            .frame(chrome_frame(&root, 6, 6))
            .default_size(palette_width)
            .size_range(palette_width..=palette_width)
            .resizable(false)
            .show(&mut root, |ui| {
                tool_palette(ui, app, columns);
            });
        rects.push(palette.response.rect);
        crate::tablet::desktop_sidebar(&mut root, app, &mut rects);
    }
    let canvas = root.available_rect_before_wrap();
    crate::theme::set_model_area(ctx, canvas);
    crate::features::photo::canvas(ctx, &mut root, canvas, app);
    if let Some(texture) = viewport_texture {
        root.painter().image(
            texture,
            canvas,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            egui::Color32::WHITE,
        );
    }
    if app.show_entity_info {
        let mut open = true;
        let inspector = crate::theme::window("Inspector")
            .id(egui::Id::unique("floating-inspector"))
            .open(&mut open)
            .default_pos(egui::pos2((canvas.right() - 336.).max(canvas.left() + 8.), canvas.top() + 8.))
            .default_size(egui::vec2(320., (canvas.height() * 0.75).clamp(180., 520.)))
            .min_size(egui::vec2(280., 180.))
            .resizable(true)
            .vscroll(true)
            .constrain_to(canvas.shrink(8.))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (index, label) in ["Model", "Properties"].iter().enumerate() {
                        if crate::icons::tab(ui, label, app.inspector_tab == index).clicked() {
                            app.inspector_tab = index;
                            app.entity_edit_revision = None;
                            app.text_edit = None;
                        }
                    }
                });
                ui.separator();
                match app.inspector_tab {
                    1 => panels::entity_info_ui(ui, app),
                    _ => {
                        ui.heading("Model");
                        match app.model_geometry_counts() {
                            Ok(counts) => ui.label(format!("{} faces · {} edges", counts.faces, counts.edges)),
                            Err(error) => ui.label(format!("Model geometry unavailable: {error}")),
                        };
                        ui.add_space(8.);
                        if ui.button("Tags").clicked() {
                            app.show_tags = true;
                        }
                        if ui.button("Section Planes").clicked() {
                            app.show_sections = true;
                        }
                        ui.separator();
                        if ui.button("Components").clicked() {
                            app.show_components = true;
                        }
                        crate::component_panel::outliner(ui, app);
                    }
                }
            });
        if let Some(inspector) = inspector {
            rects.push(inspector.response.rect);
        }
        app.show_entity_info = open;
    }
    if !app.show_entity_info {
        app.entity_edit_revision = None;
        app.text_edit = None;
    }
    app.canvas = Some((
        DVec2::new(canvas.min.x as f64, canvas.min.y as f64),
        DVec2::new(canvas.width() as f64, canvas.height() as f64),
    ));
    app.ui_rects = rects
        .iter()
        .map(|r| (DVec2::new(r.min.x as f64, r.min.y as f64), DVec2::new(r.max.x as f64, r.max.y as f64)))
        .collect();

    crate::portable_files::panel(ctx, app);
    crate::texture_view::panel(ctx, app);
    if let Some(at) = app.context_menu {
        let mut close = false;
        let mut open = true;
        let popup = egui::Popup::new(
            egui::Id::unique("context-menu"),
            ctx.clone(),
            egui::pos2(at.x as f32, at.y as f32),
            egui::LayerId::background(),
        );
        // A menu flipped above the pointer would take the opening button's release
        // for a click outside it.
        let popup =
            if app.context_menu_armed { popup } else { popup.close_behavior(egui::PopupCloseBehavior::IgnoreClicks) };
        popup
            .open_bool(&mut open)
            .kind(egui::PopupKind::Menu)
            .layout(egui::Layout::top_down_justified(egui::Align::Min))
            .show(|ui| {
                menu::style(ui.style_mut());
                ui.set_min_width(260.);
                ui.strong(if app.editor.selection().is_empty() { "Model" } else { "Selection" });
                ui.separator();
                egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 40.).max(80.)).show(ui, |ui| {
                    close = actions::menu(ui, app);
                });
            });
        if close || !open {
            app.context_menu = None;
            // egui gives keyboard focus to a menu item when it is activated.
            // The browser canvas can remain DOM-focused while egui still reports
            // keyboard capture, which then drops editor shortcuts such as Save As.
            if let Some(focused) = ctx.memory(|memory| memory.focused()) {
                ctx.memory_mut(|memory| memory.surrender_focus(focused));
            }
        }
        if !ctx.input(|i| i.pointer.any_down()) {
            app.context_menu_armed = true;
        }
    }

    if !ctx.input(|i| i.pointer.any_down()) {
        app.camera_setting_editing = false;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if std::env::var_os("RYSMO_SCREENSHOT").is_some() && std::env::var_os("RYSMO_TEXTURE_PIN_PREVIEW").is_some() {
        crate::theme::window("Texture position")
            .default_pos(egui::pos2(100., 160.))
            .default_width(360.)
            .resizable(false)
            .show(ctx, |ui| {
                let mut placement = rysmo_model::TexturePlacement {
                    pins: Some([[0., 0.], [1., 0.], [1.3, 1.], [0.1, 0.8]]),
                    ..Default::default()
                };
                crate::texture_pins::controls(ui, &mut placement);
            });
    }
    #[cfg(not(target_arch = "wasm32"))]
    if std::env::var_os("RYSMO_SCREENSHOT").is_some() && std::env::var_os("RYSMO_ICON_PREVIEW").is_some() {
        crate::theme::window("Rysmo tool icons")
            .default_pos(egui::pos2(180., 40.))
            .default_size(egui::vec2(1080., 700.))
            .resizable(false)
            .collapsible(false)
            .vscroll(true)
            .show(ctx, |ui| {
                egui::Grid::new("icon-preview-grid")
                    .num_columns(8)
                    .min_col_width(112.)
                    .spacing(egui::vec2(12., 8.))
                    .show(ui, |ui| {
                        let mut count = 0;
                        for tool in rysmo_tools::ToolKind::ALL {
                            ui.vertical_centered(|ui| {
                                let _ = crate::icons::button(ui, crate::icons::Icon::Tool(tool), false, 40.);
                                ui.small(tool.name());
                            });
                            count += 1;
                            if count % 8 == 0 {
                                ui.end_row();
                            }
                        }
                        for action in actions::Action::ALL {
                            let icon = crate::icons::Icon::Action(*action);
                            let label = action.label();
                            ui.vertical_centered(|ui| {
                                let _ = crate::icons::button(ui, icon, false, 40.);
                                ui.small(label);
                            });
                            count += 1;
                            if count % 8 == 0 {
                                ui.end_row();
                            }
                        }
                    });
            });
    }
    crate::mirror::panel(ctx, app);
    crate::solid_tools::panel(ctx, app);
    crate::features::panels(ctx, app);
    crate::print_check::panel(ctx, app);
    crate::fillet::panel(ctx, app);
    crate::divide::panel(ctx, app);
    crate::path_array::panel(ctx, app);
    crate::curve_points::panel(ctx, app);
    crate::similar::panel(ctx, app);
    crate::solid_check::panel(ctx, app);
    crate::object_clipboard::panel(ctx, app);
    panels::materials(ctx, app);
    panels::tags(ctx, app);
    panels::settings(ctx, app);
    crate::help::panel(ctx, app);
    crate::section_panel::panel(ctx, app);
    crate::scene_panel::panel(ctx, app);
    crate::component_panel::panel(ctx, app);
    crate::component_panel::rename_panel(ctx, app);

    crate::command_search::panel(ctx, app);
    panels::resize_confirmation(ctx, app);
    crate::unsaved::panel(ctx, app);
    if app.drape.as_ref().is_some_and(|d| !d.valid(app)) {
        app.drape = None;
    }
    if app.stamp.as_ref().is_some_and(|d| !d.valid(&app.editor)) {
        app.stamp = None;
    }
    if app.detail.as_ref().is_some_and(|d| !d.valid(app)) {
        app.detail = None;
    }
    if app.flip.as_ref().is_some_and(|s| !s.valid(app)) {
        app.flip = None;
    }
    if app.smoove.as_ref().is_some_and(|d| !d.valid(app)) {
        app.smoove = None;
    }
    if app.terrain.as_ref().is_some_and(|d| !d.valid(app)) {
        app.terrain = None;
    }
    crate::text_tool::panel(ctx, app);
    crate::text3d_tool::panel(ctx, app);

    if let (true, Some((port, token))) = (app.show_mcp, app.mcp.clone()) {
        let mut open = true;
        crate::theme::window("MCP server").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.label(format!("Listening on 127.0.0.1:{port}. Requests must carry this token:"));
            ui.horizontal(|ui| {
                let mut shown = token.clone();
                ui.add(crate::theme::singleline(&mut shown).font(egui::TextStyle::Monospace).desired_width(280.0));
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(token.clone());
                }
            });
            let command = format!("rysmo-mcp --connect 127.0.0.1:{port} --token {token}");
            ui.label("Connect a stdio MCP client with:");
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&command).monospace().small());
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(command.clone());
                }
            });
        });
        app.show_mcp = open;
    }

    if app.show_about {
        let mut open = true;
        crate::theme::window("About Rysmo").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                crate::brand::image(ui, 80.);
                ui.vertical(|ui| {
                    ui.heading("Rysmo");
                    ui.label("A simple 3D modeller.");
                });
            });
            ui.label("Copyright (C) 2026 Jan Mojzisek. GPL-3.0-or-later.");
            #[cfg(target_arch = "wasm32")]
            ui.hyperlink_to("Download source code", "source.tar.gz");
            crate::widgets::section(ui, "Third-party licenses", false, |ui| {
                egui::ScrollArea::vertical().max_height(180.).show(ui, |ui| {
                    ui.set_max_width(460.);
                    ui.small(include_str!("../../../licenses/csg-js.txt"));
                });
            });
        });
        app.show_about = open;
    }
    crate::preferences::end(ctx, app);
    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    crate::titlebar::resize_edges(&root, ctx.content_rect());
}

/// The Measurements box's label and the value it shows before anything is typed.
pub fn measurement_label(app: &App3d) -> (String, String) {
    let zoom = app.tools.active() == ToolKind::Zoom && !app.camera.parallel;
    let eye = matches!(app.tools.active(), ToolKind::PositionCamera | ToolKind::LookAround | ToolKind::Walk);
    let vcb_label = if let Some(d) = &app.stamp {
        match d.stage {
            crate::stamp_tool::Stage::Source | crate::stamp_tool::Stage::Terrain => "Offset",
            _ => "Elevation",
        }
    } else if app.detail.is_some() {
        "Offset"
    } else if let Some(d) = &app.smoove {
        d.measurement().0
    } else if app.terrain_last.as_ref().is_some_and(|d| d.valid(app)) {
        "Length, Width"
    } else if let Some(draft) = &app.terrain {
        draft.measurement().0
    } else if eye {
        "Eye Height"
    } else if zoom {
        if app.zoom_focal { "Focal Length" } else { "Field of view" }
    } else {
        app.tools.vcb_label()
    };
    let hint = if let Some(d) = &app.stamp {
        let amount = match d.stage {
            crate::stamp_tool::Stage::Source | crate::stamp_tool::Stage::Terrain => d.offset,
            crate::stamp_tool::Stage::Elevation { height, .. } => height,
        };
        app.editor.doc().format_length(amount)
    } else if let Some(d) = &app.detail {
        app.editor.doc().format_length(d.value(app.editor.active().axes.z()))
    } else if let Some(d) = &app.smoove {
        app.editor.doc().format_length(d.measurement().1)
    } else if let Some(last) = app.terrain_last.as_ref().filter(|d| d.valid(app)) {
        let (length, width) = last.dimensions();
        format!("{},{}", app.editor.doc().format_length(length), app.editor.doc().format_length(width))
    } else if let Some(draft) = &app.terrain {
        app.editor.doc().format_length(draft.measurement().1)
    } else if eye {
        app.editor.doc().format_length(app.eye_height)
    } else if zoom {
        if app.zoom_focal {
            format!("{:.2} mm", app.camera.focal_length())
        } else {
            format!("{:.2}°", app.camera.fov_y.to_degrees())
        }
    } else {
        app.tools.vcb_value(&app.editor)
    };
    (vcb_label.to_string(), hint)
}

/// The application menus, as menu-bar entries on the desktop or submenus on a tablet.
pub fn menus(ui: &mut egui::Ui, app: &mut App3d) {
    menu::top(ui, "File", |ui| {
        if menu::button(ui, g::FILE_PLUS, "New", "Ctrl+N").clicked() {
            crate::unsaved::request(app, crate::unsaved::Action::New);
        }
        if menu::button(ui, g::FOLDER_OPEN, "Open...", "Ctrl+O").clicked() {
            crate::unsaved::request(app, crate::unsaved::Action::Open);
        }
        if !app.recent.is_empty() {
            let recent = app.recent.clone();
            menu::submenu(ui, g::CLOCK_COUNTER_CLOCKWISE, "Open Recent", |ui| {
                for name in recent {
                    let label = std::path::Path::new(&name).file_name().unwrap_or_default().to_string_lossy();
                    if menu::button(ui, g::FILE, &label, "").on_hover_text(&name).clicked() {
                        crate::unsaved::request(app, crate::unsaved::Action::Recent(name.clone()));
                    }
                }
            });
        }
        if menu::button(ui, g::FLOPPY_DISK, "Save", "Ctrl+S").clicked() {
            files::save(app, false);
        }
        if menu::button(ui, g::FLOPPY_DISK_BACK, "Save As...", "Ctrl+Shift+S").clicked() {
            files::save(app, true);
        }
        ui.separator();
        menu::submenu(ui, g::FOLDER_OPEN, "Import", |ui| {
            if menu::button(ui, g::FOLDER_OPEN, "Model or DXF underlay...", "").clicked() {
                crate::features::data_files::pick(app, crate::features::data_files::Purpose::Model);
            }
            if menu::button(ui, g::FOLDER_OPEN, "Component collection...", "").clicked() {
                crate::features::data_files::pick(app, crate::features::data_files::Purpose::Collection);
            }
        });
        if menu::button(ui, g::FLOPPY_DISK, "Drawing sheets...", "").clicked() {
            app.features.sheets.open = true;
        }
        if menu::button(ui, g::FLOPPY_DISK, "Export drawing (SVG / PDF)...", "").clicked() {
            app.features.drawing.open = true;
        }
        if menu::button(ui, g::FOLDER_OPEN, "Component library...", "").clicked() {
            app.features.library.open = true;
        }
        menu::submenu(ui, g::EXPORT, "Export", |ui| {
            if menu::button(ui, g::EXPORT, "Model report (CSV)...", "").clicked() {
                app.features.report.open = true;
            }
            for (label, action) in [
                ("Wavefront OBJ...", files::export_obj as fn(&mut App3d)),
                ("glTF (.glb)...", files::export_glb),
                ("SKP (.skp)...", |app: &mut App3d| app.features.skp.open = true),
                ("COLLADA (.dae)...", files::export_collada),
                ("KMZ (.kmz)...", |app: &mut App3d| app.features.kmz.open = true),
                ("3D Studio (.3ds)...", |app: &mut App3d| {
                    crate::features::model_export::open(app, crate::features::model_export::Format::ThreeDs)
                }),
                ("FBX (.fbx)...", |app: &mut App3d| {
                    crate::features::model_export::open(app, crate::features::model_export::Format::Fbx)
                }),
                ("DXF (.dxf)...", files::export_dxf),
            ] {
                if menu::button(ui, g::EXPORT, label, "").clicked() {
                    action(app);
                }
            }
            if menu::button(ui, g::EXPORT, "Selection as component...", "").clicked() {
                crate::features::library::export_selection(app);
            }
            ui.separator();
            for (label, format) in [
                ("STL for 3D printing...", crate::print_check::Format::Stl),
                ("3MF for 3D printing...", crate::print_check::Format::ThreeMf),
            ] {
                if menu::button(ui, g::EXPORT, label, "").clicked() {
                    files::export_for_print(app, format);
                }
            }
        });
        ui.separator();
        if menu::button(ui, g::HOUSE, "Welcome page", "").clicked() {
            app.welcome = true;
        }
        if menu::button(ui, g::GEAR_SIX, "Settings...", "").clicked() {
            app.show_settings = true;
        }
    });
    menu::top(ui, "Edit", |ui| {
        let undo_text = app.editor.undo_label().map(|l| format!("Undo {l}")).unwrap_or_else(|| "Undo".into());
        if menu::enabled(ui, app.editor.undo_label().is_some(), g::ARROW_U_UP_LEFT, &undo_text, "Ctrl+Z").clicked() {
            undo(app);
        }
        let redo_text = app.editor.redo_label().map(|l| format!("Redo {l}")).unwrap_or_else(|| "Redo".into());
        if menu::enabled(ui, app.editor.redo_label().is_some(), g::ARROW_U_UP_RIGHT, &redo_text, "Ctrl+Shift+Z")
            .clicked()
        {
            redo(app);
        }
        ui.separator();
        actions::edit_menu(ui, app);
    });
    menu::top(ui, "Model", |ui| {
        if menu::button(ui, g::CUBE, "Parametric components...", "").clicked() {
            app.features.parametric.open = true;
        }
        actions::model_menu(ui, app);
    });
    menu::top(ui, "Camera", |ui| {
        if menu::button(ui, g::CAMERA, "Photo matching...", "").clicked() {
            app.features.photo.open = true;
        }
        if menu::button(ui, g::CORNERS_OUT, "Zoom Extents", "").clicked() {
            actions::run(app, Action::ZoomExtents);
        }
        if menu::button(ui, g::CAMERA, "Position Camera", "").clicked() {
            app.set_tool(ToolKind::PositionCamera);
        }
        if menu::button(ui, g::PERSON_SIMPLE_WALK, "Walk", "").clicked() {
            app.set_tool(ToolKind::Walk);
        }
        if menu::button(ui, g::EYE, "Look Around", "").clicked() {
            app.set_tool(ToolKind::LookAround);
        }
        if menu::button(ui, g::MAGNIFYING_GLASS, "Zoom Window", "Ctrl+Shift+W").clicked() {
            app.set_tool(ToolKind::ZoomWindow);
        }
        let mut parallel = app.camera.parallel;
        if menu::toggle(ui, g::CUBE, "Parallel projection", &mut parallel).changed() {
            app.remember_view();
            app.camera.parallel = parallel;
        }
        menu::submenu(ui, g::CUBE, "Standard views", |ui| {
            use rysmo_math::StandardView;
            for (view, name) in [
                (StandardView::Top, "Top"),
                (StandardView::Bottom, "Bottom"),
                (StandardView::Front, "Front"),
                (StandardView::Back, "Back"),
                (StandardView::Left, "Left"),
                (StandardView::Right, "Right"),
                (StandardView::Iso, "Iso"),
            ] {
                if menu::button(ui, g::CUBE, name, "").clicked() {
                    app.remember_view();
                    app.camera.set_standard_view(view);
                }
            }
        });
        if menu::enabled(ui, !app.camera_history.is_empty(), g::ARROW_COUNTER_CLOCKWISE, "Previous view", "").clicked()
        {
            app.previous_view();
        }
        let mut fov = app.camera.fov_y.to_degrees();
        if ui
            .add_enabled(
                !app.camera.parallel,
                crate::widgets::Slider::new(&mut fov, 1.0..=120.0)
                    .clamping(egui::SliderClamping::Edits)
                    .text("Field of view (degrees)"),
            )
            .changed()
        {
            if !app.camera_setting_editing {
                app.remember_view();
            }
            app.camera_setting_editing = true;
            app.camera.fov_y = fov.to_radians();
            app.zoom_focal = false;
        }
    });
    menu::top(ui, "Window", |ui| {
        let mut style = app.editor.doc().style;
        if menu::toggle(ui, g::RULER, "Guides", &mut style.show_guides).changed() {
            let _ = app.editor.apply(Command::SetStyle { style });
        }
        if menu::toggle(ui, g::CUBE_TRANSPARENT, "Hidden Geometry", &mut style.show_hidden_geometry).changed()
            && let Err(error) = app.editor.apply(Command::SetStyle { style })
        {
            app.message = Some(error.to_string());
        }
        ui.separator();
        if menu::button(ui, g::ARROWS_OUT_CARDINAL, "Reset drawing axes", "").clicked() {
            let _ = app.editor.apply(Command::SetAxes {
                origin: rysmo_math::DVec3::ZERO,
                x: rysmo_math::DVec3::X,
                y: rysmo_math::DVec3::Y,
            });
        }
        ui.separator();
        menu::toggle(ui, g::PALETTE, "Materials", &mut app.show_materials);
        menu::toggle(ui, g::TAG, "Tags", &mut app.show_tags);
        menu::toggle(ui, g::SQUARE_SPLIT_VERTICAL, "Section Planes", &mut app.show_sections);
        menu::toggle(ui, g::STACK, "Scenes", &mut app.show_scenes);
        menu::toggle(ui, g::CUBE, "Components", &mut app.show_components);
        menu::toggle(ui, g::SLIDERS_HORIZONTAL, "Inspector", &mut app.show_entity_info);
        if app.mcp.is_some() {
            menu::toggle(ui, g::PLUG, "MCP server", &mut app.show_mcp);
        }
    });
    menu::top(ui, "Help", |ui| {
        if menu::button(ui, g::MAGNIFYING_GLASS, "Search Commands...", "Shift+S").clicked() {
            crate::command_search::open(app);
        }
        if menu::button(ui, g::BOOK_OPEN, "Editor Help", "").clicked() {
            app.help.open = true;
            ui.close();
        }
        if menu::button(ui, g::QUESTION, "Help for Current Tool", "F1").clicked() {
            crate::help::open_current(app);
            ui.close();
        }
        ui.separator();
        if menu::button(ui, g::INFO, "About Rysmo", "").clicked() {
            app.show_about = true;
        }
    });
}

fn pos(p: DVec2) -> egui::Pos2 {
    egui::pos2(p.x as f32, p.y as f32)
}

fn c32(c: [f32; 3]) -> egui::Color32 {
    egui::Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
}

pub fn show_overlay(ctx: &egui::Context, app: &mut App3d) {
    if app.welcome {
        return;
    }
    // Every panel rectangle is now known, so model handles cannot cover a later dialog.
    crate::features::parametric::grips(ctx, app);
    crate::features::component_data::markers(ctx, app);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("overlay")));
    let annotations = app.editor.doc().annotation_occurrences(app.editor.context());
    let mut preview = app.tools.preview(&app.editor);
    app.dimension_text_sizes = draw_dimensions(&painter, app, &annotations, &preview);
    app.text_sizes = draw_texts(&painter, app, &annotations, &preview);
    crate::text3d_tool::draw(&painter, app);
    crate::component_panel::draw(&painter, app);
    crate::object_clipboard::draw(&painter, app);
    crate::mirror::draw(&painter, app);
    crate::solid_tools::draw(&painter, app);
    crate::print_check::draw(&painter, app);
    crate::fillet::draw(&painter, app);
    crate::divide::draw(&painter, app);
    crate::path_array::draw(&painter, app);
    crate::curve_points::draw(&painter, app);
    crate::solid_check::draw(&painter, app);
    crate::terrain_tool::draw(&painter, app);
    crate::smoove_tool::draw(&painter, app);
    crate::flip_tool::draw(&painter, app);
    crate::drape_tool::draw(&painter, app);
    crate::stamp_tool::draw(&painter, app);
    crate::detail_tool::draw(&painter, app);
    if let Some(draft) = &app.terrain
        && let Some(inference) = &mut preview.inference
    {
        inference.point = draft.current;
    }
    if app.text_creation.is_some() || app.texture_session.is_some() {
        preview.inference = None;
    }
    if let Some((_, start)) = app.positioning
        && let Some(end) = preview.inference.map(|i| app.editor.context_transform().transform_point3(i.point))
        && let (Some(a), Some(b)) = (app.view().project(start), app.view().project(end))
    {
        painter.extend(egui::Shape::dashed_line(
            &[pos(a), pos(b)],
            egui::Stroke::new(1.5, egui::Color32::DARK_GRAY),
            5.0,
            4.0,
        ));
    }
    if let Some((anchor, _)) = app.walking {
        let a = pos(anchor);
        let stroke = egui::Stroke::new(2.0, egui::Color32::BLACK);
        painter.line_segment([a - egui::vec2(8.0, 0.0), a + egui::vec2(8.0, 0.0)], stroke);
        painter.line_segment([a - egui::vec2(0.0, 8.0), a + egui::vec2(0.0, 8.0)], stroke);
    }
    if let Some((a, b)) = app.zoom_window {
        painter.rect_stroke(
            egui::Rect::from_two_pos(pos(a), pos(b)),
            0.0,
            egui::Stroke::new(1.5, egui::Color32::from_rgb(40, 80, 220)),
            egui::StrokeKind::Inside,
        );
    }
    if let Some((a, b, crossing)) = preview.select_box {
        let rect = egui::Rect::from_two_pos(pos(a), pos(b));
        let blue = egui::Color32::from_rgb(40, 80, 220);
        painter.rect_filled(rect, 0.0, egui::Color32::from_rgba_unmultiplied(60, 110, 230, 30));
        if crossing {
            let pts = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
            for w in pts.windows(2) {
                painter.extend(egui::Shape::dashed_line(&[w[0], w[1]], egui::Stroke::new(1.0, blue), 5.0, 4.0));
            }
        } else {
            painter.rect_stroke(rect, 0.0, egui::Stroke::new(1.0, blue), egui::StrokeKind::Inside);
        }
    }
    let view = app.local_view();
    for (p, c) in &preview.markers {
        if let Some(q) = view.project(*p) {
            let r = egui::Rect::from_center_size(pos(q), egui::vec2(9.0, 9.0));
            painter.rect(r, 0.0, c32(*c), egui::Stroke::new(1.0, egui::Color32::WHITE), egui::StrokeKind::Middle);
        }
    }
    if preview.dimension.is_some() {
        return;
    }
    let Some(inf) = preview.inference else { return };
    if app.camera_drag.is_some() || app.touch.orbiting {
        return;
    }
    // The last hover in the model stays in the preview while the pointer is over a panel or
    // outside the window; touches leave no cursor.
    let over_ui = |c: DVec2| app.over_panel(c) || ctx.is_pointer_over_egui() || ctx.egui_wants_pointer_input();
    if !app.left_down && app.cursor.map_or(!app.touch.enabled, over_ui) {
        return;
    }
    let Some(p) = view.project(inf.point) else { return };
    let p = pos(p);
    let color = c32(inf.kind.color());
    let stroke = egui::Stroke::new(1.5, egui::Color32::from_gray(30));
    match inf.kind {
        Kind::Endpoint | Kind::Midpoint | Kind::Centre | Kind::Origin => {
            painter.circle(p, 6.0, color, stroke);
        }
        Kind::OnEdge => {
            painter.rect(
                egui::Rect::from_center_size(p, egui::vec2(10.0, 10.0)),
                0.0,
                color,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        Kind::OnFace => {
            let d = 7.0;
            let pts =
                vec![p + egui::vec2(0.0, -d), p + egui::vec2(d, 0.0), p + egui::vec2(0.0, d), p + egui::vec2(-d, 0.0)];
            painter.add(egui::Shape::convex_polygon(pts, color, stroke));
        }
        Kind::Intersection => {
            let d = 6.0;
            let s = egui::Stroke::new(2.5, color);
            painter.line_segment([p + egui::vec2(-d, -d), p + egui::vec2(d, d)], s);
            painter.line_segment([p + egui::vec2(-d, d), p + egui::vec2(d, -d)], s);
        }
        Kind::OnAxis(_) | Kind::FromPoint(_) | Kind::Parallel | Kind::Perpendicular | Kind::Tangent => {
            painter.circle(p, 4.0, color, stroke);
        }
        Kind::GuidePoint => {
            let d = 6.0;
            let st = egui::Stroke::new(2.0, egui::Color32::BLACK);
            painter.line_segment([p + egui::vec2(-d, 0.0), p + egui::vec2(d, 0.0)], st);
            painter.line_segment([p + egui::vec2(0.0, -d), p + egui::vec2(0.0, d)], st);
        }
        Kind::OnGuide => {
            painter.rect(
                egui::Rect::from_center_size(p, egui::vec2(9.0, 9.0)),
                0.0,
                color,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        Kind::Ground | Kind::Free => {}
    }
    let tip = preview.label.clone().unwrap_or_else(|| {
        let t = inf.kind.tooltip();
        // Include the group or component type in the tooltip.
        match inf.instance.and_then(|i| app.editor.active().instances.get(&i)) {
            Some(inst) if !t.is_empty() => {
                let group = app.editor.doc().definitions.get(&inst.definition).is_some_and(|d| d.group);
                format!("{t} in {}", if group { "Group" } else { "Component" })
            }
            _ => t.to_string(),
        }
    });
    if !tip.is_empty() {
        let at = p + egui::vec2(14.0, 16.0);
        let galley = painter.layout_no_wrap(tip, egui::FontId::proportional(13.0), egui::Color32::BLACK);
        let rect = egui::Rect::from_min_size(at, galley.size()).expand(3.0);
        painter.rect(
            rect,
            2.0,
            egui::Color32::from_rgb(255, 255, 225),
            egui::Stroke::new(1.0, egui::Color32::from_gray(120)),
            egui::StrokeKind::Middle,
        );
        painter.galley(at, galley, egui::Color32::BLACK);
    }
}

fn draw_dimensions(
    painter: &egui::Painter,
    app: &App3d,
    occurrences: &[rysmo_model::Occurrence],
    preview: &rysmo_tools::Preview,
) -> std::collections::BTreeMap<rysmo_model::dimensions::DimensionTextKey, DVec2> {
    let mut sizes = std::collections::BTreeMap::new();
    let document = app.editor.doc();
    let view = app.view();
    for occurrence in occurrences {
        let Some(definition) = document.def(occurrence.definition) else { continue };
        for (id, dimension) in &definition.dimensions {
            let location =
                occurrence.transform.transform_point3(dimension.resolve(document, occurrence.definition).from);
            let extension = view.pixel_size_at(location) * 6.0;
            let Some(layout) = dimension.layout(document, occurrence.definition, occurrence.transform, extension)
            else {
                continue;
            };
            if !layout.visible(&view, document.style.dimensions) {
                continue;
            }
            let selected = occurrence.in_context
                && occurrence.definition == app.editor.active_definition()
                && app.editor.selection().contains(&rysmo_model::Element::Dimension(*id));
            let color = if selected {
                egui::Color32::from_rgb(50, 100, 240)
            } else if occurrence.in_context {
                let rgb = if document.style.dimensions.highlight_non_associated && !layout.measurement.associated {
                    document.style.dimensions.highlight_color
                } else {
                    dimension.font.color
                };
                egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2])
            } else {
                egui::Color32::from_gray(140)
            };
            if let Some((text, size)) = paint_dimension(painter, &view, dimension, &layout, document, color, &[]) {
                sizes.insert(text, size);
            }
        }
    }
    let avoid = preview
        .markers
        .iter()
        .filter_map(|(point, _)| view.project(app.editor.context_transform().transform_point3(*point)))
        .collect::<Vec<_>>();
    let context_transform = app.editor.context_transform();
    let previews = preview
        .dimension
        .iter()
        .chain(&preview.moving_dimensions)
        .map(|dimension| (dimension, rysmo_math::DMat4::IDENTITY))
        .chain(preview.instanced_dimensions.iter().map(|(dimension, transform)| (dimension, *transform)));
    for (dimension, local_transform) in previews {
        let transform = context_transform * local_transform;
        if let Some(layout) = dimension.layout(
            document,
            app.editor.active_definition(),
            transform,
            view.pixel_size_at(
                transform.transform_point3(dimension.resolve(document, app.editor.active_definition()).from),
            ) * 6.0,
        ) {
            let _ = paint_dimension(
                painter,
                &view,
                dimension,
                &layout,
                document,
                egui::Color32::from_rgb(180, 0, 180),
                &avoid,
            );
        }
    }
    sizes
}

fn draw_texts(
    painter: &egui::Painter,
    app: &App3d,
    occurrences: &[rysmo_model::Occurrence],
    preview: &rysmo_tools::Preview,
) -> std::collections::BTreeMap<rysmo_model::text::TextKey, DVec2> {
    let mut sizes = std::collections::BTreeMap::new();
    let doc = app.editor.doc();
    let view = app.view();
    for occurrence in occurrences {
        let Some(definition) = doc.def(occurrence.definition) else { continue };
        for (id, text) in &definition.texts {
            let Some(layout) = text.layout(doc, occurrence.definition, occurrence.transform, &view) else { continue };
            let rgb = text.font.color;
            let selected = occurrence.in_context
                && app.editor.is_selected(
                    occurrence.top.map(rysmo_model::Element::Instance).unwrap_or(rysmo_model::Element::Text(*id)),
                );
            let color = if selected {
                egui::Color32::from_rgb(50, 100, 240)
            } else if occurrence.in_context {
                egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2])
            } else {
                egui::Color32::from_gray(140)
            };
            if let Some((key, size)) = paint_text(painter, text, &layout, color) {
                sizes.insert(key, size);
            }
        }
    }
    if let Some(draft) = &app.text_creation
        && draft.valid(app)
        && let Some(layout) =
            draft.text.layout(doc, app.editor.active_definition(), app.editor.context_transform(), &view)
    {
        let _ = paint_text(painter, &draft.text, &layout, egui::Color32::from_rgb(180, 0, 180));
    }
    for text in &preview.moving_texts {
        if let Some(layout) = text.layout(doc, app.editor.active_definition(), app.editor.context_transform(), &view) {
            let _ = paint_text(painter, text, &layout, egui::Color32::from_rgb(180, 0, 180));
        }
    }
    for (text, transform) in &preview.instanced_texts {
        if let Some(layout) =
            text.layout(doc, app.editor.active_definition(), app.editor.context_transform() * *transform, &view)
        {
            let _ = paint_text(painter, text, &layout, egui::Color32::from_rgb(180, 0, 180));
        }
    }
    sizes
}

fn paint_text(
    painter: &egui::Painter,
    text: &rysmo_model::text::Text,
    layout: &rysmo_model::text::TextLayout,
    color: egui::Color32,
) -> Option<(rysmo_model::text::TextKey, DVec2)> {
    use rysmo_model::dimensions::DimensionEndMarker;
    let family = if text.font.monospace { egui::FontFamily::Monospace } else { egui::FontFamily::Proportional };
    let galley = painter.layout_no_wrap(text.content.clone(), egui::FontId::new(text.font.size, family), color);
    let size = DVec2::new(galley.size().x as f64, galley.size().y as f64);
    let geometry = text.geometry(layout, size)?;
    let stroke = egui::Stroke::new(1., color);
    for [a, b] in geometry.segments {
        painter.line_segment([pos(a), pos(b)], stroke);
    }
    for marker in geometry.markers {
        match marker {
            DimensionEndMarker::Line([a, b]) => {
                painter.line_segment([pos(a), pos(b)], stroke);
            }
            DimensionEndMarker::Triangle(points) => {
                painter.add(egui::Shape::convex_polygon(
                    points.into_iter().map(pos).collect(),
                    color,
                    egui::Stroke::NONE,
                ));
            }
            DimensionEndMarker::Dot { centre, radius } => {
                painter.circle_filled(pos(centre), radius as f32, color);
            }
        }
    }
    painter.galley(pos(geometry.rect.bounds().0), galley, color);
    Some((text.text_key(), size))
}

fn paint_dimension(
    painter: &egui::Painter,
    view: &rysmo_math::View,
    dimension: &rysmo_model::dimensions::Dimension,
    layout: &rysmo_model::dimensions::DimensionLayout,
    document: &rysmo_model::Document,
    color: egui::Color32,
    avoid: &[DVec2],
) -> Option<(rysmo_model::dimensions::DimensionTextKey, DVec2)> {
    let stroke = egui::Stroke::new(1.0, color);
    for [a, b] in &layout.segments {
        if let Some((a, b)) = view.project_segment(*a, *b) {
            painter.line_segment([pos(a), pos(b)], stroke);
        }
    }
    for marker in layout.screen_endpoints(view) {
        use rysmo_model::dimensions::DimensionEndMarker;
        match marker {
            DimensionEndMarker::Line([a, b]) => {
                painter.line_segment([pos(a), pos(b)], stroke);
            }
            DimensionEndMarker::Triangle(triangle) => {
                painter.add(egui::Shape::convex_polygon(
                    triangle.into_iter().map(pos).collect(),
                    color,
                    egui::Stroke::NONE,
                ));
            }
            DimensionEndMarker::Dot { centre, radius } => {
                painter.circle_filled(pos(centre), radius as f32, color);
            }
        }
    }
    layout.text_on_screen(view)?;
    let text = dimension.label_in_document(&layout.measurement, document);
    let family = if dimension.font.monospace { egui::FontFamily::Monospace } else { egui::FontFamily::Proportional };
    let galley = painter.layout_no_wrap(text.clone(), egui::FontId::new(dimension.font.size, family), color);
    let size = DVec2::new(galley.size().x as f64, galley.size().y as f64);
    let mut rect = dimension.text_rect(layout, view, size)?;
    let original = rect.centre;
    let at = layout.text_on_screen(view)?;
    let direction = view
        .project(layout.text_position + layout.text_direction * view.pixel_size_at(layout.text_position) * 20.)
        .map(|end| (end - at).normalize_or_zero())
        .filter(|d| d.length_squared() > 0.)
        .unwrap_or(DVec2::X);
    for marker in avoid {
        if rect.expanded(7.).distance(*marker) < 1e-6 {
            let delta = rect.centre - *marker;
            let away = if delta.length_squared() > 0.01 { delta.normalize() } else { direction };
            let side = DVec2::new(-rect.axis.y, rect.axis.x);
            let extent = (away.dot(rect.axis).abs() * size.x + away.dot(side).abs() * size.y) * 0.5 + 12.;
            rect.centre = *marker + away * extent;
        }
    }
    if rect.centre.distance(original) > 1e-6 {
        painter.line_segment([pos(original), pos(rect.centre)], stroke);
    }

    painter.add(egui::Shape::convex_polygon(
        rect.expanded(2.).corners().into_iter().map(pos).collect(),
        egui::Color32::WHITE,
        egui::Stroke::NONE,
    ));
    let origin = pos(rect.centre) - galley.size() * 0.5;
    painter.add(
        egui::epaint::TextShape::new(origin, galley, color)
            .with_angle_and_anchor(rect.axis.y.atan2(rect.axis.x) as f32, egui::Align2::CENTER_CENTER),
    );
    Some((dimension.text_key(text), size))
}

#[cfg(test)]
mod dimension_font_tests {
    use super::*;
    #[test]
    fn different_font_sizes_keep_independent_measured_pick_bounds() {
        let mut doc = rysmo_io::load(include_str!("../../../testdata/dimensions-preview.rysmo")).unwrap();
        let small_id = rysmo_model::DimensionId(10);
        doc.root_mut().dimensions.retain(|id, _| *id == small_id);
        let mut app = App3d::new(rysmo_model::Editor::with_document(doc));
        let small = app.editor.active().dimensions[&small_id].clone();
        let mut big = small.clone();
        big.font.size = 28.;
        big.font.monospace = true;
        big.font.color = [180, 20, 20];
        big.offset = rysmo_math::DVec3::Y * -1.5;
        let big_id =
            app.editor.apply(rysmo_model::Command::AddDimension { dimension: big.clone() }).unwrap().dimensions[0];
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 800.))),
                ..Default::default()
            },
            |ui| {
                app.dimension_text_sizes = draw_dimensions(
                    ui.painter(),
                    &app,
                    &app.editor.doc().annotation_occurrences(app.editor.context()),
                    &app.tools.preview(&app.editor),
                );
            },
        );
        output.textures_delta.clear();
        assert_eq!(app.dimension_text_sizes.len(), 2);
        let layout = big.layout(app.editor.doc(), None, rysmo_math::DMat4::IDENTITY, 0.1).unwrap();
        let text = big.label_in_document(&layout.measurement, app.editor.doc());
        let small_size = app.dimension_text_sizes[&small.text_key(text.clone())];
        let big_size = app.dimension_text_sizes[&big.text_key(text)];
        assert!(big_size.x > small_size.x * 1.5 && big_size.y > small_size.y * 1.5);
        let (lo, hi) = big.text_bounds(&layout, &app.view(), big_size).unwrap();
        let point = (lo + hi) * 0.5 + DVec2::new(big_size.x * 0.45, 0.);
        assert_eq!(
            app.pick_annotation(point),
            Some(rysmo_infer::Pick::Element(rysmo_model::Element::Dimension(big_id)))
        );
        let mut style = app.editor.doc().style;
        style.dimensions.hide_small = true;
        style.dimensions.minimum_pixels = 4096.;
        app.editor.apply(rysmo_model::Command::SetStyle { style }).unwrap();
        assert!(app.pick_annotation(point).is_none());
        assert!(app.dimension_box(DVec2::ZERO, app.viewport).is_empty());
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            assert!(
                draw_dimensions(
                    ui.painter(),
                    &app,
                    &app.editor.doc().annotation_occurrences(app.editor.context()),
                    &app.tools.preview(&app.editor)
                )
                .is_empty()
            );
        });
        output.textures_delta.clear();
    }
}

#[cfg(test)]
mod dimension_preview_label_tests {
    use super::*;
    #[test]
    fn preview_text_clears_scale_grips_without_changing_layout() {
        use rysmo_model::dimensions::{DimensionTextAlignment as A, DimensionTextPosition as P, DimensionTextRect};
        let doc = rysmo_io::load(include_str!("../../../testdata/dimensions-preview.rysmo")).unwrap();
        let view = rysmo_math::OrbitCamera::default().view(DVec2::new(1280., 800.));
        for (id, alignment, position) in [
            (46, A::Screen, P::Centered),
            (46, A::DimensionLine, P::Centered),
            (10, A::Screen, P::OutsideStart),
            (10, A::DimensionLine, P::OutsideStart),
        ] {
            let mut dimension = doc.root.dimensions[&rysmo_model::DimensionId(id)].clone();
            dimension.alignment = alignment;
            dimension.text_position = position;
            let layout = dimension.layout(&doc, None, rysmo_math::DMat4::IDENTITY, 0.1).unwrap();
            let before = layout.clone();
            let marker = layout.text_on_screen(&view).unwrap();
            let ctx = egui::Context::default();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 800.))),
                    ..Default::default()
                },
                |ui| {
                    assert!(
                        paint_dimension(
                            ui.painter(),
                            &view,
                            &dimension,
                            &layout,
                            &doc,
                            egui::Color32::MAGENTA,
                            &[marker]
                        )
                        .is_some()
                    );
                },
            );
            let text = output
                .shapes
                .iter()
                .find_map(|shape| if let egui::Shape::Text(text) = &shape.shape { Some(text) } else { None })
                .unwrap();
            let axis = DVec2::new((text.angle as f64).cos(), (text.angle as f64).sin());
            let side = DVec2::new(-axis.y, axis.x);
            let size = DVec2::new(text.galley.size().x as f64, text.galley.size().y as f64);
            let centre = DVec2::new(text.pos.x as f64, text.pos.y as f64) + axis * size.x * 0.5 + side * size.y * 0.5;
            let rect = DimensionTextRect { centre, axis, size };
            assert!(rect.expanded(5.).distance(marker) > 0.);
            assert_eq!(layout, before);
            output.textures_delta.clear();
        }
    }
}

#[cfg(test)]
mod text_paint_tests {
    use super::*;
    #[test]
    fn multiline_text_rendering_measures_fonts_and_reprojects_with_camera() {
        let doc = rysmo_io::load(include_str!("../../../testdata/text-preview.rysmo")).unwrap();
        let mut app = App3d::new(rysmo_model::Editor::with_document(doc));
        let context = egui::Context::default();
        for text in app.editor.active().texts.values() {
            if let rysmo_model::text::TextPlacement::Attached { anchor, .. } = &text.placement {
                assert!(anchor.resolve(app.editor.doc(), None).1);
            }
        }
        let mut previous = None;
        for _ in 0..2 {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 800.))),
                    ..Default::default()
                },
                |ui| {
                    app.text_sizes = draw_texts(
                        ui.painter(),
                        &app,
                        &app.editor.doc().annotation_occurrences(app.editor.context()),
                        &app.tools.preview(&app.editor),
                    );
                },
            );
            output.textures_delta.clear();
            assert_eq!(app.text_sizes.len(), 5);
            let screen = &app.editor.doc().root.texts[&rysmo_model::TextId(1001)];
            let leader = &app.editor.doc().root.texts[&rysmo_model::TextId(1003)];
            let size = app.text_sizes[&leader.text_key()];
            assert!(size.x > 100. && size.y > 30.);
            let screen_layout =
                screen.layout(app.editor.doc(), None, rysmo_math::DMat4::IDENTITY, &app.view()).unwrap();
            let leader_layout =
                leader.layout(app.editor.doc(), None, rysmo_math::DMat4::IDENTITY, &app.view()).unwrap();
            if let Some((screen_before, leader_before)) = previous {
                assert_eq!(screen_layout.position, screen_before);
                assert!(leader_layout.position.distance(leader_before) > 20.);
            }
            let geometry = leader.geometry(&leader_layout, size).unwrap();
            assert_eq!(geometry.hit_distance(geometry.rect.centre), 0.);
            previous = Some((screen_layout.position, leader_layout.position));
            app.camera.pan(DVec2::new(100., 20.), app.viewport);
        }
    }
}

#[cfg(test)]
mod toolbar_tests {
    #[test]
    fn split_toolbars_keep_every_editor_tool_available_exactly_once() {
        for tool in rysmo_tools::ToolKind::ALL {
            assert_eq!(
                super::LEFT_TOOLS
                    .iter()
                    .chain(super::TOP_TOOLS)
                    .filter(|slot| matches!(slot, super::Slot::Tool(kind) if *kind == tool))
                    .count(),
                1,
                "{tool:?}"
            );
        }
        assert_eq!(super::LEFT_TOOLS.iter().filter(|slot| !matches!(slot, super::Slot::Gap)).count(), 16);
    }
}

#[cfg(test)]
mod menu_bar_tests {
    use super::*;

    fn count(shape: &egui::Shape, label: &str) -> usize {
        match shape {
            egui::Shape::Text(text) => usize::from(text.galley.text() == label),
            egui::Shape::Vec(shapes) => shapes.iter().map(|shape| count(shape, label)).sum(),
            _ => 0,
        }
    }

    #[test]
    fn the_menus_are_there_with_and_without_a_title_bar() {
        for titlebar in [true, false] {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            if !titlebar {
                ctx.data_mut(|data| data.insert_temp(egui::Id::unique("rysmo-no-titlebar"), ()));
            }
            let mut app = App3d::new(rysmo_model::Editor::new());
            app.welcome = false;
            let mut shapes = Vec::new();
            for _ in 0..4 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 800.))),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| show(ui.ctx(), &mut app, None, false));
                output.textures_delta.clear();
                shapes = output.shapes;
            }
            for menu in ["File", "Edit", "Model", "Camera", "Window", "Help"] {
                let found: usize = shapes.iter().map(|clipped| count(&clipped.shape, menu)).sum();
                assert_eq!(found, 1, "{menu}, title bar {titlebar}");
            }
        }
    }
}
