//! Native workspace recovery, written atomically on a background worker.
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

use rysmo_math::OrbitCamera;
use rysmo_model::{Document, Editor};
use serde::{Deserialize, Serialize};

use crate::{autosave, recovery_cache, state::App3d};

#[derive(Clone, PartialEq)]
struct Version {
    active: u64,
    documents: Vec<(u64, u64, Option<PathBuf>, OrbitCamera, bool)>,
    library: Option<(u64, bool)>,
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
    /// Models in the file that could not be read.
    errors: Vec<String>,
}

fn read_workspace(path: &Path) -> Result<Option<RecoveredWorkspace>, String> {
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
    let mut errors = Vec::new();
    for (entry, model_text) in entries.iter().zip(stored.texts) {
        let document = match rysmo_io::load(&model_text) {
            Ok(document) => document,
            // One damaged model must not take the others with it.
            Err(error) => {
                errors.push(format!("Cannot recover model: {error}"));
                continue;
            }
        };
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
    let Some(first) = documents.first() else { return Err(errors.swap_remove(0)) };
    let mut active = metadata["active"].as_u64().ok_or("Recovery active document is invalid.")?;
    if !documents.iter().any(|document| document.id == active) {
        if errors.is_empty() {
            return Err("Recovery active document is missing.".into());
        }
        active = first.id;
    }
    Ok(Some(RecoveredWorkspace { active, documents, library: metadata["library"].clone(), errors }))
}

/// Keep recovery data that could not be restored completely, because the next
/// snapshot replaces the recovery file.
fn set_aside(path: &Path) -> Option<PathBuf> {
    let seconds = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).ok()?.as_secs();
    let stem = path.file_stem()?.to_string_lossy();
    let kept = (0..100)
        .map(|n| path.with_file_name(format!("{stem}-unreadable-{}.json", seconds + n)))
        .find(|candidate| !candidate.exists())?;
    std::fs::copy(path, &kept).ok()?;
    Some(kept)
}

fn kept_message(message: &str, kept: Option<PathBuf>) -> String {
    match kept {
        Some(kept) => format!("{message} The recovery data was kept as {}.", kept.display()),
        None => message.to_owned(),
    }
}

/// One running application's recovery file. The lock ends with the process, so a
/// file whose lock is free belongs to a session that is no longer running.
struct Slot {
    path: PathBuf,
    _lock: Option<std::fs::File>,
}

const MAX_SLOTS: usize = 16;

enum Claim {
    Free(Slot),
    InUse,
    Unsupported,
}

fn claim(path: PathBuf) -> Claim {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path.with_extension("lock"));
    let Ok(lock) = lock else { return Claim::Unsupported };
    match lock.try_lock() {
        Ok(()) => Claim::Free(Slot { path, _lock: Some(lock) }),
        Err(std::fs::TryLockError::WouldBlock) => Claim::InUse,
        Err(std::fs::TryLockError::Error(_)) => Claim::Unsupported,
    }
}

/// The first free recovery file, and the files left behind by other sessions.
fn claim_slots(base: PathBuf) -> (Option<Slot>, Vec<Slot>) {
    let mut own = None;
    let mut left = Vec::new();
    for n in 1..=MAX_SLOTS {
        let path = if n == 1 { base.clone() } else { base.with_file_name(format!("recovery-{n}.json")) };
        if own.is_some() && !path.exists() {
            continue;
        }
        match claim(path) {
            Claim::Free(slot) if own.is_none() => own = Some(slot),
            Claim::Free(slot) => left.push(slot),
            Claim::InUse => {}
            // Without file locks there is no way to tell sessions apart.
            Claim::Unsupported => return (own.or(Some(Slot { path: base, _lock: None })), left),
        }
    }
    (own, left)
}

struct Startup {
    own: Option<RecoveredWorkspace>,
    /// One entry per file, empty when it could not be read.
    left: Vec<Option<RecoveredWorkspace>>,
    errors: Vec<String>,
}

fn read_startup(own: &Path, left: &[PathBuf]) -> Startup {
    let mut errors = Vec::new();
    let mut read = |path: &Path| match read_workspace(path) {
        Ok(workspace) => {
            if let Some(error) = workspace.as_ref().and_then(|workspace| workspace.errors.first()) {
                errors.push(kept_message(error, set_aside(path)));
            }
            workspace
        }
        Err(error) => {
            errors.push(kept_message(&error, set_aside(path)));
            None
        }
    };
    let own = read(own);
    let left = left.iter().map(|path| read(path)).collect();
    Startup { own, left, errors }
}

fn write_workspace(path: &Path, snapshot: recovery_cache::Snapshot) -> Result<(), String> {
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
        // Match the snapshot, which leaves out what the user chose not to save.
        documents: app
            .documents
            .sessions(app)
            .filter(|(id, session)| !app.documents.discarded_for_recovery(*id, session.editor.revision()))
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
        library: Some(app.features.library.recovery_version())
            .filter(|version| !app.unsaved.collection_discarded(*version)),
    }
}

/// The empty model an application closed at its Welcome page leaves behind.
fn blank(workspace: &RecoveredWorkspace) -> bool {
    let [only] = workspace.documents.as_slice() else { return false };
    let document = &only.document;
    if only.dirty || only.name != "Untitled.rysmo" || document.root.mesh.vertices().next().is_some() {
        return false;
    }
    let mut empty = Document::new();
    empty.camera = document.camera;
    // A loaded document can differ from a new one in values the file does not keep.
    rysmo_io::save(document) == rysmo_io::save(&empty)
}

fn recovered_path(name: String) -> Option<PathBuf> {
    (name != "Untitled.rysmo").then(|| name.into())
}

fn restore_library(app: &mut App3d, value: serde_json::Value, kept: &Path, errors: &mut Vec<String>) {
    let library = &mut app.features.library;
    if value["modified"].as_bool().unwrap_or(false) && library.recovery_version() != (0, false) {
        errors.push(kept_message("Another component library is already open.", set_aside(kept)));
    } else if let Err(error) = crate::features::library::restore(library, value) {
        errors.push(kept_message(&format!("The component library could not be restored: {error}"), set_aside(kept)));
    }
}

#[derive(Default)]
pub(crate) struct State {
    slot: Option<Slot>,
    /// Files of sessions that ended without a clean close. They are deleted once
    /// this session has written their contents into its own file.
    left: Vec<Slot>,
    allow_restore: bool,
    startup: Option<mpsc::Receiver<Startup>>,
    pending: Option<mpsc::Receiver<(recovery_cache::Cache, Result<(), String>)>>,
    pending_version: Option<Version>,
    written: Option<Version>,
    failed_version: Option<Version>,
    startup_generation: u64,
    cache: recovery_cache::Cache,
    timer: autosave::Timer,
    flush_requested: bool,
    disabled: bool,
}

impl State {
    /// Without `allow_restore` the previous workspace is not reopened, but its
    /// unsaved models still appear as background tabs.
    pub fn start(&mut self, app: &App3d, allow_restore: bool) {
        if self.slot.is_some() || self.startup.is_some() {
            return;
        }
        self.startup_generation = app.document_generation;
        self.allow_restore = allow_restore;
        let Some(base) = crate::preferences::recovery_path(app.platform_data_dir.as_deref()) else { return };
        (self.slot, self.left) = claim_slots(base);
        let Some(own) = self.slot.as_ref().map(|slot| slot.path.clone()) else { return };
        if !app.autosave_settings.enabled || (self.left.is_empty() && !own.exists()) {
            return;
        }
        let left: Vec<_> = self.left.iter().map(|slot| slot.path.clone()).collect();
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("rysmo-recovery-read".into())
            .spawn(move || {
                let _ = sender.send(read_startup(&own, &left));
            })
            .ok();
        self.startup = Some(receiver);
    }

    pub fn tick(&mut self, app: &mut App3d, time: f64) {
        self.poll_startup(app);
        self.poll_write(app, time);
        // The earlier workspace must be read before this session can replace it.
        if self.startup.is_some() || self.pending.is_some() {
            return;
        }
        let Some(path) = self.path() else { return };
        if !app.autosave_settings.enabled {
            if !std::mem::replace(&mut self.disabled, true) {
                self.remove_files(app);
            }
            self.written = None;
            self.flush_requested = false;
            self.timer.due(time, false, 0, app.autosave_settings);
            return;
        }
        self.disabled = false;
        let nothing_open = app.welcome
            && !app.features.library.modified
            && app.documents.sessions(app).all(|(_, session)| session.path.is_none() && !session.editor.is_dirty());
        if nothing_open {
            self.flush_requested = false;
            self.timer.due(time, false, 0, app.autosave_settings);
            return;
        }
        let current = version(app);
        let changed = self.written.as_ref() != Some(&current);
        // The snapshot covers every tab, so switching tabs does not restart the interval.
        if !changed {
            self.timer.due(time, false, 0, app.autosave_settings);
            return;
        }
        // A failed snapshot waits for the timer instead of starting again at once.
        let force = self.failed_version.as_ref() != Some(&current)
            && self.written.as_ref().is_some_and(|previous| {
                previous.active != current.active
                    || previous.documents.len() != current.documents.len()
                    || previous.documents.iter().zip(&current.documents).any(|(old, new)| old.4 && !new.4)
            });
        let due = self.timer.due(time, true, 0, app.autosave_settings);
        if !due && !force && !self.flush_requested {
            return;
        }
        self.flush_requested = false;
        if !self.begin_write(app, path, &current, "rysmo-recovery-write") {
            self.timer.retry(time);
            app.message = Some("Could not start the local recovery worker.".into());
        }
    }

    fn path(&self) -> Option<PathBuf> {
        self.slot.as_ref().map(|slot| slot.path.clone())
    }

    fn remove_files(&mut self, app: &mut App3d) {
        for slot in self.slot.iter().chain(&self.left) {
            if let Err(error) = std::fs::remove_file(&slot.path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                app.message = Some(format!("Cannot remove disabled recovery data: {error}"));
            }
        }
        self.left.clear();
    }

    /// Ask for a snapshot at a host lifecycle boundary, ahead of the timer.
    #[cfg(any(test, target_os = "android"))]
    pub fn request_flush(&mut self) {
        self.flush_requested = true;
    }

    pub fn needs_poll(&self) -> bool {
        self.startup.is_some() || self.pending.is_some()
    }

    /// Seconds until the timer needs a tick although no input arrives.
    pub fn wake_after(&self, time: f64) -> Option<f64> {
        if self.slot.is_none() || self.needs_poll() { None } else { self.timer.wake_after(time) }
    }

    pub fn enabled(&self, app: &App3d) -> bool {
        self.slot.is_some() && app.autosave_settings.enabled
    }

    pub fn flush_for_close(&mut self, app: &mut App3d, time: f64) -> bool {
        let Some(path) = self.path() else {
            return true;
        };
        if self.startup.is_some() || self.pending.is_some() {
            return false;
        }
        if !app.autosave_settings.enabled {
            self.remove_files(app);
            return true;
        }
        let current = version(app);
        if self.written.as_ref() == Some(&current) || self.failed_version.as_ref() == Some(&current) {
            return true;
        }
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
        let Startup { own, left, mut errors } = match receiver.try_recv() {
            Ok(startup) => startup,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                let kept = self.slot.iter().chain(&self.left).filter(|slot| slot.path.exists());
                let message = "The recovery reader stopped unexpectedly.";
                let errors = kept.map(|slot| kept_message(message, set_aside(&slot.path))).collect();
                Startup { own: None, left: Vec::new(), errors }
            }
        };
        self.startup = None;
        if !app.autosave_settings.enabled {
            return;
        }
        let Some(own_path) = self.path() else { return };
        // The caller's document stays in front when one was opened in the meantime.
        let restore = self.allow_restore && app.accepts_recovery(self.startup_generation);
        let mut documents = Vec::new();
        let mut active = None;
        let mut complete = false;
        if let Some(own) = own {
            let blank = blank(&own);
            complete = restore && !blank;
            if complete || blank || own.library["modified"].as_bool().unwrap_or(false) {
                restore_library(app, own.library, &own_path, &mut errors);
            }
            if complete {
                active = Some(own.active);
            }
            documents.extend(own.documents.into_iter().filter(|document| complete || document.dirty));
        }
        for (workspace, slot) in left.into_iter().zip(&self.left) {
            let Some(workspace) = workspace else { continue };
            if workspace.library["modified"].as_bool().unwrap_or(false) {
                restore_library(app, workspace.library, &slot.path, &mut errors);
            }
            documents.extend(workspace.documents.into_iter().filter(|document| document.dirty));
        }
        let count = documents.len();
        if restore && !documents.is_empty() {
            let index = documents.iter().position(|document| Some(document.id) == active).unwrap_or(0);
            let first = documents.remove(index);
            app.editor.replace_document(first.document);
            app.camera = first.camera;
            app.path = recovered_path(first.name);
            if first.dirty {
                app.editor.mark_dirty();
            }
            app.welcome = false;
        }
        for recovered in documents {
            let mut session = App3d::new(Editor::with_document(recovered.document));
            session.camera = recovered.camera;
            session.path = recovered_path(recovered.name);
            if recovered.dirty {
                session.editor.mark_dirty();
            }
            if !app.documents.insert_background(session) {
                let kept: Vec<_> = std::iter::once(&own_path)
                    .chain(self.left.iter().map(|slot| &slot.path))
                    .filter_map(|path| set_aside(path))
                    .map(|path| path.display().to_string())
                    .collect();
                errors.push(format!(
                    "Some recovered tabs exceeded the open-document limit. The recovery data was kept as {}.",
                    kept.join(", ")
                ));
                break;
            }
        }
        if complete && self.left.is_empty() && errors.is_empty() {
            self.written = Some(version(app));
        }
        let restored = if complete {
            Some("Restored the workspace from local recovery.")
        } else if count > 0 {
            Some("Recovered unsaved models from an earlier session. They are open in tabs.")
        } else {
            None
        };
        if let Some(restored) = restored {
            errors.insert(0, restored.into());
        }
        if !errors.is_empty() {
            app.message = Some(errors.join(" "));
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
                for slot in self.left.drain(..) {
                    let _ = std::fs::remove_file(&slot.path);
                }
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

    /// Recovery that has already claimed `path` and reads it as at startup.
    fn starting(app: &App3d, path: &Path, allow_restore: bool) -> State {
        let Claim::Free(slot) = claim(path.to_path_buf()) else { panic!("recovery file is in use") };
        let (sender, receiver) = mpsc::channel();
        sender.send(read_startup(path, &[])).unwrap();
        State {
            slot: Some(slot),
            startup: Some(receiver),
            startup_generation: app.document_generation,
            allow_restore,
            ..State::default()
        }
    }

    fn started(directory: &Path, allow_restore: bool) -> (State, App3d) {
        let mut app = App3d::new(Editor::new());
        app.platform_data_dir = Some(directory.to_path_buf());
        app.welcome = true;
        let mut state = State::default();
        state.start(&app, allow_restore);
        pump_recovery_worker(&mut state, &mut app, 0.);
        (state, app)
    }

    /// A session that wrote its unsaved line and then stopped without closing.
    fn crashed(directory: &Path, name: &str) {
        let (mut state, mut app) = started(directory, false);
        app.welcome = false;
        app.path = Some(name.into());
        draw(&mut app, DVec3::X);
        state.request_flush();
        state.tick(&mut app, 0.);
        pump_recovery_worker(&mut state, &mut app, 0.);
    }

    fn unsaved_paths(app: &App3d) -> Vec<String> {
        app.documents
            .sessions(app)
            .filter(|(_, session)| session.editor.is_dirty())
            .map(|(_, session)| session.path.as_ref().unwrap().display().to_string())
            .collect()
    }

    fn close(state: &mut State, app: &mut App3d) {
        while !state.flush_for_close(app, 0.) {
            state.tick(app, 0.);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    fn temporary_directory() -> PathBuf {
        let (process, number) = (std::process::id(), crate::documents::generation());
        let path = std::env::temp_dir().join(format!("rysmo-native-recovery-{process}-{number}"));
        std::fs::create_dir(&path).unwrap();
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
    fn unsaved_models_become_background_tabs_after_a_user_opens_another_model() {
        let directory = temporary_directory();
        let path = directory.join("recovery.json");
        let mut original = app();
        original.path = Some("unsaved.rysmo".into());
        draw(&mut original, DVec3::X);
        let mut saved = App3d::new(Editor::new());
        saved.path = Some("saved.rysmo".into());
        assert!(original.documents.insert_background(saved));
        write_workspace(&path, recovery_cache::Cache::default().snapshot_for_native(&original)).unwrap();

        let mut current = app();
        let mut recovery = starting(&current, &path, true);
        current.path = Some("chosen.rysmo".into());
        draw(&mut current, DVec3::Y);
        current.editor.mark_saved();
        recovery.poll_startup(&mut current);

        assert_eq!(current.path.as_deref(), Some(Path::new("chosen.rysmo")));
        assert_eq!(current.editor.mesh().edge_count(), 1);
        assert_eq!(unsaved_paths(&current), ["unsaved.rysmo"]);
        assert_eq!(current.documents.sessions(&current).count(), 2);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn starting_with_a_file_keeps_the_unsaved_models_of_a_crashed_session() {
        let directory = temporary_directory();
        crashed(&directory, "unsaved.rysmo");
        let (mut state, mut app) = started(&directory, false);
        assert_eq!(unsaved_paths(&app), ["unsaved.rysmo"]);
        assert!(app.path.is_none());
        // The next clean start must still find them.
        close(&mut state, &mut app);
        drop(state);
        assert_eq!(unsaved_paths(&started(&directory, true).1), ["unsaved.rysmo"]);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn running_sessions_do_not_share_a_recovery_file() {
        let directory = temporary_directory();
        crashed(&directory, "first.rysmo");
        let (mut first, mut first_app) = started(&directory, true);
        assert_eq!(unsaved_paths(&first_app), ["first.rysmo"]);
        let (mut second, mut second_app) = started(&directory, true);
        assert!(unsaved_paths(&second_app).is_empty());
        second_app.welcome = false;
        second_app.path = Some("second.rysmo".into());
        draw(&mut second_app, DVec3::Y);
        close(&mut second, &mut second_app);
        draw(&mut first_app, DVec3::Y);
        close(&mut first, &mut first_app);
        drop((first, second));

        // Both ended without saving, so one new session gets the work of both.
        let (mut state, mut app) = started(&directory, true);
        assert_eq!(app.path.as_deref(), Some(Path::new("first.rysmo")));
        assert_eq!(unsaved_paths(&app), ["first.rysmo", "second.rysmo"]);
        close(&mut state, &mut app);
        assert!(!directory.join("rysmo/recovery-2.json").exists());
        drop(state);
        assert_eq!(unsaved_paths(&started(&directory, true).1).len(), 2);
        std::fs::remove_dir_all(directory).unwrap();
    }

    fn kept_files(directory: &Path) -> usize {
        std::fs::read_dir(directory)
            .unwrap()
            .filter(|entry| entry.as_ref().unwrap().file_name().to_string_lossy().contains("unreadable"))
            .count()
    }

    #[test]
    fn unreadable_recovery_data_is_kept_and_reported() {
        let directory = temporary_directory();
        let path = directory.join("recovery.json");
        std::fs::write(&path, "{ damaged").unwrap();
        let mut current = app();
        let mut recovery = starting(&current, &path, true);
        recovery.poll_startup(&mut current);
        assert!(current.message.as_ref().unwrap().contains("recovery-unreadable-"), "{:?}", current.message);
        assert_eq!(kept_files(&directory), 1);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn recovery_data_is_kept_when_the_reader_stops() {
        let directory = temporary_directory();
        let path = directory.join("recovery.json");
        let mut current = app();
        let mut recovery = starting(&current, &path, true);
        std::fs::write(&path, "unread").unwrap();
        recovery.startup = Some(mpsc::channel().1);
        recovery.poll_startup(&mut current);
        assert!(current.message.as_ref().unwrap().contains("recovery-unreadable-"), "{:?}", current.message);
        assert_eq!(kept_files(&directory), 1);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn one_damaged_model_does_not_prevent_recovery_of_the_others() {
        let directory = temporary_directory();
        let path = directory.join("recovery.json");
        let mut original = app();
        original.path = Some("damaged.rysmo".into());
        draw(&mut original, DVec3::X);
        let mut background = App3d::new(Editor::new());
        background.path = Some("good.rysmo".into());
        draw(&mut background, DVec3::Y);
        assert!(original.documents.insert_background(background));
        let mut snapshot = recovery_cache::Cache::default().snapshot_for_native(&original);
        snapshot.texts[0] = std::sync::Arc::new("damaged".into());
        write_workspace(&path, snapshot).unwrap();

        let mut current = app();
        let mut recovery = starting(&current, &path, true);
        recovery.poll_startup(&mut current);
        assert_eq!(unsaved_paths(&current), ["good.rysmo"]);
        assert_eq!(kept_files(&directory), 1);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn edits_discarded_at_close_do_not_return_from_an_earlier_autosave() {
        let directory = temporary_directory();
        crashed(&directory, "discarded.rysmo");
        let (mut state, mut app) = started(&directory, true);
        assert!(app.editor.is_dirty());
        app.documents.discard_for_close(app.editor.revision());
        close(&mut state, &mut app);
        drop(state);
        assert!(unsaved_paths(&started(&directory, true).1).is_empty());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn unsaved_work_is_written_while_the_welcome_page_is_shown() {
        let directory = temporary_directory();
        let (mut state, mut app) = started(&directory, true);
        draw(&mut app, DVec3::X);
        app.welcome = true;
        state.tick(&mut app, 0.);
        state.tick(&mut app, 60.);
        assert!(state.pending.is_some());
        pump_recovery_worker(&mut state, &mut app, 60.);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn closing_at_the_welcome_page_shows_it_again_on_the_next_start() {
        let directory = temporary_directory();
        let (mut state, mut app) = started(&directory, true);
        assert!(app.welcome);
        close(&mut state, &mut app);
        drop(state);
        assert!(started(&directory, true).1.welcome);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn switching_tabs_does_not_postpone_the_first_snapshot() {
        let directory = temporary_directory();
        let (mut state, mut app) = started(&directory, true);
        app.welcome = false;
        draw(&mut app, DVec3::X);
        let first = app.documents.active;
        assert!(crate::documents::create(&mut app));
        state.tick(&mut app, 0.);
        crate::documents::switch(&mut app, first);
        state.tick(&mut app, 40.);
        state.tick(&mut app, 60.);
        assert!(state.pending.is_some());
        pump_recovery_worker(&mut state, &mut app, 60.);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn an_idle_editor_wakes_for_the_pending_snapshot_only() {
        let directory = temporary_directory();
        let (mut state, mut app) = started(&directory, true);
        app.welcome = false;
        app.path = Some("idle.rysmo".into());
        draw(&mut app, DVec3::X);
        state.tick(&mut app, 10.);
        assert_eq!(state.wake_after(30.), Some(40.));
        state.tick(&mut app, 70.);
        pump_recovery_worker(&mut state, &mut app, 70.);
        state.tick(&mut app, 71.);
        assert_eq!(state.wake_after(71.), None);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_failed_forced_snapshot_waits_before_the_next_attempt() {
        let directory = temporary_directory();
        let (mut state, mut app) = started(&directory, true);
        app.welcome = false;
        draw(&mut app, DVec3::X);
        state.written = Some(version(&app));
        assert!(crate::documents::create(&mut app));
        // A directory in place of the file makes every write fail.
        std::fs::create_dir_all(state.path().unwrap()).unwrap();
        state.tick(&mut app, 0.);
        pump_recovery_worker(&mut state, &mut app, 0.);
        assert!(state.failed_version.is_some());
        state.tick(&mut app, 1.);
        assert!(state.pending.is_none());
        assert_eq!(state.wake_after(1.), Some(4.));
        state.tick(&mut app, 5.);
        assert!(state.pending.is_some());
        pump_recovery_worker(&mut state, &mut app, 5.);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn recovered_background_tabs_leave_shared_services_with_the_active_document() {
        let directory = temporary_directory();
        crashed(&directory, "unsaved.rysmo");
        let mut app = App3d::new(Editor::new());
        app.platform_data_dir = Some(directory.clone());
        app.features.library.open = true;
        let mut state = State::default();
        state.start(&app, false);
        pump_recovery_worker(&mut state, &mut app, 0.);
        assert_eq!(unsaved_paths(&app), ["unsaved.rysmo"]);
        assert!(app.features.library.open);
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
        let mut recovery = starting(&current, &path, true);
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
        drop(first);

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
    fn nothing_is_written_before_the_earlier_workspace_has_been_read() {
        let directory = temporary_directory();
        let path = directory.join("recovery.json");
        let mut app = app();
        draw(&mut app, DVec3::X);
        let mut recovery = starting(&app, &path, true);
        let (_reader, unfinished) = mpsc::channel();
        recovery.startup = Some(unfinished);
        recovery.request_flush();
        recovery.tick(&mut app, 0.);
        assert!(recovery.pending.is_none());
        assert!(!recovery.flush_for_close(&mut app, 0.));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn native_close_waits_for_the_latest_workspace_snapshot() {
        let directory = temporary_directory();
        let mut app = app();
        app.platform_data_dir = Some(directory.clone());
        draw(&mut app, DVec3::X);
        let mut recovery = State::default();
        recovery.start(&app, false);
        assert!(!recovery.flush_for_close(&mut app, 0.));
        pump_recovery_worker(&mut recovery, &mut app, 0.);
        assert!(recovery.flush_for_close(&mut app, 1.));
        assert!(recovery.path().unwrap().is_file());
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
        // Removal happens once, not on every frame.
        std::fs::write(&path, b"another").unwrap();
        recovery.tick(&mut app, 1.);
        assert!(path.exists());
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
