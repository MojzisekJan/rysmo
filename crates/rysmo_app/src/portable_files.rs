//! App-private document workspace for native mobile previews, without desktop dialogs.
use crate::state::App3d;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
pub enum Operation {
    Open,
    Save,
    Obj,
    Glb,
    Dae,
    Dxf,
    Stl,
    ThreeMf,
    Texture,
    DataImport(crate::features::data_files::Purpose),
    DataExport(&'static str),
}
pub struct Dialog {
    operation: Operation,
    root: PathBuf,
    name: String,
    overwrite: bool,
    error: Option<String>,
    payload: Option<Vec<u8>>,
}

fn workspace_path(root: &Path, name: &str) -> Result<PathBuf, String> {
    if name.chars().any(|c| c.is_control()) {
        return Err("File names cannot contain control characters.".into());
    }
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." || name.chars().any(|c| c.is_control() || "/\\:".contains(c)) {
        return Err("Enter a file name without folders.".into());
    }
    Ok(root.join(name))
}

fn extension_matches(path: &Path, extension: &str) -> bool {
    path.extension().and_then(|value| value.to_str()).is_some_and(|value| value.eq_ignore_ascii_case(extension))
}

fn file_path(root: &Path, name: &str, extension: &str) -> Result<PathBuf, String> {
    let path = workspace_path(root, name)?;
    let path = if path.extension().is_none() { path.with_extension(extension) } else { path };
    if !extension_matches(&path, extension) {
        return Err(format!("Use the .{extension} extension."));
    }
    if path.is_symlink() {
        return Err("Symbolic links cannot be used here.".into());
    }
    Ok(path)
}

fn output_file_path(root: &Path, name: &str, extension: &str) -> Result<PathBuf, String> {
    let path = crate::features::data_files::required_extension(workspace_path(root, name)?, extension);
    if path.is_symlink() {
        return Err("Symbolic links cannot be used here.".into());
    }
    Ok(path)
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn begin(app: &mut App3d, operation: Operation) {
    #[cfg(target_os = "android")]
    let root = app.platform_data_dir.as_ref().map(|p| p.join("models"));
    #[cfg(target_os = "ios")]
    let root = std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Documents"));
    let Some(root) = root else {
        app.message = Some("The device document directory is unavailable.".into());
        return;
    };
    if let Err(e) = std::fs::create_dir_all(&root) {
        app.message = Some(e.to_string());
        return;
    }
    let name = app.path.as_ref().and_then(|p| p.file_stem()).and_then(|p| p.to_str()).unwrap_or("Untitled").to_owned();
    app.portable_files = Some(Dialog { operation, root, name, overwrite: false, error: None, payload: None });
}

impl Dialog {
    fn extension(&self) -> &'static str {
        match self.operation {
            Operation::DataExport(extension) => extension,
            Operation::Obj => "obj",
            Operation::Glb => "glb",
            Operation::Dae => "dae",
            Operation::Dxf => "dxf",
            Operation::Stl => "stl",
            Operation::ThreeMf => "3mf",
            _ => "rysmo",
        }
    }
    fn execute(&self, app: &mut App3d) -> Result<(), String> {
        if let Operation::DataImport(purpose) = self.operation {
            let extension = Path::new(&self.name)
                .extension()
                .and_then(|s| s.to_str())
                .ok_or("Choose a file with a supported extension.")?;
            if !purpose.extensions().contains(&extension.to_ascii_lowercase().as_str()) {
                return Err("Unsupported import extension.".into());
            }
            let path = file_path(&self.root, &self.name, extension)?;
            if std::fs::metadata(&path).map_err(|e| e.to_string())?.len() > 64 * 1024 * 1024 {
                return Err("Import exceeds 64 MiB.".into());
            }
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            crate::features::data_files::receive(app, purpose, self.name.clone(), bytes);
            return Ok(());
        }
        if self.operation == Operation::Texture {
            let bytes = std::fs::read(self.root.join(&self.name)).map_err(|e| e.to_string())?;
            return crate::files::import_texture_bytes(app, &self.name, bytes);
        }
        let path = if self.operation == Operation::Open {
            file_path(&self.root, &self.name, self.extension())?
        } else {
            output_file_path(&self.root, &self.name, self.extension())?
        };
        if self.operation == Operation::Open {
            return crate::files::open_path(app, &path).map(|message| app.message = Some(message));
        }
        if path.exists() && !self.overwrite {
            return Err("This file exists. Confirm Replace existing file first.".into());
        }
        match self.operation {
            Operation::DataExport(extension) => {
                rysmo_io::atomic::write(&path, self.payload.as_ref().ok_or("Export payload is missing.")?)
                    .map_err(|e| e.to_string())?;
                if extension == "ryslib" {
                    app.features.library.saved_bytes(self.payload.as_deref().ok_or("Export payload is missing.")?);
                }
            }
            Operation::Save => {
                rysmo_io::atomic::write(&path, crate::files::document_text(app).as_bytes())
                    .map_err(|e| e.to_string())?;
                app.path = Some(path.clone());
                app.editor.mark_saved();
            }
            Operation::Glb => {
                rysmo_io::atomic::write(&path, &rysmo_io::gltf::export(app.editor.doc())).map_err(|e| e.to_string())?
            }
            Operation::Dae => {
                #[cfg(not(target_arch = "wasm32"))]
                crate::files::write_collada(&path, app.editor.doc())?;
            }
            Operation::Dxf => {
                rysmo_io::atomic::write(&path, rysmo_io::dxf::export(app.editor.doc()).as_bytes())
                    .map_err(|e| e.to_string())?;
            }
            Operation::Stl => {
                rysmo_io::atomic::write(&path, &rysmo_io::print::stl(app.editor.doc())).map_err(|e| e.to_string())?;
            }
            Operation::ThreeMf => {
                let bytes = rysmo_io::print::three_mf(app.editor.doc())?;
                rysmo_io::atomic::write(&path, &bytes).map_err(|e| e.to_string())?;
            }
            Operation::Obj => {
                let mtl = path.with_extension("mtl");
                let name = mtl.file_name().unwrap().to_string_lossy();
                let out = rysmo_io::obj::export(app.editor.doc(), &name);
                // Require confirmation for all companion files, not just the OBJ.
                if !self.overwrite && (mtl.exists() || out.images.iter().any(|(name, _)| self.root.join(name).exists()))
                {
                    return Err("Export companion files exist. Confirm Replace existing file first.".into());
                }
                rysmo_io::obj::write(&path, &out).map_err(|e| e.to_string())?;
            }
            _ => unreachable!(),
        }
        app.message = Some(format!("Saved {} in device documents.", path.file_name().unwrap().to_string_lossy()));
        Ok(())
    }
}

pub fn panel(ctx: &egui::Context, app: &mut App3d) {
    let Some(mut dialog) = app.portable_files.take() else { return };
    let mut open = true;
    let mut submit = false;
    let title = match dialog.operation {
        Operation::Open => "Open model",
        Operation::Save => "Save model",
        Operation::Obj | Operation::Glb | Operation::Dae | Operation::Dxf | Operation::Stl | Operation::ThreeMf => {
            "Export model"
        }
        Operation::Texture => "Import texture",
        Operation::DataImport(_) => "Import file",
        Operation::DataExport(_) => "Export file",
    };
    let window = crate::theme::window(title)
        .id(egui::Id::unique("device-files"))
        .open(&mut open)
        .default_width(400.)
        .max_height((ctx.content_rect().height() - 100.).max(180.))
        .vscroll(true)
        .show(ctx, |ui| {
            ui.label("Device documents");
            ui.weak("This preview uses app-private files. System document picking and sharing are still pending.");
            egui::ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                let mut names: Vec<_> = std::fs::read_dir(&dialog.root)
                    .into_iter()
                    .flatten()
                    .filter_map(Result::ok)
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|name| {
                        if let Operation::DataImport(purpose) = dialog.operation {
                            purpose
                                .extensions()
                                .iter()
                                .any(|ext| name.to_ascii_lowercase().ends_with(&format!(".{ext}")))
                        } else if dialog.operation == Operation::Texture {
                            ["png", "jpg", "jpeg"].iter().any(|ext| name.to_lowercase().ends_with(&format!(".{ext}")))
                        } else {
                            extension_matches(Path::new(&name), dialog.extension())
                        }
                    })
                    .collect();
                names.sort();
                for name in names {
                    if ui
                        .add_sized(
                            egui::vec2(ui.available_width(), 32.),
                            egui::Button::new(&name).selected(dialog.name == name).truncate(),
                        )
                        .clicked()
                    {
                        dialog.name = name;
                        dialog.overwrite = false;
                    }
                }
            });
            let editing = !matches!(dialog.operation, Operation::Open | Operation::Texture | Operation::DataImport(_));
            if editing {
                if ui.add(crate::theme::singleline(&mut dialog.name).hint_text("File name")).changed() {
                    dialog.overwrite = false;
                }
                crate::widgets::checkbox(ui, &mut dialog.overwrite, "Replace existing file");
            }
            if let Some(error) = &dialog.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            if ui.button(title).clicked() {
                submit = true;
            }
        });
    if let Some(window) = window {
        let r = window.response.rect;
        app.ui_rects.push((
            rysmo_math::DVec2::new(r.min.x as f64, r.min.y as f64),
            rysmo_math::DVec2::new(r.max.x as f64, r.max.y as f64),
        ));
    }
    if submit {
        match dialog.execute(app) {
            Ok(()) => open = false,
            Err(e) => dialog.error = Some(e),
        }
    }
    if open {
        app.portable_files = Some(dialog);
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn save_data(app: &mut App3d, name: String, extension: &'static str, bytes: Vec<u8>) {
    begin(app, Operation::DataExport(extension));
    if let Some(dialog) = app.portable_files.as_mut() {
        dialog.name = name;
        dialog.payload = Some(bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_round_trip_and_overwrite_confirmation_use_device_workspace() {
        let root = std::env::temp_dir().join(format!(
            "rysmo-mobile-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let mut app = App3d::new(rysmo_model::Editor::new());
        app.editor
            .apply(rysmo_model::Command::DrawLines {
                lines: vec![[rysmo_math::DVec3::ZERO, rysmo_math::DVec3::X]],
                facing: None,
            })
            .unwrap();
        let mut dialog = Dialog {
            operation: Operation::Save,
            root: root.clone(),
            name: "Test".into(),
            overwrite: false,
            error: None,
            payload: None,
        };
        dialog.execute(&mut app).unwrap();
        let saved = app.editor.doc().clone();
        let bytes = std::fs::read(root.join("Test.rysmo")).unwrap();
        assert!(dialog.execute(&mut app).is_err());
        assert_eq!(std::fs::read(root.join("Test.rysmo")).unwrap(), bytes);
        app.editor.replace_document(rysmo_model::Document::new());
        dialog.operation = Operation::Open;
        dialog.execute(&mut app).unwrap();
        assert_eq!(app.editor.doc().root, saved.root);
        // The native writer intentionally rounds camera fields to its file precision.
        assert_eq!(rysmo_io::save(app.editor.doc()), String::from_utf8(bytes).unwrap());
        dialog.operation = Operation::Glb;
        dialog.execute(&mut app).unwrap();
        assert_eq!(&std::fs::read(root.join("Test.glb")).unwrap()[..4], b"glTF");
        dialog.operation = Operation::Dae;
        dialog.execute(&mut app).unwrap();
        assert!(std::fs::read_to_string(root.join("Test.dae")).unwrap().contains("<COLLADA"));
        dialog.operation = Operation::Dxf;
        dialog.execute(&mut app).unwrap();
        assert!(std::fs::read_to_string(root.join("Test.dxf")).unwrap().contains("LINE"));
        dialog.operation = Operation::Stl;
        dialog.execute(&mut app).unwrap();
        assert!(std::fs::read(root.join("Test.stl")).unwrap().starts_with(b"Rysmo STL"));
        // This model has lines only, and a 3MF package needs at least one face.
        dialog.operation = Operation::ThreeMf;
        assert_eq!(dialog.execute(&mut app), Err("There are no faces to export.".into()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn names_cannot_escape_the_workspace_and_extensions_are_explicit() {
        let root = Path::new("/tmp/rysmo-device-files");
        for name in ["", "..", "../model", "/model", "dir/file", "dir\\file", "x:y", "x\n"] {
            assert!(file_path(root, name, "rysmo").is_err(), "{name:?}");
        }
        assert_eq!(file_path(root, "model", "rysmo").unwrap(), root.join("model.rysmo"));
        assert_eq!(file_path(root, "model.RYSMO", "rysmo").unwrap(), root.join("model.RYSMO"));
        assert!(extension_matches(Path::new("model.RYSMO"), "rysmo"));
        assert!(extension_matches(Path::new("bundle.ZIP"), "zip"));
        assert!(!extension_matches(Path::new("model.obj"), "rysmo"));
        assert!(file_path(root, "model.obj", "rysmo").is_err());
        assert_eq!(output_file_path(root, "model.txt", "fbx").unwrap(), root.join("model.fbx"));
        assert_eq!(output_file_path(root, "bundle.ZIP", "zip").unwrap(), root.join("bundle.ZIP"));
    }

    #[test]
    fn device_workspace_exports_a_printable_box_as_a_complete_3mf_without_marking_it_saved() {
        let root = std::env::temp_dir().join(format!(
            "rysmo-mobile-print-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let mut app = App3d::new(rysmo_model::Editor::new());
        app.editor
            .apply(rysmo_model::Command::DrawRectangle {
                corner: rysmo_math::DVec3::ZERO,
                u: rysmo_math::DVec3::X * 0.02,
                v: rysmo_math::DVec3::Y * 0.01,
                facing: None,
            })
            .unwrap();
        let face = app.editor.doc().root.mesh.faces().next().unwrap().0;
        app.editor.apply(rysmo_model::Command::PushPull { face, distance: 0.005, keep_base: false }).unwrap();
        assert!(rysmo_io::print::check(app.editor.doc()).is_printable());

        let dialog = Dialog {
            operation: Operation::ThreeMf,
            root: root.clone(),
            name: "Print model".into(),
            overwrite: false,
            error: None,
            payload: None,
        };
        dialog.execute(&mut app).unwrap();
        let bytes = std::fs::read(root.join("Print model.3mf")).unwrap();
        assert_eq!(u32::from_le_bytes(bytes[..4].try_into().unwrap()), 0x04034b50);
        let archive = String::from_utf8_lossy(&bytes);
        assert!(archive.contains("[Content_Types].xml"));
        assert!(archive.contains("_rels/.rels"));
        assert!(archive.contains("3D/3dmodel.model"));
        assert!(archive.contains("<model unit=\"millimeter\""));
        assert_eq!(archive.matches("<triangle ").count(), 12);
        assert!(app.editor.is_dirty(), "exporting a print package must not mark the native document saved");
        assert_eq!(app.message.as_deref(), Some("Saved Print model.3mf in device documents."));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn prepared_model_export_saves_its_complete_zip_payload_without_marking_the_model_saved() {
        let root = std::env::temp_dir().join(format!(
            "rysmo-device-export-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let mut app = App3d::new(rysmo_model::Editor::new());
        app.editor.mark_dirty();
        let payload = b"complete-model-and-texture-archive";
        let dialog = Dialog {
            operation: Operation::DataExport("zip"),
            root: root.clone(),
            name: "model-fbx.zip".into(),
            overwrite: false,
            error: None,
            payload: Some(payload.to_vec()),
        };

        dialog.execute(&mut app).unwrap();

        assert_eq!(std::fs::read(root.join("model-fbx.zip")).unwrap(), payload);
        assert!(app.editor.is_dirty(), "an exchange archive must not mark the editable project as saved");
        assert!(app.path.is_none());
        assert_eq!(app.message.as_deref(), Some("Saved model-fbx.zip in device documents."));
        std::fs::remove_dir_all(root).unwrap();
    }
}
