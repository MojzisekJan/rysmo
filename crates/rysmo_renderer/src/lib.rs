//! A retained, wgpu-based renderer for the 3D view, designed after Bevy's: the host owns
//! the device and queue, the renderer keeps a render world fed by deltas from
//! the host (see [`crate::scene_api`]), and draws through a fixed set of
//! passes into targets of its own. See the package README for integration details.
//!
//! Passes, in order (material mode; solid mode skips 1, 2, 3, 5, 7 and 9):
//! 1. image-based lighting, only when the sky or sun changed: sky cube, GGX prefilter,
//!    spherical harmonics (`ibl`);
//! 2. cascaded sun shadow maps, each cascade only when it changed (`shadows`);
//! 3. cube shadow maps of the most important shadowed light entities, each face only
//!    when it changed; the lights binned into clusters on the CPU (`lights`);
//! 4. depth + object-id + normal + motion prepass (opaque and masked; reverse-Z float
//!    depth; each surface's motion since last frame, from a moving chunk's copy of its
//!    vertices at their previous positions), kept from the last frame when only shading
//!    changed;
//! 5. GTAO (full resolution up to 2.5 megapixels), then a depth-aware denoise;
//! 6. sky where the prepass left the far plane, forward PBR (depth-equal, each pixel
//!    shaded once: sun with cascades and contact shadows, clustered light entities,
//!    image-based light), then blended surfaces; also the reflectivity for SSR;
//! 7. screen-space reflections at half resolution;
//! 8. temporal antialiasing into a history reprojected by camera and object motion,
//!    with a per-pixel depth and sample count against disocclusion (`taa`);
//! 9. mip-chain bloom;
//! 10. resolve: reflections, bloom, exposure, tone map (ACES, AgX, Khronos PBR Neutral
//!     or TonyMcMapface), sRGB, background, selection outline, dithering;
//! 11. point-entity sprites, then the overlay: guides and handles against the scene
//!     depth, then faintly through it;
//! 12. FXAA, only without the temporal filter (and a copy for an offline sample).
//!
//! Wireframe skips all but the overlay: edges straight into the output.
//!
//! Nothing is drawn when nothing changed: the host keeps the last picture (see
//! the eframe experiment) once the temporal filter has converged, and inside a frame the
//! environment and the shadow maps are cached across frames.

#![allow(clippy::too_many_arguments)]

pub mod data_texture;
pub mod material;
pub mod material_pbr;
pub mod math;
pub mod scene_api;
pub mod types;
use data_texture::GpuDataTexture;
pub use data_texture::{PackError, PackedRendererTables, RendererTableGeneration, RendererTableRanges, TableRange};
pub use material::{Alpha, Image, ImageSource, Material, NormalMap, PixelInfo, SurfaceMaterial};
pub use material_pbr::ModelPbr;
pub use scene_api::{ObjectKey, ObjectState, SceneLight, SceneSink, UNITS_PER_METRE};
pub use types::camera3d::Camera3d;
pub use types::{RenderSettings, Triangle};
pub use wgpu;
mod atmosphere;
mod cube_array;
mod frame_timer;
mod ibl;
mod lights;
pub mod present;
mod probes;
pub mod scene;
// Clippy 1.100 reports this `thread_local!` const initializer as non-const.
#[allow(clippy::missing_const_for_thread_local)]
mod shader_modules;
mod shadows;
mod taa;
mod textures;
mod timer;

use std::hash::{Hash, Hasher};
use web_time::{Duration, Instant};

use crate::math::bbox::Bbox3d;
use crate::math::mat::{Mat4x4d, invert};
use crate::math::vec::Vec3d;
use bytemuck::{Pod, Zeroable};

pub use scene::{DEFAULT_TEXTURE_BUDGET, Phase, RenderScene, TextureStats, UploadStats};

/// The format of [`Renderer::output`]: display-encoded (the sRGB curve) 8-bit RGBA.
pub const OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const ID_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;
const NORMAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
/// Each surface's motion since last frame, in world units (zero where nothing moved).
const MOTION_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Occlusion and view depth.
const AO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// What screen-space reflections may replace: specular weight and roughness.
const REFLECTIVITY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn depth_texture_usage(attach: wgpu::TextureUsages, wasm: bool, gl_compat: bool) -> wgpu::TextureUsages {
    if wasm && !gl_compat { attach | wgpu::TextureUsages::COPY_SRC } else { attach }
}
/// At most this many bloom mips.
const BLOOM_LEVELS: u32 = 6;

/// The TonyMcMapface LUT (48³, RGB9E5), from <https://github.com/h3r2tic/tony-mc-mapface>,
/// MIT or Apache-2.0; see `assets/README.md`.
const TONY_MC_MAPFACE: &[u8] = include_bytes!("../assets/tony_mc_mapface_48.rgb9e5");

/// Check the device before constructing pipelines.
pub fn check_support(adapter: &wgpu::Adapter, device: &wgpu::Device) -> Result<(), String> {
    let info = adapter.get_info();
    if let Some(reason) = backend_requirement_error(
        info.backend,
        adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::VERTEX_STORAGE),
        device.limits().max_storage_buffers_per_shader_stage,
    ) {
        Err(format!("{} Device: {} ({:?}).", reason, info.name, info.backend))
    } else {
        Ok(())
    }
}

fn backend_requirement_error(
    backend: wgpu::Backend,
    vertex_storage: bool,
    storage_buffers: u32,
) -> Option<&'static str> {
    if backend == wgpu::Backend::Gl {
        None
    } else if !vertex_storage {
        Some(
            "The Rysmo 3D renderer requires vertex-stage storage-buffer support; GL/WebGL2 devices without it cannot render scenes yet.",
        )
    } else if storage_buffers < 4 {
        Some(
            "The Rysmo 3D renderer requires at least four storage buffers per shader stage; GL/WebGL2 devices below this limit cannot render scenes yet.",
        )
    } else {
        None
    }
}

/// How the scene is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayMode {
    /// Triangle edges in one colour, no depth.
    Wireframe,
    /// White background with depth-tested topology edges and background-colored faces.
    HiddenLine,
    /// All faces are blended at the configured opacity without depth occlusion.
    XRay,
    /// Default front/back face colours, unlit or lit according to render settings.
    Monochrome,
    /// Flat: material colour with a gentle directional term, no lighting.
    Solid,
    /// Physically based, lit by the sun and the sky.
    Material,
}

/// The curve that maps HDR light to the display.
pub use crate::types::color::ToneMap as Tonemapper;

/// Lines that stay the same between frames, as pairs of ends.
#[derive(Clone, Copy)]
pub struct KeptLines<'a> {
    /// Another number for other lines, and never 0.
    pub version: u64,
    /// The ends with their colours.
    pub lines: &'a [(Vec3d, [f32; 4])],
}

/// What one frame shows.
pub struct ViewParams<'a> {
    /// The camera.
    pub camera: &'a Camera3d,
    /// The output size in device pixels.
    pub size: (u32, u32),
    /// Colours, sun, sky, exposure, and which effects are on.
    pub settings: &'a RenderSettings,
    /// Wireframe, solid or material.
    pub mode: DisplayMode,
    /// The tone map.
    pub tonemapper: Tonemapper,
    /// Tool handles.
    pub points: &'a [(Vec3d, [f32; 4])],
    /// Topology edges, as pairs, drawn only where visible against scene depth.
    pub edges: &'a [(Vec3d, [f32; 4])],
    /// More topology edges, edges outside the context, selection outlines and section
    /// lines: two drawn before `faded_edges` and two before `section_edges`. Each list is
    /// sent to the GPU once for each `version`.
    pub kept_lines: [Option<KeptLines<'a>>; 4],
    /// More preview lines, and the matrix (by columns) that puts them where they are now.
    pub moved_lines: Option<(KeptLines<'a>, [[f32; 4]; 4])>,
    /// Edges outside the context being edited.
    pub faded_edges: &'a [(Vec3d, [f32; 4])],
    /// Silhouette and border profiles.
    pub profiles: &'a [(Vec3d, [f32; 4])],
    /// Selection outlines for edges and component bounds.
    pub selected: &'a [(Vec3d, [f32; 4])],
    /// Tool preview lines.
    pub previews: &'a [(Vec3d, [f32; 4])],
    /// Dashed hidden edges and inference guides.
    pub dashed: &'a [(Vec3d, [f32; 4])],
    /// Camera, world and construction axes.
    pub axes: &'a [(Vec3d, [f32; 4])],
    /// Section-cut outlines and hatches, drawn with `settings.section_width`.
    pub section_edges: &'a [(Vec3d, [f32; 4])],
    /// Guide lines, as pairs.
    pub guides: &'a [(Vec3d, [f32; 4])],
    /// Draws the world axes across these bounds when the settings ask for axes.
    pub world_bounds: Option<&'a Bbox3d>,
    /// The width of the selection outline in pixels; 0 for none.
    pub outline_width: u32,
    /// For an offline render, which sample this is: the projection is jittered within
    /// the pixel (Halton 2, 3) and FXAA is left to the averaging. `None` for the view.
    pub sample: Option<u32>,
    /// Light entities light the scene (point and spot lights, material mode only).
    pub lights: bool,
    /// Nothing changed since the last frame: this one only refines the temporal filter's
    /// picture (see [`Renderer::converged`]). False after any change the host drew for.
    pub continuing: bool,
}

/// What the last frame did.
#[derive(Debug, Default, Clone, Copy)]
pub struct FrameStats {
    /// Draw calls issued (scene and shadow passes).
    pub draws: u32,
    /// Geometry draws into sun shadow cascades. Included in `draws`.
    pub sun_shadow_draws: u32,
    /// Geometry draws into local-light shadow cube faces. Included in `draws`.
    pub light_shadow_draws: u32,
    /// Geometry draws into the depth/normal/id prepass. Included in `draws`.
    pub prepass_draws: u32,
    /// GL geometry draws into the separate contact-shadow depth prepass. Included in `draws`.
    pub contact_prepass_draws: u32,
    /// Chunks drawn.
    pub chunks_drawn: u32,
    /// Chunks skipped by frustum culling.
    pub chunks_culled: u32,
    /// Shadow cascades drawn this frame (the others were cached).
    pub cascades_drawn: u32,
    /// Light entities in view (in the clusters).
    pub lights: u32,
    /// Cube faces of light shadows drawn this frame (the others were cached).
    pub light_faces_drawn: u32,
    /// The depth, ids, normals and ambient occlusion of the last frame were still right
    /// (only object states or shading changed), so the prepass and GTAO were skipped.
    pub prepass_cached: bool,
    /// The environment lighting was rebuilt this frame.
    pub environment_rebuilt: bool,
    /// CPU time to record and submit the frame.
    pub encode: Duration,
    /// CPU time to create or resize view-sized textures and their bind groups.
    pub target_setup: Duration,
    /// CPU time spent creating per-frame bind groups and updating renderer tables.
    pub frame_setup: Duration,
    /// CPU time to record render passes and submit the command buffer.
    pub command_recording: Duration,
}

fn can_use_msaa(
    requested: bool,
    ambient_occlusion: bool,
    temporal_accumulation: bool,
    temporal_antialiasing: bool,
    offline_sample: bool,
    web: bool,
) -> bool {
    requested && !ambient_occlusion && !temporal_accumulation && !temporal_antialiasing && !offline_sample && !web
}

#[cfg(test)]
mod backend_support_tests {
    use super::*;

    #[test]
    fn msaa_falls_back_when_post_effects_or_backend_cannot_use_it() {
        assert!(can_use_msaa(true, false, false, false, false, false));
        assert!(!can_use_msaa(true, true, false, false, false, false));
        assert!(!can_use_msaa(true, false, true, false, false, false));
        assert!(!can_use_msaa(true, false, false, true, false, false));
        assert!(!can_use_msaa(true, false, false, false, true, false));
        assert!(!can_use_msaa(true, false, false, false, false, true));
        assert!(!can_use_msaa(false, false, false, false, false, false));
    }

    #[test]
    fn actual_gl_adapter_uses_its_real_capabilities_and_shader_variant() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
            return;
        };
        if adapter.get_info().backend != wgpu::Backend::Gl {
            return;
        }
        let limits = wgpu::Limits::downlevel_webgl2_defaults();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Rysmo GL backend support test"),
            required_features: wgpu::Features::empty(),
            required_limits: limits,
            ..Default::default()
        }))
        .expect("the adapter's own limits should be requestable");
        check_support(&adapter, &device).expect("the GL shader variant must fit WebGL2's downlevel limits");
        let _renderer = Renderer::new_for_backend(&device, &queue, wgpu::Backend::Gl);
    }

    #[test]
    fn gl_backend_uses_the_storage_free_shader_path() {
        assert_eq!(backend_requirement_error(wgpu::Backend::Gl, false, 0), None);
    }

    #[test]
    fn supported_backends_require_vertex_storage_and_four_buffers() {
        assert!(backend_requirement_error(wgpu::Backend::Vulkan, false, 8).unwrap().contains("vertex-stage"));
        assert!(backend_requirement_error(wgpu::Backend::Vulkan, true, 3).unwrap().contains("four storage"));
        assert_eq!(backend_requirement_error(wgpu::Backend::Vulkan, true, 4), None);
    }

    #[test]
    fn only_webgpu_depth_targets_allow_copy_source_usage() {
        let attach = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        assert!(depth_texture_usage(attach, true, false).contains(wgpu::TextureUsages::COPY_SRC));
        assert!(!depth_texture_usage(attach, true, true).contains(wgpu::TextureUsages::COPY_SRC));
        assert!(!depth_texture_usage(attach, false, false).contains(wgpu::TextureUsages::COPY_SRC));
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniform {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    view: [[f32; 4]; 4],
    proj: [[f32; 4]; 4],
    inv_proj: [[f32; 4]; 4],
    cascades: [[[f32; 4]; 4]; 4],
    eye: [f32; 4],
    light_dir: [f32; 4],
    light_color: [f32; 4],
    sky: [f32; 4],
    horizon: [f32; 4],
    ground: [f32; 4],
    selected_color: [f32; 4],
    locked_color: [f32; 4],
    background: [f32; 4],
    wire_color: [f32; 4],
    params0: [f32; 4],
    params1: [f32; 4],
    viewport: [f32; 4],
    sun_color: [f32; 4],
    forward: [f32; 4],
    sky_right: [f32; 4],
    sky_up: [f32; 4],
    cascade_splits: [f32; 4],
    cascade_texel: [f32; 4],
    cascade_bias: [f32; 4],
    shadow: [f32; 4],
    effects: [f32; 4],
    post: [f32; 4],
    misc: [f32; 4],
    dof: [f32; 4],
    lights: [f32; 4],
    cluster: [f32; 4],
    point_shadow: [f32; 4],
    contact: [f32; 4],
    reflection: [f32; 4],
    taa: [f32; 4],
    view_proj_unjittered: [[f32; 4]; 4],
    prev_view_proj: [[f32; 4]; 4],
    ao: [f32; 4],
    environment: [f32; 4],
    grading: [f32; 4],
    white_balance: [f32; 4],
    lens_effects: [f32; 4],
    lens_fringe: [f32; 4],
    cascade_depth_range: [f32; 4],
    local_probes: [f32; 4],
    cavity: [f32; 4],
    matcap: [f32; 4],
    section_plane: [f32; 4],
    fog: [f32; 4],
    surface_grid: [f32; 4],
    table_objects: [u32; 4],
    table_materials: [u32; 4],
    table_probes: [u32; 4],
    table_lights: [u32; 4],
    table_clusters: [u32; 4],
    table_light_indices: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct OverlayLine {
    start: [f32; 3],
    end: [f32; 3],
    color: [f32; 4],
    width: f32,
}

/// How strongly a pass draws the overlay, and the matrix its lines go through.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Fade {
    alpha: [f32; 4],
    transform: [[f32; 4]; 4],
}

const UNMOVED: [[f32; 4]; 4] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct OverlayVertex {
    position: [f32; 3],
    color: [f32; 4],
}

fn overlay_line(start: Vec3d, end: Vec3d, color: [f32; 4], width: f32) -> OverlayLine {
    OverlayLine {
        start: [start.x() as f32, start.y() as f32, start.z() as f32],
        end: [end.x() as f32, end.y() as f32, end.z() as f32],
        color,
        width: if width.is_finite() { width.clamp(0.5, 100.0) } else { 1.0 },
    }
}

/// Where the lines of a frame end in the overlay's buffer.
struct OverlayCounts {
    /// The edges that are not kept.
    edges: u32,
    /// What is drawn before the section lines.
    before_section: u32,
    /// Everything that hides behind the scene.
    depth: u32,
    lines: u32,
    points: u32,
}

/// Everything sized to the view.
struct Targets {
    size: (u32, u32),
    features: TargetFeatures,
    _depth_texture: wgpu::Texture,
    depth: wgpu::TextureView,
    _depth_dummy_texture: wgpu::Texture,
    depth_dummy: wgpu::TextureView,
    /// A WebGL depth prepass target. The forward pass samples this while attaching
    /// `depth` writable; sampling an attached image is invalid on the GL backend.
    _contact_depth_texture: Option<wgpu::Texture>,
    contact_depth: Option<wgpu::TextureView>,
    /// Safari's WebGPU loses a read-only prepass depth attachment during forward
    /// rendering, so WebGPU on wasm samples a copy while attaching the original.
    depth_copy: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// In the browser, a copy of the prepass depth for the lighting to read, so the
    /// forward pass can attach the depth itself writable: Safari's WebGPU (26) loses the
    /// prepass depth in a pass that attaches it read-only, the forward pass then tests
    /// against nothing, and the view stays black.
    ids: wgpu::TextureView,
    normals: wgpu::TextureView,
    motion: wgpu::TextureView,
    hdr_texture: wgpu::Texture,
    hdr: wgpu::TextureView,
    opaque_copy: Option<(wgpu::Texture, wgpu::TextureView)>,
    reflectivity: wgpu::TextureView,
    /// Optional four-sample attachments resolved into `hdr` and `reflectivity`.
    msaa: Option<MsaaTargets>,
    /// Screen-space reflections, half resolution, and the group that draws them.
    ssr: wgpu::TextureView,
    ssr_group: wgpu::BindGroup,
    ldr: wgpu::TextureView,
    output: wgpu::Texture,
    output_view: wgpu::TextureView,
    resolve_group: wgpu::BindGroup,
    fxaa_group: wgpu::BindGroup,
    ao_raw: wgpu::TextureView,
    ao: wgpu::TextureView,
    gtao_group: wgpu::BindGroup,
    denoise_group: wgpu::BindGroup,
    /// One view per bloom mip, and per mip a group sampling it; the HDR picture's group.
    bloom_mips: Vec<wgpu::TextureView>,
    bloom_groups: Vec<wgpu::BindGroup>,
    bloom_hdr_group: wgpu::BindGroup,
    /// The temporal filter's history, made the first time it is used.
    taa: Option<taa::TaaTargets>,
    /// Bumped on every reallocation, so groups that hold these views are rebuilt.
    generation: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct TargetFeatures {
    ao: bool,
    ssr: bool,
    bloom: bool,
}

struct MsaaTargets {
    _depth_texture: wgpu::Texture,
    depth: wgpu::TextureView,
    _hdr_texture: wgpu::Texture,
    hdr: wgpu::TextureView,
    _reflectivity_texture: wgpu::Texture,
    reflectivity: wgpu::TextureView,
}

struct Pipelines {
    prepass: wgpu::RenderPipeline,
    forward: wgpu::RenderPipeline,
    /// As `forward`, writing the depth itself: for a frame without a prepass.
    forward_depth: wgpu::RenderPipeline,
    blended: wgpu::RenderPipeline,
    sky: wgpu::RenderPipeline,
    forward_msaa: wgpu::RenderPipeline,
    blended_msaa: wgpu::RenderPipeline,
    sky_msaa: wgpu::RenderPipeline,
    wire: wgpu::RenderPipeline,
    resolve: wgpu::RenderPipeline,
    fxaa: wgpu::RenderPipeline,
    lines: [wgpu::RenderPipeline; 2],
    points: [wgpu::RenderPipeline; 2],
    sprites: wgpu::RenderPipeline,
    shadow_opaque: wgpu::RenderPipeline,
    shadow_single: wgpu::RenderPipeline,
    shadow_masked: wgpu::RenderPipeline,
    shadow_colored: wgpu::RenderPipeline,
    cube_opaque: wgpu::RenderPipeline,
    cube_single: wgpu::RenderPipeline,
    cube_masked: wgpu::RenderPipeline,
    gtao: wgpu::RenderPipeline,
    denoise: wgpu::RenderPipeline,
    ssr: wgpu::RenderPipeline,
    ssr_layout: wgpu::BindGroupLayout,
    taa: wgpu::RenderPipeline,
    taa_layout: wgpu::BindGroupLayout,
    bloom_first: wgpu::RenderPipeline,
    bloom_down: wgpu::RenderPipeline,
    bloom_up: wgpu::RenderPipeline,
    resolve_layout: wgpu::BindGroupLayout,
    fxaa_layout: wgpu::BindGroupLayout,
    ao_layout: wgpu::BindGroupLayout,
    bloom_layout: wgpu::BindGroupLayout,
    lighting_layout: wgpu::BindGroupLayout,
    sky_lighting_layout: wgpu::BindGroupLayout,
    cascade_layout: wgpu::BindGroupLayout,
    /// For each pass of the overlay, and again for its moved lines.
    fade_groups: [wgpu::BindGroup; 4],
    fade_buffers: [wgpu::Buffer; 4],
    accumulate: wgpu::RenderPipeline,
    accumulated: wgpu::RenderPipeline,
    accumulate_layout: wgpu::BindGroupLayout,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameOutput {
    Display,
    HdrSample,
}

/// The running average of an offline render, at the output's size.
struct Accumulation {
    size: (u32, u32),
    /// Which [`Targets`] `from_sample` reads.
    generation: u64,
    textures: [wgpu::Texture; 2],
    views: [wgpu::TextureView; 2],
    from_average: [wgpu::BindGroup; 2],
    from_sample: [wgpu::BindGroup; 2],
    current: usize,
    samples: u32,
}

struct LightingGroups {
    key: (u64, u64, u64, bool),
    forward: wgpu::BindGroup,
    sky: wgpu::BindGroup,
}

/// The renderer: a retained scene, pipelines and per-size targets on the host's device.
pub struct Renderer {
    _shaders: std::sync::Arc<shader_modules::ShaderModules>,
    gl_compat: bool,
    accumulation_format: wgpu::TextureFormat,
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// The render world. Feed it through [`crate::scene_api::SceneSink`].
    pub scene: RenderScene,
    frame_buffer: wgpu::Buffer,
    frame_layout: wgpu::BindGroupLayout,
    frame_group: Option<((u64, u64), wgpu::BindGroup)>,
    packed_table_texture: Option<GpuDataTexture>,
    packed_tables: PackedRendererTables,
    table_ranges: RendererTableRanges,
    pipelines: Pipelines,
    targets: Option<Targets>,
    target_generation: u64,
    overlay_lines: Option<wgpu::Buffer>,
    overlay_points: Option<wgpu::Buffer>,
    /// The kept lines, with their versions and widths and how many there are. The moved
    /// ones are the last.
    overlay_kept: [Option<wgpu::Buffer>; 5],
    overlay_kept_of: [(u64, f32, u32); 5],
    overlay_moved_by: [[f32; 4]; 4],
    /// The overlay's vertices, rebuilt every frame in vectors kept across frames.
    overlay_scratch: (Vec<OverlayLine>, Vec<OverlayVertex>),
    linear_sampler: wgpu::Sampler,
    shadow_sampler: wgpu::Sampler,
    shadows: Option<shadows::Shadows>,
    /// Stands in for the shadow maps while shadows are off.
    no_shadows: wgpu::TextureView,
    no_colored_shadows: wgpu::TextureView,
    shadow_generation: u64,
    ibl: ibl::Ibl,
    atmosphere: atmosphere::MultipleScattering,
    probes: probes::Probes,
    _tony: wgpu::Texture,
    tony_view: wgpu::TextureView,
    _matcap: wgpu::Texture,
    matcap_view: wgpu::TextureView,
    /// Light entities: table, clusters, cube shadows.
    lights: lights::Lights,
    /// The forward pass's lighting group and the (target, shadow, lights) generations it
    /// is for.
    lighting_group: Option<LightingGroups>,
    timer: Option<timer::GpuTimer>,
    frame_timer: Option<frame_timer::FrameTimer>,
    profiling: bool,
    accumulation: Option<Accumulation>,
    /// The temporal filter's state across frames.
    taa: taa::TaaState,
    /// What the depth, id, normal and occlusion targets hold (see `prepass_key`).
    prepass_key: Option<u64>,
    /// The GL-only copy prepass used for contact shadows, which has its own cache.
    contact_prepass_key: Option<u64>,
    inspection_key: Option<([u32; 4], bool)>,
    /// The scene's sync epoch and geometry generation at the last frame: whether it was
    /// synced, and whether its geometry changed, since.
    rendered_epoch: u64,
    rendered_generation: u64,
    /// The base materials the last frame's visible draws used: what the next frame's
    /// streaming step asks for.
    used_materials: Vec<usize>,
    /// Whether the last frame's mode shows material textures.
    textured: bool,
    /// A texture became resident or was evicted in the last frame, so the picture is not
    /// final however converged the temporal filter is.
    textures_changed: bool,
    /// What the last frame did.
    pub stats: FrameStats,
}

fn texture_entry(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    texture_entry_dim(binding, sample_type, wgpu::TextureViewDimension::D2)
}

fn range_words(range: TableRange) -> [u32; 4] {
    [range.word_offset, range.len, range.stride_words, 0]
}

fn texture_entry_dim(
    binding: u32,
    sample_type: wgpu::TextureSampleType,
    view_dimension: wgpu::TextureViewDimension,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type, view_dimension, multisampled: false },
        count: None,
    }
}

fn sampler_entry(binding: u32, kind: wgpu::SamplerBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(kind),
        count: None,
    }
}

fn depth_state(compare: wgpu::CompareFunction, write: bool) -> Option<wgpu::DepthStencilState> {
    Some(wgpu::DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: Some(write),
        depth_compare: Some(compare),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    })
}

struct PipelineSpec<'a> {
    label: &'a str,
    layout: &'a wgpu::PipelineLayout,
    module: &'a wgpu::ShaderModule,
    vs: &'a str,
    fs: Option<&'a str>,
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    topology: wgpu::PrimitiveTopology,
    targets: &'a [Option<wgpu::ColorTargetState>],
    depth: Option<wgpu::DepthStencilState>,
}

fn pipeline(device: &wgpu::Device, spec: PipelineSpec<'_>) -> wgpu::RenderPipeline {
    pipeline_samples(device, spec, 1)
}

fn scene_cull_mode(vertex_entry: &str) -> Option<wgpu::Face> {
    match vertex_entry {
        "vs_main" | "vs_prepass" | "vs_shadow" | "vs_shadow_cube" => Some(wgpu::Face::Back),
        _ => None,
    }
}

fn pipeline_samples(device: &wgpu::Device, spec: PipelineSpec<'_>, samples: u32) -> wgpu::RenderPipeline {
    // Scene uploads contain separate front and back triangles so each side can have
    // independent paint. Cull back-facing copies here; drawing both at equal depth lets
    // draw order choose the wrong side's default colour and can flip transparent paint.
    let cull_mode = scene_cull_mode(spec.vs);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(spec.label),
        layout: Some(spec.layout),
        vertex: wgpu::VertexState {
            module: spec.module,
            entry_point: Some(spec.vs),
            compilation_options: Default::default(),
            buffers: spec.buffers,
        },
        primitive: wgpu::PrimitiveState { topology: spec.topology, cull_mode, ..Default::default() },
        depth_stencil: spec.depth,
        multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
        fragment: spec.fs.map(|fs| wgpu::FragmentState {
            module: spec.module,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: spec.targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod culling_tests {
    use super::wgpu;

    #[test]
    fn scene_mesh_passes_cull_the_opposite_side_copy_but_fullscreen_passes_do_not() {
        assert_eq!(super::scene_cull_mode("vs_main"), Some(wgpu::Face::Back));
        assert_eq!(super::scene_cull_mode("vs_prepass"), Some(wgpu::Face::Back));
        assert_eq!(super::scene_cull_mode("vs_shadow"), Some(wgpu::Face::Back));
        assert_eq!(super::scene_cull_mode("vs_shadow_cube"), Some(wgpu::Face::Back));
        assert_eq!(super::scene_cull_mode("vs_sky"), None);
        assert_eq!(super::scene_cull_mode("vs_ao"), None);
    }
}

fn target(format: wgpu::TextureFormat, blend: Option<wgpu::BlendState>) -> Option<wgpu::ColorTargetState> {
    Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })
}

fn to_f32(m: &Mat4x4d) -> [[f32; 4]; 4] {
    let mut out = [[0f32; 4]; 4];
    for (column, out_column) in out.iter_mut().enumerate() {
        for (row, value) in out_column.iter_mut().enumerate() {
            *value = m[column][row] as f32;
        }
    }
    out
}

/// The camera's projection for wgpu: the GL projection remapped to a reversed 0..1 depth
/// range (near 1, far 0), which spreads float depth precision evenly.
pub fn projection(camera: &Camera3d, width: u32, height: u32) -> Mat4x4d {
    let remap =
        Mat4x4d::from_rows([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, -0.5, 0.5], [0.0, 0.0, 0.0, 1.0]]);
    remap * camera.projection_matrix(width as i32, height.max(1) as i32)
}

/// The camera's view-projection for wgpu (see [`projection`]).
pub fn view_projection(camera: &Camera3d, width: u32, height: u32) -> Mat4x4d {
    projection(camera, width, height) * camera.view_matrix()
}

/// The six frustum planes of a view-projection (column-major), each `ax + by + cz + d`,
/// positive inside: the side planes, then `z >= 0` and `z <= w`. Holds for the reversed
/// camera depth and for the shadow cascades' 0..1 depth alike.
fn frustum_planes(m: &[[f32; 4]; 4]) -> [[f32; 4]; 6] {
    let row = |r: usize| [m[0][r], m[1][r], m[2][r], m[3][r]];
    let (r0, r1, r2, r3) = (row(0), row(1), row(2), row(3));
    let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
    let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
    [add(r3, r0), sub(r3, r0), add(r3, r1), sub(r3, r1), r2, sub(r3, r2)]
}

fn outside(planes: &[[f32; 4]; 6], (lo, hi): ([f32; 3], [f32; 3])) -> bool {
    planes.iter().any(|p| {
        // The box corner furthest along the plane's normal.
        let x = if p[0] >= 0.0 { hi[0] } else { lo[0] };
        let y = if p[1] >= 0.0 { hi[1] } else { lo[1] };
        let z = if p[2] >= 0.0 { hi[2] } else { lo[2] };
        p[0] * x + p[1] * y + p[2] * z + p[3] < 0.0
    })
}

fn sun_direction(settings: &RenderSettings) -> [f32; 3] {
    let elevation = settings.sun_elevation.to_radians();
    let azimuth = settings.sun_azimuth.to_radians();
    let to_sun = [elevation.cos() * azimuth.cos(), elevation.cos() * azimuth.sin(), elevation.sin()];
    let length = (to_sun[0] * to_sun[0] + to_sun[1] * to_sun[1] + to_sun[2] * to_sun[2]).sqrt().max(1e-6);
    [-to_sun[0] / length, -to_sun[1] / length, -to_sun[2] / length]
}

/// The side of a shadow cascade: half the preference's (rounded to a power of two), so
/// the four cascades hold as many texels, and as much memory, as the GL renderer's one
/// map over the whole level (16 MB at the default 2048) -- and spend them where the
/// camera looks.
fn shadow_size(settings: &RenderSettings) -> u32 {
    (settings.shadow_map_size.clamp(512, 8192).next_power_of_two() / 2).max(256)
}

/// The side of a light's shadow cube face: a quarter of a sun cascade's (256 at the
/// default map size), so eight shadowed lights cost about as much memory as one cascade.
fn light_shadow_size(settings: &RenderSettings) -> u32 {
    (shadow_size(settings) / 4).clamp(128, 1024)
}

/// Ambient occlusion at full resolution up to this many pixels (a 4K view goes to half):
/// at half resolution creases a pixel or two wide, the corners of trim and the gaps of
/// quoins, fall between occlusion texels and the picture loses the definition GL's
/// full-resolution SSAO gives it.
const AO_FULL_RESOLUTION_PIXELS: u32 = 2_500_000;

fn ao_full_resolution((width, height): (u32, u32)) -> bool {
    width * height <= AO_FULL_RESOLUTION_PIXELS
}

/// How gradually a surface starts to bloom past the threshold (the GL renderer's knee).
const BLOOM_KNEE: f32 = 0.7;
/// The shadow filter radius in texels at the default softness (the GL renderer's).
const SHADOW_TAP_SPREAD: f32 = 1.6;
/// The bias preference's default, which stands for one unit of the normal offset.
const DEFAULT_SHADOW_BIAS: f32 = 0.0015;

fn v4(c: [f32; 3]) -> [f32; 4] {
    [c[0], c[1], c[2], 1.0]
}

impl Renderer {
    /// Generations for the table data that can be packed for a WebGL-style backend.
    pub fn packed_table_generation(&self) -> RendererTableGeneration {
        data_texture::RendererTableGeneration {
            scene: self.scene.table_generation,
            lights: self.lights.packed_generation,
            probes: self.probes.generation,
        }
    }

    /// Copy the renderer's current CPU-side tables into one aligned snapshot.
    /// Call after a frame to include the latest lights, probes and scene uploads.
    pub fn packed_table_snapshot(&self) -> Result<PackedRendererTables, PackError> {
        let (objects, materials) = self.scene.packed_tables();
        let (lights, clusters, light_indices) = self.lights.packed_tables();
        PackedRendererTables::new(objects, materials, self.probes.packed_table(), lights, clusters, light_indices)
    }

    /// Refresh a caller-owned snapshot only when any packed table has changed.
    /// Existing allocation capacity is retained across refreshes.
    pub fn refresh_packed_table_snapshot(&self, snapshot: &mut PackedRendererTables) -> Result<bool, PackError> {
        let generation = self.packed_table_generation();
        if snapshot.is_current(generation) {
            return Ok(false);
        }
        let (objects, materials) = self.scene.packed_tables();
        let (lights, clusters, light_indices) = self.lights.packed_tables();
        snapshot.refresh_tables(
            objects,
            materials,
            self.probes.packed_table(),
            lights,
            clusters,
            light_indices,
            Some(generation),
        )?;
        Ok(true)
    }

    fn refresh_gpu_tables(&mut self) {
        if self.packed_table_texture.is_none() {
            return;
        }
        let mut snapshot = std::mem::take(&mut self.packed_tables);
        let changed = self
            .refresh_packed_table_snapshot(&mut snapshot)
            .expect("renderer tables must fit the packed GPU word address space");
        if changed {
            self.packed_table_texture
                .as_mut()
                .expect("GL renderer owns a packed texture")
                .upload(&self.queue, &snapshot.data)
                .expect("packed renderer tables must fit the adapter's maximum texture size");
        }
        self.table_ranges = snapshot.ranges;
        self.packed_tables = snapshot;
    }

    /// Sets the renderer up on the host's device using the default WebGPU shader variant.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self::new_variant(device, queue, false)
    }

    /// Sets the renderer up with a shader variant selected for the host's backend.
    pub fn new_for_backend(device: &wgpu::Device, queue: &wgpu::Queue, backend: wgpu::Backend) -> Self {
        Self::new_variant(device, queue, backend == wgpu::Backend::Gl)
    }

    fn new_variant(device: &wgpu::Device, queue: &wgpu::Queue, gl_compat: bool) -> Self {
        use wgpu::TextureSampleType as T;
        let atmosphere = atmosphere::MultipleScattering::new(device, queue);
        let cube_array_fallback = gl_compat || cube_array::fallback_required();
        let accumulation_format = if gl_compat {
            // WebGL/GL adapters commonly cannot render to 32-bit float targets.
            wgpu::TextureFormat::Rgba16Float
        } else {
            wgpu::TextureFormat::Rgba32Float
        };
        let scene = RenderScene::new(device, queue);
        let storage = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let mut frame_entries = vec![wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }];
        if gl_compat {
            frame_entries.push(wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: T::Uint,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            });
        } else {
            frame_entries.extend([storage(1), storage(2), storage(3)]);
        }
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("render_wgpu frame"),
            entries: &frame_entries,
        });
        let frame_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("render_wgpu frame"),
            size: std::mem::size_of::<FrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fragment_storage = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout_of = |label: &str, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries })
        };
        let filterable = T::Float { filterable: true };
        let unfilterable = T::Float { filterable: false };
        let resolve_layout = layout_of(
            "render_wgpu resolve",
            &[
                texture_entry(0, unfilterable),
                texture_entry(1, T::Uint),
                texture_entry(2, T::Depth),
                texture_entry(3, filterable),
                texture_entry_dim(4, filterable, wgpu::TextureViewDimension::D3),
                sampler_entry(5, wgpu::SamplerBindingType::Filtering),
                texture_entry(9, filterable),
                texture_entry(10, filterable),
                texture_entry(11, unfilterable),
                texture_entry(8, unfilterable),
                sampler_entry(12, wgpu::SamplerBindingType::Comparison),
            ],
        );
        let taa_layout = layout_of(
            "render_wgpu taa",
            &[
                texture_entry(0, unfilterable),
                texture_entry(1, filterable),
                texture_entry(2, T::Depth),
                texture_entry(3, filterable),
                sampler_entry(4, wgpu::SamplerBindingType::Filtering),
                texture_entry(5, unfilterable),
                texture_entry(6, unfilterable),
                sampler_entry(7, wgpu::SamplerBindingType::Comparison),
            ],
        );
        let mut ssr_entries = vec![
            texture_entry(0, unfilterable),
            texture_entry(1, T::Depth),
            texture_entry(2, unfilterable),
            texture_entry(3, unfilterable),
            texture_entry_dim(4, filterable, wgpu::TextureViewDimension::Cube),
            sampler_entry(5, wgpu::SamplerBindingType::Filtering),
            texture_entry(6, unfilterable),
        ];
        ssr_entries.push(texture_entry_dim(7, filterable, cube_array::view_dimension(cube_array_fallback)));
        ssr_entries.push(sampler_entry(8, wgpu::SamplerBindingType::Comparison));
        let ssr_layout = layout_of("render_wgpu ssr", &ssr_entries);
        let fxaa_layout = layout_of(
            "render_wgpu fxaa",
            &[texture_entry(6, filterable), sampler_entry(7, wgpu::SamplerBindingType::Filtering)],
        );
        let accumulate_layout = layout_of(
            "render_wgpu accumulate",
            &[
                texture_entry_dim(4, filterable, wgpu::TextureViewDimension::D3),
                sampler_entry(5, wgpu::SamplerBindingType::Filtering),
                texture_entry(8, unfilterable),
            ],
        );
        let ao_layout = layout_of(
            "render_wgpu ao",
            &[
                texture_entry(0, T::Depth),
                texture_entry(1, unfilterable),
                texture_entry(2, unfilterable),
                sampler_entry(3, wgpu::SamplerBindingType::Comparison),
            ],
        );
        let bloom_layout = layout_of(
            "render_wgpu bloom",
            &[texture_entry(0, filterable), sampler_entry(1, wgpu::SamplerBindingType::Filtering)],
        );
        let mut lighting_entries = vec![
            texture_entry_dim(0, T::Depth, wgpu::TextureViewDimension::D2Array),
            sampler_entry(1, wgpu::SamplerBindingType::Comparison),
            texture_entry_dim(2, filterable, wgpu::TextureViewDimension::Cube),
            texture_entry(3, unfilterable),
            texture_entry(4, filterable),
            sampler_entry(5, wgpu::SamplerBindingType::Filtering),
            texture_entry(6, unfilterable),
        ];
        if !gl_compat {
            lighting_entries.extend([fragment_storage(7), fragment_storage(8), fragment_storage(9)]);
        }
        lighting_entries.extend([
            texture_entry_dim(10, T::Depth, cube_array::view_dimension(cube_array_fallback)),
            texture_entry(11, T::Depth),
        ]);
        // The GL forward shader needs local probes while the sky shader needs
        // the source panorama. Give them separate layouts so each stays under
        // WebGL2's 16 sampled-texture stage limit.
        if !gl_compat {
            lighting_entries.push(texture_entry(12, unfilterable));
        }
        lighting_entries.push(texture_entry_dim(13, filterable, cube_array::view_dimension(cube_array_fallback)));
        lighting_entries.extend([
            texture_entry(14, filterable),
            texture_entry_dim(15, unfilterable, wgpu::TextureViewDimension::D2Array),
        ]);
        let lighting_layout = layout_of("render_wgpu lighting", &lighting_entries);
        // The sky entry point only needs cascaded shadows, the panorama, and the
        // atmospheric LUT. Keeping its layout separate avoids the WebGL texture limit.
        let sky_entries = [
            texture_entry_dim(0, T::Depth, wgpu::TextureViewDimension::D2Array),
            sampler_entry(1, wgpu::SamplerBindingType::Comparison),
            texture_entry(12, unfilterable),
            texture_entry_dim(15, unfilterable, wgpu::TextureViewDimension::D2Array),
            texture_entry(16, unfilterable),
        ];
        let sky_lighting_layout = layout_of("render_wgpu sky lighting", &sky_entries);
        let cascade_layout = shadows::Shadows::layout(device);
        let fade_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("render_wgpu overlay fade"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let layout = |label: &str, groups: &[&wgpu::BindGroupLayout]| {
            let groups: Vec<Option<&wgpu::BindGroupLayout>> =
                std::iter::once(&frame_layout).chain(groups.iter().copied()).map(Some).collect();
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &groups,
                immediate_size: 0,
            })
        };
        let scene_layout = layout("render_wgpu scene", &[&scene.texture_layout]);
        let forward_layout = layout("render_wgpu forward", &[&scene.texture_layout, &lighting_layout]);
        let sky_layout = layout("render_wgpu sky", &[&scene.texture_layout, &sky_lighting_layout]);
        let shadow_layout = layout("render_wgpu shadow", &[&scene.texture_layout, &cascade_layout]);
        let resolve_pipeline_layout = layout("render_wgpu resolve", &[&resolve_layout]);
        let fxaa_pipeline_layout = layout("render_wgpu fxaa", &[&fxaa_layout]);
        let accumulate_pipeline_layout = layout("render_wgpu accumulate", &[&accumulate_layout]);
        let overlay_layout = layout("render_wgpu overlay", &[&fade_layout]);
        let ao_pipeline_layout = layout("render_wgpu ao", &[&ao_layout]);
        let bloom_pipeline_layout = layout("render_wgpu bloom", &[&bloom_layout]);
        let ssr_pipeline_layout = layout("render_wgpu ssr", &[&ssr_layout]);
        let taa_pipeline_layout = layout("render_wgpu taa", &[&taa_layout]);

        let shaders = shader_modules::get(device, gl_compat);
        let scene_module = shaders.scene.clone();
        let shadow_module = shaders.shadow.clone();
        let post_module = shaders.post.clone();
        let overlay_module = shaders.overlay.clone();
        let sprite_module = shaders.sprite.clone();
        let ao_module = shaders.ao.clone();
        let bloom_module = shaders.bloom.clone();
        let ibl_module = shaders.ibl.clone();
        let ssr_module = shaders.ssr.clone();
        let taa_module = shaders.taa.clone();

        let vertex_layout = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<scene::Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &scene::Vertex::ATTRIBUTES,
        })];
        // The prepass's second vertex buffer: last frame's positions, read from a copy of
        // a moving chunk's vertices or from the chunk's own buffer.
        let previous_attributes = wgpu::vertex_attr_array![5 => Float32x3];
        let prepass_layout = [
            vertex_layout[0].clone(),
            Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<scene::Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &previous_attributes,
            }),
        ];
        let line_attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32];
        let line_layout = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<OverlayLine>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &line_attributes,
        })];
        let overlay_attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];
        let point_layout = [Some(wgpu::VertexBufferLayout {
            array_stride: 28,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &overlay_attributes,
        })];
        let sprite_attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2];
        let sprite_layout = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<scene::SpriteGpu>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &sprite_attributes,
        })];
        let tri = wgpu::PrimitiveTopology::TriangleList;
        let alpha = Some(wgpu::BlendState::ALPHA_BLENDING);
        let additive = Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        });
        use wgpu::CompareFunction as C;

        let spec = |label, layout, module, vs, fs, buffers, topology, targets, depth| PipelineSpec {
            label,
            layout,
            module,
            vs,
            fs: Some(fs),
            buffers,
            topology,
            targets,
            depth,
        };
        let output = [target(OUTPUT_FORMAT, None)];
        let output_alpha = [target(OUTPUT_FORMAT, alpha)];
        let hdr = [target(HDR_FORMAT, None)];
        let ao_target = [target(AO_FORMAT, None)];
        let prepass_targets = [target(ID_FORMAT, None), target(NORMAL_FORMAT, None), target(MOTION_FORMAT, None)];
        let prepass = pipeline(
            device,
            spec(
                "prepass",
                &scene_layout,
                &scene_module,
                "vs_prepass",
                "fs_prepass",
                &prepass_layout,
                tri,
                &prepass_targets,
                depth_state(C::Greater, true),
            ),
        );
        // The forward passes also write the reflectivity for SSR; surfaces seen through
        // leave it alone (their own reflection is already blended in).
        let lit = [target(HDR_FORMAT, None), target(REFLECTIVITY_FORMAT, None)];
        let forward = pipeline(
            device,
            spec(
                "forward",
                &forward_layout,
                &scene_module,
                "vs_main",
                "fs_forward",
                &vertex_layout,
                tri,
                &lit,
                depth_state(C::GreaterEqual, false),
            ),
        );
        let forward_depth = pipeline(
            device,
            spec(
                "forward with depth",
                &forward_layout,
                &scene_module,
                "vs_main",
                "fs_forward",
                &vertex_layout,
                tri,
                &lit,
                depth_state(C::GreaterEqual, true),
            ),
        );
        // The prepass is single-sampled, so this pass fills its own depth.
        let forward_msaa = pipeline_samples(
            device,
            spec(
                "forward msaa 4x",
                &forward_layout,
                &scene_module,
                "vs_main",
                "fs_forward",
                &vertex_layout,
                tri,
                &lit,
                depth_state(C::GreaterEqual, true),
            ),
            4,
        );
        let lit_alpha = [
            target(HDR_FORMAT, alpha),
            Some(wgpu::ColorTargetState {
                format: REFLECTIVITY_FORMAT,
                // Match both attachment blend states for WebGL2 and other
                // downlevel devices without independent blending. The shader
                // outputs zero reflectivity with zero alpha for transparent
                // surfaces, so alpha blending preserves the opaque value.
                blend: alpha,
                write_mask: wgpu::ColorWrites::ALL,
            }),
        ];
        let blended = pipeline(
            device,
            spec(
                "blended",
                &forward_layout,
                &scene_module,
                "vs_main",
                "fs_forward",
                &vertex_layout,
                tri,
                &lit_alpha,
                depth_state(C::GreaterEqual, false),
            ),
        );
        let blended_msaa = pipeline_samples(
            device,
            spec(
                "blended msaa 4x",
                &forward_layout,
                &scene_module,
                "vs_main",
                "fs_forward",
                &vertex_layout,
                tri,
                &lit_alpha,
                depth_state(C::GreaterEqual, false),
            ),
            4,
        );
        let sky = pipeline(
            device,
            spec("sky", &sky_layout, &scene_module, "vs_sky", "fs_sky", &[], tri, &lit, depth_state(C::Equal, false)),
        );
        let sky_msaa = pipeline_samples(
            device,
            spec(
                "sky msaa 4x",
                &sky_layout,
                &scene_module,
                "vs_sky",
                "fs_sky",
                &[],
                tri,
                &lit,
                depth_state(C::Equal, false),
            ),
            4,
        );
        let wire = pipeline(
            device,
            spec(
                "wire",
                &scene_layout,
                &scene_module,
                "vs_main",
                "fs_wire",
                &vertex_layout,
                wgpu::PrimitiveTopology::LineList,
                &output,
                depth_state(C::Always, false),
            ),
        );
        let resolve = pipeline(
            device,
            spec(
                "resolve",
                &resolve_pipeline_layout,
                &post_module,
                "vs_fullscreen",
                "fs_resolve",
                &[],
                tri,
                &output,
                None,
            ),
        );
        let fxaa = pipeline(
            device,
            spec("fxaa", &fxaa_pipeline_layout, &post_module, "vs_fullscreen", "fs_fxaa", &[], tri, &output, None),
        );
        // Ping-pong 32-bit averages retain small contributions at thousands of samples.
        let accumulate_target = [target(accumulation_format, None)];
        let accumulate = pipeline(
            device,
            spec(
                "accumulate",
                &resolve_pipeline_layout,
                &post_module,
                "vs_fullscreen",
                "fs_accumulate",
                &[],
                tri,
                &accumulate_target,
                None,
            ),
        );
        let accumulated = pipeline(
            device,
            spec(
                "accumulated",
                &accumulate_pipeline_layout,
                &post_module,
                "vs_fullscreen",
                "fs_accumulated",
                &[],
                tri,
                &output,
                None,
            ),
        );
        let lines = [C::GreaterEqual, C::Always].map(|c| {
            pipeline(
                device,
                spec(
                    "overlay lines",
                    &overlay_layout,
                    &overlay_module,
                    "vs_line",
                    "fs_line",
                    &line_layout,
                    wgpu::PrimitiveTopology::TriangleList,
                    &output_alpha,
                    depth_state(c, false),
                ),
            )
        });
        let points = [C::GreaterEqual, C::Always].map(|c| {
            pipeline(
                device,
                spec(
                    "overlay points",
                    &overlay_layout,
                    &overlay_module,
                    "vs_point",
                    "fs_point",
                    &point_layout,
                    tri,
                    &output_alpha,
                    depth_state(c, false),
                ),
            )
        });
        let sprites = pipeline(
            device,
            spec(
                "sprites",
                &scene_layout,
                &sprite_module,
                "vs_sprite",
                "fs_sprite",
                &sprite_layout,
                tri,
                &output_alpha,
                depth_state(C::GreaterEqual, false),
            ),
        );
        let gtao = pipeline(
            device,
            spec("gtao", &ao_pipeline_layout, &ao_module, "vs_ao", "fs_gtao", &[], tri, &ao_target, None),
        );
        let denoise = pipeline(
            device,
            spec("ao denoise", &ao_pipeline_layout, &ao_module, "vs_ao", "fs_denoise", &[], tri, &ao_target, None),
        );
        let ssr =
            pipeline(device, spec("ssr", &ssr_pipeline_layout, &ssr_module, "vs_ssr", "fs_ssr", &[], tri, &hdr, None));
        let taa_targets = [target(HDR_FORMAT, None), target(taa::META_FORMAT, None)];
        let taa = pipeline(
            device,
            spec("taa", &taa_pipeline_layout, &taa_module, "vs_taa", "fs_taa", &[], tri, &taa_targets, None),
        );
        let hdr_additive = [target(HDR_FORMAT, additive)];
        let bloom_first = pipeline(
            device,
            spec(
                "bloom first",
                &bloom_pipeline_layout,
                &bloom_module,
                "vs_bloom",
                "fs_downsample_first",
                &[],
                tri,
                &hdr,
                None,
            ),
        );
        let bloom_down = pipeline(
            device,
            spec(
                "bloom down",
                &bloom_pipeline_layout,
                &bloom_module,
                "vs_bloom",
                "fs_downsample",
                &[],
                tri,
                &hdr,
                None,
            ),
        );
        let bloom_up = pipeline(
            device,
            spec(
                "bloom up",
                &bloom_pipeline_layout,
                &bloom_module,
                "vs_bloom",
                "fs_upsample",
                &[],
                tri,
                &hdr_additive,
                None,
            ),
        );
        // Shadow casters: normal depth (near 0), slope-scaled bias against acne on
        // surfaces the sun grazes; the normal offset in the lookup does the rest.
        let shadow_depth = wgpu::DepthStencilState {
            format: shadows::CASCADE_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(C::Less),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState { constant: 0, slope_scale: 1.5, clamp: 0.0 },
        };
        let shadow_colored = pipeline(
            device,
            PipelineSpec {
                label: "sun transmission",
                layout: &shadow_layout,
                module: &shadow_module,
                vs: "vs_shadow",
                fs: Some("fs_shadow_transmission"),
                buffers: &vertex_layout,
                topology: tri,
                targets: &[target(HDR_FORMAT, None)],
                depth: depth_state(C::Less, true),
            },
        );
        let shadow_opaque = pipeline(
            device,
            PipelineSpec {
                label: "shadow opaque",
                layout: &shadow_layout,
                module: &shadow_module,
                vs: "vs_shadow",
                fs: None,
                buffers: &vertex_layout,
                topology: tri,
                targets: &[],
                depth: Some(shadow_depth.clone()),
            },
        );
        let shadow_single = pipeline(
            device,
            PipelineSpec {
                label: "shadow single-sided",
                layout: &shadow_layout,
                module: &shadow_module,
                vs: "vs_shadow",
                fs: Some("fs_shadow_opaque"),
                buffers: &vertex_layout,
                topology: tri,
                targets: &[],
                depth: Some(shadow_depth.clone()),
            },
        );
        let shadow_masked = pipeline(
            device,
            PipelineSpec {
                label: "shadow masked",
                layout: &shadow_layout,
                module: &shadow_module,
                vs: "vs_shadow",
                fs: Some("fs_shadow_masked"),
                buffers: &vertex_layout,
                topology: tri,
                targets: &[],
                depth: Some(shadow_depth.clone()),
            },
        );
        // Light cubes: the same casters without pancaking, which would flatten the
        // light's own marker (inside the near plane) onto the cube and black it out.
        let cube_depth = wgpu::DepthStencilState { format: DEPTH_FORMAT, ..shadow_depth };
        let cube_opaque = pipeline(
            device,
            PipelineSpec {
                label: "light shadow opaque",
                layout: &shadow_layout,
                module: &shadow_module,
                vs: "vs_shadow_cube",
                fs: None,
                buffers: &vertex_layout,
                topology: tri,
                targets: &[],
                depth: Some(cube_depth.clone()),
            },
        );
        let cube_single = pipeline(
            device,
            PipelineSpec {
                label: "light shadow single-sided",
                layout: &shadow_layout,
                module: &shadow_module,
                vs: "vs_shadow_cube",
                fs: Some("fs_shadow_opaque"),
                buffers: &vertex_layout,
                topology: tri,
                targets: &[],
                depth: Some(cube_depth.clone()),
            },
        );
        let cube_masked = pipeline(
            device,
            PipelineSpec {
                label: "light shadow masked",
                layout: &shadow_layout,
                module: &shadow_module,
                vs: "vs_shadow_cube",
                fs: Some("fs_shadow_masked"),
                buffers: &vertex_layout,
                topology: tri,
                targets: &[],
                depth: Some(cube_depth),
            },
        );

        // The last two are for the kept lines drawn under a matrix, which changes.
        let fade_buffers = [1.0f32, 0.35, 1.0, 0.35].map(|a| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("overlay fade"),
                size: std::mem::size_of::<Fade>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buffer, 0, bytemuck::bytes_of(&Fade { alpha: [a, 0.0, 0.0, 0.0], transform: UNMOVED }));
            buffer
        });
        let fade_groups = [0, 1, 2, 3].map(|i| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("overlay fade"),
                layout: &fade_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: fade_buffers[i].as_entire_binding() }],
            })
        });
        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("render_wgpu linear clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("render_wgpu shadow compare"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(C::LessEqual),
            ..Default::default()
        });
        let no_shadows = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("render_wgpu no shadows"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            });
        let tony = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("render_wgpu TonyMcMapface"),
            size: wgpu::Extent3d { width: 48, height: 48, depth_or_array_layers: 48 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgb9e5Ufloat,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tony,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            TONY_MC_MAPFACE,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(48 * 4), rows_per_image: Some(48) },
            wgpu::Extent3d { width: 48, height: 48, depth_or_array_layers: 48 },
        );
        let tony_view = tony.create_view(&wgpu::TextureViewDescriptor::default());
        let (w, h, pixels) = crate::types::matcap::atlas();
        let matcap = scene::upload_mips(
            device,
            queue,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            vec![(w, h, pixels)],
            "MatCap atlas",
        );
        let matcap_view = matcap.create_view(&Default::default());
        let sh_format = if gl_compat { wgpu::TextureFormat::Rgba16Float } else { wgpu::TextureFormat::Rgba32Float };
        let ibl = ibl::Ibl::new(device, queue, &frame_layout, &ibl_module, sh_format, &atmosphere.view);
        let packed_table_texture = gl_compat.then(|| {
            GpuDataTexture::new(device, queue, device.limits().max_texture_dimension_2d)
                .expect("the device supports at least a one-texel packed data texture")
        });
        Self {
            _shaders: shaders,
            gl_compat,
            accumulation_format,
            device: device.clone(),
            queue: queue.clone(),
            scene,
            frame_buffer,
            frame_layout,
            frame_group: None,
            packed_table_texture,
            packed_tables: PackedRendererTables::default(),
            table_ranges: RendererTableRanges::default(),
            pipelines: Pipelines {
                prepass,
                forward,
                forward_depth,
                blended,
                sky,
                forward_msaa,
                blended_msaa,
                sky_msaa,
                wire,
                resolve,
                fxaa,
                lines,
                points,
                sprites,
                shadow_opaque,
                shadow_single,
                shadow_masked,
                shadow_colored,
                cube_opaque,
                cube_single,
                cube_masked,
                gtao,
                denoise,
                ssr,
                ssr_layout,
                taa,
                taa_layout,
                bloom_first,
                bloom_down,
                bloom_up,
                resolve_layout,
                fxaa_layout,
                ao_layout,
                bloom_layout,
                lighting_layout,
                sky_lighting_layout,
                cascade_layout,
                fade_groups,
                fade_buffers,
                accumulate,
                accumulated,
                accumulate_layout,
            },
            targets: None,
            target_generation: 0,
            overlay_lines: None,
            overlay_points: None,
            overlay_kept: [None, None, None, None, None],
            overlay_kept_of: [(0, 0.0, 0); 5],
            overlay_moved_by: UNMOVED,
            overlay_scratch: (Vec::new(), Vec::new()),
            linear_sampler,
            shadow_sampler,
            shadows: None,
            no_shadows,
            no_colored_shadows: shadows::transmission_view(&shadows::transmission_texture(device, 1, 1)),
            shadow_generation: 0,
            ibl,
            atmosphere,
            probes: probes::Probes::new(device, cube_array_fallback),
            _tony: tony,
            tony_view,
            _matcap: matcap,
            matcap_view,
            lights: lights::Lights::new(device, cube_array_fallback),
            lighting_group: None,
            timer: None,
            frame_timer: None,
            profiling: false,
            accumulation: None,
            taa: taa::TaaState::default(),
            prepass_key: None,
            contact_prepass_key: None,
            inspection_key: None,
            rendered_epoch: 0,
            rendered_generation: 0,
            used_materials: Vec::new(),
            textured: false,
            textures_changed: false,
            stats: FrameStats::default(),
        }
    }

    /// Times each pass group on the GPU from now on (when the device has timestamp
    /// queries); read the result with [`Renderer::gpu_times`] after [`Renderer::wait_idle`].
    pub fn set_profiling(&mut self, on: bool) {
        self.profiling = on;
        if on && self.timer.is_none() {
            self.timer = timer::GpuTimer::new(&self.device, &self.queue);
        }
    }

    /// The last frame's GPU time per pass group, in milliseconds (profiling only).
    pub fn gpu_times(&mut self) -> &[(&'static str, f64)] {
        match &mut self.timer {
            Some(timer) if self.profiling => {
                timer.read(&self.device);
                &timer.last
            }
            _ => &[],
        }
    }

    /// Enables nonblocking whole-frame timing when the adapter supports timestamps.
    pub fn set_frame_timing(&mut self, on: bool) {
        if on && self.frame_timer.is_none() {
            self.frame_timer = frame_timer::FrameTimer::new(&self.device, &self.queue);
        } else if !on {
            self.frame_timer = None;
        }
    }
    /// Latest completed GPU frame duration in milliseconds, consumed once, without waiting.
    pub fn take_frame_time(&mut self) -> Option<f64> {
        self.frame_timer.as_mut()?.take_ms(&self.device)
    }

    /// The finished picture of the last [`Renderer::render`], in [`OUTPUT_FORMAT`]. The same
    /// texture until the view's size changes.
    pub fn output(&self) -> Option<&wgpu::Texture> {
        self.targets.as_ref().map(|t| &t.output)
    }

    /// A view of [`Renderer::output`].
    pub fn output_view(&self) -> Option<&wgpu::TextureView> {
        self.targets.as_ref().map(|t| &t.output_view)
    }

    fn ensure_targets(&mut self, size: (u32, u32), msaa: bool, features: TargetFeatures) {
        if self.targets.as_ref().is_some_and(|t| t.size == size && t.msaa.is_some() == msaa && t.features == features) {
            return;
        }
        let device = &self.device;
        let make = |label: &str, format, (width, height): (u32, u32), mips: u32, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: mips,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let attach = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_usage = depth_texture_usage(attach, cfg!(target_arch = "wasm32"), self.gl_compat);
        let depth_texture = make("render_wgpu depth", DEPTH_FORMAT, size, 1, depth_usage);
        let depth = view(&depth_texture);
        let depth_dummy_texture =
            make("render_wgpu unused depth binding", DEPTH_FORMAT, (1, 1), 1, wgpu::TextureUsages::TEXTURE_BINDING);
        let depth_dummy = view(&depth_dummy_texture);
        let (contact_depth_texture, contact_depth) = if self.gl_compat {
            let texture = make("render_wgpu contact depth", DEPTH_FORMAT, size, 1, attach);
            let view = view(&texture);
            (Some(texture), Some(view))
        } else {
            (None, None)
        };
        let depth_copy = (cfg!(target_arch = "wasm32") && !self.gl_compat).then(|| {
            let texture = make(
                "render_wgpu depth copy",
                DEPTH_FORMAT,
                size,
                1,
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            );
            let copy_view = view(&texture);
            (texture, copy_view)
        });
        let ids = view(&make("render_wgpu ids", ID_FORMAT, size, 1, attach));
        let normals = view(&make("render_wgpu normals", NORMAL_FORMAT, size, 1, attach));
        let motion = view(&make("render_wgpu motion", MOTION_FORMAT, size, 1, attach));
        let hdr_texture = make("render_wgpu hdr", HDR_FORMAT, size, 1, attach | wgpu::TextureUsages::COPY_SRC);
        let hdr = view(&hdr_texture);
        let reflectivity = view(&make("render_wgpu reflectivity", REFLECTIVITY_FORMAT, size, 1, attach));
        let msaa = msaa.then(|| {
            let sampled = |label, format| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 4,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
            };
            let depth_texture = sampled("render_wgpu msaa depth", DEPTH_FORMAT);
            let hdr_texture = sampled("render_wgpu msaa hdr", HDR_FORMAT);
            let reflectivity_texture = sampled("render_wgpu msaa reflectivity", REFLECTIVITY_FORMAT);
            MsaaTargets {
                depth: view(&depth_texture),
                hdr: view(&hdr_texture),
                reflectivity: view(&reflectivity_texture),
                _depth_texture: depth_texture,
                _hdr_texture: hdr_texture,
                _reflectivity_texture: reflectivity_texture,
            }
        });
        let ldr = view(&make("render_wgpu ldr", OUTPUT_FORMAT, size, 1, attach));
        // The host samples this one: it stays the same texture until the size changes, however
        // often a mode or an effect replaces the targets behind it.
        let output = self.targets.as_ref().filter(|t| t.size == size).map_or_else(
            || make("render_wgpu output", OUTPUT_FORMAT, size, 1, attach | wgpu::TextureUsages::COPY_SRC),
            |t| t.output.clone(),
        );
        let output_view = view(&output);
        let half = (size.0.div_ceil(2).max(1), size.1.div_ceil(2).max(1));
        let ao_size = if features.ao { if ao_full_resolution(size) { size } else { half } } else { (1, 1) };
        let ao_raw = view(&make("render_wgpu ao raw", AO_FORMAT, ao_size, 1, attach));
        let ao = view(&make("render_wgpu ao", AO_FORMAT, ao_size, 1, attach));
        let ssr_size = if features.ssr { half } else { (1, 1) };
        let ssr = view(&make("render_wgpu ssr", HDR_FORMAT, ssr_size, 1, attach));
        // The last mip about 8 to 16 texels across: as wide a glow as the picture needs,
        // without passes over a few texels (each costs a pass's fixed price).
        let bloom_size = if features.bloom { half } else { (1, 1) };
        let levels = if features.bloom {
            (32 - half.0.min(half.1).max(1).leading_zeros()).saturating_sub(3).clamp(1, BLOOM_LEVELS)
        } else {
            1
        };
        let bloom = make("render_wgpu bloom", HDR_FORMAT, bloom_size, levels, attach);
        let bloom_mips: Vec<wgpu::TextureView> = (0..levels)
            .map(|mip| {
                bloom.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: mip,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let group =
            |label: &str, layout: &wgpu::BindGroupLayout, resources: &[wgpu::BindingResource<'_>], first: u32| {
                let entries: Vec<wgpu::BindGroupEntry<'_>> = resources
                    .iter()
                    .enumerate()
                    .map(|(i, r)| wgpu::BindGroupEntry { binding: first + i as u32, resource: r.clone() })
                    .collect();
                device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(label), layout, entries: &entries })
            };
        use wgpu::BindingResource::{Sampler, TextureView};
        let p = &self.pipelines;
        // The resolve's reflections sit at binding 9, after the FXAA and accumulation
        // bindings the same shader module declares.
        let resolve_group = {
            let entries = [
                wgpu::BindGroupEntry { binding: 0, resource: TextureView(&hdr) },
                wgpu::BindGroupEntry { binding: 1, resource: TextureView(&ids) },
                wgpu::BindGroupEntry { binding: 2, resource: TextureView(&depth) },
                wgpu::BindGroupEntry { binding: 3, resource: TextureView(&bloom_mips[0]) },
                wgpu::BindGroupEntry { binding: 4, resource: TextureView(&self.tony_view) },
                wgpu::BindGroupEntry { binding: 5, resource: Sampler(&self.linear_sampler) },
                wgpu::BindGroupEntry { binding: 10, resource: TextureView(&self.matcap_view) },
                wgpu::BindGroupEntry { binding: 11, resource: TextureView(&normals) },
                wgpu::BindGroupEntry { binding: 9, resource: TextureView(&ssr) },
                wgpu::BindGroupEntry { binding: 12, resource: Sampler(&self.shadow_sampler) },
                wgpu::BindGroupEntry { binding: 8, resource: TextureView(&hdr) },
            ];
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("render_wgpu resolve"),
                layout: &p.resolve_layout,
                entries: &entries,
            })
        };
        let mut ssr_resources = vec![
            TextureView(&hdr),
            TextureView(&depth),
            TextureView(&normals),
            TextureView(&reflectivity),
            TextureView(&self.ibl.specular_view),
            Sampler(&self.linear_sampler),
            TextureView(&ao),
        ];
        ssr_resources.push(TextureView(&self.probes.view));
        ssr_resources.push(Sampler(&self.shadow_sampler));
        let ssr_group = group("render_wgpu ssr", &p.ssr_layout, &ssr_resources, 0);
        let fxaa_group =
            group("render_wgpu fxaa", &p.fxaa_layout, &[TextureView(&ldr), Sampler(&self.linear_sampler)], 6);
        let gtao_group = group(
            "render_wgpu gtao",
            &p.ao_layout,
            &[TextureView(&depth), TextureView(&normals), TextureView(&ao), Sampler(&self.shadow_sampler)],
            0,
        );
        let denoise_group = group(
            "render_wgpu ao denoise",
            &p.ao_layout,
            &[TextureView(&depth), TextureView(&normals), TextureView(&ao_raw), Sampler(&self.shadow_sampler)],
            0,
        );
        let bloom_groups = bloom_mips
            .iter()
            .map(|mip| {
                group("render_wgpu bloom", &p.bloom_layout, &[TextureView(mip), Sampler(&self.linear_sampler)], 0)
            })
            .collect();
        let bloom_hdr_group =
            group("render_wgpu bloom source", &p.bloom_layout, &[TextureView(&hdr), Sampler(&self.linear_sampler)], 0);
        self.target_generation += 1;
        self.targets = Some(Targets {
            size,
            features,
            _depth_texture: depth_texture,
            depth,
            _depth_dummy_texture: depth_dummy_texture,
            depth_dummy,
            _contact_depth_texture: contact_depth_texture,
            contact_depth,
            depth_copy,
            ids,
            normals,
            motion,
            hdr_texture,
            hdr,
            opaque_copy: None,
            reflectivity,
            msaa,
            ssr,
            ssr_group,
            ldr,
            output,
            output_view,
            resolve_group,
            fxaa_group,
            ao_raw,
            ao,
            gtao_group,
            denoise_group,
            bloom_mips,
            bloom_groups,
            bloom_hdr_group,
            taa: None,
            generation: self.target_generation,
        });
    }

    /// Forgets the temporal filter's history: the next frame starts it afresh.
    pub fn reset_history(&mut self) {
        self.taa.reset();
    }

    /// Whether the temporal filter has converged: a still view needs no more frames until
    /// something changes. Always true without the filter.
    pub fn converged(&self) -> bool {
        self.taa.converged() && !self.streaming()
    }

    /// Whether textures the view draws are still being decoded or uploaded: the host
    /// should keep drawing frames until they are in.
    pub fn streaming(&self) -> bool {
        // A mode without textures neither asks for them nor takes finished ones in.
        self.textured
            && (self.textures_changed || self.scene.streaming() || self.scene.any_missing(&self.used_materials))
    }

    /// Sets how much GPU memory material textures may take (bytes) before the least
    /// recently drawn are dropped.
    pub fn set_texture_budget(&mut self, bytes: u64) {
        self.scene.texture_budget = bytes.max(16 << 20);
    }

    /// Makes the temporal filter's history for the current targets, if not made yet.
    fn ensure_taa(&mut self) {
        let Some(targets) = self.targets.as_mut() else {
            return;
        };
        if targets.taa.is_some() {
            return;
        }
        targets.taa = Some(taa::TaaTargets::new(
            &self.device,
            targets.size,
            &self.pipelines.taa_layout,
            &self.pipelines.resolve_layout,
            &self.pipelines.bloom_layout,
            taa::Sources {
                hdr: &targets.hdr,
                ssr: &targets.ssr,
                depth: &targets.depth,
                motion: &targets.motion,
                ids: &targets.ids,
                bloom: &targets.bloom_mips[0],
                tony: &self.tony_view,
                matcap: &self.matcap_view,
                normals: &targets.normals,
                sampler: &self.linear_sampler,
                comparison_sampler: &self.shadow_sampler,
            },
        ));
        // A new history holds nothing yet.
        self.taa.reset();
    }

    /// Makes (or remakes, for a new size) the shadow maps.
    fn ensure_shadows(&mut self, size: u32) {
        if self.shadows.as_ref().is_some_and(|s| s.size == size) {
            return;
        }
        self.shadows = Some(shadows::Shadows::new(&self.device, &self.pipelines.cascade_layout, size));
        self.shadow_generation += 1;
    }

    fn frame_group(&mut self) -> wgpu::BindGroup {
        let generation = (
            self.scene.buffers_generation,
            self.packed_table_texture.as_ref().map_or(0, GpuDataTexture::allocation_generation),
        );
        if let Some((g, group)) = &self.frame_group
            && *g == generation
        {
            return group.clone();
        }
        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: self.frame_buffer.as_entire_binding() }];
        if let Some(table_texture) = &self.packed_table_texture {
            entries.push(wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(table_texture.view()),
            });
        } else {
            entries.extend([
                wgpu::BindGroupEntry { binding: 1, resource: self.scene.object_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: self.scene.material_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: self.probes.buffer.as_entire_binding() },
            ]);
        }
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render_wgpu frame"),
            layout: &self.frame_layout,
            entries: &entries,
        });
        self.frame_group = Some((generation, group.clone()));
        group
    }

    /// The forward pass's lighting group, rebuilt only when a view it holds was replaced.
    fn lighting_group(&mut self, direct_solid_depth: bool) -> (wgpu::BindGroup, wgpu::BindGroup) {
        let targets = self.targets.as_ref().expect("made first");
        let key = (
            targets.generation,
            self.shadow_generation * 2 + u64::from(self.shadows.is_some()),
            self.lights.generation,
            direct_solid_depth,
        );
        if let Some(groups) = &self.lighting_group
            && groups.key == key
        {
            return (groups.forward.clone(), groups.sky.clone());
        }
        use wgpu::BindingResource::{Sampler, TextureView};
        let shadow_view = self.shadows.as_ref().map_or(&self.no_shadows, |s| &s.array_view);
        let mut entries = vec![
            wgpu::BindGroupEntry { binding: 0, resource: TextureView(shadow_view) },
            wgpu::BindGroupEntry { binding: 1, resource: Sampler(&self.shadow_sampler) },
            wgpu::BindGroupEntry { binding: 2, resource: TextureView(&self.ibl.specular_view) },
            wgpu::BindGroupEntry { binding: 3, resource: TextureView(&self.ibl.sh_view) },
            wgpu::BindGroupEntry { binding: 4, resource: TextureView(&self.ibl.dfg_view) },
            wgpu::BindGroupEntry { binding: 5, resource: Sampler(&self.linear_sampler) },
            wgpu::BindGroupEntry { binding: 6, resource: TextureView(&targets.ao) },
        ];
        if !self.gl_compat {
            entries.extend([
                wgpu::BindGroupEntry { binding: 7, resource: self.lights.light_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 8, resource: self.lights.cluster_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 9, resource: self.lights.index_buffer.as_entire_binding() },
            ]);
        }
        entries.extend([
            wgpu::BindGroupEntry { binding: 10, resource: TextureView(self.lights.shadow_view()) },
            wgpu::BindGroupEntry {
                binding: 11,
                resource: TextureView(if direct_solid_depth {
                    &targets.depth_dummy
                } else if self.gl_compat {
                    targets.contact_depth.as_ref().unwrap_or(&targets.depth_dummy)
                } else {
                    targets.depth_copy.as_ref().map_or(&targets.depth, |(_, copy)| copy)
                }),
            },
        ]);
        entries.push(wgpu::BindGroupEntry { binding: 12, resource: TextureView(&self.ibl.source_view) });
        entries.push(wgpu::BindGroupEntry { binding: 13, resource: TextureView(&self.probes.view) });
        entries.extend([
            wgpu::BindGroupEntry {
                binding: 14,
                resource: TextureView(targets.opaque_copy.as_ref().map_or(&self.ibl.dfg_view, |(_, view)| view)),
            },
            wgpu::BindGroupEntry {
                binding: 15,
                resource: TextureView(
                    self.shadows
                        .as_ref()
                        .and_then(|shadows| shadows.colored.as_ref())
                        .map_or(&self.no_colored_shadows, |colored| &colored.array_view),
                ),
            },
        ]);
        let forward_entries =
            entries.iter().filter(|entry| !self.gl_compat || entry.binding != 12).cloned().collect::<Vec<_>>();
        let sky_entries =
            entries.iter().filter(|entry| matches!(entry.binding, 0 | 1 | 12 | 15)).cloned().collect::<Vec<_>>();
        let mut sky_entries = sky_entries;
        sky_entries.push(wgpu::BindGroupEntry { binding: 16, resource: TextureView(&self.atmosphere.view) });
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render_wgpu lighting"),
            layout: &self.pipelines.lighting_layout,
            entries: &forward_entries,
        });
        let sky_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render_wgpu sky lighting"),
            layout: &self.pipelines.sky_lighting_layout,
            entries: &sky_entries,
        });
        self.lighting_group = Some(LightingGroups { key, forward: group.clone(), sky: sky_group.clone() });
        (group, sky_group)
    }

    fn write_overlay(&mut self, view: &ViewParams<'_>) -> OverlayCounts {
        let (mut lines, mut points) = std::mem::take(&mut self.overlay_scratch);
        lines.clear();
        points.clear();
        let usage = wgpu::BufferUsages::VERTEX;
        let settings = view.settings;
        let section_width = settings.section_width.clamp(0.5, 100.0);
        let widths = [
            settings.edge_width,
            settings.faded_edge_width,
            settings.selected_width,
            section_width,
            settings.preview_width,
        ];
        if let Some((_, transform)) = view.moved_lines
            && transform != self.overlay_moved_by
        {
            for buffer in &self.pipelines.fade_buffers[2..] {
                let at = std::mem::offset_of!(Fade, transform) as u64;
                self.queue.write_buffer(buffer, at, bytemuck::bytes_of(&transform));
            }
            self.overlay_moved_by = transform;
        }
        let kept_lines = view.kept_lines.into_iter().chain([view.moved_lines.map(|(lines, _)| lines)]);
        for (at, (kept, width)) in kept_lines.zip(widths).enumerate() {
            let version = kept.map_or(0, |kept| kept.version);
            let (old_version, old_width, _) = self.overlay_kept_of[at];
            if old_version == version && (version == 0 || old_width == width) {
                continue;
            }
            let pairs = kept.map_or(&[][..], |kept| kept.lines.as_chunks::<2>().0);
            lines.extend(pairs.iter().map(|[a, b]| overlay_line(a.0, b.0, a.1, width)));
            write_vertices(&self.device, &self.queue, &mut self.overlay_kept[at], bytemuck::cast_slice(&lines), usage);
            if lines.is_empty() {
                self.overlay_kept[at] = None;
            }
            self.overlay_kept_of[at] = (version, width, lines.len() as u32);
            lines.clear();
        }
        if view.settings.show_axes
            && let Some(bounds) = view.world_bounds
        {
            let center = bounds.center();
            let colors = [view.settings.x_axis_color, view.settings.y_axis_color, view.settings.z_axis_color];
            for (axis, color) in colors.iter().enumerate() {
                let mut from = center.v;
                let mut to = from;
                from[axis] = [bounds.min.x(), bounds.min.y(), bounds.min.z()][axis];
                to[axis] = [bounds.max.x(), bounds.max.y(), bounds.max.z()][axis];
                let from = Vec3d::from_array(from);
                let to = Vec3d::from_array(to);
                lines.push(overlay_line(from, to, v4(*color), view.settings.axis_width));
            }
        }
        let convert = |segments: &[(Vec3d, [f32; 4])], width: f32, lines: &mut Vec<OverlayLine>| {
            lines.extend(segments.as_chunks::<2>().0.iter().map(|[a, b]| overlay_line(a.0, b.0, a.1, width)));
        };
        convert(view.axes, view.settings.axis_width, &mut lines);
        convert(view.edges, view.settings.edge_width, &mut lines);
        let edges = lines.len() as u32;
        convert(view.faded_edges, view.settings.faded_edge_width, &mut lines);
        convert(view.profiles, view.settings.profile_width, &mut lines);
        convert(view.dashed, view.settings.dashed_width, &mut lines);
        convert(view.selected, view.settings.selected_width, &mut lines);
        let before_section = lines.len() as u32;
        convert(view.section_edges, section_width, &mut lines);
        let depth = lines.len() as u32;
        convert(view.previews, view.settings.preview_width, &mut lines);
        convert(view.guides, view.settings.guide_width, &mut lines);
        let to_vertex = |(p, c): &(Vec3d, [f32; 4])| OverlayVertex {
            position: [p.x() as f32, p.y() as f32, p.z() as f32],
            color: *c,
        };
        points.extend(view.points.iter().map(to_vertex));
        write_vertices(&self.device, &self.queue, &mut self.overlay_lines, bytemuck::cast_slice(&lines), usage);
        write_vertices(&self.device, &self.queue, &mut self.overlay_points, bytemuck::cast_slice(&points), usage);
        let counts =
            OverlayCounts { edges, before_section, depth, lines: lines.len() as u32, points: points.len() as u32 };
        self.overlay_scratch = (lines, points);
        counts
    }

    /// The bounds of everything in the scene, if anything.
    fn scene_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut chunks = self.scene.chunks.values().filter(|c| c.vertex_buffer.is_some());
        let first = chunks.next()?.bounds;
        Some(chunks.fold(first, |(lo, hi), c| {
            let (a, b) = c.bounds;
            ([lo[0].min(a[0]), lo[1].min(a[1]), lo[2].min(a[2])], [hi[0].max(b[0]), hi[1].max(b[1]), hi[2].max(b[2])])
        }))
    }

    /// The view's size as the device can draw it: at least a pixel, at most its largest texture.
    fn target_size(&self, view: &ViewParams<'_>) -> (u32, u32) {
        let limit = self.device.limits().max_texture_dimension_2d;
        (view.size.0.clamp(1, limit), view.size.1.clamp(1, limit))
    }

    /// Draws a frame into [`Renderer::output`] and submits it. Sync the scene first.
    pub fn render(&mut self, view: &ViewParams<'_>) {
        self.render_frame(view, FrameOutput::Display);
    }

    fn render_frame(&mut self, view: &ViewParams<'_>, output: FrameOutput) {
        let started = Instant::now();
        let mut target_setup = Duration::ZERO;
        let mut frame_setup = Duration::ZERO;
        self.scene.set_texture_anisotropy(view.settings.texture_anisotropy);
        // Textures for what the last frame drew: queued, uploaded within the budget,
        // evicted when over it. One frame late, which the placeholders cover.
        let used = std::mem::take(&mut self.used_materials);
        self.textured =
            matches!(view.mode, DisplayMode::Material | DisplayMode::XRay) && !view.settings.matcap.enabled();
        self.textures_changed = self.textured && self.scene.stream(&used);
        let size = self.target_size(view);
        let s = view.settings;
        if s.atmosphere {
            self.atmosphere.ensure_ready(&self.queue);
        }
        // Multisampling cannot share the forward attachments with the temporal filter
        // or AO-specific post passes. The editor chooses the same FXAA fallback as the
        // Bevy host when either is active.
        let msaa_on = can_use_msaa(
            s.msaa,
            s.ambient_occlusion,
            s.accumulate,
            s.temporal_antialiasing,
            view.sample.is_some(),
            cfg!(target_arch = "wasm32"),
        );
        let shaded = matches!(view.mode, DisplayMode::Material | DisplayMode::Monochrome)
            && !s.matcap.enabled()
            && (view.mode == DisplayMode::Material || s.realistic_shading);
        let ao_on = shaded && s.ambient_occlusion;
        let bloom_on = shaded && s.bloom && s.bloom_intensity > 0.0;
        let ssr_on = shaded && s.reflections && s.reflection_strength > 0.0 && s.reflection_samples >= 1.0;
        let direct_solid_depth = view.mode == DisplayMode::Solid
            && view.outline_width == 0
            && view.sample.is_none()
            && !s.accumulate
            && !s.antialiasing
            && !s.temporal_antialiasing
            && !s.matcap.enabled()
            && s.depth_of_field.is_none()
            && !ao_on
            && !ssr_on;
        let target_started = Instant::now();
        self.ensure_targets(size, msaa_on, TargetFeatures { ao: ao_on, ssr: ssr_on, bloom: bloom_on });
        target_setup += target_started.elapsed();
        let inspection_key = (s.section_plane.map(f32::to_bits), s.matcap.enabled());
        if self.inspection_key != Some(inspection_key) {
            self.taa.reset();
            self.prepass_key = None;
            self.inspection_key = Some(inspection_key);
        }
        // No sync since the last frame: what moved then has stopped, and its motion
        // vectors go back to zero.
        if self.scene.sync_epoch == self.rendered_epoch {
            self.scene.settle();
        }
        if view.mode == DisplayMode::Wireframe {
            self.scene.build_wire();
        }
        let scene_change = if shaded && (self.ibl.needs_update(s) || self.probes.needs_update(s.probes.as_deref())) {
            taa::SceneChange::Changed
        } else if self.scene.moving() {
            taa::SceneChange::Moving
        } else if self.scene.geometry_generation != self.rendered_generation {
            taa::SceneChange::Changed
        } else {
            taa::SceneChange::None
        };
        let bounds = self.scene_bounds();
        let shadows_on = shaded && s.shadows && bounds.is_some();
        let contact_shadows_on = shadows_on && s.contact_shadows && s.contact_shadow_distance > 0.0;
        // While shadows are off the maps are kept as they are: nothing draws into them,
        // so their cache keys still say what they hold when shadows come back on.
        let shadow_started = Instant::now();
        if shadows_on {
            self.ensure_shadows(shadow_size(s));
        }
        frame_setup += shadow_started.elapsed();
        let colored_shadows = shadows_on && self.scene.has_transmission();
        if self.shadows.as_mut().is_some_and(|shadows| shadows.set_colored(&self.device, colored_shadows)) {
            self.shadow_generation += 1;
        }

        let mut projection = projection(view.camera, size.0, size.1);
        let unjittered = to_f32(&(projection * view.camera.view_matrix()));
        // The temporal filter is separate from FXAA: AA uses a short moving history,
        // while accumulation refines a still view to the requested sample count.
        let wants_taa = view.sample.is_none()
            && !matches!(view.mode, DisplayMode::Wireframe | DisplayMode::HiddenLine | DisplayMode::XRay)
            && (s.temporal_antialiasing || s.accumulate);
        let taa_frame = if wants_taa {
            self.ensure_taa();
            let target = if s.accumulate { s.accumulation_samples.max(1) } else { taa::STEADY_FRAMES };
            Some(self.taa.begin(&unjittered, view.continuing, s.temporal_antialiasing, target, scene_change))
        } else {
            self.taa.reset();
            None
        };
        let jitter_sample = view.sample.or(taa_frame.and_then(|f| f.jitter));
        if let Some(sample) = jitter_sample {
            // A sub-pixel offset in clip space (scaled by w, so it is the same in pixels
            // at every depth); the first sample is the pixel centre.
            let (jx, jy) = if sample == 0 { (0.0, 0.0) } else { (halton(sample, 2) - 0.5, halton(sample, 3) - 0.5) };
            let jitter = Mat4x4d::from_rows([
                [1.0, 0.0, 0.0, 2.0 * jx / f64::from(size.0)],
                [0.0, 1.0, 0.0, -2.0 * jy / f64::from(size.1)],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ]);
            projection = jitter * projection;
        }
        let view_proj = projection * view.camera.view_matrix();
        let inverse = invert(view_proj).unwrap_or(view_proj);
        let vp = to_f32(&view_proj);
        let light = sun_direction(s);
        let fit = match (shadows_on, bounds) {
            (true, Some(bounds)) => {
                let light64 = light.map(f64::from);
                shadows::fit(
                    view.camera,
                    &view.camera.projection_matrix(size.0 as i32, size.1 as i32),
                    light64,
                    bounds,
                    shadow_size(s),
                    f64::from(s.shadow_bias / DEFAULT_SHADOW_BIAS),
                )
            }
            _ => shadows::Fit::default(),
        };
        let planes = frustum_planes(&vp);
        let view_matrix = to_f32(&view.camera.view_matrix());
        let proj_f32 = to_f32(&projection);
        let light_frame = self.lights.update(
            &self.device,
            &self.queue,
            &self.pipelines.cascade_layout,
            &self.scene.lights,
            self.scene.lights_generation,
            [view.camera.position.x() as f32, view.camera.position.y() as f32, view.camera.position.z() as f32],
            &view_matrix,
            &proj_f32,
            &planes,
            size,
            light_shadow_size(s),
            shaded && view.lights,
        );
        // FXAA only for a view without the temporal filter (the offline samples average
        // instead).
        let fxaa = s.antialiasing && view.sample.is_none() && taa_frame.is_none();
        let background = s.background_color;
        let contrast =
            if 0.2126 * background[0] + 0.7152 * background[1] + 0.0722 * background[2] > 0.5 { 0.12 } else { 0.85 };
        let eye = view.camera.position;
        let forward = view.camera.direction();
        let sky_right = view.camera.right();
        let sky_up = view.camera.up();
        let bloom_levels = self.targets.as_ref().map_or(1, |t| t.bloom_mips.len()) as f32;
        self.probes.prepare(&self.queue, s.probes.as_deref());
        self.refresh_gpu_tables();
        let uniform = FrameUniform {
            view_proj: vp,
            inv_view_proj: to_f32(&inverse),
            view: view_matrix,
            proj: proj_f32,
            inv_proj: to_f32(&invert(projection).unwrap_or(projection)),
            cascades: fit.matrices,
            eye: [eye.x() as f32, eye.y() as f32, eye.z() as f32, 1.0],
            light_dir: [light[0], light[1], light[2], 0.0],
            light_color: v4(s.sun_color.map(|c| c * s.sun_intensity)),
            sky: v4(s.sky_color),
            horizon: v4(s.horizon_color),
            ground: [s.ground_color[0], s.ground_color[1], s.ground_color[2], f32::from(u8::from(s.show_ground))],
            selected_color: v4(s.selected_face_color),
            locked_color: v4(s.locked_face_color),
            background: [background[0], background[1], background[2], f32::from(u8::from(!s.transparent_background))],
            wire_color: [contrast, contrast, contrast, 1.0],
            params0: [s.default_roughness, s.default_metalness, s.ambient_intensity, s.exposure],
            params1: [
                match view.mode {
                    DisplayMode::Solid => 1.0,
                    DisplayMode::HiddenLine => 2.0,
                    DisplayMode::XRay => 3.0,
                    DisplayMode::Monochrome if s.realistic_shading => 5.0,
                    DisplayMode::Monochrome => 4.0,
                    DisplayMode::Material | DisplayMode::Wireframe => 0.0,
                },
                f32::from(u8::from(
                    s.environment
                        .as_ref()
                        .map_or(s.procedural_sky || s.atmosphere, |environment| environment.show_background),
                )),
                (s.handle_radius + 2.0) * 2.0,
                view.outline_width as f32,
            ],
            viewport: [size.0 as f32, size.1 as f32, 1.0 / size.0 as f32, 1.0 / size.1 as f32],
            sun_color: v4(s.sun_color),
            forward: [forward.x() as f32, forward.y() as f32, forward.z() as f32, 0.0],
            sky_right: [sky_right.x() as f32, sky_right.y() as f32, sky_right.z() as f32, 0.0],
            sky_up: [sky_up.x() as f32, sky_up.y() as f32, sky_up.z() as f32, 0.0],
            cascade_splits: fit.splits,
            cascade_texel: fit.texel,
            cascade_bias: fit.bias,
            shadow: [
                f32::from(u8::from(shadows_on) + u8::from(colored_shadows)),
                (s.shadow_bias / DEFAULT_SHADOW_BIAS).max(0.0),
                (s.shadow_softness * SHADOW_TAP_SPREAD).max(0.0),
                1.0 / shadow_size(s) as f32,
            ],
            effects: [f32::from(u8::from(ao_on)), s.ao_strength, s.ao_radius.max(1.0), ibl::SPECULAR_MIPS as f32],
            post: [
                match s.color_grading.tone_map.unwrap_or(view.tonemapper) {
                    Tonemapper::Aces => 0.0,
                    Tonemapper::Agx => 1.0,
                    Tonemapper::KhronosNeutral => 2.0,
                    Tonemapper::TonyMcMapface => 3.0,
                    Tonemapper::None => 4.0,
                },
                if bloom_on { s.bloom_intensity / bloom_levels } else { 0.0 },
                s.bloom_threshold,
                BLOOM_KNEE,
            ],
            misc: [
                f32::from(u8::from(fxaa)),
                1.0,
                view.sample.unwrap_or(0) as f32,
                taa_frame.map_or(view.sample.unwrap_or(0) as f32, |f| f.noise as f32),
            ],
            dof: match s.depth_of_field {
                Some(d) if d.radius > 0.0 => [d.focus_distance, d.focus_range, d.radius, 0.0],
                _ => [0.0; 4],
            },
            lights: light_frame.lights,
            cluster: light_frame.cluster,
            point_shadow: [
                light_frame.point_shadow[0],
                light_frame.point_shadow[1],
                light_frame.point_shadow[2],
                (s.shadow_bias / DEFAULT_SHADOW_BIAS).max(0.0),
            ],
            // As GL: contact shadows only with the sun's shadows.
            contact: [
                f32::from(u8::from(contact_shadows_on)),
                s.contact_shadow_distance,
                s.contact_shadow_samples.max(1.0),
                0.0,
            ],
            reflection: [
                if ssr_on { s.reflection_strength } else { 0.0 },
                s.reflection_distance.max(1.0),
                s.reflection_samples.max(1.0),
                f32::from(u8::from(taa_frame.is_some() || view.sample.is_some())),
            ],
            taa: match taa_frame {
                Some(f) => [1.0, f.weight, f32::from(u8::from(ssr_on)), f.spread],
                None => [0.0, 1.0, 0.0, 1.0],
            },
            view_proj_unjittered: unjittered,
            prev_view_proj: taa_frame.map_or(unjittered, |f| f.previous),
            // Under the temporal filter each frame turns its slice, so one per frame adds
            // up to many as the history fills; alone, three keep the noise down.
            grading: [
                s.color_grading.contrast,
                s.color_grading.saturation,
                f32::from(u8::from(s.indirect_occlusion)),
                s.xray_opacity.clamp(0.0, 1.0),
            ],
            white_balance: v4(s.color_grading.white_balance()),
            lens_effects: [
                s.lens_effects.vignette,
                s.lens_effects.vignette_softness,
                s.lens_effects.grain,
                s.lens_effects.grain_size,
            ],
            lens_fringe: [s.lens_effects.chromatic_aberration, s.lens_frame as f32, 0., 0.],
            section_plane: s.section_plane,
            fog: s.fog,
            surface_grid: s.surface_grid.parameters(),
            matcap: [
                if view.mode == DisplayMode::Wireframe { 0.0 } else { s.matcap as u32 as f32 },
                view.camera.orthographic_height.unwrap_or(0.0) as f32,
                view.camera.up().z() as f32,
                f32::from(u8::from(view.camera.orthographic_height.is_some())),
            ],
            cavity: [
                if view.mode != DisplayMode::Wireframe && s.cavity { 1.0 } else { 0.0 },
                s.cavity_radius.clamp(1.0, 12.0),
                s.cavity_ridge.clamp(0.0, 2.0),
                s.cavity_valley.clamp(0.0, 2.0),
            ],
            cascade_depth_range: fit.depth_range,
            local_probes: [s.probes.as_ref().map_or(0, |p| p.probes().len()) as f32, 0.0, 0.0, 0.0],
            environment: s
                .environment
                .as_ref()
                .map_or([0.0, 0.0, 0.0, f32::from(u8::from(s.atmosphere))], |environment| {
                    [1.0, environment.intensity, environment.rotation_degrees.to_radians(), 0.0]
                }),
            ao: [
                if ao_full_resolution(size) { 1.0 } else { 2.0 },
                if taa_frame.is_some() { 1.0 } else { 3.0 },
                0.0,
                0.0,
            ],
            table_objects: range_words(self.table_ranges.objects),
            table_materials: range_words(self.table_ranges.materials),
            table_probes: range_words(self.table_ranges.probes),
            table_lights: range_words(self.table_ranges.lights),
            table_clusters: range_words(self.table_ranges.clusters),
            table_light_indices: range_words(self.table_ranges.light_indices),
        };
        self.queue.write_buffer(&self.frame_buffer, 0, bytemuck::bytes_of(&uniform));
        let overlay = self.write_overlay(view);
        let frame_group = self.frame_group();
        if self.ibl.prepare_environment(&self.device, &self.queue, s.environment.as_ref()) {
            self.lighting_group = None;
        }
        let needs_refraction = shaded && self.scene.has_transmission();
        let targets = self.targets.as_mut().expect("made above");
        if needs_refraction != targets.opaque_copy.is_some() {
            targets.opaque_copy = needs_refraction.then(|| {
                let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("opaque HDR for refraction"),
                    size: targets.hdr_texture.size(),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: HDR_FORMAT,
                    usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                let view = texture.create_view(&Default::default());
                (texture, view)
            });
            self.lighting_group = None;
        }
        let group_started = Instant::now();
        let (lighting_group, sky_lighting_group) = self.lighting_group(direct_solid_depth);
        frame_setup += group_started.elapsed();
        let mut stats = FrameStats { lights: light_frame.lights[0] as u32, ..FrameStats::default() };
        let mut timer = if self.profiling { self.timer.take() } else { None };
        if let Some(timer) = &mut timer {
            timer.begin();
        }
        let command_started = Instant::now();
        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("render_wgpu frame") });

        let timing_slot = if output == FrameOutput::Display {
            self.frame_timer.as_mut().and_then(|timer| timer.reserve(&self.device))
        } else {
            None
        };
        if let Some(index) = timing_slot {
            self.frame_timer.as_ref().expect("reserved").marker(&mut encoder, index, true);
        }
        if shaded {
            stats.environment_rebuilt = self.ibl.update(&mut encoder, &frame_group, s);
        }

        // Shadow cascades whose matrix or casters changed.
        if shadows_on {
            let hidden = self.scene.hidden_generation;
            let materials = self.scene.materials_generation;
            let textures = self.scene.textures_generation;
            let shadows = self.shadows.as_mut().expect("made above");
            for (i, matrix) in fit.matrices.iter().enumerate() {
                let cascade_planes = frustum_planes(matrix);
                // Walked twice (the key, then the draws if it changed) rather than collected:
                // most frames only hash.
                let casters = || {
                    self.scene
                        .chunks
                        .iter()
                        .filter(|(_, c)| c.vertex_buffer.is_some() && !outside(&cascade_planes, c.bounds))
                };
                let key = shadows::cascade_key(
                    matrix,
                    casters().map(|(k, c)| (*k, c.shadow_generation(textures))),
                    hidden,
                    materials,
                );
                if !shadows.claim(&self.queue, i, key, matrix) {
                    continue;
                }
                stats.cascades_drawn += 1;
                let depth = wgpu::RenderPassDepthStencilAttachment {
                    view: shadows.layer(i),
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                };
                let mut rp = pass(
                    &mut encoder,
                    "shadow cascade",
                    &[],
                    Some(depth),
                    timer.as_mut().and_then(|t| t.writes("shadows")),
                );
                rp.set_bind_group(0, &frame_group, &[]);
                rp.set_bind_group(2, &shadows.uniform_group, &[shadows::Shadows::offset(i)]);
                // Every opaque surface of a chunk in one call; masked ones per material,
                // as their holes come from the texture.
                rp.set_pipeline(&self.pipelines.shadow_opaque);
                rp.set_bind_group(1, self.scene.texture_bind_group(0), &[]);
                for (_, chunk) in casters() {
                    let (Some(vb), Some(ib)) = (&chunk.vertex_buffer, &chunk.index_buffer) else {
                        continue;
                    };
                    rp.set_vertex_buffer(0, vb.slice(..));
                    rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    if chunk.single_sided_opaque {
                        for draw in chunk.draws.iter().filter(|draw| draw.phase == Phase::Opaque) {
                            rp.set_pipeline(if self.scene.single_sided(draw.material) {
                                &self.pipelines.shadow_single
                            } else {
                                &self.pipelines.shadow_opaque
                            });
                            rp.draw_indexed(draw.indices.clone(), 0, draw.material..draw.material + 1);
                            stats.draws += 1;
                        }
                    } else if !chunk.opaque.is_empty() {
                        rp.set_pipeline(&self.pipelines.shadow_opaque);
                        rp.draw_indexed(chunk.opaque.clone(), 0, 0..1);
                        stats.draws += 1;
                    }
                }
                rp.set_pipeline(&self.pipelines.shadow_masked);
                for (_, chunk) in casters() {
                    let (Some(vb), Some(ib)) = (&chunk.vertex_buffer, &chunk.index_buffer) else {
                        continue;
                    };
                    let mut masked = chunk.draws.iter().filter(|d| d.phase == Phase::Masked).peekable();
                    if masked.peek().is_none() {
                        continue;
                    }
                    rp.set_vertex_buffer(0, vb.slice(..));
                    rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    for draw in masked {
                        rp.set_bind_group(1, self.scene.texture_bind_group(draw.material), &[]);
                        rp.draw_indexed(draw.indices.clone(), 0, draw.material..draw.material + 1);
                        stats.draws += 1;
                    }
                }
                drop(rp);
                if let Some(colored) = &shadows.colored {
                    let depth = wgpu::RenderPassDepthStencilAttachment {
                        view: &colored.depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    };
                    let mut transmission = pass(
                        &mut encoder,
                        "sun transmission",
                        &[color(&colored.layers[i], wgpu::LoadOp::Clear(wgpu::Color::WHITE))],
                        Some(depth),
                        timer.as_mut().and_then(|timer| timer.writes("colored shadows")),
                    );
                    transmission.set_pipeline(&self.pipelines.shadow_colored);
                    transmission.set_bind_group(0, &frame_group, &[]);
                    transmission.set_bind_group(2, &shadows.uniform_group, &[shadows::Shadows::offset(i)]);
                    for (_, chunk) in casters() {
                        let (Some(vb), Some(ib)) = (&chunk.vertex_buffer, &chunk.index_buffer) else {
                            continue;
                        };
                        transmission.set_vertex_buffer(0, vb.slice(..));
                        transmission.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                        for draw in chunk.draws.iter().filter(|draw| draw.phase == Phase::Refractive) {
                            transmission.set_bind_group(1, self.scene.texture_bind_group(draw.material), &[]);
                            transmission.draw_indexed(draw.indices.clone(), 0, draw.material..draw.material + 1);
                            stats.draws += 1;
                        }
                    }
                }
            }
        }

        stats.sun_shadow_draws = stats.draws;

        // Light cube faces whose light or casters changed.
        if let Some(cubes) = self.lights.shadows.as_mut() {
            let hidden = self.scene.hidden_generation;
            let materials = self.scene.materials_generation;
            let textures = self.scene.textures_generation;
            let mut near = Vec::new();
            for &(slot, index) in &self.lights.shadowed {
                let light = &self.scene.lights[index];
                let position = [light.position.x() as f32, light.position.y() as f32, light.position.z() as f32];
                // The six faces together see no further than the box round the light.
                let reach = light.range.max(2.0 * lights::SHADOW_NEAR);
                near.clear();
                near.extend(self.scene.chunks.iter().filter(|(_, c)| {
                    let (lo, hi) = c.bounds;
                    c.vertex_buffer.is_some()
                        && (0..3).all(|axis| lo[axis] <= position[axis] + reach && hi[axis] >= position[axis] - reach)
                }));
                for face in 0..6 {
                    if !lights::face_reached(face, light.spot) {
                        continue;
                    }
                    let matrix = lights::face_matrix(face, position, light.range);
                    let face_planes = frustum_planes(&matrix);
                    let casters = || near.iter().copied().filter(|(_, c)| !outside(&face_planes, c.bounds));
                    let key = lights::face_key(
                        light,
                        face,
                        casters().map(|(k, c)| (*k, c.shadow_generation(textures))),
                        hidden,
                        materials,
                    );
                    if !cubes.claim(slot, face, key, &matrix) {
                        continue;
                    }
                    stats.light_faces_drawn += 1;
                    let depth = wgpu::RenderPassDepthStencilAttachment {
                        view: cubes.face(slot, face),
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    };
                    let mut rp = pass(
                        &mut encoder,
                        "light shadow",
                        &[],
                        Some(depth),
                        timer.as_mut().and_then(|t| t.writes("light shadows")),
                    );
                    rp.set_bind_group(0, &frame_group, &[]);
                    rp.set_bind_group(2, &cubes.uniform_group, &[lights::CubeShadows::offset(slot, face)]);
                    for (_, chunk) in casters() {
                        let (Some(vb), Some(ib)) = (&chunk.vertex_buffer, &chunk.index_buffer) else {
                            continue;
                        };
                        rp.set_vertex_buffer(0, vb.slice(..));
                        rp.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                        if !chunk.opaque.is_empty() {
                            rp.set_pipeline(&self.pipelines.cube_opaque);
                            rp.set_bind_group(1, self.scene.texture_bind_group(0), &[]);
                            if chunk.single_sided_opaque {
                                for draw in chunk.draws.iter().filter(|draw| draw.phase == Phase::Opaque) {
                                    rp.set_pipeline(if self.scene.single_sided(draw.material) {
                                        &self.pipelines.cube_single
                                    } else {
                                        &self.pipelines.cube_opaque
                                    });
                                    rp.draw_indexed(draw.indices.clone(), 0, draw.material..draw.material + 1);
                                    stats.draws += 1;
                                }
                            } else {
                                rp.draw_indexed(chunk.opaque.clone(), 0, 0..1);
                                stats.draws += 1;
                            }
                        }
                        for draw in chunk.draws.iter().filter(|d| d.phase == Phase::Masked) {
                            rp.set_pipeline(&self.pipelines.cube_masked);
                            rp.set_bind_group(1, self.scene.texture_bind_group(draw.material), &[]);
                            rp.draw_indexed(draw.indices.clone(), 0, draw.material..draw.material + 1);
                            stats.draws += 1;
                        }
                    }
                }
            }
            cubes.send_matrices(&self.queue);
        }

        stats.light_shadow_draws = stats.draws - stats.sun_shadow_draws;

        // Nearest first, which lets the depth test drop what is hidden; blended surfaces
        // are drawn from the far end. The key settles ties, so the picture never depends
        // on the order of the hash map.
        let mut visible: Vec<(f64, scene::ChunkKey, &scene::Chunk)> = self
            .scene
            .chunks
            .iter()
            .filter(|(_, c)| {
                let out = outside(&planes, c.bounds);
                if out {
                    stats.chunks_culled += 1;
                }
                !out && c.vertex_buffer.is_some()
            })
            .map(|(key, c)| {
                let (lo, hi) = c.bounds;
                let middle = |axis: usize| (f64::from(lo[axis]) + f64::from(hi[axis])) / 2.0;
                let centre = Vec3d::new(middle(0), middle(1), middle(2));
                (crate::math::vec::dot(centre - eye, forward), *key, c)
            })
            .collect();
        visible.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let visible: Vec<&scene::Chunk> = visible.into_iter().map(|(_, _, c)| c).collect();
        let visible_phases =
            visible.iter().flat_map(|chunk| &chunk.draws).fold(0u8, |mask, draw| mask | (1 << draw.phase as u8));
        let has_phase = |phase: Phase| visible_phases & (1 << phase as u8) != 0;
        let has_opaque_or_masked = has_phase(Phase::Opaque) || has_phase(Phase::Masked);
        stats.chunks_drawn = visible.len() as u32;
        if self.textured {
            self.used_materials = self.scene.materials_of(visible.iter().copied());
        }
        // A selection click, a hover or a light edit with a still camera changes only
        // the shading: the prepass targets and the occlusion still hold, and are kept.
        // In the unlit Solid view, a zero-width outline and no temporal, matcap, or
        // depth-of-field effect need only forward depth. Let the forward pass write it
        // directly instead of rasterizing the whole scene a second time into the gbuffer.
        let prepass_key = (!matches!(view.mode, DisplayMode::Wireframe | DisplayMode::XRay) && !direct_solid_depth)
            .then(|| {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                for v in vp
                    .iter()
                    .flatten()
                    .chain(uniform.ao.iter())
                    .chain(uniform.section_plane.iter())
                    .chain([f32::from(u8::from(s.matcap.enabled()))].iter())
                    .chain([uniform.misc[3], s.ao_radius].iter())
                {
                    v.to_bits().hash(&mut hasher);
                }
                (
                    size,
                    view.mode == DisplayMode::HiddenLine,
                    self.target_generation,
                    self.scene.hidden_generation,
                    self.scene.materials_generation,
                    self.scene.textures_generation,
                    ao_on,
                )
                    .hash(&mut hasher);
                // Chunk generations are unique, so their sum names the set drawn.
                visible
                    .iter()
                    .fold(0u64, |sum, c| sum.wrapping_add(c.generation.wrapping_mul(0x9e37_79b9_7f4a_7c15)))
                    .hash(&mut hasher);
                hasher.finish()
            });
        let reuse_prepass = prepass_key.is_some() && prepass_key == self.prepass_key;
        let reuse_contact_prepass =
            self.gl_compat && contact_shadows_on && prepass_key.is_some() && prepass_key == self.contact_prepass_key;
        stats.prepass_cached = reuse_prepass;

        let targets = self.targets.as_ref().expect("made above");
        let p = &self.pipelines;
        let clear_depth = |view| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
            stencil_ops: None,
        };
        let keep_depth = |view| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
            stencil_ops: None,
        };
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        // `depth_only`: the prepass needs a material for masked holes, normal maps and
        // imported face rules; ordinary opaque surfaces are one call. It also reads last
        // frame's positions (second vertex buffer) for the motion target.
        let draw_phase = |pass: &mut wgpu::RenderPass<'static>,
                          phases: &[Phase],
                          wire: bool,
                          depth_only: bool,
                          stats: &mut FrameStats| {
            // Many draws share a texture group, and all share the white fallback while
            // their textures load.
            let mut bound = None;
            let mut bind = |pass: &mut wgpu::RenderPass<'_>, slot| {
                let group = self.scene.texture_bind_group(slot);
                if bound != Some(group) {
                    pass.set_bind_group(1, group, &[]);
                    bound = Some(group);
                }
            };
            for chunk in &visible {
                let (Some(vb), Some(ib)) = (&chunk.vertex_buffer, &chunk.index_buffer) else {
                    continue;
                };
                pass.set_vertex_buffer(0, vb.slice(..));
                if depth_only {
                    // Last frame's positions: the chunk's own where nothing moved.
                    pass.set_vertex_buffer(1, chunk.previous_buffer.as_ref().unwrap_or(vb).slice(..));
                }
                if wire {
                    let Some(wb) = &chunk.wire_buffer else {
                        continue;
                    };
                    bind(pass, 0);
                    pass.set_index_buffer(wb.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..chunk.wire_count, 0, 0..1);
                    stats.draws += 1;
                    continue;
                }
                pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                if depth_only && !chunk.plain.is_empty() {
                    bind(pass, 0);
                    pass.draw_indexed(chunk.plain.clone(), 0, 0..1);
                    stats.draws += 1;
                }
                let merged = |d: &&scene::Draw| depth_only && d.phase == Phase::Opaque && !d.prepass_material;
                for draw in chunk.draws.iter().filter(|d| phases.contains(&d.phase)).filter(|d| !merged(d)) {
                    bind(pass, draw.material);
                    pass.draw_indexed(draw.indices.clone(), 0, draw.material..draw.material + 1);
                    stats.draws += 1;
                }
            }
        };

        // The see-through draws of the phases `wanted` takes, farthest first.
        let panes = |wanted: &dyn Fn(Phase) -> bool| {
            let mut panes: Vec<(f64, &scene::Chunk, &scene::Draw)> = visible
                .iter()
                .flat_map(|chunk| chunk.draws.iter().map(move |draw| (*chunk, draw)))
                .filter(|(_, draw)| wanted(draw.phase))
                .filter_map(|(chunk, draw)| {
                    let at = Vec3d::from_array(draw.pane_center?.map(f64::from));
                    Some((crate::math::vec::dot(at - eye, forward), chunk, draw))
                })
                .collect();
            panes.sort_by(|a, b| b.0.total_cmp(&a.0));
            panes
        };
        let draw_pane =
            |pass: &mut wgpu::RenderPass<'static>, chunk: &scene::Chunk, draw: &scene::Draw, stats: &mut FrameStats| {
                let (Some(vb), Some(ib)) = (&chunk.vertex_buffer, &chunk.index_buffer) else {
                    return;
                };
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.set_bind_group(1, self.scene.texture_bind_group(draw.material), &[]);
                pass.draw_indexed(draw.indices.clone(), 0, draw.material..draw.material + 1);
                stats.draws += 1;
            };

        // The overlay goes into the picture before FXAA in the shaded modes, so its lines
        // are smoothed as the GL renderer's are; straight into the output in wireframe.
        let draw_overlay = |encoder: &mut wgpu::CommandEncoder, into: &wgpu::TextureView| {
            let kept = self.overlay_kept_of.map(|(_, _, count)| count);
            if overlay.lines + overlay.points + kept.iter().sum::<u32>() == 0 {
                return;
            }
            let mut rp =
                pass(encoder, "overlay", &[color(into, wgpu::LoadOp::Load)], Some(keep_depth(&targets.depth)), None);
            rp.set_bind_group(0, &frame_group, &[]);
            for pass_index in 0..2 {
                rp.set_bind_group(1, &p.fade_groups[pass_index], &[]);
                // Axes and topology edges stay depth-tested. Only guides and handles show through.
                let lines = &self.overlay_lines;
                let all = [
                    (lines, 0..overlay.edges),
                    (&self.overlay_kept[0], 0..kept[0]),
                    (&self.overlay_kept[1], 0..kept[1]),
                    (lines, overlay.edges..overlay.before_section),
                    (&self.overlay_kept[2], 0..kept[2]),
                    (&self.overlay_kept[3], 0..kept[3]),
                    (lines, overlay.before_section..overlay.lines),
                ];
                let through = [(lines, overlay.depth..overlay.lines)];
                rp.set_pipeline(&p.lines[pass_index]);
                for (buffer, range) in if pass_index == 0 { &all[..] } else { &through[..] } {
                    if let (Some(buffer), false) = (buffer, range.is_empty()) {
                        rp.set_vertex_buffer(0, buffer.slice(..));
                        rp.draw(0..6, range.clone());
                    }
                }
                if let (Some(buffer), true) = (&self.overlay_kept[4], kept[4] > 0) {
                    rp.set_bind_group(1, &p.fade_groups[2 + pass_index], &[]);
                    rp.set_vertex_buffer(0, buffer.slice(..));
                    rp.draw(0..6, 0..kept[4]);
                    rp.set_bind_group(1, &p.fade_groups[pass_index], &[]);
                }
                if let (Some(buffer), true) = (&self.overlay_points, overlay.points > 0) {
                    rp.set_pipeline(&p.points[pass_index]);
                    rp.set_vertex_buffer(0, buffer.slice(..));
                    rp.draw(0..6, 0..overlay.points);
                }
            }
        };
        let fullscreen = |encoder: &mut wgpu::CommandEncoder,
                          label: &str,
                          into: &wgpu::TextureView,
                          load: wgpu::LoadOp<wgpu::Color>,
                          pipeline: &wgpu::RenderPipeline,
                          group: &wgpu::BindGroup,
                          writes: Option<wgpu::RenderPassTimestampWrites<'_>>| {
            draw_fullscreen(encoder, label, into, load, pipeline, &frame_group, group, writes);
        };

        if view.mode == DisplayMode::Wireframe {
            let bg = wgpu::Color {
                r: f64::from(background[0]),
                g: f64::from(background[1]),
                b: f64::from(background[2]),
                a: f64::from(f32::from(u8::from(!s.transparent_background))),
            };
            let mut rp = pass(
                &mut encoder,
                "wireframe",
                &[color(&targets.output_view, wgpu::LoadOp::Clear(bg))],
                Some(clear_depth(&targets.depth)),
                timer.as_mut().and_then(|t| t.writes("wireframe")),
            );
            rp.set_pipeline(&p.wire);
            rp.set_bind_group(0, &frame_group, &[]);
            draw_phase(&mut rp, &[], true, false, &mut stats);
            drop(rp);
            draw_overlay(&mut encoder, &targets.output_view);
        } else {
            if !reuse_prepass && !direct_solid_depth {
                let colors =
                    [color(&targets.ids, clear), color(&targets.normals, clear), color(&targets.motion, clear)];
                let mut rp = pass(
                    &mut encoder,
                    "prepass",
                    &colors,
                    Some(clear_depth(&targets.depth)),
                    timer.as_mut().and_then(|t| t.writes("prepass")),
                );
                let before = stats.draws;
                let prepass_has_geometry = if s.matcap.enabled() || view.mode == DisplayMode::HiddenLine {
                    visible_phases != 0
                } else {
                    has_opaque_or_masked
                };
                if view.mode != DisplayMode::XRay && prepass_has_geometry {
                    rp.set_pipeline(&p.prepass);
                    rp.set_bind_group(0, &frame_group, &[]);
                    draw_phase(
                        &mut rp,
                        if s.matcap.enabled() || view.mode == DisplayMode::HiddenLine {
                            &[Phase::Opaque, Phase::Masked, Phase::Blended, Phase::Refractive]
                        } else {
                            &[Phase::Opaque, Phase::Masked]
                        },
                        false,
                        true,
                        &mut stats,
                    );
                }
                stats.prepass_draws = stats.draws - before;
            }
            if self.gl_compat && contact_shadows_on && !reuse_contact_prepass {
                let contact_depth = targets.contact_depth.as_ref().expect("GL contact depth target");
                // Read the regular depth target in the forward pass while writing to a
                // separate depth attachment here; GLES/WebGL reject sampling an image
                // that is attached to the current render pass.
                let colors = [
                    color(&targets.ids, wgpu::LoadOp::Load),
                    color(&targets.normals, wgpu::LoadOp::Load),
                    color(&targets.motion, wgpu::LoadOp::Load),
                ];
                let mut rp =
                    pass(&mut encoder, "contact shadow depth prepass", &colors, Some(clear_depth(contact_depth)), None);
                rp.set_pipeline(&p.prepass);
                rp.set_bind_group(0, &frame_group, &[]);
                let before = stats.draws;
                draw_phase(&mut rp, &[Phase::Opaque, Phase::Masked], false, true, &mut stats);
                stats.contact_prepass_draws = stats.draws - before;
            }
            if ao_on && !reuse_prepass && has_opaque_or_masked {
                fullscreen(
                    &mut encoder,
                    "gtao",
                    &targets.ao_raw,
                    clear,
                    &p.gtao,
                    &targets.gtao_group,
                    timer.as_mut().and_then(|t| t.writes("ao")),
                );
                fullscreen(
                    &mut encoder,
                    "ao denoise",
                    &targets.ao,
                    clear,
                    &p.denoise,
                    &targets.denoise_group,
                    timer.as_mut().and_then(|t| t.writes("ao")),
                );
            }
            {
                // Safari's WebGPU loses the prepass depth when the forward pass
                // attaches it read-only; there we sample its copy while preserving
                // depth testing against the writable original. WebGL samples the
                // separate contact-shadow prepass to avoid attachment feedback.
                let forward_depth = if let Some(msaa) = &targets.msaa {
                    wgpu::RenderPassDepthStencilAttachment {
                        view: &msaa.depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }
                } else if direct_solid_depth {
                    clear_depth(&targets.depth)
                } else if let Some((copy, _)) = &targets.depth_copy {
                    encoder.copy_texture_to_texture(
                        targets._depth_texture.as_image_copy(),
                        copy.as_image_copy(),
                        wgpu::Extent3d { width: targets.size.0, height: targets.size.1, depth_or_array_layers: 1 },
                    );
                    keep_depth(&targets.depth)
                } else {
                    wgpu::RenderPassDepthStencilAttachment { view: &targets.depth, depth_ops: None, stencil_ops: None }
                };
                let forward_colors = if let Some(msaa) = &targets.msaa {
                    vec![
                        color_resolve(&msaa.hdr, &targets.hdr, clear),
                        color_resolve(&msaa.reflectivity, &targets.reflectivity, clear),
                    ]
                } else {
                    vec![color(&targets.hdr, clear), color(&targets.reflectivity, clear)]
                };
                let mut rp = pass(
                    &mut encoder,
                    "forward",
                    &forward_colors,
                    Some(forward_depth.clone()),
                    timer.as_mut().and_then(|t| t.writes("forward")),
                );
                rp.set_bind_group(0, &frame_group, &[]);
                if view.mode == DisplayMode::HiddenLine
                    || s.show_ground
                    || s.environment
                        .as_ref()
                        .map_or(s.procedural_sky || s.atmosphere, |environment| environment.show_background)
                {
                    rp.set_pipeline(if msaa_on { &p.sky_msaa } else { &p.sky });
                    rp.set_bind_group(2, &sky_lighting_group, &[]);
                    rp.set_bind_group(1, self.scene.texture_bind_group(0), &[]);
                    rp.draw(0..3, 0..1);
                }
                if view.mode == DisplayMode::XRay {
                    if visible_phases != 0 {
                        rp.set_pipeline(if msaa_on { &p.blended_msaa } else { &p.blended });
                        rp.set_bind_group(2, &lighting_group, &[]);
                        draw_phase(
                            &mut rp,
                            &[Phase::Opaque, Phase::Masked, Phase::Blended, Phase::Refractive],
                            false,
                            false,
                            &mut stats,
                        );
                    }
                } else {
                    if has_opaque_or_masked {
                        rp.set_pipeline(if msaa_on {
                            &p.forward_msaa
                        } else if direct_solid_depth {
                            &p.forward_depth
                        } else {
                            &p.forward
                        });
                        rp.set_bind_group(2, &lighting_group, &[]);
                        draw_phase(&mut rp, &[Phase::Opaque, Phase::Masked], false, false, &mut stats);
                    }
                    // Glass refracts a copy of the opaque scene in layers of its own below;
                    // the views that make no such copy draw it among the blended surfaces.
                    let blended = panes(&|phase| {
                        phase == Phase::Blended || (phase == Phase::Refractive && targets.opaque_copy.is_none())
                    });
                    if !blended.is_empty() {
                        rp.set_pipeline(if msaa_on { &p.blended_msaa } else { &p.blended });
                        rp.set_bind_group(2, &lighting_group, &[]);
                        for (_, chunk, draw) in blended {
                            draw_pane(&mut rp, chunk, draw, &mut stats);
                        }
                    }
                }
                drop(rp);
                if view.mode != DisplayMode::XRay
                    && let Some((copy, _)) = &targets.opaque_copy
                {
                    let panes = panes(&|phase| phase == Phase::Refractive);
                    // Cap full-frame copies. In crowded scenes the farthest panes
                    // share the initial snapshot, and the nearest seven keep layers.
                    if !panes.is_empty() {
                        // The multisampled depth holds the opaque scene now: keep it.
                        let mut layer_depth = forward_depth.clone();
                        if let Some(ops) = &mut layer_depth.depth_ops {
                            ops.load = wgpu::LoadOp::Load;
                        }
                        const MAX_COPIES: usize = 8;
                        let first = panes.len().saturating_sub(MAX_COPIES - 1).max(1);
                        let groups = std::iter::once(&panes[..first]).chain(panes[first..].chunks(1));
                        for group in groups {
                            encoder.copy_texture_to_texture(
                                targets.hdr_texture.as_image_copy(),
                                copy.as_image_copy(),
                                targets.hdr_texture.size(),
                            );
                            let mut layer = pass(
                                &mut encoder,
                                "refractive layer",
                                &if let Some(msaa) = &targets.msaa {
                                    vec![
                                        color_resolve(&msaa.hdr, &targets.hdr, wgpu::LoadOp::Load),
                                        color_resolve(&msaa.reflectivity, &targets.reflectivity, wgpu::LoadOp::Load),
                                    ]
                                } else {
                                    vec![
                                        color(&targets.hdr, wgpu::LoadOp::Load),
                                        color(&targets.reflectivity, wgpu::LoadOp::Load),
                                    ]
                                },
                                Some(layer_depth.clone()),
                                timer.as_mut().and_then(|t| t.writes("refraction")),
                            );
                            layer.set_bind_group(0, &frame_group, &[]);
                            layer.set_bind_group(2, &lighting_group, &[]);
                            layer.set_pipeline(if msaa_on { &p.blended_msaa } else { &p.blended });
                            for (_, chunk, draw) in group {
                                draw_pane(&mut layer, chunk, draw, &mut stats);
                            }
                        }
                    }
                }
            }
            if ssr_on {
                fullscreen(
                    &mut encoder,
                    "ssr",
                    &targets.ssr,
                    clear,
                    &p.ssr,
                    &targets.ssr_group,
                    timer.as_mut().and_then(|t| t.writes("ssr")),
                );
            }
            // The temporal filter blends this frame into its history; what follows reads
            // the new history instead of the frame.
            let (resolve_group, bloom_source) = match (taa_frame, &targets.taa) {
                (Some(frame), Some(history)) => {
                    let mut rp = pass(
                        &mut encoder,
                        "taa",
                        &[color(&history.views[frame.write], clear), color(&history.meta[frame.write], clear)],
                        None,
                        timer.as_mut().and_then(|t| t.writes("taa")),
                    );
                    rp.set_pipeline(&p.taa);
                    rp.set_bind_group(0, &frame_group, &[]);
                    rp.set_bind_group(1, &history.taa_groups[frame.read], &[]);
                    rp.draw(0..3, 0..1);
                    drop(rp);
                    (&history.resolve_groups[frame.write], &history.bloom_groups[frame.write])
                }
                _ => (&targets.resolve_group, &targets.bloom_hdr_group),
            };
            if bloom_on {
                let mips = &targets.bloom_mips;
                fullscreen(
                    &mut encoder,
                    "bloom",
                    &mips[0],
                    clear,
                    &p.bloom_first,
                    bloom_source,
                    timer.as_mut().and_then(|t| t.writes("bloom")),
                );
                // Down the chain, each mip from the one above it; then back up, each adding
                // the tent-filtered mip below it.
                for (mip, source) in mips.iter().skip(1).zip(&targets.bloom_groups) {
                    fullscreen(
                        &mut encoder,
                        "bloom",
                        mip,
                        clear,
                        &p.bloom_down,
                        source,
                        timer.as_mut().and_then(|t| t.writes("bloom")),
                    );
                }
                for (mip, source) in mips.iter().zip(targets.bloom_groups.iter().skip(1)).rev() {
                    fullscreen(
                        &mut encoder,
                        "bloom",
                        mip,
                        wgpu::LoadOp::Load,
                        &p.bloom_up,
                        source,
                        timer.as_mut().and_then(|t| t.writes("bloom")),
                    );
                }
            }
            // Offline accumulation consumes HDR directly, including DOF and bloom.
            // Avoid resolving and blurring a display image that would be discarded.
            if output == FrameOutput::Display {
                // Straight into the output unless FXAA or an offline render's averaging reads
                // the picture afterwards.
                let direct = !fxaa && view.sample.is_none();
                let picture = if direct { &targets.output_view } else { &targets.ldr };
                fullscreen(
                    &mut encoder,
                    "resolve",
                    picture,
                    wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    &p.resolve,
                    resolve_group,
                    timer.as_mut().and_then(|t| t.writes("post")),
                );
                if !self.scene.sprite_draws.is_empty()
                    && let Some(buffer) = &self.scene.sprite_buffer
                {
                    let mut rp = pass(
                        &mut encoder,
                        "sprites",
                        &[color(picture, wgpu::LoadOp::Load)],
                        Some(keep_depth(&targets.depth)),
                        None,
                    );
                    rp.set_pipeline(&p.sprites);
                    rp.set_bind_group(0, &frame_group, &[]);
                    rp.set_vertex_buffer(0, buffer.slice(..));
                    for (material, range) in &self.scene.sprite_draws {
                        if let Some(group) = self.scene.base_texture_bind_group(*material) {
                            rp.set_bind_group(1, group, &[]);
                            rp.draw(0..6, range.clone());
                            stats.draws += 1;
                        }
                    }
                }
                draw_overlay(&mut encoder, picture);
                if !direct {
                    fullscreen(
                        &mut encoder,
                        "fxaa",
                        &targets.output_view,
                        wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        &p.fxaa,
                        &targets.fxaa_group,
                        timer.as_mut().and_then(|t| t.writes("post")),
                    );
                }
            }
        }
        if let Some(frame) = taa_frame {
            self.taa.finish(frame);
        }
        self.prepass_key = prepass_key;
        self.contact_prepass_key = if self.gl_compat && contact_shadows_on { prepass_key } else { None };
        self.rendered_epoch = self.scene.sync_epoch;
        self.rendered_generation = self.scene.geometry_generation;
        if let Some(timer) = &timer {
            timer.finish(&mut encoder);
        }
        if let Some(index) = timing_slot {
            self.frame_timer.as_ref().expect("reserved").finish(&mut encoder, index);
        }
        self.queue.submit([encoder.finish()]);
        stats.target_setup = target_setup;
        stats.frame_setup = frame_setup;
        stats.command_recording = command_started.elapsed();
        if let Some(index) = timing_slot {
            self.frame_timer.as_ref().expect("reserved").submitted(index);
        }
        if timer.is_some() {
            self.timer = timer;
        }
        stats.encode = started.elapsed();
        self.stats = stats;
    }

    /// Draws one more sample of an offline render (`view.sample` says which; 0 starts
    /// over) and leaves the average so far in [`Renderer::output`]. Each sample is a full
    /// frame with sub-pixel jitter and a turned depth-of-field disc. Scene-linear HDR
    /// radiance and coverage are averaged before exposure, tone mapping and dithering.
    pub fn accumulate(&mut self, view: &ViewParams<'_>) {
        let restart = view.sample.unwrap_or(0) == 0;
        let size = self.target_size(view);
        let index =
            if restart { 0 } else { self.accumulation.as_ref().filter(|a| a.size == size).map_or(0, |a| a.samples) };
        self.render_frame(&ViewParams { sample: Some(index), ..*view }, FrameOutput::HdrSample);
        let targets = self.targets.as_ref().expect("rendered");
        fn entry(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) }
        }
        // What a sample is averaged from: the frame's targets and the average so far.
        let from_sample = |views: &[wgpu::TextureView; 2]| {
            std::array::from_fn(|i| {
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("HDR sample and previous average"),
                    layout: &self.pipelines.resolve_layout,
                    entries: &[
                        entry(0, &targets.hdr),
                        entry(1, &targets.ids),
                        entry(2, &targets.depth),
                        entry(3, &targets.bloom_mips[0]),
                        entry(4, &self.tony_view),
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                        },
                        entry(8, &views[i]),
                        entry(9, &targets.ssr),
                        entry(10, &self.matcap_view),
                        entry(11, &targets.normals),
                        wgpu::BindGroupEntry {
                            binding: 12,
                            resource: wgpu::BindingResource::Sampler(&self.shadow_sampler),
                        },
                    ],
                })
            })
        };
        if self.accumulation.as_ref().is_none_or(|a| a.size != size) {
            let textures = std::array::from_fn(|_| {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("32-bit HDR average"),
                    size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.accumulation_format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                })
            });
            let views = std::array::from_fn(|i| textures[i].create_view(&Default::default()));
            let from_average = std::array::from_fn(|i| {
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("HDR average display"),
                    layout: &self.pipelines.accumulate_layout,
                    entries: &[
                        entry(4, &self.tony_view),
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                        },
                        entry(8, &views[i]),
                    ],
                })
            });
            self.accumulation = Some(Accumulation {
                size,
                generation: targets.generation,
                from_sample: from_sample(&views),
                textures,
                views,
                from_average,
                current: 0,
                samples: 0,
            });
        } else if let Some(average) = self.accumulation.as_mut().filter(|a| a.generation != targets.generation) {
            // Other effects brought new targets of the same size.
            average.from_sample = from_sample(&average.views);
            average.generation = targets.generation;
        }
        let average = self.accumulation.as_mut().expect("made above");
        average.samples = index + 1;
        let previous = average.current;
        let next = 1 - previous;
        let frame_group = &self.frame_group.as_ref().expect("rendered").1;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("progressive HDR average") });
        draw_fullscreen(
            &mut encoder,
            "HDR average",
            &average.views[next],
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            &self.pipelines.accumulate,
            frame_group,
            &average.from_sample[previous],
            None,
        );
        average.current = next;
        draw_fullscreen(
            &mut encoder,
            "progressive display",
            &targets.output_view,
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            &self.pipelines.accumulated,
            frame_group,
            &average.from_average[next],
            None,
        );
        self.queue.submit([encoder.finish()]);
    }

    /// Blocks until the GPU has finished everything submitted, for profiling.
    pub fn wait_idle(&self) {
        let _ = self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None });
    }

    /// Reads [`Renderer::output`] back as tightly packed RGBA8 rows, top to bottom.
    /// Blocking; for tests and image export.
    pub fn read_output(&self) -> Option<(u32, u32, Vec<u8>)> {
        let targets = self.targets.as_ref()?;
        let mut pixels = Vec::with_capacity(targets.size.0 as usize * targets.size.1 as usize * 4);
        self.read_texture_rows(&targets.output, targets.size, 4, |row| {
            pixels.extend_from_slice(row);
        })?;
        Some((targets.size.0, targets.size.1, pixels))
    }

    /// Releases offline sample history while keeping the resolved display output.
    pub fn release_accumulation(&mut self) {
        self.accumulation = None;
    }

    /// Reads the offline average as unassociated scene-linear RGBA, top row first.
    /// Exposure, white balance, grading, display curves and dithering are excluded.
    pub fn read_hdr(&self) -> Option<(u32, u32, Vec<f32>)> {
        let average = self.accumulation.as_ref()?;
        if average.samples == 0 {
            return None;
        }
        let mut pixels = Vec::with_capacity(average.size.0 as usize * average.size.1 as usize * 4);
        let mut push = |rgba: [f32; 4]| {
            let alpha = rgba[3].clamp(0.0, 1.0);
            pixels.extend(rgba[..3].iter().map(|v| if alpha > 1e-6 { v / alpha } else { 0.0 }));
            pixels.push(alpha);
        };
        let texture = &average.textures[average.current];
        // GL averages in half floats: it cannot render to 32-bit ones everywhere.
        if self.accumulation_format == wgpu::TextureFormat::Rgba16Float {
            self.read_texture_rows(texture, average.size, 8, |row| {
                for pixel in row.as_chunks::<8>().0 {
                    push(std::array::from_fn(|i| half::f16::from_le_bytes([pixel[i * 2], pixel[i * 2 + 1]]).to_f32()));
                }
            })?;
        } else {
            self.read_texture_rows(texture, average.size, 16, |row| {
                for pixel in row.as_chunks::<16>().0 {
                    push(std::array::from_fn(|i| {
                        f32::from_le_bytes(pixel[i * 4..i * 4 + 4].try_into().expect("four bytes"))
                    }));
                }
            })?;
        }
        Some((average.size.0, average.size.1, pixels))
    }

    fn read_texture_rows(
        &self,
        texture: &wgpu::Texture,
        (width, height): (u32, u32),
        bytes_per_pixel: u32,
        mut read_row: impl FnMut(&[u8]),
    ) -> Option<()> {
        let row = (width * bytes_per_pixel).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("render_wgpu readback"),
            size: u64::from(row) * u64::from(height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("render_wgpu readback") });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.wait_idle();
        let data = slice.get_mapped_range().ok()?;
        for y in 0..height {
            let start = y as usize * row as usize;
            read_row(&data[start..start + (width * bytes_per_pixel) as usize]);
        }
        drop(data);
        buffer.unmap();
        Some(())
    }
}

/// The `index`th value of the Halton sequence in the given base: a low-discrepancy
/// sequence, so every prefix of the jitter covers the pixel evenly (as GL's).
fn halton(index: u32, base: u32) -> f64 {
    let mut result = 0.0;
    let mut fraction = 1.0;
    let mut i = index;
    while i > 0 {
        fraction /= f64::from(base);
        result += fraction * f64::from(i % base);
        i /= base;
    }
    result
}

fn write_vertices(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &mut Option<wgpu::Buffer>,
    data: &[u8],
    usage: wgpu::BufferUsages,
) {
    if data.is_empty() {
        return;
    }
    let needed = data.len() as u64;
    if buffer.as_ref().is_none_or(|b| b.size() < needed) {
        *buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("render_wgpu overlay"),
            size: scene::grown(needed.next_power_of_two().max(1024), needed, device.limits().max_buffer_size),
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
    }
    queue.write_buffer(buffer.as_ref().expect("just made"), 0, data);
}

fn color(view: &wgpu::TextureView, load: wgpu::LoadOp<wgpu::Color>) -> Option<wgpu::RenderPassColorAttachment<'_>> {
    Some(wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
    })
}

fn color_resolve<'a>(
    view: &'a wgpu::TextureView,
    resolve_target: &'a wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> Option<wgpu::RenderPassColorAttachment<'a>> {
    Some(wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: Some(resolve_target),
        ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
    })
}

/// One fullscreen triangle into `into` with a pass of its own.
fn draw_fullscreen(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    into: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
    pipeline: &wgpu::RenderPipeline,
    frame_group: &wgpu::BindGroup,
    group: &wgpu::BindGroup,
    writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
) {
    let mut rp = pass(encoder, label, &[color(into, load)], None, writes);
    rp.set_pipeline(pipeline);
    rp.set_bind_group(0, frame_group, &[]);
    rp.set_bind_group(1, group, &[]);
    rp.draw(0..3, 0..1);
}

/// Begins a render pass, detached from the encoder's borrow.
fn pass(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    colors: &[Option<wgpu::RenderPassColorAttachment<'_>>],
    depth: Option<wgpu::RenderPassDepthStencilAttachment<'_>>,
    timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
) -> wgpu::RenderPass<'static> {
    encoder
        .begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: colors,
            depth_stencil_attachment: depth,
            timestamp_writes: timestamps,
            occlusion_query_set: None,
            multiview_mask: None,
        })
        .forget_lifetime()
}
