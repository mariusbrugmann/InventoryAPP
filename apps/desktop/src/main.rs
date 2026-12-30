#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! The Windows shell: a window, the system accent, file dialogs. Everything the app *does*
//! is in `inv-app-api`; everything it *looks like* is in `ui/`.

mod spark;
mod system;

use include_dir::{include_dir, Dir};
use inv_app_api::{dispatch, mime, Asset, Config, Host, Lookup, Service};
use inv_core::*;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State, Theme, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

static PHONE_PAGE: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../ui/dist-phone");
const WINDOW: &str = "main";

struct Shell(AppHandle);

impl Shell {
    fn paint(&self, preference: ThemePreference) {
        let Some(window) = self.0.get_webview_window(WINDOW) else { return };
        let _ = window.set_theme(match preference {
            ThemePreference::System => None,
            ThemePreference::Light => Some(Theme::Light),
            ThemePreference::Dark => Some(Theme::Dark),
        });
        let accent = system::theme().accent.unwrap_or_else(|| "#0078d4".into());
        if let Some(icon) = spark::icon(&accent) {
            let _ = window.set_icon(icon);
        }
    }
}

impl Host for Shell {
    fn system_theme(&self) -> SystemTheme {
        system::theme()
    }
    fn theme_preference_changed(&self, preference: ThemePreference) {
        self.paint(preference);
    }
    fn pick_save_path(&self, name: &str) -> Option<PathBuf> {
        let picked = self.0.dialog().file().set_file_name(name).blocking_save_file()?;
        picked.into_path().ok()
    }
    fn pick_backup(&self) -> Option<PathBuf> {
        let picked = self.0.dialog().file().add_filter("Inventory backup", &["db"]).blocking_pick_file()?;
        picked.into_path().ok()
    }
    fn emit(&self, event: AppEvent) {
        let _ = self.0.emit("app-event", event);
    }
}

#[tauri::command]
async fn ipc(service: State<'_, Arc<Service>>, name: String, args: serde_json::Value) -> Result<serde_json::Value, ApiError> {
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || dispatch(service.as_ref(), &name, args))
        .await
        .unwrap_or_else(|e| Err(ApiError::internal(e.to_string())))
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window(WINDOW) {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![ipc])
        .setup(|app| {
            let shell = Arc::new(Shell(app.handle().clone()));
            let config = Config {
                data_dir: app.path().app_local_data_dir()?,
                phone_page: phone_page(),
                lookup: Lookup::online(),
            };
            let service = match Service::open(config, shell.clone()) {
                Ok(service) => Arc::new(service),
                Err(e) => {
                    app.dialog().message(&e.message).title("Inventory App").kind(MessageDialogKind::Error).blocking_show();
                    return Err(e.into());
                }
            };
            app.manage(service.clone());

            let dark = match service.theme_preference() {
                ThemePreference::System => system::theme().dark,
                ThemePreference::Light => false,
                ThemePreference::Dark => true,
            };
            let (width, height) = opening_size(app);
            let ground = if dark { (24, 24, 28) } else { (246, 246, 249) };
            WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::default())
                .title("Inventory App")
                .inner_size(width, height)
                .min_inner_size(900.0, 520.0)
                .center()
                // The first frame matches the theme, so opening in dark mode does not flash white.
                .background_color(ground.into())
                .build()?;
            shell.paint(service.theme_preference());

            system::watch(move || {
                shell.paint(service.theme_preference());
                shell.emit(AppEvent::Theme { theme: system::theme() });
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Inventory App could not start");
}

/// 1280x800 where it fits. A 1366x768 laptop would otherwise open with the bottom of the
/// window, where the main button is, under the taskbar.
fn opening_size(app: &tauri::App) -> (f64, f64) {
    const FRAME: (f64, f64) = (16.0, 40.0);
    let Ok(Some(monitor)) = app.primary_monitor() else { return (1280.0, 720.0) };
    let area = monitor.work_area().size.to_logical::<f64>(monitor.scale_factor());
    ((area.width - FRAME.0).min(1280.0), (area.height - FRAME.1).min(800.0))
}

fn phone_page() -> Vec<Asset> {
    fn walk(dir: &'static Dir, out: &mut Vec<Asset>) {
        out.extend(dir.files().map(|f| {
            let path = f.path().to_string_lossy().replace('\\', "/");
            Asset { mime: mime(&path).into(), path, body: f.contents().into() }
        }));
        dir.dirs().for_each(|d| walk(d, out));
    }
    let mut out = Vec::new();
    walk(&PHONE_PAGE, &mut out);
    out
}
