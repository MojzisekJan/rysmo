//! Runtime services shared by the native and browser eframe hosts.
use crate::EditorApp;

/// Start opening a native `.rysmo` file through the same asynchronous path used
/// by the desktop UI. Exposed for hosts that need to supply a chosen path.
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub fn open_native_path(app: &mut EditorApp, path: impl Into<std::path::PathBuf>) {
    crate::native_files::open(app, path.into());
}

/// Save to a chosen native `.rysmo` path through the desktop file worker.
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub fn save_native_path(app: &mut EditorApp, path: impl Into<std::path::PathBuf>) {
    crate::native_files::save(app, path.into());
}

#[derive(Default)]
pub struct Runtime {
    #[cfg(target_arch = "wasm32")]
    browser: crate::web::BrowserRuntime,
    #[cfg(all(feature = "live-mcp", not(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))))]
    mcp: Option<crate::live_mcp::LiveMcp>,
    #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
    recovery: crate::native_recovery::State,
}
impl Runtime {
    pub fn tick(&mut self, app: &mut EditorApp, time: f64) {
        #[cfg(target_arch = "wasm32")]
        self.browser.tick(app, time);
        #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
        self.recovery.tick(app, time);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = time;
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let _ = app;
        #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
        crate::native_files::poll_app(app);
        #[cfg(all(feature = "live-mcp", not(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))))]
        if let Some(mcp) = &mut self.mcp {
            crate::live_mcp::poll(app, mcp);
        }
        #[cfg(target_os = "macos")]
        crate::features::data_files::poll_picker_app(app);
    }
    /// Keep polling jobs in inactive tabs as well as the visible document.
    pub fn needs_poll(&self, app: &EditorApp) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = app;
            true
        }
        #[cfg(target_os = "ios")]
        {
            let _ = app;
            false
        }
        #[cfg(target_os = "android")]
        {
            let _ = app;
            self.recovery.needs_poll()
        }
        #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
        {
            let files_busy = app.documents.sessions(app).any(|(_, session)| session.native_files.busy());
            #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
            let recovery_busy = self.recovery.needs_poll();
            #[cfg(any(target_arch = "wasm32", target_os = "ios"))]
            let recovery_busy = false;
            #[cfg(target_os = "macos")]
            {
                files_busy
                    || recovery_busy
                    || app.features.data_picker.is_some()
                    || app.features.data_pick_request.is_some()
            }
            #[cfg(not(target_os = "macos"))]
            {
                files_busy || recovery_busy
            }
        }
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
    pub fn start_recovery(&mut self, app: &EditorApp, allow_restore: bool) {
        self.recovery.start(app, allow_restore);
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
    pub fn recovery_heartbeat(&self, app: &EditorApp) -> bool {
        self.recovery.enabled(app)
    }
    /// Seconds until recovery must be written although no input arrives.
    #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
    pub fn recovery_wake_after(&self, time: f64) -> Option<f64> {
        self.recovery.wake_after(time)
    }
    #[cfg(target_os = "android")]
    pub fn request_recovery_flush(&mut self) {
        self.recovery.request_flush();
    }
    pub fn request_close(&mut self, app: &mut EditorApp) {
        crate::unsaved::request(app, crate::unsaved::Action::Close);
    }
    pub fn close_ready(&mut self, app: &mut EditorApp) -> bool {
        #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
        {
            crate::unsaved::ready_to_close(app) && self.recovery.flush_for_close(app, 0.)
        }
        #[cfg(not(all(not(any(target_arch = "wasm32", target_os = "ios")))))]
        {
            crate::unsaved::ready_to_close(app)
        }
    }
    pub fn flush(&mut self, app: &mut EditorApp) {
        crate::preferences::flush(app);
    }

    #[cfg(all(feature = "live-mcp", not(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))))]
    pub fn start_mcp(
        &mut self,
        app: &mut EditorApp,
        port: u16,
        wake: impl Fn() + Send + 'static,
    ) -> std::io::Result<crate::live_mcp::McpInfo> {
        let (info, service) = crate::live_mcp::listen(port, wake)?;
        app.mcp = Some((info.port, info.token.clone()));
        app.show_mcp = true;
        app.message = Some(format!("MCP server on 127.0.0.1:{}. The token is under Window > MCP server.", info.port));
        self.mcp = Some(service);
        Ok(info)
    }

    #[cfg(all(feature = "live-mcp", not(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))))]
    pub fn requested_mcp_port() -> Option<u16> {
        let mut args = std::env::args().skip(1);
        let mut port = None;
        while let Some(arg) = args.next() {
            if arg == "--mcp-port" {
                port = args.next().and_then(|value| value.parse().ok());
            }
        }
        port.or_else(|| std::env::var("RYSMO_MCP_PORT").ok().and_then(|value| value.parse().ok()))
    }

    pub fn has_live_requests(&self) -> bool {
        #[cfg(all(feature = "live-mcp", not(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))))]
        {
            return self.mcp.is_some();
        }
        #[allow(unreachable_code)]
        false
    }
}

/// Run the shared headless MCP editor on stdio, optionally opening a document first.
#[cfg(all(feature = "live-mcp", not(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))))]
pub fn run_mcp_stdio(path: Option<&std::path::Path>) -> Result<(), String> {
    let mut session = rysmo_mcp::Session::new();
    if let Some(path) = path {
        let text = std::fs::read_to_string(path).map_err(|error| format!("cannot open {}: {error}", path.display()))?;
        let document = rysmo_io::load(&text).map_err(|error| format!("cannot open {}: {error}", path.display()))?;
        session.editor.replace_document(document);
        session.path = Some(path.to_path_buf());
    }
    rysmo_mcp::run_stdio(session).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rysmo_math::DVec3;
    use rysmo_model::Command;

    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    fn pump_files(runtime: &mut Runtime, app: &mut EditorApp) {
        // Full-workspace tests can contend for disk bandwidth with recovery and
        // archive workers. The production UI keeps polling until the worker ends.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while runtime.needs_poll(app) {
            assert!(std::time::Instant::now() < deadline, "host file operation did not finish");
            runtime.tick(app, 0.);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        runtime.tick(app, 0.);
    }

    #[test]
    fn edits_after_a_clean_close_decision_reopen_the_guard() {
        let mut runtime = Runtime::default();
        let mut app = EditorApp::new(rysmo_model::Editor::new());
        runtime.request_close(&mut app);
        assert!(runtime.close_ready(&mut app));
        app.editor.mark_dirty();
        assert!(!runtime.close_ready(&mut app));
        assert!(app.unsaved.active());
        assert!(!app.unsaved.close_ready);
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    #[test]
    fn native_host_runtime_completes_open_and_save_jobs() {
        let directory = std::env::temp_dir().join(format!(
            "rysmo-eframe-file-host-{}-{}",
            std::process::id(),
            crate::documents::generation()
        ));
        std::fs::create_dir(&directory).unwrap();
        let source_path = directory.join("source.rysmo");
        let saved_path = directory.join("saved.rysmo");
        let mut source = EditorApp::new(rysmo_model::Editor::new());
        source.editor.apply(Command::DrawLines { lines: vec![[DVec3::ZERO, DVec3::X]], facing: None }).unwrap();
        std::fs::write(&source_path, rysmo_io::save(source.editor.doc())).unwrap();

        let mut runtime = Runtime::default();
        let mut app = EditorApp::new(rysmo_model::Editor::new());
        open_native_path(&mut app, source_path.clone());
        assert!(runtime.needs_poll(&app));
        pump_files(&mut runtime, &mut app);
        assert_eq!(app.path, Some(source_path));
        assert_eq!(app.editor.mesh().edge_count(), 1);
        assert!(!app.editor.is_dirty());

        app.editor.apply(Command::DrawLines { lines: vec![[DVec3::ZERO, DVec3::Y]], facing: None }).unwrap();
        save_native_path(&mut app, saved_path.clone());
        assert!(runtime.needs_poll(&app));
        pump_files(&mut runtime, &mut app);
        assert_eq!(app.path, Some(saved_path.clone()));
        assert!(!app.editor.is_dirty());
        let saved = rysmo_io::load(&std::fs::read_to_string(&saved_path).unwrap()).unwrap();
        assert_eq!(saved.root.mesh.edge_count(), 2);

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    #[test]
    fn native_runtime_autosaves_flushes_before_close_and_restores_on_restart() {
        let directory = std::env::temp_dir().join(format!(
            "rysmo-eframe-runtime-recovery-{}-{}",
            std::process::id(),
            crate::documents::generation()
        ));
        std::fs::create_dir(&directory).unwrap();
        let recovery_path = crate::preferences::recovery_path(Some(&directory)).unwrap();

        let mut app = EditorApp::new(rysmo_model::Editor::new());
        app.platform_data_dir = Some(directory.clone());
        app.welcome = false;
        app.path = Some("runtime-recovery.rysmo".into());
        app.autosave_settings.minutes = 1;
        app.editor.apply(Command::DrawLines { lines: vec![[DVec3::ZERO, DVec3::X]], facing: None }).unwrap();

        let mut runtime = Runtime::default();
        runtime.start_recovery(&app, false);
        runtime.tick(&mut app, 0.);
        runtime.tick(&mut app, 60.);
        pump_recovery(&mut runtime, &mut app, 60.);
        assert!(recovery_path.is_file());

        // A clean close must replace the dirty autosave with the latest saved state
        // and must wait until the worker has finished its atomic write.
        app.editor.mark_saved();
        runtime.request_close(&mut app);
        assert!(!runtime.close_ready(&mut app));
        pump_recovery(&mut runtime, &mut app, 61.);
        assert!(runtime.close_ready(&mut app));
        drop(runtime);

        let mut reopened = EditorApp::new(rysmo_model::Editor::new());
        reopened.platform_data_dir = Some(directory.clone());
        reopened.welcome = true;
        let mut next_runtime = Runtime::default();
        next_runtime.start_recovery(&reopened, true);
        pump_recovery(&mut next_runtime, &mut reopened, 0.);
        assert_eq!(reopened.path.as_deref(), Some(std::path::Path::new("runtime-recovery.rysmo")));
        assert_eq!(reopened.editor.mesh().edge_count(), 1);
        assert!(!reopened.editor.is_dirty());

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    fn pump_recovery(runtime: &mut Runtime, app: &mut EditorApp, time: f64) {
        // Recovery serializes the whole workspace on a background worker; under the
        // parallel app suite this can take longer than the small fixture does alone.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while runtime.needs_poll(app) {
            assert!(std::time::Instant::now() < deadline, "native recovery worker did not finish");
            runtime.tick(app, time);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        runtime.tick(app, time);
    }
}
