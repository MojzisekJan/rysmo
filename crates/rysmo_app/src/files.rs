//! New, Open, Save and Export.
//!
//! On the desktop these use the system's file dialogs, which block the frame while open.
//! In the browser, Open uses a file input and Save and Export download the file (see
//! `web.rs` and docs/web.md).

use std::path::Path;

use rysmo_model::{Document, Editor};

use crate::state::App3d;

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn report(app: &mut App3d, result: Result<String, String>) {
    app.message = Some(match result {
        Ok(m) => m,
        Err(e) => e,
    });
}

fn reset_interaction(app: &mut App3d) {
    app.welcome = false;
    app.features.import = None;
    app.features.parametric = Default::default();
    app.features.photo = Default::default();
    app.portable_files = None;
    app.paste_place = None;
    app.document_generation = crate::documents::generation();
    app.tools.set_tool(app.tools.active());
    app.tools.set_paint(None);
    app.vcb.clear();
    app.camera_drag = None;
    app.orbit_pivot = None;
    app.positioning = None;
    app.walking = None;
    app.dimension_text_edit = None;
    app.text_edit = None;
    app.drape = None;
    app.stamp = None;
    app.section_placing = None;
    app.texture_session = None;
    app.selected_scene = None;
    app.scene_update = None;
    app.component_place = None;
    app.component_edit = None;
    app.component_selected = None;
    app.outliner_collapsed.clear();
    app.outliner_rename = None;
    app.detail = None;
    app.flip = None;
    app.mirror = None;
    app.solid_tools = None;
    app.print_check = None;
    app.fillet = None;
    app.smoove = None;
    app.terrain_last = None;
    app.terrain = None;
    app.text3d = None;
    app.text_creation = None;
    app.left_down = false;
    app.zoom_window = None;
    app.last_wheel_time = None;
    app.camera_setting_editing = false;
    app.zoom_focal = false;
    app.context_menu = None;
    app.ctrl_toggle = false;
    app.touch.gestures = Default::default();
    app.touch.orbiting = false;
    app.touch.navigation_started = false;
}

pub fn new(app: &mut App3d) {
    if !crate::documents::create(app) {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    crate::web::new_document();
    reset_interaction(app);
    app.editor.replace_document(Document::new());
    app.path = None;
    app.camera = Default::default();
    app.camera_history.clear();
    app.zoom_window = None;
    app.last_wheel_time = None;
    app.message = Some("New model.".into());
    #[cfg(target_arch = "wasm32")]
    crate::web::persist_tabs(app);
}

/// A converted external project has no native Save destination and starts unsaved.
pub(crate) fn import_document(app: &mut App3d, doc: Document, name: &str) -> Result<(), String> {
    if app.unsaved.active() {
        return Err("Finish the pending file action before opening an imported document.".into());
    }
    if !crate::documents::create(app) {
        return Err("Close a document before opening more than 16 models.".into());
    }
    reset_interaction(app);
    let mut camera = doc.camera.unwrap_or_default();
    if doc.camera.is_none()
        && let Some((lo, hi)) = doc.definition_bounds(None)
    {
        camera.frame(lo, hi);
    }
    app.editor.replace_document(doc);
    app.editor.mark_dirty();
    app.path = None;
    app.camera = camera;
    app.camera_history.clear();
    app.message = Some(format!("Imported {name} into a new document. Save it as .rysmo to keep editing."));
    #[cfg(target_arch = "wasm32")]
    {
        crate::web::new_document();
        crate::web::persist_tabs(app);
    }
    Ok(())
}

/// Puts a loaded document in the window. `name` is where it came from.
pub fn open_text(app: &mut App3d, text: &str, name: &str) -> Result<String, String> {
    #[cfg(target_arch = "wasm32")]
    let _profile = crate::web::ProfileSpan::new("model_open", app.document_generation, app.editor.content_revision());
    let doc = rysmo_io::load(text).map_err(|e| format!("Cannot open {name}: {e}"))?;
    let mut camera = doc.camera.unwrap_or_default();
    if doc.camera.is_none()
        && let Some((lo, hi)) = doc.definition_bounds(None)
    {
        camera.frame(lo, hi);
    }
    install_loaded(app, doc, camera, name)
}

/// Install a validated model whose initial view has already been prepared.
pub(crate) fn install_loaded(
    app: &mut App3d,
    doc: Document,
    camera: rysmo_math::OrbitCamera,
    name: &str,
) -> Result<String, String> {
    #[cfg(target_arch = "wasm32")]
    let _profile =
        crate::web::ProfileSpan::new("model_install", app.document_generation, app.editor.content_revision());
    if !crate::documents::create(app) {
        return Err("Document limit reached".into());
    }
    reset_interaction(app);
    app.camera_history.clear();
    app.zoom_window = None;
    app.last_wheel_time = None;
    app.camera = camera;
    app.editor.replace_document(doc);
    app.path = Some(name.into());
    #[cfg(target_arch = "wasm32")]
    crate::web::profile_mark("model_installed", app.document_generation, app.editor.content_revision());
    #[cfg(not(target_arch = "wasm32"))]
    {
        app.preferences.remember(name);
        app.recent = app.preferences.recent.clone();
    }
    Ok(format!("Opened {name}."))
}

pub fn open_path(app: &mut App3d, path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    open_text(app, &text, &path.display().to_string())
}

/// The file name to offer, from the current path.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn stem(app: &App3d) -> String {
    app.path
        .as_ref()
        .and_then(|p| p.file_stem())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Untitled".into())
}

pub(crate) fn document_text(app: &mut App3d) -> String {
    crate::texture_view::finish(app, false);
    let camera = app.camera;
    app.editor.set_camera(camera);
    rysmo_io::save(app.editor.doc())
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
mod imp {
    #[cfg(test)]
    use std::path::Path;
    use std::path::PathBuf;

    #[cfg(test)]
    use super::document_text;
    use super::{App3d, report, stem};

    pub fn open(app: &mut App3d) {
        if app.native_files.busy() {
            app.message = Some("A file operation is already in progress in this tab.".into());
            return;
        }
        let Some(path) = rfd::FileDialog::new().add_filter("Rysmo model", &["rysmo"]).pick_file() else { return };
        crate::native_files::open(app, path);
    }

    /// Saves to the current file, or asks where (always when `save_as`).
    pub fn save(app: &mut App3d, save_as: bool) {
        if app.native_files.busy() {
            app.message = Some("A file operation is already in progress. Save again when it finishes.".into());
            return;
        }
        let path = match (&app.path, save_as) {
            (Some(p), false) => p.clone(),
            _ => {
                let Some(p) = export_target(app, "rysmo", "Rysmo model") else { return };
                p
            }
        };
        crate::native_files::save(app, path);
    }

    #[cfg(test)]
    pub fn save_path(app: &mut App3d, path: &Path) -> Result<String, String> {
        let text = document_text(app);
        rysmo_io::atomic::write(path, text.as_bytes()).map_err(|e| format!("Cannot save {}: {e}", path.display()))?;
        app.editor.mark_saved();
        app.path = Some(path.to_path_buf());
        app.preferences.remember(&path.to_string_lossy());
        app.recent = app.preferences.recent.clone();
        Ok(format!("Saved {}.", path.display()))
    }

    fn export_target(app: &App3d, ext: &str, name: &str) -> Option<PathBuf> {
        crate::features::data_files::save_target(&format!("{}.{ext}", stem(app)), name, ext)
    }

    pub fn export_obj(app: &mut App3d) {
        let Some(path) = export_target(app, "obj", "Wavefront OBJ") else { return };
        let mtl_path = path.with_extension("mtl");
        let mtl_name =
            mtl_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "model.mtl".into());
        let out = rysmo_io::obj::export(app.editor.doc(), &mtl_name);
        let r = rysmo_io::obj::write(&path, &out)
            .map(|_| format!("Exported {} (and {} images).", path.display(), out.images.len()))
            .map_err(|e| format!("Cannot export: {e}"));
        report(app, r);
    }

    pub fn export_collada(app: &mut App3d) {
        let Some(path) = export_target(app, "dae", "COLLADA") else { return };
        let result = super::write_collada(&path, app.editor.doc())
            .map(|()| format!("Exported {} and its textures.", path.display()));
        report(app, result);
    }
    pub fn export_dxf(app: &mut App3d) {
        let Some(path) = export_target(app, "dxf", "AutoCAD DXF") else { return };
        let result = rysmo_io::atomic::write(&path, rysmo_io::dxf::export(app.editor.doc()).as_bytes())
            .map(|()| format!("Exported {} (3D faces and lines, metres).", path.display()))
            .map_err(|e| e.to_string());
        report(app, result);
    }
    pub fn export_stl(app: &mut App3d) {
        let Some(path) = export_target(app, "stl", "STL") else { return };
        let r = rysmo_io::atomic::write(&path, &rysmo_io::print::stl(app.editor.doc()))
            .map(|_| format!("Exported {} (millimetres).", path.display()))
            .map_err(|e| format!("Cannot export: {e}"));
        report(app, r);
    }
    pub fn export_3mf(app: &mut App3d) {
        let Some(path) = export_target(app, "3mf", "3D Manufacturing Format") else { return };
        let r = rysmo_io::print::three_mf(app.editor.doc())
            .and_then(|bytes| rysmo_io::atomic::write(&path, &bytes).map_err(|e| e.to_string()))
            .map(|_| format!("Exported {} (millimetres).", path.display()))
            .map_err(|e| format!("Cannot export: {e}"));
        report(app, r);
    }
    pub fn export_glb(app: &mut App3d) {
        let Some(path) = export_target(app, "glb", "glTF binary") else { return };
        let r = rysmo_io::atomic::write(&path, &rysmo_io::gltf::export(app.editor.doc()))
            .map(|_| format!("Exported {}.", path.display()))
            .map_err(|e| format!("Cannot export: {e}"));
        report(app, r);
    }
    #[cfg(test)]
    mod save_tests {
        use super::*;
        #[test]
        fn failed_save_keeps_dirty_state_and_the_existing_path() {
            let mut app = App3d::new(rysmo_model::Editor::new());
            app.editor.mark_dirty();
            app.path = Some("original.rysmo".into());
            // A directory cannot be replaced by a model file.
            let directory = std::env::temp_dir();
            assert!(save_path(&mut app, &directory).is_err());
            assert!(directory.is_dir());
            assert!(app.editor.is_dirty());
            assert_eq!(app.path, Some("original.rysmo".into()));
        }

        #[test]
        fn save_and_export_dialog_paths_always_use_the_selected_format_extension() {
            assert_eq!(
                crate::features::data_files::required_extension("model".into(), "rysmo"),
                PathBuf::from("model.rysmo")
            );
            assert_eq!(
                crate::features::data_files::required_extension("model.txt".into(), "rysmo"),
                PathBuf::from("model.rysmo")
            );
            assert_eq!(
                crate::features::data_files::required_extension("model.RYSMO".into(), "rysmo"),
                PathBuf::from("model.RYSMO")
            );
            assert_eq!(
                crate::features::data_files::required_extension("scene.obj".into(), "dae"),
                PathBuf::from("scene.dae")
            );
            assert_eq!(
                crate::features::data_files::required_extension("scene.DAE".into(), "dae"),
                PathBuf::from("scene.DAE")
            );
            assert_eq!(
                crate::features::data_files::required_extension("trailing.".into(), "dxf"),
                PathBuf::from("trailing.dxf")
            );
        }
    }
}

/// The browser (see `web.rs`): Open picks a file, through the File System Access API
/// where there is one, and the file arrives a few frames later; Save writes the picked
/// file in place or downloads; Export downloads.
#[cfg(target_arch = "wasm32")]
mod imp {
    use super::{App3d, document_text, stem};
    use crate::web;

    pub fn open(app: &mut App3d) {
        let request = app.web_open.restart();
        web::pick_file(
            crate::autosave::DocumentVersion { generation: app.document_generation, revision: app.editor.revision() },
            request,
        );
        app.message = Some("Choose a .rysmo file.".into());
    }

    pub fn open_recent(app: &mut App3d, name: &str) {
        let request = app.web_open.restart();
        web::open_recent_file(
            name.to_string(),
            crate::autosave::DocumentVersion { generation: app.document_generation, revision: app.editor.revision() },
            request,
        );
        app.message = Some(format!("Opening {name}..."));
    }

    pub fn save(app: &mut App3d, save_as: bool) {
        let name = format!("{}.rysmo", stem(app));
        let text = document_text(app);
        web::save_file(
            name,
            text,
            save_as,
            crate::autosave::DocumentVersion { generation: app.document_generation, revision: app.editor.revision() },
        );
    }

    pub fn export_obj(app: &mut App3d) {
        let base = stem(app);
        let out = rysmo_io::obj::export(app.editor.doc(), &format!("{base}.mtl"));
        web::download(&format!("{base}.obj"), out.obj.as_bytes(), "text/plain");
        web::download(&format!("{base}.mtl"), out.mtl.as_bytes(), "text/plain");
        for (name, bytes) in &out.images {
            web::download(name, bytes, "image/png");
        }
        app.message = Some(format!("Downloaded {base}.obj, {base}.mtl and {} images.", out.images.len()));
    }

    pub fn export_collada(app: &mut App3d) {
        let base = stem(app);
        let out = rysmo_io::collada::export(app.editor.doc());
        if out.images.is_empty() {
            let name = format!("{base}.dae");
            web::download(&name, out.dae.as_bytes(), "model/vnd.collada+xml");
            app.message = Some(format!("Downloaded {name}."));
        } else {
            let mut files = out.images;
            files.insert(0, (format!("{base}.dae"), out.dae.into_bytes()));
            app.message = Some(match rysmo_io::archive::zip(&files) {
                Ok(bytes) => {
                    let name = format!("{base}-collada.zip");
                    web::download(&name, &bytes, "application/zip");
                    format!("Downloaded {name}. Extract the DAE and textures together.")
                }
                Err(error) => format!("Cannot export COLLADA: {error}"),
            });
        }
    }
    pub fn export_dxf(app: &mut App3d) {
        let name = format!("{}.dxf", stem(app));
        web::download(&name, rysmo_io::dxf::export(app.editor.doc()).as_bytes(), "application/dxf");
        app.message = Some(format!("Downloaded {name} (3D faces and lines, metres)."));
    }
    pub fn export_stl(app: &mut App3d) {
        let name = format!("{}.stl", stem(app));
        web::download(&name, &rysmo_io::print::stl(app.editor.doc()), "model/stl");
        app.message = Some(format!("Downloaded {name} (millimetres)."));
    }
    pub fn export_3mf(app: &mut App3d) {
        let name = format!("{}.3mf", stem(app));
        app.message = Some(match rysmo_io::print::three_mf(app.editor.doc()) {
            Ok(bytes) => {
                web::download(&name, &bytes, "model/3mf");
                format!("Downloaded {name} (millimetres).")
            }
            Err(error) => format!("Cannot export 3MF: {error}"),
        });
    }
    pub fn export_glb(app: &mut App3d) {
        let name = format!("{}.glb", stem(app));
        web::download(&name, &rysmo_io::gltf::export(app.editor.doc()), "model/gltf-binary");
        app.message = Some(format!("Downloaded {name}."));
    }
}

#[cfg(target_arch = "wasm32")]
pub use imp::open_recent;
pub use imp::{export_3mf, export_collada, export_dxf, export_glb, export_obj, export_stl, open, save};

/// STL and 3MF go through the printability check first.
pub fn export_for_print(app: &mut App3d, format: crate::print_check::Format) {
    crate::print_check::begin(app, format);
}

/// Write the DAE and content-addressed images without replacing unrelated companions.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_collada(path: &Path, doc: &Document) -> Result<(), String> {
    let output = rysmo_io::collada::export(doc);
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    for (name, bytes) in &output.images {
        let target = directory.join(name);
        if target.exists() && std::fs::read(&target).map_err(|e| e.to_string())? != *bytes {
            return Err(format!("Texture {name} already exists with different contents. Choose another folder."));
        }
    }
    for (name, bytes) in output.images {
        let target = directory.join(name);
        if !target.exists() {
            rysmo_io::atomic::write(&target, &bytes).map_err(|e| e.to_string())?;
        }
    }
    rysmo_io::atomic::write(path, output.dae.as_bytes()).map_err(|e| e.to_string())
}

/// The window title: file name, and a star while there are unsaved changes.
pub fn title(path: Option<&Path>, editor: &Editor) -> String {
    let name =
        path.and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled".into());
    format!("{}{} - Rysmo", name, if editor.is_dirty() { "*" } else { "" })
}

/// Validate the image with the same decoder used by the renderer before importing it.
pub fn import_texture_bytes(app: &mut App3d, name: &str, bytes: Vec<u8>) -> Result<(), String> {
    let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "image/jpeg"
    } else {
        return Err("Choose a PNG or JPEG image.".into());
    };
    let decoded = image::load_from_memory(&bytes).map_err(|e| format!("Cannot read texture: {e}"))?;
    let (width, height) = (decoded.width(), decoded.height());
    let material_name =
        Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Texture".into());
    let out = app
        .editor
        .apply(rysmo_model::Command::AddTexturedMaterial {
            name: material_name,
            color: [1.0; 4],
            image_name: name.into(),
            mime: mime.into(),
            data: bytes,
            size: [1.0, height as f64 / width.max(1) as f64],
        })
        .map_err(|e| e.to_string())?;
    app.tools.set_paint(out.material);
    app.set_tool(rysmo_tools::ToolKind::PaintBucket);
    Ok(())
}

pub fn import_texture(app: &mut App3d) {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    crate::portable_files::begin(app, crate::portable_files::Operation::Texture);
    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    {
        let Some(path) = rfd::FileDialog::new().add_filter("Texture image", &["png", "jpg", "jpeg"]).pick_file() else {
            return;
        };
        let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Texture".into());
        let result =
            std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| import_texture_bytes(app, &name, bytes));
        app.message = Some(match result {
            Ok(()) => format!("Loaded texture {name}."),
            Err(e) => e,
        });
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = app;
        crate::web::pick_texture();
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
mod imp {
    use super::App3d;
    use crate::portable_files::{self, Operation};
    pub fn open(app: &mut App3d) {
        portable_files::begin(app, Operation::Open);
    }
    pub fn save(app: &mut App3d, save_as: bool) {
        if !save_as && let Some(path) = app.path.clone() {
            let result = rysmo_io::atomic::write(&path, super::document_text(app).as_bytes());
            match result {
                Ok(()) => {
                    app.editor.mark_saved();
                    app.message = Some("Saved model.".into());
                }
                Err(e) => app.message = Some(e.to_string()),
            }
        } else {
            portable_files::begin(app, Operation::Save);
        }
    }
    pub fn export_obj(app: &mut App3d) {
        portable_files::begin(app, Operation::Obj);
    }
    pub fn export_collada(app: &mut App3d) {
        portable_files::begin(app, Operation::Dae);
    }
    pub fn export_dxf(app: &mut App3d) {
        portable_files::begin(app, Operation::Dxf);
    }
    pub fn export_glb(app: &mut App3d) {
        portable_files::begin(app, Operation::Glb);
    }
    pub fn export_stl(app: &mut App3d) {
        portable_files::begin(app, Operation::Stl);
    }
    pub fn export_3mf(app: &mut App3d) {
        portable_files::begin(app, Operation::ThreeMf);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn open_recent(app: &mut App3d, name: &str) {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    crate::native_files::open(app, name.into());
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        app.message = Some(open_path(app, Path::new(name)).unwrap_or_else(|e| e));
    }
}

#[cfg(test)]
mod converted_document_tests {
    use super::*;
    use rysmo_math::DVec3;
    #[test]
    fn failed_open_preserves_dirty_document_selection_camera_and_history() {
        let mut app = App3d::new(Editor::new());
        app.editor
            .apply(rysmo_model::Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: None })
            .unwrap();
        app.editor.select_all();
        app.path = Some("existing.rysmo".into());
        let document = app.editor.doc().clone();
        let selection = app.editor.selection().clone();
        let camera = app.camera;
        let active = app.documents.active;
        let generation = app.document_generation;
        let revision = app.editor.revision();
        let undo = app.editor.undo_depth();
        for source in [
            "{",
            r#"{"format":"rysmo","version":999}"#,
            r#"{"format":"rysmo","version":20,"vertices":[{"id":1,"p":[0,0,0]}],"edges":[{"id":2,"v":[1,999]}]}"#,
        ] {
            assert!(open_text(&mut app, source, "invalid.rysmo").is_err());
            assert_eq!(app.editor.doc(), &document);
            assert_eq!(app.editor.selection(), &selection);
            assert_eq!(app.camera, camera);
            assert_eq!(app.documents.active, active);
            assert_eq!(app.document_generation, generation);
            assert_eq!(app.editor.revision(), revision);
            assert_eq!(app.editor.undo_depth(), undo);
            assert_eq!(app.path, Some("existing.rysmo".into()));
            assert!(app.editor.is_dirty());
        }
        assert!(app.editor.undo());
        assert_eq!(app.editor.mesh().face_count(), 0);
    }

    #[test]
    fn converted_document_is_unsaved_and_preserves_the_existing_dirty_tab() {
        let mut app = App3d::new(Editor::new());
        app.editor
            .apply(rysmo_model::Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: None })
            .unwrap();
        let original = app.editor.doc().clone();
        let previous = app.documents.active;
        let mut incoming = Document::new();
        incoming.units = rysmo_model::Units::Millimetres;
        let camera = rysmo_math::OrbitCamera { distance: 27., ..Default::default() };
        incoming.camera = Some(camera);
        import_document(&mut app, incoming, "source.skp").unwrap();
        assert!(app.path.is_none());
        assert!(app.editor.is_dirty());
        assert_eq!(app.camera, camera);
        assert_eq!(app.editor.doc().units, rysmo_model::Units::Millimetres);
        assert_ne!(app.documents.active, previous);
        crate::documents::switch(&mut app, previous);
        assert_eq!(app.editor.doc(), &original);
        assert!(app.editor.is_dirty());
    }
}

#[cfg(all(test, unix))]
mod export_tests {
    use super::*;

    #[test]
    fn export_replaces_the_previous_file_instead_of_writing_into_it() {
        let directory = std::env::temp_dir().join(format!(
            "rysmo-export-{}-{}",
            std::process::id(),
            crate::documents::generation()
        ));
        std::fs::create_dir(&directory).unwrap();
        let (path, previous) = (directory.join("model.dae"), directory.join("previous"));
        std::fs::write(&path, "previous").unwrap();
        // The second name still reads the old contents if they were never truncated.
        std::fs::hard_link(&path, &previous).unwrap();
        write_collada(&path, &Document::new()).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("COLLADA"));
        assert_eq!(std::fs::read_to_string(&previous).unwrap(), "previous");
        std::fs::remove_dir_all(directory).unwrap();
    }
}
