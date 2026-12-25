//! eframe host for the shared Rysmo editor and independent wgpu renderer.
mod adapter;
mod editor_host;
#[cfg(all(not(target_arch = "wasm32"), not(any(target_os = "android", target_os = "ios"))))]
mod input_script;
pub use editor_host::App;
#[cfg(not(target_arch = "wasm32"))]
use rysmo_model::Document;

#[cfg(target_arch = "wasm32")]
pub fn start() {
    use wasm_bindgen::JsCast;
    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window().unwrap().document().unwrap();
        if rysmo_app::query_has("webgpu") && !browser_has_webgpu_adapter().await {
            if let Some(element) = document.get_element_by_id("loading-status") {
                element.set_text_content(Some(
                    "WebGPU is unavailable in this browser. Remove ?webgpu to use automatic backend selection.",
                ));
            }
            return;
        }
        let canvas =
            document.get_element_by_id("rysmo-canvas").unwrap().dyn_into::<web_sys::HtmlCanvasElement>().unwrap();
        let runner = eframe::WebRunner::new();
        // eframe installs touchmove on `document`, where browsers default the
        // listener to passive. CSS `touch-action: none` keeps gestures inside
        // the model canvas, so touch events must not call preventDefault there.
        let mut options = eframe::WebOptions {
            should_prevent_default: Box::new(|event| !matches!(event, eframe::egui::Event::Touch { .. })),
            ..Default::default()
        };
        let requested_backends = if rysmo_app::query_has("webgl") {
            Some(eframe::egui_wgpu::wgpu::Backends::GL)
        } else if rysmo_app::query_has("webgpu") {
            Some(eframe::egui_wgpu::wgpu::Backends::BROWSER_WEBGPU)
        } else {
            None
        };
        if let Some(backends) = requested_backends
            && let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup
        {
            setup.instance_descriptor.backends = backends;
        }
        let result = runner.start(canvas, options, Box::new(|cc| Ok(Box::new(App::new(cc, None, None)?)))).await;
        if let Err(error) = result
            && let Some(element) = document.get_element_by_id("loading-status")
        {
            element.set_text_content(Some(&format!("Cannot start eframe editor: {error:?}")));
        }
    });
}

#[cfg(target_arch = "wasm32")]
async fn browser_has_webgpu_adapter() -> bool {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let Some(window) = web_sys::window() else { return false };
    let Ok(navigator) = js_sys::Reflect::get(window.as_ref(), &"navigator".into()) else { return false };
    let Ok(gpu) = js_sys::Reflect::get(&navigator, &"gpu".into()) else { return false };
    let Ok(request_adapter) =
        js_sys::Reflect::get(&gpu, &"requestAdapter".into()).and_then(|value| value.dyn_into::<js_sys::Function>())
    else {
        return false;
    };
    let Ok(promise) = request_adapter.call0(&gpu).and_then(|value| value.dyn_into::<js_sys::Promise>()) else {
        return false;
    };
    JsFuture::from(promise).await.is_ok_and(|adapter| !adapter.is_null() && !adapter.is_undefined())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_native(path: &std::path::Path) -> Result<Document, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    rysmo_io::load(&text).map_err(|e| e.to_string())
}

/// Manual viewport-only capture for renderer comparisons on headless GPU adapters.
#[cfg(all(test, not(target_arch = "wasm32")))]
mod viewport_capture {
    use super::*;
    use eframe::egui_wgpu::wgpu;
    use rysmo_renderer::{Renderer, ViewParams};

    #[test]
    #[ignore = "Manual headless GPU capture; set RYSMO_EFRAME_VIEWPORT_CAPTURE to choose the PNG path"]
    fn gpu_capture_shared_demo_viewport() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle().with_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("A native GPU/software adapter is required for this capture");
        let backend = adapter.get_info().backend;
        let limits =
            if backend == wgpu::Backend::Gl { wgpu::Limits::downlevel_webgl2_defaults() } else { Default::default() };
        let (device, queue) = pollster::block_on(
            adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }),
        )
        .expect("request device");
        rysmo_renderer::check_support(&adapter, &device).expect("renderer adapter support");

        let document = if let Some(path) = std::env::var_os("RYSMO_EFRAME_VIEWPORT_DOCUMENT") {
            load_native(std::path::Path::new(&path)).expect("load viewport capture document")
        } else {
            let mut editor = rysmo_app::EditorApp::new(rysmo_model::Editor::new());
            rysmo_app::create_demo(&mut editor);
            editor.editor.doc().clone()
        };
        let requested = std::env::var("RYSMO_EFRAME_VIEWPORT_FACE_STYLE").ok();
        let styles: Vec<(&str, rysmo_model::FaceStyle)> = if let Some(name) = requested.as_deref() {
            vec![(name, parse_face_style(name))]
        } else {
            vec![
                ("textured", rysmo_model::FaceStyle::Textured),
                ("shaded", rysmo_model::FaceStyle::Shaded),
                ("monochrome", rysmo_model::FaceStyle::Monochrome),
                ("hidden_line", rysmo_model::FaceStyle::HiddenLine),
                ("wireframe", rysmo_model::FaceStyle::Wireframe),
                ("x_ray", rysmo_model::FaceStyle::XRay),
            ]
        };
        let base_output = std::env::var_os("RYSMO_EFRAME_VIEWPORT_CAPTURE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| "/tmp/rysmo-eframe-headless-viewport.png".into());
        for (name, face_style) in styles {
            let mut styled_document = document.clone();
            styled_document.style.faces = face_style;
            let editor = rysmo_app::EditorApp::new(rysmo_model::Editor::with_document(styled_document));
            let style = editor.editor.doc().style;
            let mut cache = adapter::SceneCache::default();
            let scene = adapter::scene_with_context_cached(
                editor.editor.doc(),
                editor.editor.context(),
                device.limits().max_texture_dimension_2d,
                &mut cache,
            )
            .expect("convert viewport scene");
            let eye = editor.camera.eye() * rysmo_renderer::UNITS_PER_METRE;
            let profiles: Vec<_> = scene
                .profiles
                .iter()
                .filter(|profile| {
                    let midpoint = (profile.start + profile.end) * 0.5;
                    let towards_eye = rysmo_renderer::math::vec::Vec3d::from_array(eye.to_array()) - midpoint;
                    let facing = |normal: &rysmo_renderer::math::vec::Vec3d| {
                        normal.x() * towards_eye.x() + normal.y() * towards_eye.y() + normal.z() * towards_eye.z()
                    };
                    match &profile.second_normal {
                        Some(second) => facing(&profile.first_normal) * facing(second) <= 0.,
                        None => true,
                    }
                })
                .flat_map(|profile| [(profile.start, profile.color), (profile.end, profile.color)])
                .collect();
            let mut renderer = Renderer::new_for_backend(&device, &queue, backend);
            scene.upload(&mut renderer.scene, None);
            rysmo_renderer::SceneSink::finish(&mut renderer.scene);
            let size = (1280, 720);
            let (settings, mode, tonemapper) = editor_host::renderer_configuration(
                style,
                editor_host::RendererInput {
                    photo_active: false,
                    canvas_size: rysmo_math::DVec2::new(size.0 as f64, size.1 as f64),
                    pixels_per_point: 1.,
                    target_size: size,
                    environment_image: None,
                    has_glowing_material: editor.editor.doc().materials.values().any(|material| material.glow > 0.),
                    web: false,
                },
            );
            let camera = adapter::camera(&editor.camera);
            let view = ViewParams {
                camera: &camera,
                size,
                settings: &settings,
                mode,
                tonemapper,
                points: &[],
                edges: &scene.edges,
                kept_lines: [None; 4],
                moved_lines: None,
                faded_edges: &scene.faded_edges,
                profiles: &profiles,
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
            renderer.render(&view);
            renderer.wait_idle();
            let (width, height, pixels) = renderer.read_output().expect("read headless viewport target");
            let output = if requested.is_some() {
                base_output.clone()
            } else if base_output.to_string_lossy().contains("{mode}") {
                std::path::PathBuf::from(base_output.to_string_lossy().replace("{mode}", name))
            } else {
                base_output.with_file_name(format!("{}-{name}.png", base_output.file_stem().unwrap().to_string_lossy()))
            };
            image::save_buffer(&output, &pixels, width, height, image::ColorType::Rgba8).expect("write viewport PNG");
            eprintln!(
                "Saved {}x{} {mode:?} viewport from {:?} adapter to {}",
                width,
                height,
                adapter.get_info(),
                output.display()
            );
        }
    }

    fn parse_face_style(name: &str) -> rysmo_model::FaceStyle {
        match name {
            "textured" => rysmo_model::FaceStyle::Textured,
            "shaded" => rysmo_model::FaceStyle::Shaded,
            "monochrome" => rysmo_model::FaceStyle::Monochrome,
            "hidden_line" => rysmo_model::FaceStyle::HiddenLine,
            "wireframe" => rysmo_model::FaceStyle::Wireframe,
            "x_ray" => rysmo_model::FaceStyle::XRay,
            other => panic!("unsupported viewport face style: {other}"),
        }
    }
}

#[cfg(all(test, not(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))))]
mod live_mcp_tests {
    use std::{
        io::{Read, Write},
        net::TcpStream,
        time::{Duration, Instant},
    };

    use rysmo_app::{EditorApp, host::Runtime};
    use rysmo_model::Editor;
    use serde_json::{Value, json};

    fn request(runtime: &mut Runtime, app: &mut EditorApp, address: &str, line: String) -> Value {
        let mut stream = TcpStream::connect(address).expect("connect to the live MCP listener");
        stream.set_nonblocking(true).expect("set the test client nonblocking");
        stream.write_all(line.as_bytes()).expect("send MCP request");
        stream.write_all(b"\n").expect("terminate MCP request");

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut response = Vec::new();
        let mut chunk = [0; 8192];
        loop {
            runtime.tick(app, 0.);
            match stream.read(&mut chunk) {
                Ok(0) => panic!("the MCP server closed the request without replying"),
                Ok(read) => {
                    response.extend_from_slice(&chunk[..read]);
                    if let Some(end) = response.iter().position(|byte| *byte == b'\n') {
                        return serde_json::from_slice(&response[..end]).expect("valid JSON-RPC response");
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => panic!("read MCP response: {error}"),
            }
            assert!(Instant::now() < deadline, "MCP request was not handled on the editor thread");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn tool(
        runtime: &mut Runtime,
        app: &mut EditorApp,
        address: &str,
        token: &str,
        id: u64,
        name: &str,
        args: Value,
    ) -> Value {
        let message = json!({
            "jsonrpc":"2.0",
            "id":id,
            "method":"tools/call",
            "params":{"name":name,"arguments":args}
        });
        request(runtime, app, address, rysmo_mcp::add_token(&message.to_string(), token))
    }

    #[test]
    fn authenticated_tcp_mcp_edits_the_eframe_document_on_its_runtime_thread() {
        let mut app = EditorApp::new(Editor::new());
        let mut runtime = Runtime::default();
        let wakes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = wakes.clone();
        let wake = move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        };
        let server = runtime.start_mcp(&mut app, 0, wake).expect("start MCP on an ephemeral localhost port");
        let address = format!("127.0.0.1:{}", server.port);
        assert_eq!(app.mcp.as_ref().map(|(port, _)| *port), Some(server.port));
        assert!(runtime.has_live_requests());
        assert!(!runtime.needs_poll(&app), "an idle server must not keep the window repainting");

        let unauthorized = json!({
            "jsonrpc":"2.0","id":1,"method":"tools/list","params":{}
        });
        let denied = request(&mut runtime, &mut app, &address, unauthorized.to_string());
        assert_eq!(denied["error"]["code"], -32001);

        let drawn = tool(
            &mut runtime,
            &mut app,
            &address,
            &server.token,
            2,
            "draw_rectangle",
            json!({"corner":[0,0,0],"width":2.0,"depth":1.0}),
        );
        assert_eq!(drawn["result"]["isError"], false);
        let deadline = Instant::now() + Duration::from_secs(10);
        while wakes.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            assert!(Instant::now() < deadline, "the request did not wake the window");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(app.editor.mesh().face_count(), 1);
        assert_eq!(app.editor.mesh().edge_count(), 4);
        assert!(app.editor.is_dirty());

        let described = tool(&mut runtime, &mut app, &address, &server.token, 3, "describe_model", json!({}));
        assert_eq!(described["result"]["structuredContent"]["counts"]["faces"], 1);
        assert_eq!(described["result"]["structuredContent"]["counts"]["edges"], 4);

        let undone = tool(&mut runtime, &mut app, &address, &server.token, 4, "undo", json!({}));
        assert_eq!(undone["result"]["isError"], false);
        assert_eq!(app.editor.mesh().face_count(), 0);
        assert_eq!(app.editor.mesh().edge_count(), 0);
    }
}
