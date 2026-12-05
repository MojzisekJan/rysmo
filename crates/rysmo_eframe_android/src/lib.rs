#[cfg(target_os = "android")]
// android-activity resolves this symbol when NativeActivity starts the Rust library.
#[unsafe(no_mangle)]
pub fn android_main(android_app: winit::platform::android::activity::AndroidApp) {
    let platform_data_dir = android_app.internal_data_path();
    let icon = image_icon();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1000., 640.]).with_icon(icon),
        android_app: Some(android_app),
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        "Rysmo",
        options,
        Box::new(move |cc| Ok(Box::new(rysmo_eframe::App::new(cc, None, platform_data_dir.clone())?))),
    ) {
        eprintln!("Rysmo failed to start: {error}");
    }
}

#[cfg(target_os = "android")]
fn image_icon() -> eframe::egui::IconData {
    let icon = image::load_from_memory(include_bytes!("../../rysmo_app/brand/icon-64.png"))
        .expect("embedded Rysmo icon")
        .to_rgba8();
    eframe::egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() }
}
