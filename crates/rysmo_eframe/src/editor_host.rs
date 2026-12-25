//! The existing editor UI and commands hosted by eframe.
use crate::adapter;
use eframe::{
    egui,
    egui_wgpu::{self, wgpu},
};
use rysmo_app::{
    EditorApp,
    host::Runtime,
    input::{self, PointerButton, ViewportEvent},
};
use rysmo_math::{DVec2, DVec4};
use rysmo_model::{AntiAliasing, FaceStyle, Lighting, StudioEnvironment, Style, ToneMapping};
use rysmo_model::{Document, Editor};
use rysmo_renderer::{DisplayMode, KeptLines, RenderSettings, Renderer, SceneSink, Tonemapper, Triangle, ViewParams};
use std::{
    hash::{Hash, Hasher},
    sync::Arc,
};

type OverlayLine = (rysmo_renderer::math::vec::Vec3d, [f32; 4]);
type EnvironmentImageResult = Result<Arc<rysmo_renderer::types::environment::EnvironmentImage>, String>;

/// The decoded panorama, kept until the document refers to different image bytes.
#[derive(Default)]
struct EnvironmentCache(Option<(Arc<Vec<u8>>, EnvironmentImageResult)>);

impl EnvironmentCache {
    /// HDR input stays scene-linear; PNG and JPEG values are converted from sRGB
    /// before lighting.
    fn image(
        &mut self,
        doc: &Document,
    ) -> Result<Option<Arc<rysmo_renderer::types::environment::EnvironmentImage>>, String> {
        let Some(id) = doc.style.environment_image else {
            self.0 = None;
            return Ok(None);
        };
        let bytes = &doc.images.get(&id).ok_or("the referenced image is missing")?.bytes;
        if self.0.as_ref().is_none_or(|(decoded, _)| !Arc::ptr_eq(decoded, bytes)) {
            self.0 = Some((bytes.clone(), decode_environment(bytes).map(Arc::new)));
        }
        self.0.as_ref().expect("decoded above").1.clone().map(Some)
    }
}

pub(super) struct RendererInput {
    pub(super) photo_active: bool,
    pub(super) canvas_size: DVec2,
    pub(super) pixels_per_point: f32,
    pub(super) target_size: (u32, u32),
    pub(super) environment_image: Option<Arc<rysmo_renderer::types::environment::EnvironmentImage>>,
    pub(super) has_glowing_material: bool,
    pub(super) web: bool,
}

fn should_frame_startup_document(supplied: bool, document: &Document) -> bool {
    supplied && document.camera.is_none() && document.definition_bounds(None).is_some()
}

#[cfg(any(target_os = "android", test))]
fn lost_focus(previous: Option<bool>, current: Option<bool>) -> bool {
    previous == Some(true) && current == Some(false)
}

fn updated_window_title(current: Option<&str>, editor: &EditorApp) -> Option<String> {
    let title = editor.document_title();
    (current != Some(title.as_str())).then_some(title)
}

#[cfg(target_arch = "wasm32")]
fn update_canvas_title(editor: &EditorApp) {
    let canvas = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("rysmo-canvas"));
    let Some(canvas) = canvas else { return };
    let current = canvas.get_attribute("alt");
    if let Some(title) = updated_window_title(current.as_deref(), editor) {
        let _ = canvas.set_attribute("alt", &title);
        let _ = canvas.set_attribute("aria-label", &title);
    }
}

#[cfg(target_arch = "wasm32")]
fn set_canvas_renderer_backend(backend: wgpu::Backend) {
    if let Some(canvas) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("rysmo-canvas"))
    {
        let _ = canvas.set_attribute("data-wgpu-backend", &format!("{backend:?}"));
    }
}

#[derive(Default)]
struct OverlayScratch {
    selected: Vec<OverlayLine>,
    selected_edges: Vec<rysmo_mesh::EdgeId>,
    guides: Vec<OverlayLine>,
    guide_dashes: Vec<OverlayLine>,
    axes: Vec<OverlayLine>,
    dashed: Vec<OverlayLine>,
    dashed_preview: Vec<OverlayLine>,
    previews: Vec<OverlayLine>,
    faded_edges: Vec<OverlayLine>,
    profiles: Vec<OverlayLine>,
}

#[derive(Default)]
struct WorldBoundsCache {
    version: Option<(u64, u64)>,
    bounds: Option<rysmo_renderer::math::bbox::Bbox3d>,
}

impl WorldBoundsCache {
    fn get_or_compute(
        &mut self,
        version: (u64, u64),
        compute: impl FnOnce() -> Option<rysmo_renderer::math::bbox::Bbox3d>,
    ) -> Option<rysmo_renderer::math::bbox::Bbox3d> {
        if self.version != Some(version) {
            self.bounds = compute();
            self.version = Some(version);
        }
        self.bounds
    }

    fn for_document(&mut self, version: (u64, u64), document: &Document) -> Option<rysmo_renderer::math::bbox::Bbox3d> {
        self.get_or_compute(version, || {
            document.definition_bounds(None).map(|(min, max)| {
                use rysmo_renderer::math::{bbox::Bbox3d, vec::Vec3d};
                Bbox3d::new(
                    Vec3d::from_array((min * rysmo_renderer::UNITS_PER_METRE).to_array()),
                    Vec3d::from_array((max * rysmo_renderer::UNITS_PER_METRE).to_array()),
                )
            })
        })
    }
}

#[derive(Default)]
struct MaterialGlowCache {
    version: Option<(u64, u64)>,
    has_glow: bool,
}

impl MaterialGlowCache {
    fn for_document(&mut self, version: (u64, u64), document: &Document) -> bool {
        if self.version != Some(version) {
            self.has_glow = document.materials.values().any(|material| material.glow > 0.);
            self.version = Some(version);
        }
        self.has_glow
    }
}

#[cfg(test)]
mod world_bounds_cache_tests {
    use super::WorldBoundsCache;
    use rysmo_math::DVec3;
    use rysmo_mesh::Element;
    use rysmo_model::{Command, Editor};
    use rysmo_renderer::math::{bbox::Bbox3d, vec::Vec3d};
    use std::cell::Cell;

    #[test]
    fn bounds_are_reused_until_document_version_changes() {
        let mut cache = WorldBoundsCache::default();
        let computations = Cell::new(0);
        let first = Bbox3d::new(Vec3d::new(0., 0., 0.), Vec3d::new(1., 2., 3.));
        let second = Bbox3d::new(Vec3d::new(0., 0., 0.), Vec3d::new(4., 5., 6.));

        assert_eq!(
            cache.get_or_compute((1, 1), || {
                computations.set(computations.get() + 1);
                Some(first)
            }),
            Some(first)
        );
        assert_eq!(
            cache.get_or_compute((1, 1), || {
                computations.set(computations.get() + 1);
                Some(second)
            }),
            Some(first)
        );
        assert_eq!(
            cache.get_or_compute((1, 2), || {
                computations.set(computations.get() + 1);
                Some(second)
            }),
            Some(second)
        );
        assert_eq!(computations.get(), 2);
    }

    #[test]
    fn an_empty_document_bounds_result_is_cached_too() {
        let mut cache = WorldBoundsCache::default();
        let computations = Cell::new(0);

        assert_eq!(
            cache.get_or_compute((4, 8), || {
                computations.set(computations.get() + 1);
                None
            }),
            None
        );
        assert_eq!(
            cache.get_or_compute((4, 8), || {
                computations.set(computations.get() + 1);
                Some(Bbox3d::default())
            }),
            None
        );
        assert_eq!(computations.get(), 1);
    }

    #[test]
    fn showing_hidden_geometry_invalidates_cached_empty_bounds() {
        let mut editor = Editor::new();
        editor.apply(Command::DrawLines { lines: vec![[DVec3::ZERO, DVec3::X]], facing: None }).unwrap();
        let edge = editor.doc().root.mesh.edges().next().unwrap().0;
        editor.apply(Command::SetGeometryHidden { elements: vec![Element::Edge(edge)], hidden: true }).unwrap();
        assert!(editor.doc().definition_bounds(None).is_none());

        let mut cache = WorldBoundsCache::default();
        let version = (1, editor.content_revision());
        assert_eq!(cache.for_document(version, editor.doc()), None);

        let mut style = editor.doc().style;
        style.show_hidden_geometry = true;
        editor.apply(Command::SetStyle { style }).unwrap();

        let bounds = cache.for_document((1, editor.content_revision()), editor.doc());
        assert!(bounds.is_some());
    }
}

#[cfg(test)]
mod material_glow_cache_tests {
    use super::MaterialGlowCache;
    use rysmo_model::{Command, Editor};

    #[test]
    fn glow_fact_is_reused_and_invalidated_by_material_edits() {
        let mut editor = Editor::new();
        editor.apply(Command::AddMaterial { name: "Glow".into(), color: [1., 1., 1., 1.], texture: None }).unwrap();
        let material = *editor.doc().materials.keys().next().unwrap();
        let mut cache = MaterialGlowCache::default();
        let first_version = (1, editor.content_revision());

        assert!(!cache.for_document(first_version, editor.doc()));
        editor.apply(Command::SetMaterialGlow { material, glow: 3. }).unwrap();
        let edited_version = (1, editor.content_revision());
        assert_ne!(first_version, edited_version);
        assert!(cache.for_document(edited_version, editor.doc()));
    }
}

#[cfg(test)]
mod lifecycle_focus_tests {
    use super::lost_focus;

    #[test]
    fn recovery_flush_only_follows_a_known_focused_to_unfocused_transition() {
        assert!(lost_focus(Some(true), Some(false)));
        assert!(!lost_focus(None, Some(false)));
        assert!(!lost_focus(Some(false), Some(false)));
        assert!(!lost_focus(Some(true), None));
        assert!(!lost_focus(Some(true), Some(true)));
    }
}

#[cfg(all(test, not(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))))]
#[path = "frame_bench.rs"]
mod frame_bench;

pub struct App {
    editor: EditorApp,
    runtime: Runtime,
    gpu: egui_wgpu::RenderState,
    renderer: Renderer,
    scene: adapter::Scene,
    adapter_cache: adapter::SceneCache,
    world_bounds: WorldBoundsCache,
    material_glow: MaterialGlowCache,
    face_highlights: FaceHighlights,
    face_highlights_key: Option<u64>,
    /// Which scene the renderer has, for the lines it keeps.
    scene_number: u64,
    /// The outlines of the selection, and the document and revision they are of.
    selection_lines: KeptOverlay<(u64, u64)>,
    /// The outlines a tool moves, and their version.
    moved_lines: KeptOverlay<u64>,
    section_scratch: Vec<(rysmo_renderer::math::vec::Vec3d, [f32; 4])>,
    overlay: OverlayScratch,
    pointer_scratch: Vec<ViewportEvent>,
    texture: Option<egui::TextureId>,
    scene_version: (u64, u64, Vec<rysmo_mesh::InstanceId>),
    environment_cache: EnvironmentCache,
    last_view: Option<(rysmo_math::OrbitCamera, RenderSettings, u64, DisplayMode)>,
    last_preview: Option<rysmo_tools::Preview>,
    frames: u64,
    error: Option<String>,
    touch_ignored_until_release: bool,
    #[cfg(target_os = "android")]
    android_last_focus: Option<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    capture: Option<std::path::PathBuf>,
    #[cfg(not(target_arch = "wasm32"))]
    capture_requested: bool,
    #[cfg(all(not(target_arch = "wasm32"), not(any(target_os = "android", target_os = "ios"))))]
    input_script: Option<crate::input_script::Script>,
    #[cfg(all(not(target_arch = "wasm32"), not(any(target_os = "android", target_os = "ios"))))]
    scripted_frame: Option<crate::input_script::Frame>,
    #[cfg(all(not(target_arch = "wasm32"), not(any(target_os = "android", target_os = "ios"))))]
    script_exit_pending: bool,
}
impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        document: Option<(String, Document)>,
        platform_data_dir: Option<std::path::PathBuf>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        rysmo_app::install_ui(&cc.egui_ctx);
        #[cfg(target_arch = "wasm32")]
        rysmo_app::set_repaint_context(cc.egui_ctx.clone());
        let gpu = cc.wgpu_render_state.as_ref().ok_or("Rysmo requires the wgpu backend")?.clone();
        #[cfg(target_arch = "wasm32")]
        set_canvas_renderer_backend(gpu.adapter.get_info().backend);
        rysmo_renderer::check_support(&gpu.adapter, &gpu.device)?;
        let supplied = document.is_some();
        let (name, doc) = document.unwrap_or_else(|| (String::new(), Document::new()));
        let mut editor = EditorApp::new(Editor::with_document(doc));
        editor.load_host_preferences(platform_data_dir);
        let demo = !supplied && rysmo_app::demo_requested();
        if demo {
            rysmo_app::create_demo(&mut editor);
        }
        #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
        let mcp_port = Runtime::requested_mcp_port();
        #[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
        let mcp_port: Option<u16> = None;
        editor.welcome =
            rysmo_app::should_show_at_startup(editor.preferences.show_welcome, supplied, mcp_port.is_some(), demo);
        if supplied {
            editor.path = Some(startup_path(name));
            if should_frame_startup_document(supplied, editor.editor.doc()) {
                editor.zoom_extents();
            }
        }
        let mut adapter_cache = adapter::SceneCache::default();
        let scene = adapter::scene_with_context_cached(
            editor.editor.doc(),
            editor.editor.context(),
            gpu.device.limits().max_texture_dimension_2d,
            &mut adapter_cache,
        )?;
        let mut renderer = Renderer::new_for_backend(&gpu.device, &gpu.queue, gpu.adapter.get_info().backend);
        scene.upload(&mut renderer.scene, None);
        renderer.scene.finish();
        #[allow(unused_mut)]
        let mut runtime = Runtime::default();
        #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
        runtime.start_recovery(&editor, !supplied && !demo);
        #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
        if let Some(port) = mcp_port {
            let repaint = cc.egui_ctx.clone();
            match runtime.start_mcp(&mut editor, port, move || repaint.request_repaint()) {
                Ok(info) => {
                    eprintln!("rysmo: MCP on 127.0.0.1:{} with token {}", info.port, info.token);
                    eprintln!(
                        "rysmo: connect with: rysmo-mcp --connect 127.0.0.1:{} --token {}",
                        info.port, info.token
                    );
                }
                Err(error) => {
                    editor.message = Some(format!("Cannot serve MCP on port {port}: {error}"));
                    eprintln!("rysmo: cannot serve MCP on port {port}: {error}");
                }
            }
        }
        Ok(Self {
            editor,
            runtime,
            gpu,
            renderer,
            scene,
            adapter_cache,
            world_bounds: WorldBoundsCache::default(),
            material_glow: MaterialGlowCache::default(),
            face_highlights: FaceHighlights::default(),
            face_highlights_key: None,
            scene_number: 0,
            selection_lines: KeptOverlay::default(),
            moved_lines: KeptOverlay::default(),
            section_scratch: Vec::new(),
            overlay: OverlayScratch::default(),
            pointer_scratch: Vec::new(),
            texture: None,
            scene_version: (u64::MAX, u64::MAX, Vec::new()),
            environment_cache: EnvironmentCache::default(),
            last_view: None,
            last_preview: None,
            frames: 0,
            error: None,
            touch_ignored_until_release: false,
            #[cfg(target_os = "android")]
            android_last_focus: None,
            #[cfg(not(target_arch = "wasm32"))]
            capture: std::env::var_os("RYSMO_EFRAME_SCREENSHOT")
                .or_else(|| std::env::var_os("RYSMO_SCREENSHOT"))
                .map(Into::into),
            #[cfg(not(target_arch = "wasm32"))]
            capture_requested: false,
            #[cfg(all(not(target_arch = "wasm32"), not(any(target_os = "android", target_os = "ios"))))]
            input_script: crate::input_script::Script::from_env()
                .unwrap_or_else(|error| panic!("invalid RYSMO_INPUT_SCRIPT: {error}")),
            #[cfg(all(not(target_arch = "wasm32"), not(any(target_os = "android", target_os = "ios"))))]
            scripted_frame: None,
            #[cfg(all(not(target_arch = "wasm32"), not(any(target_os = "android", target_os = "ios"))))]
            script_exit_pending: false,
        })
    }
    fn render(&mut self, ctx: &egui::Context) {
        let document_generation = self.editor.document_generation;
        let content_revision = self.editor.editor.content_revision();
        let context = self.editor.editor.context();
        let mut sent = false;
        if !scene_version_matches(&self.scene_version, document_generation, content_revision, context) {
            match adapter::scene_with_context_cached(
                self.editor.editor.doc(),
                context,
                self.gpu.device.limits().max_texture_dimension_2d,
                &mut self.adapter_cache,
            ) {
                Ok(mut scene) => {
                    scene.upload(&mut self.renderer.scene, Some(&self.scene));
                    self.adapter_cache.release_triangles(&mut scene);
                    sent = true;
                    #[cfg(target_arch = "wasm32")]
                    rysmo_app::profile_eframe_surfaces_uploaded(&self.editor);
                    self.scene = scene;
                    self.scene_number += 1;
                    self.scene_version = (document_generation, content_revision, context.to_vec());
                    self.last_view = None;
                    self.error = None;
                }
                Err(error) => {
                    self.error = Some(error);
                    return;
                }
            }
        }
        let preview = drawn_in_scene(self.editor.tools.preview(&self.editor.editor));
        sent |= self.sync_face_highlights(&preview.faces, &preview.instances);
        if sent {
            self.renderer.scene.finish();
        }
        let canvas_size = self.editor.canvas_size();
        let style = self.editor.editor.doc().style;
        let size = viewport_target_size(
            canvas_size,
            ctx.pixels_per_point(),
            self.gpu.device.limits().max_texture_dimension_2d.min(4096),
            style.render_scale,
        );
        let resized = self.renderer.output().is_none_or(|t| (t.width(), t.height()) != size);
        self.error = None;
        let environment_image = if style.lighting == Lighting::Flat {
            None
        } else if style.environment_image.is_some() {
            match self.environment_cache.image(self.editor.editor.doc()) {
                Ok(image) => image,
                Err(error) => {
                    self.error = Some(format!("Environment panorama: {error}"));
                    None
                }
            }
        } else if style.lighting == Lighting::Studio {
            Some(studio_environment_image(style.studio_environment))
        } else {
            None
        };
        let photo_active = self.editor.features.photo.active;
        let has_glowing_material =
            self.material_glow.for_document((document_generation, content_revision), self.editor.editor.doc());
        let (settings, mode, tonemapper) = renderer_configuration(
            style,
            RendererInput {
                photo_active,
                canvas_size,
                pixels_per_point: ctx.pixels_per_point(),
                target_size: size,
                environment_image,
                has_glowing_material,
                web: cfg!(target_arch = "wasm32"),
            },
        );
        let state = (self.editor.camera, settings.clone(), self.editor.editor.revision(), mode);
        let continuing = self.editor.preferences.sleep_renderer
            && !resized
            && self.last_view.as_ref() == Some(&state)
            && self.last_preview.as_ref() == Some(&preview);
        if !continuing || !self.renderer.converged() || self.renderer.streaming() {
            let camera = adapter::camera(&self.editor.camera);
            let overlay = &mut self.overlay;
            let selection = self.selection_lines.of((document_generation, self.editor.editor.revision()), |lines| {
                selection_lines_into(&self.editor.editor, &mut overlay.selected_edges, lines);
            });
            let to_units = rysmo_math::DMat4::from_scale(rysmo_math::DVec3::splat(rysmo_renderer::UNITS_PER_METRE));
            let moved = preview.moved.as_ref().map(|moved| {
                let color = [moved.color[0], moved.color[1], moved.color[2], 1.];
                let lines = self.moved_lines.of(moved.version, |lines| {
                    lines.clear();
                    let ends = moved.lines.iter().flat_map(|(a, b)| [a, b]);
                    let point = |end: &rysmo_math::DVec3| {
                        rysmo_renderer::math::vec::Vec3d::from_array(to_units.transform_point3(*end).to_array())
                    };
                    lines.extend(ends.map(|end| (point(end), color)));
                });
                let transform =
                    to_units * self.editor.editor.context_transform() * moved.transform * to_units.inverse();
                (lines, transform.as_mat4().to_cols_array_2d())
            });
            overlay.selected.clear();
            preview_edge_lines_into(&self.editor.editor, &preview.edges, &mut overlay.selected);
            preview_instance_lines_into(&self.editor.editor, &preview.instances, &mut overlay.selected);
            guide_lines_into(
                &self.scene.guides,
                &self.editor.editor,
                self.editor.camera,
                &mut overlay.guides,
                &mut overlay.guide_dashes,
            );
            axes_lines_into(&self.editor.editor, self.editor.camera, size, &mut overlay.axes);
            let transform = self.editor.editor.context_transform();
            overlay.dashed_preview.clear();
            overlay.previews.clear();
            for line in &preview.lines {
                let color = [line.color[0], line.color[1], line.color[2], 1.];
                let a = rysmo_renderer::math::vec::Vec3d::from_array(
                    (transform.transform_point3(line.a) * rysmo_renderer::UNITS_PER_METRE).to_array(),
                );
                let b = rysmo_renderer::math::vec::Vec3d::from_array(
                    (transform.transform_point3(line.b) * rysmo_renderer::UNITS_PER_METRE).to_array(),
                );
                let target = if line.dashed { &mut overlay.dashed_preview } else { &mut overlay.previews };
                target.extend([(a, color), (b, color)]);
            }
            overlay.dashed.clear();
            if style.show_hidden_geometry {
                dashed_edges_into(&self.scene.ghost_edges, &camera, size, &mut overlay.dashed);
            }
            // Hidden edges are depth-tested, but construction guides belong to the
            // always-visible annotation layer, just like solid point-guide arms.
            dashed_edges_into(&overlay.guide_dashes, &camera, size, &mut overlay.guides);
            dashed_edges_into(&overlay.dashed_preview, &camera, size, &mut overlay.dashed);
            overlay.faded_edges.clear();
            let kept = |lines| Some(KeptLines { version: self.scene_number, lines });
            let mut kept_lines = [
                kept(&self.scene.edges[..]),
                kept(&self.scene.faded_edges),
                Some(selection),
                kept(&self.scene.section_edges),
            ];
            if !model_edges_visible(style) {
                kept_lines[..2].fill(None);
            }
            let section_edges = &mut self.section_scratch;
            section_edges.clear();
            section_plane_lines_into(&self.scene.section_plane_glyphs, &self.editor.editor, style, section_edges);
            overlay.profiles.clear();
            if style.profiles && style.faces != FaceStyle::Wireframe {
                let eye = self.editor.camera.eye() * rysmo_renderer::UNITS_PER_METRE;
                for profile in &self.scene.profiles {
                    let midpoint = (profile.start + profile.end) * 0.5;
                    let towards_eye = rysmo_renderer::math::vec::Vec3d::from_array(eye.to_array()) - midpoint;
                    let facing = |normal: &rysmo_renderer::math::vec::Vec3d| {
                        normal.x() * towards_eye.x() + normal.y() * towards_eye.y() + normal.z() * towards_eye.z()
                    };
                    let silhouette = match &profile.second_normal {
                        Some(second) => facing(&profile.first_normal) * facing(second) <= 0.,
                        None => true,
                    };
                    if silhouette {
                        if profile.in_context {
                            overlay.profiles.extend([(profile.start, profile.color), (profile.end, profile.color)]);
                        } else if !style.edges && style.faces != FaceStyle::Wireframe {
                            overlay.faded_edges.extend([(profile.start, profile.color), (profile.end, profile.color)]);
                        }
                    }
                }
            }
            let world_bounds =
                self.world_bounds.for_document((document_generation, content_revision), self.editor.editor.doc());
            self.renderer.render(&ViewParams {
                camera: &camera,
                size,
                settings: &settings,
                mode,
                tonemapper,
                points: &[],
                edges: &[],
                kept_lines,
                moved_lines: moved,
                faded_edges: &overlay.faded_edges,
                profiles: &overlay.profiles,
                selected: &overlay.selected,
                previews: &overlay.previews,
                dashed: &overlay.dashed,
                axes: &overlay.axes,
                section_edges,
                guides: &overlay.guides,
                world_bounds: world_bounds.as_ref(),
                outline_width: 2,
                sample: None,
                lights: true,
                continuing,
            });
            #[cfg(target_arch = "wasm32")]
            if resized {
                rysmo_app::profile_eframe_surfaces_ready(&self.editor);
            }
            self.frames += 1;
            self.last_view = Some(state);
            self.last_preview = Some(preview);
            if self.texture.is_none() || resized {
                let view = self.renderer.output_view().expect("rendered output");
                let mut renderer = self.gpu.renderer.write();
                if let Some(id) = self.texture {
                    renderer.update_egui_texture_from_wgpu_texture(
                        &self.gpu.device,
                        view,
                        wgpu::FilterMode::Linear,
                        id,
                    );
                } else {
                    self.texture =
                        Some(renderer.register_native_texture(&self.gpu.device, view, wgpu::FilterMode::Linear));
                }
            }
        }
        if !self.editor.preferences.sleep_renderer || !self.renderer.converged() || self.renderer.streaming() {
            ctx.request_repaint();
        }
    }

    /// Sends the highlight of the selected and pointed at faces. Returns whether it changed.
    fn sync_face_highlights(
        &mut self,
        preview_faces: &[rysmo_mesh::FaceId],
        preview_instances: &[rysmo_mesh::InstanceId],
    ) -> bool {
        const HIGHLIGHT_KEY: u64 = u64::MAX;
        let key =
            face_highlight_key(&self.editor.editor, self.editor.document_generation, preview_faces, preview_instances);
        if self.face_highlights_key == Some(key) {
            return false;
        }
        self.face_highlights_key = Some(key);
        if !self.face_highlights.update(&self.editor.editor, preview_faces, preview_instances) {
            return false;
        }
        let triangles = &self.face_highlights.triangles;
        if triangles.is_empty() {
            self.renderer.scene.remove(HIGHLIGHT_KEY);
        } else {
            self.renderer.scene.upsert(HIGHLIGHT_KEY, triangles, Default::default());
        }
        true
    }
}

fn face_highlight_key(
    editor: &Editor,
    document_generation: u64,
    preview_faces: &[rysmo_mesh::FaceId],
    preview_instances: &[rysmo_mesh::InstanceId],
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    document_generation.hash(&mut hasher);
    // It counts the changes of the document, the context and the selection.
    editor.revision().hash(&mut hasher);
    preview_faces.hash(&mut hasher);
    preview_instances.hash(&mut hasher);
    hasher.finish()
}

/// Keep a path from the command line valid for Save and recovery, which may run in
/// another working directory. Browser and mobile names are not file-system paths.
fn startup_path(name: String) -> std::path::PathBuf {
    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    if let Ok(path) = std::path::absolute(&name) {
        return path;
    }
    name.into()
}

fn decode_environment(bytes: &[u8]) -> Result<rysmo_renderer::types::environment::EnvironmentImage, String> {
    const MAX_WIDTH: u32 = 2048;
    let format = image::guess_format(bytes).map_err(|error| error.to_string())?;
    let decoded = image::load_from_memory_with_format(bytes, format).map_err(|error| error.to_string())?;
    let linear = format == image::ImageFormat::Hdr;
    let mut rgb = decoded.to_rgb32f();
    let (width, height) = rgb.dimensions();
    if height == 0 || width != height.saturating_mul(2) {
        return Err("expected a 2:1 equirectangular panorama".into());
    }
    if width > MAX_WIDTH {
        rgb = image::imageops::resize(&rgb, MAX_WIDTH, MAX_WIDTH / 2, image::imageops::FilterType::Triangle);
    }
    let to_linear = |value: f32| {
        if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    };
    let mut pixels: Vec<[f32; 4]> = rgb
        .pixels()
        .map(|pixel| {
            let mut rgb = pixel.0;
            if !linear {
                rgb = rgb.map(to_linear);
            }
            [rgb[0], rgb[1], rgb[2], 1.]
        })
        .collect();
    let (_, height) = rgb.dimensions();
    let mut luminance = 0.;
    let mut solid_angle = 0.;
    for y in 0..height {
        let weight = ((y as f32 + 0.5) / height as f32 * std::f32::consts::PI).sin();
        let row = (y * rgb.width()) as usize;
        for pixel in &pixels[row..row + rgb.width() as usize] {
            luminance += (pixel[0] * 0.2126 + pixel[1] * 0.7152 + pixel[2] * 0.0722) * weight;
            solid_angle += weight;
        }
    }
    let mean = luminance / solid_angle;
    if !(mean.is_finite() && mean > 0.) {
        return Err("the panorama has no usable light".into());
    }
    let normalize = 0.3 / mean;
    for pixel in &mut pixels {
        for value in &mut pixel[..3] {
            *value *= normalize;
        }
    }
    rysmo_renderer::types::environment::EnvironmentImage::new(rgb.width(), height, pixels)
}

/// Match the Bevy host's analytic Neutral/Warm studio light sources. The renderer
/// builds its own diffuse harmonics and GGX specular levels from this linear panorama.
fn studio_environment_image(
    environment: StudioEnvironment,
) -> Arc<rysmo_renderer::types::environment::EnvironmentImage> {
    use rysmo_renderer::types::environment::EnvironmentImage;
    static NEUTRAL: std::sync::OnceLock<Arc<EnvironmentImage>> = std::sync::OnceLock::new();
    static WARM: std::sync::OnceLock<Arc<EnvironmentImage>> = std::sync::OnceLock::new();
    let (cache, warm) = match environment {
        StudioEnvironment::Neutral => (&NEUTRAL, false),
        StudioEnvironment::Warm => (&WARM, true),
    };
    cache
        .get_or_init(|| {
            const WIDTH: u32 = 256;
            const HEIGHT: u32 = WIDTH / 2;
            let key_direction = [-0.5_f32, 0.8, 0.35];
            let key_length = key_direction.iter().map(|v| v * v).sum::<f32>().sqrt();
            let key_direction = key_direction.map(|v| v / key_length);
            let fill_direction = [0.8_f32, 0.3, -0.5];
            let fill_length = fill_direction.iter().map(|v| v * v).sum::<f32>().sqrt();
            let fill_direction = fill_direction.map(|v| v / fill_length);
            let mut pixels = Vec::with_capacity((WIDTH * HEIGHT) as usize);
            for y in 0..HEIGHT {
                let theta = (y as f32 + 0.5) / HEIGHT as f32 * std::f32::consts::PI;
                for x in 0..WIDTH {
                    let phi = ((x as f32 + 0.5) / WIDTH as f32 - 0.5) * std::f32::consts::TAU;
                    let direction = [theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos()];
                    // The Bevy studio maps are authored Y-up; convert from Rysmo's Z-up.
                    let bevy_direction = [direction[0], direction[2], -direction[1]];
                    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
                    let key = dot(bevy_direction, key_direction).max(0.).powf(64.);
                    let fill = dot(bevy_direction, fill_direction).max(0.).powf(64.);
                    let base = 0.12 + 0.1 * (bevy_direction[1] * 0.5 + 0.5);
                    let rgb = if warm {
                        [
                            base + 0.65 * key + 0.18 * fill,
                            base * 0.9 + 0.48 * key + 0.22 * fill,
                            base * 0.8 + 0.30 * key + 0.30 * fill,
                        ]
                    } else {
                        let value = base + 0.55 * key + 0.22 * fill;
                        [value; 3]
                    };
                    pixels.push([rgb[0].clamp(0., 1.), rgb[1].clamp(0., 1.), rgb[2].clamp(0., 1.), 1.]);
                }
            }
            Arc::new(EnvironmentImage::new(WIDTH, HEIGHT, pixels).expect("built-in studio panorama is valid"))
        })
        .clone()
}
impl eframe::App for App {
    #[cfg(all(not(target_arch = "wasm32"), not(any(target_os = "android", target_os = "ios"))))]
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let frame = self.input_script.as_mut().and_then(crate::input_script::Script::next_frame);
        if let Some(frame) = &frame {
            frame.inject(input);
            if frame.active {
                ctx.request_repaint();
            }
            if let Some(delay) = frame.repaint_after {
                ctx.request_repaint_after(delay);
            }
        }
        self.scripted_frame = frame;
    }

    fn ui(&mut self, root: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = root.ctx();
        frame.set_wgpu_surface_config(surface_config(self.editor.preferences.vsync));
        #[cfg(all(not(target_arch = "wasm32"), not(any(target_os = "android", target_os = "ios"))))]
        let script_frame = self.scripted_frame.take();
        #[cfg(target_os = "android")]
        {
            let focused = ctx.input(|input| input.viewport().focused);
            if lost_focus(self.android_last_focus, focused) {
                self.runtime.request_recovery_flush();
            }
            if focused.is_some() {
                self.android_last_focus = focused;
            }
        }
        let (events, modifiers, time, dt) = ctx.input(|i| (i.events.clone(), i.modifiers, i.time, i.stable_dt));
        #[cfg(all(not(target_arch = "wasm32"), not(any(target_os = "android", target_os = "ios"))))]
        let frame_interval = ctx.input(|i| i.unstable_dt);
        enable_touch_layout(&mut self.editor, &events);
        self.runtime.tick(&mut self.editor, time);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(title) = updated_window_title(ctx.input(|i| i.viewport().title.clone()).as_deref(), &self.editor) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
        #[cfg(target_arch = "wasm32")]
        update_canvas_title(&self.editor);
        self.editor.viewport =
            DVec2::new(f64::from(ctx.content_rect().width()), f64::from(ctx.content_rect().height()));
        self.render(ctx);
        rysmo_app::ui::show(ctx, &mut self.editor, self.texture, false);
        #[cfg(all(not(target_arch = "wasm32"), not(any(target_os = "android", target_os = "ios"))))]
        {
            let action = rysmo_app::titlebar::take_action(ctx);
            if action.drag {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if action.zoom {
                let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            }
            if action.minimize {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            if action.close {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        input::egui_keyboard(&mut self.editor, &events, modifiers, ctx.egui_wants_keyboard_input());
        if !ctx.egui_wants_keyboard_input()
            && self.editor.object_clipboard.is_some()
            && events.iter().any(|event| matches!(event, egui::Event::Copy | egui::Event::Cut))
        {
            ctx.copy_text("Rysmo selection".into());
        }
        let has_touch = route_touch_events(
            &mut self.editor,
            &events,
            time,
            ctx.egui_wants_pointer_input(),
            &mut self.touch_ignored_until_release,
        );
        let pointer_events = &mut self.pointer_scratch;
        map_pointer_events(&events, f64::from(ctx.content_rect().height()), has_touch, pointer_events);
        input::mouse_events(&mut self.editor, pointer_events.drain(..), ctx.egui_wants_pointer_input(), time);
        input::walk(&mut self.editor, f64::from(dt));
        rysmo_app::ui::show_overlay(ctx, &mut self.editor);
        #[cfg(target_arch = "wasm32")]
        rysmo_app::profile_eframe_frame(&self.editor);
        #[cfg(all(not(target_arch = "wasm32"), not(any(target_os = "android", target_os = "ios"))))]
        if let Some(script_frame) = script_frame {
            if script_frame.active {
                ctx.request_repaint();
            }
            if let Some(delay) = script_frame.repaint_after {
                ctx.request_repaint_after(delay);
            }
            match script_frame.action {
                Some(crate::input_script::Action::Open(path)) => {
                    rysmo_app::host::open_native_path(&mut self.editor, path);
                }
                Some(crate::input_script::Action::Save(path)) => {
                    rysmo_app::host::save_native_path(&mut self.editor, path);
                }
                Some(crate::input_script::Action::Log(label)) => {
                    let adapter = self.gpu.adapter.get_info();
                    let stats = self.renderer.stats;
                    println!(
                        "[{label}] adapter={:?} backend={:?} frame_interval_ms={:.3} stable_dt_ms={:.3} render_encode_ms={:.3} command_recording_ms={:.3} target_setup_ms={:.3} frame_setup_ms={:.3} draws={} prepass_draws={} chunks={} dirty={} path={:?} tool={:?} selected={} faces={} edges={} instances={} undo={:?} measure={:?} unsaved_active={} close_ready={} message={:?}",
                        adapter.name,
                        adapter.backend,
                        f64::from(frame_interval) * 1000.,
                        f64::from(dt) * 1000.,
                        stats.encode.as_secs_f64() * 1000.,
                        stats.command_recording.as_secs_f64() * 1000.,
                        stats.target_setup.as_secs_f64() * 1000.,
                        stats.frame_setup.as_secs_f64() * 1000.,
                        stats.draws,
                        stats.prepass_draws,
                        stats.chunks_drawn,
                        self.editor.editor.is_dirty(),
                        self.editor.path.as_deref(),
                        self.editor.tools.active(),
                        self.editor.editor.selection().len(),
                        self.editor.editor.mesh().faces().count(),
                        self.editor.editor.mesh().edges().count(),
                        self.editor.editor.doc().root.instances.len(),
                        self.editor.editor.undo_label(),
                        self.editor.vcb,
                        self.editor.unsaved.active(),
                        self.editor.unsaved.close_ready,
                        self.editor.message,
                    );
                }
                Some(crate::input_script::Action::Screenshot(path)) => {
                    let path = std::path::PathBuf::from(path);
                    ctx.request_screenshot(move |image| {
                        let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
                        if let Err(error) = image::save_buffer(
                            &path,
                            &pixels,
                            image.size[0] as u32,
                            image.size[1] as u32,
                            image::ColorType::Rgba8,
                        ) {
                            eprintln!("input script: cannot save screenshot {}: {error}", path.display());
                        } else {
                            eprintln!("input script: saved screenshot {}", path.display());
                        }
                    });
                }
                Some(crate::input_script::Action::RequestClose) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Some(crate::input_script::Action::Exit) => {
                    // Finish any scripted background save before bypassing the
                    // unsaved-changes guard. Sending Close immediately here
                    // races the normal close check later in this same frame.
                    self.script_exit_pending = true;
                }
                None => {}
            }
        }
        if !events.is_empty() || self.editor.walking.is_some() {
            ctx.request_repaint();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            #[cfg(all(not(target_arch = "wasm32"), not(any(target_os = "android", target_os = "ios"))))]
            if self.script_exit_pending {
                if self.runtime.needs_poll(&self.editor) {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                } else {
                    self.runtime.flush(&mut self.editor);
                    self.editor.unsaved.close_ready = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            } else {
                if ctx.input(|i| i.viewport().close_requested()) && !self.editor.unsaved.close_ready {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    self.runtime.request_close(&mut self.editor);
                }
                if self.runtime.close_ready(&mut self.editor) {
                    self.runtime.flush(&mut self.editor);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            if self.runtime.needs_poll(&self.editor) {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
            #[cfg(not(target_os = "ios"))]
            if let Some(delay) = self.runtime.recovery_wake_after(time) {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(delay));
            }
            #[cfg(target_os = "android")]
            if self.runtime.recovery_heartbeat(&self.editor) {
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
            }
            if !self.capture_requested
                && self.renderer.converged()
                && !self.renderer.streaming()
                && let Some(path) = self.capture.clone()
            {
                let finish = ctx.clone();
                ctx.request_screenshot(move |image| {
                    let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
                    if let Err(error) = image::save_buffer(
                        &path,
                        &pixels,
                        image.size[0] as u32,
                        image.size[1] as u32,
                        image::ColorType::Rgba8,
                    ) {
                        eprintln!("Screenshot failed: {error}");
                    } else {
                        eprintln!("Saved Rysmo screenshot to {}", path.display());
                    }
                    finish.send_viewport_cmd(egui::ViewportCommand::Close);
                });
                self.capture_requested = true;
            }
            if self.capture_requested {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        if let Some(error) = &self.error {
            egui::Window::new("Renderer error").show(ctx, |ui| {
                ui.label(error);
            });
        }
        #[cfg(target_arch = "wasm32")]
        {
            // Browser I/O completions request an immediate repaint through
            // `set_repaint_context`; poll timers once per second while idle.
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
            if let Some(el) =
                web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("loading-status"))
            {
                el.set_text_content(Some(&format!(
                    "ready · {} triangles · {} frames",
                    self.scene.triangles, self.frames
                )));
                let _ = el.set_attribute(
                    "data-model",
                    &self.editor.path.as_ref().map_or_else(|| "Untitled".into(), |p| p.display().to_string()),
                );
                let _ = el.set_attribute("data-tool", self.editor.tools.active().name());
                let _ = el.set_attribute("data-face-style", face_style_name(self.editor.editor.doc().style.faces));
                let _ = el.set_attribute("data-dirty", if self.editor.editor.is_dirty() { "true" } else { "false" });
                let _ = el.set_attribute("data-camera-yaw", &self.editor.camera.yaw.to_string());
                let _ = el.set_attribute("data-camera-distance", &self.editor.camera.distance.to_string());
                let _ = el.set_attribute(
                    "data-context-menu",
                    if self.editor.context_menu.is_some() { "open" } else { "closed" },
                );
                let _ = el.set_attribute(
                    "data-egui-keyboard-capture",
                    if ctx.egui_wants_keyboard_input() { "true" } else { "false" },
                );
                let _ = el.set_attribute("data-egui-focus", &format!("{:?}", ctx.memory(|m| m.focused())));
            }
        }
    }
}

/// Convert egui's scroll units to the line units consumed by the shared editor.
/// egui defines a page as the viewport height; the Bevy host receives point or
/// line units, so convert pages to logical points before mapping them to lines.
fn wheel_lines(unit: egui::MouseWheelUnit, delta: f64, viewport_height_points: f64) -> f64 {
    match unit {
        egui::MouseWheelUnit::Line => delta,
        egui::MouseWheelUnit::Point => delta / 40.,
        egui::MouseWheelUnit::Page => delta * viewport_height_points.max(1.) / 40.,
    }
}

fn map_pointer_events(events: &[egui::Event], viewport_height: f64, has_touch: bool, output: &mut Vec<ViewportEvent>) {
    output.clear();
    // egui emits pointer events alongside raw touch events. The shared gesture
    // recognizer handles those touches, so routing both would apply every tap twice.
    if has_touch {
        return;
    }
    for event in events {
        match event {
            egui::Event::PointerMoved(p) => {
                output.push(ViewportEvent::Move(DVec2::new(f64::from(p.x), f64::from(p.y))))
            }
            egui::Event::PointerGone => output.push(ViewportEvent::Leave),
            egui::Event::PointerButton { pos, button, pressed, .. } => {
                let button = match button {
                    egui::PointerButton::Primary => PointerButton::Left,
                    egui::PointerButton::Secondary => PointerButton::Right,
                    egui::PointerButton::Middle => PointerButton::Middle,
                    _ => continue,
                };
                output.push(ViewportEvent::Move(DVec2::new(f64::from(pos.x), f64::from(pos.y))));
                output.push(ViewportEvent::Button { button, pressed: *pressed });
            }
            egui::Event::MouseWheel { unit, delta, .. } => {
                output.push(ViewportEvent::Wheel(wheel_lines(*unit, f64::from(delta.y), viewport_height)))
            }
            _ => {}
        }
    }
}

/// Route egui's raw touch stream through the same gesture recognizer as the Bevy host.
/// The return value tells the caller to ignore egui's synthetic pointer events this frame.
fn route_touch_events(
    editor: &mut EditorApp,
    events: &[egui::Event],
    time: f64,
    ui_busy: bool,
    ignored_until_release: &mut bool,
) -> bool {
    let has_touch =
        events.iter().any(|event| matches!(event, egui::Event::Touch { .. })) || editor.touch.gestures.active();
    if !has_touch {
        return false;
    }

    for event in events {
        let egui::Event::Touch { id, phase, pos, .. } = event else { continue };
        editor.touch.enabled = true;
        let phase = match phase {
            egui::TouchPhase::Start => rysmo_tools::gesture::Phase::Start,
            egui::TouchPhase::Move => rysmo_tools::gesture::Phase::Move,
            egui::TouchPhase::End => rysmo_tools::gesture::Phase::End,
            egui::TouchPhase::Cancel => rysmo_tools::gesture::Phase::Cancel,
        };
        let position = DVec2::new(f64::from(pos.x), f64::from(pos.y));
        if phase == rysmo_tools::gesture::Phase::Start {
            let started_over_ui = ui_busy || editor.over_panel(position);
            if started_over_ui {
                // Every contact in a multi-touch gesture must belong to the
                // viewport. A second finger landing on an egui panel cancels
                // the camera gesture just like a first finger landing there.
                *ignored_until_release = true;
            } else if !editor.touch.gestures.active() {
                *ignored_until_release = false;
            }
        }
        let gestures = editor.touch.gestures.touch(id.0, phase, position, time);
        if !*ignored_until_release {
            for gesture in gestures {
                input::handle_gesture(editor, gesture);
            }
        }
    }

    if !*ignored_until_release {
        for gesture in editor.touch.gestures.update(time) {
            input::handle_gesture(editor, gesture);
        }
    }
    if !editor.touch.gestures.active() {
        *ignored_until_release = false;
    }
    true
}

fn enable_touch_layout(editor: &mut EditorApp, events: &[egui::Event]) {
    if events.iter().any(|event| matches!(event, egui::Event::Touch { .. })) {
        editor.touch.enabled = true;
    }
}

fn scene_version_matches(
    cached: &(u64, u64, Vec<rysmo_mesh::InstanceId>),
    document_generation: u64,
    content_revision: u64,
    context: &[rysmo_mesh::InstanceId],
) -> bool {
    cached.0 == document_generation && cached.1 == content_revision && cached.2 == context
}

fn viewport_target_size(canvas: DVec2, pixels_per_point: f32, max_dimension: u32, render_scale: f32) -> (u32, u32) {
    let width = canvas.x.max(1.);
    let height = canvas.y.max(1.);
    let requested = f64::from(pixels_per_point * render_scale.clamp(0.5, 1.5));
    let max = f64::from(max_dimension.max(1));
    let scale = requested.min(max / width).min(max / height).min((2_500_000. / (width * height)).sqrt());
    ((width * scale).round().max(1.) as u32, (height * scale).round().max(1.) as u32)
}

fn surface_config(vsync: bool) -> egui_wgpu::SurfaceConfig {
    if vsync {
        egui_wgpu::SurfaceConfig::LOW_LATENCY
    } else {
        egui_wgpu::SurfaceConfig {
            present_mode: wgpu::PresentMode::AutoNoVsync,
            desired_maximum_frame_latency: Some(1),
        }
    }
}

#[cfg(test)]
mod touch_tests {
    use super::*;

    #[test]
    fn scene_version_check_compares_context_without_copying_it() {
        let cached = (2, 7, vec![rysmo_mesh::InstanceId(11), rysmo_mesh::InstanceId(13)]);
        let context = [rysmo_mesh::InstanceId(11), rysmo_mesh::InstanceId(13)];
        assert!(scene_version_matches(&cached, 2, 7, &context));
        assert!(!scene_version_matches(&cached, 3, 7, &context));
        assert!(!scene_version_matches(&cached, 2, 8, &context));
        assert!(!scene_version_matches(&cached, 2, 7, &context[..1]));
    }

    #[test]
    #[ignore = "Manual microbenchmark; run with --ignored --nocapture --test-threads=1"]
    fn benchmark_scene_version_check_allocation_cost() {
        use std::{hint::black_box, time::Instant};

        const ITERATIONS: usize = 200_000;
        const SAMPLES: usize = 7;
        for depth in [0, 1, 4, 16, 64] {
            let context = (0..depth).map(|id| rysmo_mesh::InstanceId(id as u64 + 1)).collect::<Vec<_>>();
            let cached = (2, 7, context.clone());
            let mut clone_samples = Vec::with_capacity(SAMPLES);
            let mut slice_samples = Vec::with_capacity(SAMPLES);
            for sample in 0..SAMPLES {
                let clone_first = sample % 2 == 0;
                for clone_context in [clone_first, !clone_first] {
                    let start = Instant::now();
                    for _ in 0..ITERATIONS {
                        if clone_context {
                            let candidate = (2, 7, black_box(&context).to_vec());
                            black_box(cached != candidate);
                        } else {
                            black_box(scene_version_matches(black_box(&cached), 2, 7, black_box(&context)));
                        }
                    }
                    let elapsed = start.elapsed().as_nanos() as f64 / ITERATIONS as f64;
                    if clone_context {
                        clone_samples.push(elapsed);
                    } else {
                        slice_samples.push(elapsed);
                    }
                }
            }
            clone_samples.sort_by(f64::total_cmp);
            slice_samples.sort_by(f64::total_cmp);
            let clone = clone_samples[SAMPLES / 2];
            let slice = slice_samples[SAMPLES / 2];
            println!(
                "scene-version-benchmark depth={depth} iterations={ITERATIONS} samples={SAMPLES} clone_median_ns={clone:.2} slice_median_ns={slice:.2} speedup={:.2}x",
                clone / slice
            );
        }
    }

    #[test]
    fn wheel_units_match_shared_editor_lines_at_each_viewport_size() {
        assert_eq!(wheel_lines(egui::MouseWheelUnit::Line, 2., 900.), 2.);
        assert_eq!(wheel_lines(egui::MouseWheelUnit::Point, 80., 900.), 2.);
        assert_eq!(wheel_lines(egui::MouseWheelUnit::Page, 1., 800.), 20.);
        assert_eq!(wheel_lines(egui::MouseWheelUnit::Page, -0.5, 1200.), -15.);
    }

    #[test]
    fn eframe_secondary_click_opens_context_menu_on_the_shared_selection() {
        let mut editor = editor();
        editor.viewport = DVec2::new(800., 600.);
        editor
            .editor
            .apply(rysmo_model::Command::DrawRectangle {
                corner: rysmo_math::DVec3::ZERO,
                u: rysmo_math::DVec3::X,
                v: rysmo_math::DVec3::Y,
                facing: Some(rysmo_math::DVec3::Z),
            })
            .unwrap();
        let face = editor.editor.mesh().faces().next().unwrap().0;
        editor.set_tool(rysmo_tools::ToolKind::PushPull);
        let before = editor.editor.doc().clone();
        let point = editor.view().project(rysmo_math::DVec3::new(0.45, 0.5, 0.)).unwrap();
        let pos = egui::pos2(point.x as f32, point.y as f32);
        let events = [
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let mut mapped = Vec::new();
        map_pointer_events(&events, 600., false, &mut mapped);
        rysmo_app::input::mouse_events(&mut editor, mapped, false, 0.);

        assert_eq!(editor.editor.selected(), vec![rysmo_mesh::Element::Face(face)]);
        assert_eq!(editor.tools.active(), rysmo_tools::ToolKind::PushPull);
        assert!(editor.context_menu.is_some());
        assert_eq!(editor.editor.doc(), &before, "opening a context menu must not edit the document");
    }

    #[test]
    fn pointer_mapping_preserves_button_order_and_converts_page_wheel_units() {
        let pos = egui::pos2(30., 40.);
        let events = [
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Page,
                delta: egui::vec2(0., 2.),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerGone,
        ];
        let mut mapped = Vec::new();
        map_pointer_events(&events, 600., false, &mut mapped);

        assert!(matches!(mapped[0], ViewportEvent::Move(p) if p == DVec2::new(30., 40.)));
        assert!(matches!(mapped[1], ViewportEvent::Move(p) if p == DVec2::new(30., 40.)));
        assert!(matches!(mapped[2], ViewportEvent::Button { button: PointerButton::Left, pressed: true }));
        assert!(matches!(mapped[3], ViewportEvent::Wheel(lines) if lines == 30.));
        assert!(matches!(mapped[4], ViewportEvent::Move(p) if p == DVec2::new(30., 40.)));
        assert!(matches!(mapped[5], ViewportEvent::Button { button: PointerButton::Left, pressed: false }));
        assert!(matches!(mapped[6], ViewportEvent::Leave));
    }

    #[test]
    fn synthetic_pointer_events_are_discarded_during_touch_routing() {
        let pos = egui::pos2(120., 90.);
        let events = [
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let mut mapped = vec![ViewportEvent::Leave];
        map_pointer_events(&events, 600., true, &mut mapped);
        assert!(mapped.is_empty());
    }

    #[test]
    fn eframe_ui_pointer_capture_blocks_context_clicks_from_reaching_the_editor() {
        let mut editor = editor();
        editor.viewport = DVec2::new(800., 600.);
        editor
            .editor
            .apply(rysmo_model::Command::DrawRectangle {
                corner: rysmo_math::DVec3::ZERO,
                u: rysmo_math::DVec3::X,
                v: rysmo_math::DVec3::Y,
                facing: Some(rysmo_math::DVec3::Z),
            })
            .unwrap();
        let point = editor.view().project(rysmo_math::DVec3::new(0.45, 0.5, 0.)).unwrap();
        let pos = egui::pos2(point.x as f32, point.y as f32);
        let events = [
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let mut mapped = Vec::new();
        map_pointer_events(&events, 600., false, &mut mapped);
        rysmo_app::input::mouse_events(&mut editor, mapped, true, 0.);

        assert!(editor.context_menu.is_none());
        assert!(editor.editor.selection().is_empty());
    }

    #[test]
    fn every_face_style_maps_to_the_expected_renderer_mode() {
        for lighting in [Lighting::Flat, Lighting::Sun, Lighting::Studio] {
            assert_eq!(display_mode(FaceStyle::Textured, lighting), DisplayMode::Material);
            assert_eq!(
                display_mode(FaceStyle::Shaded, lighting),
                if lighting == Lighting::Flat { DisplayMode::Solid } else { DisplayMode::Material }
            );
            assert_eq!(display_mode(FaceStyle::Monochrome, lighting), DisplayMode::Monochrome);
            assert_eq!(display_mode(FaceStyle::HiddenLine, lighting), DisplayMode::HiddenLine);
            assert_eq!(display_mode(FaceStyle::Wireframe, lighting), DisplayMode::Wireframe);
            assert_eq!(display_mode(FaceStyle::XRay, lighting), DisplayMode::XRay);
        }
    }

    #[test]
    fn glowing_materials_enable_natural_bloom_only_with_lighting() {
        assert!(!bloom_enabled(Lighting::Flat, true));
        assert!(!bloom_enabled(Lighting::Sun, false));
        assert!(bloom_enabled(Lighting::Sun, true));
        assert!(bloom_enabled(Lighting::Studio, true));
    }

    #[test]
    fn viewport_render_scale_changes_target_resolution_with_bevy_bounds() {
        let canvas = DVec2::new(800., 600.);
        assert_eq!(viewport_target_size(canvas, 1., 4096, 0.5), (400, 300));
        assert_eq!(viewport_target_size(canvas, 1., 4096, 1.), (800, 600));
        assert_eq!(viewport_target_size(canvas, 1., 4096, 1.5), (1200, 900));
        assert_eq!(viewport_target_size(canvas, 2., 1000, 1.5), (1000, 750));
    }

    #[test]
    fn selected_construction_guide_uses_the_selection_overlay_color() {
        let mut editor = rysmo_model::Editor::new();
        let guide = editor
            .apply(rysmo_model::Command::AddGuideLine { origin: rysmo_math::DVec3::ZERO, dir: rysmo_math::DVec3::X })
            .unwrap()
            .created[0];
        editor.set_selection([guide]);
        let scene = adapter::scene_with_max_texture_size(editor.doc(), 4096).unwrap();
        let (lines, dashed) = guide_lines(&scene.guides, &editor, rysmo_math::OrbitCamera::default());
        assert!(lines.is_empty());
        assert_eq!(dashed.len(), 2);
        assert!(dashed.iter().all(|(_, color)| *color == [0.35, 0.55, 1., 1.]));
        let camera = adapter::camera(&rysmo_math::OrbitCamera::default());
        let mut segments = Vec::new();
        dashed_edges_into(&dashed, &camera, (1280, 720), &mut segments);
        assert!(segments.len() > 2, "the construction line is split into visible dash segments");
    }

    #[test]
    fn point_guide_crosses_stay_solid_while_connectors_are_dashed() {
        let mut editor = rysmo_model::Editor::new();
        editor.apply(rysmo_model::Command::AddGuidePoint { point: rysmo_math::DVec3::ZERO }).unwrap();
        let scene = adapter::scene_with_max_texture_size(editor.doc(), 4096).unwrap();
        let (lines, dashed) = guide_lines(&scene.guides, &editor, rysmo_math::OrbitCamera::default());
        assert_eq!(lines.len(), 6);
        assert!(dashed.is_empty());
    }

    #[test]
    fn dashed_overlay_clips_across_near_plane_and_appends_segments() {
        let camera = adapter::camera(&rysmo_math::OrbitCamera::default());
        let forward = camera.direction();
        let start = camera.position + forward * (camera.near * 0.5);
        let end = camera.position + forward * (camera.near * 8.0) + camera.right() * (camera.near * 2.5);
        let color = [0.1, 0.1, 0.1, 1.0];
        let line = [(start, color), (end, color)];
        let mut dashed = Vec::new();

        dashed_edges_into(&line, &camera, (800, 600), &mut dashed);
        let first_count = dashed.len();
        assert!(first_count > 0, "a line crossing the near plane remains visible");

        dashed_edges_into(&line, &camera, (800, 600), &mut dashed);
        assert!(dashed.len() > first_count, "appending another dash source preserves existing segments");
    }

    #[test]
    fn selected_section_plane_glyph_uses_the_selection_color() {
        let mut editor = rysmo_model::Editor::new();
        let selected = editor
            .apply(rysmo_model::Command::AddSection {
                plane: rysmo_model::sections::SectionPlane {
                    name: "Selected".into(),
                    origin: rysmo_math::DVec3::ZERO,
                    normal: rysmo_math::DVec3::Z,
                },
            })
            .unwrap()
            .created[0];
        editor.set_selection([selected]);
        let scene = adapter::scene_with_max_texture_size(editor.doc(), 4096).unwrap();
        let lines = section_plane_lines(&scene.section_plane_glyphs, &editor, editor.doc().style);
        assert_eq!(lines.len(), 10);
        assert!(lines.iter().all(|(_, color)| *color == [0.35, 0.55, 1., 1.]));
    }

    #[test]
    fn tool_edge_previews_are_projected_into_the_active_context() {
        let mut editor = Editor::new();
        editor
            .apply(rysmo_model::Command::DrawRectangle {
                corner: rysmo_math::DVec3::ZERO,
                u: rysmo_math::DVec3::X,
                v: rysmo_math::DVec3::Y,
                facing: Some(rysmo_math::DVec3::Z),
            })
            .unwrap();
        let edge = editor.mesh().edges().next().unwrap().0;
        let lines = preview_edge_lines(&editor, &[edge]);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].1, [0.35, 0.55, 1., 1.]);
    }

    #[test]
    fn selected_geometry_uses_the_shared_editor_selection_color() {
        let mut editor = Editor::new();
        editor
            .apply(rysmo_model::Command::DrawRectangle {
                corner: rysmo_math::DVec3::ZERO,
                u: rysmo_math::DVec3::X,
                v: rysmo_math::DVec3::Y,
                facing: Some(rysmo_math::DVec3::Z),
            })
            .unwrap();
        let edge = editor.mesh().edges().next().unwrap().0;
        editor.set_selection([rysmo_mesh::Element::Edge(edge)]);
        let lines = selection_lines(&editor);
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|(_, color)| *color == [0.35, 0.55, 1., 1.]));
    }

    #[test]
    fn retained_overlay_buffers_reuse_capacity_and_preserve_geometry() {
        let mut editor = Editor::new();
        editor
            .apply(rysmo_model::Command::DrawRectangle {
                corner: rysmo_math::DVec3::ZERO,
                u: rysmo_math::DVec3::X,
                v: rysmo_math::DVec3::Y,
                facing: Some(rysmo_math::DVec3::Z),
            })
            .unwrap();
        let edges: Vec<_> = editor.mesh().edges().map(|(id, _)| id).collect();
        editor.set_selection(edges.iter().copied().map(rysmo_mesh::Element::Edge));

        let mut edge_ids = Vec::new();
        let mut selected = Vec::new();
        selection_lines_into(&editor, &mut edge_ids, &mut selected);
        let expected = selected.clone();
        let selected_capacity = selected.capacity();
        let edge_ids_capacity = edge_ids.capacity();
        selection_lines_into(&editor, &mut edge_ids, &mut selected);
        assert_eq!(selected, expected);
        assert_eq!(selected.capacity(), selected_capacity);
        assert_eq!(edge_ids.capacity(), edge_ids_capacity);

        let mut axes = Vec::new();
        axes_lines_into(&editor, rysmo_math::OrbitCamera::default(), (800, 600), &mut axes);
        let expected_axes = axes.clone();
        let axes_capacity = axes.capacity();
        axes_lines_into(&editor, rysmo_math::OrbitCamera::default(), (800, 600), &mut axes);
        assert_eq!(axes, expected_axes);
        assert_eq!(axes.capacity(), axes_capacity);
    }

    #[test]
    fn face_highlight_cache_key_tracks_content_selection_context_and_preview() {
        let mut editor = Editor::new();
        let empty = face_highlight_key(&editor, 1, &[], &[]);
        assert_eq!(empty, face_highlight_key(&editor, 1, &[], &[]));
        assert_ne!(empty, face_highlight_key(&editor, 2, &[], &[]));

        editor
            .apply(rysmo_model::Command::DrawRectangle {
                corner: rysmo_math::DVec3::ZERO,
                u: rysmo_math::DVec3::X,
                v: rysmo_math::DVec3::Y,
                facing: Some(rysmo_math::DVec3::Z),
            })
            .unwrap();
        let face = editor.mesh().faces().next().unwrap().0;
        let content = face_highlight_key(&editor, 1, &[], &[]);
        assert_ne!(empty, content);
        assert_ne!(content, face_highlight_key(&editor, 1, &[face], &[]));
        editor.set_selection([rysmo_mesh::Element::Face(face)]);
        assert_ne!(content, face_highlight_key(&editor, 1, &[], &[]));
    }

    #[test]
    fn edge_toggle_is_respected_in_hidden_line_but_wireframe_keeps_its_edges() {
        let mut style = rysmo_model::Style { edges: false, faces: FaceStyle::HiddenLine, ..Default::default() };
        assert!(!model_edges_visible(style));
        style.faces = FaceStyle::Shaded;
        assert!(!model_edges_visible(style));
        style.faces = FaceStyle::Wireframe;
        assert!(model_edges_visible(style));
    }

    #[test]
    fn rewritten_face_highlights_report_changes_and_match_fresh_ones() {
        let mut editor = Editor::new();
        for x in [0., 3., 6.] {
            let corner = rysmo_math::DVec3::X * x;
            let (u, v) = (rysmo_math::DVec3::X, rysmo_math::DVec3::Y);
            editor.apply(rysmo_model::Command::DrawRectangle { corner, u, v, facing: None }).unwrap();
        }
        let faces: Vec<_> = editor.mesh().faces().map(|(id, _)| id).collect();
        let mut kept = FaceHighlights::default();
        for (picked, changed) in [
            (&faces[..2], true),
            (&faces[..2], false),
            (&faces[..], true),
            (&faces[1..], true),
            (&faces[1..2], true),
            (&[][..], true),
            (&[][..], false),
            (&faces[..1], true),
        ] {
            assert_eq!(kept.update(&editor, picked, &[]), changed, "{picked:?}");
            assert!(kept.triangles == face_highlight_triangles(&editor, picked, &[]), "{picked:?}");
        }
    }

    #[test]
    fn selected_face_preview_is_translucent_and_section_clipped() {
        let mut editor = Editor::new();
        editor
            .apply(rysmo_model::Command::DrawRectangle {
                corner: rysmo_math::DVec3::ZERO,
                u: rysmo_math::DVec3::X,
                v: rysmo_math::DVec3::Y,
                facing: Some(rysmo_math::DVec3::Z),
            })
            .unwrap();
        let face = editor.mesh().faces().next().unwrap().0;
        let full = face_highlight_triangles(&editor, &[face], &[]);
        assert_eq!(full.len(), 2);
        assert!(full.iter().all(|triangle| triangle.alpha == 0.45));

        editor
            .apply(rysmo_model::Command::AddSection {
                plane: rysmo_model::sections::SectionPlane {
                    name: "Clip highlight".into(),
                    origin: rysmo_math::DVec3::new(0.5, 0., 0.),
                    normal: rysmo_math::DVec3::X,
                },
            })
            .unwrap();
        let clipped = face_highlight_triangles(&editor, &[face], &[]);
        assert!(!clipped.is_empty());
        assert!(
            clipped
                .iter()
                .flat_map(|triangle| triangle.positions)
                .all(|point| { point.x() <= 0.5 * rysmo_renderer::UNITS_PER_METRE + 1e-5 })
        );
    }

    #[test]
    fn whole_component_selection_highlights_its_occurrence_faces() {
        let mut editor = Editor::new();
        editor
            .apply(rysmo_model::Command::DrawRectangle {
                corner: rysmo_math::DVec3::ZERO,
                u: rysmo_math::DVec3::X,
                v: rysmo_math::DVec3::Y,
                facing: Some(rysmo_math::DVec3::Z),
            })
            .unwrap();
        let faces = editor.mesh().faces().map(|(id, _)| rysmo_mesh::Element::Face(id)).collect();
        let instance = editor
            .apply(rysmo_model::Command::MakeComponent { elements: faces, name: Some("Panel".into()) })
            .unwrap()
            .created[0];
        let instance_id = match instance {
            rysmo_mesh::Element::Instance(id) => id,
            _ => panic!("MakeComponent returns an instance"),
        };
        editor.set_selection([rysmo_mesh::Element::Instance(instance_id)]);
        let selected = face_highlight_triangles(&editor, &[], &[]);
        assert_eq!(selected.len(), 2);
        let preview = face_highlight_triangles(&editor, &[], &[instance_id]);
        assert_eq!(preview.len(), selected.len());
    }

    fn touch(id: u64, phase: egui::TouchPhase, x: f32, y: f32) -> egui::Event {
        egui::Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos: egui::pos2(x, y),
            force: None,
        }
    }

    #[test]
    fn first_touch_selects_touch_layout_before_ui_is_drawn() {
        let mut editor = EditorApp::new(Editor::new());
        assert!(!editor.touch.enabled);
        enable_touch_layout(&mut editor, &[touch(1, egui::TouchPhase::Start, 400., 300.)]);
        assert!(editor.touch.enabled);
    }

    #[test]
    fn mouse_input_keeps_the_current_layout() {
        let mut editor = EditorApp::new(Editor::new());
        enable_touch_layout(&mut editor, &[egui::Event::PointerMoved(egui::pos2(100., 100.))]);
        assert!(!editor.touch.enabled);
    }

    fn editor() -> EditorApp {
        EditorApp::new(rysmo_model::Editor::new())
    }

    #[test]
    fn touch_drag_orbits_and_two_finger_pinch_zooms() {
        let mut editor = editor();
        editor.viewport = DVec2::new(800., 600.);
        let mut ignored = false;
        let yaw = editor.camera.yaw;
        route_touch_events(&mut editor, &[touch(1, egui::TouchPhase::Start, 400., 300.)], 0.0, false, &mut ignored);
        route_touch_events(&mut editor, &[touch(1, egui::TouchPhase::Move, 440., 300.)], 0.1, false, &mut ignored);
        assert_ne!(editor.camera.yaw, yaw);
        route_touch_events(&mut editor, &[touch(2, egui::TouchPhase::Start, 360., 300.)], 0.2, false, &mut ignored);
        let distance = editor.camera.distance;
        route_touch_events(&mut editor, &[touch(2, egui::TouchPhase::Move, 320., 300.)], 0.3, false, &mut ignored);
        assert!(editor.camera.distance < distance);
        assert!(editor.touch.enabled);
    }

    #[test]
    fn touch_started_over_ui_does_not_navigate_the_viewport() {
        let mut editor = editor();
        editor.ui_rects.push((DVec2::new(0., 0.), DVec2::new(200., 200.)));
        let mut ignored = false;
        let yaw = editor.camera.yaw;
        route_touch_events(&mut editor, &[touch(1, egui::TouchPhase::Start, 100., 100.)], 0.0, false, &mut ignored);
        route_touch_events(&mut editor, &[touch(1, egui::TouchPhase::Move, 150., 100.)], 0.1, false, &mut ignored);
        assert_eq!(editor.camera.yaw, yaw);
        route_touch_events(&mut editor, &[touch(1, egui::TouchPhase::End, 150., 100.)], 0.2, false, &mut ignored);
        assert!(!ignored);
    }

    #[test]
    fn second_touch_started_over_ui_cancels_the_active_viewport_gesture() {
        let mut editor = editor();
        editor.viewport = DVec2::new(800., 600.);
        editor.ui_rects.push((DVec2::new(0., 0.), DVec2::new(200., 200.)));
        let mut ignored = false;

        route_touch_events(&mut editor, &[touch(1, egui::TouchPhase::Start, 400., 300.)], 0.0, false, &mut ignored);
        route_touch_events(&mut editor, &[touch(1, egui::TouchPhase::Move, 440., 300.)], 0.1, false, &mut ignored);
        let yaw = editor.camera.yaw;
        let distance = editor.camera.distance;

        route_touch_events(&mut editor, &[touch(2, egui::TouchPhase::Start, 100., 100.)], 0.2, false, &mut ignored);
        route_touch_events(&mut editor, &[touch(2, egui::TouchPhase::Move, 180., 100.)], 0.3, false, &mut ignored);

        assert!(ignored);
        assert_eq!(editor.camera.yaw, yaw);
        assert_eq!(editor.camera.distance, distance);

        route_touch_events(&mut editor, &[touch(2, egui::TouchPhase::End, 180., 100.)], 0.4, false, &mut ignored);
        assert!(ignored, "the first finger is still down");
        route_touch_events(&mut editor, &[touch(1, egui::TouchPhase::End, 440., 300.)], 0.5, false, &mut ignored);
        assert!(!ignored);
    }

    #[test]
    fn two_finger_tap_undoes_once_without_pointer_event_duplication() {
        let mut editor = editor();
        editor
            .editor
            .apply(rysmo_model::Command::DrawLines {
                lines: vec![[rysmo_math::DVec3::ZERO, rysmo_math::DVec3::X]],
                facing: None,
            })
            .unwrap();
        assert_eq!(editor.editor.mesh().edges().count(), 1);

        let mut ignored = false;
        for (id, phase, x, time) in [
            (1, egui::TouchPhase::Start, 300., 0.0),
            (2, egui::TouchPhase::Start, 500., 0.02),
            (1, egui::TouchPhase::End, 300., 0.12),
            (2, egui::TouchPhase::End, 500., 0.15),
        ] {
            assert!(route_touch_events(&mut editor, &[touch(id, phase, x, 300.)], time, false, &mut ignored));
        }

        assert_eq!(editor.editor.mesh().edges().count(), 0);
        assert!(!ignored);
    }
}

/// The Bevy viewport extends each positive drawing axis to the camera range and dots
/// the negative side. Clip the same construction to this camera's frustum so the eframe
/// overlay keeps pixel-sized dots without generating thousands of off-screen segments.
fn axes_lines_into(editor: &Editor, camera: rysmo_math::OrbitCamera, size: (u32, u32), lines: &mut Vec<OverlayLine>) {
    use rysmo_renderer::math::vec::Vec3d;
    lines.clear();
    let view = camera.view(DVec2::new(f64::from(size.0), f64::from(size.1)));
    let world_to_clip = view.proj * view.view;
    let context = editor.context_transform();
    let frame = editor.active().axes;
    let origin = context.transform_point3(frame.origin);
    let units = rysmo_renderer::UNITS_PER_METRE;
    let maximum = (camera.distance * 200.0).max(1000.0);
    let clip_origin = world_to_clip * origin.extend(1.0);

    for (axis, srgb) in [(frame.x, [0.85, 0.1, 0.1]), (frame.y, [0.1, 0.6, 0.1]), (frame.z(), [0.1, 0.2, 0.9])] {
        let direction = context.transform_vector3(axis).normalize_or_zero();
        if direction.length_squared() < 0.99 {
            continue;
        }
        let clip_direction = world_to_clip * direction.extend(0.0);
        let Some((minimum, maximum_visible)) = clip_axis_range(clip_origin, clip_direction, maximum) else {
            continue;
        };
        let color = [srgb_linear(srgb[0]), srgb_linear(srgb[1]), srgb_linear(srgb[2]), 1.0];
        let positive_start = minimum.max(0.0);
        if maximum_visible > positive_start {
            let a = (origin + direction * positive_start) * units;
            let b = (origin + direction * maximum_visible) * units;
            lines.extend([(Vec3d::from_array(a.to_array()), color), (Vec3d::from_array(b.to_array()), color)]);
        }

        let negative_end = maximum_visible.min(0.0);
        if minimum >= negative_end {
            continue;
        }
        let start_clip = clip_origin + clip_direction * minimum;
        let end_clip = clip_origin + clip_direction * negative_end;
        let start_ndc = start_clip.truncate().truncate() / start_clip.w;
        let end_ndc = end_clip.truncate().truncate() / end_clip.w;
        let screen_delta = DVec2::new(
            (end_ndc.x - start_ndc.x) * f64::from(size.0) * 0.5,
            (end_ndc.y - start_ndc.y) * f64::from(size.1) * 0.5,
        );
        let screen_length = screen_delta.length();
        if screen_length < 1.0 {
            continue;
        }
        let coordinate = usize::from(screen_delta.y.abs() > screen_delta.x.abs());
        let start = start_clip[coordinate] / start_clip.w;
        let end = end_clip[coordinate] / end_clip.w;
        let t_at_pixel = |pixel: f64| {
            let ndc = start + (end - start) * (pixel / screen_length);
            let denominator = clip_direction[coordinate] - ndc * clip_direction.w;
            (ndc * clip_origin.w - clip_origin[coordinate]) / denominator
        };
        let mut pixel = 0.0;
        while pixel < screen_length {
            let dash_end = (pixel + 3.0).min(screen_length);
            let a = (origin + direction * t_at_pixel(pixel)) * units;
            let b = (origin + direction * t_at_pixel(dash_end)) * units;
            lines.extend([(Vec3d::from_array(a.to_array()), color), (Vec3d::from_array(b.to_array()), color)]);
            pixel += 6.0;
        }
    }
}

fn clip_axis_range(origin: DVec4, direction: DVec4, extent: f64) -> Option<(f64, f64)> {
    let mut minimum = -extent;
    let mut maximum = extent;
    // DirectX/WebGPU clip volume: -w..w horizontally and vertically, 0..w in depth.
    for (at_origin, along_axis) in [
        (origin.w + origin.x, direction.w + direction.x),
        (origin.w - origin.x, direction.w - direction.x),
        (origin.w + origin.y, direction.w + direction.y),
        (origin.w - origin.y, direction.w - direction.y),
        (origin.z, direction.z),
        (origin.w - origin.z, direction.w - direction.z),
        (origin.w - 1e-9, direction.w),
    ] {
        if along_axis.abs() < 1e-12 {
            if at_origin < 0.0 {
                return None;
            }
            continue;
        }
        let crossing = -at_origin / along_axis;
        if along_axis > 0.0 {
            minimum = minimum.max(crossing);
        } else {
            maximum = maximum.min(crossing);
        }
        if minimum >= maximum {
            return None;
        }
    }
    Some((minimum, maximum))
}

#[cfg(test)]
fn selection_lines(editor: &Editor) -> Vec<(rysmo_renderer::math::vec::Vec3d, [f32; 4])> {
    let mut edge_ids = Vec::new();
    let mut lines = Vec::new();
    selection_lines_into(editor, &mut edge_ids, &mut lines);
    lines
}

/// The part of a preview that the 3D view draws. The rest is painted over it, so the view
/// stays as it is while the pointer only moves the inference mark.
fn drawn_in_scene(preview: rysmo_tools::Preview) -> rysmo_tools::Preview {
    let rysmo_tools::Preview { lines, moved, faces, edges, instances, .. } = preview;
    rysmo_tools::Preview { lines, moved, faces, edges, instances, ..Default::default() }
}

/// Lines worked out once for each `key`, for the renderer to keep.
#[derive(Default)]
struct KeptOverlay<K> {
    key: Option<K>,
    version: u64,
    lines: Vec<OverlayLine>,
}

impl<K: PartialEq> KeptOverlay<K> {
    fn of(&mut self, key: K, collect: impl FnOnce(&mut Vec<OverlayLine>)) -> KeptLines<'_> {
        if self.key.as_ref() != Some(&key) {
            collect(&mut self.lines);
            self.key = Some(key);
            self.version += 1;
        }
        KeptLines { version: self.version, lines: &self.lines }
    }
}

fn selection_lines_into(editor: &Editor, edge_ids: &mut Vec<rysmo_mesh::EdgeId>, output: &mut Vec<OverlayLine>) {
    use rysmo_mesh::Element;
    edge_ids.clear();
    output.clear();
    let transform = editor.context_transform();
    for element in editor.selection() {
        match *element {
            Element::Edge(id) => {
                edge_ids.push(id);
            }
            Element::Face(id) => editor.mesh().face_edges_into(id, edge_ids),
            Element::Instance(id) => {
                if let Some(i) = editor.active().instances.get(&id)
                    && let Some((min, max)) = editor.doc().definition_bounds(Some(i.definition))
                {
                    append_box_lines(output, min, max, &(transform * i.transform), [0.35, 0.55, 1., 1.]);
                }
            }
            _ => {}
        }
    }
    edge_ids.sort_unstable();
    edge_ids.dedup();
    for id in edge_ids.iter().copied() {
        if editor.mesh().edge(id).is_some() {
            let (a, b) = editor.mesh().edge_points(id);
            for p in [a, b] {
                let p = transform.transform_point3(p) * rysmo_renderer::UNITS_PER_METRE;
                output.push((rysmo_renderer::math::vec::Vec3d::from_array(p.to_array()), [0.35, 0.55, 1., 1.]));
            }
        }
    }
}

/// The triangles of the face highlight. New ones are written over the old ones, which
/// tells whether anything changed and needs no second buffer.
#[derive(Default)]
struct FaceHighlights {
    triangles: Vec<Triangle>,
    written: usize,
    changed: bool,
    facets: rysmo_mesh::Facets,
}

impl FaceHighlights {
    /// Returns whether the triangles differ from the last ones.
    fn update(
        &mut self,
        editor: &Editor,
        preview_faces: &[rysmo_mesh::FaceId],
        preview_instances: &[rysmo_mesh::InstanceId],
    ) -> bool {
        const KEPT_WHEN_EMPTY: usize = 4096;
        (self.written, self.changed) = (0, false);
        collect_face_highlights(self, editor, preview_faces, preview_instances);
        self.changed |= self.written < self.triangles.len();
        self.triangles.truncate(self.written);
        if self.triangles.is_empty() {
            self.triangles.shrink_to(KEPT_WHEN_EMPTY);
        }
        self.changed
    }

    fn push(&mut self, triangle: Triangle) {
        match self.triangles.get_mut(self.written) {
            Some(old) if *old == triangle => {}
            Some(old) => {
                *old = triangle;
                self.changed = true;
            }
            None => {
                self.triangles.push(triangle);
                self.changed = true;
            }
        }
        self.written += 1;
    }
}

#[cfg(test)]
fn face_highlight_triangles(
    editor: &Editor,
    preview_faces: &[rysmo_mesh::FaceId],
    preview_instances: &[rysmo_mesh::InstanceId],
) -> Vec<Triangle> {
    let mut highlights = FaceHighlights::default();
    highlights.update(editor, preview_faces, preview_instances);
    highlights.triangles
}

fn collect_face_highlights(
    output: &mut FaceHighlights,
    editor: &Editor,
    preview_faces: &[rysmo_mesh::FaceId],
    preview_instances: &[rysmo_mesh::InstanceId],
) {
    use rysmo_mesh::Element;
    let mut faces = preview_faces.to_vec();
    faces.extend(editor.selection().iter().filter_map(|element| match element {
        Element::Face(id) => Some(*id),
        _ => None,
    }));
    faces.sort_unstable();
    faces.dedup();
    let doc = editor.doc();
    let transform = editor.context_transform();
    if !faces.is_empty() {
        append_face_highlights(
            output,
            editor.mesh(),
            faces,
            transform,
            doc.section_planes(editor.context()),
            doc.style.show_hidden_geometry,
        );
    }
    let mut instances = preview_instances.to_vec();
    instances.extend(editor.selection().iter().filter_map(|element| match element {
        Element::Instance(id) => Some(*id),
        _ => None,
    }));
    instances.sort_unstable();
    if !instances.is_empty() {
        doc.visit_occurrences(editor.context(), |occurrence| {
            if !occurrence.in_context || !occurrence.top.is_some_and(|id| instances.binary_search(&id).is_ok()) {
                return;
            }
            if doc.def(occurrence.definition).is_none() {
                return;
            }
            let mesh = doc.effective_mesh(occurrence.definition);
            append_face_highlights(
                output,
                &mesh,
                mesh.faces().map(|(id, _)| id),
                occurrence.transform,
                doc.section_planes(&occurrence.path),
                doc.style.show_hidden_geometry,
            );
        });
    }
}

fn append_box_lines(
    output: &mut Vec<OverlayLine>,
    min: rysmo_math::DVec3,
    max: rysmo_math::DVec3,
    transform: &rysmo_math::DMat4,
    color: [f32; 4],
) {
    use rysmo_renderer::math::vec::Vec3d;
    let corners = rysmo_model::corners(min, max).map(|point| {
        Vec3d::from_array((transform.transform_point3(point) * rysmo_renderer::UNITS_PER_METRE).to_array())
    });
    const EDGES: [(usize, usize); 12] =
        [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)];
    for (a, b) in EDGES {
        output.extend([(corners[a], color), (corners[b], color)]);
    }
}

fn append_face_highlights(
    output: &mut FaceHighlights,
    mesh: &rysmo_mesh::Mesh,
    faces: impl IntoIterator<Item = rysmo_mesh::FaceId>,
    transform: rysmo_math::DMat4,
    cuts: Vec<rysmo_model::sections::SectionPlane>,
    show_hidden: bool,
) {
    let normal_transform = transform.inverse().transpose();
    let color = [0.35, 0.55, 1.].map(srgb_linear);
    let faces = faces.into_iter();
    let expected = output.written + faces.size_hint().0 * 2;
    output.triangles.reserve(expected.saturating_sub(output.triangles.len()));
    let mut facets = std::mem::take(&mut output.facets);
    for id in faces {
        let Some(face) = mesh.face(id) else { continue };
        if face.hidden && !show_hidden {
            continue;
        }
        let Some(normal) = facets.fill(mesh, id) else { continue };
        let normal = normal_transform.transform_vector3(normal).normalize_or_zero();
        let offset = normal * (0.0001 * rysmo_renderer::UNITS_PER_METRE);
        for point in &mut facets.points {
            *point = transform.transform_point3(*point);
        }
        for corners in &facets.triangles {
            let positions = corners.map(|corner| facets.points[corner as usize]);
            let clipped: Vec<_>;
            let polygon = if cuts.is_empty() {
                &positions[..]
            } else {
                let points = rysmo_model::sections::clip_triangle(positions, &cuts);
                clipped = points.into_iter().map(|(point, _)| point).collect();
                &clipped
            };
            for i in 1..polygon.len().saturating_sub(1) {
                let points = [polygon[0], polygon[i], polygon[i + 1]];
                output.push(Triangle {
                    positions: points.map(|point| {
                        rysmo_renderer::math::vec::Vec3d::from_array(
                            ((point + offset) * rysmo_renderer::UNITS_PER_METRE).to_array(),
                        )
                    }),
                    normal: rysmo_renderer::math::vec::Vec3d::from_array(normal.to_array()),
                    corner_normals: None,
                    uv: [rysmo_renderer::math::vec::Vec2f::new(0., 0.); 3],
                    material: None,
                    corner_colors: None,
                    color,
                    alpha: 0.45,
                    surface_material: None,
                    locked: false,
                    selected: false,
                    painted: false,
                });
            }
        }
    }
    output.facets = facets;
}

#[cfg(test)]
fn preview_edge_lines(
    editor: &Editor,
    edges: &[rysmo_mesh::EdgeId],
) -> Vec<(rysmo_renderer::math::vec::Vec3d, [f32; 4])> {
    let mut lines = Vec::new();
    preview_edge_lines_into(editor, edges, &mut lines);
    lines
}

fn preview_edge_lines_into(editor: &Editor, edges: &[rysmo_mesh::EdgeId], output: &mut Vec<OverlayLine>) {
    let transform = editor.context_transform();
    for id in edges {
        if editor.mesh().edge(*id).is_none() {
            continue;
        }
        let (a, b) = editor.mesh().edge_points(*id);
        for point in [a, b] {
            output.push((
                rysmo_renderer::math::vec::Vec3d::from_array(
                    (transform.transform_point3(point) * rysmo_renderer::UNITS_PER_METRE).to_array(),
                ),
                [0.35, 0.55, 1., 1.],
            ));
        }
    }
}

fn preview_instance_lines_into(editor: &Editor, instances: &[rysmo_mesh::InstanceId], output: &mut Vec<OverlayLine>) {
    let context = editor.context_transform();
    for id in instances {
        let Some(instance) = editor.active().instances.get(id) else { continue };
        let Some((min, max)) = editor.doc().definition_bounds(Some(instance.definition)) else { continue };
        append_box_lines(output, min, max, &(context * instance.transform), [0.35, 0.55, 1., 1.]);
    }
}

#[cfg(test)]
fn guide_lines(
    guides: &[adapter::GuideInstance],
    editor: &Editor,
    camera: rysmo_math::OrbitCamera,
) -> (Vec<OverlayLine>, Vec<OverlayLine>) {
    let mut result = Vec::new();
    let mut dashed = Vec::new();
    guide_lines_into(guides, editor, camera, &mut result, &mut dashed);
    (result, dashed)
}

fn guide_lines_into(
    guides: &[adapter::GuideInstance],
    editor: &Editor,
    camera: rysmo_math::OrbitCamera,
    result: &mut Vec<OverlayLine>,
    dashed: &mut Vec<OverlayLine>,
) {
    use rysmo_mesh::Element;
    use rysmo_renderer::math::vec::Vec3d;
    let units = rysmo_renderer::UNITS_PER_METRE;
    let reach = (camera.distance * 50. + 100.) * units;
    let point_radius = camera.distance * 0.01 * units;
    result.clear();
    dashed.clear();
    result.reserve(guides.len().saturating_mul(6));
    dashed.reserve(guides.len().saturating_mul(2));
    for guide in guides {
        let color = if guide.in_context && editor.is_selected(Element::Guide(guide.id)) {
            [0.35, 0.55, 1., 1.]
        } else if guide.in_context {
            [0.15, 0.15, 0.15, 1.]
        } else {
            [0.6, 0.6, 0.6, 1.]
        };
        let mut dashed_line = |a: rysmo_math::DVec3, b: rysmo_math::DVec3| {
            dashed.push((Vec3d::from_array((a * units).to_array()), color));
            dashed.push((Vec3d::from_array((b * units).to_array()), color));
        };
        match guide.geometry {
            adapter::GuideGeometry::Line { origin, direction } => {
                let direction = direction.normalize_or_zero();
                dashed_line(origin - direction * reach, origin + direction * reach);
            }
            adapter::GuideGeometry::Point { position, origin } => {
                if let Some(origin) = origin {
                    dashed_line(origin, position);
                }
                for axis in [rysmo_math::DVec3::X, rysmo_math::DVec3::Y, rysmo_math::DVec3::Z] {
                    result.push((Vec3d::from_array(((position - axis * point_radius) * units).to_array()), color));
                    result.push((Vec3d::from_array(((position + axis * point_radius) * units).to_array()), color));
                }
            }
        }
    }
}

#[cfg(test)]
fn section_plane_lines(
    glyphs: &[adapter::SectionPlaneGlyph],
    editor: &Editor,
    style: rysmo_model::Style,
) -> Vec<(rysmo_renderer::math::vec::Vec3d, [f32; 4])> {
    let mut result = Vec::new();
    section_plane_lines_into(glyphs, editor, style, &mut result);
    result
}

fn section_plane_lines_into(
    glyphs: &[adapter::SectionPlaneGlyph],
    editor: &Editor,
    style: rysmo_model::Style,
    result: &mut Vec<OverlayLine>,
) {
    for glyph in glyphs {
        let selected =
            glyph.in_context && glyph.top_level && editor.is_selected(rysmo_mesh::Element::Section(glyph.id));
        let color = if selected {
            [0.35, 0.55, 1., 1.]
        } else if glyph.active {
            [style.section_active_color[0], style.section_active_color[1], style.section_active_color[2], 1.]
        } else {
            [style.section_inactive_color[0], style.section_inactive_color[1], style.section_inactive_color[2], 1.]
        };
        for (a, b) in &glyph.segments {
            result.extend([(*a, color), (*b, color)]);
        }
    }
}

fn dashed_edges_into(
    lines: &[OverlayLine],
    camera: &rysmo_renderer::Camera3d,
    size: (u32, u32),
    dashed: &mut Vec<OverlayLine>,
) {
    let forward = camera.direction();
    let near = camera.near.max(1e-6);
    let clip_depth = near + 1e-6;
    for pair in lines.as_chunks::<2>().0 {
        let (mut a, color) = pair[0];
        let mut b = pair[1].0;
        let start_depth = rysmo_renderer::math::vec::dot(a - camera.position, forward);
        let end_depth = rysmo_renderer::math::vec::dot(b - camera.position, forward);
        if start_depth <= near && end_depth <= near {
            continue;
        }
        if start_depth <= near {
            a = a + (b - a) * ((clip_depth - start_depth) / (end_depth - start_depth));
        }
        if end_depth <= near {
            b = b + (a - b) * ((clip_depth - end_depth) / (start_depth - end_depth));
        }
        let Some(pa) = camera.project(a, f64::from(size.0), f64::from(size.1)) else { continue };
        let Some(pb) = camera.project(b, f64::from(size.0), f64::from(size.1)) else { continue };
        let pixels = ((pb.x() - pa.x()).powi(2) + (pb.y() - pa.y()).powi(2)).sqrt();
        if !pixels.is_finite() || pixels < 1.0 {
            continue;
        }
        let steps = (pixels / 11.0).ceil().min(4096.0) as usize;
        for step in 0..steps {
            let start = step as f64 * 11.0;
            if start >= pixels {
                break;
            }
            let end = (start + 6.0).min(pixels);
            let point = |distance: f64| a + (b - a) * (distance / pixels);
            dashed.extend([(point(start), color), (point(end), color)]);
        }
    }
}

pub(super) fn srgb_linear(value: f32) -> f32 {
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

pub(super) fn display_mode(faces: FaceStyle, lighting: Lighting) -> DisplayMode {
    match faces {
        FaceStyle::Wireframe => DisplayMode::Wireframe,
        FaceStyle::HiddenLine => DisplayMode::HiddenLine,
        FaceStyle::XRay => DisplayMode::XRay,
        FaceStyle::Monochrome => DisplayMode::Monochrome,
        // Flat lighting still displays image textures; it only disables scene lighting.
        FaceStyle::Textured => DisplayMode::Material,
        FaceStyle::Shaded if lighting != Lighting::Flat => DisplayMode::Material,
        FaceStyle::Shaded => DisplayMode::Solid,
    }
}

pub(super) fn renderer_configuration(style: Style, input: RendererInput) -> (RenderSettings, DisplayMode, Tonemapper) {
    let RendererInput {
        photo_active,
        canvas_size,
        pixels_per_point,
        target_size,
        environment_image,
        has_glowing_material,
        web,
    } = input;
    let mut settings = RenderSettings::default();
    settings.transparent_background = photo_active;
    settings.background_color = if style.faces == FaceStyle::HiddenLine { [1.; 3] } else { style.background };
    settings.atmosphere = !web
        && !photo_active
        && style.atmosphere
        && style.lighting == Lighting::Sun
        && style.environment_image.is_none()
        && style.faces != FaceStyle::HiddenLine;
    settings.procedural_sky =
        !photo_active && (style.sky || settings.atmosphere) && style.faces != FaceStyle::HiddenLine;
    let (horizon, _) = sky_gradient(style.sky_color);
    let fog_color = if style.sky || settings.atmosphere { horizon } else { style.background };
    settings.fog = [
        srgb_linear(fog_color[0]),
        srgb_linear(fog_color[1]),
        srgb_linear(fog_color[2]),
        if style.fog && !photo_active {
            style.fog_distance * rysmo_renderer::UNITS_PER_METRE as f32
        } else if settings.atmosphere {
            32_000. * rysmo_renderer::UNITS_PER_METRE as f32
        } else {
            0.
        },
    ];
    let (linear_horizon, linear_zenith) = sky_gradient_linear(style.sky_color);
    settings.sky_color = linear_zenith;
    settings.horizon_color = linear_horizon;
    settings.ground_color = style.ground_color.map(srgb_linear);
    settings.show_ground = style.ground && !photo_active;
    settings.exposure = 2_f32.powf(style.exposure);
    settings.texture_anisotropy = style.texture_anisotropy;
    let line_scale = target_size.0 as f32 / (canvas_size.x as f32 * pixels_per_point).max(1.);
    settings.section_width = style.section_width * line_scale;
    settings.edge_width = 1.6 * line_scale;
    settings.faded_edge_width = 1.2 * line_scale;
    settings.profile_width = 3.4 * line_scale;
    settings.selected_width = 3.0 * line_scale;
    settings.guide_width = 1.2 * line_scale;
    settings.preview_width = 2.4 * line_scale;
    settings.dashed_width = 1.6 * line_scale;
    settings.axis_width = 1.4 * line_scale;
    settings.shadows = style.shadows && style.lighting == Lighting::Sun;
    // The standalone renderer implements its own WebGL-compatible bloom passes;
    // unlike the legacy Bevy browser host, it does not rely on Bevy's unsupported
    // WebGL bloom path.
    settings.bloom = bloom_enabled(style.lighting, has_glowing_material);
    settings.bloom_threshold = 0.;
    settings.bloom_intensity = 0.15;
    settings.shadow_map_size = style.shadow_quality.map_size() as u32;
    let (azimuth, elevation) = style.sun.position();
    settings.sun_elevation = elevation as f32;
    settings.sun_azimuth = azimuth as f32;
    settings.sun_intensity = if style.lighting == Lighting::Sun { style.sun_intensity } else { 0. };
    settings.ambient_intensity = match style.lighting {
        Lighting::Flat => 1.,
        Lighting::Sun => style.ambient_intensity,
        // The panorama intensity is applied while generating diffuse/specular IBL;
        // multiplying the final ambient term as well would square the setting.
        Lighting::Studio if environment_image.is_some() => 1.,
        Lighting::Studio => style.studio_intensity,
    };
    settings.ambient_occlusion = style.ambient_occlusion && style.lighting != Lighting::Flat;
    settings.contact_shadows = style.contact_shadows;
    settings.cavity = style.cavity;
    settings.reflections = style.screen_space_reflections;
    let (msaa, fxaa, temporal_aa) = antialiasing_settings(style.anti_aliasing, settings.ambient_occlusion, web);
    settings.accumulate = false;
    settings.accumulation_samples = 16;
    settings.msaa = msaa;
    settings.antialiasing = fxaa;
    settings.temporal_antialiasing = temporal_aa;
    settings.xray_opacity = style.xray_opacity;
    // Axes are emitted in the camera-relative overlay by the editor host.
    settings.show_axes = false;
    settings.realistic_shading = style.lighting != Lighting::Flat;
    settings.environment = environment_image.map(|image| rysmo_renderer::types::environment::Environment {
        image,
        rotation_degrees: style.studio_rotation,
        intensity: if style.lighting == Lighting::Studio { style.studio_intensity } else { 1. },
        show_background: !photo_active && style.environment_image.is_some() && style.environment_background,
    });
    let mode = display_mode(style.faces, style.lighting);
    let tonemapper = match style.tone_mapping {
        ToneMapping::None => Tonemapper::None,
        ToneMapping::AgX => Tonemapper::Agx,
        ToneMapping::TonyMcMapface => Tonemapper::TonyMcMapface,
        ToneMapping::AcesFitted => Tonemapper::Aces,
    };
    (settings, mode, tonemapper)
}

#[cfg(test)]
mod renderer_configuration_tests {
    use super::*;

    #[test]
    fn surface_present_mode_follows_the_vsync_preference() {
        assert_eq!(surface_config(true), egui_wgpu::SurfaceConfig::LOW_LATENCY);
        assert_eq!(
            surface_config(false),
            egui_wgpu::SurfaceConfig {
                present_mode: wgpu::PresentMode::AutoNoVsync,
                desired_maximum_frame_latency: Some(1),
            }
        );
    }

    #[test]
    fn scene_style_controls_map_to_native_renderer_settings() {
        let style = Style {
            faces: FaceStyle::HiddenLine,
            lighting: Lighting::Sun,
            background: [0.2, 0.3, 0.4],
            sky: false,
            ground: true,
            fog: true,
            fog_distance: 125.,
            atmosphere: true,
            shadows: true,
            shadow_quality: rysmo_model::ShadowQuality::Low,
            sun_intensity: 1.7,
            ambient_intensity: 0.42,
            exposure: 2.,
            texture_anisotropy: 8,
            xray_opacity: 0.27,
            section_width: 2.,
            contact_shadows: true,
            ambient_occlusion: true,
            cavity: true,
            screen_space_reflections: true,
            anti_aliasing: AntiAliasing::Msaa4,
            tone_mapping: ToneMapping::AcesFitted,
            ..Default::default()
        };
        let (settings, mode, tonemapper) = renderer_configuration(
            style,
            RendererInput {
                photo_active: false,
                canvas_size: DVec2::new(400., 200.),
                pixels_per_point: 2.,
                target_size: (400, 200),
                environment_image: None,
                has_glowing_material: true,
                web: false,
            },
        );

        assert_eq!(mode, DisplayMode::HiddenLine);
        assert_eq!(tonemapper, Tonemapper::Aces);
        assert_eq!(settings.background_color, [1.; 3]);
        assert!(!settings.atmosphere && !settings.procedural_sky);
        assert_eq!(settings.fog[3], 125. * rysmo_renderer::UNITS_PER_METRE as f32);
        assert_eq!(settings.fog[..3], style.background.map(srgb_linear));
        assert!(settings.show_ground && settings.shadows && settings.ambient_occlusion);
        assert!(settings.contact_shadows && settings.reflections);
        assert!(settings.cavity);
        assert_eq!(settings.shadow_map_size, 512);
        assert_eq!(settings.sun_intensity, style.sun_intensity);
        assert_eq!(settings.ambient_intensity, style.ambient_intensity);
        assert_eq!(settings.exposure, 4.);
        assert_eq!(settings.texture_anisotropy, 8);
        assert_eq!(settings.xray_opacity, 0.27);
        assert_eq!(settings.section_width, 1.);
        assert!(settings.antialiasing && !settings.msaa && !settings.temporal_antialiasing);
        assert!(settings.bloom);
        assert!(!settings.show_axes);
    }

    #[test]
    fn photo_mode_suppresses_viewport_effects_and_web_keeps_supported_bloom_fallbacks() {
        let style = Style {
            faces: FaceStyle::Textured,
            lighting: Lighting::Sun,
            ground: true,
            fog: true,
            atmosphere: true,
            shadows: true,
            anti_aliasing: AntiAliasing::Msaa4,
            ..Default::default()
        };
        let (photo, _, _) = renderer_configuration(
            style,
            RendererInput {
                photo_active: true,
                canvas_size: DVec2::new(100., 100.),
                pixels_per_point: 1.,
                target_size: (100, 100),
                environment_image: None,
                has_glowing_material: true,
                web: false,
            },
        );
        assert!(photo.transparent_background);
        assert!(!photo.atmosphere && !photo.procedural_sky && !photo.show_ground);
        assert_eq!(photo.fog[3], 0.);
        assert!(photo.shadows);
        assert!(photo.bloom);

        let (web, _, _) = renderer_configuration(
            style,
            RendererInput {
                photo_active: false,
                canvas_size: DVec2::new(100., 100.),
                pixels_per_point: 1.,
                target_size: (100, 100),
                environment_image: None,
                has_glowing_material: true,
                web: true,
            },
        );
        assert!(!web.atmosphere && web.shadows && web.bloom);
        assert!(!web.msaa && web.temporal_antialiasing);
    }

    #[test]
    fn studio_panorama_uses_scene_intensity_and_independent_background_visibility() {
        use rysmo_renderer::types::environment::EnvironmentImage;

        let style = Style {
            lighting: Lighting::Studio,
            studio_intensity: 2.3,
            studio_rotation: 31.,
            environment_image: Some(rysmo_mesh::ImageId(1)),
            environment_background: false,
            ..Default::default()
        };
        let panorama = Arc::new(EnvironmentImage::new(2, 1, vec![[1., 1., 1., 1.]; 2]).unwrap());
        let (settings, _, _) = renderer_configuration(
            style,
            RendererInput {
                photo_active: false,
                canvas_size: DVec2::new(100., 100.),
                pixels_per_point: 1.,
                target_size: (100, 100),
                environment_image: Some(panorama),
                has_glowing_material: false,
                web: false,
            },
        );
        assert_eq!(settings.ambient_intensity, 1.);
        let environment = settings.environment.unwrap();
        assert_eq!(environment.intensity, 2.3);
        assert_eq!(environment.rotation_degrees, 31.);
        assert!(!environment.show_background);
    }

    #[test]
    fn edits_reuse_the_decoded_panorama_until_its_image_changes() {
        let panorama = |value: u8| {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(8, 4, image::Rgb([value; 3]))
                .write_to(&mut bytes, image::ImageFormat::Png)
                .unwrap();
            rysmo_model::Command::SetEnvironment {
                name: "sky.png".into(),
                mime: "image/png".into(),
                data: bytes.into_inner(),
            }
        };
        let mut editor = Editor::new();
        let mut cache = EnvironmentCache::default();
        assert!(cache.image(editor.doc()).unwrap().is_none());
        editor.apply(panorama(10)).unwrap();
        let first = cache.image(editor.doc()).unwrap().unwrap();
        editor
            .apply(rysmo_model::Command::DrawLines {
                lines: vec![[rysmo_math::DVec3::ZERO, rysmo_math::DVec3::X]],
                facing: None,
            })
            .unwrap();
        assert!(Arc::ptr_eq(&first, &cache.image(editor.doc()).unwrap().unwrap()));
        editor.apply(panorama(200)).unwrap();
        assert!(!Arc::ptr_eq(&first, &cache.image(editor.doc()).unwrap().unwrap()));
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    #[test]
    fn command_line_model_path_does_not_depend_on_the_working_directory() {
        let path = startup_path("house.rysmo".into());
        assert!(path.is_absolute());
        assert!(path.ends_with("house.rysmo"));
    }

    #[test]
    fn built_in_studio_environment_applies_configured_intensity_once() {
        use rysmo_renderer::types::environment::EnvironmentImage;

        let style = Style { lighting: Lighting::Studio, studio_intensity: 0.6, ..Default::default() };
        // The host supplies a cached analytic panorama when there is no imported image.
        let built_in = Arc::new(EnvironmentImage::new(2, 1, vec![[0.2, 0.2, 0.2, 1.]; 2]).unwrap());
        let (settings, _, _) = renderer_configuration(
            style,
            RendererInput {
                photo_active: false,
                canvas_size: DVec2::new(100., 100.),
                pixels_per_point: 1.,
                target_size: (100, 100),
                environment_image: Some(built_in),
                has_glowing_material: false,
                web: false,
            },
        );

        assert_eq!(settings.ambient_intensity, 1.);
        assert_eq!(settings.environment.unwrap().intensity, 0.6);
    }
}

/// Returns (MSAA, FXAA, temporal AA). The browser has no MSAA target; use TAA there.
/// Native MSAA falls back to FXAA when AO needs a single-sample depth buffer.
fn antialiasing_settings(mode: AntiAliasing, ambient_occlusion: bool, web: bool) -> (bool, bool, bool) {
    match mode {
        AntiAliasing::Off => (false, false, false),
        AntiAliasing::Msaa4 if !web && !ambient_occlusion => (true, false, false),
        AntiAliasing::Msaa4 if !web && ambient_occlusion => (false, true, false),
        AntiAliasing::Msaa4 => (false, false, true),
        AntiAliasing::Fxaa => (false, true, false),
        AntiAliasing::Taa => (false, false, true),
    }
}

#[cfg(test)]
mod antialiasing_tests {
    use super::antialiasing_settings;
    use rysmo_model::AntiAliasing;

    #[test]
    fn renderer_modes_keep_fxaa_taa_and_msaa_distinct() {
        assert_eq!(antialiasing_settings(AntiAliasing::Off, false, false), (false, false, false));
        assert_eq!(antialiasing_settings(AntiAliasing::Fxaa, false, false), (false, true, false));
        assert_eq!(antialiasing_settings(AntiAliasing::Taa, false, false), (false, false, true));
        assert_eq!(antialiasing_settings(AntiAliasing::Msaa4, false, false), (true, false, false));
        assert_eq!(antialiasing_settings(AntiAliasing::Msaa4, true, false), (false, true, false));
        assert_eq!(antialiasing_settings(AntiAliasing::Msaa4, false, true), (false, false, true));
    }
}

fn bloom_enabled(lighting: Lighting, has_glowing_material: bool) -> bool {
    lighting != Lighting::Flat && has_glowing_material
}

#[cfg(test)]
mod startup_camera_tests {
    use super::should_frame_startup_document;
    use rysmo_math::DVec3;
    use rysmo_model::{Command, Document, Editor};

    #[test]
    fn startup_frames_only_supplied_models_without_a_saved_camera() {
        let empty = Document::new();
        assert!(!should_frame_startup_document(true, &empty));
        assert!(!should_frame_startup_document(false, &empty));

        let mut editor = Editor::with_document(empty.clone());
        editor
            .apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: Some(DVec3::Z) })
            .unwrap();
        assert!(should_frame_startup_document(true, editor.doc()));
        assert!(!should_frame_startup_document(false, editor.doc()));

        let mut saved_view = editor.doc().clone();
        saved_view.camera = Some(rysmo_math::OrbitCamera::default());
        assert!(!should_frame_startup_document(true, &saved_view));
    }
}

fn model_edges_visible(style: rysmo_model::Style) -> bool {
    style.edges || style.faces == FaceStyle::Wireframe
}

#[cfg(test)]
mod window_title_tests {
    use super::updated_window_title;
    use rysmo_app::EditorApp;
    use rysmo_math::DVec3;
    use rysmo_model::{Command, Editor};

    #[test]
    fn native_title_tracks_name_dirty_state_and_avoids_redundant_commands() {
        let mut app = EditorApp::new(Editor::new());
        assert_eq!(updated_window_title(Some("Rysmo"), &app).as_deref(), Some("Untitled - Rysmo"));
        assert_eq!(updated_window_title(Some("Untitled - Rysmo"), &app), None);

        app.path = Some("sample.rysmo".into());
        assert_eq!(updated_window_title(Some("Untitled - Rysmo"), &app).as_deref(), Some("sample.rysmo - Rysmo"));

        app.editor.apply(Command::DrawLines { lines: vec![[DVec3::ZERO, DVec3::X]], facing: None }).unwrap();
        assert_eq!(updated_window_title(Some("sample.rysmo - Rysmo"), &app).as_deref(), Some("sample.rysmo* - Rysmo"));

        app.editor.mark_saved();
        assert_eq!(updated_window_title(Some("sample.rysmo* - Rysmo"), &app).as_deref(), Some("sample.rysmo - Rysmo"));
    }
}

#[cfg(target_arch = "wasm32")]
fn face_style_name(style: FaceStyle) -> &'static str {
    match style {
        FaceStyle::Textured => "textured",
        FaceStyle::Shaded => "shaded",
        FaceStyle::Monochrome => "monochrome",
        FaceStyle::HiddenLine => "hidden_line",
        FaceStyle::Wireframe => "wireframe",
        FaceStyle::XRay => "xray",
    }
}
pub(super) fn sky_gradient(sky: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    (sky.map(|c| c + (1. - c) * 0.45), [sky[0] * 0.52, sky[1] * 0.66, sky[2] * 0.92])
}

pub(super) fn sky_gradient_linear(sky: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let (horizon, zenith) = sky_gradient(sky);
    (horizon.map(srgb_linear), zenith.map(srgb_linear))
}

#[cfg(test)]
mod sky_tests {
    use super::{sky_gradient, sky_gradient_linear};

    #[test]
    fn sky_gradient_matches_the_shared_bevy_host_contract() {
        let sky = [0.4, 0.6, 0.8];
        let (horizon, zenith) = sky_gradient(sky);
        for (actual, expected) in horizon.into_iter().chain(zenith).zip([0.67, 0.78, 0.89, 0.208, 0.396, 0.736]) {
            assert!((actual - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn renderer_sky_settings_use_the_linearized_shared_gradient() {
        let (horizon, zenith) = sky_gradient_linear([0.4, 0.6, 0.8]);
        for (actual, expected) in horizon
            .into_iter()
            .chain(zenith)
            .zip([0.4064483, 0.5704816, 0.76776874, 0.03565233, 0.13008218, 0.50097686])
        {
            assert!((actual - expected).abs() < 1e-6);
        }
    }
}
