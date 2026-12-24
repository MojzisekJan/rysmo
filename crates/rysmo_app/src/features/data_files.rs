//! User-selected binary files without changing the current model's Save handle.
use crate::state::App3d;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Model,
    Collection,
    Photo,
    NormalMap(rysmo_model::MaterialId),
    Environment,
}
impl Purpose {
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Model => &["skp", "obj", "glb", "dxf", "rysmo"],
            Self::Collection => &["ryslib"],
            Self::Photo | Self::NormalMap(_) => &["png", "jpg", "jpeg"],
            Self::Environment => &["hdr", "png", "jpg", "jpeg"],
        }
    }
}
pub fn receive(app: &mut App3d, purpose: Purpose, name: String, bytes: Vec<u8>) {
    match purpose {
        Purpose::Photo => {
            let result = (|| -> Result<(), String> {
                let format = image::guess_format(&bytes).map_err(|e| e.to_string())?;
                if !matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
                    return Err("Choose a PNG or JPEG photograph.".into());
                }
                let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format)
                    .into_dimensions()
                    .map_err(|e| e.to_string())?;
                if w == 0 || h == 0 || w as u64 * h as u64 > 16_777_216 {
                    return Err("Photographs are limited to 16 million pixels.".into());
                }
                app.editor
                    .apply(rysmo_model::Command::ImportPhoto {
                        name,
                        mime: if format == image::ImageFormat::Png { "image/png" } else { "image/jpeg" }.into(),
                        data: bytes,
                        size: [w, h],
                    })
                    .map_err(|e| e.to_string())?;
                app.features.photo.open = true;
                Ok(())
            })();
            if let Err(error) = result {
                app.message = Some(error);
            }
        }
        Purpose::NormalMap(material) => {
            let result = (|| -> Result<(), String> {
                let format = image::guess_format(&bytes).map_err(|e| e.to_string())?;
                if !matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
                    return Err("Choose a PNG or JPEG normal map.".into());
                }
                let reader = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format);
                let (width, height) = reader.into_dimensions().map_err(|e| e.to_string())?;
                if width == 0 || height == 0 || width as u64 * height as u64 > 16_777_216 {
                    return Err("Normal maps are limited to 16 million pixels.".into());
                }
                app.editor
                    .apply(rysmo_model::Command::AddNormalMap {
                        material,
                        name,
                        mime: if format == image::ImageFormat::Png { "image/png" } else { "image/jpeg" }.into(),
                        data: bytes,
                    })
                    .map_err(|e| e.to_string())?;
                Ok(())
            })();
            if let Err(error) = result {
                app.message = Some(error);
            }
        }
        Purpose::Environment => {
            let result = (|| -> Result<(), String> {
                let format = image::guess_format(&bytes).map_err(|e| e.to_string())?;
                let mime = match format {
                    image::ImageFormat::Hdr => "image/vnd.radiance",
                    image::ImageFormat::Png => "image/png",
                    image::ImageFormat::Jpeg => "image/jpeg",
                    _ => return Err("Choose a Radiance HDR, PNG or JPEG panorama.".into()),
                };
                let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format)
                    .into_dimensions()
                    .map_err(|e| e.to_string())?;
                if width < 8 || height < 4 || width as u64 * height as u64 > 33_554_432 {
                    return Err("Panoramas are limited to 32 million pixels.".into());
                }
                app.editor
                    .apply(rysmo_model::Command::SetEnvironment { name, mime: mime.into(), data: bytes })
                    .map_err(|e| e.to_string())?;
                Ok(())
            })();
            if let Err(error) = result {
                app.message = Some(error);
            }
        }
        Purpose::Model => app.features.import = Some(super::imports::Draft::new(name, bytes)),
        Purpose::Collection => match super::library::load(&bytes) {
            Ok(state) => match super::library::merge(app, state) {
                Ok(()) => app.message = Some(format!("Merged component collection {name}.")),
                Err(error) => app.message = Some(error),
            },
            Err(error) => app.message = Some(error),
        },
    }
}
pub fn pick(app: &mut App3d, purpose: Purpose) {
    #[cfg(target_arch = "wasm32")]
    crate::web::pick_data(
        purpose,
        crate::autosave::DocumentVersion { generation: app.document_generation, revision: app.editor.revision() },
    );
    #[cfg(target_os = "macos")]
    if app.features.data_picker.is_none() {
        app.features.data_pick_request = Some(purpose);
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios", target_os = "macos")))]
    if let Some(path) = rfd::FileDialog::new().add_filter("Import", purpose.extensions()).pick_file() {
        receive_path(app, purpose, &path);
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    crate::portable_files::begin(app, crate::portable_files::Operation::DataImport(purpose));
}
#[cfg(target_os = "macos")]
pub type DataPicker =
    std::sync::Mutex<std::pin::Pin<Box<dyn std::future::Future<Output = Option<rfd::FileHandle>> + Send>>>;

#[cfg(target_os = "macos")]
pub(crate) fn poll_picker_app(app: &mut App3d) {
    if let Some(purpose) = app.features.data_pick_request.take() {
        let dialog = rfd::AsyncFileDialog::new().add_filter("Import", purpose.extensions());
        app.features.data_picker = Some((purpose, std::sync::Mutex::new(Box::pin(dialog.pick_file()))));
    }
    let Some((purpose, picker)) = &mut app.features.data_picker else { return };
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    if let std::task::Poll::Ready(file) =
        picker.get_mut().expect("picker is only accessed mutably").as_mut().poll(&mut context)
    {
        let purpose = *purpose;
        app.features.data_picker = None;
        if let Some(file) = file {
            receive_path(app, purpose, file.path());
        }
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
fn receive_path(app: &mut App3d, purpose: Purpose, path: &std::path::Path) {
    let result = std::fs::metadata(path).map_err(|e| e.to_string()).and_then(|metadata| {
        if metadata.len() > 64 * 1024 * 1024 {
            return Err("File exceeds the 64 MiB limit.".into());
        }
        std::fs::read(path).map_err(|e| e.to_string())
    });
    match result {
        Ok(bytes) => receive(app, purpose, path.file_name().unwrap_or_default().to_string_lossy().into_owned(), bytes),
        Err(error) => app.message = Some(error),
    }
}

pub fn safe_name(name: &str) -> String {
    let value: String = name.chars().filter(|c| !c.is_control() && !"/\\:".contains(*c)).take(120).collect();
    let value = value.trim().trim_matches('.');
    if value.is_empty() { "asset".into() } else { value.into() }
}

pub(crate) fn required_extension(mut path: std::path::PathBuf, extension: &str) -> std::path::PathBuf {
    let matches_extension =
        |value: &std::ffi::OsStr| value.to_str().is_some_and(|value| value.eq_ignore_ascii_case(extension));

    if !path.extension().is_some_and(matches_extension) {
        path.set_extension(extension);
    }

    // Some native dialogs append the selected filter extension even when the
    // returned filename already has it (for example `model.rysmo.rysmo`).
    while path.extension().is_some_and(matches_extension)
        && path
            .file_stem()
            .map(std::path::Path::new)
            .and_then(std::path::Path::extension)
            .is_some_and(matches_extension)
    {
        let file_name = path.file_stem().unwrap_or_default().to_os_string();
        path.set_file_name(file_name);
    }

    path
}

/// Ask where to save. The system dialog confirms replacing only the name it
/// returned, so ask again when the corrected extension names another existing file.
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub(crate) fn save_target(name: &str, filter: &str, extension: &str) -> Option<std::path::PathBuf> {
    confirmed_target(extension, |previous| {
        let mut dialog = rfd::FileDialog::new().add_filter(filter, &[extension]).set_file_name(name);
        if let Some(previous) = previous {
            if let Some(directory) = previous.parent() {
                dialog = dialog.set_directory(directory);
            }
            if let Some(name) = previous.file_name() {
                dialog = dialog.set_file_name(name.to_string_lossy());
            }
        }
        dialog.save_file()
    })
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
fn confirmed_target(
    extension: &str,
    mut ask: impl FnMut(Option<&std::path::Path>) -> Option<std::path::PathBuf>,
) -> Option<std::path::PathBuf> {
    let mut offered = None;
    loop {
        let selected = ask(offered.as_deref())?;
        let target = required_extension(selected.clone(), extension);
        if target == selected || offered.as_ref() == Some(&target) || !target.exists() {
            return Some(target);
        }
        offered = Some(target);
    }
}

pub fn save(app: &mut App3d, name: &str, extension: &'static str, bytes: &[u8], mime: &str) -> bool {
    let name = format!("{}.{extension}", safe_name(name));
    #[cfg(target_arch = "wasm32")]
    {
        crate::web::download(&name, bytes, mime);
        app.message = Some(format!("Downloaded {name}."));
        true
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    {
        let _ = mime;
        let Some(path) = save_target(&name, extension, extension) else { return false };
        match rysmo_io::atomic::write(&path, bytes) {
            Ok(()) => {
                app.message = Some(format!("Saved {}.", path.display()));
                true
            }
            Err(error) => {
                app.message = Some(error.to_string());
                false
            }
        }
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = mime;
        crate::portable_files::save_data(app, name, extension, bytes.to_vec());
        false
    }
}

#[cfg(test)]
mod tests {
    use super::required_extension;
    use std::path::PathBuf;

    #[test]
    fn export_dialog_paths_always_use_the_selected_extension() {
        for (selected, extension, expected) in [
            ("model", "skp", "model.skp"),
            ("model.txt", "kmz", "model.kmz"),
            ("model.FBX", "fbx", "model.FBX"),
            ("scene.3ds", "zip", "scene.zip"),
            ("bundle.", "zip", "bundle.zip"),
        ] {
            assert_eq!(required_extension(PathBuf::from(selected), extension), PathBuf::from(expected));
        }
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    #[test]
    fn corrected_extension_never_replaces_a_file_the_dialog_did_not_confirm() {
        let directory = std::env::temp_dir().join(format!(
            "rysmo-save-target-{}-{}",
            std::process::id(),
            crate::documents::generation()
        ));
        std::fs::create_dir(&directory).unwrap();
        let existing = directory.join("house.rysmo");
        std::fs::write(&existing, "model").unwrap();
        let mut offers = Vec::new();
        let mut answers = vec![directory.join("house"), directory.join("cottage")].into_iter();
        let chosen = super::confirmed_target("rysmo", |offered| {
            offers.push(offered.map(std::path::Path::to_path_buf));
            answers.next()
        });
        assert_eq!(offers, [None, Some(existing.clone())]);
        assert_eq!(chosen, Some(directory.join("cottage.rysmo")));
        // The second dialog showed this exact name, even if it appended the extension again.
        let mut answers = vec![directory.join("house"), directory.join("house.rysmo.rysmo")].into_iter();
        assert_eq!(super::confirmed_target("rysmo", |_| answers.next()), Some(existing));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn native_dialog_duplicate_filter_suffix_is_collapsed_once() {
        for (selected, extension, expected) in [
            ("model.rysmo.rysmo", "rysmo", "model.rysmo"),
            ("model.RYSMO.rysmo", "rysmo", "model.RYSMO"),
            ("model.rysmo.txt", "rysmo", "model.rysmo"),
            ("scene.dae.dae", "dae", "scene.dae"),
            ("model.txt.rysmo", "rysmo", "model.txt.rysmo"),
        ] {
            assert_eq!(required_extension(PathBuf::from(selected), extension), PathBuf::from(expected));
        }
    }
}
