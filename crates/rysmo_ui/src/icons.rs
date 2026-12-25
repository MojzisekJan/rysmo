//! Rysmo's vector tool icons.
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use crate::actions::Action;
use egui::{self, Color32, Pos2, Rect, Response, Sense, Stroke};
use rysmo_tools::ToolKind;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Tool(ToolKind),
    Action(Action),
    Extents,
}

pub fn chrome(ui: &egui::Ui, response: &Response, selected: bool) -> Color32 {
    let fill = if selected && response.hovered() {
        Color32::from_rgb(43, 77, 119)
    } else if selected {
        Color32::from_rgb(35, 61, 96)
    } else if response.hovered() {
        Color32::from_rgb(49, 53, 62)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(response.rect.shrink(1.), 6., fill);
    if selected {
        ui.painter().rect_stroke(
            response.rect.shrink(1.5),
            6.,
            Stroke::new(1., crate::ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    if selected {
        Color32::from_rgb(105, 169, 255)
    } else if response.hovered() {
        Color32::from_rgb(238, 242, 250)
    } else {
        Color32::from_rgb(157, 166, 181)
    }
}

pub fn button(ui: &mut egui::Ui, icon: Icon, selected: bool, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size + 14., size + 14.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            ui.is_enabled(),
            selected,
            match icon {
                Icon::Tool(tool) => tool.name(),
                Icon::Action(action) => action.label(),
                Icon::Extents => "Zoom Extents",
            },
        )
    });
    let color = chrome(ui, &response, selected);
    draw(ui, Rect::from_center_size(rect.center(), egui::vec2(size, size)), icon, color);
    response
}

pub fn tab(ui: &mut egui::Ui, label: &str, selected: bool) -> Response {
    #[cfg(target_os = "macos")]
    return ui.add(egui_native_look::Tab::new(label, selected));
    #[cfg_attr(target_os = "macos", allow(unreachable_code))]
    let font = egui::FontId::proportional(14.);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(galley.size().x + 16., 30.), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, ui.is_enabled(), selected, label));
    let hover_color = chrome(ui, &response, false);
    let color = if selected { Color32::from_rgb(105, 169, 255) } else { hover_color };
    ui.painter().galley(rect.center() - galley.size() * 0.5, galley, color);
    if selected {
        ui.painter().line_segment(
            [rect.left_bottom() + egui::vec2(8., -1.), rect.right_bottom() + egui::vec2(-8., -1.)],
            Stroke::new(2., crate::ACCENT),
        );
    }
    response
}

struct Mark<'a> {
    shapes: &'a RefCell<Vec<egui::Shape>>,
    rect: Rect,
}

impl Mark<'_> {
    fn add(&self, shape: impl Into<egui::Shape>) {
        self.shapes.borrow_mut().push(shape.into());
    }

    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.rect.min + egui::vec2(x, y) * self.rect.width() / 24.
    }

    fn line(&self, points: &[(f32, f32)], color: Color32) {
        if points.len() >= 2 {
            self.add(egui::Shape::line(points.iter().map(|&(x, y)| self.p(x, y)).collect(), Stroke::new(1.65, color)));
        }
    }

    fn bezier(&self, points: [(f32, f32); 4], color: Color32) {
        self.add(egui::epaint::CubicBezierShape::from_points_stroke(
            points.map(|(x, y)| self.p(x, y)),
            false,
            Color32::TRANSPARENT,
            Stroke::new(1.65, color),
        ));
    }

    fn fill(&self, points: &[(f32, f32)], color: Color32) {
        if points.len() >= 3 {
            self.add(egui::Shape::convex_polygon(
                points.iter().map(|&(x, y)| self.p(x, y)).collect(),
                color,
                Stroke::new(1., color),
            ));
        }
    }

    fn ring(&self, center: (f32, f32), radius: f32, color: Color32) {
        self.add(egui::Shape::circle_stroke(
            self.p(center.0, center.1),
            radius * self.rect.width() / 24.,
            Stroke::new(1.65, color),
        ));
    }

    fn dot(&self, center: (f32, f32), radius: f32, color: Color32) {
        self.add(egui::Shape::circle_filled(self.p(center.0, center.1), radius * self.rect.width() / 24., color));
    }

    fn arrow(&self, start: (f32, f32), end: (f32, f32), color: Color32) {
        self.line(&[start, end], color);
        let direction = egui::vec2(end.0 - start.0, end.1 - start.1).normalized();
        let normal = egui::vec2(-direction.y, direction.x);
        self.line(
            &[
                (end.0 - direction.x * 3.2 + normal.x * 2., end.1 - direction.y * 3.2 + normal.y * 2.),
                end,
                (end.0 - direction.x * 3.2 - normal.x * 2., end.1 - direction.y * 3.2 - normal.y * 2.),
            ],
            color,
        );
    }

    fn arc(&self, center: (f32, f32), radius: f32, start: f32, end: f32, color: Color32) {
        let points: Vec<_> = (0..=32)
            .map(|index| {
                let angle = (start + (end - start) * index as f32 / 32.).to_radians();
                (center.0 + radius * angle.cos(), center.1 + radius * angle.sin())
            })
            .collect();
        self.line(&points, color);
    }

    fn iso_box(&self, body: Color32, shade: Color32, highlight: Color32) {
        let top = [(12., 3.), (21., 8.), (12., 13.), (3., 8.)];
        let left = [(3., 8.), (12., 13.), (12., 22.), (3., 17.)];
        let right = [(12., 13.), (21., 8.), (21., 17.), (12., 22.)];
        self.fill(&left, shade);
        self.fill(&right, body);
        self.fill(&top, highlight.gamma_multiply(0.65));
        self.line(&[(12., 13.), (12., 22.)], highlight);
        self.line(&[(3., 8.), (12., 3.), (21., 8.), (21., 17.), (12., 22.), (3., 17.), (3., 8.)], highlight);
    }
}

/// Icons cut into triangles, for as long as they stay where they are.
#[derive(Clone, Default)]
struct Drawn {
    options: egui::epaint::TessellationOptions,
    pixels_per_point: f32,
    icons: HashMap<(Icon, [u32; 4], Color32), Arc<egui::Mesh>>,
}

/// More than any window shows at once. Scrolling leaves icons at their old places behind.
const MOST_DRAWN: usize = 1024;

fn draw(ui: &egui::Ui, rect: Rect, icon: Icon, color: Color32) {
    let options = ui.ctx().tessellation_options(|options| *options);
    let pixels_per_point = ui.pixels_per_point();
    let place = [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(f32::to_bits);
    let mesh = ui.data_mut(|data| {
        let drawn = data.get_temp_mut_or_default::<Drawn>(egui::Id::NULL);
        if drawn.options != options || drawn.pixels_per_point != pixels_per_point || drawn.icons.len() > MOST_DRAWN {
            *drawn = Drawn { options, pixels_per_point, icons: HashMap::new() };
        }
        let mesh = drawn.icons.entry((icon, place, color));
        mesh.or_insert_with(|| {
            // Discs come from the font texture otherwise, whose layout changes.
            let options = egui::epaint::TessellationOptions { prerasterized_discs: false, ..options };
            let mut tessellator = egui::epaint::Tessellator::new(pixels_per_point, options, [1, 1], Vec::new());
            let mut mesh = egui::Mesh::default();
            for shape in shapes(rect, icon, color) {
                tessellator.tessellate_shape(shape, &mut mesh);
            }
            Arc::new(mesh)
        })
        .clone()
    });
    ui.painter().add(egui::Shape::Mesh(mesh));
}

fn shapes(rect: Rect, icon: Icon, tint: Color32) -> Vec<egui::Shape> {
    let shapes = RefCell::new(Vec::new());
    let mark = Mark { shapes: &shapes, rect };
    let blue = Color32::from_rgb(92, 163, 246);
    let orange = Color32::from_rgb(248, 157, 64);
    let green = Color32::from_rgb(117, 204, 143);
    let body = if tint == Color32::from_rgb(105, 169, 255) { Color32::from_rgb(205, 215, 231) } else { tint };

    match icon {
        Icon::Tool(ToolKind::Select) => {
            mark.fill(&[(5., 2.), (5., 19.), (9.5, 15.)], body.gamma_multiply(0.3));
            mark.fill(&[(5., 2.), (9.5, 15.), (19., 13.5)], body.gamma_multiply(0.3));
            mark.fill(&[(9.5, 15.), (13., 22.), (16., 20.5), (12.5, 13.5)], body.gamma_multiply(0.3));
            mark.line(
                &[(5., 2.), (5., 19.), (9.5, 15.), (13., 22.), (16., 20.5), (12.5, 13.5), (19., 13.5), (5., 2.)],
                body,
            );
        }
        Icon::Tool(ToolKind::Eraser) => {
            mark.fill(&[(4., 15.), (15., 4.), (21., 10.), (10., 21.), (6., 21.)], orange.gamma_multiply(0.26));
            mark.line(&[(4., 15.), (15., 4.), (21., 10.), (10., 21.), (6., 21.), (4., 15.)], body);
            mark.line(&[(10., 9.), (16., 15.)], orange);
            mark.line(&[(10., 21.), (21., 10.)], blue);
        }
        Icon::Tool(ToolKind::Line) => {
            mark.line(&[(4., 19.), (20., 5.)], orange);
            mark.dot((4., 19.), 2., blue);
            mark.dot((20., 5.), 2., blue);
        }
        Icon::Tool(ToolKind::Freehand) => {
            mark.bezier([(3., 17.), (7., 4.), (9., 21.), (13., 12.)], orange);
            mark.bezier([(13., 12.), (16., 5.), (18., 8.), (21., 6.)], orange);
        }
        Icon::Tool(ToolKind::Arc) => {
            mark.arc((12., 17.), 8., 185., 355., orange);
            mark.dot((4., 17.), 1.6, blue);
            mark.dot((20., 17.), 1.6, blue);
            mark.dot((12., 9.), 1.2, orange);
        }
        Icon::Tool(ToolKind::ThreePointArc) => {
            mark.arc((12., 17.), 8., 185., 355., orange);
            for point in [(4., 17.), (12., 9.), (20., 17.)] {
                mark.dot(point, 1.7, blue);
            }
        }
        Icon::Tool(ToolKind::CenterArc) => {
            mark.arc((12., 14.), 8., 200., 340., orange);
            mark.line(&[(12., 14.), (4.5, 11.3)], blue);
            mark.line(&[(12., 14.), (19.5, 11.3)], blue);
            mark.dot((12., 14.), 1.8, blue);
        }
        Icon::Tool(ToolKind::Pie) => {
            mark.fill(&[(5., 19.), (5., 5.), (19., 19.)], orange.gamma_multiply(0.3));
            mark.arc((5., 19.), 14., 270., 360., orange);
            mark.line(&[(5., 5.), (5., 19.), (19., 19.)], orange);
            mark.dot((5., 19.), 1.4, body);
        }
        Icon::Tool(ToolKind::Rectangle) => {
            mark.fill(&[(3., 6.), (21., 6.), (21., 18.), (3., 18.)], orange.gamma_multiply(0.12));
            mark.line(&[(3., 6.), (21., 6.), (21., 18.), (3., 18.), (3., 6.)], orange);
        }
        Icon::Tool(ToolKind::RotatedRectangle) => {
            mark.fill(&[(4., 11.), (15., 4.), (21., 13.), (10., 20.)], orange.gamma_multiply(0.16));
            mark.line(&[(4., 11.), (15., 4.), (21., 13.), (10., 20.), (4., 11.)], orange);
            mark.dot((4., 11.), 1.4, blue);
        }
        Icon::Tool(ToolKind::Circle) => {
            mark.dot((12., 12.), 8.5, orange.gamma_multiply(0.13));
            mark.ring((12., 12.), 8.5, orange);
            mark.line(&[(12., 12.), (19., 8.)], blue);
            mark.dot((12., 12.), 1.5, blue);
        }
        Icon::Tool(ToolKind::Polygon) => {
            mark.fill(
                &[(12., 3.), (20., 7.5), (20., 16.5), (12., 21.), (4., 16.5), (4., 7.5)],
                orange.gamma_multiply(0.17),
            );
            mark.line(&[(12., 3.), (20., 7.5), (20., 16.5), (12., 21.), (4., 16.5), (4., 7.5), (12., 3.)], orange);
            mark.line(&[(12., 3.), (12., 12.), (20., 16.5)], blue);
        }
        Icon::Tool(ToolKind::PushPull) => {
            mark.iso_box(blue, blue.gamma_multiply(0.55), body);
            mark.arrow((12., 13.), (12., 1.), orange);
            mark.line(&[(9., 4.), (12., 1.), (15., 4.)], orange);
        }
        Icon::Tool(ToolKind::Offset) => {
            mark.line(&[(4., 6.), (19., 6.), (19., 18.), (4., 18.), (4., 6.)], body);
            mark.line(&[(8., 10.), (22., 10.), (22., 21.), (8., 21.), (8., 10.)], orange);
            mark.arrow((7., 4.), (4., 4.), blue);
        }
        Icon::Tool(ToolKind::FollowMe) => {
            mark.line(&[(3., 20.), (3., 12.), (10., 12.), (10., 5.), (17., 5.)], body);
            mark.line(&[(7., 20.), (7., 16.), (14., 16.), (14., 9.), (21., 9.)], blue);
            mark.arrow((15., 5.), (21., 5.), orange);
            mark.line(&[(21., 5.), (21., 9.)], orange);
        }
        Icon::Tool(ToolKind::Move) => {
            mark.dot((12., 12.), 2.2, orange);
            for (start, end) in
                [((12., 10.), (12., 2.)), ((14., 12.), (22., 12.)), ((12., 14.), (12., 22.)), ((10., 12.), (2., 12.))]
            {
                mark.arrow(start, end, blue);
            }
        }
        Icon::Tool(ToolKind::Rotate) => {
            mark.arc((12., 12.), 9., 35., 320., orange);
            mark.arrow((18., 5.), (21., 8.), orange);
            mark.dot((12., 12.), 1.3, blue);
        }
        Icon::Tool(ToolKind::Scale) => {
            mark.line(&[(4., 13.), (4., 20.), (11., 20.)], body);
            mark.line(&[(13., 4.), (20., 4.), (20., 11.)], body);
            mark.arrow((8., 16.), (3., 21.), orange);
            mark.arrow((16., 8.), (21., 3.), blue);
        }
        Icon::Tool(ToolKind::TapeMeasure) => {
            // Rendered tape measure casing, with a dimensional belt and a short blade.
            mark.fill(&[(4., 7.), (10., 3.), (20., 8.), (14., 12.)], Color32::from_rgb(255, 190, 88));
            mark.fill(&[(4., 7.), (14., 12.), (14., 20.), (4., 15.)], Color32::from_rgb(236, 139, 43));
            mark.fill(&[(14., 12.), (20., 8.), (20., 16.), (14., 20.)], Color32::from_rgb(194, 99, 34));
            mark.line(&[(4., 7.), (10., 3.), (20., 8.), (20., 16.), (14., 20.), (4., 15.), (4., 7.)], body);
            mark.line(&[(14., 12.), (14., 20.)], body);
            mark.line(&[(6., 13.), (11., 16.)], Color32::from_rgb(255, 224, 153));
            mark.line(&[(8., 13.), (8., 15.)], green);
            mark.line(&[(10., 14.), (10., 16.)], green);
            mark.line(&[(12., 15.), (12., 17.)], green);
            mark.line(&[(20., 10.), (22., 9.), (22., 13.), (20., 14.)], Color32::from_rgb(232, 236, 243));
            mark.line(&[(20., 10.), (22., 9.), (22., 13.)], body);
        }
        Icon::Tool(ToolKind::Protractor) => {
            mark.fill(
                &[(3., 18.), (5., 12.), (9., 8.), (12., 7.), (15., 8.), (19., 12.), (21., 18.)],
                green.gamma_multiply(0.16),
            );
            mark.arc((12., 18.), 9., 180., 360., green);
            mark.line(&[(3., 18.), (21., 18.)], body);
            for angle in [210_f32, 240., 270., 300., 330.] {
                let radians = angle.to_radians();
                mark.line(
                    &[
                        (12. + 6.5 * radians.cos(), 18. + 6.5 * radians.sin()),
                        (12. + 9. * radians.cos(), 18. + 9. * radians.sin()),
                    ],
                    green,
                );
            }
            mark.arrow((12., 18.), (17., 9.), orange);
        }
        Icon::Tool(ToolKind::Axes) => {
            mark.dot((5., 18.), 1.8, body);
            mark.arrow((5., 18.), (21., 18.), Color32::from_rgb(238, 95, 82));
            mark.arrow((5., 18.), (5., 3.), blue);
            mark.arrow((5., 18.), (16., 10.), green);
        }
        Icon::Tool(ToolKind::PaintBucket) => {
            let tilt = |(x, y): (f32, f32)| {
                let (sin, cos) = 35_f32.to_radians().sin_cos();
                (11. + (x - 11.) * cos - (y - 12.) * sin, 12. + (x - 11.) * sin + (y - 12.) * cos)
            };
            mark.line(&[(5., 8.), (6.8, 18.)].map(tilt), body);
            mark.bezier([(6.8, 18.), (7., 19.5), (15., 19.5), (15.2, 18.)].map(tilt), body);
            mark.line(&[(15.2, 18.), (17., 8.)].map(tilt), body);
            mark.bezier([(5., 8.), (5., 5.6), (17., 5.6), (17., 8.)].map(tilt), orange);
            mark.bezier([(17., 8.), (17., 10.4), (5., 10.4), (5., 8.)].map(tilt), orange);
            mark.bezier([(18.2, 12.2), (19.5, 12.5), (20.5, 13.), (20.5, 14.)], orange);
            mark.bezier([(20.5, 14.), (20., 16.), (18.4, 17.), (18.4, 18.5)], orange);
            mark.bezier([(18.4, 18.5), (18.4, 21.3), (22.6, 21.3), (22.6, 18.5)], orange);
            mark.bezier([(22.6, 18.5), (22.6, 17.), (21., 16.), (20.5, 14.)], orange);
        }
        Icon::Tool(ToolKind::Orbit) => {
            mark.arc((12., 12.), 9., 35., 320., blue);
            mark.arc((12., 12.), 5., 210., 30., body);
            mark.arrow((17., 7.), (21., 5.), orange);
            mark.dot((12., 12.), 1.4, orange);
        }
        Icon::Tool(ToolKind::Pan) => {
            mark.bezier([(8., 22.), (6., 20.), (4., 16.), (2.5, 14.)], blue);
            mark.bezier([(2.5, 14.), (0.8, 11.5), (2.8, 10.2), (4.2, 11.8)], blue);
            mark.line(&[(4.2, 11.8), (6., 14.), (6., 6.5)], blue);
            mark.bezier([(6., 6.5), (6., 3.5), (8.4, 3.5), (8.4, 6.5)], blue);
            mark.line(&[(8.4, 6.5), (8.4, 11.), (9.8, 11.), (9.8, 3.5)], blue);
            mark.bezier([(9.8, 3.5), (9.8, 0.5), (12.2, 0.5), (12.2, 3.5)], blue);
            mark.line(&[(12.2, 3.5), (12.2, 10.), (13.6, 10.), (13.6, 5.)], blue);
            mark.bezier([(13.6, 5.), (13.6, 2.), (16., 2.), (16., 5.)], blue);
            mark.line(&[(16., 5.), (16., 11.5), (17.4, 11.5), (17.4, 8.)], blue);
            mark.bezier([(17.4, 8.), (17.4, 5.), (19.8, 5.), (19.8, 8.)], blue);
            mark.line(&[(19.8, 8.), (19.8, 15.)], blue);
            mark.bezier([(19.8, 15.), (19.8, 18.), (17., 20.), (17., 22.)], blue);
            mark.line(&[(17., 22.), (8., 22.)], blue);
        }
        Icon::Tool(ToolKind::Zoom) => {
            mark.ring((10., 10.), 7., blue);
            mark.line(&[(15., 15.), (22., 22.)], blue);
            mark.line(&[(7., 10.), (13., 10.)], orange);
            mark.line(&[(10., 7.), (10., 13.)], orange);
        }
        Icon::Tool(ToolKind::ZoomWindow) => {
            mark.line(&[(3., 8.), (3., 3.), (8., 3.)], blue);
            mark.line(&[(16., 3.), (21., 3.), (21., 8.)], blue);
            mark.line(&[(3., 16.), (3., 21.), (8., 21.)], blue);
            mark.line(&[(16., 21.), (21., 21.), (21., 16.)], blue);
            mark.ring((11., 11.), 4., orange);
            mark.line(&[(14., 14.), (19., 19.)], orange);
        }
        Icon::Tool(ToolKind::PositionCamera) => {
            // A compact rendered camera: raised top plate, shaded body, lens barrel and glass.
            mark.fill(&[(3., 9.), (8., 6.), (21., 6.), (17., 9.)], Color32::from_rgb(168, 186, 209));
            mark.fill(&[(3., 9.), (17., 9.), (17., 20.), (3., 17.)], Color32::from_rgb(93, 139, 197));
            mark.fill(&[(17., 9.), (21., 6.), (21., 17.), (17., 20.)], Color32::from_rgb(58, 95, 145));
            mark.line(&[(3., 9.), (8., 6.), (21., 6.), (21., 17.), (17., 20.), (3., 17.), (3., 9.)], body);
            mark.line(&[(17., 9.), (17., 20.)], Color32::from_rgb(201, 213, 230));
            mark.fill(&[(7., 8.), (10., 5.), (14., 5.), (16., 8.)], Color32::from_rgb(226, 151, 59));
            mark.line(&[(7., 8.), (10., 5.), (14., 5.), (16., 8.)], body);
            mark.fill(&[(9., 10.), (14., 11.), (14., 16.), (9., 15.)], Color32::from_rgb(54, 74, 103));
            mark.fill(&[(9., 10.), (12., 8.5), (17., 10.), (14., 11.)], Color32::from_rgb(218, 227, 239));
            mark.fill(&[(14., 11.), (17., 10.), (17., 15.), (14., 16.)], Color32::from_rgb(46, 72, 110));
            mark.fill(&[(9., 10.), (14., 11.), (14., 16.), (9., 15.)], Color32::from_rgb(75, 171, 224));
            mark.ring((11.5, 13.), 1.5, Color32::from_rgb(190, 231, 250));
        }
        Icon::Tool(ToolKind::LookAround) => {
            mark.bezier([(2., 12.), (7., 4.), (17., 4.), (22., 12.)], blue);
            mark.bezier([(22., 12.), (17., 20.), (7., 20.), (2., 12.)], blue);
            mark.fill(
                &[(8., 12.), (10., 9.), (14., 9.), (16., 12.), (14., 15.), (10., 15.)],
                orange.gamma_multiply(0.32),
            );
            mark.ring((12., 12.), 3.4, orange);
            mark.dot((12., 12.), 1.2, blue);
        }
        Icon::Tool(ToolKind::Walk) => {
            mark.dot((12., 4.), 2., orange);
            mark.bezier([(12., 7.), (9., 8.), (9., 11.), (11., 14.)], blue);
            mark.bezier([(12., 7.), (15., 8.), (16., 11.), (11., 14.)], blue);
            mark.bezier([(11., 9.), (8., 9.), (6., 11.), (5., 14.)], body);
            mark.bezier([(12., 9.), (15., 9.), (17., 10.), (19., 10.)], body);
            mark.bezier([(11., 14.), (9., 16.), (8., 19.), (7., 22.)], orange);
            mark.bezier([(11., 14.), (14., 15.), (16., 18.), (18., 22.)], blue);
        }
        Icon::Tool(ToolKind::Dimension) => {
            mark.line(&[(4., 5.), (4., 20.)], body);
            mark.line(&[(20., 5.), (20., 20.)], body);
            mark.arrow((6., 15.), (18., 15.), green);
            mark.arrow((18., 15.), (6., 15.), green);
            mark.dot((4., 15.), 1.3, orange);
            mark.dot((20., 15.), 1.3, orange);
        }
        Icon::Tool(ToolKind::Text) => {
            mark.line(&[(4., 5.), (20., 5.)], orange);
            mark.line(&[(12., 5.), (12., 19.)], orange);
            mark.line(&[(8., 19.), (16., 19.)], orange);
        }
        Icon::Action(Action::Text3d) => {
            // Extruded capital T with three clean, shaded faces.
            mark.fill(&[(5., 5.), (19., 5.), (22., 3.), (8., 3.)], Color32::from_rgb(255, 190, 94));
            mark.fill(&[(19., 5.), (22., 3.), (22., 8.), (19., 10.)], Color32::from_rgb(189, 91, 37));
            mark.fill(
                &[(6., 6.), (18., 6.), (18., 9.), (13.5, 9.), (13.5, 19.), (10.5, 19.), (10.5, 9.), (6., 9.)],
                orange,
            );
            mark.fill(&[(18., 6.), (21., 4.), (21., 7.), (18., 9.)], Color32::from_rgb(189, 91, 37));
            mark.fill(&[(13.5, 9.), (16.5, 7.), (16.5, 17.), (13.5, 19.)], Color32::from_rgb(189, 91, 37));
            mark.line(&[(6., 6.), (9., 4.), (22., 3.), (22., 8.), (19., 10.)], body);
            mark.line(&[(19., 5.), (19., 10.)], body);
            mark.line(&[(13.5, 9.), (16.5, 7.), (16.5, 17.), (13.5, 19.)], body);
            mark.line(&[(10.5, 9.), (13.5, 9.), (13.5, 19.)], body);
        }
        Icon::Action(Action::SectionPlane) => {
            mark.iso_box(blue, blue.gamma_multiply(0.55), body);
            mark.fill(&[(1., 12.), (14., 5.), (23., 11.), (10., 18.)], orange.gamma_multiply(0.48));
            mark.line(&[(1., 12.), (14., 5.), (23., 11.), (10., 18.), (1., 12.)], orange);
        }
        Icon::Action(Action::TerrainGrid) => {
            mark.line(&[(3., 17.), (8., 14.), (13., 15.), (20., 10.)], body);
            for index in 0..4 {
                let x = 5. + index as f32 * 4.;
                mark.line(&[(x, 7.), (x, 19.)], blue);
            }
            for y in [8., 12., 16.] {
                mark.line(&[(4., y), (20., y)], orange);
            }
        }
        Icon::Action(Action::FromContours) => {
            for (y, width) in [(6., 7.), (11., 10.), (16., 12.)] {
                mark.bezier([(12. - width, y + 1.), (8., y - 2.), (16., y + 3.), (12. + width, y - 1.)], orange);
            }
            mark.arrow((12., 18.), (12., 7.), blue);
        }
        Icon::Action(Action::Smoove) => {
            mark.line(&[(2., 19.), (7., 17.), (12., 12.), (17., 17.), (22., 19.)], blue);
            mark.arrow((12., 13.), (12., 2.), orange);
        }
        Icon::Action(Action::Drape) => {
            mark.line(&[(2., 19.), (8., 16.), (15., 19.), (22., 15.)], blue);
            mark.line(&[(4., 4.), (20., 4.), (20., 8.), (4., 8.), (4., 4.)], orange);
            mark.arrow((12., 9.), (12., 17.), orange);
        }
        Icon::Action(Action::Stamp) => {
            mark.line(&[(2., 20.), (8., 16.), (16., 16.), (22., 20.)], blue);
            mark.fill(&[(7., 8.), (17., 8.), (17., 13.), (7., 13.)], orange.gamma_multiply(0.24));
            mark.line(&[(7., 8.), (17., 8.), (17., 13.), (7., 13.), (7., 8.)], orange);
            mark.line(&[(10., 8.), (10., 4.), (14., 4.), (14., 8.)], body);
        }
        Icon::Action(Action::AddDetail) => {
            mark.line(&[(3., 20.), (12., 4.), (21., 20.), (3., 20.)], blue);
            mark.line(&[(3., 20.), (12., 14.), (21., 20.)], body);
            mark.line(&[(12., 11.), (12., 18.)], orange);
            mark.line(&[(8.5, 14.5), (15.5, 14.5)], orange);
        }
        Icon::Action(Action::FlipEdge) => {
            mark.fill(&[(3., 5.), (21., 5.), (21., 19.), (3., 19.)], blue.gamma_multiply(0.12));
            mark.line(&[(3., 5.), (21., 5.), (21., 19.), (3., 19.), (3., 5.)], body);
            mark.line(&[(3., 19.), (10., 13.), (14., 10.), (21., 5.)], blue);
            mark.line(&[(3., 5.), (21., 19.)], orange);
        }
        Icon::Action(Action::MakeComponent) => {
            mark.iso_box(orange, orange.gamma_multiply(0.58), body);
            mark.line(&[(12., 13.), (12., 22.)], body);
            mark.dot((12., 8.), 1.3, blue);
        }
        Icon::Action(Action::SolidCheck) => {
            mark.iso_box(blue, blue.gamma_multiply(0.55), body);
            mark.line(&[(13., 16.), (16., 19.), (22., 12.)], green);
        }
        Icon::Action(Action::WeldEdges) => {
            mark.line(&[(3., 18.), (10., 7.), (21., 15.)], blue);
            mark.dot((10., 7.), 3.5, orange.gamma_multiply(0.35));
            mark.dot((10., 7.), 2., orange);
        }
        Icon::Action(Action::ExplodeCurves) => {
            mark.line(&[(3., 18.), (8., 11.)], blue);
            mark.line(&[(15., 7.), (21., 14.)], blue);
            mark.line(&[(10., 4.), (13., 1.)], orange);
            mark.line(&[(13., 12.), (17., 16.)], orange);
        }
        Icon::Action(Action::OrientFaces) => {
            mark.fill(&[(3., 6.), (10., 3.), (10., 15.), (3., 19.)], blue.gamma_multiply(0.22));
            mark.fill(&[(13., 6.), (20., 3.), (20., 15.), (13., 19.)], orange.gamma_multiply(0.2));
            mark.line(&[(3., 6.), (10., 3.), (10., 15.), (3., 19.), (3., 6.)], body);
            mark.line(&[(13., 6.), (20., 3.), (20., 15.), (13., 19.), (13., 6.)], body);
            mark.arrow((5., 12.), (9., 9.), orange);
            mark.arrow((15., 12.), (19., 9.), blue);
        }
        Icon::Action(Action::EditCurvePoints) => {
            mark.bezier([(3., 18.), (8., 3.), (16., 22.), (21., 7.)], blue);
            for point in [(3., 18.), (12., 12.), (21., 7.)] {
                mark.dot(point, 1.8, orange);
            }
        }
        Icon::Action(Action::ArrayAlongPath) => {
            mark.bezier([(2., 19.), (9., 20.), (14., 4.), (22., 5.)], blue);
            for (x, y) in [(3., 12.), (10., 11.), (18., 3.)] {
                mark.line(&[(x, y), (x + 4., y), (x + 4., y + 4.), (x, y + 4.), (x, y)], orange);
            }
        }
        Icon::Action(Action::DivideEdges) => {
            mark.line(&[(3., 12.), (21., 12.)], body);
            for x in [3., 9., 15., 21.] {
                mark.dot((x, 12.), 1.5, blue);
            }
            mark.line(&[(6., 8.), (6., 16.)], orange);
            mark.line(&[(12., 8.), (12., 16.)], orange);
            mark.line(&[(18., 8.), (18., 16.)], orange);
        }
        Icon::Action(Action::Fillet) => {
            mark.line(&[(3., 3.), (3., 21.), (21., 21.)], blue);
            mark.line(&[(8., 3.), (8., 11.)], orange);
            mark.bezier([(8., 11.), (8., 17.), (12., 21.), (18., 21.)], orange);
            mark.line(&[(18., 21.), (22., 21.)], orange);
        }
        Icon::Action(Action::SelectSimilar) => {
            mark.line(&[(3., 4.), (10., 4.), (10., 11.), (3., 11.), (3., 4.)], blue);
            mark.line(&[(14., 13.), (21., 13.), (21., 20.), (14., 20.), (14., 13.)], orange);
            mark.line(&[(13., 5.), (21., 5.)], body);
            mark.line(&[(13., 8.), (21., 8.)], body);
        }
        Icon::Action(Action::PasteOnFace) => {
            mark.fill(&[(3., 18.), (12., 13.), (22., 18.), (12., 23.)], blue.gamma_multiply(0.18));
            mark.line(&[(3., 18.), (12., 13.), (22., 18.), (12., 23.), (3., 18.)], blue);
            mark.line(&[(8., 3.), (16., 3.), (16., 10.), (8., 10.), (8., 3.)], orange);
            mark.arrow((12., 10.), (12., 17.), orange);
        }
        Icon::Action(Action::IntersectModel | Action::IntersectSelection) => {
            mark.ring((8., 11.), 6., blue);
            mark.ring((16., 11.), 6., orange);
            mark.fill(&[(12., 6.), (17., 11.), (12., 16.), (7., 11.)], orange.gamma_multiply(0.35));
        }
        Icon::Action(Action::SolidTools) => {
            mark.iso_box(blue, blue.gamma_multiply(0.55), body);
            mark.line(&[(3., 4.), (8., 4.), (8., 9.)], orange);
            mark.line(&[(16., 15.), (21., 15.), (21., 20.)], orange);
        }
        Icon::Action(Action::ComponentData) => {
            mark.line(&[(5., 5.), (19., 5.), (19., 19.), (5., 19.), (5., 5.)], blue);
            mark.line(&[(5., 10.), (19., 10.)], orange);
            mark.line(&[(10., 5.), (10., 19.)], orange);
            mark.dot((15., 15.), 1.8, green);
        }
        Icon::Action(Action::LiveOperations) => {
            mark.ring((12., 12.), 8., blue);
            mark.arc((12., 12.), 5., 205., 35., orange);
            mark.arrow((17., 7.), (21., 6.), orange);
            mark.dot((12., 12.), 2., green);
        }
        Icon::Action(Action::MakeGroup) => {
            mark.line(&[(4., 7.), (10., 7.), (12., 4.), (20., 4.), (20., 19.), (4., 19.), (4., 7.)], orange);
            mark.line(&[(7., 10.), (17., 10.)], blue);
            mark.line(&[(7., 14.), (14., 14.)], blue);
        }
        Icon::Action(Action::MakeUnique) => {
            mark.line(&[(4., 5.), (10., 5.), (10., 11.), (4., 11.), (4., 5.)], blue);
            mark.line(&[(14., 13.), (20., 13.), (20., 19.), (14., 19.), (14., 13.)], orange);
            mark.arrow((10., 8.), (15., 13.), green);
        }
        Icon::Action(Action::Unglue) => {
            mark.line(&[(3., 12.), (9., 7.), (12., 12.), (15., 7.), (21., 12.)], blue);
            mark.arrow((10., 15.), (4., 20.), orange);
            mark.arrow((14., 15.), (20., 20.), orange);
        }
        Icon::Action(Action::OpenGroup) => {
            mark.line(&[(3., 8.), (9., 8.), (11., 5.), (21., 5.)], body);
            mark.line(&[(3., 8.), (3., 19.), (18., 19.), (21., 9.)], body);
            mark.arrow((12., 15.), (12., 7.), orange);
        }
        Icon::Action(Action::CloseGroup) => {
            mark.line(&[(3., 8.), (9., 8.), (11., 5.), (21., 5.)], body);
            mark.line(&[(3., 8.), (3., 19.), (18., 19.), (21., 9.)], body);
            mark.arrow((12., 7.), (12., 15.), orange);
        }
        Icon::Action(Action::Explode) => {
            mark.line(&[(3., 4.), (9., 4.), (9., 10.), (3., 10.), (3., 4.)], blue);
            mark.line(&[(15., 14.), (21., 14.), (21., 20.), (15., 20.), (15., 14.)], orange);
            mark.arrow((10., 10.), (15., 14.), green);
            mark.arrow((14., 9.), (19., 4.), orange);
        }
        Icon::Action(Action::SoftenEdges) => {
            mark.bezier([(3., 17.), (8., 4.), (16., 20.), (21., 7.)], blue);
            mark.dot((3., 17.), 1.4, orange);
            mark.dot((21., 7.), 1.4, orange);
            mark.line(&[(8., 6.), (16., 18.)], green);
        }
        Icon::Action(Action::UnsoftenEdges) => {
            mark.line(&[(3., 17.), (10., 7.), (14., 17.), (21., 7.)], blue);
            mark.line(&[(8., 6.), (16., 18.)], orange);
            mark.dot((3., 17.), 1.4, orange);
            mark.dot((21., 7.), 1.4, orange);
        }
        Icon::Action(Action::HideGeometry) => {
            mark.bezier([(3., 12.), (8., 5.), (16., 5.), (21., 12.)], blue);
            mark.bezier([(21., 12.), (16., 19.), (8., 19.), (3., 12.)], blue);
            mark.line(&[(5., 19.), (19., 5.)], orange);
        }
        Icon::Action(Action::HideEdges) => {
            mark.line(&[(3., 5.), (21., 5.), (21., 19.), (3., 19.), (3., 5.)], body);
            mark.line(&[(3., 19.), (12., 5.), (21., 19.)], blue);
            mark.line(&[(3., 12.), (21., 12.)], orange);
            mark.line(&[(5., 20.), (19., 4.)], orange);
        }
        Icon::Action(Action::HideInstances) => {
            mark.line(&[(3., 7.), (10., 7.), (12., 4.), (21., 4.), (21., 19.), (3., 19.), (3., 7.)], body);
            mark.line(&[(5., 19.), (19., 5.)], orange);
        }
        Icon::Action(
            Action::UnhideGeometry | Action::UnhideSelectedGeometry | Action::UnhideInstances | Action::UnhideEdges,
        ) => {
            mark.bezier([(3., 12.), (8., 5.), (16., 5.), (21., 12.)], blue);
            mark.bezier([(21., 12.), (16., 19.), (8., 19.), (3., 12.)], blue);
            mark.dot((12., 12.), 2.3, green);
            if matches!(icon, Icon::Action(Action::UnhideSelectedGeometry)) {
                mark.line(&[(4., 20.), (9., 15.)], orange);
            } else if matches!(icon, Icon::Action(Action::UnhideInstances)) {
                mark.line(&[(4., 5.), (9., 5.), (9., 10.)], orange);
            } else if matches!(icon, Icon::Action(Action::UnhideEdges)) {
                mark.line(&[(3., 18.), (12., 5.), (21., 18.)], orange);
            }
        }
        Icon::Action(Action::ReverseFaces) => {
            mark.fill(&[(4., 6.), (12., 3.), (12., 19.), (4., 16.)], blue.gamma_multiply(0.25));
            mark.fill(&[(12., 3.), (20., 6.), (20., 16.), (12., 19.)], orange.gamma_multiply(0.25));
            mark.line(&[(4., 6.), (12., 3.), (20., 6.), (20., 16.), (12., 19.), (4., 16.), (4., 6.)], body);
            mark.arrow((8., 11.), (16., 11.), orange);
        }
        Icon::Action(Action::DeleteGuides) => {
            mark.line(&[(4., 3.), (4., 21.)], green);
            mark.line(&[(10., 3.), (10., 21.)], green);
            mark.line(&[(16., 3.), (16., 21.)], green);
            mark.line(&[(21., 5.), (3., 19.)], orange);
        }
        Icon::Action(Action::Erase) => {
            mark.fill(&[(4., 15.), (15., 4.), (21., 10.), (10., 21.), (6., 21.)], orange.gamma_multiply(0.26));
            mark.line(&[(4., 15.), (15., 4.), (21., 10.), (10., 21.), (6., 21.), (4., 15.)], body);
            mark.line(&[(10., 21.), (21., 10.)], blue);
        }
        Icon::Action(Action::SelectAll | Action::SelectNone) => {
            for (x, y) in [(4., 4.), (13., 4.), (4., 13.), (13., 13.)] {
                mark.line(
                    &[(x, y), (x + 6., y), (x + 6., y + 6.), (x, y + 6.), (x, y)],
                    if (x + y) as i32 % 2 == 0 { blue } else { orange },
                );
            }
            if matches!(icon, Icon::Action(Action::SelectAll)) {
                mark.line(&[(4., 11.), (9., 16.), (19., 5.)], green);
            }
        }
        Icon::Action(Action::ZoomExtents) => {
            for (start, end) in
                [((8., 8.), (3., 3.)), ((16., 8.), (21., 3.)), ((16., 16.), (21., 21.)), ((8., 16.), (3., 21.))]
            {
                mark.arrow(start, end, blue);
            }
            mark.ring((12., 12.), 3., orange);
        }
        Icon::Action(Action::Undo) => {
            mark.line(&[(9., 7.), (4., 12.), (9., 17.)], orange);
            mark.bezier([(5., 12.), (12., 12.), (16., 11.), (20., 17.)], blue);
        }
        Icon::Extents => {
            for (start, end) in
                [((8., 8.), (3., 3.)), ((16., 8.), (21., 3.)), ((16., 16.), (21., 21.)), ((8., 16.), (3., 21.))]
            {
                mark.arrow(start, end, blue);
            }
        }
    }
    shapes.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_icon_looks_like_a_new_one() {
        let ctx = egui::Context::default();
        ctx.tessellation_options_mut(|options| options.prerasterized_discs = false);
        let icons = [Icon::Tool(ToolKind::Select), Icon::Tool(ToolKind::Circle), Icon::Extents];
        let places = icons.map(|icon| (icon, Rect::from_min_size(egui::pos2(7.3, 20.5), egui::vec2(22., 22.))));
        let color = Color32::from_rgb(157, 166, 181);
        let frame = |scale: f32, paint: &dyn Fn(&egui::Ui)| {
            let mut input = egui::RawInput::default();
            input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
            let mut output = ctx.run_ui(input, |ui| paint(ui));
            output.textures_delta.clear();
            let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
            let meshes = primitives.into_iter().filter_map(|primitive| match primitive.primitive {
                egui::epaint::Primitive::Mesh(mesh) => Some((mesh.vertices, mesh.indices)),
                egui::epaint::Primitive::Callback(_) => None,
            });
            meshes.collect::<Vec<_>>()
        };
        for scale in [1., 1., 2., 2.] {
            let kept = frame(scale, &|ui| places.iter().for_each(|(icon, rect)| draw(ui, *rect, *icon, color)));
            let new = frame(scale, &|ui| {
                places.iter().for_each(|(icon, rect)| {
                    ui.painter().extend(shapes(*rect, *icon, color));
                });
            });
            assert!(!new.is_empty());
            assert_eq!(kept, new);
        }
    }

    #[test]
    fn selection_and_hover_preserve_toolbar_and_tab_positions() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut positions = Vec::new();
        for (selected, pointer) in
            [(false, None), (true, None), (false, Some(egui::pos2(18., 18.))), (true, Some(egui::pos2(110., 60.)))]
        {
            let mut rects = Vec::new();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(600., 200.))),
                    events: pointer.map(|p| vec![egui::Event::PointerMoved(p)]).unwrap_or_default(),
                    ..Default::default()
                },
                |ui| {
                    ui.horizontal(|ui| {
                        rects.push(button(ui, Icon::Tool(ToolKind::Select), selected, 22.).rect);
                        rects.push(button(ui, Icon::Tool(ToolKind::Move), !selected, 22.).rect);
                        rects.push(button(ui, Icon::Extents, false, 22.).rect);
                    });
                    ui.horizontal(|ui| {
                        for (index, label) in ["Model", "Properties", "Appearance"].iter().enumerate() {
                            rects.push(tab(ui, label, if selected { index == 1 } else { index == 0 }).rect);
                        }
                    });
                },
            );
            output.textures_delta.clear();
            positions.push(rects);
        }
        for actual in &positions[1..] {
            assert_eq!(actual, &positions[0]);
        }
    }
}
