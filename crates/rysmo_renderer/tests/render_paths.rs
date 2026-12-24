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
        kept_lines: [None; 4],
        moved_lines: None,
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

#[test]
#[ignore = "Manual GPU check"]
fn gpu_nearer_surface_wins_without_a_depth_prepass_attachment() {
    let mut renderer = renderer();
    renderer
        .scene
        .set_materials(&[paint([255, 0, 0, 255], Alpha::Opaque, 0.), paint([0, 255, 0, 255], Alpha::Opaque, 0.)]);
    // The near red square is drawn before the far green one.
    let mut triangles = square(20., 32., Some(0), [1.; 3], 1.);
    triangles.extend(square(0., 32., Some(1), [1.; 3], 1.));
    renderer.scene.upsert(1, &triangles, ObjectState::default());
    renderer.scene.finish();
    renderer.scene.load_textures_now();
    let camera = top();
    for (msaa, mode) in [
        (false, DisplayMode::Material),
        (true, DisplayMode::Material),
        (true, DisplayMode::Solid),
        (false, DisplayMode::Solid),
    ] {
        let settings = RenderSettings { msaa, ..plain() };
        renderer.render(&view(&camera, &settings, mode));
        let pixel = center(&renderer);
        assert!(
            pixel[0] > pixel[1].saturating_add(50),
            "{mode:?}, msaa {msaa}: the far surface covered the near one: {pixel:?}"
        );
    }
    // Overlay lines behind a surface stay behind it.
    let color = [0., 0., 1., 1.];
    let edges = [(Vec3d::new(0., 32., -10.), color), (Vec3d::new(64., 32., -10.), color)];
    let settings = plain();
    renderer.render(&ViewParams { edges: &edges, ..view(&camera, &settings, DisplayMode::Solid) });
    let pixel = center(&renderer);
    assert!(pixel[2] < 100, "an edge behind the surface shows through it: {pixel:?}");
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_glass_behind_a_wall_stays_hidden_with_msaa() {
    let mut renderer = renderer();
    renderer
        .scene
        .set_materials(&[paint([255, 0, 0, 255], Alpha::Opaque, 0.), paint([0, 255, 0, 255], Alpha::Opaque, 0.9)]);
    let mut triangles = square(20., 32., Some(0), [1.; 3], 1.);
    triangles.extend(square(0., 32., Some(1), [1.; 3], 1.));
    renderer.scene.upsert(1, &triangles, ObjectState::default());
    renderer.scene.finish();
    renderer.scene.load_textures_now();
    let camera = top();
    let mut pixels = Vec::new();
    for msaa in [false, true] {
        let settings = RenderSettings { msaa, ..plain() };
        renderer.render(&view(&camera, &settings, DisplayMode::Material));
        pixels.push(center(&renderer));
    }
    assert!((0..3).all(|c| pixels[0][c].abs_diff(pixels[1][c]) < 4), "glass drew over the wall: {pixels:?}");
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_scene_of_only_transparent_surfaces_draws_in_every_mode() {
    let mut renderer = renderer();
    renderer
        .scene
        .set_materials(&[paint([255, 255, 255, 255], Alpha::Blended, 0.), paint([255; 4], Alpha::Opaque, 0.9)]);
    let camera = top();
    for material in [0, 1] {
        renderer.scene.upsert(1, &square(0., 32., Some(material), [1.; 3], 0.5), ObjectState::default());
        renderer.scene.finish();
        renderer.scene.load_textures_now();
        for (msaa, mode) in [
            (false, DisplayMode::Material),
            (false, DisplayMode::Solid),
            (false, DisplayMode::Monochrome),
            (false, DisplayMode::XRay),
            (true, DisplayMode::Material),
            (true, DisplayMode::Solid),
        ] {
            for realistic_shading in [true, false] {
                let settings = RenderSettings { msaa, realistic_shading, ..plain() };
                renderer.render(&view(&camera, &settings, mode));
                let pixel = center(&renderer);
                assert!(pixel[0] > 30, "material {material}, {mode:?}, msaa {msaa}: nothing drawn: {pixel:?}");
            }
        }
    }
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_blended_surfaces_draw_back_to_front() {
    let mut renderer = renderer();
    renderer
        .scene
        .set_materials(&[paint([255, 0, 0, 255], Alpha::Blended, 0.), paint([0, 255, 0, 255], Alpha::Blended, 0.)]);
    let camera = top();
    for (near, far) in [(0, 1), (1, 0)] {
        let mut triangles = square(20., 32., Some(near), [1.; 3], 0.8);
        triangles.extend(square(0., 32., Some(far), [1.; 3], 0.8));
        renderer.scene.upsert(1, &triangles, ObjectState::default());
        renderer.scene.finish();
        renderer.scene.load_textures_now();
        let settings = plain();
        renderer.render(&view(&camera, &settings, DisplayMode::Solid));
        let pixel = center(&renderer);
        assert!(pixel[near] > pixel[far].saturating_add(50), "near {near} over far {far}: {pixel:?}");
    }
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_transparent_surface_lets_a_plain_background_through() {
    let mut renderer = renderer();
    renderer.scene.upsert(1, &square(0., 32., None, [0.; 3], 0.5), ObjectState::default());
    renderer.scene.finish();
    let camera = top();
    // Half-clear black over white is mid grey; the background is a display colour.
    for (mode, temporal_antialiasing) in
        [(DisplayMode::Solid, false), (DisplayMode::Solid, true), (DisplayMode::XRay, false)]
    {
        let settings = RenderSettings { background_color: [1.; 3], xray_opacity: 1., temporal_antialiasing, ..plain() };
        renderer.render(&view(&camera, &settings, mode));
        let pixel = center(&renderer);
        assert!(pixel[0].abs_diff(128) < 4, "{mode:?}: half-clear black over white: {pixel:?}");
    }
    // White over white stays white in X-ray.
    renderer.scene.upsert(1, &square(0., 32., None, [1.; 3], 1.), ObjectState::default());
    renderer.scene.finish();
    let settings = RenderSettings { background_color: [1.; 3], xray_opacity: 0.5, ..plain() };
    renderer.render(&view(&camera, &settings, DisplayMode::XRay));
    let pixel = center(&renderer);
    assert!(pixel[0] > 250, "white X-ray face darkened a white background: {pixel:?}");
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_monochrome_masked_faces_have_no_black_holes() {
    let mut renderer = renderer();
    renderer.scene.set_materials(&[paint([255, 255, 255, 0], Alpha::Masked, 0.), paint([255; 4], Alpha::Opaque, 0.)]);
    // A wall behind the masked face: the hole must show it or the face, never nothing.
    let mut triangles = square(20., 32., Some(0), [1.; 3], 1.);
    triangles.extend(square(0., 32., Some(1), [1.; 3], 1.));
    renderer.scene.upsert(1, &triangles, ObjectState::default());
    renderer.scene.finish();
    renderer.scene.load_textures_now();
    let camera = top();
    for realistic_shading in [false, true] {
        let settings = RenderSettings { realistic_shading, ..plain() };
        renderer.render(&view(&camera, &settings, DisplayMode::Monochrome));
        let pixel = center(&renderer);
        assert!(pixel[0] > 60, "realistic {realistic_shading}: a hole shows neither surface: {pixel:?}");
    }
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_streaming_settles_after_a_switch_to_an_untextured_mode() {
    let camera = top();
    for (mode, matcap) in [
        (DisplayMode::Material, rysmo_renderer::types::matcap::MatCap::Clay),
        (DisplayMode::Solid, Default::default()),
        (DisplayMode::Monochrome, Default::default()),
        (DisplayMode::Wireframe, Default::default()),
    ] {
        let mut renderer = renderer();
        let noise = (0..512 * 512 * 4).map(|i| if i % 4 == 3 { 255 } else { (i * 31 % 251) as u8 }).collect();
        renderer.scene.set_materials(&[Material::new("noise".into(), Image::new(512, 512, noise).unwrap())]);
        renderer.scene.upsert(1, &square(0., 32., Some(0), [1.; 3], 1.), ObjectState::default());
        renderer.scene.finish();
        let settings = plain();
        // The first frame finds the material, the second asks a worker for it.
        renderer.render(&view(&camera, &settings, DisplayMode::Material));
        renderer.render(&view(&camera, &settings, DisplayMode::Material));
        let settings = RenderSettings { matcap, ..settings };
        let start = std::time::Instant::now();
        loop {
            renderer.render(&view(&camera, &settings, mode));
            renderer.wait_idle();
            if !renderer.streaming() && renderer.converged() {
                break;
            }
            assert!(start.elapsed().as_secs() < 5, "{mode:?}, {matcap:?}: the view asks for frames for ever");
        }
    }
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_masked_shadow_follows_its_texture() {
    let mut renderer = renderer();
    // The host states the alpha mode, so it is known before the texture is resident.
    renderer.scene.set_materials(&[paint([255, 255, 255, 0], Alpha::Masked, 0.), paint([255; 4], Alpha::Opaque, 0.)]);
    let mut triangles = square(40., 20., Some(0), [1.; 3], 1.);
    triangles.extend(square(0., 60., Some(1), [1.; 3], 1.));
    renderer.scene.upsert(1, &triangles, ObjectState::default());
    renderer.scene.finish();
    let camera = top();
    let settings = RenderSettings { shadows: true, sun_elevation: 89., ..plain() };
    let start = std::time::Instant::now();
    let mut frames = 0;
    while frames < 3 || renderer.streaming() {
        renderer.render(&view(&camera, &settings, DisplayMode::Material));
        renderer.wait_idle();
        frames += 1;
        assert!(start.elapsed().as_secs() < 10);
    }
    let streamed = center(&renderer);
    let unshadowed = RenderSettings { shadows: false, ..settings };
    renderer.render(&view(&camera, &unshadowed, DisplayMode::Material));
    let lit = center(&renderer);
    assert!(lit[0].abs_diff(streamed[0]) < 6, "a clear texture still shadows: {streamed:?}, lit {lit:?}");
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_emptied_object_disappears_and_leaves_the_shadows_finite() {
    let mut renderer = renderer();
    renderer.scene.upsert(1, &square(0., 32., None, [1.; 3], 1.), ObjectState::default());
    renderer.scene.finish();
    let (camera, settings) = (top(), RenderSettings { shadows: true, ..plain() });
    renderer.render(&view(&camera, &settings, DisplayMode::Material));
    assert!(center(&renderer)[0] > 60);
    renderer.scene.upsert(1, &[], ObjectState::default());
    renderer.scene.finish();
    renderer.render(&view(&camera, &settings, DisplayMode::Material));
    assert!(center(&renderer)[0] < 5, "the emptied object is still drawn");
    assert_eq!(renderer.stats.cascades_drawn, 0, "nothing is left to cast a shadow");
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_parallel_view_gathers_a_temporal_history() {
    let mut renderer = renderer();
    // Alternating strips a pixel wide: a history keeps them apart, the filter for new pixels
    // blurs them together.
    let mut triangles = Vec::new();
    for i in 0..64 {
        let shade = if i % 2 == 0 { [1.; 3] } else { [0.; 3] };
        for mut triangle in square(0., 32., None, shade, 1.) {
            for p in &mut triangle.positions {
                *p = Vec3d::new(f64::from(i) + p.x() / 64., p.y(), 0.);
            }
            triangles.push(triangle);
        }
    }
    renderer.scene.upsert(1, &triangles, ObjectState::default());
    renderer.scene.finish();
    // Far down the depth range, where reversed parallel depth is well below one.
    let camera = Camera3d {
        position: Vec3d::new(32., 32., 900.),
        far: 1000.,
        orthographic_height: Some(f64::from(SIDE)),
        ..top()
    };
    let settings = RenderSettings { temporal_antialiasing: true, ..plain() };
    for frame in 0..12 {
        renderer.render(&ViewParams { continuing: frame > 0, ..view(&camera, &settings, DisplayMode::Solid) });
    }
    let contrast = |renderer: &Renderer| {
        let (_, _, pixels) = renderer.read_output().unwrap();
        let row = &pixels.as_chunks::<4>().0[(SIDE / 2 * SIDE + 40) as usize..][..48];
        row.iter().map(|p| p[0]).max().unwrap() - row.iter().map(|p| p[0]).min().unwrap()
    };
    let filtered = contrast(&renderer);
    renderer.render(&view(&camera, &plain(), DisplayMode::Solid));
    let sharp = contrast(&renderer);
    assert!(sharp > 150 && filtered > sharp - 12, "strips stay blurred: contrast {filtered} of {sharp}");
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_offline_average_follows_effects_and_reads_back() {
    let mut renderer = renderer();
    renderer.scene.upsert(1, &square(0., 32., None, [1.; 3], 1.), ObjectState::default());
    renderer.scene.finish();
    let camera = top();
    let settings = plain();
    for sample in 0..3 {
        renderer.accumulate(&ViewParams { sample: Some(sample), ..view(&camera, &settings, DisplayMode::Solid) });
    }
    let solid = center(&renderer);
    let (width, height, hdr) = renderer.read_hdr().unwrap();
    assert_eq!((width, height, hdr.len()), (SIDE, SIDE, (SIDE * SIDE * 4) as usize));
    let at = ((SIDE / 2 * SIDE + SIDE / 2) * 4) as usize;
    assert!(hdr[at] > 0.1 && hdr[at] < 4. && hdr[at + 3] == 1., "{:?}", &hdr[at..at + 4]);
    assert!(solid[0] > 60, "{solid:?}");
    // Another set of effects reallocates the targets the average reads.
    renderer.scene.upsert(1, &square(0., 32., None, [0.; 3], 1.), ObjectState::default());
    renderer.scene.finish();
    let occluded = RenderSettings { bloom: true, ..settings.clone() };
    renderer.accumulate(&ViewParams { sample: Some(0), ..view(&camera, &occluded, DisplayMode::Material) });
    renderer.accumulate(&ViewParams { sample: Some(0), ..view(&camera, &settings, DisplayMode::Solid) });
    let black = center(&renderer);
    assert!(black[0] < 30, "the average still reads the old targets: {black:?}");
}

#[derive(Debug)]
struct Broken;
impl rysmo_renderer::material::ImageSource for Broken {
    fn pixels(&self) -> Result<Arc<[u8]>, String> {
        panic!("a decoder fails on this image");
    }
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_streaming_ends_when_a_decoder_panics() {
    let mut renderer = renderer();
    let broken = |i| Material::from_source(format!("broken {i}"), 4, 4, Arc::new(Broken), None).unwrap();
    renderer.scene.set_materials(&(0..6).map(broken).collect::<Vec<_>>());
    for i in 0..6 {
        renderer.scene.upsert(i, &square(0., 32., Some(i as usize), [1.; 3], 1.), ObjectState::default());
    }
    renderer.scene.finish();
    let (camera, settings) = (top(), plain());
    let start = std::time::Instant::now();
    let mut frames = 0;
    while frames < 3 || renderer.streaming() {
        renderer.render(&view(&camera, &settings, DisplayMode::Material));
        renderer.wait_idle();
        frames += 1;
        assert!(start.elapsed().as_secs() < 5, "the view asks for frames for ever");
    }
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_sun_strength_relights_the_atmosphere() {
    let mut renderer = renderer();
    renderer.scene.upsert(1, &square(0., 32., None, [1.; 3], 1.), ObjectState::default());
    renderer.scene.finish();
    let camera = top();
    let settings = RenderSettings { atmosphere: true, sun_intensity: 0.5, ..plain() };
    renderer.render(&view(&camera, &settings, DisplayMode::Material));
    assert!(renderer.stats.environment_rebuilt);
    let settings = RenderSettings { sun_intensity: 3., ..settings };
    renderer.render(&view(&camera, &settings, DisplayMode::Material));
    assert!(renderer.stats.environment_rebuilt, "the sky's light still has the old sun");
    // The painted sky does not depend on it, so dragging the slider captures nothing.
    let settings = RenderSettings { atmosphere: false, ..settings };
    renderer.render(&view(&camera, &settings, DisplayMode::Material));
    let settings = RenderSettings { sun_intensity: 1., ..settings };
    renderer.render(&view(&camera, &settings, DisplayMode::Material));
    assert!(!renderer.stats.environment_rebuilt);
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_occlusion_leaves_a_scene_of_only_transparent_surfaces_lit() {
    let mut renderer = renderer();
    renderer.scene.upsert(1, &square(0., 32., None, [1.; 3], 0.9), ObjectState::default());
    renderer.scene.finish();
    let camera = top();
    let pixels = [false, true].map(|ambient_occlusion| {
        let settings = RenderSettings { ambient_occlusion, sun_intensity: 0., ..plain() };
        renderer.render(&view(&camera, &settings, DisplayMode::Material));
        center(&renderer)
    });
    assert!(pixels[0][0] > 60 && pixels[0][0].abs_diff(pixels[1][0]) < 6, "without and with occlusion: {pixels:?}");
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_view_larger_than_the_device_allows_is_clamped() {
    let mut renderer = renderer();
    let (camera, settings) = (top(), plain());
    renderer.render(&ViewParams { size: (1 << 20, 0), ..view(&camera, &settings, DisplayMode::Material) });
    let output = renderer.output().unwrap();
    assert!(output.width() < 1 << 20 && output.height() == 1);
}

#[test]
#[ignore = "Manual GPU check"]
fn gpu_silhouettes_have_no_dark_fringe_over_a_plain_background() {
    let mut renderer = renderer();
    // Turned a little, so its edges cross pixels at every offset.
    let mut triangles = square(0., 25., None, [1.; 3], 1.);
    let (sin, cos) = 0.2f64.sin_cos();
    for p in triangles.iter_mut().flat_map(|t| &mut t.positions) {
        let (x, y) = (p.x() - 32., p.y() - 32.);
        *p = Vec3d::new(32. + x * cos - y * sin, 32. + x * sin + y * cos, 0.);
    }
    renderer.scene.upsert(1, &triangles, ObjectState::default());
    renderer.scene.finish();
    let camera = top();
    renderer.render(&view(&camera, &plain(), DisplayMode::Solid));
    // A background of the surface's own colour hides the edge, unless something else is mixed in.
    let surface = center(&renderer)[0];
    let settings = RenderSettings { background_color: [f32::from(surface) / 255.; 3], ..plain() };
    let lens = rysmo_renderer::types::DepthOfField { focus_distance: 10., focus_range: 1., radius: 20. };
    for (name, settings, tolerance) in [
        ("msaa", RenderSettings { msaa: true, ..settings.clone() }, 3),
        ("temporal", RenderSettings { temporal_antialiasing: true, ..settings.clone() }, 6),
        ("depth of field", RenderSettings { depth_of_field: Some(lens), ..settings }, 3),
    ] {
        for frame in 0..8 {
            renderer.render(&ViewParams { continuing: frame > 0, ..view(&camera, &settings, DisplayMode::Solid) });
        }
        let (_, _, pixels) = renderer.read_output().unwrap();
        let off = pixels.as_chunks::<4>().0.iter().map(|p| p[0].abs_diff(surface)).max().unwrap();
        assert!(off <= tolerance, "{name}: a pixel differs by {off} from {surface} on both sides of the edge");
    }
}
