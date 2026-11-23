use rysmo_math::DVec3;
use rysmo_model::{Command, Editor, Element, parametric::Spec};

#[test]
fn live_architectural_opening_and_instance_parameters_survive_native_roundtrip() {
    let mut editor = Editor::with_document(Spec::default().document().unwrap());
    let instance = *editor.doc().root.instances.keys().next().unwrap();
    let original = editor.doc().root.instances[&instance].definition;
    editor
        .apply(Command::Copy { elements: vec![Element::Instance(instance)], offset: DVec3::X * 10., copies: 1 })
        .unwrap();
    let made = editor
        .apply(Command::DrawRectangle {
            corner: DVec3::new(0., 2., 0.),
            u: DVec3::X * 6.,
            v: DVec3::Z * 5.,
            facing: None,
        })
        .unwrap();
    let face = made.created.iter().find_map(|e| if let Element::Face(id) = e { Some(*id) } else { None }).unwrap();
    editor.apply(Command::AttachParametric { instance, face }).unwrap();
    let spec = Spec::Window { width: 2., height: 1.6, depth: 0.12, frame: 0.06, columns: 3 };
    editor.apply(Command::SetInstanceParametric { instance, spec: spec.clone() }).unwrap();
    let source = crate::save(editor.doc());
    let restored = crate::load(&source).unwrap();
    assert_eq!(crate::save(&restored), source);
    let item = &restored.root.instances[&instance];
    assert_eq!(item.glued_to, Some(face));
    assert_ne!(item.definition, original);
    assert_eq!(restored.definitions[&item.definition].parametric, Some(spec));
    assert_eq!(restored.definitions[&original].parametric, Some(Spec::default()));
    assert!((restored.effective_mesh(None).face_area(face) - (30. - 3.2)).abs() < 1e-8);
    let mut reopened = Editor::with_document(restored);
    reopened.apply(Command::UnglueInstances { instances: vec![instance] }).unwrap();
    assert!((reopened.doc().effective_mesh(None).face_area(face) - 30.).abs() < 1e-9);
    reopened.undo();
    assert!((reopened.doc().effective_mesh(None).face_area(face) - (30. - 3.2)).abs() < 1e-8);
}
