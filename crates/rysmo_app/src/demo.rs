//! Sample model shared by both rendering hosts.

use crate::state::App3d;
use rysmo_math::DVec3;
use rysmo_model::{Command, Element};
use rysmo_tools::ToolKind;

/// A box with a pocket, a cylinder and the Push/Pull tool active, so a screenshot shows
/// faces, edges, a selection and the UI.
pub fn create(app: &mut App3d) {
    let e = &mut app.editor;
    let _ = e.apply(Command::DrawRectangle {
        corner: DVec3::ZERO,
        u: DVec3::new(3.0, 0.0, 0.0),
        v: DVec3::new(0.0, 2.0, 0.0),
        facing: None,
    });
    let base = e.mesh().faces().next().map(|(f, _)| f);
    if let Some(f) = base {
        let _ = e.apply(Command::PushPull { face: f, distance: -1.2, keep_base: false });
    }
    let _ = e.apply(Command::DrawRectangle {
        corner: DVec3::new(0.5, 0.5, 1.2),
        u: DVec3::new(1.2, 0.0, 0.0),
        v: DVec3::new(0.0, 1.0, 0.0),
        facing: None,
    });
    let top = e.mesh().faces().find(|(f, _)| e.mesh().face_contains(*f, DVec3::new(1.0, 1.0, 1.2))).map(|(f, _)| f);
    if let Some(f) = top {
        let _ = e.apply(Command::PushPull { face: f, distance: -0.6, keep_base: false });
    }
    let _ = e.apply(Command::DrawCircle {
        centre: DVec3::new(4.5, 1.0, 0.0),
        normal: DVec3::Z,
        radius: 0.7,
        segments: 24,
        start: None,
    });
    let disc = e.mesh().faces().find(|(f, _)| e.mesh().face_contains(*f, DVec3::new(4.5, 1.0, 0.0))).map(|(f, _)| f);
    if let Some(f) = disc {
        let _ = e.apply(Command::PushPull { face: f, distance: -0.5, keep_base: false });
    }
    // The cylinder becomes a component, copied twice along red.
    let cylinder: Vec<Element> = {
        let m = e.mesh();
        let near = |p: DVec3| p.distance(DVec3::new(4.5, 1.0, p.z)) < 0.75;
        let faces =
            m.faces().filter(|(_, x)| m.loop_points(&x.outer).iter().all(|p| near(*p))).map(|(f, _)| Element::Face(f));
        let edges = m.edges().filter(|(id, _)| {
            let (a, b) = m.edge_points(*id);
            near(a) && near(b)
        });
        faces.chain(edges.map(|(id, _)| Element::Edge(id))).collect()
    };
    if let Ok(out) = e.apply(Command::MakeComponent { elements: cylinder, name: Some("Drum".into()) }) {
        let _ = e.apply(Command::Copy { elements: out.created.clone(), offset: DVec3::new(1.8, 0.0, 0.0), copies: 2 });
        e.set_selection(out.created);
    }
    // Paint: brick on the box's front, see-through glass on the pocket's floor.
    let brick = e
        .apply(Command::AddMaterial { name: "Brick".into(), color: [0.66, 0.30, 0.22, 1.0], texture: None })
        .ok()
        .and_then(|o| o.material);
    let front = e.mesh().faces().find(|(f, _)| e.mesh().face_contains(*f, DVec3::new(1.5, 0.0, 0.6))).map(|(f, _)| f);
    if let Some(f) = front {
        let _ = e.apply(Command::Paint { faces: vec![f], material: brick, back: false });
    }
    let _ = e.apply(Command::AddGuideLine { origin: DVec3::new(0.0, -0.5, 0.0), dir: DVec3::X });
    app.camera.frame(DVec3::new(-0.5, -0.5, 0.0), DVec3::new(8.5, 2.5, 1.2));
    app.camera.distance *= 0.85;
    app.set_tool(ToolKind::Select);
}
