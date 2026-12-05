//! eframe iOS application entry.

// Exporting a fixed symbol is the only allowed unsafe attribute in this adapter.
#[cfg(target_os = "ios")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn rysmo_main() {
    let event_loop = match winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(error) => {
            eprintln!("Rysmo could not start its iOS event loop: {error}");
            return;
        }
    };
    let options = eframe::NativeOptions { renderer: eframe::Renderer::Wgpu, ..Default::default() };
    let mut app = eframe::create_native(
        "Rysmo",
        options,
        Box::new(|cc| Ok(Box::new(rysmo_eframe::App::new(cc, None, None)?))),
        &event_loop,
    );
    if let Err(error) = event_loop.run_app(&mut app) {
        eprintln!("Rysmo iOS event loop stopped: {error}");
    }
}
