//! Frontend-independent scene and render settings.
use crate::math::vec::{Vec2f, Vec3d};
pub mod camera3d;
pub mod color;
pub mod environment;
pub mod matcap;
pub mod probes;
pub mod section;
pub mod surface_grid;

pub const SKIP_PREVIEW_MATERIAL: usize = usize::MAX;
/// One triangle of the scene's surface, as the frontend hands it to [`crate::SceneSink::upsert`].
///
/// Supplied by the host; no document or editor types are required.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Triangle {
    /// The triangle's three corners, wound clockwise as seen from outside.
    pub positions: [Vec3d; 3],
    /// The outward normal of the face this triangle is part of.
    pub normal: Vec3d,
    /// Supplied model normals, when shading varies across the triangle.
    pub corner_normals: Option<[Vec3d; 3]>,
    /// Where each corner falls on the material, in texels.
    ///
    /// Texels rather than a 0-to-1 range, because that is what the face's UV coordinate
    /// system produces and what the `.map` file's offsets and scales are expressed in. The
    /// renderer divides by the material's size, which is the only place the size is known.
    pub uv: [Vec2f; 3],
    /// Which material the face wears, as an index into the document's collection.
    ///
    /// `None` for a face whose material the collection does not have, which is the normal
    /// state of a map opened without its materials.
    pub material: Option<usize>,
    /// A linear-light colour per corner, for a surface whose colour is not the same all over.
    ///
    /// `None` for everything but a face wearing a gradient, which is the one thing that
    /// cannot be said with a single colour.
    pub corner_colors: Option<[[f32; 3]; 3]>,
    /// The linear-light colour the surface is drawn in, before any material.
    ///
    /// Brushes are a neutral grey so the material does the talking; an entity drawn as a
    /// box is the colour its class was given, which is what tells one from another; an
    /// entity drawn as its model is white, so its own skin is what shows.
    pub color: [f32; 3],
    /// How opaque the surface is, 0 clear to 1 solid. Below 1 for a face painted a
    /// see-through colour; the material's own alpha channel is handled separately.
    pub alpha: f32,
    /// Optional per-face PBR settings; absent uses renderer defaults.
    pub surface_material: Option<crate::material::SurfaceMaterial>,
    /// Whether the surface is on a locked layer, and so cannot be edited.
    ///
    /// Drawn tinted towards the settings' `locked_face_color`, so what a drag will not
    /// touch looks different from what it will.
    pub locked: bool,
    /// Whether the brush it belongs to is selected.
    pub selected: bool,
    /// Drawn in its own paint, so never tinted as selected however its object is: what
    /// lets a retained renderer keep that per vertex rather than per selection.
    pub painted: bool,
}

/// Screen-space depth of field, in camera-space map units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DepthOfField {
    /// Distance along the camera forward axis to the sharp plane.
    pub focus_distance: f32,
    /// Full depth interval around the focus plane kept sharp.
    pub focus_range: f32,
    /// Maximum blur radius in pixels at 1080 pixels image height.
    pub radius: f32,
}

/// Camera effects applied to display output after scene-linear accumulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LensEffects {
    /// Corner darkening strength.
    pub vignette: f32,
    /// Width of the radial falloff.
    pub vignette_softness: f32,
    /// Display noise strength.
    pub grain: f32,
    /// Grain cell size in output pixels.
    pub grain_size: f32,
    /// Radial separation of the red and blue channels.
    pub chromatic_aberration: f32,
}

impl Default for LensEffects {
    fn default() -> Self {
        Self { vignette: 0.0, vignette_softness: 0.65, grain: 0.0, grain_size: 1.0, chromatic_aberration: 0.0 }
    }
}

/// Everything the renderer draws by that a person can set: colours, the sun, the
/// shadow, occlusion, bloom and reflection knobs. The frontend fills it -- the desktop
/// reads its preference store -- and hands it over with [`crate::ViewParams::settings`];
/// this crate knows nothing of where the values come from (docs/android.md, steps 2
/// and 3).
#[derive(Debug, Clone, PartialEq)]
pub struct RenderSettings {
    /// Optional world-space grid on editor surfaces.
    pub surface_grid: surface_grid::SurfaceGrid,
    /// Optional camera-relative material capture for the working viewport.
    pub matcap: matcap::MatCap,
    /// Temporary viewport clipping plane. Zero disables it.
    pub section_plane: [f32; 4],
    /// Optional squared-distance atmospheric haze. Distance is in renderer world units;
    /// colour is scene-linear RGB and zero distance disables fog.
    pub fog: [f32; 4],
    /// Baked local reflection and diffuse-light volumes.
    pub probes: Option<std::sync::Arc<probes::Lighting>>,
    /// Display grading, independent of scene-linear image output.
    pub color_grading: color::ColorGrading,
    /// Face opacity used by the X-ray viewport mode.
    pub xray_opacity: f32,
    /// Display effects for the render camera.
    pub lens_effects: LensEffects,
    /// Output frame index, independent of the accumulation sample.
    pub lens_frame: u32,
    /// Directional visibility and geometric horizon rejection for environment light.
    pub indirect_occlusion: bool,
    /// Optional scene-linear equirectangular environment, shared by lighting and sky.
    pub environment: Option<environment::Environment>,
    /// Optional depth-aware blur for render cameras.
    pub depth_of_field: Option<DepthOfField>,
    /// Texture filtering anisotropy, clamped to the WebGPU range 1–16.
    pub texture_anisotropy: u16,
    /// Width in physical pixels of section-cut and section-plane overlay lines.
    pub section_width: f32,
    /// Widths in physical viewport pixels for editor overlay line classes.
    pub edge_width: f32,
    pub faded_edge_width: f32,
    pub profile_width: f32,
    pub selected_width: f32,
    pub guide_width: f32,
    pub preview_width: f32,
    pub dashed_width: f32,
    pub axis_width: f32,
    /// Draw the world axes at the origin.
    pub show_axes: bool,
    /// What the view clears to.
    pub background_color: [f32; 3],
    /// Leave the environment/background transparent for compositing over a host image.
    pub transparent_background: bool,
    /// Draw the procedural environment behind geometry in shaded renders.
    pub procedural_sky: bool,
    /// The X axis line.
    pub x_axis_color: [f32; 3],
    /// The Y axis line.
    pub y_axis_color: [f32; 3],
    /// The Z axis line.
    pub z_axis_color: [f32; 3],
    /// The tint a selected face is pulled towards.
    pub selected_face_color: [f32; 3],
    /// The tint a locked face is pulled towards.
    pub locked_face_color: [f32; 3],
    /// How large a tool handle is picked and drawn, in pixels of radius.
    pub handle_radius: f32,
    /// Physically based shading, or flat face colour with a little light.
    pub realistic_shading: bool,
    /// A shadowed sun.
    pub shadows: bool,
    /// The shadow map's side, in texels; rounded to a power of two.
    pub shadow_map_size: u32,
    /// How far a surface is pushed off its own shadow.
    pub shadow_bias: f32,
    /// How wide the shadow taps spread.
    pub shadow_softness: f32,
    /// Short screen-space shadows where surfaces meet.
    pub contact_shadows: bool,
    /// How far a contact shadow reaches, in map units.
    pub contact_shadow_distance: f32,
    /// How many steps a contact-shadow ray takes.
    pub contact_shadow_samples: f32,
    /// Screen-space ambient occlusion.
    pub ambient_occlusion: bool,
    /// How far occlusion looks around a point, in map units.
    pub ao_radius: f32,
    /// How dark the occlusion goes.
    pub ao_strength: f32,
    /// Emphasize convex and concave edges in the editor's shaded view.
    pub cavity: bool,
    /// Radius of the screen-space cavity gather, in pixels.
    pub cavity_radius: f32,
    /// Brightening of outward edges.
    pub cavity_ridge: f32,
    /// Darkening of inward corners.
    pub cavity_valley: f32,
    /// Screen-space reflections.
    pub reflections: bool,
    /// How far a reflection ray marches, in map units.
    pub reflection_distance: f32,
    /// How many steps that march takes.
    pub reflection_samples: f32,
    /// How strong the reflections mix in.
    pub reflection_strength: f32,
    /// Glow around what shades brighter than the threshold.
    pub bloom: bool,
    /// The brightness a surface blooms past.
    pub bloom_threshold: f32,
    /// How strong the bloom mixes in.
    pub bloom_intensity: f32,
    /// Refine a still view over several frames.
    pub accumulate: bool,
    /// How many frames the refinement runs.
    pub accumulation_samples: u32,
    /// FXAA over the finished picture when temporal antialiasing is off.
    pub antialiasing: bool,
    /// Reprojected temporal antialiasing while the view moves.
    pub temporal_antialiasing: bool,
    /// Four-sample multisampling on the forward scene pass.
    pub msaa: bool,
    /// The tone-mapping exposure.
    pub exposure: f32,
    /// The sky overhead.
    pub sky_color: [f32; 3],
    /// The sky at the horizon.
    pub horizon_color: [f32; 3],
    /// The sky below the horizon.
    pub ground_color: [f32; 3],
    /// Draw the infinite ground plane in the background pass.
    pub show_ground: bool,
    /// Render a single-scattering planetary sky instead of the painted gradient.
    pub atmosphere: bool,
    /// How high the sun stands, in degrees.
    pub sun_elevation: f32,
    /// Which way the sun stands, in degrees.
    pub sun_azimuth: f32,
    /// The sun's light.
    pub sun_color: [f32; 3],
    /// How strong that light is.
    pub sun_intensity: f32,
    /// How strong the ambient (sky) light is.
    pub ambient_intensity: f32,
    /// Roughness for a surface with no material saying otherwise.
    pub default_roughness: f32,
    /// Metalness for the same.
    pub default_metalness: f32,
}

/// A point entity's sprite: where it is, how big to draw it, and which material holds its
/// picture.
#[derive(Debug, Clone, Copy, PartialEq)]

pub struct SpriteInstance {
    /// The entity's origin.
    pub position: Vec3d,
    /// Half the quad's width and height in world units.
    pub half_width: f32,
    /// ..
    pub half_height: f32,
    /// The material index the sprite's RGBA was loaded into.
    pub material: usize,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            surface_grid: Default::default(),
            matcap: matcap::MatCap::Off,
            section_plane: [0.; 4],
            fog: [0.; 4],
            probes: None,
            color_grading: Default::default(),
            xray_opacity: 0.5,
            lens_effects: Default::default(),
            lens_frame: 0,
            indirect_occlusion: true,
            environment: None,
            depth_of_field: None,
            texture_anisotropy: 16,
            section_width: 3.4,
            edge_width: 1.6,
            faded_edge_width: 1.2,
            profile_width: 3.4,
            selected_width: 3.,
            guide_width: 1.2,
            preview_width: 2.4,
            dashed_width: 1.6,
            axis_width: 1.4,
            show_axes: true,
            background_color: [0.15, 0.17, 0.2],
            transparent_background: false,
            procedural_sky: true,
            x_axis_color: [0.85, 0.25, 0.25],
            y_axis_color: [0.3, 0.7, 0.35],
            z_axis_color: [0.3, 0.5, 0.9],
            selected_face_color: [0.2, 0.5, 1.],
            locked_face_color: [0.6, 0.6, 0.65],
            handle_radius: 4.,
            realistic_shading: true,
            shadows: true,
            shadow_map_size: 1024,
            shadow_bias: 0.002,
            shadow_softness: 1.5,
            contact_shadows: false,
            contact_shadow_distance: 16.,
            contact_shadow_samples: 12.,
            ambient_occlusion: true,
            ao_radius: 16.,
            ao_strength: 1.,
            cavity: false,
            cavity_radius: 1.5,
            cavity_ridge: 0.5,
            cavity_valley: 0.5,
            reflections: false,
            reflection_distance: 512.,
            reflection_samples: 32.,
            reflection_strength: 0.5,
            bloom: false,
            bloom_threshold: 1.,
            bloom_intensity: 0.1,
            accumulate: true,
            accumulation_samples: 16,
            antialiasing: true,
            temporal_antialiasing: true,
            msaa: false,
            exposure: 1.,
            sky_color: [0.4, 0.55, 0.8],
            horizon_color: [0.7, 0.75, 0.8],
            ground_color: [0.2, 0.2, 0.22],
            show_ground: false,
            atmosphere: false,
            sun_elevation: 45.,
            sun_azimuth: 135.,
            sun_color: [1., 0.95, 0.85],
            sun_intensity: 2.,
            ambient_intensity: 0.7,
            default_roughness: 0.65,
            default_metalness: 0.,
        }
    }
}
