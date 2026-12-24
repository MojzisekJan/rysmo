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
fn mirroring_faces_keeps_paint_on_the_side_it_was_on() {
    let mut e = Editor::new();
    let face = rectangle(&mut e, 0., 0., 1., 1., 1.);
    let red = material(&mut e);
    e.apply(Command::Paint { faces: vec![face], material: Some(red), back: false }).unwrap();
    let normal = e.mesh().face_normal(face).unwrap();
    e.apply(Command::Scale {
        elements: vec![Element::Face(face)],
        origin: DVec3::ZERO,
        factors: DVec3::new(-1., 1., 1.),
    })
    .unwrap();
    let mirrored = e.mesh().face(face).unwrap();
    assert!(e.mesh().face_normal(face).unwrap().dot(normal) > 0.99);
    assert_eq!((mirrored.material, mirrored.back_material), (Some(red), None));
}

#[test]
fn stamping_one_copy_of_a_terrain_group_leaves_the_other_alone() {
    let mut e = Editor::new();
    let made = e
        .apply(Command::CreateTerrainGrid { origin: DVec3::ZERO, u: DVec3::X * 6., v: DVec3::Y * 6., spacing: 1. })
        .unwrap();
    let Element::Instance(terrain) = made.created[0] else { panic!() };
    let copied = e
        .apply(Command::Copy { elements: vec![Element::Instance(terrain)], offset: DVec3::X * 20., copies: 1 })
        .unwrap();
    let Element::Instance(copy) = copied.created[0] else { panic!() };
    let source = rectangle(&mut e, 2., 2., 2., 2., 5.);
    let before = e.doc().clone();
    e.apply(Command::StampTerrainInstance {
        sources: vec![Element::Face(source)],
        target: terrain,
        offset: 0.5,
        height: 2.,
    })
    .unwrap();
    let mesh = |doc: &Document, id| doc.definitions[&doc.root.instances[&id].definition].mesh.clone();
    assert_ne!(mesh(e.doc(), terrain), mesh(&before, terrain));
    assert_eq!(mesh(e.doc(), copy), mesh(&before, copy));
    e.undo();
    assert_eq!(e.doc(), &before);
}

#[test]
fn exploding_a_painted_group_keeps_the_paint_everywhere() {
    let mut e = Editor::new();
    let inner = rectangle(&mut e, 0., 0., 1., 1., 1.);
    let inner = group(&mut e, vec![Element::Face(inner)]);
    let outer = rectangle(&mut e, 5., 0., 1., 1., 1.);
    let outer = group(&mut e, vec![Element::Face(outer), Element::Instance(inner)]);
    let red = material(&mut e);
    e.apply(Command::PaintInstances { instances: vec![outer], material: Some(red) }).unwrap();
    e.apply(Command::Explode { instance: outer }).unwrap();
    let child = e.doc().root.instances.values().next().unwrap();
    assert_eq!(child.material, Some(red));
    let (_, face) = e.mesh().faces().next().unwrap();
    assert_eq!((face.material, face.back_material), (Some(red), Some(red)));
}

#[test]
fn grouping_only_missing_elements_is_refused() {
    let mut e = Editor::new();
    let before = e.doc().clone();
    for element in [Element::Face(FaceId(999)), Element::Instance(InstanceId(998)), Element::Guide(GuideId(997))] {
        assert!(e.apply(Command::MakeGroup { elements: vec![element] }).is_err());
    }
    assert_eq!(e.doc(), &before);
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

#[test]
fn drawing_a_circle_or_arc_has_a_segment_limit() {
    let mut e = Editor::new();
    let (centre, normal, radius, segments, start) = (DVec3::ZERO, DVec3::Z, 1., 4097, None);
    assert!(e.apply(Command::DrawCircle { centre, normal, radius, segments, start }).is_err());
    assert!(e.apply(Command::DrawPolygon { centre, normal, radius, segments, start }).is_err());
    assert!(e.apply(Command::DrawArc { start: centre, end: DVec3::X, normal, bulge: 0.2, segments }).is_err());
}

#[test]
fn resizing_a_component_moves_its_insertion_point_and_connections() {
    let mut e = Editor::new();
    let face = rectangle(&mut e, 0., 0., 2., 2., 0.);
    let made =
        e.apply(Command::MakeComponent { elements: vec![Element::Face(face)], name: Some("Post".into()) }).unwrap();
    let Element::Instance(instance) = made.created[0] else { panic!() };
    let definition = e.doc().root.instances[&instance].definition;
    let mut settings = e.doc().definitions[&definition].component.clone();
    settings.insertion_axes.origin = DVec3::new(1., 1., 0.);
    settings
        .connections
        .insert("end".into(), rysmo_math::DrawingAxes { origin: DVec3::new(2., 0., 0.), ..Default::default() });
    e.apply(Command::SetComponentProperties { definition, name: "Post".into(), settings }).unwrap();
    e.enter(instance).unwrap();
    e.apply(Command::ResizeContext { factor: 3. }).unwrap();
    let component = &e.doc().definitions[&definition].component;
    assert_eq!(component.insertion_axes.origin, DVec3::new(3., 3., 0.));
    assert_eq!(component.connections["end"].origin, DVec3::new(6., 0., 0.));
}

#[test]
fn colours_and_display_settings_must_be_finite() {
    let mut e = Editor::new();
    let bad = [f32::NAN, 0., 0., 1.];
    assert!(e.apply(Command::AddMaterial { name: "x".into(), color: bad, texture: None }).is_err());
    let id = material(&mut e);
    assert!(e.apply(Command::SetMaterial { material: id, name: None, color: Some(bad) }).is_err());
    let style = e.doc().style;
    for style in [
        Style { background: [f32::INFINITY; 3], ..style },
        Style { sky_color: [f32::NAN; 3], ..style },
        Style { ground_color: [f32::NAN; 3], ..style },
        Style { xray_opacity: f32::NAN, ..style },
    ] {
        assert!(e.apply(Command::SetStyle { style }).is_err());
    }
}

#[test]
fn edits_naming_only_missing_elements_add_no_undo_step() {
    let mut e = Editor::new();
    let face = FaceId(999);
    let edges = vec![EdgeId(998)];
    for command in [
        Command::ReverseFaces { faces: vec![face] },
        Command::SetEdges { edges: edges.clone(), soft: Some(true), smooth: None, hidden: None },
        Command::SoftenEdges { edges, angle: 30. },
    ] {
        assert!(!e.apply(command).unwrap().changed);
    }
    assert!(!e.undo());
}

#[test]
fn restoring_a_scene_leaves_unchanged_geometry_shared_with_undo() {
    let mut e = Editor::new();
    rectangle(&mut e, 0., 0., 1., 1., 0.);
    let scene = scenes::Scene::capture(e.doc(), Default::default(), "Plan".into());
    e.apply(Command::AddScene { scene }).unwrap();
    let before = e.doc().clone();
    e.apply(Command::RestoreScene { id: before.scenes[0].id }).unwrap();
    assert!(e.mesh().shares_storage_with(&before.root.mesh));
}

#[test]
fn a_grid_spacing_rounded_from_a_fraction_makes_no_sliver_cells() {
    for spacing in [0.333_333_3, 0.142_857_1] {
        let mesh = terrain::grid(1., 1., spacing).unwrap();
        let n = (1. / spacing).round() as usize;
        assert_eq!(mesh.face_count(), n * n * 2);
        assert!(mesh.edges().all(|(id, _)| {
            let (a, b) = mesh.edge_points(id);
            a.distance(b) > spacing * 0.9
        }));
    }
}

#[test]
fn stamping_a_terrain_that_faces_down_keeps_its_facing() {
    let mut mesh = terrain::grid(6., 6., 1.).unwrap();
    let faces: Vec<_> = mesh.faces().map(|(id, _)| id).collect();
    mesh.reverse_faces(&faces);
    let segments = [[rysmo_math::DVec2::new(1.5, 1.2), rysmo_math::DVec2::new(3.5, 1.3)]];
    let cut = terrain_surface::TerrainSurface::imprint(&mesh, &segments, mesh.next_id()).unwrap();
    assert!(cut.faces().all(|(id, _)| cut.face_normal(id).unwrap().z < 0.));
}

#[test]
fn text_copied_with_a_group_named_twice_follows_its_own_copy() {
    use dimensions::{PointEntity, PointReference};
    use text::{TextAnchor, TextLeader, TextPlacement, TextReference};
    let mut e = Editor::new();
    let groups = [0., 10.].map(|x| {
        let face = rectangle(&mut e, x, 0., 1., 1., 0.);
        group(&mut e, vec![Element::Face(face)])
    });
    let definition = e.doc().root.instances[&groups[0]].definition;
    let (vertex, corner) = e.doc().definitions[&definition].mesh.vertices().map(|(id, v)| (id, v.pos)).next().unwrap();
    let reference = PointReference { path: vec![groups[0]], entity: PointEntity::Vertex { vertex } };
    let anchor = TextAnchor { point: corner, reference: Some(TextReference::Point { reference }) };
    let text = text::Text {
        content: "A".into(),
        placement: TextPlacement::Attached { anchor, leader: TextLeader::Pushpin { offset: DVec3::Z } },
        font: Default::default(),
        endpoint: text::TextEndpoint::OpenArrow,
    };
    let id = e.apply(Command::AddText { text }).unwrap().texts[0];
    let [a, b] = groups.map(Element::Instance);
    let view = rysmo_math::OrbitCamera::default().view(rysmo_math::DVec2::new(1200., 800.));
    let out = e
        .apply(Command::CopyWithText {
            elements: vec![a, a, b, Element::Text(id)],
            offset: DVec3::Y * 5.,
            copies: 1,
            pivot: DVec3::ZERO,
            view,
        })
        .unwrap();
    let TextPlacement::Attached { anchor, .. } = &e.active().texts[&out.texts[0]].placement else { panic!() };
    let (point, attached) = anchor.resolve(e.doc(), None);
    assert!(attached && point.distance(corner + DVec3::Y * 5.) < 1e-9);
}

#[test]
fn stamping_a_terrain_group_does_not_drop_its_loose_lines() {
    let mut e = Editor::new();
    let made = e
        .apply(Command::CreateTerrainGrid { origin: DVec3::ZERO, u: DVec3::X * 6., v: DVec3::Y * 6., spacing: 1. })
        .unwrap();
    let Element::Instance(target) = made.created[0] else { panic!() };
    e.enter(target).unwrap();
    let line = e
        .apply(Command::DrawLines { lines: vec![[DVec3::new(10., 0., 0.), DVec3::new(11., 0., 0.)]], facing: None })
        .unwrap()
        .created[0];
    e.exit();
    let source = rectangle(&mut e, 2., 2., 2., 2., 5.);
    let sources = vec![Element::Face(source)];
    e.apply(Command::StampTerrainInstance { sources, target, offset: 0.5, height: 2. }).unwrap();
    let definition = e.doc().root.instances[&target].definition;
    assert!(e.doc().definitions[&definition].mesh.contains(line));
}
