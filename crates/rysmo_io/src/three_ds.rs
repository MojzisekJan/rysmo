//! Static legacy 3DS meshes, Z-up coordinates in metres and companion images.
//! Shared evaluated geometry supplies visibility, mirrored winding and UVs.
use crate::exchange::{Geometry, Triangle};
use rysmo_mesh::{ImageId, MaterialId};
use rysmo_model::Document;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const MAX_ITEMS: usize = u16::MAX as usize;

#[must_use]
pub struct Export {
    pub model: Vec<u8>,
    pub images: Vec<(String, Vec<u8>)>,
    pub warnings: Vec<String>,
    pub meshes: usize,
    pub triangles: usize,
}

pub use crate::bundle::Download;

impl Export {
    /// Textured exports use a ZIP so relative image references survive downloads.
    pub fn download(self) -> Result<Download, String> {
        crate::bundle::model("model.3ds", self.model, self.images, self.warnings)
    }
}

#[derive(Default)]
struct Writer(Vec<u8>);
impl Writer {
    fn word(&mut self, value: u16) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }
    fn long(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }
    fn float(&mut self, value: f32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }
    fn text(&mut self, value: &str) {
        self.0.extend_from_slice(value.as_bytes());
        self.0.push(0);
    }
    fn chunk(&mut self, id: u16, body: impl FnOnce(&mut Self) -> Result<(), String>) -> Result<(), String> {
        let start = self.0.len();
        self.word(id);
        self.long(0);
        body(self)?;
        let size = u32::try_from(self.0.len() - start).map_err(|_| "3DS chunk exceeds 4 GiB.")?;
        self.0[start + 2..start + 6].copy_from_slice(&size.to_le_bytes());
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 3],
    uv: [f32; 2],
}
impl Vertex {
    fn key(self) -> [u32; 5] {
        let [x, y, z] = self.position;
        let [u, v] = self.uv;
        [x, y, z, u, v].map(|value| if value == 0. { 0 } else { value.to_bits() })
    }
}
struct Face {
    vertices: [u16; 3],
    material: Option<MaterialId>,
    flags: u16,
}
#[derive(Default)]
struct Mesh {
    vertices: Vec<Vertex>,
    faces: Vec<Face>,
    lookup: HashMap<[u32; 5], u16>,
}

fn scalar(value: f64, precision_loss: &mut bool) -> Result<f32, String> {
    let rounded = value as f32;
    if !value.is_finite() || !rounded.is_finite() {
        return Err(
            "Coordinates or UVs cannot be represented by 3DS. Move the model closer to the origin or use GLB.".into()
        );
    }
    *precision_loss |= (value - f64::from(rounded)).abs() > 1e-6;
    Ok(rounded)
}

fn vertices(triangle: &Triangle, precision_loss: &mut bool) -> Result<[Vertex; 3], String> {
    let mut result = [Vertex { position: [0.; 3], uv: [0.; 2] }; 3];
    for (i, out) in result.iter_mut().enumerate() {
        for (axis, value) in triangle.points[i].to_array().into_iter().enumerate() {
            out.position[axis] = scalar(value, precision_loss)?;
        }
        out.uv = [scalar(triangle.uv[i][0], precision_loss)?, scalar(-triangle.uv[i][1], precision_loss)?];
    }
    let [a, b, c] = result.map(|v| rysmo_math::DVec3::from_array(v.position.map(f64::from)));
    let orientation = (b - a).cross(c - a).dot(triangle.normal);
    if !orientation.is_finite() || orientation <= 0. {
        return Err(
            "3DS coordinate rounding collapses or reverses a face. Move the model closer to the origin or use GLB."
                .into(),
        );
    }
    Ok(result)
}

fn material_name(index: usize) -> String {
    format!("m{index:05}")
}

fn write_mesh(
    writer: &mut Writer,
    mesh: &Mesh,
    serial: usize,
    materials: &BTreeMap<Option<MaterialId>, usize>,
) -> Result<(), String> {
    writer.chunk(0x4000, |writer| {
        writer.text(&format!("o{serial:09}"));
        writer.chunk(0x4100, |writer| {
            writer.chunk(0x4110, |writer| {
                writer.word(mesh.vertices.len() as u16);
                for vertex in &mesh.vertices {
                    for value in vertex.position {
                        writer.float(value);
                    }
                }
                Ok(())
            })?;
            writer.chunk(0x4140, |writer| {
                writer.word(mesh.vertices.len() as u16);
                for vertex in &mesh.vertices {
                    for value in vertex.uv {
                        writer.float(value);
                    }
                }
                Ok(())
            })?;
            writer.chunk(0x4120, |writer| {
                writer.word(mesh.faces.len() as u16);
                let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
                for (index, face) in mesh.faces.iter().enumerate() {
                    for vertex in face.vertices {
                        writer.word(vertex);
                    }
                    writer.word(face.flags);
                    groups.entry(face.material).or_default().push(index as u16);
                }
                for (material, faces) in groups {
                    writer.chunk(0x4130, |writer| {
                        writer.text(&material_name(materials[&material]));
                        writer.word(faces.len() as u16);
                        for face in faces {
                            writer.word(face);
                        }
                        Ok(())
                    })?;
                }
                // No smoothing groups: readers reconstruct flat triangle normals.
                writer.chunk(0x4150, |writer| {
                    for _ in &mesh.faces {
                        writer.long(0);
                    }
                    Ok(())
                })
            })?;
            writer.chunk(0x4160, |writer| {
                for value in [1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.] {
                    writer.float(value);
                }
                Ok(())
            })
        })
    })
}

fn write_geometry(
    writer: &mut Writer,
    geometry: &Geometry,
    serial: &mut usize,
    materials: &BTreeMap<Option<MaterialId>, usize>,
    precision_loss: &mut bool,
) -> Result<(), String> {
    let mut mesh = Mesh::default();
    for triangle in &geometry.triangles {
        let vertices = vertices(triangle, precision_loss)?;
        let keys = vertices.map(Vertex::key);
        let additional = keys
            .iter()
            .enumerate()
            .filter(|(i, key)| !mesh.lookup.contains_key(*key) && !keys[..*i].contains(*key))
            .count();
        if mesh.vertices.len() + additional > MAX_ITEMS || mesh.faces.len() == MAX_ITEMS {
            write_mesh(writer, &mesh, *serial, materials)?;
            *serial += 1;
            mesh.vertices.clear();
            mesh.faces.clear();
            mesh.lookup.clear();
        }
        let mut indices = [0; 3];
        for (i, key) in keys.into_iter().enumerate() {
            indices[i] = *mesh.lookup.entry(key).or_insert_with(|| {
                let index = mesh.vertices.len() as u16;
                mesh.vertices.push(vertices[i]);
                index
            });
        }
        let [ab, bc, ca] = triangle.boundary;
        mesh.faces.push(Face {
            vertices: indices,
            material: triangle.material,
            flags: u16::from(ab) * 4 + u16::from(bc) * 2 + u16::from(ca),
        });
    }
    if !mesh.faces.is_empty() {
        write_mesh(writer, &mesh, *serial, materials)?;
        *serial += 1;
    }
    Ok(())
}

pub fn export(doc: &Document) -> Result<Export, String> {
    rysmo_model::limits::validate_document(doc)?;
    let geometries = crate::exchange::collect(doc);
    let materials: BTreeMap<_, _> = geometries
        .iter()
        .flat_map(|g| g.triangles.iter().map(|t| t.material))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    if materials.len() > MAX_ITEMS {
        return Err("3DS export supports at most 65,535 materials.".into());
    }
    let mut images: BTreeMap<ImageId, (String, Vec<u8>)> = BTreeMap::new();
    let mut warnings = BTreeSet::new();
    let mut writer = Writer::default();
    let mut meshes = 0;
    let mut precision_loss = false;
    writer.chunk(0x4d4d, |writer| {
        writer.chunk(0x0002, |writer| {
            writer.long(3);
            Ok(())
        })?;
        writer.chunk(0x3d3d, |writer| {
            writer.chunk(0x3d3e, |writer| {
                writer.long(3);
                Ok(())
            })?;
            writer.chunk(0x0100, |writer| {
                writer.float(1.);
                Ok(())
            })?;
            for (&id, &index) in &materials {
                let material = id.and_then(|id| doc.materials.get(&id));
                let mut color = material.map_or([0.96, 0.95, 0.92, 1.], |m| m.color);
                if color.iter().any(|value| !value.is_finite() || !(0. ..=1.).contains(value)) {
                    return Err("Invalid material colour for 3DS export.".into());
                }
                let texture = material.and_then(|m| m.texture).filter(|t| doc.images.contains_key(&t.image));
                if texture.is_none() && material.is_some_and(|m| m.texture.is_some()) {
                    warnings.insert("A missing colour texture was replaced by its material colour.".into());
                }
                if let Some(texture) = texture
                    && !matches!(doc.images[&texture.image].mime.as_str(), "image/png" | "image/jpeg")
                {
                    return Err("3DS colour textures must be PNG or JPEG images.".into());
                }
                if texture.is_some() && material.is_some_and(|m| !m.pbr.tint_texture) {
                    color[..3].fill(1.);
                }
                if material.is_some_and(|m| {
                    m.glow != 0. || rysmo_model::Pbr { tint_texture: false, ..m.pbr } != Default::default()
                }) {
                    warnings
                        .insert("Advanced surface properties and emissive lighting are not represented in 3DS.".into());
                }
                writer.chunk(0xafff, |writer| {
                    writer.chunk(0xa000, |writer| {
                        writer.text(&material_name(index));
                        Ok(())
                    })?;
                    writer.chunk(0xa020, |writer| {
                        writer.chunk(0x0010, |writer| {
                            for value in &color[..3] {
                                writer.float(*value);
                            }
                            Ok(())
                        })
                    })?;
                    writer.chunk(0xa050, |writer| {
                        writer.chunk(0x0030, |writer| {
                            writer.word(((1. - color[3]) * 100.).round() as u16);
                            Ok(())
                        })
                    })?;
                    writer.chunk(0xa100, |writer| {
                        writer.word(1);
                        Ok(())
                    })?;
                    if let Some(texture) = texture {
                        let next = images.len();
                        let (name, _) = images.entry(texture.image).or_insert_with(|| {
                            let image = &doc.images[&texture.image];
                            let extension = if image.mime == "image/jpeg" { "jpg" } else { "png" };
                            (format!("t{next:07}.{extension}"), image.bytes.as_ref().clone())
                        });
                        writer.chunk(0xa200, |writer| {
                            writer.chunk(0x0030, |writer| {
                                writer.word(100);
                                Ok(())
                            })?;
                            writer.chunk(0xa300, |writer| {
                                writer.text(name);
                                Ok(())
                            })?;
                            writer.chunk(0xa351, |writer| {
                                writer.word(0);
                                Ok(())
                            })
                        })?;
                    }
                    Ok(())
                })?;
            }
            for geometry in &geometries {
                write_geometry(writer, geometry, &mut meshes, &materials, &mut precision_loss)?;
            }
            Ok(())
        })
    })?;
    if precision_loss {
        warnings.insert("32-bit coordinates or UVs lost more than 0.000001 of a metre or UV unit. Use GLB or recenter the model when precision matters.".into());
    }
    if geometries.iter().any(|g| !g.lines.is_empty()) {
        warnings.insert("Loose lines are omitted because 3DS exports triangle meshes only.".into());
    }
    if meshes == 0 {
        warnings.insert("The model has no visible triangle geometry; the 3DS file is empty.".into());
    }
    Ok(Export {
        model: writer.0,
        images: images.into_values().collect(),
        warnings: warnings.into_iter().collect(),
        meshes,
        triangles: geometries.iter().map(|g| g.triangles.len()).sum(),
    })
}

#[cfg(test)]
mod tests;
