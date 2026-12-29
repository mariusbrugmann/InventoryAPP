use inv_core::{AppEvent, SystemTheme, ThemePreference};
use std::path::PathBuf;

/// What the service needs from whatever program it runs inside.
pub trait Host: Send + Sync {
    fn system_theme(&self) -> SystemTheme;
    /// The user changed the light/dark setting. Window frames follow it.
    fn theme_preference_changed(&self, preference: ThemePreference);
    /// Save dialog. None = cancelled.
    fn pick_save_path(&self, suggested_name: &str) -> Option<PathBuf>;
    /// Open dialog for a backup file. None = cancelled.
    fn pick_backup(&self) -> Option<PathBuf>;
    fn emit(&self, event: AppEvent);
}
