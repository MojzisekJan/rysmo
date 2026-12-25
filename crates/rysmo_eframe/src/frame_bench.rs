//! Times of whole window frames, on models of many boxes. Needs a GPU.
//!
//! ```sh
//! cargo test --release -p rysmo_eframe --lib window_frames -- --ignored --nocapture
//! ```
//!
//! `RYSMO_BENCH_BOXES` sets the number of boxes, `RYSMO_BENCH_RUNS` the frames of each
//! measurement, `RYSMO_BENCH_ONLY` runs the measurements whose name contains it and
//! `RYSMO_BENCH_MODEL` opens a native file instead of the generated models.
use super::App;
use eframe::{
    App as _, egui,
    egui_wgpu::{RenderState, Renderer, RendererOptions, wgpu},
};
use rysmo_math::{DMat4, DVec3};
use rysmo_model::{Command, Definition, DefinitionId, Document, Editor, Element, Instance, InstanceId};
use std::time::Instant;

fn number(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|value| value.parse().ok()).unwrap_or(default)
}

fn cube() -> Editor {
    let mut editor = Editor::new();
    let square = Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: None };
    editor.apply(square).unwrap();
    let face = editor.mesh().faces().next().unwrap().0;
    editor.apply(Command::PushPull { face, distance: 1., keep_base: false }).unwrap();
    editor
}

fn everything(editor: &Editor) -> Vec<Element> {
    let mesh = editor.mesh();
    let geometry = mesh.faces().map(|(id, _)| Element::Face(id));
    let geometry = geometry.chain(mesh.edges().map(|(id, _)| Element::Edge(id)));
    geometry.chain(editor.active().instances.keys().map(|id| Element::Instance(*id))).collect()
}

/// Boxes in the model's own mesh.
fn raw(count: usize) -> Document {
    let mut editor = cube();
    let side = (count.isqrt() as u32).max(2);
    for direction in [DVec3::X, DVec3::Y] {
        let elements = everything(&editor);
        editor.apply(Command::Copy { elements, offset: direction * 2., copies: side - 1 }).unwrap();
    }
    editor.doc().clone()
}

/// Boxes that are groups of their own, or places of one component.
fn placed(count: usize, shared: bool) -> Document {
    let cube = cube();
    let mut doc = Document::new();
    let side = count.isqrt().max(2);
    let mut definition = DefinitionId(0);
    for n in 0..side * side {
        if n == 0 || !shared {
            definition = DefinitionId(doc.reserve_id());
            let mesh = cube.mesh().with_fresh_ids(|| doc.reserve_id()).unwrap();
            doc.definitions.insert(definition, Definition { mesh, group: !shared, ..Default::default() }.into());
        }
        let at = DVec3::new((n % side) as f64 * 2., (n / side) as f64 * 2., 0.);
        let instance = Instance {
            definition,
            transform: DMat4::from_translation(at),
            name: String::new(),
            tag: None,
            material: None,
            hidden: false,
            glued_to: None,
            attributes: Default::default(),
        };
        let id = InstanceId(doc.reserve_id());
        doc.root_mut().instances.insert(id, instance);
    }
    doc
}

fn gpu() -> RenderState {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("a graphics adapter");
    let descriptor = wgpu::DeviceDescriptor { required_limits: adapter.limits(), ..Default::default() };
    let (device, queue) = pollster::block_on(adapter.request_device(&descriptor)).unwrap();
    let target_format = wgpu::TextureFormat::Rgba8Unorm;
    let renderer = Renderer::new(&device, target_format, RendererOptions::default());
    RenderState {
        adapter,
        available_adapters: Vec::new(),
        instance,
        device,
        queue,
        target_format,
        renderer: std::sync::Arc::new(egui::mutex::RwLock::new(renderer)),
    }
}

struct Window {
    ctx: egui::Context,
    app: App,
    host: eframe::Frame,
    time: f64,
}

impl Window {
    fn open(gpu: &RenderState, document: Document, settings: &std::path::Path) -> Self {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(true);
        let mut creation = eframe::CreationContext::_new_kittest(ctx.clone());
        creation.wgpu_render_state = Some(gpu.clone());
        let model = settings.join("bench.rysmo").to_string_lossy().into_owned();
        let app = App::new(&creation, Some((model, document)), Some(settings.to_path_buf())).unwrap();
        Self { ctx, app, host: eframe::Frame::_new_kittest(), time: 0. }
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        self.time += 1. / 60.;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600., 1000.))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let (app, host) = (&mut self.app, &mut self.host);
        let mut output = self.ctx.run_ui(input, |ui| app.ui(ui, host));
        output.textures_delta.clear();
        std::hint::black_box(self.ctx.tessellate(output.shapes, 1.));
        self.app.gpu.device.poll(wgpu::PollType::Poll).unwrap();
    }

    fn measure(&mut self, name: &str, mut change: impl FnMut(&mut Self, usize) -> Vec<egui::Event>) {
        if std::env::var("RYSMO_BENCH_ONLY").is_ok_and(|only| !name.contains(&only)) {
            return;
        }
        let runs = number("RYSMO_BENCH_RUNS", 30).max(3);
        let mut times = Vec::with_capacity(runs);
        for step in 0..runs + 3 {
            let start = Instant::now();
            let events = change(self, step);
            self.frame(events);
            if step >= 3 {
                times.push(start.elapsed().as_secs_f64() * 1000.);
            }
            // A window never gets more than a few frames ahead of the GPU.
            let wait = wgpu::PollType::Wait { submission_index: None, timeout: None };
            self.app.gpu.device.poll(wait).unwrap();
        }
        times.sort_by(f64::total_cmp);
        println!("| {name} | {:.3} | {:.3} |", times[runs / 2], times[(runs * 95).div_ceil(100) - 1]);
    }
}

#[test]
#[ignore = "Manual measurement of whole frames; needs a GPU"]
fn window_frames() {
    let settings = std::env::temp_dir().join(format!("rysmo-frame-bench-{}", std::process::id()));
    std::fs::create_dir_all(&settings).unwrap();
    let count = number("RYSMO_BENCH_BOXES", 2000);
    let models = match std::env::var_os("RYSMO_BENCH_MODEL") {
        Some(path) => vec![("file".into(), crate::load_native(path.as_ref()).unwrap())],
        None => vec![
            (format!("{count} raw"), raw(count)),
            (format!("{count} groups"), placed(count, false)),
            (format!("{count} component"), placed(count, true)),
        ],
    };
    let gpu = gpu();
    println!("| frame | median ms | p95 ms |\n|---|---:|---:|");
    for (model, document) in models {
        let mut window = Window::open(&gpu, document, &settings);
        window.app.editor.welcome = false;
        for _ in 0..30 {
            window.frame(Vec::new());
        }
        let name = |what: &str| format!("{model}: {what}");
        let centre = egui::pos2(900., 520.);
        let moved =
            move |step: usize| vec![egui::Event::PointerMoved(centre + egui::vec2(step as f32 * 3., step as f32))];
        window.measure(&name("nothing happening"), |_, _| Vec::new());
        window.measure(&name("pointer moving"), |_, step| moved(step));
        window.measure(&name("camera turning"), |window, _| {
            window.app.editor.camera.yaw += 0.01;
            Vec::new()
        });
        let all = everything(&window.app.editor.editor);
        let one = match all.last() {
            Some(Element::Instance(id)) => vec![Element::Instance(*id)],
            _ => vec![all[0]],
        };
        for (what, elements) in [("one", one), ("all", all)] {
            window.measure(&name(&format!("selecting {what}")), |window, step| {
                let picked = if step % 2 == 0 { elements.clone() } else { Vec::new() };
                window.app.editor.editor.set_selection(picked);
                Vec::new()
            });
            window.app.editor.editor.set_selection(elements.clone());
            window.measure(&name(&format!("{what} selected, camera turning")), |window, _| {
                window.app.editor.camera.yaw += 0.01;
                Vec::new()
            });
            window.measure(&name(&format!("moved {what}")), |window, _| {
                let command = Command::Move { elements: elements.clone(), offset: DVec3::Z * 0.01 };
                window.app.editor.editor.apply(command).unwrap();
                Vec::new()
            });
            // With the Move tool: grab the model and drag it over the view.
            window.app.editor.set_tool(rysmo_tools::ToolKind::Move);
            let press = |pressed| egui::Event::PointerButton {
                pos: centre,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            window.frame(vec![egui::Event::PointerMoved(centre)]);
            window.frame(vec![press(true)]);
            window.measure(&name(&format!("dragging {what}")), |_, step| moved(step + 4));
            window.app.editor.set_tool(rysmo_tools::ToolKind::Select);
            window.frame(vec![press(false)]);
        }
    }
    let _ = std::fs::remove_dir_all(settings);
}

#[test]
#[ignore = "Needs a GPU"]
fn a_moved_selection_is_in_motion_for_one_frame() {
    let settings = std::env::temp_dir().join(format!("rysmo-motion-{}", std::process::id()));
    std::fs::create_dir_all(&settings).unwrap();
    let mut window = Window::open(&gpu(), placed(4, false), &settings);
    window.app.editor.welcome = false;
    let elements = everything(&window.app.editor.editor);
    window.app.editor.editor.set_selection(elements.clone());
    window.frame(Vec::new());
    assert!(!window.app.renderer.scene.moving());
    window.app.editor.editor.apply(Command::Move { elements, offset: DVec3::Z }).unwrap();
    window.frame(Vec::new());
    assert!(window.app.renderer.scene.moving());
    window.app.editor.camera.yaw += 0.01;
    window.frame(Vec::new());
    assert!(!window.app.renderer.scene.moving());
    std::fs::remove_dir_all(settings).unwrap();
}
