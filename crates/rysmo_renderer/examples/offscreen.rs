//! Minimal host integration: create a wgpu device, submit one scene, and save a frame.
//!
//! Run with `cargo run -p rysmo_renderer --example offscreen -- output.png`.

use rysmo_renderer::math::vec::{Vec2f, Vec3d};
use rysmo_renderer::{
    Camera3d, DisplayMode, ObjectState, RenderSettings, Renderer, SceneSink, Tonemapper, Triangle, ViewParams,
};

fn main() {
    pollster::block_on(render());
}

async fn render() {
    let instance = rysmo_renderer::wgpu::Instance::new(
        rysmo_renderer::wgpu::InstanceDescriptor::new_without_display_handle().with_env(),
    );
    let adapter = instance
        .request_adapter(&rysmo_renderer::wgpu::RequestAdapterOptions::default())
        .await
        .expect("a native wgpu adapter is required");
    println!("Adapter: {:?}", adapter.get_info());
    let backend = adapter.get_info().backend;
    let required_limits = if backend == rysmo_renderer::wgpu::Backend::Gl {
        rysmo_renderer::wgpu::Limits::downlevel_webgl2_defaults()
    } else {
        Default::default()
    };
    let (device, queue) = adapter
        .request_device(&rysmo_renderer::wgpu::DeviceDescriptor { required_limits, ..Default::default() })
        .await
        .expect("request wgpu device");
    rysmo_renderer::check_support(&adapter, &device).expect("adapter supports the renderer");

    // Keep the vertex winding consistent with the +Z normal so the camera above
    // the XY plane sees the front face (the renderer culls back-facing triangles).
    let p = [Vec3d::new(-32., -32., 0.), Vec3d::new(32., -32., 0.), Vec3d::new(0., 32., 0.)];
    let triangle = Triangle {
        positions: p,
        normal: Vec3d::new(0., 0., 1.),
        corner_normals: None,
        uv: [Vec2f::default(); 3],
        material: None,
        corner_colors: None,
        color: [0.15, 0.55, 0.95],
        alpha: 1.,
        surface_material: None,
        locked: false,
        selected: false,
        painted: false,
    };
    let mut renderer = Renderer::new_for_backend(&device, &queue, backend);
    renderer.scene.upsert(1, &[triangle], ObjectState::default());
    renderer.scene.finish();

    let mut camera = Camera3d { position: Vec3d::new(0., 0., 120.), ..Default::default() };
    camera.look_along(Vec3d::new(0., 0., -1.));
    camera.orthographic_height = Some(100.);
    let settings = RenderSettings { accumulate: false, show_axes: false, show_ground: false, ..Default::default() };
    renderer.render(&ViewParams {
        camera: &camera,
        size: (640, 480),
        settings: &settings,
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
        section_edges: &[],
        guides: &[],
        world_bounds: None,
        outline_width: 0,
        sample: None,
        lights: false,
        continuing: false,
    });
    renderer.wait_idle();
    let (width, height, pixels) = renderer.read_output().expect("read rendered frame");
    let output = std::env::args().nth(1).unwrap_or_else(|| "rysmo-renderer.png".into());
    image::save_buffer(&output, &pixels, width, height, image::ColorType::Rgba8).expect("write PNG");
    println!("Saved {width}x{height} rendered frame to {output}");
}
