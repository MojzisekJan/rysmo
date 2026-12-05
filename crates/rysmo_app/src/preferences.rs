//! Application preferences live outside the model and its undo history.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub show_welcome: bool,
    pub sleep_renderer: bool,
    pub vsync: bool,
    pub remember_layout: bool,
    pub tool_panel: bool,
    pub touch: bool,
    pub orbit_sensitivity: f64,
    pub zoom_sensitivity: f64,
    pub reverse_zoom: bool,
    pub screen_reader: bool,
    pub recovery_enabled: bool,
    pub recovery_minutes: u32,
    pub shift_middle_orbits: bool,
    pub inspector: bool,
    pub inspector_tab: usize,
    pub panels: [bool; 5],
    pub windows: BTreeMap<String, [f32; 4]>,
    pub recent: Vec<String>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            show_welcome: true,
            sleep_renderer: true,
            vsync: false,
            remember_layout: true,
            tool_panel: true,
            touch: false,
            orbit_sensitivity: 1.,
            zoom_sensitivity: 1.,
            reverse_zoom: false,
            screen_reader: false,
            recovery_enabled: true,
            recovery_minutes: 1,
            shift_middle_orbits: false,
            inspector: false,
            inspector_tab: 1,
            panels: [false; 5],
            windows: BTreeMap::new(),
            recent: Vec::new(),
        }
    }
}
impl Preferences {
    fn normalize(&mut self) {
        for n in [&mut self.orbit_sensitivity, &mut self.zoom_sensitivity] {
            *n = if n.is_finite() { n.clamp(0.25, 3.) } else { 1. };
        }
        self.inspector_tab = self.inspector_tab.min(1);
        self.recovery_minutes = self.recovery_minutes.clamp(1, 120);
        self.recent.truncate(8);
        self.windows.retain(|_, r| r.iter().all(|v| v.is_finite()) && r[2] >= 80. && r[3] >= 40.);
    }
    pub fn load() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let text = read(path().as_deref());
        #[cfg(target_arch = "wasm32")]
        let text = read();
        Self::parse(text)
    }
    /// Load preferences from an explicit app-private directory supplied by the host.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_from_data_dir(directory: &std::path::Path) -> Self {
        Self::parse(read(Some(&directory.join("rysmo/preferences.json"))))
    }
    fn parse(text: Option<String>) -> Self {
        let mut value: Self = text.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        value.normalize();
        value
    }
    #[cfg(any(not(target_arch = "wasm32"), test))]
    pub fn remember(&mut self, name: &str) {
        self.recent.retain(|n| n != name);
        self.recent.insert(0, name.into());
        self.recent.truncate(8);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn path() -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("RYSMO_PREFERENCES_PATH") {
        return Some(p.into());
    }
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|p| std::path::PathBuf::from(p).join("Library/Application Support"));
    #[cfg(target_os = "android")]
    let base = std::env::var_os("HOME").map(std::path::PathBuf::from);
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "android")))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| std::path::PathBuf::from(p).join(".config")));
    base.map(|p| p.join("rysmo/preferences.json"))
}

/// Private local recovery storage alongside the host's Rysmo preferences.
#[cfg(all(not(target_arch = "wasm32"), not(target_os = "ios")))]
pub(crate) fn recovery_path(directory: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    if let Some(directory) = directory {
        return Some(directory.join("rysmo/recovery.json"));
    }
    path().map(|preferences| preferences.with_file_name("recovery.json"))
}
#[cfg(not(target_arch = "wasm32"))]
fn read(path: Option<&std::path::Path>) -> Option<String> {
    std::fs::read_to_string(path?).ok()
}
#[cfg(not(target_arch = "wasm32"))]
fn write_to(path: &std::path::Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&temporary, text).map_err(|e| e.to_string())?;
    std::fs::rename(temporary, path).map_err(|e| e.to_string())
}
#[cfg(not(target_arch = "wasm32"))]
fn write(text: &str) -> Result<(), String> {
    write_to(&path().ok_or("No preferences directory is available.")?, text)
}
#[cfg(not(target_arch = "wasm32"))]
fn write_for_host(data_dir: Option<&std::path::Path>, text: &str) -> Result<(), String> {
    if let Some(directory) = data_dir { write_to(&directory.join("rysmo/preferences.json"), text) } else { write(text) }
}
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/src/web_files.js")]
extern "C" {
    fn load_preferences() -> Option<String>;
    fn save_preferences(text: &str) -> bool;
}
#[cfg(target_arch = "wasm32")]
fn read() -> Option<String> {
    load_preferences()
}
#[cfg(target_arch = "wasm32")]
fn write(text: &str) -> Result<(), String> {
    if save_preferences(text) { Ok(()) } else { Err("Browser storage refused preferences.".into()) }
}
#[cfg(target_arch = "wasm32")]
fn write_for_host(_data_dir: Option<&std::path::Path>, text: &str) -> Result<(), String> {
    write(text)
}

#[derive(Clone, Default)]
pub struct Layout(pub BTreeMap<String, [f32; 4]>);
pub fn layout(ctx: &egui::Context) -> Layout {
    ctx.data_mut(|d| d.get_temp::<Layout>(egui::Id::unique("saved-window-layout"))).unwrap_or_default()
}
pub fn set_layout(ctx: &egui::Context, value: Layout) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("saved-window-layout"), value));
}
#[derive(Default)]
pub struct Store {
    initialized: bool,
    saved: String,
    retry: Option<(String, f64)>,
    reset_requested: bool,
    pub error: Option<String>,
}
impl Store {
    /// Cache only successful writes and throttle retries for unavailable storage.
    fn save(&mut self, text: String, now: f64, write: impl FnOnce(&str) -> Result<(), String>) {
        if text == self.saved {
            self.error = None;
            self.retry = None;
            return;
        }
        if self.retry.as_ref().is_some_and(|(pending, after)| pending == &text && now < *after) {
            return;
        }
        match write(&text) {
            Ok(()) => {
                self.saved = text;
                self.error = None;
                self.retry = None;
            }
            Err(error) => {
                self.error = Some(error);
                self.retry = Some((text, now + 5.));
            }
        }
    }
}
pub fn begin(ctx: &egui::Context, app: &mut crate::state::App3d) {
    ctx.options_mut(|options| options.screen_reader = app.preferences.screen_reader);
    if app.preference_store.initialized {
        return;
    }
    if app.preferences.remember_layout {
        set_layout(ctx, Layout(app.preferences.windows.clone()));
    }
    app.preference_store.initialized = true;
}
pub fn end(ctx: &egui::Context, app: &mut crate::state::App3d) {
    if app.preference_store.reset_requested {
        set_layout(ctx, Layout::default());
        ctx.memory_mut(|m| m.reset_areas());
        app.preferences.windows.clear();
        app.preference_store.reset_requested = false;
    }
    app.preferences.touch = app.touch.enabled;
    if app.preferences.remember_layout {
        app.preferences.windows = layout(ctx).0;
        app.preferences.inspector = app.show_entity_info;
        app.preferences.inspector_tab = app.inspector_tab;
        app.preferences.panels =
            [app.show_materials, app.show_tags, app.show_sections, app.show_scenes, app.show_components];
    }
    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "ios")))]
    {
        app.preferences.recovery_enabled = app.autosave_settings.enabled;
        app.preferences.recovery_minutes = app.autosave_settings.minutes.clamp(1, 120);
    }
    if ctx.input(|i| i.pointer.any_down()) {
        return;
    }
    let text = match serde_json::to_string(&app.preferences) {
        Ok(text) => text,
        Err(error) => {
            app.preference_store.error = Some(format!("Could not serialize preferences: {error}"));
            return;
        }
    };
    if cfg!(test) {
        return;
    }
    let data_dir = app.platform_data_dir.clone();
    app.preference_store.save(text, ctx.input(|i| i.time), move |text| write_for_host(data_dir.as_deref(), text));
}
pub fn reset_layout(ctx: &egui::Context, app: &mut crate::state::App3d) {
    app.preference_store.reset_requested = true;
    set_layout(ctx, Layout::default());
    ctx.memory_mut(|m| m.reset_areas());
    app.preferences.windows.clear();
    app.show_entity_info = false;
    app.inspector_tab = 1;
    app.show_materials = false;
    app.show_tags = false;
    app.show_sections = false;
    app.show_scenes = false;
    app.show_components = false;
}
/// Flush the latest UI snapshot before the native window exits.
pub fn flush(app: &mut crate::state::App3d) {
    if cfg!(test) {
        return;
    }
    match serde_json::to_string(&app.preferences) {
        Ok(text) => {
            // A close request gets one final attempt, even during the retry delay.
            app.preference_store.retry = None;
            let data_dir = app.platform_data_dir.clone();
            app.preference_store.save(text, 0., move |text| write_for_host(data_dir.as_deref(), text));
        }
        Err(error) => app.preference_store.error = Some(format!("Could not serialize preferences: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_preferences_get_new_defaults_and_bad_layouts_are_rejected() {
        let mut p: Preferences =
            serde_json::from_str(r#"{"zoom_sensitivity":100,"windows":{"bad":[0,0,-1,20],"good":[20,30,400,300]}}"#)
                .unwrap();
        p.normalize();
        assert!(p.sleep_renderer && p.show_welcome);
        assert!(!p.vsync && !p.screen_reader);
        assert_eq!(p.zoom_sensitivity, 3.);
        assert_eq!(p.windows.len(), 1);
        assert_eq!(serde_json::from_str::<Preferences>(&serde_json::to_string(&p).unwrap()).unwrap(), p);
    }
    #[test]
    fn begin_applies_the_saved_screen_reader_setting_to_egui() {
        let ctx = egui::Context::default();
        let mut app = crate::state::App3d::new(rysmo_model::Editor::new());
        app.preferences.screen_reader = true;
        begin(&ctx, &mut app);
        assert!(ctx.options(|options| options.screen_reader));

        app.preferences.screen_reader = false;
        begin(&ctx, &mut app);
        assert!(!ctx.options(|options| options.screen_reader));
    }
    #[test]
    fn host_private_data_directory_loads_and_saves_preferences() {
        let directory = std::env::temp_dir().join(format!("rysmo-host-data-{}", std::process::id()));
        let preference_file = directory.join("rysmo/preferences.json");
        std::fs::create_dir_all(preference_file.parent().unwrap()).unwrap();
        std::fs::write(&preference_file, r#"{"show_welcome":false,"inspector":true}"#).unwrap();

        let loaded = Preferences::load_from_data_dir(&directory);
        assert!(!loaded.show_welcome);
        assert!(loaded.inspector);

        write_for_host(Some(&directory), r#"{"show_welcome":true}"#).unwrap();
        assert_eq!(std::fs::read_to_string(&preference_file).unwrap(), r#"{"show_welcome":true}"#);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android"), not(target_os = "ios")))]
    #[test]
    fn recovery_controls_persist_across_app_restart_and_normalize_interval() {
        let directory = std::env::temp_dir().join(format!(
            "rysmo-recovery-preferences-{}-{}",
            std::process::id(),
            crate::documents::generation()
        ));
        let mut app = crate::state::App3d::new(rysmo_model::Editor::new());
        app.autosave_settings = crate::autosave::Settings { enabled: false, minutes: 0 };
        let ctx = egui::Context::default();
        end(&ctx, &mut app);
        assert!(!app.preferences.recovery_enabled);
        assert_eq!(app.preferences.recovery_minutes, 1);

        let serialized = serde_json::to_string(&app.preferences).unwrap();
        write_for_host(Some(&directory), &serialized).unwrap();
        let mut restarted = crate::state::App3d::new(rysmo_model::Editor::new());
        restarted.load_host_preferences(Some(directory.clone()));
        assert!(!restarted.autosave_settings.enabled);
        assert_eq!(restarted.autosave_settings.minutes, 1);

        std::fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn failed_writes_remain_pending_and_retry_without_a_busy_loop() {
        let mut store = Store::default();
        store.save("preferences".into(), 10., |_| Err("Storage unavailable".into()));
        assert!(store.saved.is_empty(), "A failed write must not be recorded as persisted");
        assert_eq!(store.error.as_deref(), Some("Storage unavailable"));
        store.save("preferences".into(), 14., |_| panic!("Retries must be throttled"));
        store.save("preferences".into(), 15., |_| Ok(()));
        assert_eq!(store.saved, "preferences");
        assert!(store.error.is_none());
        store.save("preferences".into(), 16., |_| panic!("Unchanged preferences must not be rewritten"));
    }

    #[test]
    fn new_preferences_bypass_a_previous_write_failure() {
        let mut store = Store::default();
        store.save("old".into(), 10., |_| Err("Storage unavailable".into()));
        store.save("new".into(), 11., |_| Ok(()));
        assert_eq!(store.saved, "new");
        assert!(store.error.is_none());
    }

    #[test]
    fn reverting_to_saved_preferences_clears_a_pending_failure() {
        let mut store = Store::default();
        store.save("saved".into(), 0., |_| Ok(()));
        store.save("changed".into(), 1., |_| Err("Storage unavailable".into()));
        store.save("saved".into(), 2., |_| panic!("Already persisted preferences need no write"));
        assert!(store.error.is_none());
        assert!(store.retry.is_none());
    }

    #[test]
    fn recent_files_are_deduplicated_and_bounded() {
        let mut p = Preferences::default();
        for i in 0..10 {
            p.remember(&format!("{i}"));
        }
        p.remember("5");
        assert_eq!(p.recent[0], "5");
        assert_eq!(p.recent.len(), 8);
        assert_eq!(p.recent.iter().filter(|n| *n == "5").count(), 1);
    }
}
