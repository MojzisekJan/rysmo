use super::{
    collect::{Geometry, Scene},
    images::Textures,
};
use fbxcel::{
    low::{FbxVersion, v7400::ArrayAttributeEncoding},
    writer::v7400::binary::{Result as FbxResult, Writer},
};
use rysmo_mesh::MaterialId;
use rysmo_model::Document;
use std::{collections::BTreeMap, io::Cursor};

#[derive(Clone, Copy)]
enum Value<'a> {
    Int(i32),
    Long(i64),
    Double(f64),
    String(&'a str),
    Bool(bool),
}
use Value::{Bool as B, Double as D, Int as I, Long as L, String as S};
struct Output(Writer<Cursor<Vec<u8>>>);
impl Output {
    fn node(
        &mut self,
        name: &str,
        values: &[Value<'_>],
        children: impl FnOnce(&mut Self) -> FbxResult<()>,
    ) -> FbxResult<()> {
        {
            let mut writer = self.0.new_node(name)?;
            for value in values {
                match value {
                    I(v) => writer.append_i32(*v)?,
                    L(v) => writer.append_i64(*v)?,
                    D(v) => writer.append_f64(*v)?,
                    S(v) => writer.append_string_direct(v)?,
                    B(v) => writer.append_bool(*v)?,
                }
            }
        }
        children(self)?;
        self.0.close_node()
    }
    fn leaf(&mut self, name: &str, values: &[Value<'_>]) -> FbxResult<()> {
        self.node(name, values, |_| Ok(()))
    }
    fn property(&mut self, name: &str, kind: &str, subtype: &str, values: &[Value<'_>]) -> FbxResult<()> {
        let mut properties = vec![S(name), S(kind), S(subtype), S("A")];
        properties.extend_from_slice(values);
        self.leaf("P", &properties)
    }
    fn doubles(&mut self, name: &str, values: &[f64]) -> FbxResult<()> {
        self.0.new_node(name)?.append_arr_f64_from_iter(Some(ArrayAttributeEncoding::Zlib), values.iter().copied())?;
        self.0.close_node()
    }
    fn ints(&mut self, name: &str, values: impl IntoIterator<Item = i32>) -> FbxResult<()> {
        self.0.new_node(name)?.append_arr_i32_from_iter(Some(ArrayAttributeEncoding::Zlib), values)?;
        self.0.close_node()
    }
    fn vector(&mut self, name: &str, kind: &str, value: [f64; 3]) -> FbxResult<()> {
        self.property(name, kind, "", &value.map(D))
    }
}

fn named(name: &str, class: &str) -> String {
    format!("{}\0\u{1}{class}", name.replace('\0', "�"))
}

struct Ids {
    nodes: Vec<i64>,
    geometries: Vec<i64>,
    materials: BTreeMap<Option<MaterialId>, i64>,
    textures: Vec<i64>,
    videos: Vec<i64>,
}
impl Ids {
    fn new(scene: &Scene, textures: &Textures) -> Self {
        let mut next = 10;
        let mut id = || {
            let id = next;
            next += 1;
            id
        };
        Self {
            nodes: scene.nodes.iter().map(|_| id()).collect(),
            geometries: scene.geometries.iter().map(|_| id()).collect(),
            materials: scene.materials.iter().map(|&material| (material, id())).collect(),
            textures: textures.files.iter().map(|_| id()).collect(),
            videos: textures.files.iter().map(|_| id()).collect(),
        }
    }
}

fn header(out: &mut Output, scene: &Scene, textures: &Textures) -> FbxResult<()> {
    out.node("FBXHeaderExtension", &[], |out| {
        out.leaf("FBXHeaderVersion", &[I(1003)])?;
        out.leaf("FBXVersion", &[I(7400)])?;
        out.node("CreationTimeStamp", &[], |out| {
            for (name, value) in [
                ("Version", 1000),
                ("Year", 1970),
                ("Month", 1),
                ("Day", 1),
                ("Hour", 0),
                ("Minute", 0),
                ("Second", 0),
                ("Millisecond", 0),
            ] {
                out.leaf(name, &[I(value)])?;
            }
            Ok(())
        })?;
        out.leaf("Creator", &[S("Rysmo")])
    })?;
    out.leaf("Creator", &[S("Rysmo")])?;
    out.node("GlobalSettings", &[], |out| {
        out.leaf("Version", &[I(1000)])?;
        out.node("Properties70", &[], |out| {
            for (name, value) in [
                ("UpAxis", 1),
                ("UpAxisSign", 1),
                ("FrontAxis", 2),
                ("FrontAxisSign", 1),
                ("CoordAxis", 0),
                ("CoordAxisSign", 1),
                ("OriginalUpAxis", 1),
                ("OriginalUpAxisSign", 1),
            ] {
                out.property(name, "int", "Integer", &[I(value)])?;
            }
            for name in ["UnitScaleFactor", "OriginalUnitScaleFactor"] {
                out.property(name, "double", "Number", &[D(100.)])?;
            }
            Ok(())
        })
    })?;
    out.node("Documents", &[], |out| {
        out.leaf("Count", &[I(1)])?;
        out.node("Document", &[L(1), S("Scene"), S("Scene")], |out| out.leaf("RootNode", &[L(0)]))
    })?;
    out.leaf("References", &[])?;
    out.node("Definitions", &[], |out| {
        out.leaf("Version", &[I(100)])?;
        let counts = [
            ("Model", scene.nodes.len()),
            ("Geometry", scene.geometries.len()),
            ("Material", scene.materials.len()),
            ("Texture", textures.files.len()),
            ("Video", textures.files.len()),
        ];
        out.leaf("Count", &[I(counts.iter().map(|(_, n)| *n as i32).sum())])?;
        for (name, count) in counts {
            if count > 0 {
                out.node("ObjectType", &[S(name)], |out| out.leaf("Count", &[I(count as i32)]))?;
            }
        }
        Ok(())
    })
}

fn geometry(out: &mut Output, geometry: &Geometry, id: i64) -> FbxResult<()> {
    out.node("Geometry", &[L(id), S(&named(&geometry.name, "Geometry")), S("Mesh")], |out| {
        out.leaf("GeometryVersion", &[I(124)])?;
        out.doubles("Vertices", &geometry.positions)?;
        out.ints("PolygonVertexIndex", geometry.indices.iter().copied())?;
        out.node("LayerElementNormal", &[I(0)], |out| {
            layer_info(out, "", "ByPolygonVertex", "Direct")?;
            out.doubles("Normals", &geometry.normals)
        })?;
        out.node("LayerElementUV", &[I(0)], |out| {
            layer_info(out, "UVMap", "ByPolygonVertex", "IndexToDirect")?;
            out.doubles("UV", &geometry.uvs)?;
            out.ints("UVIndex", 0..geometry.indices.len() as i32)
        })?;
        out.node("LayerElementMaterial", &[I(0)], |out| {
            layer_info(out, "", "ByPolygon", "IndexToDirect")?;
            out.ints("Materials", geometry.face_materials.iter().copied())
        })?;
        out.node("LayerElementSmoothing", &[I(0)], |out| {
            layer_info(out, "", "ByPolygon", "Direct")?;
            out.ints("Smoothing", std::iter::repeat_n(1, geometry.face_materials.len()))
        })?;
        out.node("Layer", &[I(0)], |out| {
            out.leaf("Version", &[I(100)])?;
            for name in ["LayerElementNormal", "LayerElementUV", "LayerElementMaterial", "LayerElementSmoothing"] {
                out.node("LayerElement", &[], |out| {
                    out.leaf("Type", &[S(name)])?;
                    out.leaf("TypedIndex", &[I(0)])
                })?;
            }
            Ok(())
        })
    })
}

fn layer_info(out: &mut Output, name: &str, mapping: &str, reference: &str) -> FbxResult<()> {
    out.leaf("Version", &[I(101)])?;
    out.leaf("Name", &[S(name)])?;
    out.leaf("MappingInformationType", &[S(mapping)])?;
    out.leaf("ReferenceInformationType", &[S(reference)])
}

fn objects(out: &mut Output, doc: &Document, scene: &Scene, textures: &Textures, ids: &Ids) -> FbxResult<()> {
    out.node("Objects", &[], |out| {
        for (index, node) in scene.nodes.iter().enumerate() {
            out.node(
                "Model",
                &[
                    L(ids.nodes[index]),
                    S(&named(&node.name, "Model")),
                    S(if node.geometry.is_some() { "Mesh" } else { "Null" }),
                ],
                |out| {
                    out.leaf("Version", &[I(232)])?;
                    out.node("Properties70", &[], |out| {
                        out.vector("Lcl Translation", "Lcl Translation", node.translation)?;
                        out.vector("Lcl Rotation", "Lcl Rotation", [0.; 3])?;
                        out.vector("Lcl Scaling", "Lcl Scaling", [1.; 3])?;
                        out.property("InheritType", "enum", "", &[I(1)])?;
                        out.property("Visibility", "Visibility", "", &[D(1.)])
                    })?;
                    out.leaf("Shading", &[B(true)])?;
                    out.leaf("Culling", &[S("CullingOff")])
                },
            )?;
        }
        for (index, value) in scene.geometries.iter().enumerate() {
            geometry(out, value, ids.geometries[index])?;
        }
        for (&material, &id) in &ids.materials {
            let source = material.and_then(|id| doc.materials.get(&id));
            let name = source.map_or("Default", |m| m.name.as_str());
            let mut color = source.map_or([1.; 4], |m| m.color);
            if material.is_some_and(|id| textures.materials.contains_key(&id)) {
                color.fill(1.);
            }
            let rgb = [color[0], color[1], color[2]].map(|v| super::images::linear(f64::from(v)));
            out.node("Material", &[L(id), S(&named(name, "Material")), S("")], |out| {
                out.leaf("Version", &[I(102)])?;
                out.leaf("ShadingModel", &[S("lambert")])?;
                out.leaf("MultiLayer", &[I(0)])?;
                out.node("Properties70", &[], |out| {
                    out.vector("DiffuseColor", "Color", rgb)?;
                    out.property("DiffuseFactor", "Number", "", &[D(1.)])?;
                    out.property("Opacity", "Number", "", &[D(f64::from(color[3]))])?;
                    out.property("TransparencyFactor", "Number", "", &[D(1. - f64::from(color[3]))])?;
                    out.vector("TransparentColor", "Color", [1. - f64::from(color[3]); 3])
                })
            })?;
        }
        for (index, (file, _)) in textures.files.iter().enumerate() {
            out.node("Video", &[L(ids.videos[index]), S(&named(file, "Video")), S("Clip")], |out| {
                out.leaf("Type", &[S("Clip")])?;
                out.leaf("Filename", &[S(file)])?;
                out.leaf("RelativeFilename", &[S(file)])
            })?;
            out.node("Texture", &[L(ids.textures[index]), S(&named(file, "Texture")), S("")], |out| {
                out.leaf("Type", &[S("TextureVideoClip")])?;
                out.leaf("Version", &[I(202)])?;
                out.leaf("TextureName", &[S(&named(file, "Texture"))])?;
                out.leaf("Media", &[S(&named(file, "Video"))])?;
                out.leaf("FileName", &[S(file)])?;
                out.leaf("RelativeFilename", &[S(file)])?;
                out.node("Properties70", &[], |out| out.property("UVSet", "KString", "", &[S("UVMap")]))
            })?;
        }
        Ok(())
    })
}

fn encode(doc: &Document, scene: &Scene, textures: &Textures) -> FbxResult<Vec<u8>> {
    let mut out = Output(Writer::new(Cursor::new(Vec::new()), FbxVersion::V7_4)?);
    let ids = Ids::new(scene, textures);
    header(&mut out, scene, textures)?;
    objects(&mut out, doc, scene, textures, &ids)?;
    out.node("Connections", &[], |out| {
        for (index, node) in scene.nodes.iter().enumerate() {
            out.leaf("C", &[S("OO"), L(ids.nodes[index]), L(node.parent.map_or(0, |parent| ids.nodes[parent]))])?;
            if let Some(geometry) = node.geometry {
                out.leaf("C", &[S("OO"), L(ids.geometries[geometry]), L(ids.nodes[index])])?;
                for material in &scene.geometries[geometry].materials {
                    out.leaf("C", &[S("OO"), L(ids.materials[material]), L(ids.nodes[index])])?;
                }
            }
        }
        for (index, _) in textures.files.iter().enumerate() {
            out.leaf("C", &[S("OO"), L(ids.videos[index]), L(ids.textures[index])])?;
        }
        for (&material, &texture) in &textures.materials {
            out.leaf("C", &[S("OP"), L(ids.textures[texture]), L(ids.materials[&Some(material)]), S("DiffuseColor")])?;
        }
        Ok(())
    })?;
    out.node("Takes", &[], |out| out.leaf("Current", &[S("")]))?;
    Ok(out.0.finalize(&Default::default())?.into_inner())
}

pub(super) fn scene(doc: &Document, scene: &Scene, textures: &Textures) -> Result<Vec<u8>, String> {
    encode(doc, scene, textures).map_err(|error| format!("FBX encoding: {error}"))
}
