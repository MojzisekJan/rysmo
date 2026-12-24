use rysmo_math::DVec3;
use rysmo_model::{Command, Editor, Element, FaceId, MaterialId};

/// A place whose coordinates need more than the seven digits of an f32.
const FAR: DVec3 = DVec3::new(742_345.123, 1_043_210.456, 312.789);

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
fn obj_materials_whose_names_clash_keep_their_own_colours() {
    let mut editor = Editor::new();
    let colors = [("Red oak", [1., 0., 0., 1.]), ("Red_oak", [0., 1., 0., 1.]), ("Default", [0., 0., 1., 1.])];
    for (i, (name, color)) in colors.into_iter().enumerate() {
        let face = rectangle(&mut editor, DVec3::X * 3. * i as f64, 1.);
        let material = material(&mut editor, name, color);
        editor.apply(Command::Paint { faces: vec![face], material: Some(material), back: false }).unwrap();
    }
    rectangle(&mut editor, DVec3::X * 9., 1.);
    let export = crate::obj::export(editor.doc(), "m.mtl");
    let used: Vec<_> = export.obj.lines().filter_map(|line| line.strip_prefix("usemtl ")).collect();
    let kd = |name: &str| {
        let mut lines = export.mtl.lines().skip_while(|line| *line != format!("newmtl {name}"));
        lines.nth(1).unwrap().to_owned()
    };
    let seen: Vec<_> = used.iter().map(|name| kd(name)).collect();
    assert_eq!(seen, ["Kd 1 0 0", "Kd 0 1 0", "Kd 0 0 1", "Kd 1 1 1"], "{}", export.mtl);
    let mut names: Vec<_> = export.mtl.lines().filter(|line| line.starts_with("newmtl ")).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 4);
}
#[test]
fn obj_texture_is_tinted_only_when_the_material_says_so() {
    let mut editor = Editor::new();
    let image = editor
        .apply(Command::AddImage { name: "a.png".into(), mime: "image/png".into(), data: vec![1] })
        .unwrap()
        .image
        .unwrap();
    let texture = Some(rysmo_model::Texture { image, size: [1., 1.] });
    let id = editor
        .apply(Command::AddMaterial { name: "Brick".into(), color: [0.5, 0.25, 0.75, 1.], texture })
        .unwrap()
        .material
        .unwrap();
    assert!(crate::obj::export(editor.doc(), "m.mtl").mtl.contains("newmtl Brick\nKd 1 1 1\n"));
    let mut pbr = editor.doc().materials[&id].pbr;
    pbr.tint_texture = true;
    editor.apply(Command::SetMaterialPbr { material: id, pbr }).unwrap();
    assert!(crate::obj::export(editor.doc(), "m.mtl").mtl.contains("newmtl Brick\nKd 0.5 0.25 0.75\n"));
}
#[test]
fn obj_and_glb_keep_millimetres_far_from_the_origin() {
    let editor = cube(FAR, 0.5);
    let (lo, hi) = editor.doc().definition_bounds(None).unwrap();
    let obj = crate::obj::export(editor.doc(), "m.mtl").obj;
    for (name, bytes) in [("far.obj", obj.into_bytes()), ("far.glb", crate::gltf::export(editor.doc()))] {
        let imported = crate::import::read(name, &bytes, Default::default()).unwrap();
        let (a, b) = imported.document.definition_bounds(None).unwrap();
        assert!(a.distance(lo) < 1e-6 && b.distance(hi) < 1e-6, "{name}: {a} {b}");
    }
}
#[test]
fn stl_keeps_the_shape_far_from_the_origin() {
    let bytes = crate::print::stl(cube(FAR, 0.5).doc());
    let mut coordinates: Vec<f32> = bytes[84..]
        .chunks(50)
        .flat_map(|record| record[12..48].chunks(12).map(|p| f32::from_le_bytes(p[..4].try_into().unwrap())))
        .collect();
    coordinates.sort_by(f32::total_cmp);
    assert!((coordinates.last().unwrap() - coordinates[0] - 500.).abs() < 1e-3, "{coordinates:?}");
}
#[test]
fn print_check_measures_the_same_volume_anywhere() {
    for size in [0.02, 0.5] {
        let editor = cube(FAR, size);
        let report = crate::print::check(editor.doc());
        assert!(report.is_printable(), "{report:?}");
        let expected = (size * 1000.).powi(3);
        assert!((report.volume_mm3 - expected).abs() < expected * 1e-5, "{report:?}");
        let mut reversed = editor.doc().clone();
        let faces: Vec<_> = reversed.root.mesh.faces().map(|(id, _)| id).collect();
        reversed.root_mut().mesh.reverse_faces(&faces);
        assert_eq!(crate::print::check(&reversed).inside_out, ["Model"]);
    }
}
#[test]
fn control_characters_in_names_do_not_break_svg_and_3mf() {
    let mut editor = cube(DVec3::ZERO, 1.);
    let elements = editor.mesh().faces().map(|(id, _)| Element::Face(id)).collect();
    editor.apply(Command::MakeComponent { elements, name: Some("Leg\u{b}\u{0} <1>".into()) }).unwrap();
    let text = String::from_utf8_lossy(&crate::print::three_mf(editor.doc()).unwrap()).into_owned();
    let xml = &text[text.find("<model").unwrap()..text.find("</model>").unwrap()];
    assert!(xml.contains("Leg") && xml.contains("&lt;1&gt;"));
    let drawing = crate::drawing::Drawing {
        page_mm: [100., 100.],
        lines: vec![],
        fills: vec![],
        labels: vec![crate::drawing::Label { at: Default::default(), text: "A\u{b}B\tC\u{ffff}".into(), size: 3. }],
        scale: 1.,
    };
    for xml in [xml, &drawing.svg()] {
        assert!(!xml.chars().any(|c| c.is_control() && !"\t\r\n".contains(c) || c == '\u{ffff}'), "{xml:?}");
    }
}
#[test]
fn a_colour_beyond_the_float_range_cannot_make_a_saved_model_unreadable() {
    let mut editor = Editor::new();
    let id = material(&mut editor, "Bright", [1., 1., 0.5, 1.]);
    let mut doc = editor.doc().clone();
    doc.materials.get_mut(&id).unwrap().color = [f32::INFINITY, f32::NAN, 0.5, 1.];
    let text = crate::save(&doc);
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
/// Editing can leave such faces behind; the file must still open.
#[test]
fn faces_that_lost_their_shape_are_mended_when_a_model_opens() {
    let vertex = |id: u64, p: [f64; 3]| serde_json::json!({"id": id, "p": p});
    let edge = |id: u64, a: u64, b: u64| serde_json::json!({"id": id, "v": [a, b]});
    let file = |z: f64, y: f64, edges: Vec<serde_json::Value>| {
        serde_json::json!({"format": "rysmo", "version": 20,
            "vertices": [vertex(1, [0., 0., 0.]), vertex(2, [2., 0., 0.]), vertex(3, [2., 2. * y, z]), vertex(4, [0., 2. * y, 0.])],
            "edges": edges,
            "faces": [{"id": 9, "outer": [1, 2, 3, 4]}],
            "guides": [{"id": 10, "point": {"p": [1., 1., 1.]}}]})
        .to_string()
    };
    let edges = || vec![edge(5, 1, 2), edge(6, 2, 3), edge(7, 3, 4), edge(8, 4, 1)];
    let flat = crate::load(&file(0., 1., edges())).unwrap();
    assert_eq!((flat.root.mesh.face_count(), flat.root.mesh.edge_count()), (1, 4));
    let bent = crate::load(&file(0.001, 1., edges())).unwrap();
    assert_eq!((bent.root.mesh.face_count(), bent.root.mesh.edge_count()), (2, 5));
    assert!(bent.root.mesh.face(FaceId(9)).is_some());
    let empty = crate::load(&file(0., 0., edges()));
    assert_eq!(empty.unwrap().root.mesh.face_count(), 0);
    let open = crate::load(&file(0., 1., edges()[..3].to_vec())).unwrap();
    assert_eq!((open.root.mesh.face_count(), open.root.mesh.edge_count()), (1, 4));
    for doc in [bent, open] {
        assert_eq!(crate::load(&crate::save(&doc)).unwrap(), doc);
    }
}
#[test]
fn opening_and_saving_keeps_guide_directions() {
    let mut text = crate::save(&rysmo_model::Document::new());
    for dir in ["0.433560494,0.17001245,0.884941277", "0.918682192,0.253114365,0.303242724"] {
        let guide = format!("{{\"id\":1,\"line\":{{\"origin\":[0.0,0.0,0.0],\"dir\":[{dir}],\"hidden\":false}}}}");
        text = text.replace("\"guides\": []", &format!("\"guides\": [\n  {guide}\n]"));
        assert_eq!(crate::save(&crate::load(&text).unwrap()), text);
        text = crate::save(&rysmo_model::Document::new());
    }
}
/// The first mesh in a document that breaks the rules a stored one has to keep.
fn broken_mesh(doc: &rysmo_model::Document) -> Option<String> {
    let meshes = std::iter::once(doc.mesh()).chain(doc.definitions.values().map(|definition| &definition.mesh));
    let check = |mesh: &rysmo_mesh::Mesh| {
        let rebuilt = rysmo_mesh::Mesh::from_blocks_with_curves(
            mesh.vertices().map(|(id, vertex)| (id, vertex.clone())).collect(),
            mesh.edges().map(|(id, edge)| (id, edge.clone())).collect(),
            mesh.faces().map(|(id, face)| (id, face.clone())).collect(),
            mesh.curves().map(|(id, curve)| (id, *curve)).collect(),
        );
        mesh.validate().and(rebuilt).err().map(|error| error.to_string())
    };
    meshes.filter_map(check).next()
}

/// Whatever the editor accepts must be a sound mesh and open again after saving.
#[test]
fn random_edits_stay_sound_and_loadable() {
    let mut failures = Vec::new();
    for seed in 0..std::env::var("RYSMO_FUZZ").ok().and_then(|n| n.parse().ok()).unwrap_or(30u64) {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut unit = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut editor = Editor::new();
        let mut log = Vec::new();
        for _ in 0..40 {
            let r: [f64; 8] = std::array::from_fn(|_| unit());
            let point = |a: f64, b: f64, c: f64| {
                ((DVec3::new(a, b, c) * 8.).round() - 4.) * if r[7] < 0.2 { 0.137 } else { 1. }
            };
            let p = point(r[1], r[2], r[3]);
            let direction = DVec3::new(r[4] - 0.5, r[5] - 0.5, r[6] - 0.5).normalize_or(DVec3::Z);
            let axis = if r[7] < 0.5 { DVec3::Z } else { direction };
            let faces: Vec<_> = editor.mesh().faces().map(|(id, _)| id).collect();
            let edges: Vec<_> = editor.mesh().edges().map(|(id, _)| id).collect();
            let instances: Vec<_> =
                editor.doc().def(editor.active_definition()).unwrap().instances.keys().copied().collect();
            let pick = |n: usize| (r[1] * n as f64) as usize;
            let mut elements: Vec<Element> = Vec::new();
            if r[6] < 0.3 {
                elements.extend(faces.iter().map(|f| Element::Face(*f)));
                elements.extend(edges.iter().map(|e| Element::Edge(*e)));
                elements.extend(instances.iter().map(|i| Element::Instance(*i)));
            } else if !instances.is_empty() && r[6] < 0.5 {
                elements.push(Element::Instance(instances[pick(instances.len())]));
            } else if !faces.is_empty() && r[6] < 0.8 {
                elements.push(Element::Face(faces[pick(faces.len())]));
            } else if !edges.is_empty() {
                elements.push(Element::Edge(edges[pick(edges.len())]));
            }
            let u = direction.any_orthonormal_vector();
            let command = match (r[0] * 20.) as usize {
                0 | 1 => Command::DrawRectangle {
                    corner: p,
                    u: DVec3::X * (r[4] * 5. + 0.1),
                    v: DVec3::Y * (r[5] * 5. + 0.1),
                    facing: None,
                },
                2 => {
                    Command::DrawRectangle { corner: p, u: u * 2., v: direction.cross(u) * (r[1] + 0.1), facing: None }
                }
                3 => {
                    Command::DrawCircle { centre: p, normal: axis, radius: r[4] * 3. + 0.01, segments: 12, start: None }
                }
                4..=6 if !faces.is_empty() => Command::PushPull {
                    face: faces[pick(faces.len())],
                    distance: r[2] * 4. - 2.,
                    keep_base: r[3] < 0.2,
                },
                7 | 8 => Command::Move { elements, offset: direction * r[1] * if r[2] < 0.2 { 1e-5 } else { 1. } },
                9 => Command::Copy { elements, offset: direction * 3., copies: 2 },
                10 | 11 => Command::Rotate { elements, centre: p, axis, angle: r[2] * 360., copies: 0 },
                12 => Command::Scale { elements, origin: p, factors: DVec3::new(r[1] * 2. + 0.01, r[2] - 0.7, 1.3) },
                13 => Command::MakeGroup { elements },
                14 if !instances.is_empty() => {
                    if r[2] < 0.5 {
                        Command::Explode { instance: instances[pick(instances.len())] }
                    } else {
                        log.push(format!("enter {}", editor.enter(instances[pick(instances.len())]).is_ok()));
                        continue;
                    }
                }
                15 => {
                    editor.exit();
                    log.push("exit".into());
                    continue;
                }
                16 => Command::DrawLines { lines: vec![[p, point(r[4], r[5], r[6])]], facing: None },
                17 if !edges.is_empty() => {
                    let (from, to) = editor.mesh().edge_points(edges[pick(edges.len())]);
                    use rysmo_model::dimensions::{Dimension, DimensionAnchor, DimensionMeasure};
                    let normal = (to - from).any_orthonormal_vector();
                    let anchor = |point| DimensionAnchor { point, reference: None };
                    Command::AddDimension {
                        dimension: Dimension {
                            measure: DimensionMeasure::Linear { from: anchor(from), to: anchor(to), axis: None },
                            normal,
                            offset: normal.cross((to - from).normalize()) * r[3] * 50.,
                            text: String::new(),
                            alignment: Default::default(),
                            font: Default::default(),
                            text_position: Default::default(),
                            endpoints: Default::default(),
                        },
                    }
                }
                18 if r[2] < 0.4 => Command::ResizeContext { factor: r[3] * 20. + 0.01 },
                18 => Command::SetAxes { origin: p, x: u, y: direction.cross(u) },
                19 if r[2] < 0.5 => Command::AddGuideLine { origin: p, dir: direction },
                _ if !faces.is_empty() => Command::OffsetFace { face: faces[pick(faces.len())], distance: r[2] * 0.4 },
                _ => continue,
            };
            let text = format!("{command:?}");
            if editor.apply(command).is_err() {
                continue;
            }
            log.push(text);
            if let Some(error) = broken_mesh(editor.doc()) {
                failures.push(format!("seed {seed}, step {}: {error}\n  {}", log.len(), log.last().unwrap()));
                break;
            }
            let saved = crate::save(editor.doc());
            match crate::load(&saved) {
                Ok(loaded) => {
                    // Opening may mend a face; from then on the text stays the same.
                    let mended = crate::save(&loaded);
                    let again = crate::save(&crate::load(&mended).unwrap());
                    if let Some((a, b)) = mended.lines().zip(again.lines()).find(|(a, b)| a != b) {
                        failures.push(format!("seed {seed} changes when saved again\n  {a}\n  {b}"));
                        break;
                    }
                }
                Err(error) => {
                    failures.push(format!("seed {seed}, step {}: {error}\n  {}", log.len(), log.last().unwrap()));
                    break;
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} failures\n{}", failures.len(), failures.join("\n"));
}
