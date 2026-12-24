use rysmo_math::DVec3;
use rysmo_model::{Command, Editor, Element, FaceId, MaterialId};

fn rectangle(editor: &mut Editor, corner: DVec3, size: f64) -> FaceId {
    let before: Vec<_> = editor.mesh().faces().map(|(id, _)| id).collect();
    editor
        .apply(Command::DrawRectangle { corner, u: DVec3::X * size, v: DVec3::Y * size, facing: Some(DVec3::Z) })
        .unwrap();
    editor.mesh().faces().map(|(id, _)| id).find(|id| !before.contains(id)).unwrap()
}
fn cube(corner: DVec3, size: f64) -> Editor {
    let mut editor = Editor::new();
    let face = rectangle(&mut editor, corner, size);
    editor.apply(Command::PushPull { face, distance: size, keep_base: false }).unwrap();
    editor
}
fn material(editor: &mut Editor, name: &str, color: [f32; 4]) -> MaterialId {
    editor.apply(Command::AddMaterial { name: name.into(), color, texture: None }).unwrap().material.unwrap()
}
#[test]
fn a_colour_beyond_the_float_range_cannot_make_a_saved_model_unreadable() {
    let mut editor = Editor::new();
    material(&mut editor, "Bright", [f32::INFINITY, f32::NAN, 0.5, 1.]);
    let text = crate::save(editor.doc());
    let loaded = crate::load(&text).unwrap();
    assert!(loaded.materials.values().next().unwrap().color.iter().all(|c| c.is_finite()));
    let written = text.replace("0.5", "1e300");
    assert!(written.contains("1e300"));
    assert!(crate::load(&written).is_err());
}
#[test]
fn a_component_whose_cutting_outline_was_opened_can_be_reopened() {
    use rysmo_model::components::GlueMode;
    let mut editor = Editor::new();
    let elements = editor
        .apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: None })
        .unwrap()
        .created;
    let made = editor.apply(Command::MakeComponent { elements, name: Some("Window".into()) }).unwrap();
    let Element::Instance(instance) = made.created[0] else { panic!() };
    let definition = editor.doc().root.instances[&instance].definition;
    let mut settings = editor.doc().definitions[&definition].component.clone();
    settings.glue = GlueMode::Any;
    settings.cut_opening = true;
    editor.apply(Command::SetComponentProperties { definition, name: "Window".into(), settings }).unwrap();
    editor.enter(instance).unwrap();
    let edge = editor.mesh().edges().next().unwrap().0;
    editor.apply(Command::Erase { elements: vec![Element::Edge(edge)] }).unwrap();
    editor.exit();
    let loaded = crate::load(&crate::save(editor.doc())).unwrap();
    assert!(loaded.definitions[&definition].component.cut_opening);
    assert_eq!(loaded.definitions[&definition].mesh.edge_count(), 3);
}
#[test]
fn a_cutting_component_without_glue_from_sketchup_can_be_saved_and_reopened() {
    let mut editor = cube(DVec3::ZERO, 1.);
    let elements = editor.mesh().faces().map(|(id, _)| Element::Face(id)).collect();
    editor.apply(Command::MakeComponent { elements, name: Some("Cutter".into()) }).unwrap();
    let mut doc = editor.doc().clone();
    let definition = *doc.definitions.keys().next().unwrap();
    doc.def_mut(Some(definition)).unwrap().component.cut_opening = true;
    crate::load(&crate::save(&doc)).unwrap();
}
#[test]
fn odd_snapping_steps_axes_and_tiny_curves_do_not_refuse_a_sketchup_file() {
    let mut editor = Editor::new();
    let circle = Command::DrawCircle { centre: DVec3::ZERO, normal: DVec3::Z, radius: 0.5, segments: 12, start: None };
    editor.apply(circle).unwrap();
    let mut doc = editor.doc().clone();
    doc.measurement.angle_snap = Some(0.05);
    doc.root_mut().axes.x = DVec3::X * 1e200;
    let bytes = crate::skp::export(&doc, crate::skp::Version::V2017).unwrap().bytes;
    let imported = crate::import::read("snap.skp", &bytes, Default::default()).unwrap();
    assert_eq!(imported.document.measurement.angle_snap, None);
    assert!(imported.document.root.axes.valid());
    assert_eq!(imported.document.root.mesh.face_count(), 1);
    let options = crate::import::Options { unit_scale: Some(5e-7), ..Default::default() };
    let tiny = crate::import::read("tiny.skp", &bytes, options).unwrap();
    assert_eq!(tiny.document.root.mesh.edge_count(), 12);
}
