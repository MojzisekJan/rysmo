//! Native workspace recovery, written atomically on a background worker.
use std::{path::PathBuf, sync::mpsc};

use rysmo_math::OrbitCamera;
use rysmo_model::{Document, Editor};
use serde::{Deserialize, Serialize};

use crate::{autosave, recovery_cache, state::App3d};

#[derive(Clone, PartialEq)]
struct Version {
    active: u64,
    documents: Vec<(u64, u64, Option<PathBuf>, OrbitCamera, bool)>,
    library: (u64, bool),
}

#[derive(Serialize, Deserialize)]
struct StoredWorkspace {
    metadata: String,
    texts: Vec<String>,
}

struct RecoveredDocument {
    id: u64,
    name: String,
    document: Document,
    camera: OrbitCamera,
    dirty: bool,
}

struct RecoveredWorkspace {
    active: u64,
    documents: Vec<RecoveredDocument>,
    library: serde_json::Value,
}

fn read_workspace(path: &std::path::Path) -> Result<Option<RecoveredWorkspace>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Cannot read recovery data: {error}")),
    };
    let stored: StoredWorkspace =
        serde_json::from_str(&text).map_err(|error| format!("Invalid recovery data: {error}"))?;
    let metadata: serde_json::Value =
        serde_json::from_str(&stored.metadata).map_err(|error| format!("Invalid recovery workspace: {error}"))?;
    let entries = metadata["documents"].as_array().ok_or("Recovery workspace has no document list.")?;
    if entries.is_empty() {
        return Ok(None);
    }
    if entries.len() != stored.texts.len() || entries.len() > 16 {
        return Err("Recovery workspace document count is invalid.".into());
    }
    let mut documents = Vec::with_capacity(entries.len());
    for (entry, model_text) in entries.iter().zip(stored.texts) {
        let document = rysmo_io::load(&model_text).map_err(|error| format!("Cannot recover model: {error}"))?;
        let mut camera = document.camera.unwrap_or_default();
        if document.camera.is_none()
            && let Some((low, high)) = document.definition_bounds(None)
        {
            camera.frame(low, high);
        }
        documents.push(RecoveredDocument {
            id: entry["id"].as_u64().ok_or("Recovery document id is invalid.")?,
            name: entry["name"].as_str().unwrap_or("Untitled.rysmo").to_owned(),
            document,
            camera,
            dirty: entry["dirty"].as_bool().unwrap_or(false),
        });
    }
    let active = metadata["active"].as_u64().ok_or("Recovery active document is invalid.")?;
    if !documents.iter().any(|document| document.id == active) {
        return Err("Recovery active document is missing.".into());
    }
    Ok(Some(RecoveredWorkspace { active, documents, library: metadata["library"].clone() }))
}

fn write_workspace(path: &std::path::Path, snapshot: recovery_cache::Snapshot) -> Result<(), String> {
    #[derive(Serialize)]
    struct BorrowedWorkspace<'a> {
        metadata: &'a str,
        texts: Vec<&'a str>,
    }
    let stored = BorrowedWorkspace {
        metadata: &snapshot.metadata,
        texts: snapshot.texts.iter().map(|text| text.as_str()).collect(),
    };
    let bytes = serde_json::to_vec(&stored).map_err(|error| format!("Cannot encode recovery data: {error}"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("Cannot create recovery directory: {error}"))?;
    }
    rysmo_io::atomic::write(path, &bytes).map_err(|error| format!("Cannot write recovery data: {error}"))
}

fn version(app: &App3d) -> Version {
    Version {
        active: app.documents.active,
        documents: app
            .documents
            .sessions(app)
            .map(|(id, session)| {
                (
                    id,
                    autosave::DocumentVersion::for_recovery(&session.editor, session.document_generation).revision,
                    session.path.clone(),
                    session.camera,
                    session.editor.is_dirty(),
                )
            })
            .collect(),
        library: app.features.library.recovery_version(),
    }
}

#[derive(Default)]
pub(crate) struct State {
    path: Option<PathBuf>,
    startup: Option<mpsc::Receiver<Result<Option<RecoveredWorkspace>, String>>>,
    pending: Option<mpsc::Receiver<(recovery_cache::Cache, Result<(), String>)>>,
    pending_version: Option<Version>,
    written: Option<Version>,
    failed_version: Option<Version>,
    startup_generation: u64,
    cache: recovery_cache::Cache,
    timer: autosave::Timer,
    flush_requested: bool,
}

impl State {
    pub fn start(&mut self, app: &App3d, allow_restore: bool) {
        if self.path.is_some() || self.startup.is_some() {
            return;
        }
        self.startup_generation = app.document_generation;
        self.path = crate::preferences::recovery_path(app.platform_data_dir.as_deref());
        let Some(path) = self.path.clone().filter(|_| allow_restore) else { return };
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("rysmo-recovery-read".into())
            .spawn(move || {
                let result = read_workspace(&path);
                let _ = sender.send(result);
            })
            .ok();
        self.startup = Some(receiver);
    }

    pub fn tick(&mut self, app: &mut App3d, time: f64) {
        self.poll_startup(app);
        self.poll_write(app, time);
        let Some(path) = self.path.clone() else { return };
        if self.pending.is_some() {
            return;
        }
        if !app.autosave_settings.enabled {
            if let Err(error) = std::fs::remove_file(&path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                app.message = Some(format!("Cannot remove disabled recovery data: {error}"));
            }
            self.written = None;
            self.flush_requested = false;
            return;
        }
        if app.welcome && app.path.is_none() && !app.features.library.modified {
            self.flush_requested = false;
            return;
        }
        let current = version(app);
        let changed = self.written.as_ref() != Some(&current);
        if !changed {
            self.timer.due(time, false, current.active, app.autosave_settings);
            return;
        }
        let force = self.written.as_ref().is_some_and(|previous| {
            previous.active != current.active
                || previous.documents.len() != current.documents.len()
                || previous.documents.iter().zip(&current.documents).any(|(old, new)| old.4 && !new.4)
        });
        let due = self.timer.due(time, true, current.active, app.autosave_settings);
        if !due && !force && !self.flush_requested {
            return;
        }
        self.flush_requested = false;
        if !self.begin_write(app, path, &current, "rysmo-recovery-write") {
            self.timer.retry(time);
            app.message = Some("Could not start the local recovery worker.".into());
        }
    }

    /// Ask for a snapshot at a host lifecycle boundary, ahead of the timer.
    #[cfg(any(test, target_os = "android"))]
    pub fn request_flush(&mut self) {
        self.flush_requested = true;
    }

    pub fn needs_poll(&self) -> bool {
        self.startup.is_some() || self.pending.is_some()
    }

    pub fn enabled(&self, app: &App3d) -> bool {
        self.path.is_some() && app.autosave_settings.enabled
    }

    pub fn flush_for_close(&mut self, app: &mut App3d, time: f64) -> bool {
        let Some(path) = self.path.clone() else {
            return true;
        };
        if self.startup.is_some() || self.pending.is_some() {
            return false;
        }
        if !app.autosave_settings.enabled {
            if let Err(error) = std::fs::remove_file(path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                app.message = Some(format!("Cannot remove disabled recovery data: {error}"));
            }
            return true;
        }
        let current = version(app);
        if self.written.as_ref() == Some(&current) || self.failed_version.as_ref() == Some(&current) {
            return true;
        }
        let Some(path) = self.path.clone() else { return true };
        if self.begin_write(app, path, &current, "rysmo-recovery-close") {
            false
        } else {
            self.failed_version = Some(current);
            self.timer.retry(time);
            true
        }
    }

    fn poll_startup(&mut self, app: &mut App3d) {
        let Some(receiver) = &self.startup else { return };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("The recovery reader stopped unexpectedly.".into()),
        };
        self.startup = None;
        match result {
            Ok(Some(mut workspace))
                if app.autosave_settings.enabled && app.accepts_recovery(self.startup_generation) =>
            {
                let Some(active_index) = workspace.documents.iter().position(|doc| doc.id == workspace.active) else {
                    app.message = Some("Cannot recover the active document.".into());
                    return;
                };
                let active = workspace.documents.remove(active_index);
                app.editor.replace_document(active.document);
                app.camera = active.camera;
                app.path = (active.name != "Untitled.rysmo").then(|| active.name.into());
                if active.dirty {
                    app.editor.mark_dirty();
                }
                app.welcome = false;
                for recovered in workspace.documents {
                    let mut session = App3d::new(Editor::with_document(recovered.document));
                    session.camera = recovered.camera;
                    session.path = (recovered.name != "Untitled.rysmo").then(|| recovered.name.into());
                    if recovered.dirty {
                        session.editor.mark_dirty();
                    }
                    if !crate::documents::insert_recovered(app, session) {
                        app.message = Some("Some recovered tabs exceeded the open-document limit.".into());
                        break;
                    }
                }
                if let Err(error) = crate::features::library::restore(&mut app.features.library, workspace.library) {
                    app.message =
                        Some(format!("Models recovered, but the component library could not be restored: {error}"));
                } else {
                    app.message = Some("Restored the workspace from local recovery.".into());
                }
                self.written = Some(version(app));
            }
            Ok(Some(_)) => {}
            Ok(None) => {}
            Err(error) => app.message = Some(error),
        }
    }

    fn poll_write(&mut self, app: &mut App3d, time: f64) {
        let Some(receiver) = &self.pending else { return };
        let (cache, result) = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                self.cache = recovery_cache::Cache::default();
                self.failed_version = self.pending_version.take();
                self.timer.retry(time);
                app.message = Some("The recovery writer stopped unexpectedly.".into());
                return;
            }
        };
        self.pending = None;
        match result {
            Ok(()) => {
                self.cache = cache;
                self.written = self.pending_version.take();
                self.failed_version = None;
            }
            Err(error) => {
                self.cache = cache;
                self.failed_version = self.pending_version.take();
                self.timer.retry(time);
                app.message = Some(error);
            }
        }
    }

    fn begin_write(&mut self, app: &App3d, path: PathBuf, version: &Version, name: &str) -> bool {
        let input = recovery_cache::Cache::native_input(app);
        let mut cache = std::mem::take(&mut self.cache);
        let (sender, receiver) = mpsc::channel();
        let worker_path = path.clone();
        if std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let snapshot = cache.snapshot_native_input(input);
                let result = write_workspace(&worker_path, snapshot);
                let _ = sender.send((cache, result));
            })
            .is_err()
        {
            self.cache = recovery_cache::Cache::default();
            return false;
        }
        self.pending = Some(receiver);
        self.pending_version = Some(version.clone());
        self.failed_version = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rysmo_math::DVec3;
    use rysmo_model::Command;

    fn app() -> App3d {
        let mut app = App3d::new(Editor::new());
        app.welcome = false;
        app
    }

    fn draw(app: &mut App3d, direction: DVec3) {
        app.editor.apply(Command::DrawLines { lines: vec![[DVec3::ZERO, direction]], facing: None }).unwrap();
    }

    fn temporary_directory() -> PathBuf {
        let path = std::env::temp_dir().join(format!("rysmo-native-recovery-{}", crate::documents::generation()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn recovery_file_round_trips_active_and_background_documents() {
        let directory = temporary_directory();
        let path = directory.join("recovery.json");
        let mut app = app();
        app.path = Some("active.rysmo".into());
        draw(&mut app, DVec3::X);
        let mut background = App3d::new(Editor::new());
        background.path = Some("background.rysmo".into());
        draw(&mut background, DVec3::Y);
        assert!(app.documents.insert_background(background));

        let snapshot = recovery_cache::Cache::default().snapshot_for_native(&app);
        write_workspace(&path, snapshot).unwrap();
        let recovered = read_workspace(&path).unwrap().unwrap();
        assert_eq!(recovered.documents.len(), 2);
        assert_eq!(recovered.documents.iter().find(|doc| doc.id == recovered.active).unwrap().name, "active.rysmo");
        assert!(recovered.documents.iter().all(|doc| doc.dirty));
        assert_eq!(recovered.documents.iter().map(|doc| doc.document.root.mesh.edge_count()).sum::<usize>(), 2);
        assert!(recovered.library.is_object());

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn explicitly_discarded_edits_are_not_written_into_native_recovery() {
        let directory = temporary_directory();
        let path = directory.join("recovery.json");
        let mut app = app();
        draw(&mut app, DVec3::X);
        app.documents.discard_for_close(app.editor.revision());
        let snapshot = recovery_cache::Cache::default().snapshot_for_native(&app);
        write_workspace(&path, snapshot).unwrap();
        assert!(read_workspace(&path).unwrap().is_none());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn recovered_workspace_is_ignored_after_a_user_opens_another_model() {
        let directory = temporary_directory();
        let path = directory.join("recovery.json");
        let mut original = app();
        draw(&mut original, DVec3::X);
        write_workspace(&path, recovery_cache::Cache::default().snapshot_for_native(&original)).unwrap();

        let mut current = app();
        current.path = Some("chosen.rysmo".into());
        draw(&mut current, DVec3::Y);
        let startup_generation = current.document_generation;
        let mut recovery = State { path: Some(path.clone()), startup_generation, ..State::default() };
        let (sender, receiver) = mpsc::channel();
        sender.send(read_workspace(&path)).unwrap();
        recovery.startup = Some(receiver);
        recovery.poll_startup(&mut current);

        assert_eq!(current.path.as_deref(), Some(std::path::Path::new("chosen.rysmo")));
        assert_eq!(current.editor.mesh().edge_count(), 1);
        assert!(current.documents.single());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn startup_installs_recovered_background_tabs_and_keeps_the_saved_active_tab() {
        let directory = temporary_directory();
        let path = directory.join("recovery.json");
        let mut original = app();
        original.path = Some("active.rysmo".into());
        draw(&mut original, DVec3::X);
        let mut background = App3d::new(Editor::new());
        background.path = Some("background.rysmo".into());
        draw(&mut background, DVec3::Y);
        assert!(original.documents.insert_background(background));
        write_workspace(&path, recovery_cache::Cache::default().snapshot_for_native(&original)).unwrap();

        let mut current = app();
        current.platform_data_dir = Some(directory.clone());
        let mut recovery =
            State { path: Some(path.clone()), startup_generation: current.document_generation, ..State::default() };
        let (sender, receiver) = mpsc::channel();
        sender.send(read_workspace(&path)).unwrap();
        recovery.startup = Some(receiver);
        recovery.poll_startup(&mut current);

        assert_eq!(current.path.as_deref(), Some(std::path::Path::new("active.rysmo")));
        assert_eq!(current.documents.sessions(&current).count(), 2);
        let background_id = current
            .documents
            .sessions(&current)
            .find_map(|(id, session)| {
                (session.path.as_deref() == Some(std::path::Path::new("background.rysmo"))).then_some(id)
            })
            .unwrap();
        crate::documents::switch(&mut current, background_id);
        assert_eq!(current.path.as_deref(), Some(std::path::Path::new("background.rysmo")));
        assert_eq!(current.editor.mesh().edge_count(), 1);

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn timed_recovery_write_is_restored_on_the_next_native_start() {
        let directory = temporary_directory();
        let mut original = app();
        original.platform_data_dir = Some(directory.clone());
        original.autosave_settings.minutes = 1;
        original.path = Some("work.rysmo".into());
        draw(&mut original, DVec3::X);
        let mut first = State::default();
        first.start(&original, true);
        first.tick(&mut original, 0.);
        first.tick(&mut original, 60.);
        pump_recovery_worker(&mut first, &mut original, 60.);
        let path = crate::preferences::recovery_path(Some(&directory)).unwrap();
        assert!(path.is_file(), "the autosave worker did not write the recovery workspace");

        let mut restored = app();
        restored.platform_data_dir = Some(directory.clone());
        let mut second = State::default();
        second.start(&restored, true);
        pump_recovery_worker(&mut second, &mut restored, 0.);
        assert_eq!(restored.path.as_deref(), Some(std::path::Path::new("work.rysmo")));
        assert_eq!(restored.editor.mesh().edge_count(), 1);
        assert!(restored.editor.is_dirty());

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn lifecycle_flush_bypasses_the_configured_recovery_interval() {
        let directory = temporary_directory();
        let mut original = app();
        original.platform_data_dir = Some(directory.clone());
        original.path = Some("lifecycle-recovery.rysmo".into());
        draw(&mut original, DVec3::X);

        let mut recovery = State::default();
        recovery.start(&original, false);
        recovery.tick(&mut original, 0.);
        recovery.request_flush();
        recovery.tick(&mut original, 1.);
        pump_recovery_worker(&mut recovery, &mut original, 1.);

        let path = crate::preferences::recovery_path(Some(&directory)).unwrap();
        let workspace = read_workspace(&path).unwrap().unwrap();
        assert_eq!(workspace.documents[0].document.root.mesh.edge_count(), 1);
        assert!(workspace.documents[0].dirty);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn lifecycle_flush_requested_during_a_write_captures_newer_edits() {
        let directory = temporary_directory();
        let mut original = app();
        original.platform_data_dir = Some(directory.clone());
        original.path = Some("lifecycle-race.rysmo".into());
        draw(&mut original, DVec3::X);

        let mut recovery = State::default();
        recovery.start(&original, false);
        recovery.tick(&mut original, 0.);
        recovery.tick(&mut original, 60.);
        assert!(recovery.needs_poll(), "the interval write should still be pending");

        draw(&mut original, DVec3::Y);
        recovery.request_flush();
        pump_recovery_worker(&mut recovery, &mut original, 60.);

        let path = crate::preferences::recovery_path(Some(&directory)).unwrap();
        let workspace = read_workspace(&path).unwrap().unwrap();
        assert_eq!(workspace.documents[0].document.root.mesh.edge_count(), 2);
        assert!(workspace.documents[0].dirty);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn native_close_waits_for_the_latest_workspace_snapshot() {
        let directory = temporary_directory();
        let mut app = app();
        app.platform_data_dir = Some(directory.clone());
        draw(&mut app, DVec3::X);
        let mut recovery = State { path: crate::preferences::recovery_path(Some(&directory)), ..State::default() };
        assert!(!recovery.flush_for_close(&mut app, 0.));
        pump_recovery_worker(&mut recovery, &mut app, 0.);
        assert!(recovery.flush_for_close(&mut app, 1.));
        assert!(recovery.path.as_ref().unwrap().is_file());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn disabling_native_recovery_removes_an_existing_snapshot() {
        let directory = temporary_directory();
        let mut app = app();
        app.platform_data_dir = Some(directory.clone());
        app.autosave_settings.enabled = false;
        let path = crate::preferences::recovery_path(Some(&directory)).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"stale recovery").unwrap();
        let mut recovery = State::default();
        recovery.start(&app, false);
        recovery.tick(&mut app, 0.);
        assert!(!path.exists());
        std::fs::remove_dir_all(directory).unwrap();
    }

    fn pump_recovery_worker(recovery: &mut State, app: &mut App3d, time: f64) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while recovery.needs_poll() {
            assert!(std::time::Instant::now() < deadline, "native recovery worker did not finish");
            recovery.tick(app, time);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}
