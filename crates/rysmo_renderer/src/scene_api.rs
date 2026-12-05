//! Incremental scene updates supplied by the host, without an editor dependency.
use crate::types::Triangle;
/// Names an object across syncs: a host-assigned id, with a disambiguator in the high bits for
/// the rare node whose triangles come in more than one run.
pub type ObjectKey = u64;

/// The per-object state a renderer keeps outside the geometry, so changing it does not
/// re-send any vertices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ObjectState {
    /// The whole object is selected (a face selection is carried per triangle instead).
    pub selected: bool,
    /// On a locked layer.
    pub locked: bool,
    /// Not drawn, though kept.
    pub hidden: bool,
    /// Drawn but casts no shadow: an editor-only symbol such as a light's bulb, which
    /// would otherwise shadow the very light it stands for.
    pub shadowless: bool,
}

/// Renderer units per metre, which light entities' ranges (in engine units) are converted
/// with; the export's default scale.
pub const UNITS_PER_METRE: f64 = 32.0;

/// A point or spot light from a light entity, in renderer units and linear light; see
/// [`SceneLight`] for how entity keys map onto it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneLight {
    /// The entity's node id: names the light across syncs, so a renderer can keep what it
    /// cached for it (a shadow map).
    pub id: u64,
    /// Where it is.
    pub position: crate::math::vec::Vec3d,
    /// Linear colour times energy (times pi, as engines scale light energy).
    pub color: [f32; 3],
    /// How far it reaches, in renderer units: nothing is lit beyond.
    pub range: f32,
    /// The exponent of the falloff with distance in metres (Godot's attenuation): 1 by
    /// default, 2 the physical inverse square; windowed to zero at `range`.
    pub decay: f32,
    /// For a spot light: the way it points (unit), the cosine of the cone's half-angle,
    /// and how sharply it fades towards the rim (Godot's angle attenuation).
    pub spot: Option<([f32; 3], f32, f32)>,
    /// Whether it casts shadows.
    pub shadows: bool,
}

/// Bits a renderer stores per vertex, worked out from a triangle and its object's state:
/// what the object-level state cannot say on its own.
pub mod triangle_flags {
    /// The triangle is tinted as selected although its object is not: a selected face.
    pub const FACE_SELECTED: u32 = 1;
    /// The triangle is not tinted although its object is selected: a painted face, whose
    /// colour is the point.
    pub const NO_TINT: u32 = 2;
    /// The skip material's hatching.
    pub const SKIP: u32 = 4;
}

/// The per-vertex flags of `triangle` in an object whose state says `selected`.
///
/// A painted face carries `NO_TINT` whatever the object's state (it only matters while
/// the object is selected), so selecting a painted brush changes its state, not its
/// vertices.
pub fn flags_of(triangle: &Triangle, selected: bool) -> u32 {
    let mut flags = 0;
    if triangle.selected && !selected {
        flags |= triangle_flags::FACE_SELECTED;
    }
    if triangle.painted || (selected && !triangle.selected) {
        flags |= triangle_flags::NO_TINT;
    }
    if triangle.material == Some(crate::types::SKIP_PREVIEW_MATERIAL) {
        flags |= triangle_flags::SKIP;
    }
    flags
}

/// Where a retained renderer hears about changes. Calls come in this order within one
/// sync: `set_materials`, `clear`, then any mix of `remove`, `upsert` and `set_state`,
/// then `finish`.
pub trait SceneSink {
    /// The material collection was replaced. Indices in later triangles refer to it.
    fn set_materials(&mut self, materials: &[crate::material::Material]);
    /// Drop every object: the map, the filters or the materials changed wholesale.
    fn clear(&mut self);
    /// An object is gone.
    fn remove(&mut self, key: ObjectKey);
    /// An object is new or its triangles changed. Per-vertex flags come from
    /// [`flags_of`] with `state.selected`.
    fn upsert(&mut self, key: ObjectKey, triangles: &[Triangle], state: ObjectState);
    /// Only an object's state changed.
    fn set_state(&mut self, key: ObjectKey, state: ObjectState);
    /// The point-entity sprites (camera-facing icons) to draw, replacing the last set.
    /// Sent whenever something other than the selection changed; empty while the Entity
    /// models view filter is off.
    fn set_sprites(&mut self, _sprites: &[crate::types::SpriteInstance]) {}
    /// The light entities' point and spot lights, replacing the last set. Sent with the
    /// sprites (whenever something other than the selection changed).
    fn set_lights(&mut self, _lights: &[SceneLight]) {}
    /// The sync is over: a good moment to write to the GPU.
    fn finish(&mut self) {}
}
