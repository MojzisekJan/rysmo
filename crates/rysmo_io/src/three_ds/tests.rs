use super::*;
use rysmo_math::DVec3;
use rysmo_model::{Command, Editor, Texture};

fn word(bytes: &[u8], at: usize) -> usize {
    u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()) as usize
}
fn long(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

fn chunks<'a>(bytes: &'a [u8], found: &mut Vec<(u16, &'a [u8])>) {
    let mut offset = 0;
    while offset < bytes.len() {
        let id = word(bytes, offset) as u16;
        let length = long(bytes, offset + 2);
        assert!(length >= 6 && offset + length <= bytes.len());
        let body = &bytes[offset + 6..offset + length];
        found.push((id, body));
        match id {
            0x4d4d | 0x3d3d | 0x4100 | 0xafff | 0xa020 | 0xa050 | 0xa200 => chunks(body, found),
            0x4000 => chunks(&body[body.iter().position(|&b| b == 0).unwrap() + 1..], found),
            0x4120 => chunks(&body[2 + word(body, 0) * 8..], found),
            _ => {}
        }
        offset += length;
    }
    assert_eq!(offset, bytes.len());
}

fn triangle(x: f64) -> Triangle {
    Triangle {
        points: [DVec3::new(x, 0., 0.), DVec3::new(x + 1., 0., 0.), DVec3::new(x, 1., 0.)],
        normal: DVec3::Z,
        uv: [[0., 0.], [1., 0.], [0., 1.]],
        material: None,
        boundary: [true, false, true],
    }
}

#[test]
fn splits_vertex_and_face_counts_without_overflow_or_missing_indices() {
    for distinct in [false, true] {
        let geometry = Geometry {
            name: "Large".into(),
            triangles: (0..65536).map(|i| triangle(if distinct { i as f64 * 2. } else { 0. })).collect(),
            lines: vec![],
        };
        let mut writer = Writer::default();
        let mut serial = 0;
        write_geometry(&mut writer, &geometry, &mut serial, &BTreeMap::from([(None, 0)]), &mut false).unwrap();
        let mut records = vec![];
        chunks(&writer.0, &mut records);
        let vertices: Vec<_> = records.iter().filter(|(id, _)| *id == 0x4110).map(|(_, data)| word(data, 0)).collect();
        let faces: Vec<_> = records.iter().filter(|(id, _)| *id == 0x4120).map(|(_, data)| *data).collect();
        assert_eq!(faces.iter().map(|data| word(data, 0)).sum::<usize>(), 65536);
        assert_eq!(vertices.len(), serial);
        assert_eq!(serial, if distinct { 4 } else { 2 });
        for (faces, count) in faces.into_iter().zip(vertices) {
            assert!(count <= MAX_ITEMS);
            for face in faces[2..2 + word(faces, 0) * 8].as_chunks::<8>().0 {
                for at in [0, 2, 4] {
                    assert!(word(face, at) < count);
                }
                assert_eq!(word(face, 6), 5);
            }
        }
    }
}

#[test]
fn material_groups_uvs_and_safe_shared_image_names_survive_packaging() {
    let mut editor = Editor::new();
    editor.apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X * 2., v: DVec3::Y, facing: None }).unwrap();
    let face = editor.mesh().faces().next().unwrap().0;
    let image = editor
        .apply(Command::AddImage { name: "../bad name.png".into(), mime: "image/png".into(), data: vec![1, 2, 3] })
        .unwrap()
        .image
        .unwrap();
    let material = editor
        .apply(Command::AddMaterial {
            name: "Unicode Žluťoučký".into(),
            color: [0.2, 0.4, 0.6, 0.5],
            texture: Some(Texture { image, size: [1.; 2] }),
        })
        .unwrap()
        .material;
    editor.apply(Command::Paint { faces: vec![face], material, back: false }).unwrap();
    let original = editor.doc().clone();
    let output = export(editor.doc()).unwrap();
    assert_eq!((output.meshes, output.triangles), (1, 2));
    assert_eq!(output.images, vec![("t0000000.png".into(), vec![1, 2, 3])]);
    let mut records = vec![];
    chunks(&output.model, &mut records);
    assert!(records.iter().any(|(id, data)| *id == 0xa300 && *data == b"t0000000.png\0"));
    let (_, group) = records.iter().find(|(id, _)| *id == 0x4130).unwrap();
    let end = group.iter().position(|&b| b == 0).unwrap();
    assert_eq!(&group[..end], b"m00000");
    assert_eq!(word(group, end + 1), 2);
    let (_, uv) = records.iter().find(|(id, _)| *id == 0x4140).unwrap();
    assert_eq!(word(uv, 0), 4);
    let values: Vec<_> = uv[2..].as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    let (_, faces) = records.iter().find(|(id, _)| *id == 0x4120).unwrap();
    let geometry = crate::exchange::collect(editor.doc());
    for (i, triangle) in geometry[0].triangles.iter().enumerate() {
        for (corner, uv) in triangle.uv.iter().enumerate() {
            let vertex = word(faces, 2 + i * 8 + corner * 2);
            assert_eq!(values[vertex * 2], uv[0] as f32);
            assert_eq!(values[vertex * 2 + 1], -uv[1] as f32);
        }
    }
    let download = output.download().unwrap();
    assert!(download.packaged && download.bytes.starts_with(b"PK"));
    assert_eq!(editor.doc(), &original);
}

#[test]
fn rejects_float_collapse_and_reports_precision_loss_and_omitted_lines() {
    let mut editor = Editor::new();
    editor
        .apply(Command::DrawRectangle { corner: DVec3::new(1e9, 0., 0.), u: DVec3::X, v: DVec3::Y, facing: None })
        .unwrap();
    assert!(export(editor.doc()).err().unwrap().contains("rounding"));
    let mut editor = Editor::new();
    editor
        .apply(Command::DrawRectangle { corner: DVec3::new(1000.123, 0., 0.), u: DVec3::X, v: DVec3::Y, facing: None })
        .unwrap();
    editor.apply(Command::DrawLines { lines: vec![[DVec3::splat(5.), DVec3::splat(6.)]], facing: None }).unwrap();
    let output = export(editor.doc()).unwrap();
    assert!(output.warnings.iter().any(|w| w.contains("32-bit")));
    assert!(output.warnings.iter().any(|w| w.contains("Loose lines")));
    assert!(!output.download().unwrap().packaged);
    let output = export(&Document::new()).unwrap();
    assert_eq!(output.meshes, 0);
    assert_eq!(output.triangles, 0);
}
