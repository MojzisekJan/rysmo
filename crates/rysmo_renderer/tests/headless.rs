//! Manual native GPU checks. No adapter is a failure rather than a passing skip.
use rysmo_renderer::math::vec::{Vec2f, Vec3d};
use rysmo_renderer::{
    Camera3d, DisplayMode, Image, KeptLines, Material, ObjectState, RenderSettings, Renderer, SceneSink,
    SurfaceMaterial, Tonemapper, Triangle, ViewParams,
};
fn triangles() -> [Triangle; 2] {
    let p = [Vec3d::new(0., 0., 0.), Vec3d::new(64., 0., 0.), Vec3d::new(64., 64., 0.), Vec3d::new(0., 64., 0.)];
    [[0, 1, 2], [0, 2, 3]].map(|i| Triangle {
        positions: i.map(|i| p[i]),
        normal: Vec3d::new(0., 0., 1.),
        corner_normals: None,
        uv: [Vec2f::new(0., 0.); 3],
        material: Some(0),
        corner_colors: None,
        color: [1.; 3],
        alpha: 1.,
        surface_material: None,
        locked: false,
        selected: false,
        painted: true,
    })
}

fn unpainted_triangles() -> [Triangle; 2] {
    let mut front = triangles()[0];
    front.positions.swap(1, 2);
    front.material = None;
    front.painted = false;
    let mut reverse = front;
    reverse.positions.swap(1, 2);
    [front, reverse]
}

#[test]
#[ignore = "Manual GPU check; run with --ignored and an available hardware or software adapter"]
fn gpu_transparent_output_preserves_scene_coverage_in_material_and_wireframe_modes() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("A GPU/software adapter is required for this manual check");
    eprintln!("Adapter: {:?}", adapter.get_info());
    let backend = adapter.get_info().backend;
    let limits =
        if backend == wgpu::Backend::Gl { wgpu::Limits::downlevel_webgl2_defaults() } else { Default::default() };
    let (device, queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }),
    )
    .unwrap();
    let mut renderer = Renderer::new_for_backend(&device, &queue, backend);
    renderer.scene.set_materials(&[Material::new("red".into(), Image::new(1, 1, vec![200, 40, 40, 255]).unwrap())]);
    renderer.scene.upsert(1, &triangles(), ObjectState::default());
    renderer.scene.finish();
    renderer.scene.load_textures_now();
    let mut camera = Camera3d { position: Vec3d::new(32., 32., 140.), ..Default::default() };
    camera.look_along(Vec3d::new(0., 0., -1.));
    camera.orthographic_height = Some(100.);
    let settings = RenderSettings {
        accumulate: false,
        temporal_antialiasing: false,
        antialiasing: false,
        show_axes: false,
        show_ground: false,
        procedural_sky: false,
        transparent_background: true,
        ..Default::default()
    };
    let edge_color = [0.02, 0.02, 0.02, 1.];
    let edges = [
        (Vec3d::new(0., 0., 0.), edge_color),
        (Vec3d::new(64., 0., 0.), edge_color),
        (Vec3d::new(64., 0., 0.), edge_color),
        (Vec3d::new(64., 64., 0.), edge_color),
        (Vec3d::new(64., 64., 0.), edge_color),
        (Vec3d::new(0., 64., 0.), edge_color),
        (Vec3d::new(0., 64., 0.), edge_color),
        (Vec3d::new(0., 0., 0.), edge_color),
    ];
    let guide_color = [0., 1., 0., 1.];
    let guides = [(Vec3d::new(0., 32., -1.), guide_color), (Vec3d::new(64., 32., -1.), guide_color)];
    for mode in [DisplayMode::Wireframe, DisplayMode::Material] {
        let params = ViewParams {
            camera: &camera,
            size: (128, 128),
            settings: &settings,
            mode,
            tonemapper: Tonemapper::None,
            points: &[],
            edges: &edges,
            kept_lines: [None; 4],
            moved_lines: None,
            faded_edges: &[],
            profiles: &[],
            selected: &[],
            previews: &[],
            dashed: &[],
            axes: &[],
            section_edges: &[],
            guides: &guides,
            world_bounds: None,
            outline_width: 0,
            sample: None,
            lights: true,
            continuing: false,
        };
        renderer.render(&params);
        let (_, _, pixels) = renderer.read_output().unwrap();
        let pixels = pixels.as_chunks::<4>().0;
        let guide_pixels = pixels.iter().filter(|p| p[1] > 80 && p[0] < 220 && p[2] < 100).count();
        assert!(guide_pixels > 20, "{mode:?} should draw a construction guide: {guide_pixels} green pixels");
        assert_eq!(pixels[0][3], 0, "{mode:?} should leave the corner transparent");
        if mode == DisplayMode::Material {
            assert!(pixels[64 * 128 + 64][3] > 0, "material should retain surface coverage");
            let hidden_edge = ViewParams { dashed: &guides, guides: &[], ..params };
            renderer.render(&hidden_edge);
            let (_, _, pixels) = renderer.read_output().unwrap();
            let green_pixels = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|pixel| pixel[1] > 80 && pixel[0] < 220 && pixel[2] < 100)
                .count();
            assert_eq!(green_pixels, 0, "depth-tested hidden geometry should stay behind the face");
        } else {
            assert!(pixels.iter().filter(|pixel| pixel[3] > 0).count() > 50, "wireframe should retain edge coverage");
        }
    }
}

#[test]
#[ignore = "Manual GPU check; compares lines kept on the GPU with the same lines sent every frame"]
fn gpu_kept_lines_draw_the_same_picture_and_follow_their_version() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("A GPU/software adapter is required for this manual check");
    let backend = adapter.get_info().backend;
    let limits =
        if backend == wgpu::Backend::Gl { wgpu::Limits::downlevel_webgl2_defaults() } else { Default::default() };
    let (device, queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }),
    )
    .unwrap();
    let mut renderer = Renderer::new_for_backend(&device, &queue, backend);
    renderer.scene.finish();
    let settings = RenderSettings {
        accumulate: false,
        temporal_antialiasing: false,
        antialiasing: false,
        show_axes: false,
        show_ground: false,
        procedural_sky: false,
        transparent_background: true,
        ..Default::default()
    };
    let red = [1., 0., 0., 1.];
    // Across the view, and past the camera from in front of it to behind it.
    let lines = [
        (Vec3d::new(-40., 10., 0.), red),
        (Vec3d::new(40., 20., 0.), red),
        (Vec3d::new(-30., -30., 0.), red),
        (Vec3d::new(5., 5., 300.), red),
    ];
    let behind = [(Vec3d::new(-9., 0., 200.), red), (Vec3d::new(9., 0., 260.), red)];
    for orthographic_height in [None, Some(100.)] {
        let mut camera = Camera3d { position: Vec3d::new(0., 0., 140.), orthographic_height, ..Default::default() };
        camera.look_along(Vec3d::new(0., 0., -1.));
        let mut picture = |edges: &[_], kept_lines, moved_lines| {
            renderer.render(&ViewParams {
                camera: &camera,
                size: (128, 128),
                settings: &settings,
                mode: DisplayMode::Wireframe,
                tonemapper: Tonemapper::None,
                points: &[],
                edges,
                kept_lines,
                moved_lines,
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
            });
            renderer.read_output().unwrap().2
        };
        let kept = |version, lines| [Some(KeptLines { version, lines }), None, None, None];
        let empty = picture(&[], [None; 4], None);
        assert!(picture(&behind, [None; 4], None) == empty, "a line behind the camera stays out of the view");
        let sent = picture(&lines, [None; 4], None);
        let first_only = picture(&lines[..2], [None; 4], None);
        assert!(sent != empty && first_only != empty && sent != first_only);
        assert!(picture(&[], kept(1, &lines[..]), None) == sent);
        assert!(picture(&[], kept(1, &lines[..]), None) == sent, "the lines stay for the next frame");
        assert!(picture(&[], kept(2, &lines[..2]), None) == first_only, "another version replaces them");
        assert!(picture(&[], [None; 4], None) == empty, "and none removes them");
        // The same lines from somewhere else, brought back by the matrix.
        let away = lines[..2].iter().map(|(p, color)| (*p - Vec3d::new(8., -16., 4.), *color)).collect::<Vec<_>>();
        let mut back = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [8., -16., 4., 1.]];
        let moved = |matrix| Some((KeptLines { version: 7, lines: &away }, matrix));
        let previewed = picture(&[], [None; 4], moved(back));
        assert!(previewed != empty);
        back[3][0] += 10.;
        assert!(picture(&[], [None; 4], moved(back)) != previewed, "a new matrix alone moves the lines");
        back[3][0] -= 10.;
        assert!(picture(&[], [None; 4], moved(back)) == previewed);
        assert!(picture(&[], [None; 4], None) == empty);
    }
}

#[test]
#[ignore = "Manual GPU check; verifies renderer default single-sided face behavior"]
fn gpu_unpainted_front_face_is_not_overdrawn_by_its_reverse() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("A GPU/software adapter is required for this manual check");
    let backend = adapter.get_info().backend;
    let limits =
        if backend == wgpu::Backend::Gl { wgpu::Limits::downlevel_webgl2_defaults() } else { Default::default() };
    let (device, queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }),
    )
    .unwrap();
    let mut renderer = Renderer::new_for_backend(&device, &queue, backend);
    renderer.scene.upsert(1, &unpainted_triangles(), ObjectState::default());
    renderer.scene.finish();
    let mut camera = Camera3d { position: Vec3d::new(32., 32., 140.), ..Default::default() };
    camera.look_along(Vec3d::new(0., 0., -1.));
    camera.orthographic_height = Some(100.);
    let settings = RenderSettings {
        accumulate: false,
        temporal_antialiasing: false,
        show_axes: false,
        show_ground: false,
        procedural_sky: false,
        transparent_background: true,
        ..Default::default()
    };
    renderer.render(&ViewParams {
        camera: &camera,
        size: (128, 128),
        settings: &settings,
        mode: DisplayMode::Monochrome,
        tonemapper: Tonemapper::Agx,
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
        lights: false,
        continuing: false,
    });
    let (_, _, pixels) = renderer.read_output().unwrap();
    let front = pixels.as_chunks::<4>().0[64 * 128 + 64];
    assert!(front[0] + 10 >= front[2], "unpainted front face was overdrawn with the reverse face tint: {front:?}");
}

#[test]
#[ignore = "Manual GPU image check; verifies screen-space reflections change a reflective surface"]
fn gpu_screen_space_reflections_replace_environment_on_a_glossy_surface() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("A GPU/software adapter is required for this manual check");
    eprintln!("Adapter: {:?}", adapter.get_info());
    let backend = adapter.get_info().backend;
    let limits =
        if backend == wgpu::Backend::Gl { wgpu::Limits::downlevel_webgl2_defaults() } else { Default::default() };
    let (device, queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }),
    )
    .unwrap();
    let mut renderer = Renderer::new_for_backend(&device, &queue, backend);
    renderer.scene.set_materials(&[
        Material::new("reflective floor".into(), Image::new(1, 1, vec![235, 235, 235, 255]).unwrap()),
        Material::new("green wall".into(), Image::new(1, 1, vec![40, 240, 80, 255]).unwrap()),
    ]);
    let reflective = SurfaceMaterial { roughness: 8, metallic: 100, ..Default::default() };
    let matte = SurfaceMaterial { roughness: 75, metallic: 0, ..Default::default() };
    let triangle = |positions: [Vec3d; 3], normal: Vec3d, material, surface_material| Triangle {
        positions,
        normal,
        corner_normals: None,
        uv: [Vec2f::new(0., 0.); 3],
        material: Some(material),
        corner_colors: None,
        color: [1.; 3],
        alpha: 1.,
        surface_material: Some(surface_material),
        locked: false,
        selected: false,
        painted: true,
    };
    let floor = [Vec3d::new(0., 0., 0.), Vec3d::new(64., 0., 0.), Vec3d::new(64., 64., 0.), Vec3d::new(0., 64., 0.)];
    let wall = [Vec3d::new(0., 64., 0.), Vec3d::new(64., 64., 0.), Vec3d::new(64., 64., 64.), Vec3d::new(0., 64., 64.)];
    let mut geometry = Vec::with_capacity(4);
    for (corners, normal, material, surface) in
        [(floor, Vec3d::new(0., 0., 1.), 0, reflective), (wall, Vec3d::new(0., -1., 0.), 1, matte)]
    {
        for indices in [[0, 1, 2], [0, 2, 3]] {
            geometry.push(triangle(indices.map(|i| corners[i]), normal, material, surface));
        }
    }
    renderer.scene.upsert(1, &geometry, ObjectState::default());
    renderer.scene.finish();
    let mut camera =
        Camera3d { position: Vec3d::new(32., -96., 72.), orthographic_height: Some(112.), ..Default::default() };
    camera.look_along(Vec3d::new(0., 128., -64.));
    let base_settings = RenderSettings {
        accumulate: false,
        temporal_antialiasing: false,
        antialiasing: false,
        ambient_occlusion: false,
        shadows: false,
        contact_shadows: false,
        reflections: false,
        reflection_strength: 1.,
        reflection_distance: 256.,
        reflection_samples: 48.,
        show_axes: false,
        show_ground: false,
        background_color: [0.01, 0.015, 0.02],
        ..Default::default()
    };
    let render = |renderer: &mut Renderer, settings: &RenderSettings| {
        renderer.render(&ViewParams {
            camera: &camera,
            size: (192, 192),
            settings,
            mode: DisplayMode::Material,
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
        });
        renderer.read_output().unwrap().2
    };
    let without_ssr = render(&mut renderer, &base_settings);
    let with_ssr = render(&mut renderer, &RenderSettings { reflections: true, ..base_settings });
    let changed = without_ssr
        .as_chunks::<4>()
        .0
        .iter()
        .zip(with_ssr.as_chunks::<4>().0)
        .filter(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) >= 3))
        .count();
    assert!(
        changed > 100,
        "SSR should replace environment light across the reflective floor; changed {changed} pixels"
    );
}

#[test]
#[ignore = "Manual GPU image check; verifies bloom spreads light beyond an emissive surface"]
fn gpu_bloom_spreads_emission_outside_the_surface() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("A GPU/software adapter is required for this manual check");
    eprintln!("Adapter: {:?}", adapter.get_info());
    let backend = adapter.get_info().backend;
    let limits =
        if backend == wgpu::Backend::Gl { wgpu::Limits::downlevel_webgl2_defaults() } else { Default::default() };
    let (device, queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }),
    )
    .unwrap();
    let mut renderer = Renderer::new_for_backend(&device, &queue, backend);
    renderer
        .scene
        .set_materials(&[Material::new("emissive white".into(), Image::new(1, 1, vec![255, 255, 255, 255]).unwrap())]);
    let glow = SurfaceMaterial { emission: 800, ..Default::default() };
    let corners =
        [Vec3d::new(28., 28., 0.), Vec3d::new(36., 28., 0.), Vec3d::new(36., 36., 0.), Vec3d::new(28., 36., 0.)];
    let geometry = [[0, 1, 2], [0, 2, 3]].map(|indices| Triangle {
        positions: indices.map(|index| corners[index]),
        normal: Vec3d::new(0., 0., 1.),
        corner_normals: None,
        uv: [Vec2f::new(0., 0.); 3],
        material: Some(0),
        corner_colors: None,
        color: [1.; 3],
        alpha: 1.,
        surface_material: Some(glow),
        locked: false,
        selected: false,
        painted: true,
    });
    renderer.scene.upsert(1, &geometry, ObjectState::default());
    renderer.scene.finish();
    let mut camera = Camera3d {
        position: Vec3d::new(32., 32., 120.),
        up_vector: Some(Vec3d::new(0., 1., 0.)),
        orthographic_height: Some(128.),
        ..Default::default()
    };
    camera.look_along(Vec3d::new(0., 0., -1.));
    let base_settings = RenderSettings {
        accumulate: false,
        temporal_antialiasing: false,
        antialiasing: false,
        ambient_occlusion: false,
        shadows: false,
        contact_shadows: false,
        reflections: false,
        bloom: false,
        bloom_threshold: 0.,
        bloom_intensity: 20.,
        sun_intensity: 0.,
        ambient_intensity: 0.,
        show_axes: false,
        show_ground: false,
        procedural_sky: false,
        background_color: [0.; 3],
        ..Default::default()
    };
    let render = |renderer: &mut Renderer, settings: &RenderSettings| {
        renderer.render(&ViewParams {
            camera: &camera,
            size: (192, 192),
            settings,
            mode: DisplayMode::Material,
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
            lights: false,
            continuing: false,
        });
        renderer.read_output().unwrap().2
    };
    let without_bloom = render(&mut renderer, &base_settings);
    let with_bloom = render(&mut renderer, &RenderSettings { bloom: true, ..base_settings.clone() });
    let outside_glow = |image: &[u8]| {
        image
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(index, pixel)| {
                let x = (*index % 192) as i32;
                let y = (*index / 192) as i32;
                let outside_emitter = (x - 96).abs() > 12 || (y - 96).abs() > 12;
                outside_emitter && pixel[..3].iter().any(|channel| *channel > 2)
            })
            .count()
    };
    let base_glow = outside_glow(&without_bloom);
    let bloomed_glow = outside_glow(&with_bloom);
    assert!(bloomed_glow > base_glow + 100, "bloom should spread visible light: {base_glow} -> {bloomed_glow} pixels");

    let transparent_settings = RenderSettings { transparent_background: true, ..base_settings };
    let without_transparent_bloom = render(&mut renderer, &transparent_settings);
    let with_transparent_bloom = render(&mut renderer, &RenderSettings { bloom: true, ..transparent_settings.clone() });
    let outside_alpha = |image: &[u8]| {
        image
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(index, pixel)| {
                let x = (*index % 192) as i32;
                let y = (*index / 192) as i32;
                ((x - 96).abs() > 12 || (y - 96).abs() > 12) && pixel[3] > 2
            })
            .count()
    };
    let base_alpha = outside_alpha(&without_transparent_bloom);
    let bloom_alpha = outside_alpha(&with_transparent_bloom);
    assert!(
        bloom_alpha > base_alpha + 100,
        "transparent bloom should spread alpha: {base_alpha} -> {bloom_alpha} pixels"
    );
}

#[test]
#[ignore = "Manual GPU check; run with --ignored and an available hardware or software adapter"]
fn gpu_draws_material_solid_wireframe_and_selection_without_geometry_reupload() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("A GPU/software adapter is required for this manual check");
    eprintln!("Adapter: {:?}", adapter.get_info());
    let backend = adapter.get_info().backend;
    let limits =
        if backend == wgpu::Backend::Gl { wgpu::Limits::downlevel_webgl2_defaults() } else { Default::default() };
    let (device, queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }),
    )
    .unwrap();
    let mut renderer = Renderer::new_for_backend(&device, &queue, backend);
    renderer.scene.set_materials(&[Material::new("red".into(), Image::new(1, 1, vec![200, 40, 40, 255]).unwrap())]);
    renderer.scene.upsert(1, &triangles(), ObjectState::default());
    renderer.scene.finish();
    renderer.scene.set_lights(&[rysmo_renderer::SceneLight {
        id: 17,
        position: Vec3d::new(32., 32., 48.),
        color: [1.0, 0.75, 0.5],
        range: 160.,
        decay: 1.,
        spot: None,
        shadows: true,
    }]);
    renderer.scene.load_textures_now();
    let mut camera = Camera3d { position: Vec3d::new(-80., -80., 90.), ..Default::default() };
    camera.look_along(Vec3d::new(32., 32., 0.) - camera.position);
    let settings = RenderSettings {
        accumulate: false,
        antialiasing: false,
        temporal_antialiasing: false,
        show_axes: false,
        procedural_sky: false,
        shadows: true,
        contact_shadows: true,
        reflections: true,
        background_color: [1.; 3],
        xray_opacity: 0.5,
        ..Default::default()
    };
    for parallel in [false, true] {
        camera.orthographic_height = parallel.then_some(160.);
        let edge_color = [0.02, 0.02, 0.02, 1.];
        let edges = [
            (Vec3d::new(0., 0., 0.), edge_color),
            (Vec3d::new(64., 0., 0.), edge_color),
            (Vec3d::new(64., 0., 0.), edge_color),
            (Vec3d::new(64., 64., 0.), edge_color),
            (Vec3d::new(64., 64., 0.), edge_color),
            (Vec3d::new(0., 64., 0.), edge_color),
            (Vec3d::new(0., 64., 0.), edge_color),
            (Vec3d::new(0., 0., 0.), edge_color),
        ];
        let mut material_center_green = 0;
        for mode in [
            DisplayMode::Material,
            DisplayMode::Solid,
            DisplayMode::Wireframe,
            DisplayMode::HiddenLine,
            DisplayMode::XRay,
            DisplayMode::Monochrome,
        ] {
            let params = ViewParams {
                camera: &camera,
                size: (192, 192),
                settings: &settings,
                mode,
                tonemapper: Tonemapper::Agx,
                points: &[],
                edges: &edges,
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
                outline_width: 2,
                sample: None,
                lights: true,
                continuing: false,
            };
            renderer.render(&params);
            if backend == wgpu::Backend::Gl && mode == DisplayMode::Material {
                assert!(
                    renderer.stats.contact_prepass_draws > 0,
                    "WebGL contact shadows require a populated separate depth prepass"
                );
            }
            let (w, h, pixels) = renderer.read_output().unwrap();
            assert_eq!((w, h, pixels.len()), (192, 192, 192 * 192 * 4));
            assert!(
                pixels.as_chunks::<4>().0.iter().filter(|p| p[..3].iter().any(|v| *v > 30)).count() > 20,
                "mode {mode:?} drew no visible surface/edges"
            );
            if matches!(mode, DisplayMode::Material | DisplayMode::Solid | DisplayMode::Monochrome) {
                let corner = pixels.as_chunks::<4>().0[0];
                assert!(
                    corner[0] > 245 && corner[1] > 245 && corner[2] > 245 && corner[3] == 255,
                    "opaque shaded mode {mode:?} should preserve its white background, got {corner:?}"
                );
            }
            if mode == DisplayMode::Material {
                material_center_green = pixels.as_chunks::<4>().0[96 * 192 + 96][1];
            }
            if mode == DisplayMode::HiddenLine {
                let pixels = pixels.as_chunks::<4>().0;
                assert!(
                    pixels[96 * 192 + 96][..3].iter().all(|v| *v > 100),
                    "HiddenLine face was not filled with the background"
                );
                assert!(pixels.iter().filter(|p| p[..3].iter().all(|v| *v > 100)).count() > 100);
                assert!(pixels.iter().filter(|p| p[..3].iter().all(|v| *v < 80)).count() > 10);
            }
            if mode == DisplayMode::XRay {
                let center = pixels.as_chunks::<4>().0[96 * 192 + 96];
                assert!(center[0] > center[1], "X-ray material tint or blend opacity was not applied: {center:?}");
                assert!(center[1] > material_center_green, "X-ray opacity did not reveal the background: {center:?}");
            }
            if mode == DisplayMode::Monochrome {
                let center = pixels.as_chunks::<4>().0[96 * 192 + 96];
                assert!(
                    center[0].abs_diff(center[1]) < 24 && center[1].abs_diff(center[2]) < 36,
                    "Monochrome did not use the neutral front-face color: {center:?}"
                );
            }
            if backend == wgpu::Backend::Gl && mode == DisplayMode::Monochrome {
                renderer.render(&params);
                assert!(renderer.stats.prepass_cached, "stable GL view should reuse the scene prepass");
                assert_eq!(renderer.stats.contact_prepass_draws, 0, "stable GL view should reuse contact depth");
            }
            if let Some(dir) = std::env::var_os("RYSMO_RENDERER_SHOTS") {
                std::fs::create_dir_all(&dir).unwrap();
                image::save_buffer(
                    std::path::Path::new(&dir).join(format!("{mode:?}-parallel-{parallel}.png")),
                    &pixels,
                    w,
                    h,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
        }
    }
    camera.orthographic_height = Some(160.);
    let section = [(Vec3d::new(10., 32., 0.), [0., 1., 0., 1.]), (Vec3d::new(54., 32., 0.), [0., 1., 0., 1.])];
    let green_pixels = |pixels: &[u8]| {
        pixels.as_chunks::<4>().0.iter().filter(|pixel| pixel[1] > 200 && pixel[0] < 40 && pixel[2] < 40).count()
    };
    let mut thin_sections = settings.clone();
    thin_sections.section_width = 1.;
    renderer.render(&ViewParams {
        camera: &camera,
        size: (192, 192),
        settings: &thin_sections,
        mode: DisplayMode::Solid,
        tonemapper: Tonemapper::Agx,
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
        section_edges: &section,
        guides: &[],
        world_bounds: None,
        outline_width: 0,
        sample: None,
        lights: true,
        continuing: false,
    });
    let (_, _, thin_pixels) = renderer.read_output().unwrap();
    let thin_count = green_pixels(&thin_pixels);
    let mut thick_sections = settings.clone();
    thick_sections.section_width = 9.;
    renderer.render(&ViewParams {
        camera: &camera,
        size: (192, 192),
        settings: &thick_sections,
        mode: DisplayMode::Solid,
        tonemapper: Tonemapper::Agx,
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
        section_edges: &section,
        guides: &[],
        world_bounds: None,
        outline_width: 0,
        sample: None,
        lights: true,
        continuing: false,
    });
    let (_, _, thick_pixels) = renderer.read_output().unwrap();
    let thick_count = green_pixels(&thick_pixels);
    assert!(
        thin_count > 0 && thick_count > thin_count * 3,
        "section width did not change pixels: {thin_count} -> {thick_count}"
    );

    let mut profile_count = |width: f32| {
        let mut settings = settings.clone();
        settings.profile_width = width;
        renderer.render(&ViewParams {
            camera: &camera,
            size: (192, 192),
            settings: &settings,
            mode: DisplayMode::Solid,
            tonemapper: Tonemapper::Agx,
            points: &[],
            edges: &[],
            kept_lines: [None; 4],
            moved_lines: None,
            faded_edges: &[],
            profiles: &section,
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
        });
        let (_, _, pixels) = renderer.read_output().unwrap();
        green_pixels(&pixels)
    };
    let thin_profile_count = profile_count(1.);
    let thick_profile_count = profile_count(9.);
    assert!(
        thin_profile_count > 0 && thick_profile_count > thin_profile_count * 3,
        "profile width did not change pixels: {thin_profile_count} -> {thick_profile_count}"
    );

    camera.position = Vec3d::new(32., 32., 90.);
    camera.look_along(Vec3d::new(0., 0., -1.));
    let mut ground_settings = settings.clone();
    ground_settings.show_ground = true;
    ground_settings.ground_color = [0.05, 0.1, 0.2];
    let mut unshadowed_ground_settings = ground_settings.clone();
    unshadowed_ground_settings.shadows = false;
    renderer.render(&ViewParams {
        camera: &camera,
        size: (192, 192),
        settings: &unshadowed_ground_settings,
        mode: DisplayMode::Material,
        tonemapper: Tonemapper::Agx,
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
        outline_width: 2,
        sample: None,
        lights: true,
        continuing: false,
    });
    let (_, _, unshadowed_ground_pixels) = renderer.read_output().unwrap();
    renderer.render(&ViewParams {
        camera: &camera,
        size: (192, 192),
        settings: &ground_settings,
        mode: DisplayMode::Material,
        tonemapper: Tonemapper::Agx,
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
        outline_width: 2,
        sample: None,
        lights: true,
        continuing: false,
    });
    let (_, _, ground_pixels) = renderer.read_output().unwrap();
    let ground = ground_pixels.as_chunks::<4>().0[96 * 192 + 10];
    assert!(ground[0] < 200 && ground[2] > ground[0], "Ground plane was not visible: {ground:?}");
    let changed_ground_pixels = ground_pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(unshadowed_ground_pixels.as_chunks::<4>().0)
        // The blue ground is distinct from the red model and white background.
        .filter(|(lit, unlit)| lit[2] > lit[0] + 5 && unlit[2] > unlit[0] + 5 && lit[0].abs_diff(unlit[0]) > 3)
        .count();
    assert!(
        changed_ground_pixels > 8,
        "Sun shadows did not darken the visible ground receiver: {changed_ground_pixels} pixels changed"
    );
    camera.position = Vec3d::new(32., 32., 90_000.);
    camera.orthographic_height = None;
    camera.look_along(Vec3d::new(1., 0., 0.));
    let mut sky_settings = settings.clone();
    sky_settings.procedural_sky = true;
    renderer.render(&ViewParams {
        camera: &camera,
        size: (192, 192),
        settings: &sky_settings,
        mode: DisplayMode::Material,
        tonemapper: Tonemapper::Agx,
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
        outline_width: 2,
        sample: None,
        lights: true,
        continuing: false,
    });
    let (_, _, painted_sky_pixels) = renderer.read_output().unwrap();
    let painted_sky = painted_sky_pixels.as_chunks::<4>().0[96 * 192 + 96];
    if let Some(dir) = std::env::var_os("RYSMO_RENDERER_SHOTS") {
        std::fs::create_dir_all(&dir).unwrap();
        image::save_buffer(
            std::path::Path::new(&dir).join("painted-sky-atmosphere-scene.png"),
            &painted_sky_pixels,
            192,
            192,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    sky_settings.procedural_sky = false;
    sky_settings.atmosphere = true;
    renderer.render(&ViewParams {
        camera: &camera,
        size: (192, 192),
        settings: &sky_settings,
        mode: DisplayMode::Material,
        tonemapper: Tonemapper::Agx,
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
        outline_width: 2,
        sample: None,
        lights: true,
        continuing: false,
    });
    let (_, _, atmosphere_pixels) = renderer.read_output().unwrap();
    let atmosphere = atmosphere_pixels.as_chunks::<4>().0[96 * 192 + 96];
    if let Some(dir) = std::env::var_os("RYSMO_RENDERER_SHOTS") {
        std::fs::create_dir_all(&dir).unwrap();
        image::save_buffer(
            std::path::Path::new(&dir).join("atmospheric-sky.png"),
            &atmosphere_pixels,
            192,
            192,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    eprintln!("Sky centre: painted {painted_sky:?}, atmospheric {atmosphere:?}");
    assert!(
        painted_sky[..3].iter().zip(&atmosphere[..3]).any(|(before, after)| before.abs_diff(*after) > 8),
        "Atmospheric scattering did not change the sky: {painted_sky:?} -> {atmosphere:?}"
    );
    let luma_span = |pixels: &[u8]| {
        let mut range = (u8::MAX, u8::MIN);
        for pixel in pixels.as_chunks::<4>().0 {
            let luma = ((u16::from(pixel[0]) * 54 + u16::from(pixel[1]) * 183 + u16::from(pixel[2]) * 19) / 256) as u8;
            range.0 = range.0.min(luma);
            range.1 = range.1.max(luma);
        }
        range.1 - range.0
    };
    assert!(luma_span(&atmosphere_pixels) > 20, "Atmosphere horizon did not vary across perspective view");
    camera.orthographic_height = Some(160_000.);
    renderer.render(&ViewParams {
        camera: &camera,
        size: (192, 192),
        settings: &sky_settings,
        mode: DisplayMode::Material,
        tonemapper: Tonemapper::Agx,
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
        outline_width: 2,
        sample: None,
        lights: true,
        continuing: false,
    });
    let (_, _, orthographic_atmosphere) = renderer.read_output().unwrap();
    let orthographic_sky = orthographic_atmosphere.as_chunks::<4>().0[96 * 192 + 96];
    if let Some(dir) = std::env::var_os("RYSMO_RENDERER_SHOTS") {
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).unwrap();
        image::save_buffer(
            dir.join("orthographic-atmospheric-sky.png"),
            &orthographic_atmosphere,
            192,
            192,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    assert!(
        painted_sky[..3].iter().zip(&orthographic_sky[..3]).any(|(before, after)| before.abs_diff(*after) > 8),
        "Atmospheric scattering did not render in orthographic view: {painted_sky:?} -> {orthographic_sky:?}"
    );
    if let Some(dir) = std::env::var_os("RYSMO_RENDERER_SHOTS") {
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).unwrap();
        image::save_buffer(dir.join("painted-sky.png"), &painted_sky_pixels, 192, 192, image::ColorType::Rgba8)
            .unwrap();
        image::save_buffer(dir.join("atmospheric-sky.png"), &atmosphere_pixels, 192, 192, image::ColorType::Rgba8)
            .unwrap();
        image::save_buffer(
            dir.join("orthographic-atmospheric-sky.png"),
            &orthographic_atmosphere,
            192,
            192,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    renderer.scene.set_state(1, ObjectState { selected: true, ..Default::default() });
    renderer.scene.finish();
    assert_eq!(renderer.scene.stats.geometry_bytes, 0);
    assert!(renderer.scene.stats.object_slots > 0);

    // Exercise the GL/WebGL cube-array fallback with one real local reflection
    // probe, including its packed table record and six-face texture upload.
    let size = 16u32;
    let probe = rysmo_renderer::types::probes::BakedProbe {
        volume: rysmo_renderer::types::probes::Volume {
            position: [32.0, 32.0, 0.0],
            half_size: [128.0; 3],
            blend: 1.0,
            intensity: 1.0,
            reflections: true,
            diffuse: true,
        },
        size,
        mips: (0..=size.ilog2())
            .map(|level| {
                let side = (size >> level).max(1);
                vec![[0.3, 0.12, 0.05, 1.0]; (side * side * 6) as usize]
            })
            .collect(),
        sh: [[0.1; 3]; 9],
    };
    let mut probe_settings = settings.clone();
    probe_settings.probes =
        Some(std::sync::Arc::new(rysmo_renderer::types::probes::Lighting::new(vec![probe]).unwrap()));
    renderer.render(&ViewParams {
        camera: &camera,
        size: (192, 192),
        settings: &probe_settings,
        mode: DisplayMode::Material,
        tonemapper: Tonemapper::Agx,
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
        outline_width: 2,
        sample: None,
        lights: true,
        continuing: false,
    });
    assert!(renderer.read_output().is_some());
    let mut coverage_triangle = triangles()[0];
    coverage_triangle.positions =
        [Vec3d::new(-7.0, 3.0, 0.0), Vec3d::new(77.0, 11.0, 0.0), Vec3d::new(28.0, 81.0, 0.0)];
    renderer.scene.upsert(2, &[coverage_triangle], ObjectState::default());
    renderer.scene.finish();
    let msaa_settings = RenderSettings {
        accumulate: false,
        ambient_occlusion: false,
        antialiasing: false,
        temporal_antialiasing: false,
        msaa: true,
        show_axes: false,
        procedural_sky: false,
        background_color: [1.; 3],
        ..settings.clone()
    };
    renderer.render(&ViewParams {
        camera: &camera,
        size: (192, 192),
        settings: &msaa_settings,
        mode: DisplayMode::Material,
        tonemapper: Tonemapper::Agx,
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
        outline_width: 2,
        sample: None,
        lights: true,
        continuing: false,
    });
    assert!(renderer.read_output().is_some(), "MSAA rendering should resolve into the normal output target");
}

#[test]
#[ignore = "Manual GPU image check; run with --ignored and an available hardware or software adapter"]
fn msaa_fxaa_and_taa_change_edge_coverage() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("A GPU/software adapter is required for this manual check");
    eprintln!("Adapter: {:?}", adapter.get_info());
    let backend = adapter.get_info().backend;
    let limits =
        if backend == wgpu::Backend::Gl { wgpu::Limits::downlevel_webgl2_defaults() } else { Default::default() };
    let (device, queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }),
    )
    .unwrap();
    let mut renderer = Renderer::new_for_backend(&device, &queue, backend);
    renderer.scene.set_materials(&[Material::new("white".into(), Image::new(1, 1, vec![255; 4]).unwrap())]);
    renderer.scene.upsert(1, &triangles(), ObjectState::default());
    renderer.scene.finish();
    let mut camera = Camera3d { position: Vec3d::new(-80., -80., 90.), ..Default::default() };
    camera.look_along(Vec3d::new(32., 32., 0.) - camera.position);
    camera.orthographic_height = Some(160.);
    let settings = RenderSettings {
        accumulate: false,
        ambient_occlusion: false,
        antialiasing: false,
        temporal_antialiasing: false,
        msaa: true,
        atmosphere: true,
        realistic_shading: true,
        shadows: false,
        show_axes: false,
        show_ground: false,
        procedural_sky: false,
        background_color: [0.02, 0.03, 0.04],
        ..Default::default()
    };
    let render = |renderer: &mut Renderer, settings: &RenderSettings| {
        renderer.render(&ViewParams {
            camera: &camera,
            size: (192, 192),
            settings,
            mode: DisplayMode::Material,
            tonemapper: Tonemapper::Agx,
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
            outline_width: 2,
            sample: None,
            lights: false,
            continuing: false,
        });
        renderer.read_output().unwrap().2
    };
    let msaa_pixels = render(&mut renderer, &settings);
    let single_sample = RenderSettings { msaa: false, ..settings };
    let single_sample_pixels = render(&mut renderer, &single_sample);
    let fxaa_settings = RenderSettings { antialiasing: true, ..single_sample.clone() };
    let fxaa_pixels = render(&mut renderer, &fxaa_settings);
    let taa_settings = RenderSettings { temporal_antialiasing: true, ..single_sample.clone() };
    let taa_pixels = render(&mut renderer, &taa_settings);
    let changed_pixels = |image: &[u8]| {
        image
            .as_chunks::<4>()
            .0
            .iter()
            .zip(single_sample_pixels.as_chunks::<4>().0)
            .filter(|(filtered, single)| filtered != single)
            .count()
    };
    assert!(changed_pixels(&msaa_pixels) > 0, "MSAA should change edge coverage compared with a single-sample frame");
    assert!(changed_pixels(&fxaa_pixels) > 0, "FXAA should change edge coverage compared with a single-sample frame");
    assert!(changed_pixels(&taa_pixels) > 0, "TAA should change edge coverage compared with a single-sample frame");
    assert_ne!(fxaa_pixels, taa_pixels, "FXAA and TAA should produce distinct resolved frames");
}

#[test]
#[ignore = "Manual native GPU check; verifies the Bevy-painted sky gradient colour contract"]
fn gpu_procedural_sky_interpolates_in_srgb_like_the_bevy_host() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("A GPU/software adapter is required for this manual check");
    let backend = adapter.get_info().backend;
    let limits =
        if backend == wgpu::Backend::Gl { wgpu::Limits::downlevel_webgl2_defaults() } else { Default::default() };
    let (device, queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }),
    )
    .unwrap();
    let mut renderer = Renderer::new_for_backend(&device, &queue, backend);
    let camera =
        Camera3d { position: Vec3d::new(0., 0., 0.), yaw: 0., pitch: 0., fov_degrees: 90., ..Default::default() };
    let horizon_srgb = [0.91_f32, 0.94, 0.97];
    let zenith_srgb = [0.44_f32, 0.59, 0.86];
    let to_linear = |value: f32| {
        if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    };
    let settings = RenderSettings {
        accumulate: false,
        antialiasing: false,
        msaa: false,
        show_axes: false,
        procedural_sky: true,
        exposure: 1.,
        horizon_color: horizon_srgb.map(to_linear),
        sky_color: zenith_srgb.map(to_linear),
        sun_color: [0.; 3],
        sun_intensity: 0.,
        ..Default::default()
    };
    let width = 32;
    let height = 32;
    let view = ViewParams {
        camera: &camera,
        size: (width, height),
        settings: &settings,
        mode: DisplayMode::Material,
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
        lights: false,
        continuing: false,
    };
    renderer.render(&view);
    let (_, _, pixels) = renderer.read_output().expect("read procedural sky");

    let (x, y) = (16_u32, 4_u32);
    let ndc_x = 2. * (f64::from(x) + 0.5) / f64::from(width) - 1.;
    let ndc_y = 1. - 2. * (f64::from(y) + 0.5) / f64::from(height);
    let tan_half_fov = (camera.fov().to_radians() * 0.5).tan() * 0.75;
    let ray = rysmo_renderer::math::vec::normalize(
        camera.direction() + camera.right() * (ndc_x * tan_half_fov) + camera.up() * (ndc_y * tan_half_fov),
    );
    let up = ray.z().clamp(-1., 1.) as f32;
    let elevation = up.max(0.).sqrt();
    let haze = 1. - (-up * 4.).clamp(0., 1.) * 0.12;
    let expected = std::array::from_fn::<_, 3, _>(|channel| {
        ((horizon_srgb[channel] + (zenith_srgb[channel] - horizon_srgb[channel]) * elevation) * haze * 255.).round()
            as u8
    });
    let offset = (y as usize * width as usize + x as usize) * 4;
    let actual = &pixels[offset..offset + 3];
    eprintln!("Bevy sRGB sky sample expected {expected:?}, renderer produced {actual:?}");
    assert!(
        actual.iter().zip(expected).all(|(actual, expected)| actual.abs_diff(expected) <= 2),
        "procedural sky differs from the Bevy host's sRGB-painted cubemap at ({x}, {y}): expected {expected:?}, got {actual:?}"
    );
}

#[test]
#[ignore = "Manual renderer timing baseline; requires a native GPU or software adapter"]
fn gpu_frame_benchmark_large_flat_scene() {
    use std::time::Instant;

    const WIDTH: u32 = 1280;
    const HEIGHT: u32 = 720;
    const GRID_X: u32 = 240;
    const GRID_Y: u32 = 150;
    const TRIANGLES: usize = (GRID_X * GRID_Y * 2) as usize;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("A GPU/software adapter is required for this manual benchmark");
    let info = adapter.get_info();
    let backend = info.backend;
    let limits =
        if backend == wgpu::Backend::Gl { wgpu::Limits::downlevel_webgl2_defaults() } else { Default::default() };
    let (device, queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }),
    )
    .unwrap();
    let renderer_started = Instant::now();
    let mut renderer = Renderer::new_for_backend(&device, &queue, backend);
    let renderer_init_ms = renderer_started.elapsed().as_secs_f64() * 1000.;
    let geometry_started = Instant::now();
    let mut geometry = Vec::with_capacity(TRIANGLES);
    let normal = Vec3d::new(0., 0., 1.);
    let color = [0.72, 0.24, 0.12];
    for y in 0..GRID_Y {
        for x in 0..GRID_X {
            let a = Vec3d::new(f64::from(x), f64::from(y), 0.);
            let b = Vec3d::new(f64::from(x + 1), f64::from(y), 0.);
            let c = Vec3d::new(f64::from(x + 1), f64::from(y + 1), 0.);
            let d = Vec3d::new(f64::from(x), f64::from(y + 1), 0.);
            for positions in [[a, b, c], [a, c, d]] {
                geometry.push(Triangle {
                    positions,
                    normal,
                    corner_normals: None,
                    uv: [Vec2f::new(0., 0.); 3],
                    material: None,
                    corner_colors: None,
                    color,
                    alpha: 1.,
                    surface_material: None,
                    locked: false,
                    selected: false,
                    painted: true,
                });
            }
        }
    }
    let geometry_build_ms = geometry_started.elapsed().as_secs_f64() * 1000.;
    let upload_started = Instant::now();
    if std::env::var_os("RYSMO_RENDERER_EMPTY_SCENE").is_none() {
        renderer.scene.upsert(1, &geometry, ObjectState::default());
    }
    renderer.scene.finish();
    let scene_upload_encode_ms = upload_started.elapsed().as_secs_f64() * 1000.;
    let mut camera = Camera3d {
        position: Vec3d::new(120., 75., 230.),
        up_vector: Some(Vec3d::new(0., 1., 0.)),
        ..Default::default()
    };
    camera.look_along(Vec3d::new(0., 0., -1.));
    camera.orthographic_height = Some(180.);
    let settings = RenderSettings {
        accumulate: false,
        antialiasing: false,
        temporal_antialiasing: false,
        msaa: false,
        ambient_occlusion: false,
        bloom: false,
        shadows: false,
        contact_shadows: false,
        show_axes: false,
        show_ground: false,
        procedural_sky: false,
        ..Default::default()
    };
    let mut view = ViewParams {
        camera: &camera,
        size: (WIDTH, HEIGHT),
        settings: &settings,
        mode: DisplayMode::Solid,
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
        lights: false,
        continuing: false,
    };
    let frame_timing = std::env::var_os("RYSMO_RENDERER_NO_FRAME_TIMING").is_none();
    renderer.set_frame_timing(frame_timing);
    let mut first_frame_wall_ms = None;
    let mut first_frame_encode_ms = None;
    let mut first_frame_phases_ms = None;
    let mut warmup_wall_ms = Vec::with_capacity(3);
    let mut wall_ms = Vec::with_capacity(21);
    let mut encode_ms = Vec::with_capacity(21);
    let mut gpu_ms = Vec::with_capacity(21);
    let mut paired_wall_ms = [Vec::with_capacity(21), Vec::with_capacity(21)];
    let mut paired_encode_ms = [Vec::with_capacity(21), Vec::with_capacity(21)];
    let mut paired_prepass_draws = [None, None];
    for frame in 0..24 {
        for direct in [true, false] {
            let path = usize::from(!direct);
            view.sample = (!direct).then_some(0);
            view.continuing = frame > 0;
            let start = Instant::now();
            renderer.render(&view);
            if frame == 0 && direct {
                first_frame_encode_ms = Some(renderer.stats.encode.as_secs_f64() * 1000.);
                first_frame_phases_ms = Some(serde_json::json!({
                    "target_setup": renderer.stats.target_setup.as_secs_f64() * 1000.,
                    "frame_setup": renderer.stats.frame_setup.as_secs_f64() * 1000.,
                    "command_recording": renderer.stats.command_recording.as_secs_f64() * 1000.,
                    "prepass_draws": renderer.stats.prepass_draws
                }));
            }
            if frame == 0 {
                paired_prepass_draws[path] = Some(renderer.stats.prepass_draws);
            }
            renderer.wait_idle();
            let completed_ms = start.elapsed().as_secs_f64() * 1000.;
            if frame == 0 && direct {
                first_frame_wall_ms = Some(completed_ms);
            }
            if frame >= 3 {
                paired_wall_ms[path].push(completed_ms);
                paired_encode_ms[path].push(renderer.stats.encode.as_secs_f64() * 1000.);
                if direct {
                    wall_ms.push(completed_ms);
                    encode_ms.push(renderer.stats.encode.as_secs_f64() * 1000.);
                }
                if frame_timing
                    && let Some(time) = renderer.take_frame_time()
                    && direct
                {
                    gpu_ms.push(time);
                }
            } else if direct {
                warmup_wall_ms.push(completed_ms);
            }
        }
    }
    view.continuing = true;
    view.sample = None;
    renderer.render(&view);
    renderer.wait_idle();
    assert_eq!(renderer.stats.prepass_draws, 0, "eligible Solid mode must skip the G-buffer pass");
    let (_, _, direct_pixels) = renderer.read_output().expect("read direct-depth benchmark frame");
    view.sample = Some(0);
    renderer.render(&view);
    renderer.wait_idle();
    let (_, _, prepass_pixels) = renderer.read_output().expect("read forced-prepass benchmark frame");
    assert_eq!(renderer.stats.prepass_draws, 1, "forced-prepass control must execute the G-buffer pass");
    assert_eq!(direct_pixels, prepass_pixels, "direct-depth and G-buffer paths must render the same pixels");

    view.sample = None;
    renderer.render(&view);
    renderer.wait_idle();
    let summarize = |values: &mut Vec<f64>| -> Option<serde_json::Value> {
        if values.is_empty() {
            return None;
        }
        values.sort_by(f64::total_cmp);
        Some(serde_json::json!({
            "median_ms": values[values.len() / 2],
            "p95_ms": values[((values.len() - 1) * 95 / 100).min(values.len() - 1)],
            "samples": values.len()
        }))
    };
    let rss_kib = std::fs::read_to_string("/proc/self/status").ok().and_then(|status| {
        status
            .lines()
            .find(|line| line.starts_with("VmRSS:"))
            .and_then(|line| line.split_whitespace().nth(1)?.parse::<u64>().ok())
    });
    if let Some(path) = std::env::var_os("RYSMO_RENDERER_BENCH_OUTPUT") {
        let (width, height, pixels) = renderer.read_output().expect("read benchmark frame");
        image::save_buffer(std::path::Path::new(&path), &pixels, width, height, image::ColorType::Rgba8)
            .expect("save benchmark frame");
    }
    eprintln!(
        "renderer-frame-benchmark: {}",
        serde_json::json!({
            "adapter": info.name,
            "backend": format!("{:?}", backend),
            "resolution": [WIDTH, HEIGHT],
            "triangles": TRIANGLES,
            "scene_geometry_enabled": std::env::var_os("RYSMO_RENDERER_EMPTY_SCENE").is_none(),
            "frame_timing_enabled": frame_timing,
            "triangle_cpu_bytes": geometry.capacity() * std::mem::size_of::<Triangle>(),
            "renderer_init_ms": renderer_init_ms,
            "geometry_build_ms": geometry_build_ms,
            "scene_upload_encode_ms": scene_upload_encode_ms,
            "first_frame_render_and_wait_ms": first_frame_wall_ms,
            "first_frame_cpu_encode_ms": first_frame_encode_ms,
            "first_frame_cpu_phases_ms": first_frame_phases_ms,
            "warmup_render_and_wait": summarize(&mut warmup_wall_ms),
            "render_and_wait": summarize(&mut wall_ms),
            "cpu_encode": summarize(&mut encode_ms),
            "gpu_frame": summarize(&mut gpu_ms),
            "paired_depth_paths": {
                "direct_forward_depth": {
                    "warm_render_and_wait": summarize(&mut paired_wall_ms[0]),
                    "cpu_encode": summarize(&mut paired_encode_ms[0]),
                    "prepass_draws": paired_prepass_draws[0]
                },
                "forced_prepass": {
                    "warm_render_and_wait": summarize(&mut paired_wall_ms[1]),
                    "cpu_encode": summarize(&mut paired_encode_ms[1]),
                    "prepass_draws": paired_prepass_draws[1]
                }
            },
            "process_rss_kib": rss_kib
        })
    );
}
