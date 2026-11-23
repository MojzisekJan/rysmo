//! Explicit geographic placement for a self-contained model export.
use crate::state::App3d;
use bevy_egui::egui;
use rysmo_io::kmz::{AltitudeMode, Placement};

#[derive(Clone, PartialEq)]
struct Stamp {
    generation: u64,
    revision: u64,
    name: String,
    placement: Placement,
}

struct Prepared {
    stamp: Stamp,
    bytes: Vec<u8>,
}

#[cfg(not(target_arch = "wasm32"))]
struct Completed {
    stamp: Stamp,
    result: Result<Vec<u8>, String>,
}

pub struct State {
    pub open: bool,
    name: String,
    placement: Placement,
    prepared: Option<Prepared>,
    error: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    pending: Option<std::sync::Mutex<std::sync::mpsc::Receiver<Completed>>>,
    #[cfg(target_arch = "wasm32")]
    pending: Option<(Stamp, crate::web_worker::Job)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            open: false,
            name: "Model".into(),
            placement: Placement::default(),
            prepared: None,
            error: None,
            pending: None,
        }
    }
}

impl State {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    fn stamp(&self, app: &App3d) -> Stamp {
        Stamp {
            generation: app.document_generation,
            revision: app.editor.content_revision(),
            name: self.name.clone(),
            placement: self.placement,
        }
    }

    fn prepare(&mut self, app: &App3d) {
        let stamp = self.stamp(app);
        self.prepared = None;
        self.error = None;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let doc = app.editor.doc().clone();
            let (tx, rx) = std::sync::mpsc::channel();
            match std::thread::Builder::new().name("kmz-export".into()).spawn(move || {
                let result = rysmo_io::kmz::export(&doc, &stamp.name, stamp.placement);
                let _ = tx.send(Completed { stamp, result });
            }) {
                Ok(_) => self.pending = Some(std::sync::Mutex::new(rx)),
                Err(error) => self.error = Some(format!("Cannot start KMZ export: {error}")),
            }
        }
        #[cfg(target_arch = "wasm32")]
        match crate::web_worker::Job::kmz(app.editor.doc(), &self.name, self.placement) {
            Ok(job) => self.pending = Some((stamp, job)),
            Err(error) => self.error = Some(error),
        }
    }

    fn poll(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if let Some((stamp, job)) = &self.pending
            && let Some(result) = job.poll_bytes()
        {
            let stamp = stamp.clone();
            self.pending = None;
            match result {
                Ok(bytes) => self.prepared = Some(Prepared { stamp, bytes }),
                Err(error) => self.error = Some(error),
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(receiver) = &self.pending {
            let completion = receiver.lock().map_err(|_| "KMZ export receiver failed.".to_owned()).and_then(
                |receiver| match receiver.try_recv() {
                    Ok(value) => Ok(Some(value)),
                    Err(std::sync::mpsc::TryRecvError::Empty) => Ok(None),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        Err("KMZ export worker stopped unexpectedly.".into())
                    }
                },
            );
            match completion {
                Ok(None) => {}
                Ok(Some(value)) => {
                    self.pending = None;
                    match value.result {
                        Ok(bytes) => self.prepared = Some(Prepared { stamp: value.stamp, bytes }),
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
    let mut state = std::mem::take(&mut app.features.kmz);
    if !state.open {
        state.pending = None;
        state.prepared = None;
        app.features.kmz = state;
        return;
    }
    state.poll();
    let stamp = state.stamp(app);
    let mut open = true;
    let mut prepare = false;
    let mut save = false;
    let response = crate::theme::window("Export KMZ")
        .open(&mut open)
        .default_width(450.)
        .resizable(true)
        .vscroll(true)
        .max_height((ctx.content_rect().height() - 100.).max(180.))
        .show(ctx, |ui| {
            ui.label("Model name");
            ui.add(crate::theme::singleline(&mut state.name).desired_width(f32::INFINITY));
            ui.separator();
            ui.label("Model origin in WGS84 coordinates");
            egui::Grid::new("kmz-placement").num_columns(2).spacing([16., 10.]).show(ui, |ui| {
                for (label, value, speed, unit) in [
                    ("Longitude", &mut state.placement.longitude, 0.0001, "°"),
                    ("Latitude", &mut state.placement.latitude, 0.0001, "°"),
                    ("Altitude", &mut state.placement.altitude, 0.1, " m"),
                    ("Heading", &mut state.placement.heading, 1., "°"),
                ] {
                    ui.label(label);
                    ui.add(egui::DragValue::new(value).speed(speed).max_decimals(8).suffix(unit));
                    ui.end_row();
                }
            });
            ui.label("Altitude mode");
            ui.radio_value(&mut state.placement.altitude_mode, AltitudeMode::RelativeToGround, "Above terrain");
            ui.radio_value(&mut state.placement.altitude_mode, AltitudeMode::Absolute, "Above sea level");
            ui.radio_value(&mut state.placement.altitude_mode, AltitudeMode::ClampToGround, "Clamp origin to terrain");
            ui.weak("Heading is clockwise from true north to the green (+Y) axis. Zero coordinates place the origin at the equator and Greenwich meridian.");
            if state.placement.altitude_mode == AltitudeMode::ClampToGround {
                ui.weak("The viewer ignores the altitude value in this mode.");
            }
            ui.separator();
            ui.label("Includes visible triangulated geometry, colours and textures in one file.");
            ui.weak("Annotations, scenes and editable component relationships are omitted. This does not geolocate or save the native project. Loose lines may not display in geographic viewers.");
            let validation = state.placement.validate();
            if let Err(error) = &validation {
                ui.colored_label(egui::Color32::LIGHT_RED, error);
            }
            if let Some(error) = &state.error {
                ui.colored_label(egui::Color32::LIGHT_RED, error);
            }
            if state.busy() {
                ui.spinner();
                ui.label("Preparing export...");
            }
            if let Some(prepared) = &state.prepared {
                if prepared.stamp == stamp {
                    ui.label(format!("{} bytes ready", prepared.bytes.len()));
                    save = ui.button("Save KMZ...").clicked();
                } else {
                    ui.weak("The model or placement changed. Prepare the export again.");
                }
            }
            prepare = ui.add_enabled(validation.is_ok() && !state.busy(), egui::Button::new("Prepare export")).clicked();
        });
    super::remember(app, &response);
    state.open = open;
    if !open {
        state.pending = None;
        state.prepared = None;
    } else {
        if prepare {
            state.prepare(app);
        }
        if save
            && let Some(prepared) = &state.prepared
            && prepared.stamp == state.stamp(app)
        {
            super::data_files::save(app, "model", "kmz", &prepared.bytes, "application/vnd.google-earth.kmz");
        }
    }
    app.features.kmz = state;
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn prepared_export_tracks_model_and_placement_without_mutating_the_document() {
        let mut app = App3d::new(rysmo_model::Editor::new());
        let original = app.editor.doc().clone();
        let mut state = State::default();
        let stamp = state.stamp(&app);
        let (tx, rx) = std::sync::mpsc::channel();
        state.pending = Some(std::sync::Mutex::new(rx));
        tx.send(Completed { stamp: stamp.clone(), result: Ok(vec![80, 75]) }).unwrap();
        state.poll();
        assert!(!state.busy());
        assert_eq!(app.editor.doc(), &original);
        assert!(!app.editor.is_dirty());
        assert_eq!(app.editor.undo_depth(), 0);
        assert!(state.prepared.as_ref().is_some_and(|value| value.stamp == stamp));
        state.placement.heading = 90.;
        assert!(state.stamp(&app) != stamp);
        state.placement.heading = 0.;
        app.document_generation += 1;
        assert!(state.stamp(&app) != stamp);
        app.document_generation -= 1;
        app.editor
            .apply(rysmo_model::Command::DrawRectangle {
                corner: rysmo_math::DVec3::ZERO,
                u: rysmo_math::DVec3::X,
                v: rysmo_math::DVec3::Y,
                facing: None,
            })
            .unwrap();
        assert!(state.stamp(&app) != stamp);
        assert_eq!(original.root.mesh.face_count(), 0);
        assert!(app.path.is_none());
    }
}
