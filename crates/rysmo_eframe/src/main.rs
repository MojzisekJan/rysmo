#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn native_options() -> eframe::NativeOptions {
    let icon = image::load_from_memory(include_bytes!("../../rysmo_app/brand/icon-64.png"))
        .expect("embedded Rysmo icon")
        .to_rgba8();
    let icon = eframe::egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() };
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_inner_size(native_window_size())
        .with_min_inner_size([640., 420.])
        .with_transparent(true)
        .with_icon(icon);
    #[cfg(target_os = "macos")]
    {
        viewport = viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            .with_titlebar_buttons_shown(true);
    }
    #[cfg(not(target_os = "macos"))]
    {
        viewport = viewport.with_decorations(false);
    }
    eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport,
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration::default().with_surface_config(
            eframe::egui_wgpu::SurfaceConfig {
                present_mode: eframe::egui_wgpu::wgpu::PresentMode::AutoNoVsync,
                desired_maximum_frame_latency: Some(1),
            },
        ),
        ..Default::default()
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn native_window_size() -> [f32; 2] {
    let screenshot =
        std::env::var_os("RYSMO_EFRAME_SCREENSHOT").is_some() || std::env::var_os("RYSMO_SCREENSHOT").is_some();
    let requested = std::env::var("RYSMO_WINDOW_SIZE").ok().and_then(|value| parse_window_size(&value));
    window_size(screenshot, requested, std::env::var_os("RYSMO_COMPACT_PREVIEW").is_some())
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn window_size(screenshot: bool, requested: Option<[f32; 2]>, compact: bool) -> [f32; 2] {
    match (screenshot, requested, compact) {
        (true, Some(size), _) => size,
        (true, None, true) => [960., 420.],
        _ => [1280., 800.],
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn parse_window_size(value: &str) -> Option<[f32; 2]> {
    let (width, height) = value.split_once('x')?;
    let (width, height) = (width.parse::<f32>().ok()?, height.parse::<f32>().ok()?);
    (width.is_finite() && height.is_finite() && width >= 320. && height >= 240.).then_some([width, height])
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn main() -> eframe::Result {
    let options = parse_options(std::env::args_os().skip(1));
    if options.mcp_stdio {
        #[cfg(not(target_os = "ios"))]
        {
            if let Err(error) = rysmo_app::host::run_mcp_stdio(options.file.as_deref().map(std::path::Path::new)) {
                eprintln!("rysmo: {error}");
                std::process::exit(1);
            }
            return Ok(());
        }
        #[cfg(target_os = "ios")]
        {
            eprintln!("rysmo: headless MCP stdio mode is unavailable on iOS");
            std::process::exit(1);
        }
    }
    let document = options.file.map(|path| {
        let document = rysmo_eframe::load_native(std::path::Path::new(&path)).unwrap_or_else(|e| {
            eprintln!("Cannot open project: {e}");
            std::process::exit(1)
        });
        (std::path::Path::new(&path).to_string_lossy().into_owned(), document)
    });
    run(document, native_options())
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
#[derive(Default)]
struct Options {
    file: Option<std::ffi::OsString>,
    mcp_stdio: bool,
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn parse_options(args: impl Iterator<Item = std::ffi::OsString>) -> Options {
    let mut options = Options::default();
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--mcp") => options.mcp_stdio = true,
            Some("--mcp-port") => {
                let _ = args.next();
            }
            _ if !arg.to_string_lossy().starts_with('-') => options.file = Some(arg),
            _ => {}
        }
    }
    options
}

#[cfg(all(test, not(any(target_arch = "wasm32", target_os = "android"))))]
mod tests {
    use super::parse_options;
    use std::ffi::OsString;

    #[test]
    fn skips_mcp_port_and_its_value_when_finding_the_project_path() {
        let args = ["--mcp-port", "47321", "model.rysmo"].map(OsString::from);
        let options = parse_options(args.into_iter());
        assert_eq!(options.file, Some(OsString::from("model.rysmo")));
        assert!(!options.mcp_stdio);
    }

    #[test]
    fn mcp_port_alone_does_not_look_like_a_project_path() {
        let args = ["--mcp-port", "0"].map(OsString::from);
        assert_eq!(parse_options(args.into_iter()).file, None);
    }

    #[test]
    fn mcp_stdio_mode_keeps_an_optional_model_path() {
        let args = ["--mcp", "model.rysmo"].map(OsString::from);
        let options = parse_options(args.into_iter());
        assert!(options.mcp_stdio);
        assert_eq!(options.file, Some(OsString::from("model.rysmo")));
    }

    #[test]
    fn window_size_parser_accepts_valid_dimensions_and_rejects_invalid_sizes() {
        assert_eq!(super::parse_window_size("1440x900"), Some([1440., 900.]));
        assert_eq!(super::parse_window_size("320x240"), Some([320., 240.]));
        assert_eq!(super::parse_window_size("100x800"), None);
        assert_eq!(super::parse_window_size("1280xNaN"), None);
        assert_eq!(super::parse_window_size("1280"), None);
    }

    #[test]
    fn window_size_matches_bevy_capture_defaults() {
        assert_eq!(super::window_size(false, Some([1440., 900.]), false), [1280., 800.]);
        assert_eq!(super::window_size(true, Some([1440., 900.]), true), [1440., 900.]);
        assert_eq!(super::window_size(true, None, true), [960., 420.]);
        assert_eq!(super::window_size(true, None, false), [1280., 800.]);
    }
}

#[cfg(target_os = "android")]
fn main() {}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn run(document: Option<(String, rysmo_model::Document)>, options: eframe::NativeOptions) -> eframe::Result {
    #[cfg(target_os = "android")]
    let platform_data_dir = options.android_app.as_ref().and_then(|app| app.internal_data_path());
    #[cfg(not(target_os = "android"))]
    let platform_data_dir = None;
    eframe::run_native(
        "Rysmo",
        options,
        Box::new(move |cc| Ok(Box::new(rysmo_eframe::App::new(cc, document, platform_data_dir.clone())?))),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {}
