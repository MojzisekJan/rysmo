use rysmo_math::{DMat4, DVec3, DVec4};
use rysmo_mesh::{DefinitionId, InstanceId, MaterialId, Mesh, SmoothNormals, VertexId, triangulate_face};
use rysmo_model::Document;
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(super) struct Node {
    pub name: String,
    pub parent: Option<usize>,
    pub translation: [f64; 3],
    pub geometry: Option<usize>,
}
pub(super) struct Geometry {
    pub name: String,
    pub positions: Vec<f64>,
    pub indices: Vec<i32>,
    pub normals: Vec<f64>,
    pub uvs: Vec<f64>,
    pub materials: Vec<Option<MaterialId>>,
    pub face_materials: Vec<i32>,
}
pub(super) struct Scene {
    pub nodes: Vec<Node>,
    pub geometries: Vec<Geometry>,
    pub materials: BTreeSet<Option<MaterialId>>,
    pub warnings: BTreeSet<String>,
}
struct Source {
    mesh: Mesh,
    normals: SmoothNormals,
    inherited_paint: bool,
}
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    definition: Option<DefinitionId>,
    linear: [u64; 9],
    paint: Option<MaterialId>,
}

fn geometry(
    doc: &Document,
    source: &Source,
    linear: DMat4,
    paint: Option<MaterialId>,
    name: String,
    corners: &mut usize,
) -> Result<Geometry, String> {
    let mesh = &source.mesh;
    let inverse = linear.inverse().transpose();
    let mirrored = linear.determinant() < 0.;
    let mut result = Geometry {
        name,
        positions: vec![],
        indices: vec![],
        normals: vec![],
        uvs: vec![],
        materials: vec![],
        face_materials: vec![],
    };
    let mut vertices: HashMap<VertexId, i32> = HashMap::new();
    let mut materials = BTreeMap::new();
    for (id, face) in mesh.faces().filter(|(_, f)| !f.hidden) {
        let normal = mesh.face_normal(id).ok_or("FBX face has no valid normal.")?;
        let material = face.material.or(paint).filter(|id| doc.materials.contains_key(id));
        let slot = *materials.entry(material).or_insert_with(|| {
            let slot = result.materials.len() as i32;
            result.materials.push(material);
            slot
        });
        let texture = material.and_then(|id| doc.materials[&id].texture).filter(|t| doc.images.contains_key(&t.image));
        for mut triangle in triangulate_face(mesh, id) {
            *corners = corners.checked_add(3).ok_or("FBX corner count overflow.")?;
            if *corners > 6_000_000 {
                return Err("FBX export exceeds two million stored triangles.".into());
            }
            if mirrored {
                triangle.swap(1, 2);
            }
            for (corner, vertex) in triangle.into_iter().enumerate() {
                let index = if let Some(&index) = vertices.get(&vertex) {
                    index
                } else {
                    let point = linear.transform_vector3(mesh.pos(vertex));
                    if !point.is_finite() {
                        return Err("FBX transformed position is not finite.".into());
                    }
                    let index = i32::try_from(result.positions.len() / 3).map_err(|_| "Too many FBX vertices.")?;
                    result.positions.extend(super::y_up(point));
                    vertices.insert(vertex, index);
                    index
                };
                result.indices.push(if corner == 2 { !index } else { index });
                let smooth = source.normals.get(&(id, vertex)).copied().unwrap_or(normal);
                let transformed =
                    inverse.transform_vector3(smooth).try_normalize().ok_or("FBX normal transform is degenerate.")?;
                result.normals.extend(super::y_up(transformed));
                let uv = texture
                    .map(|t| rysmo_model::uv_at(mesh.pos(vertex), normal, t.size, &face.uv.unwrap_or_default()))
                    .unwrap_or([0., 0.]);
                if uv.iter().any(|v| !v.is_finite()) {
                    return Err("FBX texture placement is not finite.".into());
                }
                result.uvs.extend([uv[0], -uv[1]]);
            }
            result.face_materials.push(slot);
        }
    }
    Ok(result)
}

pub(super) fn scene(doc: &Document) -> Result<Scene, String> {
    rysmo_model::limits::validate_document(doc)?;
    let mut result = Scene { nodes: vec![], geometries: vec![], materials: BTreeSet::new(), warnings: BTreeSet::new() };
    let mut sources = BTreeMap::new();
    let mut variants = BTreeMap::new();
    let mut paths: BTreeMap<Vec<InstanceId>, (usize, DVec3, Option<DefinitionId>)> = BTreeMap::new();
    let mut corners = 0;
    for occurrence in doc.occurrences(&[]) {
        let world = occurrence.transform;
        if !world.is_finite()
            || world.x_axis.w != 0.
            || world.y_axis.w != 0.
            || world.z_axis.w != 0.
            || world.w_axis.w != 1.
        {
            return Err("FBX requires finite affine component transforms.".into());
        }
        let mut linear = world;
        linear.w_axis = DVec4::W;
        if !linear.inverse().is_finite() {
            return Err("FBX component transform is singular.".into());
        }
        let source = sources.entry(occurrence.definition).or_insert_with(|| {
            let mesh = doc.effective_mesh_isolated(occurrence.definition);
            let normals = mesh.smooth_normals();
            let inherited_paint = mesh.faces().any(|(_, f)| !f.hidden && f.material.is_none());
            Source { mesh, normals, inherited_paint }
        });
        let definition = doc.def(occurrence.definition).ok_or("Missing FBX component definition.")?;
        let (parent, parent_translation, node_name) = if let Some((&id, parent_path)) = occurrence.path.split_last() {
            let &(parent, translation, owner) = paths.get(parent_path).ok_or("FBX parent occurrence is missing.")?;
            let instance = doc.def(owner).and_then(|d| d.instances.get(&id)).ok_or("FBX occurrence is missing.")?;
            (
                Some(parent),
                translation,
                if instance.name.is_empty() { definition.name.as_str() } else { instance.name.as_str() },
            )
        } else {
            (None, DVec3::ZERO, "Model")
        };
        let node_name = super::name(node_name, &mut result.warnings);
        let translation = world.w_axis.truncate();
        let relative = translation - parent_translation;
        if !relative.is_finite() {
            return Err("FBX component translation is not finite.".into());
        }
        let columns = linear.to_cols_array();
        let key = Key {
            definition: occurrence.definition,
            linear: std::array::from_fn(|i| {
                let value = columns[i / 3 * 4 + i % 3];
                if value == 0. { 0 } else { value.to_bits() }
            }),
            paint: if source.inherited_paint { occurrence.material } else { None },
        };
        let geometry = if let Some(index) = variants.get(&key) {
            *index
        } else {
            let geometry = geometry(
                doc,
                source,
                linear,
                occurrence.material,
                super::name(&definition.name, &mut result.warnings),
                &mut corners,
            )?;
            let index = if geometry.indices.is_empty() {
                None
            } else {
                result.materials.extend(geometry.materials.iter().copied());
                let index = result.geometries.len();
                result.geometries.push(geometry);
                Some(index)
            };
            variants.insert(key, index);
            index
        };
        let index = result.nodes.len();
        paths.insert(occurrence.path, (index, translation, occurrence.definition));
        result.nodes.push(Node { name: node_name, parent, translation: super::y_up(relative), geometry });
    }
    for source in sources.values() {
        let edges: BTreeSet<_> = source
            .mesh
            .faces()
            .filter(|(_, f)| !f.hidden)
            .flat_map(|(_, f)| f.loop_edges())
            .map(|(a, b)| (a.min(b), a.max(b)))
            .collect();
        if source
            .mesh
            .edges()
            .any(|(_, e)| e.visible() && !e.procedural && !edges.contains(&(e.v[0].min(e.v[1]), e.v[0].max(e.v[1]))))
        {
            result.warnings.insert("Loose lines are omitted from the FBX triangle scene.".into());
        }
    }
    if result.geometries.is_empty() {
        result.warnings.insert("The model has no visible triangle geometry.".into());
    }
    if std::iter::once(&doc.root)
        .chain(doc.definitions.values())
        .any(|d| !d.dimensions.is_empty() || !d.texts.is_empty())
    {
        result.warnings.insert("Text and dimension annotations are not included in FBX.".into());
    }
    if !doc.scenes.is_empty() {
        result.warnings.insert("Saved scenes and camera settings are not included in FBX.".into());
    }
    for definition in std::iter::once(&doc.root).chain(doc.definitions.values()) {
        if definition.parametric.is_some() || definition.procedure.is_some() {
            result.warnings.insert(
                "Parametric and live operations are exported as evaluated geometry, without editing recipes.".into(),
            );
        }
        if !definition.sections.planes.is_empty() {
            result.warnings.insert("Section planes and clipped display are not included in FBX.".into());
        }
        if !definition.guides.is_empty() {
            result.warnings.insert("Construction guides are not included in FBX.".into());
        }
        if definition.instances.values().any(|instance| instance.glued_to.is_some()) {
            result.warnings.insert(
                "Attached component openings are baked into static geometry; attachment relationships are omitted."
                    .into(),
            );
        }
        if !definition.component.attributes.is_empty()
            || !definition.component.connections.is_empty()
            || definition.instances.values().any(|instance| !instance.attributes.is_empty())
        {
            result.warnings.insert("Custom attributes and connection points are not included in FBX.".into());
        }
    }
    if sources.values().any(|source| source.mesh.faces().any(|(_, face)| face.material != face.back_material)) {
        result.warnings.insert("Independent back-side paint is not included in FBX.".into());
    }
    Ok(result)
}
