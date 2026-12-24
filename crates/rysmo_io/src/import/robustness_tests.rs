use super::*;
use rysmo_math::DVec3;
use serde_json::{Value, json};

const Z_UP: Options = Options { unit_scale: None, obj_up: UpAxis::Z, curve_segments: 24 };

fn dxf(blocks: &str, entities: &str) -> String {
    format!("0 SECTION 2 BLOCKS {blocks} 0 ENDSEC 0 SECTION 2 ENTITIES {entities} 0 ENDSEC 0 EOF ")
        .split_whitespace()
        .map(|word| format!("{word}\n"))
        .collect()
}
fn bounds(imported: &Imported) -> (DVec3, DVec3) {
    imported.document.definition_bounds(None).unwrap()
}
fn glb(json: &Value, binary: &[u8]) -> Vec<u8> {
    let mut text = json.to_string().into_bytes();
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let mut binary = binary.to_vec();
    while !binary.len().is_multiple_of(4) {
        binary.push(0);
    }
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend((28 + text.len() as u32 + binary.len() as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend((binary.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(binary);
    out
}

#[test]
fn a_large_slightly_bent_polygon_is_split_instead_of_refusing_the_file() {
    let text = b"v 0 0 0\nv 60 0 0\nv 60 60 0.00008\nv 0 60 0\nf 1 2 3 4\n";
    let imported = read("facade.obj", text, Z_UP).unwrap();
    assert_eq!(imported.document.root.mesh.face_count(), 2);
    crate::load(&crate::save(&imported.document)).unwrap();
}
#[test]
fn faces_without_area_are_skipped_with_a_warning() {
    let text = b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 2 0 0\nv 5 5 5\nf 1 1 2\nf 1 2 4\nf 1 2 3\n";
    let imported = read("panel.obj", text, Z_UP).unwrap();
    assert_eq!(imported.document.root.mesh.face_count(), 1);
    assert_eq!(imported.document.root.mesh.vertex_count(), 3);
    assert!(imported.warnings.iter().any(|w| w.contains("2 faces")), "{:?}", imported.warnings);
}
#[test]
fn a_sliver_that_rounding_would_flatten_does_not_make_the_saved_file_unreadable() {
    for height in ["0.000000004", "0.00000002", "0.0000001", "0.000002"] {
        let text = format!("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0.0000005 {height} 0\nv 0.000001 0 0\nf 1 2 3\nf 1 4 5\n");
        let imported = read("sliver.obj", text.as_bytes(), Z_UP).unwrap();
        crate::load(&crate::save(&imported.document)).unwrap_or_else(|e| panic!("{height}: {e}"));
    }
}
#[test]
fn obj_records_continue_after_a_backslash() {
    let text = b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 \\\r\n 3 \\\n4\n";
    assert_eq!(read("panel.obj", text, Z_UP).unwrap().document.root.mesh.faces().next().unwrap().1.outer.len(), 4);
    assert!(read("end.obj", b"v 0 0 0\nv 1 0 0\nv 1 1 0\nf 1 2 3 \\", Z_UP).is_ok());
}
#[test]
fn text_files_in_a_national_code_page_open() {
    assert!(read("panel.obj", b"# st\xecna\nv 0 0 0\nv 1 0 0\nv 1 1 0\nusemtl b\xedl\xe1\nf 1 2 3\n", Z_UP).is_ok());
    // Two block names that differ only in accented letters stay apart.
    let text = dxf(
        "0 BLOCK 2 @ 0 LINE 8 0 10 0 20 0 11 1 21 0 0 ENDBLK 0 BLOCK 2 $ 0 LINE 8 0 10 0 20 0 11 7 21 0 0 ENDBLK",
        "0 INSERT 2 @ 8 0 10 0 20 0",
    );
    let bytes: Vec<u8> = text
        .bytes()
        .map(|b| match b {
            b'@' => 0xe8,
            b'$' => 0xf8,
            _ => b,
        })
        .collect();
    let imported = read("plan.dxf", &bytes, Options::default()).unwrap();
    assert!((bounds(&imported).1.x - 1.).abs() < 1e-9);
    assert!(imported.warnings.iter().any(|w| w.contains("UTF-8")));
}
#[test]
fn dxf_inserts_with_attributes_open() {
    let text = dxf(
        "0 BLOCK 2 DOOR 0 LINE 8 0 10 0 20 0 11 1 21 0 0 ENDBLK",
        "0 INSERT 2 DOOR 8 0 66 1 10 5 20 0 0 ATTRIB 8 0 10 0 20 0 1 D1 0 SEQEND 8 0 0 LINE 8 0 10 0 20 0 11 0 21 3",
    );
    let imported = read("door.dxf", text.as_bytes(), Options::default()).unwrap();
    assert_eq!(bounds(&imported), (DVec3::ZERO, DVec3::new(6., 3., 0.)));
}
#[test]
fn dxf_paper_space_stays_out_of_the_model() {
    let text = dxf(
        "0 BLOCK 2 A 0 LINE 8 0 10 0 20 0 11 1 21 0 0 ENDBLK",
        "0 LINE 8 0 10 0 20 0 11 1 21 1 0 LINE 8 0 67 1 10 0 20 0 11 900 21 0 \
0 POLYLINE 8 0 67 1 0 VERTEX 8 0 10 0 20 0 0 VERTEX 8 0 10 800 20 0 0 SEQEND \
0 INSERT 2 A 8 0 67 1 66 1 10 700 20 0 0 ATTRIB 8 0 10 0 20 0 0 SEQEND",
    );
    let imported = read("sheet.dxf", text.as_bytes(), Options::default()).unwrap();
    assert_eq!(bounds(&imported).1, DVec3::new(1., 1., 0.));
    assert!(imported.warnings.iter().any(|w| w.contains("Paper-space")));
}
#[test]
fn dxf_solids_follow_their_extrusion_direction() {
    let text = dxf("", "0 SOLID 8 0 10 1 20 0 11 2 21 0 12 1 22 1 13 2 23 1 210 0 220 0 230 -1");
    let (lo, hi) = bounds(&read("solid.dxf", text.as_bytes(), Options::default()).unwrap());
    assert!(lo.distance(DVec3::new(-2., 0., 0.)) < 1e-9 && hi.distance(DVec3::new(-1., 1., 0.)) < 1e-9, "{lo} {hi}");
}
#[test]
fn dxf_spline_control_points_are_not_drawn() {
    let text = dxf(
        "",
        "0 POLYLINE 8 0 70 4 0 VERTEX 8 0 10 0 20 9 70 16 0 VERTEX 8 0 10 0 20 0 70 8 0 VERTEX 8 0 10 1 20 1 70 8 0 SEQEND",
    );
    assert_eq!(bounds(&read("spline.dxf", text.as_bytes(), Options::default()).unwrap()).1, DVec3::new(1., 1., 0.));
}
#[test]
fn dxf_blank_lines_after_the_end_are_ignored() {
    let text = dxf("", "0 LINE 8 0 10 0 20 0 11 1 21 1") + "\n";
    read("line.dxf", text.as_bytes(), Options::default()).unwrap();
    assert!(read("cut.dxf", text.trim_end().trim_end_matches("EOF").as_bytes(), Options::default()).is_err());
}
#[test]
fn repeated_inserts_of_a_long_block_are_bounded() {
    let vertices: String = (0..20_000).map(|i| format!("10 {i} 20 {} ", i % 7)).collect();
    let insert = "0 INSERT 2 A 8 0 ".repeat(3_000);
    let text = dxf(&format!("0 BLOCK 2 A 0 HATCH 8 0 {vertices}0 ENDBLK"), &format!("{insert}0 LINE 8 0 11 1"));
    let error = read("repeat.dxf", text.as_bytes(), Options::default()).err().unwrap();
    assert!(error.to_string().contains("budget"), "{error}");
}

fn triangle_glb(images: Value, extra: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut binary = Vec::new();
    for value in [0f32, 0., 0., 1., 0., 0., 0., 1., 0.] {
        binary.extend(value.to_le_bytes());
    }
    // For one test: a fourth corner, and the indices of a whole and an empty triangle.
    for value in [2f32, 0., 0.] {
        binary.extend(value.to_le_bytes());
    }
    binary.extend([0u8, 1, 2, 0, 1, 3]);
    let mut json = json!({
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "material": 0}]}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "type": "VEC3", "count": 3}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 36}],
        "buffers": [{"byteLength": 36}],
        "images": images, "textures": [{"source": 0}],
        "materials": [{"normalTexture": {"index": 0}}],
    });
    extra(&mut json);
    glb(&json, &binary)
}
fn image_uri(format: image::ImageFormat, mime: &str) -> Value {
    use base64::Engine as _;
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 2).write_to(&mut bytes, format).unwrap();
    let data = base64::engine::general_purpose::STANDARD.encode(bytes.into_inner());
    json!([{"uri": format!("data:{mime};base64,{data}"), "mimeType": mime}])
}
#[test]
fn glb_image_type_comes_from_its_contents() {
    let bytes = triangle_glb(image_uri(image::ImageFormat::Png, "image/jpeg"), |_| {});
    let imported = read("panel.glb", &bytes, Options::default()).unwrap();
    assert_eq!(imported.document.images.values().next().unwrap().mime, "image/png");
    crate::load(&crate::save(&imported.document)).unwrap();
}
#[test]
fn glb_indices_shared_by_many_primitives_are_bounded() {
    let bytes = triangle_glb(image_uri(image::ImageFormat::Png, "image/png"), |json| {
        json["accessors"]
            .as_array_mut()
            .unwrap()
            .push(json!({"componentType": 5125, "type": "SCALAR", "count": 600_000, "sparse": {"count": 0,
                "indices": {"bufferView": 0, "componentType": 5125}, "values": {"bufferView": 0}}}));
        json["meshes"][0]["primitives"] =
            vec![json!({"attributes": {"POSITION": 0}, "indices": 1, "mode": 1}); 20].into();
    });
    let error = read("shared.glb", &bytes, Options::default()).err().unwrap();
    assert!(error.to_string().contains("index budget"), "{error}");
}
#[test]
fn a_flat_glb_triangle_is_skipped_with_a_warning() {
    let bytes = triangle_glb(image_uri(image::ImageFormat::Png, "image/png"), |json| {
        let index =
            |at: usize| json!({"bufferView": 1, "byteOffset": at, "componentType": 5121, "type": "SCALAR", "count": 6});
        json["accessors"].as_array_mut().unwrap().push(index(0));
        json["bufferViews"].as_array_mut().unwrap().push(json!({"buffer": 0, "byteOffset": 48, "byteLength": 6}));
        json["buffers"][0]["byteLength"] = 54.into();
        json["bufferViews"][0]["byteLength"] = 48.into();
        json["accessors"][0]["count"] = 4.into();
        json["meshes"][0]["primitives"][0]["indices"] = 1.into();
    });
    let imported = read("panel.glb", &bytes, Options::default()).unwrap();
    assert_eq!(imported.document.definitions.values().map(|d| d.mesh.face_count()).sum::<usize>(), 1);
    assert!(imported.warnings.iter().any(|w| w.contains("1 faces")), "{:?}", imported.warnings);
}
