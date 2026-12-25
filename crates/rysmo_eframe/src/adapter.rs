//! Rysmo-to-renderer conversion. Neither editor types nor file loading enter the renderer crate.
use rysmo_math::{DMat4, DVec3, OrbitCamera};
use rysmo_mesh::{
    DefinitionId, EdgeId, FaceId, GuideId, InstanceId, MaterialId, Mesh, MeshView, SmoothNormals, VertexId,
};
use rysmo_model::sections::SectionPlane;
use rysmo_model::{Document, EdgeColor, FaceStyle, Guide, Lighting, Occurrence};
use rysmo_renderer::material::Alpha;
use rysmo_renderer::material_pbr::ModelPbr;
use rysmo_renderer::math::vec::{Vec2f, Vec3d};
use rysmo_renderer::{Camera3d, Image, Material, NormalMap, ObjectState, Triangle, UNITS_PER_METRE};
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Faces and edges are converted in pieces covering this many bits of their ids, so an
/// edit converts and uploads the pieces it touches and not the whole mesh.
const PIECE_BITS: u32 = 10;

type Line = (Vec3d, [f32; 4]);

static LAST_VERSION: AtomicU64 = AtomicU64::new(0);

/// What was converted for the previous scene, for the next one to reuse.
#[derive(Default)]
pub struct SceneCache {
    sources: HashMap<Option<DefinitionId>, Source>,
    occurrences: HashMap<Vec<InstanceId>, Converted>,
    look: Option<Look>,
    materials: Option<CachedMaterials>,
    last_key: u64,
    /// Buffers of the previous conversion.
    placed: Vec<Occurrence>,
    scratch: Scratch,
    source_hits: u64,
    source_misses: u64,
    #[cfg(test)]
    converted_pieces: usize,
}

/// A definition's mesh, with its openings cut, and what is derived from it.
struct Source {
    definition: Arc<rysmo_model::Definition>,
    mesh: Mesh,
    normals: SmoothNormals,
    /// The materials on the faces of each piece, and whether they are on a hidden face.
    paints: BTreeMap<u64, BTreeSet<(Option<MaterialId>, bool)>>,
    changed: Changed,
}

/// The pieces of a mesh that differ from the previous scene.
enum Changed {
    Everything,
    Pieces { faces: BTreeSet<u64>, edges: BTreeSet<u64> },
}

impl Changed {
    fn nothing() -> Self {
        Self::Pieces { faces: BTreeSet::new(), edges: BTreeSet::new() }
    }
}

fn paints_of(mesh: &Mesh, piece: u64) -> BTreeSet<(Option<MaterialId>, bool)> {
    faces_in(mesh, piece)
        .flat_map(|(_, face)| [face.material, face.back_material].map(|id| (id, face.hidden)))
        .collect()
}

fn faces_in(mesh: &Mesh, piece: u64) -> impl Iterator<Item = (FaceId, &rysmo_mesh::Face)> {
    let after = (piece << PIECE_BITS).checked_sub(1).map(FaceId);
    mesh.faces_after(after).take_while(move |(id, _)| id.0 >> PIECE_BITS == piece)
}

fn edges_in(mesh: &Mesh, piece: u64) -> impl Iterator<Item = (EdgeId, &rysmo_mesh::Edge)> {
    let after = (piece << PIECE_BITS).checked_sub(1).map(EdgeId);
    mesh.edges_after(after).take_while(move |(id, _)| id.0 >> PIECE_BITS == piece)
}

fn pieces(ids: impl Iterator<Item = u64>) -> BTreeSet<u64> {
    let mut pieces = BTreeSet::new();
    let mut last = None;
    for id in ids {
        let piece = id >> PIECE_BITS;
        if last != Some(piece) {
            pieces.insert(piece);
            last = Some(piece);
        }
    }
    pieces
}

impl Source {
    fn new(definition: Arc<rysmo_model::Definition>, mesh: Mesh) -> Self {
        let normals = mesh.smooth_normals();
        let paints = pieces(mesh.faces().map(|(id, _)| id.0)).into_iter().map(|n| (n, paints_of(&mesh, n))).collect();
        Self { definition, mesh, normals, paints, changed: Changed::Everything }
    }

    /// Takes the mesh as it is now and notes which pieces of it look different.
    fn update(&mut self, definition: Arc<rysmo_model::Definition>, mesh: Mesh) {
        self.definition = definition;
        self.changed = Changed::nothing();
        if self.mesh.shares_storage_with(&mesh) {
            return;
        }
        let changes = mesh.changed_storage_since(&self.mesh);
        let count = changes.vertices.len() + changes.edges.len() + changes.faces.len();
        if count * 4 > mesh.vertex_count() + mesh.edge_count() + mesh.face_count() {
            *self = Self::new(self.definition.clone(), mesh);
            return;
        }
        let old = std::mem::replace(&mut self.mesh, mesh);
        let mesh = &self.mesh;
        if count == 0 {
            return;
        }
        let view = mesh.view();
        // Faces of another shape: edited themselves, or with a corner that moved.
        let mut faces: BTreeSet<FaceId> = changes.faces.iter().copied().collect();
        faces.extend(changes.vertices.iter().flat_map(|vertex| view.faces_at(mesh, *vertex)));
        // Smooth shading at a corner follows every face and edge that meets there.
        let mut corners: BTreeSet<VertexId> = BTreeSet::new();
        let mut edges: BTreeSet<EdgeId> = changes.edges.iter().copied().collect();
        for (mesh, id) in faces.iter().flat_map(|id| [(&old, *id), (mesh, *id)]) {
            if let Some(face) = mesh.face(id) {
                corners.extend(face.loops().flatten().copied());
                // Profiles turn with the faces at their edges.
                edges.extend(mesh.face_edges(id));
            }
        }
        corners.extend(
            [&old, mesh]
                .into_iter()
                .flat_map(|mesh| changes.edges.iter().filter_map(|id| mesh.edge(*id)))
                .flat_map(|edge| edge.v),
        );
        edges.extend(changes.vertices.iter().flat_map(|vertex| mesh.edges_of_vertex(*vertex)));
        let smooth: BTreeSet<VertexId> = corners
            .iter()
            .copied()
            .filter(|vertex| {
                mesh.edges_of_vertex(*vertex).iter().any(|id| mesh.edge(*id).is_some_and(|edge| edge.smooth))
            })
            .collect();
        if !self.normals.is_empty() || !smooth.is_empty() {
            let around: Vec<FaceId> = corners.iter().flat_map(|vertex| view.faces_at(mesh, *vertex)).collect();
            faces.extend(around);
            for (mesh, id) in faces.iter().flat_map(|id| [(&old, *id), (mesh, *id)]) {
                for corner in mesh.face(id).into_iter().flat_map(|face| face.loops().flatten()) {
                    if corners.contains(corner) {
                        self.normals.remove(&(id, *corner));
                    }
                }
            }
            self.normals.extend(mesh.smooth_normals_at(&view, &smooth));
        }
        let faces = pieces(faces.into_iter().map(|id| id.0));
        for piece in &faces {
            let paints = paints_of(mesh, *piece);
            if paints.is_empty() {
                self.paints.remove(piece);
            } else {
                self.paints.insert(*piece, paints);
            }
        }
        self.changed = Changed::Pieces { faces, edges: pieces(edges.into_iter().map(|id| id.0)) };
    }
}

/// What the look of every object depends on besides its own geometry and place.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    show_hidden: bool,
    faces: FaceStyle,
    lit: bool,
    edges: bool,
    profiles: bool,
    edge_color: EdgeColor,
    section_lines: bool,
    section_color: [f32; 3],
    materials: u64,
    edge_materials: u64,
}

/// One occurrence of a definition, converted.
struct Converted {
    definition: Option<DefinitionId>,
    transform: DMat4,
    in_context: bool,
    material: Option<MaterialId>,
    cuts: Vec<SectionPlane>,
    /// The materials of its own that its glowing paint uses.
    glowing: Vec<(MaterialId, usize)>,
    faces: BTreeMap<u64, FacePiece>,
    edges: BTreeMap<u64, EdgePiece>,
    used: bool,
}

struct FacePiece {
    key: u64,
    /// Another number for every conversion, whichever cache it is for.
    version: u64,
    /// Whether it has triangles, even if they were released.
    drawn: bool,
    triangles: Arc<Vec<Triangle>>,
    count: usize,
    section_edges: Vec<Line>,
    /// Area and area times centre of each glowing paint.
    glow: BTreeMap<MaterialId, (f64, DVec3)>,
}

#[derive(Default)]
struct EdgePiece {
    edges: Vec<Line>,
    faded: Vec<Line>,
    ghosts: Vec<Line>,
    profiles: Vec<ProfileEdge>,
}

/// Converted paint without the emissive copies added for glowing objects.
struct CachedMaterials {
    fingerprint: u64,
    platform_limit: u32,
    materials: Vec<Material>,
    // The fingerprint contains image addresses, so the images must stay alive.
    _owners: Vec<Arc<Vec<u8>>>,
}

impl SceneCache {
    /// Brings the mesh of a definition up to date.
    fn update_source(&mut self, doc: &Document, owner: Option<DefinitionId>) {
        let definition = doc.def_arc(owner).expect("occurrence references a definition").clone();
        // A glued opening changes the effective parent mesh when its child changes,
        // independently of the parent's own copy-on-write identity.
        let has_dependent_opening = definition.instances.values().any(|instance| {
            instance.glued_to.is_some()
                && doc.def(Some(instance.definition)).is_some_and(|child| child.component.cut_opening)
        });
        if !has_dependent_opening
            && let Some(source) = self.sources.get_mut(&owner)
            && Arc::ptr_eq(&source.definition, &definition)
        {
            self.source_hits = self.source_hits.wrapping_add(1);
            source.changed = Changed::nothing();
            return;
        }
        self.source_misses = self.source_misses.wrapping_add(1);
        let mesh = doc.effective_mesh(owner).into_owned();
        match self.sources.entry(owner) {
            Entry::Occupied(mut source) => source.get_mut().update(definition, mesh),
            Entry::Vacant(place) => {
                place.insert(Source::new(definition, mesh));
            }
        }
    }

    /// Forgets the triangles of the scene converted last, once they are on the GPU. Some
    /// of the buffers stay for the next conversion.
    pub fn release_triangles(&mut self, scene: &mut Scene) {
        const KEPT_TRIANGLES: usize = 1 << 15;
        let none = Arc::default();
        for piece in self.occurrences.values_mut().flat_map(|converted| converted.faces.values_mut()) {
            piece.triangles = Arc::clone(&none);
        }
        let spare = &mut self.scratch.triangles;
        spare.clear();
        let mut room = KEPT_TRIANGLES;
        for object in &mut scene.objects {
            let mut triangles = std::mem::replace(&mut object.triangles, Arc::clone(&none));
            if triangles.capacity() > 0
                && let Some(rest) = room.checked_sub(triangles.capacity())
                && let Some(buffer) = Arc::get_mut(&mut triangles)
            {
                buffer.clear();
                room = rest;
                spare.push(triangles);
            }
        }
        // The next conversion takes them from the end, most likely for the same objects.
        spare.reverse();
    }

    #[cfg(test)]
    fn source_counts(&self) -> (u64, u64) {
        (self.source_hits, self.source_misses)
    }
}

pub struct Object {
    pub key: u64,
    version: u64,
    /// Empty once released.
    pub triangles: Arc<Vec<Triangle>>,
}
pub struct GuideInstance {
    pub id: GuideId,
    pub geometry: GuideGeometry,
    pub in_context: bool,
}
#[derive(Clone, Copy)]
pub enum GuideGeometry {
    Line { origin: DVec3, direction: DVec3 },
    Point { position: DVec3, origin: Option<DVec3> },
}
pub struct SectionPlaneGlyph {
    pub id: u64,
    pub active: bool,
    pub in_context: bool,
    pub top_level: bool,
    pub segments: Vec<(Vec3d, Vec3d)>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfileEdge {
    pub start: Vec3d,
    pub end: Vec3d,
    pub first_normal: Vec3d,
    pub second_normal: Option<Vec3d>,
    pub in_context: bool,
    pub color: [f32; 4],
}
pub struct Scene {
    pub objects: Vec<Object>,
    pub materials: Vec<Material>,
    pub triangles: usize,
    pub warnings: BTreeSet<String>,
    pub edges: Vec<(Vec3d, [f32; 4])>,
    pub faded_edges: Vec<(Vec3d, [f32; 4])>,
    pub ghost_edges: Vec<(Vec3d, [f32; 4])>,
    pub section_edges: Vec<(Vec3d, [f32; 4])>,
    pub section_plane_glyphs: Vec<SectionPlaneGlyph>,
    pub profiles: Vec<ProfileEdge>,
    pub lights: Vec<rysmo_renderer::SceneLight>,
    pub guides: Vec<GuideInstance>,
    material_fingerprint: u64,
    // Keep pointer-hashed source images alive so allocator address reuse cannot make
    // a replaced image appear unchanged while this scene is the previous snapshot.
    _material_image_owners: Vec<std::sync::Arc<Vec<u8>>>,
}
impl Scene {
    /// Sends what differs from `previous`. The caller finishes the update, once for
    /// everything that goes into a frame, or what has moved counts as standing still.
    pub fn upload(&self, sink: &mut impl rysmo_renderer::SceneSink, previous: Option<&Self>) {
        let materials_changed =
            previous.is_none_or(|previous| previous.material_fingerprint != self.material_fingerprint);
        let mut old_objects: HashMap<_, _> = previous
            .into_iter()
            .flat_map(|previous| previous.objects.iter().map(|object| (object.key, object)))
            .collect();
        // What is left of the old objects is gone, what is left here has to be sent.
        let changed: Vec<_> = self
            .objects
            .iter()
            .filter(|object| {
                let old = old_objects.remove(&object.key);
                materials_changed
                    || old.is_none_or(|old| old.version != object.version && old.triangles != object.triangles)
            })
            .collect();
        if materials_changed {
            sink.set_materials(&self.materials);
        }
        if previous.is_none_or(|previous| previous.lights != self.lights) {
            sink.set_lights(&self.lights);
        }
        for old in previous.into_iter().flat_map(|previous| &previous.objects) {
            if old_objects.contains_key(&old.key) {
                sink.remove(old.key);
            }
        }
        for object in changed {
            sink.upsert(object.key, &object.triangles, ObjectState::default());
        }
    }
}
fn vector(p: DVec3) -> Vec3d {
    Vec3d::from_array(p.to_array())
}
fn image(
    doc: &Document,
    id: rysmo_mesh::ImageId,
    budget: &mut u64,
    texture_limit: u32,
    platform_limit: u32,
) -> Result<Image, String> {
    let source = doc.images.get(&id).ok_or("Material image is missing")?;
    let reader = image::ImageReader::new(std::io::Cursor::new(&*source.bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let (w, h) = reader.into_dimensions().map_err(|e| e.to_string())?;
    *budget = budget.checked_add(u64::from(w) * u64::from(h)).ok_or("Texture budget overflow")?;
    if u64::from(w) * u64::from(h) > 33_554_432 || *budget > 33_554_432 {
        return Err("Display textures exceed the total 33.5-million-pixel budget".into());
    }
    let mut pixels = image::load_from_memory(&source.bytes).map_err(|e| e.to_string())?.to_rgba8();
    let limit = if texture_limit == 0 { platform_limit } else { texture_limit.min(platform_limit) };
    if pixels.width().max(pixels.height()) > limit {
        pixels = image::DynamicImage::ImageRgba8(pixels)
            .resize(limit, limit, image::imageops::FilterType::Triangle)
            .to_rgba8();
    }
    Image::new(pixels.width(), pixels.height(), pixels.into_raw())
}
fn material(
    doc: &Document,
    id: MaterialId,
    budget: &mut u64,
    textured: bool,
    texture_limit: u32,
    platform_limit: u32,
) -> Result<Material, String> {
    let source = &doc.materials[&id];
    let pixels = if textured && let Some(texture) = source.texture {
        image(doc, texture.image, budget, texture_limit, platform_limit)?
    } else {
        Image::new(1, 1, vec![255; 4])?
    };
    // Match the Bevy viewport: colour opacity selects blending first; a cutoff only
    // turns texture alpha into a mask for otherwise opaque paint.
    let alpha = if source.color[3] < 1. {
        Alpha::Blended
    } else if textured && source.pbr.alpha_cutoff.is_some() {
        Alpha::Masked
    } else {
        Alpha::Opaque
    };
    let mut material = Material::new(source.name.clone(), pixels);
    if let Some(id) = source.pbr.normal_map {
        material.normal_map =
            Some(NormalMap::new(image(doc, id, budget, texture_limit, platform_limit)?, source.pbr.normal_flip_y));
    }
    material.model_pbr = Some(std::sync::Arc::new(ModelPbr {
        roughness: source.pbr.roughness,
        metallic: source.pbr.metallic,
        normal_scale: source.pbr.normal_scale,
        alpha_mode: alpha,
        alpha_cutoff: source.pbr.alpha_cutoff.unwrap_or(0.5),
        metallic_roughness: source
            .pbr
            .metallic_roughness_map
            .map(|id| image(doc, id, budget, texture_limit, platform_limit).map(std::sync::Arc::new))
            .transpose()?,
        ..Default::default()
    }));
    Ok(material)
}
#[cfg(test)]
fn scene(doc: &Document) -> Result<Scene, String> {
    let platform_limit = if cfg!(target_arch = "wasm32") { 4096 } else { 8192 };
    scene_with_max_texture_size(doc, platform_limit)
}

#[cfg(test)]
pub(super) fn scene_with_max_texture_size(doc: &Document, device_limit: u32) -> Result<Scene, String> {
    scene_with_context_and_max_texture_size(doc, &[], device_limit)
}

#[cfg(test)]
fn scene_with_context_and_max_texture_size(
    doc: &Document,
    context: &[rysmo_mesh::InstanceId],
    device_limit: u32,
) -> Result<Scene, String> {
    scene_with_context_cached(doc, context, device_limit, &mut SceneCache::default())
}

pub fn scene_with_context_cached(
    doc: &Document,
    context: &[rysmo_mesh::InstanceId],
    device_limit: u32,
    cache: &mut SceneCache,
) -> Result<Scene, String> {
    rysmo_model::limits::validate_document(doc)?;
    let platform_limit = if cfg!(target_arch = "wasm32") { 4096 } else { 8192 };
    let platform_limit = device_limit.min(platform_limit).max(1);
    // A failed conversion leaves a cache that matches no scene, so it is given back only
    // at the end.
    let mut kept = std::mem::take(cache);
    let mut occurrences = std::mem::take(&mut kept.placed);
    let mut count = 0;
    doc.visit_occurrences(context, |occurrence| {
        match occurrences.get_mut(count) {
            Some(place) => {
                let mut path = std::mem::take(&mut place.path);
                path.clone_from(&occurrence.path);
                *place = Occurrence { path, ..*occurrence };
            }
            None => occurrences.push(occurrence.clone()),
        }
        count += 1;
    });
    occurrences.truncate(count);
    let active_sources: BTreeSet<_> = occurrences.iter().map(|occurrence| occurrence.definition).collect();
    kept.sources.retain(|owner, _| active_sources.contains(owner));
    for owner in active_sources {
        kept.update_source(doc, owner);
    }
    let painted = matches!(doc.style.faces, FaceStyle::Shaded | FaceStyle::Textured);
    let lit = doc.style.lighting != Lighting::Flat;
    let show_hidden = doc.style.show_hidden_geometry;
    let mut used = BTreeSet::new();
    let mut glowing = Vec::with_capacity(occurrences.len());
    for occurrence in &occurrences {
        let mut glows: Vec<MaterialId> = Vec::new();
        for (paint, hidden) in kept.sources[&occurrence.definition].paints.values().flatten() {
            if let Some(id) = paint.or(occurrence.material)
                && painted
                && (!hidden || show_hidden)
                && let Some(material) = doc.materials.get(&id)
            {
                used.insert(id);
                if material.glow > 0. && lit && !hidden && occurrence.in_context && !glows.contains(&id) {
                    glows.push(id);
                }
            }
        }
        glows.sort_unstable();
        glowing.push(glows);
    }
    let mut material_hasher = std::collections::hash_map::DefaultHasher::new();
    (doc.style.faces as u8).hash(&mut material_hasher);
    (doc.style.lighting as u8).hash(&mut material_hasher);
    doc.style.show_hidden_geometry.hash(&mut material_hasher);
    doc.style.texture_limit.hash(&mut material_hasher);
    let mut material_image_owners = Vec::new();
    for id in &used {
        id.hash(&mut material_hasher);
        let source = &doc.materials[id];
        source.name.hash(&mut material_hasher);
        for channel in source.color {
            channel.to_bits().hash(&mut material_hasher);
        }
        source.glow.to_bits().hash(&mut material_hasher);
        if let Some(texture) = source.texture {
            texture.image.hash(&mut material_hasher);
            texture.size.map(f64::to_bits).hash(&mut material_hasher);
        } else {
            0_u8.hash(&mut material_hasher);
        }
        source.pbr.roughness.to_bits().hash(&mut material_hasher);
        source.pbr.metallic.to_bits().hash(&mut material_hasher);
        source.pbr.normal_map.hash(&mut material_hasher);
        source.pbr.normal_scale.to_bits().hash(&mut material_hasher);
        source.pbr.normal_flip_y.hash(&mut material_hasher);
        source.pbr.tint_texture.hash(&mut material_hasher);
        source.pbr.metallic_roughness_map.hash(&mut material_hasher);
        source.pbr.alpha_cutoff.map(f32::to_bits).hash(&mut material_hasher);
        for image_id in source.images().collect::<BTreeSet<_>>() {
            image_id.hash(&mut material_hasher);
            if let Some(image) = doc.images.get(&image_id) {
                image.name.hash(&mut material_hasher);
                image.mime.hash(&mut material_hasher);
                image.bytes.len().hash(&mut material_hasher);
                (std::sync::Arc::as_ptr(&image.bytes) as usize).hash(&mut material_hasher);
                material_image_owners.push(image.bytes.clone());
            }
        }
    }
    let material_fingerprint = material_hasher.finish();
    let indices: BTreeMap<_, _> = used.iter().enumerate().map(|(index, id)| (*id, index)).collect();
    // Decoding and resizing textures is far slower than converting an edited mesh.
    let mut materials = if let Some(cached) = &kept.materials
        && (cached.fingerprint, cached.platform_limit) == (material_fingerprint, platform_limit)
    {
        cached.materials.clone()
    } else {
        let mut budget = 0;
        let mut materials = Vec::with_capacity(used.len());
        for id in used {
            materials.push(material(
                doc,
                id,
                &mut budget,
                doc.style.faces == FaceStyle::Textured,
                doc.style.texture_limit,
                platform_limit,
            )?);
        }
        kept.materials = Some(CachedMaterials {
            fingerprint: material_fingerprint,
            platform_limit,
            materials: materials.clone(),
            _owners: material_image_owners.clone(),
        });
        materials
    };
    // Each glowing paint of an occurrence is a material of its own, after the shared ones.
    let glowing: Vec<Vec<(MaterialId, usize)>> = glowing
        .into_iter()
        .map(|ids| {
            ids.into_iter()
                .map(|id| {
                    let source = &doc.materials[&id];
                    let mut emissive = materials[indices[&id]].clone();
                    let mut pbr = emissive.model_pbr.as_deref().cloned().unwrap_or_default();
                    pbr.emissive_factor = [0, 1, 2].map(|channel| {
                        let color = (source.color[channel].clamp(0., 1.) * 255.).round() as u8;
                        rysmo_renderer::material::srgb_to_linear(color) * source.glow
                    });
                    emissive.model_pbr = Some(Arc::new(pbr));
                    materials.push(emissive);
                    (id, materials.len() - 1)
                })
                .collect()
        })
        .collect();
    let scene_fingerprint = {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        material_fingerprint.hash(&mut hasher);
        for (id, index) in glowing.iter().flatten() {
            (id, index).hash(&mut hasher);
        }
        hasher.finish()
    };
    let edge_materials = if doc.style.edge_color == EdgeColor::ByMaterial {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for (id, material) in &doc.materials {
            (id, material.color.map(f32::to_bits)).hash(&mut hasher);
        }
        hasher.finish()
    } else {
        0
    };
    let look = Look {
        show_hidden,
        faces: doc.style.faces,
        lit,
        edges: doc.style.edges || doc.style.faces == FaceStyle::Wireframe,
        profiles: doc.style.profiles && doc.style.faces != FaceStyle::Wireframe,
        edge_color: doc.style.edge_color,
        section_lines: doc.style.section_lines,
        section_color: doc.style.section_color,
        // Every object is sent again with other materials, so it has to be converted again.
        materials: scene_fingerprint,
        edge_materials,
    };
    if kept.look != Some(look) {
        kept.occurrences.clear();
        kept.look = Some(look);
    }
    let mut result = Scene {
        objects: Vec::new(),
        materials: Vec::new(),
        triangles: 0,
        warnings: BTreeSet::new(),
        edges: Vec::new(),
        faded_edges: Vec::new(),
        ghost_edges: Vec::new(),
        profiles: Vec::new(),
        section_edges: Vec::new(),
        section_plane_glyphs: Vec::new(),
        lights: Vec::new(),
        guides: Vec::new(),
        material_fingerprint: scene_fingerprint,
        _material_image_owners: material_image_owners,
    };
    let mut glow_areas: BTreeMap<(u64, MaterialId), (f64, DVec3)> = BTreeMap::new();
    let mut scratch = std::mem::take(&mut kept.scratch);
    let (mut faces, mut edges): (Vec<u64>, Vec<u64>) = (Vec::new(), Vec::new());
    for (key, (occurrence, glowing)) in occurrences.iter().zip(glowing).enumerate() {
        let source = &kept.sources[&occurrence.definition];
        let world = occurrence.transform;
        let cuts = doc.section_planes(&occurrence.path);
        if doc.style.show_guides
            && let Some(definition) = doc.def(occurrence.definition)
        {
            for (id, guide) in &definition.guides {
                if guide.hidden() && !doc.style.show_hidden_geometry {
                    continue;
                }
                let geometry = match guide {
                    Guide::Line { origin, dir, .. } => GuideGeometry::Line {
                        origin: world.transform_point3(*origin),
                        direction: world.transform_vector3(*dir).normalize_or_zero(),
                    },
                    Guide::Point { p, origin, .. } => GuideGeometry::Point {
                        position: world.transform_point3(*p),
                        origin: origin.map(|origin| world.transform_point3(origin)),
                    },
                };
                result.guides.push(GuideInstance { id: *id, geometry, in_context: occurrence.in_context });
            }
        }
        if doc.style.section_planes
            && let Some(definition) = doc.def(occurrence.definition)
            && !definition.sections.planes.is_empty()
        {
            let bounds = doc.definition_bounds(occurrence.definition);
            for (id, plane) in &definition.sections.planes {
                let segments = rysmo_model::sections::glyph(plane, bounds)
                    .into_iter()
                    .map(|[a, b]| {
                        (
                            vector(world.transform_point3(a) * UNITS_PER_METRE),
                            vector(world.transform_point3(b) * UNITS_PER_METRE),
                        )
                    })
                    .collect();
                result.section_plane_glyphs.push(SectionPlaneGlyph {
                    id: *id,
                    active: definition.sections.active == Some(*id),
                    in_context: occurrence.in_context,
                    top_level: occurrence.top.is_none(),
                    segments,
                });
            }
        }
        // What can stay is what was converted from the same mesh at the same place.
        if !kept.occurrences.contains_key(&occurrence.path) {
            let new = Converted {
                definition: None,
                transform: DMat4::NAN,
                in_context: false,
                material: None,
                cuts: Vec::new(),
                glowing: Vec::new(),
                faces: BTreeMap::new(),
                edges: BTreeMap::new(),
                used: false,
            };
            kept.occurrences.insert(occurrence.path.clone(), new);
        }
        let converted = kept.occurrences.get_mut(&occurrence.path).expect("just made");
        converted.used = true;
        let same = converted.definition == occurrence.definition
            && converted.transform == world
            && converted.in_context == occurrence.in_context
            && converted.material == occurrence.material
            && converted.cuts == cuts
            && converted.glowing == glowing;
        faces.clear();
        edges.clear();
        match &source.changed {
            Changed::Pieces { faces: changed_faces, edges: changed_edges } if same => {
                faces.extend(changed_faces);
                edges.extend(changed_edges);
            }
            _ => {
                // The pieces keep their keys, the ones the mesh has lost go.
                converted.faces.retain(|piece, _| source.paints.contains_key(piece));
                faces.extend(source.paints.keys());
                edges.extend(source.mesh.edges().map(|(id, _)| id.0 >> PIECE_BITS));
                edges.dedup();
                converted.edges.retain(|piece, _| edges.binary_search(piece).is_ok());
            }
        }
        if !faces.is_empty() || !edges.is_empty() {
            let normal_matrix = world.inverse().transpose();
            if !world.is_finite() || !normal_matrix.is_finite() {
                return Err("A component has a singular or invalid transform".into());
            }
            let conversion = Conversion {
                view: (look.profiles && !edges.is_empty()).then(|| source.mesh.view()),
                doc,
                look,
                source,
                occurrence,
                cuts: &cuts,
                glowing: &glowing,
                normal_matrix,
                materials: &materials,
                indices: &indices,
            };
            for piece in faces.iter() {
                let new = conversion.faces(*piece, &mut scratch)?;
                #[cfg(test)]
                {
                    kept.converted_pieces += 1;
                }
                if new.count == 0 && new.section_edges.is_empty() {
                    converted.faces.remove(piece);
                    continue;
                }
                let key = converted.faces.get(piece).map_or_else(
                    || {
                        kept.last_key += 1;
                        kept.last_key
                    },
                    |old| old.key,
                );
                converted.faces.insert(*piece, FacePiece { key, ..new });
            }
            for piece in edges.iter() {
                conversion.edges(*piece, converted.edges.entry(*piece).or_default());
            }
        }
        converted.definition = occurrence.definition;
        converted.transform = world;
        converted.in_context = occurrence.in_context;
        converted.material = occurrence.material;
        converted.cuts = cuts;
        converted.glowing = glowing;
        for piece in converted.faces.values() {
            result.triangles += piece.count;
            if result.triangles > 2_000_000 {
                return Err("Prototype scene exceeds two million triangles".into());
            }
            result.section_edges.extend_from_slice(&piece.section_edges);
            for (id, (area, centre)) in &piece.glow {
                let sum = glow_areas.entry((key as u64, *id)).or_default();
                sum.0 += area;
                sum.1 += *centre;
            }
            if piece.drawn {
                let triangles = piece.triangles.clone();
                result.objects.push(Object { key: piece.key, version: piece.version, triangles });
            }
        }
        for piece in converted.edges.values() {
            result.edges.extend_from_slice(&piece.edges);
            result.faded_edges.extend_from_slice(&piece.faded);
            result.ghost_edges.extend_from_slice(&piece.ghosts);
            result.profiles.extend_from_slice(&piece.profiles);
        }
    }
    kept.occurrences.retain(|_, converted| std::mem::take(&mut converted.used));
    result.materials = materials;
    let daylight = doc.style.lighting == Lighting::Sun && doc.style.sun.position().1 > 0.;
    let mut emitters: Vec<_> = glow_areas
        .into_iter()
        .filter(|(_, (area, _))| *area > 1e-9)
        .filter_map(|(key, (area, weighted_centre))| {
            let material = doc.materials.get(&key.1)?;
            let flux = std::f32::consts::PI * material.glow * area as f32;
            let centre = weighted_centre / area;
            let color = [
                rysmo_renderer::material::srgb_to_linear((material.color[0].clamp(0., 1.) * 255.).round() as u8),
                rysmo_renderer::material::srgb_to_linear((material.color[1].clamp(0., 1.) * 255.).round() as u8),
                rysmo_renderer::material::srgb_to_linear((material.color[2].clamp(0., 1.) * 255.).round() as u8),
            ];
            Some((flux, key, centre, color))
        })
        .collect();
    emitters.sort_by(|a, b| b.0.total_cmp(&a.0));
    result.lights = emitters
        .into_iter()
        .take(64)
        .enumerate()
        .map(|(rank, (flux, key, position, color))| {
            let energy = flux * std::f32::consts::PI;
            let range = (flux / (4. * std::f32::consts::PI * 0.05)).sqrt().clamp(1., 200.) * UNITS_PER_METRE as f32;
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            key.hash(&mut hasher);
            rysmo_renderer::SceneLight {
                id: hasher.finish(),
                position: vector(position * UNITS_PER_METRE),
                color: color.map(|channel| channel * energy),
                range,
                decay: 2.,
                spot: None,
                shadows: doc.style.shadows && !daylight && rank < 8,
            }
        })
        .collect();
    if doc.style.section_lines {
        match rysmo_model::section_hatching::build(doc) {
            Ok(lines) => {
                let color = doc.style.section_color;
                for [a, b] in lines {
                    for p in [a, b] {
                        result.section_edges.push((vector(p * UNITS_PER_METRE), [color[0], color[1], color[2], 1.]));
                    }
                }
            }
            Err(error) => {
                result.warnings.insert(format!("Section hatch: {error}"));
            }
        };
    }
    kept.placed = occurrences;
    kept.scratch = scratch;
    *cache = kept;
    Ok(result)
}

/// Room for one face at a time, by corner, and empty buffers for the triangles of a piece.
#[derive(Default)]
struct Scratch {
    triangles: Vec<Arc<Vec<Triangle>>>,
    facets: rysmo_mesh::Facets,
    placed: Vec<DVec3>,
    uvs: Vec<Vec2f>,
    corner_normals: Vec<Vec3d>,
}

/// Converts the pieces of one occurrence.
struct Conversion<'a> {
    /// Finds the faces at an edge, for profiles.
    view: Option<MeshView>,
    doc: &'a Document,
    look: Look,
    source: &'a Source,
    occurrence: &'a Occurrence,
    cuts: &'a [SectionPlane],
    glowing: &'a [(MaterialId, usize)],
    normal_matrix: DMat4,
    materials: &'a [Material],
    indices: &'a BTreeMap<MaterialId, usize>,
}

impl Conversion<'_> {
    /// Replaces what `result` holds with the edges of a piece.
    fn edges(&self, piece: u64, result: &mut EdgePiece) {
        let Self { doc, occurrence, cuts, normal_matrix, .. } = self;
        let mesh = &self.source.mesh;
        let world = occurrence.transform;
        result.edges.clear();
        result.faded.clear();
        result.ghosts.clear();
        result.profiles.clear();
        for (id, edge) in edges_in(mesh, piece) {
            let visible = edge.visible();
            let draw_edge = visible && self.look.edges;
            let draw_ghost = !visible && self.look.show_hidden;
            let draw_profile = visible && self.look.profiles;
            if !draw_edge && !draw_ghost && !draw_profile {
                continue;
            }
            let color = if edge.visible() {
                match doc.style.edge_color {
                    EdgeColor::Black => [0.08, 0.09, 0.11, 1.],
                    EdgeColor::ByMaterial => edge
                        .material
                        .and_then(|id| doc.materials.get(&id))
                        .map_or([0.08, 0.09, 0.11, 1.], |material| material.color),
                    EdgeColor::ByAxis => {
                        let (a, b) = mesh.edge_points(id);
                        let direction = (b - a).normalize_or_zero();
                        let axis = [direction.x.abs(), direction.y.abs(), direction.z.abs()];
                        if axis[0] > 0.9999 {
                            [0.85, 0.1, 0.1, 1.]
                        } else if axis[1] > 0.9999 {
                            [0.1, 0.6, 0.1, 1.]
                        } else if axis[2] > 0.9999 {
                            [0.1, 0.2, 0.9, 1.]
                        } else {
                            [0.08, 0.09, 0.11, 1.]
                        }
                    }
                }
            } else {
                [0.5, 0.55, 0.6, 1.]
            };
            let color = if !occurrence.in_context && edge.visible() { [0.55, 0.58, 0.62, 1.] } else { color };
            let (a, b) = mesh.edge_points(id);
            if draw_profile && let Some(view) = &self.view {
                let mut adjacent_faces = view
                    .faces_of_edge(mesh, id)
                    .into_iter()
                    .filter(|face_id| mesh.face(*face_id).is_some_and(|face| !face.hidden));
                let first_face = adjacent_faces.next();
                let second_face = adjacent_faces.next();
                let first_normal = first_face
                    .and_then(|face| mesh.face_normal(face))
                    .map(|normal| vector(normal_matrix.transform_vector3(normal).normalize()));
                if let Some(first) = first_normal {
                    let second = second_face
                        .and_then(|face| mesh.face_normal(face))
                        .map(|normal| vector(normal_matrix.transform_vector3(normal).normalize()));
                    result.profiles.push(ProfileEdge {
                        start: vector(world.transform_point3(a) * UNITS_PER_METRE),
                        end: vector(world.transform_point3(b) * UNITS_PER_METRE),
                        first_normal: first,
                        second_normal: second,
                        in_context: occurrence.in_context,
                        color,
                    });
                }
            }
            if (draw_edge || draw_ghost)
                && let Some([a, b]) =
                    rysmo_model::sections::clip_segment([world.transform_point3(a), world.transform_point3(b)], cuts)
            {
                for point in [a, b] {
                    let target = if edge.visible() && !occurrence.in_context {
                        &mut result.faded
                    } else if edge.visible() {
                        &mut result.edges
                    } else {
                        &mut result.ghosts
                    };
                    target.push((vector(point * UNITS_PER_METRE), color));
                }
            }
        }
    }

    fn faces(&self, piece: u64, scratch: &mut Scratch) -> Result<FacePiece, String> {
        let Self { doc, occurrence, cuts, normal_matrix, .. } = self;
        let (mesh, normals) = (&self.source.mesh, &self.source.normals);
        let world = occurrence.transform;
        let mut section_edges = Vec::new();
        let mut count = 0;
        let mut glows: BTreeMap<MaterialId, (f64, DVec3)> = BTreeMap::new();
        let mirrored = world.determinant() < 0.;
        let Scratch { triangles: spare, facets, placed, uvs, corner_normals: normals_at } = scratch;
        let mut converted = spare.pop().unwrap_or_default();
        let triangles = Arc::get_mut(&mut converted).expect("a spare buffer has no other owner");
        // Most faces are quads, seen from both sides.
        triangles.reserve_exact(faces_in(mesh, piece).count() * 4);
        for (face_id, face) in faces_in(mesh, piece).filter(|(_, face)| !face.hidden || self.look.show_hidden) {
            let front_normal = facets.fill(mesh, face_id);
            placed.clear();
            placed.extend(facets.points.iter().map(|p| world.transform_point3(*p)));
            if self.look.section_lines && !cuts.is_empty() {
                for corners in &facets.triangles {
                    let points = corners.map(|corner| placed[corner as usize]);
                    for plane in cuts.iter() {
                        if let Some(line) = rysmo_model::sections::triangle_slice(points, plane)
                            && let Some(line) = rysmo_model::sections::clip_segment(line, cuts)
                        {
                            let color = doc.style.section_color;
                            for point in line {
                                section_edges
                                    .push((vector(point * UNITS_PER_METRE), [color[0], color[1], color[2], 1.]));
                            }
                        }
                    }
                }
            }
            if self.look.faces == FaceStyle::Wireframe {
                continue;
            }
            let front_normal = front_normal.ok_or("Invalid face normal")?;
            if placed.iter().flat_map(|p| p.to_array()).any(|p| !(p as f32).is_finite()) {
                return Err("Model coordinates exceed renderer precision range".into());
            }
            let front = vector(normal_matrix.transform_vector3(front_normal).normalize());
            let sides = [
                (false, face.material.or(occurrence.material), [0.96, 0.95, 0.92, 1.]),
                (true, face.back_material.or(occurrence.material), [0.64, 0.70, 0.80, 1.]),
            ];
            for (back_side, paint_id, default_color) in sides {
                let id = matches!(doc.style.faces, FaceStyle::Shaded | FaceStyle::Textured)
                    .then_some(paint_id)
                    .flatten()
                    .filter(|id| doc.materials.contains_key(id));
                let paint = id.map(|id| &doc.materials[&id]);
                let texture = (doc.style.faces == FaceStyle::Textured).then(|| paint.and_then(|m| m.texture)).flatten();
                let color = paint.map_or(default_color, |m| m.color);
                let tint = if texture.is_some() && !paint.is_some_and(|m| m.pbr.tint_texture) {
                    [1.; 3]
                } else {
                    [color[0], color[1], color[2]]
                };
                let glow = paint.filter(|material| {
                    material.glow > 0.
                        && !face.hidden
                        && occurrence.in_context
                        && doc.style.lighting != Lighting::Flat
                        && matches!(doc.style.faces, FaceStyle::Shaded | FaceStyle::Textured)
                });
                let render_material = id.map(|id| {
                    let base = self.indices[&id];
                    if glow.is_some() {
                        self.glowing.iter().find(|(glowing, _)| *glowing == id).expect("collected before").1
                    } else {
                        base
                    }
                });
                let normal = if back_side { -front_normal } else { front_normal };
                let placement = face.uv.unwrap_or_default();
                let uv_of = rysmo_model::uv_mapping(normal, texture.map_or([1.; 2], |t| t.size), &placement);
                let (w, h) = id.map_or((1., 1.), |id| {
                    let (w, h) = self.materials[self.indices[&id]].size();
                    (w as f64, h as f64)
                });
                let alpha = if doc.style.faces == FaceStyle::XRay {
                    // The shader applies the opacity from the render settings.
                    1.
                } else if face.hidden {
                    0.12
                } else {
                    color[3]
                };
                let side_normal = if back_side { front * -1. } else { front };
                let shade =
                    tint.map(|c| rysmo_renderer::material::srgb_to_linear((c.clamp(0., 1.) * 255.).round() as u8));
                uvs.clear();
                uvs.extend(facets.points.iter().map(|p| {
                    let uv = uv_of(*p);
                    Vec2f::new((uv[0] * w) as f32, (-uv[1] * h) as f32)
                }));
                normals_at.clear();
                normals_at.extend(facets.corners.iter().map(|corner| {
                    let smooth = if normals.is_empty() { None } else { normals.get(&(face_id, *corner)) };
                    let normal = smooth.map_or(front, |n| vector(normal_matrix.transform_vector3(*n).normalize()));
                    if back_side { normal * -1. } else { normal }
                }));
                if uvs.iter().flat_map(|p| p.v).any(|v| !v.is_finite())
                    || normals_at.iter().flat_map(|p| p.v).any(|v| !v.is_finite())
                {
                    return Err("A normal or texture coordinate exceeds the renderer range".into());
                }
                count += facets.triangles.len();
                for mut corners in facets.triangles.iter().copied() {
                    if mirrored ^ back_side {
                        corners.swap(1, 2);
                    }
                    let source_positions = corners.map(|corner| placed[corner as usize]);
                    let uv = corners.map(|corner| uvs[corner as usize]);
                    let corner_normals = corners.map(|corner| normals_at[corner as usize]);
                    let mut add = |points: [DVec3; 3], corner_normals: [Vec3d; 3], uv: [Vec2f; 3]| {
                        if glow.is_some()
                            && let Some(id) = id
                        {
                            let [a, b, c] = points;
                            let area = (b - a).cross(c - a).length() * 0.5;
                            if area > 1e-12 {
                                let entry = glows.entry(id).or_default();
                                entry.0 += area;
                                entry.1 += (a + b + c) / 3. * area;
                            }
                        }
                        triangles.push(Triangle {
                            positions: points.map(|p| vector(p * UNITS_PER_METRE)),
                            normal: side_normal,
                            corner_normals: Some(corner_normals),
                            uv,
                            material: render_material,
                            corner_colors: None,
                            color: shade,
                            alpha,
                            surface_material: None,
                            locked: false,
                            selected: false,
                            painted: id.is_some(),
                        });
                    };
                    if cuts.is_empty() {
                        add(source_positions, corner_normals, uv);
                        continue;
                    }
                    let polygon = rysmo_model::sections::clip_triangle(source_positions, cuts);
                    if polygon.len() < 3 {
                        continue;
                    }
                    let lerp3 = |values: [Vec3d; 3], weights: [f64; 3]| {
                        let value = values.map(|v| v.v);
                        vector(DVec3::new(
                            value[0][0] * weights[0] + value[1][0] * weights[1] + value[2][0] * weights[2],
                            value[0][1] * weights[0] + value[1][1] * weights[1] + value[2][1] * weights[2],
                            value[0][2] * weights[0] + value[1][2] * weights[1] + value[2][2] * weights[2],
                        ))
                    };
                    let lerp2 = |weights: [f64; 3]| {
                        Vec2f::new(
                            (uv[0].v[0] as f64 * weights[0]
                                + uv[1].v[0] as f64 * weights[1]
                                + uv[2].v[0] as f64 * weights[2]) as f32,
                            (uv[0].v[1] as f64 * weights[0]
                                + uv[1].v[1] as f64 * weights[1]
                                + uv[2].v[1] as f64 * weights[2]) as f32,
                        )
                    };
                    for i in 1..polygon.len() - 1 {
                        let clipped = [polygon[0], polygon[i], polygon[i + 1]];
                        add(
                            clipped.map(|(p, _)| p),
                            clipped.map(|(_, w)| lerp3(corner_normals, w)),
                            clipped.map(|(_, w)| lerp2(w)),
                        );
                    }
                }
            }
        }
        Ok(FacePiece {
            key: 0,
            version: LAST_VERSION.fetch_add(1, Ordering::Relaxed) + 1,
            drawn: !triangles.is_empty(),
            triangles: converted,
            count,
            section_edges,
            glow: glows,
        })
    }
}

pub fn camera(source: &OrbitCamera) -> Camera3d {
    let direction = (source.target - source.eye()).normalize();
    Camera3d {
        position: vector(source.eye() * UNITS_PER_METRE),
        yaw: direction.y.atan2(direction.x),
        pitch: direction.z.asin(),
        near: (source.distance * 0.001).max(0.001) * UNITS_PER_METRE,
        far: (source.distance * 1000. + 1000.) * UNITS_PER_METRE,
        fov_degrees: (2. * ((source.fov_y * 0.5).tan() / rysmo_renderer::math::mat_ext::FRUSTUM_SCALE).atan())
            .to_degrees(),
        up_vector: Some(vector(source.up())),
        orthographic_height: source
            .parallel
            .then_some(2. * source.distance * (source.fov_y * 0.5).tan() * UNITS_PER_METRE),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct RecordingSink {
        materials: usize,
        lights: usize,
        cleared: usize,
        removed: Vec<u64>,
        upserted: Vec<u64>,
    }
    impl rysmo_renderer::SceneSink for RecordingSink {
        fn set_materials(&mut self, _: &[Material]) {
            self.materials += 1;
        }
        fn clear(&mut self) {
            self.cleared += 1;
        }
        fn remove(&mut self, key: u64) {
            self.removed.push(key);
        }
        fn upsert(&mut self, key: u64, _: &[Triangle], _: ObjectState) {
            self.upserted.push(key);
        }
        fn set_state(&mut self, _: u64, _: ObjectState) {}
        fn set_lights(&mut self, _: &[rysmo_renderer::SceneLight]) {
            self.lights += 1;
        }
    }
    /// Every object as the renderer has it after the uploads so far.
    #[derive(Default)]
    struct Uploaded(BTreeMap<u64, Vec<Triangle>>);
    impl rysmo_renderer::SceneSink for Uploaded {
        fn set_materials(&mut self, _: &[Material]) {}
        fn clear(&mut self) {
            self.0.clear();
        }
        fn remove(&mut self, key: u64) {
            self.0.remove(&key);
        }
        fn upsert(&mut self, key: u64, triangles: &[Triangle], _: ObjectState) {
            self.0.insert(key, triangles.to_vec());
        }
        fn set_state(&mut self, _: u64, _: ObjectState) {}
        fn set_lights(&mut self, _: &[rysmo_renderer::SceneLight]) {}
    }

    /// Follows a document through edits, comparing with a conversion from nothing.
    #[derive(Default)]
    struct Follower {
        cache: SceneCache,
        uploaded: Uploaded,
        previous: Option<Scene>,
    }
    impl Follower {
        fn check(&mut self, step: &str, doc: &Document, context: &[InstanceId]) {
            let fresh = scene_with_context_cached(doc, context, 4096, &mut SceneCache::default()).unwrap();
            let mut next = scene_with_context_cached(doc, context, 4096, &mut self.cache).unwrap();
            assert_eq!(next.triangles, fresh.triangles, "count after {step}");
            assert!(next.edges == fresh.edges, "edges after {step}");
            assert!(next.faded_edges == fresh.faded_edges, "faded edges after {step}");
            assert!(next.ghost_edges == fresh.ghost_edges, "ghost edges after {step}");
            assert!(next.section_edges == fresh.section_edges, "section edges after {step}");
            assert!(next.profiles == fresh.profiles, "profiles after {step}");
            assert!(next.lights == fresh.lights, "lights after {step}");
            assert_eq!(next.materials.len(), fresh.materials.len(), "materials after {step}");
            next.upload(&mut self.uploaded, self.previous.as_ref());
            let keys: BTreeSet<_> = next.objects.iter().map(|object| object.key).collect();
            assert_eq!(keys.len(), next.objects.len(), "keys repeat after {step}");
            assert!(self.uploaded.0.keys().eq(&keys), "uploaded objects after {step}");
            let uploaded: Vec<_> = next.objects.iter().flat_map(|object| &self.uploaded.0[&object.key]).collect();
            let expected: Vec<_> = fresh.objects.iter().flat_map(|object| object.triangles.iter()).collect();
            assert!(uploaded == expected, "triangles after {step}");
            self.cache.release_triangles(&mut next);
            self.previous = Some(next);
        }
    }

    fn boxes_and_cylinders() -> rysmo_model::Editor {
        use rysmo_mesh::Element;
        use rysmo_model::{Command, Editor};
        let mut editor = Editor::new();
        let outlines = [
            Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: Some(DVec3::Z) },
            Command::DrawCircle { centre: DVec3::X * 4., normal: DVec3::Z, radius: 1., segments: 24, start: None },
        ];
        for outline in outlines {
            editor.apply(outline).unwrap();
            let face = editor.mesh().faces().last().unwrap().0;
            editor.apply(Command::PushPull { face, distance: 1., keep_base: false }).unwrap();
        }
        for (offset, copies) in [(DVec3::X * 8., 7), (DVec3::Y * 4., 5)] {
            let elements = editor.mesh().faces().map(|(id, _)| Element::Face(id)).collect();
            editor.apply(Command::Copy { elements, offset, copies }).unwrap();
        }
        editor
    }

    #[test]
    fn converting_only_what_changed_gives_the_same_scene() {
        use rysmo_mesh::Element;
        use rysmo_model::Command;
        let mut editor = boxes_and_cylinders();
        let mut follower = Follower::default();
        follower.check("opening", editor.doc(), &[]);
        assert!(follower.previous.as_ref().unwrap().objects.len() > 3);

        let faces: Vec<_> = editor.mesh().faces().map(|(id, _)| id).collect();
        let edges: Vec<_> = editor.mesh().edges().map(|(id, _)| id).collect();
        let side = Element::Edge(edges[300]);
        let red = editor
            .apply(Command::AddMaterial { name: "Red".into(), color: [1., 0., 0., 1.], texture: None })
            .unwrap()
            .material;
        follower.check("adding a material", editor.doc(), &[]);
        let plane = SectionPlane { name: "Cut".into(), origin: DVec3::splat(0.5), normal: DVec3::Z };
        let all_edges = |soft| Command::SetEdges {
            edges: edges[100..130].to_vec(),
            soft: Some(soft),
            smooth: Some(soft),
            hidden: None,
        };
        let steps = [
            ("moving an edge", Command::Move { elements: vec![side], offset: DVec3::Z * 0.2 }),
            ("moving a face", Command::Move { elements: vec![Element::Face(faces[200])], offset: DVec3::Z * 0.3 }),
            ("painting", Command::Paint { faces: faces[10..12].to_vec(), material: red, back: false }),
            ("a glow", Command::SetMaterialGlow { material: red.unwrap(), glow: 2. }),
            ("smoothing", all_edges(true)),
            ("sharpening", all_edges(false)),
            ("hiding", Command::SetGeometryHidden { elements: vec![Element::Face(faces[40])], hidden: true }),
            ("erasing", Command::Erase { elements: vec![Element::Face(faces[77]), Element::Edge(edges[500])] }),
            ("reversing", Command::ReverseFaces { faces: faces[90..95].to_vec() }),
            (
                "a line",
                Command::DrawLines { lines: vec![[DVec3::new(0., 0.2, 1.), DVec3::new(1., 0.7, 1.)]], facing: None },
            ),
            ("a section", Command::AddSection { plane }),
            (
                "moving under a section",
                Command::Move { elements: vec![Element::Face(faces[5])], offset: DVec3::X * 0.1 },
            ),
            ("a group", Command::MakeGroup { elements: faces[..6].iter().map(|id| Element::Face(*id)).collect() }),
            ("everything", Command::Move { elements: vec![Element::Face(faces[300])], offset: DVec3::ONE }),
        ];
        let mut applied = 0;
        for (step, command) in steps {
            if let Err(error) = editor.apply(command) {
                panic!("{step}: {error}");
            }
            applied += 1;
            follower.check(step, editor.doc(), &[]);
        }
        for _ in 0..applied {
            let label = editor.undo_label().unwrap().to_owned();
            assert!(editor.undo());
            follower.check(&format!("undoing {label}"), editor.doc(), &[]);
        }
        for _ in 0..applied {
            assert!(editor.redo());
            follower.check("redoing", editor.doc(), &[]);
        }
        let group = *editor.doc().root.instances.keys().next().unwrap();
        follower.check("opening a group", editor.doc(), &[group]);
        let place = |offset| Command::Move { elements: vec![Element::Instance(group)], offset };
        for command in [
            place(DVec3::Y),
            Command::Copy { elements: vec![Element::Instance(group)], offset: DVec3::Z * 3., copies: 3 },
            Command::PaintInstances { instances: vec![group], material: red },
            Command::Erase { elements: vec![Element::Instance(group)] },
        ] {
            editor.apply(command).unwrap();
            follower.check("placing groups", editor.doc(), &[]);
        }
        let mut doc = editor.doc().clone();
        for faces in [FaceStyle::Textured, FaceStyle::Wireframe, FaceStyle::XRay, FaceStyle::HiddenLine] {
            doc.style.faces = faces;
            doc.style.show_hidden_geometry ^= true;
            follower.check("a style", &doc, &[]);
        }
    }

    #[test]
    fn a_failed_conversion_leaves_nothing_stale_on_the_gpu() {
        use rysmo_mesh::Element;
        use rysmo_model::Command;
        let mut editor = boxes_and_cylinders();
        let mut follower = Follower::default();
        follower.check("opening", editor.doc(), &[]);
        let elements: Vec<_> = editor.mesh().faces().take(6).map(|(id, _)| Element::Face(id)).collect();
        editor.apply(Command::MakeGroup { elements }).unwrap();
        follower.check("a group", editor.doc(), &[]);
        let mut far = editor.doc().clone();
        for instance in far.root_mut().instances.values_mut() {
            instance.transform = DMat4::from_translation(DVec3::X * 1e39);
        }
        let error = scene_with_context_cached(&far, &[], 4096, &mut follower.cache).err();
        assert_eq!(error.as_deref(), Some("Model coordinates exceed renderer precision range"));
        let edge = Element::Edge(editor.mesh().edges().next().unwrap().0);
        editor.apply(Command::Move { elements: vec![edge], offset: DVec3::Z * 0.2 }).unwrap();
        follower.check("a failed conversion", editor.doc(), &[]);
    }

    #[test]
    fn an_edit_converts_and_sends_only_the_pieces_it_touches() {
        use rysmo_mesh::Element;
        use rysmo_model::Command;
        let mut editor = boxes_and_cylinders();
        let mut cache = SceneCache::default();
        let before = scene_with_context_cached(editor.doc(), &[], 4096, &mut cache).unwrap();
        let everything = std::mem::take(&mut cache.converted_pieces);
        let face = editor.mesh().faces().next().unwrap().0;
        editor.apply(Command::Move { elements: vec![Element::Face(face)], offset: DVec3::Z * 0.5 }).unwrap();
        let after = scene_with_context_cached(editor.doc(), &[], 4096, &mut cache).unwrap();
        assert!(cache.converted_pieces <= 2 && everything > 4, "{} of {everything}", cache.converted_pieces);
        let mut sink = RecordingSink::default();
        after.upload(&mut sink, Some(&before));
        assert!(!sink.upserted.is_empty() && sink.upserted.len() <= cache.converted_pieces);
        assert!(sink.removed.is_empty());
    }

    #[test]
    fn upload_sends_only_changed_objects_without_clearing_scene() {
        use rysmo_model::{Command, Editor};
        let mut editor = Editor::new();
        editor
            .apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: Some(DVec3::Z) })
            .unwrap();
        let first = scene(editor.doc()).unwrap();
        let mut sink = RecordingSink::default();
        first.upload(&mut sink, None);
        assert_eq!(sink.upserted.len(), first.objects.len());
        assert_eq!(sink.cleared, 0);

        sink.upserted.clear();
        let unchanged = scene(editor.doc()).unwrap();
        unchanged.upload(&mut sink, Some(&first));
        assert!(sink.upserted.is_empty());
        assert_eq!(sink.materials, 1);
        assert_eq!(sink.cleared, 0);

        editor
            .apply(Command::DrawLines {
                lines: vec![[DVec3::new(0.5, 0., 0.), DVec3::new(0.5, 1., 0.)]],
                facing: Some(DVec3::Z),
            })
            .unwrap();
        let changed_geometry = scene(editor.doc()).unwrap();
        sink.upserted.clear();
        changed_geometry.upload(&mut sink, Some(&unchanged));
        assert_eq!(sink.upserted, vec![first.objects[0].key]);
        assert_eq!(sink.materials, 1);

        let mut removed = unchanged;
        removed.objects.clear();
        sink.removed.clear();
        sink.upserted.clear();
        removed.upload(&mut sink, Some(&first));
        assert_eq!(sink.removed, first.objects.iter().map(|object| object.key).collect::<Vec<_>>());
        assert!(sink.upserted.is_empty());
        assert_eq!(sink.cleared, 0);
    }

    #[test]
    fn cached_source_meshes_reuse_unchanged_component_definitions() {
        use rysmo_mesh::Element;
        use rysmo_model::{Command, Editor};

        let mut editor = Editor::new();
        editor
            .apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: Some(DVec3::Z) })
            .unwrap();
        let face = editor.mesh().faces().next().unwrap().0;
        editor
            .apply(Command::MakeComponent { elements: vec![Element::Face(face)], name: Some("Cached".into()) })
            .unwrap();

        let mut cache = SceneCache::default();
        let initial = scene_with_context_cached(editor.doc(), &[], 4096, &mut cache).unwrap();
        assert_eq!(cache.source_counts(), (0, 2));

        let mut revised = editor.doc().clone();
        Arc::make_mut(&mut revised.root).name.push_str(" changed");
        let next = scene_with_context_cached(&revised, &[], 4096, &mut cache).unwrap();
        assert_eq!(cache.source_counts(), (1, 3));
        assert_eq!(initial.triangles, next.triangles);
        assert_eq!(
            initial.objects.iter().map(|o| o.key).collect::<Vec<_>>(),
            next.objects.iter().map(|o| o.key).collect::<Vec<_>>()
        );
    }

    #[test]
    fn geometry_edits_reuse_decoded_textures() {
        let mut doc = rysmo_io::load(include_str!("../../../testdata/export-fbx-components.rysmo")).unwrap();
        doc.style.faces = FaceStyle::Textured;
        let mut cache = SceneCache::default();
        let before = scene_with_context_cached(&doc, &[], 4096, &mut cache).unwrap();
        Arc::make_mut(&mut doc.root).name.push_str(" changed");
        let after = scene_with_context_cached(&doc, &[], 4096, &mut cache).unwrap();
        assert!(!before.materials.is_empty());
        for (before, after) in before.materials.iter().zip(&after.materials) {
            assert!(Arc::ptr_eq(&before.pixels().unwrap(), &after.pixels().unwrap()));
        }
        for material in doc.materials.values_mut() {
            material.color[0] = 0.25;
        }
        let repainted = scene_with_context_cached(&doc, &[], 4096, &mut cache).unwrap();
        assert!(!Arc::ptr_eq(&before.materials[0].pixels().unwrap(), &repainted.materials[0].pixels().unwrap()));
    }

    #[test]
    fn changed_paint_refreshes_materials_and_object_slots() {
        let mut doc = rysmo_io::load(include_str!("../../../testdata/export-materials.rysmo")).unwrap();
        let before = scene(&doc).unwrap();
        for material in doc.materials.values_mut() {
            material.color[0] = (material.color[0] + 0.1).min(1.0);
        }
        let changed = scene(&doc).unwrap();

        let mut sink = RecordingSink::default();
        changed.upload(&mut sink, Some(&before));
        assert_eq!(sink.materials, 1);
        assert_eq!(sink.upserted.len(), changed.objects.len());
        assert!(sink.upserted.iter().all(|key| changed.objects.iter().any(|object| object.key == *key)));
        assert_eq!(sink.cleared, 0);
    }

    #[test]
    fn texture_limit_resizes_display_copy_without_changing_document_images() {
        let mut doc = rysmo_io::load(include_str!("../../../testdata/export-materials.rysmo")).unwrap();
        let source_images = doc.images.clone();
        doc.style.texture_limit = 1;
        let converted = scene(&doc).unwrap();
        assert!(!converted.materials.is_empty());
        assert!(converted.materials.iter().all(|material| material.size().0 <= 1 && material.size().1 <= 1));
        assert_eq!(doc.images, source_images);

        doc.style.texture_limit = 0;
        let device_limited = scene_with_max_texture_size(&doc, 1).unwrap();
        assert!(device_limited.materials.iter().all(|material| material.size().0 <= 1 && material.size().1 <= 1));
    }

    #[test]
    fn construction_guides_are_converted_only_when_visible() {
        use rysmo_model::{Command, Editor};
        let mut editor = Editor::new();
        editor.apply(Command::AddGuideLine { origin: DVec3::ZERO, dir: DVec3::X }).unwrap();
        editor.apply(Command::AddGuidePoint { point: DVec3::Y }).unwrap();
        let visible = scene(editor.doc()).unwrap();
        assert_eq!(visible.guides.len(), 2);
        assert!(matches!(visible.guides[0].geometry, GuideGeometry::Line { .. }));
        assert!(matches!(visible.guides[1].geometry, GuideGeometry::Point { .. }));

        let mut hidden = editor.doc().clone();
        hidden.style.show_guides = false;
        assert!(scene(&hidden).unwrap().guides.is_empty());
    }
    #[test]
    fn parallel_perspective_roll_and_pole_views_match_pick_projection() {
        use rysmo_math::{DVec2, StandardView};
        let size = DVec2::new(1200., 800.);
        for parallel in [false, true] {
            for standard in [StandardView::Top, StandardView::Bottom, StandardView::Front, StandardView::Iso] {
                for roll in [0., 0.73] {
                    let mut source = OrbitCamera { parallel, roll, ..Default::default() };
                    source.set_standard_view(standard);
                    source.roll = roll;
                    let target = camera(&source);
                    let view = source.view(size);
                    for point in [source.target, source.target + DVec3::new(0.2, 0.4, 0.1)] {
                        let expected = view.project(point).unwrap();
                        let actual = target.project(vector(point * UNITS_PER_METRE), size.x, size.y).unwrap();
                        assert!((actual.x() - expected.x).abs() < 1e-6, "{parallel} {standard:?} {roll}");
                        assert!((actual.y() - expected.y).abs() < 1e-6);
                        let ray = target.ray_through(actual.x(), actual.y(), size.x, size.y);
                        let offset = vector(point * UNITS_PER_METRE) - ray.origin;
                        let cross = rysmo_renderer::math::vec::cross(offset, ray.direction);
                        assert!(rysmo_renderer::math::vec::length(cross) < 1e-6);
                        let matrix = rysmo_renderer::view_projection(&target, size.x as u32, size.y as u32);
                        let world = vector(point * UNITS_PER_METRE);
                        let clip = matrix * rysmo_renderer::math::vec::Vec4d::new(world.x(), world.y(), world.z(), 1.);
                        assert!(((clip.x() / clip.w() + 1.) * size.x * 0.5 - expected.x).abs() < 1e-6);
                        assert!(((1. - clip.y() / clip.w()) * size.y * 0.5 - expected.y).abs() < 1e-6);
                    }
                }
            }
        }
    }
    #[test]
    fn material_scene_keeps_native_document_and_world_scale() {
        let doc = rysmo_io::load(include_str!("../../../testdata/export-materials.rysmo")).unwrap();
        let before = doc.clone();
        let s = scene(&doc).unwrap();
        assert_eq!(s.triangles, 8);
        assert_eq!(s.materials.len(), 2);
        assert_eq!(doc, before);
        let max = s
            .objects
            .iter()
            .flat_map(|o| o.triangles.iter())
            .flat_map(|t| t.positions)
            .map(|p| p.x())
            .fold(f64::NEG_INFINITY, f64::max);
        assert!((max - 3. * UNITS_PER_METRE).abs() < 1e-9);
    }
    #[test]
    fn back_side_paint_and_color_transparency_match_the_shared_editor() {
        let mut doc = rysmo_io::load(include_str!("../../../testdata/export-materials.rysmo")).unwrap();
        let first = doc.root.mesh.faces().next().unwrap().0;
        doc.root_mut().mesh.face_mut(first).unwrap().back_material = Some(MaterialId(1001));
        doc.materials.get_mut(&MaterialId(1000)).unwrap().pbr.alpha_cutoff = Some(0.5);

        let scene = scene(&doc).unwrap();
        let front_and_back: Vec<_> = scene
            .objects
            .iter()
            .flat_map(|object| object.triangles.iter())
            .filter(|triangle| triangle.positions.iter().all(|point| point.x() <= UNITS_PER_METRE + 1e-6))
            .collect();
        assert_eq!(front_and_back.len(), 4);
        assert!(front_and_back.iter().any(|triangle| triangle.normal.z() > 0.));
        assert!(front_and_back.iter().any(|triangle| triangle.normal.z() < 0.));
        let names: BTreeSet<_> = front_and_back
            .iter()
            .filter_map(|triangle| triangle.material.map(|index| scene.materials[index].name.as_str()))
            .collect();
        assert_eq!(names, BTreeSet::from(["Red half opacity", "Green"]));
        assert_eq!(scene.materials[0].alpha(), Alpha::Blended);
    }
    #[test]
    fn glowing_paint_produces_emissive_surface_and_point_light() {
        let mut doc = rysmo_io::load(include_str!("../../../testdata/export-materials.rysmo")).unwrap();
        doc.style.faces = FaceStyle::Shaded;
        doc.style.lighting = Lighting::Sun;
        doc.materials.get_mut(&MaterialId(1000)).unwrap().glow = 10.;

        let scene = scene(&doc).unwrap();
        assert_eq!(scene.lights.len(), 1);
        let light = scene.lights[0];
        assert!((light.position.x() - 16.).abs() < 1e-6);
        assert!((light.position.y() - 16.).abs() < 1e-6);
        assert!(light.color[0] > 0. && light.color[1] == 0. && light.color[2] == 0.);
        assert!(!light.shadows, "daylight point lights reuse the sun's shadows");
        let emissive = scene
            .materials
            .iter()
            .filter_map(|material| material.model_pbr.as_ref())
            .find(|pbr| pbr.emissive_factor[0] > 0.)
            .expect("glowing faces use an emissive render material");
        assert_eq!(emissive.emissive_factor, [10., 0., 0.]);
    }
    #[test]
    fn monochrome_scene_does_not_convert_or_upload_materials() {
        let mut doc = rysmo_io::load(include_str!("../../../testdata/export-materials.rysmo")).unwrap();
        doc.style.faces = rysmo_model::FaceStyle::Monochrome;
        let scene = scene(&doc).unwrap();
        assert!(scene.materials.is_empty());
        assert!(
            scene.objects.iter().flat_map(|object| object.triangles.iter()).all(|triangle| triangle.material.is_none())
        );
    }
    #[test]
    fn shaded_and_xray_styles_follow_their_face_material_rules() {
        let mut shaded = rysmo_io::load(include_str!("../../../testdata/export-fbx-components.rysmo")).unwrap();
        shaded.style.faces = FaceStyle::Shaded;
        let shaded_scene = scene(&shaded).unwrap();
        assert_eq!(shaded_scene.materials.len(), 1);
        assert_eq!(shaded_scene.materials[0].size(), (1, 1));
        assert!(
            shaded_scene
                .objects
                .iter()
                .flat_map(|object| object.triangles.iter())
                .all(|triangle| triangle.material.is_some())
        );

        let mut xray = rysmo_io::load(include_str!("../../../testdata/export-materials.rysmo")).unwrap();
        xray.style.faces = FaceStyle::XRay;
        let xray_scene = scene(&xray).unwrap();
        assert!(xray_scene.materials.is_empty());
        // The shader applies the X-ray opacity from the render settings.
        assert!(
            xray_scene
                .objects
                .iter()
                .flat_map(|object| object.triangles.iter())
                .all(|triangle| triangle.material.is_none() && triangle.alpha == 1.)
        );
    }
    #[test]
    fn hidden_geometry_is_faintly_rendered_only_when_enabled() {
        use rysmo_mesh::Element;
        use rysmo_model::{Command, Editor};

        let mut editor = Editor::new();
        editor
            .apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: Some(DVec3::Z) })
            .unwrap();
        let face = editor.mesh().faces().next().unwrap().0;
        let edge = editor.mesh().edges().next().unwrap().0;
        editor
            .apply(Command::SetGeometryHidden {
                elements: vec![Element::Face(face), Element::Edge(edge)],
                hidden: true,
            })
            .unwrap();

        let hidden_scene = scene(editor.doc()).unwrap();
        assert!(hidden_scene.objects.is_empty());
        assert!(hidden_scene.ghost_edges.is_empty());

        let mut document = editor.doc().clone();
        document.style.show_hidden_geometry = true;
        let visible_scene = scene(&document).unwrap();
        let triangles: Vec<_> = visible_scene.objects.iter().flat_map(|object| object.triangles.iter()).collect();
        assert!(!triangles.is_empty());
        assert!(triangles.iter().all(|triangle| triangle.alpha == 0.12));
        assert!(!visible_scene.ghost_edges.is_empty());
    }
    #[test]
    fn wireframe_uses_topology_edges_without_triangle_diagonals() {
        use rysmo_model::{Command, Editor};

        let mut editor = Editor::new();
        editor
            .apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: Some(DVec3::Z) })
            .unwrap();
        let mut document = editor.doc().clone();
        document.style.faces = FaceStyle::Wireframe;

        let scene = scene(&document).unwrap();
        assert_eq!(scene.triangles, 0);
        assert!(scene.objects.is_empty());
        assert!(scene.materials.is_empty());
        assert_eq!(scene.edges.len(), 8);
    }
    #[test]
    fn disabled_edge_overlays_skip_mesh_edge_conversion_but_keep_hidden_ghosts() {
        use rysmo_mesh::Element;
        use rysmo_model::{Command, Editor};

        let mut editor = Editor::new();
        editor
            .apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: Some(DVec3::Z) })
            .unwrap();
        let hidden_edge = editor.mesh().edges().next().unwrap().0;
        let mut document = editor.doc().clone();
        document.style.edges = false;
        document.style.profiles = false;

        let plain = scene(&document).unwrap();
        assert!(plain.triangles > 0);
        assert!(plain.edges.is_empty());
        assert!(plain.faded_edges.is_empty());
        assert!(plain.ghost_edges.is_empty());
        assert!(plain.profiles.is_empty());

        editor.apply(Command::SetGeometryHidden { elements: vec![Element::Edge(hidden_edge)], hidden: true }).unwrap();
        let mut hidden = editor.doc().clone();
        hidden.style.edges = false;
        hidden.style.profiles = false;
        hidden.style.show_hidden_geometry = true;
        let visible = scene(&hidden).unwrap();
        assert!(visible.edges.is_empty());
        assert_eq!(visible.ghost_edges.len(), 2);
    }
    #[test]
    fn section_cut_clips_faces_and_edges_in_the_adapter() {
        use rysmo_model::{Command, Editor};
        let mut editor = Editor::new();
        editor
            .apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: Some(DVec3::Z) })
            .unwrap();
        editor
            .apply(Command::AddSection {
                plane: rysmo_model::sections::SectionPlane {
                    name: "Half cut".into(),
                    origin: DVec3::new(0.5, 0., 0.),
                    normal: DVec3::X,
                },
            })
            .unwrap();
        let scene = scene(editor.doc()).unwrap();
        let triangles: Vec<_> = scene.objects.iter().flat_map(|object| object.triangles.iter()).collect();
        assert!(!triangles.is_empty());
        assert!(
            triangles.iter().flat_map(|triangle| triangle.positions).all(|p| p.x() <= 0.5 * UNITS_PER_METRE + 1e-6)
        );
        assert!(!scene.section_edges.is_empty());
        assert_eq!(scene.section_plane_glyphs.len(), 1);
        assert!(scene.section_plane_glyphs[0].active);
        assert!(scene.section_plane_glyphs[0].top_level);
        assert_eq!(scene.section_plane_glyphs[0].segments.len(), 5);

        let mut wireframe = editor.doc().clone();
        wireframe.style.faces = FaceStyle::Wireframe;
        let wireframe_scene = super::scene(&wireframe).unwrap();
        assert_eq!(wireframe_scene.triangles, 0);
        assert!(!wireframe_scene.section_edges.is_empty());
    }

    #[test]
    fn active_edit_context_fades_other_occurrences_and_profiles() {
        use rysmo_mesh::Element;
        use rysmo_model::{Command, Editor};
        let mut editor = Editor::new();
        editor
            .apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: Some(DVec3::Z) })
            .unwrap();
        let face = editor.mesh().faces().next().unwrap().0;
        editor
            .apply(Command::DrawRectangle {
                corner: DVec3::new(2., 0., 0.),
                u: DVec3::X,
                v: DVec3::Y,
                facing: Some(DVec3::Z),
            })
            .unwrap();
        let instance = editor
            .apply(Command::MakeComponent { elements: vec![Element::Face(face)], name: Some("Panel".into()) })
            .unwrap()
            .created
            .into_iter()
            .find_map(|element| match element {
                Element::Instance(id) => Some(id),
                _ => None,
            })
            .unwrap();
        editor.enter(instance).unwrap();

        let mut document = editor.doc().clone();
        document.style.profiles = true;
        let scene = scene_with_context_and_max_texture_size(&document, editor.context(), 4096).unwrap();
        assert!(scene.faded_edges.iter().any(|(_, color)| *color == [0.55, 0.58, 0.62, 1.]));
        assert!(scene.edges.iter().any(|(_, color)| *color == [0.08, 0.09, 0.11, 1.]));
        assert!(scene.profiles.iter().any(|profile| !profile.in_context));
        assert!(scene.profiles.iter().any(|profile| profile.in_context));
    }

    #[test]
    fn by_axis_edge_colours_match_local_model_axes() {
        use rysmo_model::{Command, EdgeColor, Editor};
        let mut editor = Editor::new();
        editor
            .apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: Some(DVec3::Z) })
            .unwrap();
        let mut document = editor.doc().clone();
        document.style.edge_color = EdgeColor::ByAxis;
        document.style.profiles = true;
        let scene = scene(&document).unwrap();
        assert!(scene.edges.iter().any(|(_, color)| *color == [0.85, 0.1, 0.1, 1.]));
        assert!(scene.edges.iter().any(|(_, color)| *color == [0.1, 0.6, 0.1, 1.]));
        assert!(scene.profiles.iter().any(|profile| profile.color == [0.85, 0.1, 0.1, 1.]));
        assert!(scene.profiles.iter().any(|profile| profile.color == [0.1, 0.6, 0.1, 1.]));
    }
    #[test]
    fn by_material_edge_colours_match_explicit_edge_paint() {
        use rysmo_mesh::Element;
        use rysmo_model::{Command, EdgeColor, Editor};

        let mut editor = Editor::new();
        editor
            .apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: Some(DVec3::Z) })
            .unwrap();
        let edge = editor.mesh().edges().next().unwrap().0;
        let material = editor
            .apply(Command::AddMaterial { name: "Blue edge".into(), color: [0., 0., 1., 1.], texture: None })
            .unwrap()
            .material;
        editor.apply(Command::PaintElements { elements: vec![Element::Edge(edge)], material, back: false }).unwrap();

        let mut document = editor.doc().clone();
        document.style.edge_color = EdgeColor::ByMaterial;
        let scene = scene(&document).unwrap();

        assert!(scene.edges.iter().any(|(_, color)| *color == [0., 0., 1., 1.]));
        assert!(scene.edges.iter().any(|(_, color)| *color == [0.08, 0.09, 0.11, 1.]));
    }
    #[test]
    fn camera_projection_matches_rysmo_perspective() {
        let source = OrbitCamera::default();
        let target = camera(&source);
        for point in [DVec3::ZERO, DVec3::X, DVec3::Z] {
            let a = source.view(rysmo_math::DVec2::new(800., 600.)).project(point).unwrap();
            let b = target.project(vector(point * UNITS_PER_METRE), 800., 600.).unwrap();
            assert!((a.x - b.x()).abs() < 1e-7 && (a.y - b.y()).abs() < 1e-7);
        }
    }
    #[test]
    fn nested_mirrored_components_and_transparent_tinted_texture_convert_without_mutation() {
        let doc = rysmo_io::load(include_str!("../../../testdata/export-fbx-components.rysmo")).unwrap();
        let before = doc.clone();
        let scene = scene(&doc).unwrap();
        assert_eq!(scene.objects.len(), 3);
        assert_eq!(scene.triangles, 72);
        assert_eq!(scene.materials.len(), 1);
        assert_eq!(scene.materials[0].alpha(), Alpha::Blended);
        for object in &scene.objects {
            for t in object.triangles.iter() {
                let p = t.positions.map(|p| DVec3::from_array(p.v));
                let normal = DVec3::from_array(t.normal.v);
                assert_ne!((p[1] - p[0]).cross(p[2] - p[0]).dot(normal), 0.);
                if t.painted {
                    // The renderer contract stores surface tint in linear color space.
                    assert_eq!(t.color, [0.21586053, 0.051269468, 1.]);
                    assert_eq!(t.alpha, 0.4);
                }
            }
        }
        assert_eq!(doc, before);
    }
}
