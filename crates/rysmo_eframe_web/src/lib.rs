//! Web entry point for the Rysmo eframe application.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    rysmo_eframe::start();
}
