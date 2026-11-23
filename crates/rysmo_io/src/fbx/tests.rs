use super::*;
use rysmo_math::{DMat4, DVec3, DVec4};
use rysmo_mesh::{DefinitionId, InstanceId, MaterialId};
use rysmo_model::{Command, Editor, Instance};

fn rectangle() -> Document {
    let mut editor = Editor::new();
    editor.apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: None }).unwrap();
    editor.doc().clone()
}
fn instance(definition: u64, transform: DMat4, name: &str) -> Instance {
    Instance {
        definition: DefinitionId(definition),
        transform,
        name: name.into(),
        tag: None,
        material: None,
        hidden: false,
        glued_to: None,
        attributes: Default::default(),
    }
}

#[test]
fn nested_translated_copies_share_geometry_and_keep_parent_names_and_paint_variants() {
    let mut doc = rectangle();
    let part = std::mem::take(&mut doc.root);
    doc.definitions.insert(DefinitionId(100), part);
    let mut assembly = rysmo_model::Definition { name: "Assembly".into(), ..Default::default() };
    assembly
        .instances
        .insert(InstanceId(200), instance(100, DMat4::from_translation(DVec3::new(1., 2., 3.)), "Žluťoučký 🧱"));
    doc.definitions.insert(DefinitionId(101), assembly.into());
    doc.root_mut()
        .instances
        .insert(InstanceId(300), instance(101, DMat4::from_translation(DVec3::new(4., 5., 6.)), "First"));
    doc.root_mut()
        .instances
        .insert(InstanceId(301), instance(101, DMat4::from_translation(DVec3::new(7., 8., 9.)), "Second"));
    doc.root_mut()
        .instances
        .insert(InstanceId(302), Instance { hidden: true, ..instance(100, DMat4::IDENTITY, "Hidden") });
    let scene = collect::scene(&doc).unwrap();
    assert_eq!(scene.nodes.len(), 5);
    assert_eq!(scene.geometries.len(), 1);
    assert_eq!(scene.nodes[2].parent, Some(1));
    assert_eq!(scene.nodes[4].parent, Some(3));
    assert_eq!(scene.nodes[2].name, "Žluťoučký 🧱");
    assert_eq!(scene.nodes[2].translation, [1., 3., -2.]);
    assert_eq!(scene.nodes[2].geometry, scene.nodes[4].geometry);
    doc.materials.insert(
        MaterialId(500),
        rysmo_model::Material {
            name: "Red".into(),
            color: [1., 0., 0., 1.],
            texture: None,
            glow: 0.,
            pbr: Default::default(),
            section_hatch: None,
        },
    );
    doc.root_mut().instances.get_mut(&InstanceId(301)).unwrap().material = Some(MaterialId(500));
    let scene = collect::scene(&doc).unwrap();
    assert_eq!(scene.geometries.len(), 2);
    assert_ne!(scene.nodes[2].geometry, scene.nodes[4].geometry);
}

#[test]
fn mirrored_shear_retains_front_winding_world_dimensions_and_double_coordinates() {
    let mut doc = rectangle();
    let part = std::mem::take(&mut doc.root);
    doc.definitions.insert(DefinitionId(100), part);
    let matrix = DMat4::from_cols(
        DVec4::new(-2., 0., 0., 0.),
        DVec4::new(0.5, 3., 0., 0.),
        DVec4::new(0., 0., 4., 0.),
        DVec4::new(5., 7., 9., 1.),
    );
    doc.root_mut().instances.insert(InstanceId(200), instance(100, matrix, "Sheared mirror"));
    let scene = collect::scene(&doc).unwrap();
    let geometry = &scene.geometries[0];
    assert_eq!(scene.nodes[1].translation, [5., 9., -7.]);
    let mut area = 0.;
    for (triangle, normals) in geometry.indices.as_chunks::<3>().0.iter().zip(geometry.normals.as_chunks::<9>().0) {
        let points = triangle.map(|index| {
            let index = if index < 0 { !index } else { index } as usize;
            DVec3::from_slice(&geometry.positions[index * 3..index * 3 + 3])
        });
        let normal = (points[1] - points[0]).cross(points[2] - points[0]);
        area += normal.length() / 2.;
        assert!(normal.normalize().dot(DVec3::from_slice(&normals[..3])) > 0.999999);
    }
    assert!((area - 6.).abs() < 1e-12);
    doc.root_mut().instances.get_mut(&InstanceId(200)).unwrap().transform = DMat4::ZERO;
    assert!(export(&doc).is_err());
}

#[test]
fn smooth_edge_corner_normals_are_exported_without_moving_geometry() {
    let mut editor = Editor::new();
    for v in [DVec3::Y, DVec3::Z] {
        editor.apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v, facing: None }).unwrap();
    }
    let mut doc = editor.doc().clone();
    let edge = doc
        .root
        .mesh
        .edges()
        .find(|(_, e)| {
            let p = e.v.map(|v| doc.root.mesh.pos(v));
            p == [DVec3::ZERO, DVec3::X] || p == [DVec3::X, DVec3::ZERO]
        })
        .unwrap()
        .0;
    doc.root_mut().mesh.set_edge_flags(&[edge], None, Some(true), None);
    let original = doc.clone();
    let scene = collect::scene(&doc).unwrap();
    let expected = super::y_up(
        doc.root.mesh.faces().map(|(id, _)| doc.root.mesh.face_normal(id).unwrap()).sum::<DVec3>().normalize(),
    );
    assert!(expected[1].abs() > 0.5 && expected[2].abs() > 0.5);
    assert!(
        scene.geometries[0]
            .normals
            .as_chunks::<3>()
            .0
            .iter()
            .any(|n| n.iter().zip(expected).all(|(a, b)| (*a - b).abs() < 1e-9)),
        "{:?}",
        scene.geometries[0].normals
    );
    assert_eq!(doc, original);
}

#[test]
fn tint_and_opacity_baking_reuses_variants_and_does_not_modify_source_images() {
    let mut editor = Editor::new();
    editor.apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: None }).unwrap();
    let pixels = image::RgbaImage::from_pixel(1, 1, image::Rgba([128, 200, 255, 123]));
    let mut png = std::io::Cursor::new(Vec::new());
    pixels.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let original = png.into_inner();
    let image = editor
        .apply(Command::AddImage { name: "Colour".into(), mime: "image/png".into(), data: original.clone() })
        .unwrap()
        .image
        .unwrap();
    let material = editor
        .apply(Command::AddMaterial {
            name: "Tinted".into(),
            color: [0.5, 0.25, 1., 0.4],
            texture: Some(rysmo_model::Texture { image, size: [1.; 2] }),
        })
        .unwrap()
        .material
        .unwrap();
    let mut doc = editor.doc().clone();
    doc.materials.get_mut(&material).unwrap().pbr.tint_texture = true;
    let other = MaterialId(900);
    doc.materials.insert(other, doc.materials[&material].clone());
    let used = std::collections::BTreeSet::from([Some(material), Some(other)]);
    let mut warnings = std::collections::BTreeSet::new();
    let textures = images::prepare(&doc, &used, &mut warnings).unwrap();
    assert_eq!(textures.files.len(), 1);
    let image_data = image::load_from_memory(&textures.files[0].1).unwrap().to_rgba8();
    assert_eq!(image_data.get_pixel(0, 0).0, [61, 48, 255, 49]);
    assert_eq!(*doc.images[&image].bytes, original);
    assert_eq!(textures.materials[&material], textures.materials[&other]);
}

#[test]
fn empty_scene_is_deterministic_and_has_a_binary_header() {
    let doc = Document::new();
    let a = export(&doc).unwrap();
    let b = export(&doc).unwrap();
    assert!(a.model.starts_with(b"Kaydara FBX Binary  \0\x1a\0"));
    assert_eq!(a.model, b.model);
    assert_eq!(a.nodes, 1);
    assert_eq!(a.meshes, 0);
}
