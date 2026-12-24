//! Windowless GPU checks of render paths that combine modes, phases and target changes.
//! No adapter is a failure rather than a passing skip.
use rysmo_renderer::material::Alpha;
use rysmo_renderer::material_pbr::ModelPbr;
use rysmo_renderer::math::vec::{Vec2f, Vec3d};
use rysmo_renderer::{
    Camera3d, DisplayMode, Image, Material, ObjectState, RenderSettings, Renderer, SceneSink, Tonemapper, Triangle,
    ViewParams,
};
use std::sync::Arc;

const SIDE: u32 = 128;

fn renderer() -> Renderer {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("A GPU/software adapter is required for this manual check");
    let backend = adapter.get_info().backend;
    let required_limits =
        if backend == wgpu::Backend::Gl { wgpu::Limits::downlevel_webgl2_defaults() } else { Default::default() };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_limits, ..Default::default() }))
            .unwrap();
    Renderer::new_for_backend(&device, &queue, backend)
}

/// A square facing up at height `z`, centred at (32, 32), `half` units to each side.
fn square(z: f64, half: f64, material: Option<usize>, color: [f32; 3], alpha: f32) -> Vec<Triangle> {
    let (lo, hi) = (32. - half, 32. + half);
    let p = [Vec3d::new(lo, lo, z), Vec3d::new(hi, lo, z), Vec3d::new(hi, hi, z), Vec3d::new(lo, hi, z)];
    let uv = [Vec2f::new(0., 0.), Vec2f::new(1., 0.), Vec2f::new(1., 1.), Vec2f::new(0., 1.)];
    [[0, 1, 2], [0, 2, 3]]
        .map(|i| Triangle {
            positions: i.map(|i| p[i]),
            normal: Vec3d::new(0., 0., 1.),
            corner_normals: None,
            uv: i.map(|i| uv[i]),
            material,
            corner_colors: None,
            color,
            alpha,
            surface_material: None,
            locked: false,
            selected: false,
            painted: true,
        })
        .to_vec()
}

fn paint(rgba: [u8; 4], alpha_mode: Alpha, transmission: f32) -> Material {
    let mut material = Material::new(format!("{rgba:?}"), Image::new(1, 1, rgba.to_vec()).unwrap());
    material.model_pbr = Some(Arc::new(ModelPbr { alpha_mode, transmission, metallic: 0., ..Default::default() }));
    material
}

/// Straight down on the squares, parallel projection.
fn top() -> Camera3d {
    let mut camera = Camera3d {
        position: Vec3d::new(32., 32., 140.),
        up_vector: Some(Vec3d::new(0., 1., 0.)),
        orthographic_height: Some(100.),
        ..Default::default()
    };
    camera.look_along(Vec3d::new(0., 0., -1.));
    camera
}

/// Every optional effect off, a black opaque background.
fn plain() -> RenderSettings {
    RenderSettings {
        accumulate: false,
        temporal_antialiasing: false,
        antialiasing: false,
        ambient_occlusion: false,
        shadows: false,
        show_axes: false,
        procedural_sky: false,
        background_color: [0.; 3],
        ..Default::default()
    }
}

fn view<'a>(camera: &'a Camera3d, settings: &'a RenderSettings, mode: DisplayMode) -> ViewParams<'a> {
    ViewParams {
        camera,
        size: (SIDE, SIDE),
        settings,
        mode,
        tonemapper: Tonemapper::None,
        points: &[],
        edges: &[],
        faded_edges: &[],
        profiles: &[],
        selected: &[],
        previews: &[],
        dashed: &[],
        axes: &[],
        section_edges: &[],
        guides: &[],
        world_bounds: None,
        outline_width: 0,
        sample: None,
        lights: true,
        continuing: false,
    }
}

fn center(renderer: &Renderer) -> [u8; 4] {
    let (width, height, pixels) = renderer.read_output().unwrap();
    pixels.as_chunks::<4>().0[(height / 2 * width + width / 2) as usize]
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_output_texture_survives_a_change_of_effects_at_the_same_size() {
    let mut renderer = renderer();
    renderer.scene.upsert(1, &square(0., 32., None, [1.; 3], 1.), ObjectState::default());
    renderer.scene.finish();
    let (camera, settings) = (top(), plain());
    renderer.render(&view(&camera, &settings, DisplayMode::Material));
    let texture = renderer.output().unwrap().clone();
    let occluded = RenderSettings { ambient_occlusion: true, ..settings.clone() };
    renderer.render(&view(&camera, &occluded, DisplayMode::Material));
    assert_eq!(renderer.output(), Some(&texture), "a host samples the output until its size changes");
    let sampled = RenderSettings { msaa: true, ..settings };
    renderer.render(&view(&camera, &sampled, DisplayMode::Material));
    assert_eq!(renderer.output(), Some(&texture), "a host samples the output until its size changes");
}
