//! Editor workflows built on the headless model and I/O codecs.
pub mod component_data;
pub mod data_files;
pub mod drawing;
pub mod hatches;
pub mod imports;
pub mod kmz;
pub mod library;
pub mod model_export;
pub mod parametric;
pub mod photo;
pub mod procedures;
pub mod report;
pub mod sheets;
pub mod skp;

#[derive(Default)]
pub struct State {
    #[cfg(target_os = "macos")]
    pub data_pick_request: Option<data_files::Purpose>,
    #[cfg(target_os = "macos")]
    pub data_picker: Option<(data_files::Purpose, data_files::DataPicker)>,
    pub import: Option<imports::Draft>,
    pub library: library::State,
    pub parametric: parametric::State,
    pub drawing: drawing::State,
    pub photo: photo::State,
    pub report: report::State,
    pub component_data: component_data::State,
    pub hatches: hatches::State,
    pub procedures: procedures::State,
    pub sheets: sheets::State,
    pub skp: skp::State,
    pub kmz: kmz::State,
    pub model_export: model_export::State,
}
pub fn panels(ctx: &bevy_egui::egui::Context, app: &mut crate::state::App3d) {
    imports::panel(ctx, app);
    library::panel(ctx, app);
    parametric::panel(ctx, app);
    drawing::panel(ctx, app);
    photo::panel(ctx, app);
    report::panel(ctx, app);
    component_data::panel(ctx, app);
    hatches::refresh(app);
    procedures::panel(ctx, app);
    sheets::panel(ctx, app);
    skp::panel(ctx, app);
    kmz::panel(ctx, app);
    model_export::panel(ctx, app);
}
pub fn remember<R>(app: &mut crate::state::App3d, response: &Option<bevy_egui::egui::InnerResponse<Option<R>>>) {
    if let Some(response) = response {
        let r = response.response.rect;
        app.ui_rects.push((
            rysmo_math::DVec2::new(r.min.x as f64, r.min.y as f64),
            rysmo_math::DVec2::new(r.max.x as f64, r.max.y as f64),
        ));
    }
}
