use rysmo_math::DVec3;
use rysmo_model::{Command, Editor, MaterialId};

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
