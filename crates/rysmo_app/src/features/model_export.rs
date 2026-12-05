//! Shared background preparation and stale-result guards for model exports.
use crate::state::App3d;
use rysmo_io::bundle::Download;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    ThreeDs,
    Fbx,
}
impl Format {
    fn title(self) -> &'static str {
        match self {
            Self::ThreeDs => "Export 3DS",
            Self::Fbx => "Export FBX",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::ThreeDs => "3DS",
            Self::Fbx => "FBX",
        }
    }
    fn extension(self) -> &'static str {
        match self {
            Self::ThreeDs => "3ds",
            Self::Fbx => "fbx",
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn export(self, doc: &rysmo_model::Document) -> Result<Download, String> {
        match self {
            Self::ThreeDs => rysmo_io::three_ds::export(doc)?.download(),
            Self::Fbx => rysmo_io::fbx::export(doc)?.download(),
        }
    }
}

pub fn open(app: &mut App3d, format: Format) {
    let state = &mut app.features.model_export;
    if state.format != format {
        state.discard();
        state.format = format;
    }
    state.open = true;
}

type Stamp = (u64, u64, Format);
fn stamp(app: &App3d, format: Format) -> Stamp {
    (app.document_generation, app.editor.content_revision(), format)
}
struct Prepared {
    stamp: Stamp,
    result: Download,
}
#[cfg(not(target_arch = "wasm32"))]
struct Completed {
    stamp: Stamp,
    result: Result<Download, String>,
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    format: Format,
    prepared: Option<Prepared>,
    error: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    pending: Option<std::sync::Mutex<std::sync::mpsc::Receiver<Completed>>>,
    #[cfg(target_arch = "wasm32")]
    pending: Option<(Stamp, crate::web_worker::Job)>,
}
impl State {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    fn discard(&mut self) {
        self.pending = None;
        self.prepared = None;
        self.error = None;
    }
    fn prepare(&mut self, app: &App3d) {
        let stamp = stamp(app, self.format);
        let format = self.format;
        self.discard();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let doc = app.editor.doc().clone();
            let (tx, rx) = std::sync::mpsc::channel();
            match std::thread::Builder::new().name("model-export".into()).spawn(move || {
                let result = format.export(&doc);
                let _ = tx.send(Completed { stamp, result });
            }) {
                Ok(_) => self.pending = Some(std::sync::Mutex::new(rx)),
                Err(error) => self.error = Some(format!("Cannot start model export: {error}")),
            }
        }
        #[cfg(target_arch = "wasm32")]
        match crate::web_worker::Job::model(app.editor.doc(), format.extension()) {
            Ok(job) => self.pending = Some((stamp, job)),
            Err(error) => self.error = Some(error),
        }
    }
    fn poll(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if let Some((stamp, job)) = &self.pending
            && let Some(result) = job.poll_model()
        {
            let stamp = *stamp;
            self.pending = None;
            match result {
                Ok(result) => self.prepared = Some(Prepared { stamp, result }),
                Err(error) => self.error = Some(error),
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(receiver) = &self.pending {
            let completion =
                receiver.lock().map_err(|_| "Model export receiver failed.".to_owned()).and_then(|receiver| {
                    match receiver.try_recv() {
                        Ok(value) => Ok(Some(value)),
                        Err(std::sync::mpsc::TryRecvError::Empty) => Ok(None),
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            Err("Model export worker stopped unexpectedly.".into())
                        }
                    }
                });
            match completion {
                Ok(None) => {}
                Ok(Some(value)) => {
                    self.pending = None;
                    match value.result {
                        Ok(result) => self.prepared = Some(Prepared { stamp: value.stamp, result }),
                        Err(error) => self.error = Some(error),
                    }
                }
                Err(error) => {
                    self.pending = None;
                    self.error = Some(error);
                }
            }
        }
    }
}

pub fn panel(ctx: &egui::Context, app: &mut App3d) {
    let mut state = std::mem::take(&mut app.features.model_export);
    if !state.open {
        state.discard();
        app.features.model_export = state;
        return;
    }
    state.poll();
    let current = stamp(app, state.format);
    let mut open = true;
    let mut prepare = false;
    let mut save = false;
    let response = crate::theme::window(state.format.title()).open(&mut open).default_width(460.)
        .max_height((ctx.content_rect().height()-100.).max(180.)).vscroll(true).resizable(true).show(ctx, |ui| {
            match state.format {
                Format::ThreeDs => {
            ui.label("Static triangle meshes in metres, Z up.");
            ui.weak("Set the receiving application's import units to metres. 3DS does not identify physical units reliably. Coordinates and UVs use 32-bit precision.");
            ui.weak("Large meshes are split at 65,535 vertices or faces. Components are flattened; object and material names use short generated ASCII identifiers.");
            ui.weak("Front-side colours, opacity and colour textures are included. Back-side paint, smooth shading, annotations, scenes and editable recipes are omitted. Transparency is rounded to one percent.");
            ui.weak("Textured exports save a ZIP containing model.3ds and its images. Extract it into its own folder before importing. Continue saving editable projects as .rysmo.");
                }
                Format::Fbx => {
                    ui.label("Static FBX scene with hierarchy, shared meshes, normals and textures.");
                    ui.weak("Visible geometry is exported in metres, Y up. Linear transforms are baked into mesh variants to preserve mirroring and shear; node rotation and scale controls are reset. Translated copies can share a mesh.");
                    ui.weak("Front diffuse colours, opacity and colour textures are included. Texture tint and opacity are baked into PNG companions when needed. Back-side paint, annotations, scenes, section display, animation and editable recipes are omitted.");
                    ui.weak("Textured output is a ZIP. Extract it into its own folder before importing. Continue saving editable projects as .rysmo.");
                }
            }
            if let Some(error) = &state.error { ui.colored_label(egui::Color32::LIGHT_RED,error); }
            if state.busy() { ui.spinner(); ui.label("Preparing export..."); }
            if let Some(prepared) = &state.prepared {
                for warning in &prepared.result.warnings { ui.colored_label(egui::Color32::from_rgb(230,180,80),warning); }
                if prepared.stamp == current {
                    ui.label(format!("{} bytes ready",prepared.result.bytes.len()));
                    let label = if prepared.result.packaged { format!("Save {} bundle (ZIP)...", state.format.label()) } else { format!("Save {}...", state.format.label()) };
                    save = ui.button(label).clicked();
                } else { ui.weak("The model changed. Prepare the export again."); }
            }
            prepare = ui.add_enabled(!state.busy(),egui::Button::new("Prepare export")).clicked();
        });
    super::remember(app, &response);
    state.open = open;
    if !open {
        state.discard();
    } else {
        if prepare {
            state.prepare(app);
        }
        if save
            && let Some(prepared) = &state.prepared
            && prepared.stamp == stamp(app, state.format)
        {
            let (extension, mime) = if prepared.result.packaged {
                ("zip", "application/zip")
            } else {
                (state.format.extension(), "application/octet-stream")
            };
            super::data_files::save(app, "model", extension, &prepared.result.bytes, mime);
        }
    }
    app.features.model_export = state;
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn native_workers_prepare_valid_3ds_and_fbx_without_mutating_the_document() {
        let mut app = App3d::new(rysmo_model::Editor::new());
        app.editor
            .apply(rysmo_model::Command::DrawRectangle {
                corner: rysmo_math::DVec3::ZERO,
                u: rysmo_math::DVec3::X,
                v: rysmo_math::DVec3::Y,
                facing: None,
            })
            .unwrap();
        let document = app.editor.doc().clone();
        let revision = app.editor.content_revision();
        let undo_depth = app.editor.undo_depth();
        let path = app.path.clone();
        assert!(app.editor.is_dirty());

        for (format, signature) in
            [(Format::ThreeDs, &b"\x4d\x4d"[..]), (Format::Fbx, &b"Kaydara FBX Binary  \0\x1a\0"[..])]
        {
            let mut state = State { format, ..Default::default() };
            state.prepare(&app);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while state.busy() && std::time::Instant::now() < deadline {
                state.poll();
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            state.poll();
            assert!(!state.busy(), "{format:?} export worker should complete");
            let prepared = state.prepared.as_ref().expect("successful export should be prepared");
            assert_eq!(prepared.stamp, stamp(&app, format));
            assert!(!prepared.result.packaged, "the fixture has no textures to package");
            assert!(prepared.result.bytes.starts_with(signature), "{format:?} binary signature");
            assert_eq!(app.editor.doc(), &document);
            assert_eq!(app.editor.content_revision(), revision);
            assert_eq!(app.editor.undo_depth(), undo_depth);
            assert!(app.editor.is_dirty(), "export must not mark the editable project saved");
            assert_eq!(app.path, path);
        }
    }

    #[test]
    fn stale_results_and_cancelled_exports_do_not_change_the_native_document() {
        let mut app = App3d::new(rysmo_model::Editor::new());
        let document = app.editor.doc().clone();
        let initial = stamp(&app, Format::ThreeDs);
        let mut state = State::default();
        let (tx, rx) = std::sync::mpsc::channel();
        state.pending = Some(std::sync::Mutex::new(rx));
        tx.send(Completed {
            stamp: initial,
            result: Ok(Download { bytes: vec![0x4d, 0x4d], packaged: false, warnings: vec![] }),
        })
        .unwrap();
        state.poll();
        assert!(!state.busy());
        assert!(state.prepared.as_ref().is_some_and(|value| value.stamp == stamp(&app, Format::ThreeDs)));
        app.document_generation += 1;
        assert!(state.prepared.as_ref().is_some_and(|value| value.stamp != stamp(&app, Format::ThreeDs)));
        state.discard();
        assert!(state.prepared.is_none());
        let (tx, rx) = std::sync::mpsc::channel();
        state.pending = Some(std::sync::Mutex::new(rx));
        state.discard();
        assert!(tx.send(Completed { stamp: initial, result: Err("late result".into()) }).is_err());
        assert_eq!(app.editor.doc(), &document);
        assert!(!app.editor.is_dirty());
        assert!(app.path.is_none());
        assert_eq!(app.editor.undo_depth(), 0);
    }

    #[test]
    fn switching_format_discards_prepared_and_pending_files() {
        let mut app = App3d::new(rysmo_model::Editor::new());
        open(&mut app, Format::ThreeDs);
        let initial = stamp(&app, Format::ThreeDs);
        app.features.model_export.prepared = Some(Prepared {
            stamp: initial,
            result: Download { bytes: vec![77, 77], packaged: false, warnings: vec![] },
        });
        let (tx, rx) = std::sync::mpsc::channel();
        app.features.model_export.pending = Some(std::sync::Mutex::new(rx));
        open(&mut app, Format::Fbx);
        assert!(app.features.model_export.open);
        assert_eq!(app.features.model_export.format, Format::Fbx);
        assert!(app.features.model_export.prepared.is_none());
        assert!(!app.features.model_export.busy());
        assert!(tx.send(Completed { stamp: initial, result: Err("old file".into()) }).is_err());
        assert_ne!(initial, stamp(&app, Format::Fbx));
    }
}
