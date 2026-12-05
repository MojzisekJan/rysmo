//! Renderer capabilities consumed by the shared editor UI.
/// eframe's renderer is the active viewport, so settings supported by its renderer
/// should remain available wherever the eframe renderer supports them.
pub const ADVANCED: bool = true;
/// Atmospheric scattering is supported by the eframe renderer on native targets.
pub const ATMOSPHERE: bool = !cfg!(target_arch = "wasm32");
/// Four-sample rendering is available on native wgpu targets, but not in the browser.
pub const MSAA: bool = !cfg!(target_arch = "wasm32");
