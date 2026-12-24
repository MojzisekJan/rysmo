//! Tests for what edits must keep: shared copies, paint, saved scenes and valid numbers.

use rysmo_math::DVec3;

use crate::*;

fn rectangle(e: &mut Editor, x: f64, y: f64, w: f64, d: f64, z: f64) -> FaceId {
    let before: Vec<_> = e.mesh().faces().map(|(id, _)| id).collect();
    e.apply(Command::DrawRectangle {
        corner: DVec3::new(x, y, z),
        u: DVec3::X * w,
        v: DVec3::Y * d,
        facing: Some(DVec3::Z),
    })
    .unwrap();
    e.mesh().faces().map(|(id, _)| id).find(|id| !before.contains(id)).unwrap()
}

fn group(e: &mut Editor, elements: Vec<Element>) -> InstanceId {
    match e.apply(Command::MakeGroup { elements }).unwrap().created[0] {
        Element::Instance(id) => id,
        _ => unreachable!(),
    }
}

fn material(e: &mut Editor) -> MaterialId {
    let command = Command::AddMaterial { name: "Red".into(), color: [1., 0., 0., 1.], texture: None };
    e.apply(command).unwrap().material.unwrap()
}

#[test]
fn an_environment_a_scene_still_uses_is_kept() {
    let mut e = Editor::new();
    let environment =
        |data: u8| Command::SetEnvironment { name: "sky".into(), mime: "image/png".into(), data: vec![data; 4] };
    let first = e.apply(environment(1)).unwrap().image.unwrap();
    let scene = scenes::Scene::capture(e.doc(), Default::default(), "Morning".into());
    e.apply(Command::AddScene { scene }).unwrap();
    let scene = e.doc().scenes[0].id;
    let second = e.apply(environment(2)).unwrap().image.unwrap();
    assert!(e.doc().images.contains_key(&first));
    e.apply(Command::RestoreScene { id: scene }).unwrap();
    assert_eq!(e.doc().style.environment_image, Some(first));
    assert!(e.doc().images.contains_key(&first));
    // Nothing shows the second one any more, and without the scene nothing holds the first.
    assert!(!e.doc().images.contains_key(&second));
    let plain = Style { environment_image: None, ..e.doc().style };
    e.apply(Command::SetStyle { style: plain }).unwrap();
    e.apply(Command::SetScene { id: scene, scene: None }).unwrap();
    assert!(!e.doc().images.contains_key(&first));
}

#[test]
fn a_scene_naming_a_missing_environment_is_refused() {
    let mut e = Editor::new();
    let mut scene = scenes::Scene::capture(e.doc(), Default::default(), "Lost".into());
    scene.style.environment_image = Some(ImageId(999));
    assert!(e.apply(Command::AddScene { scene }).is_err());
}
