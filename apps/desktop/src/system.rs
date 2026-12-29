//! Windows accent colour and light/dark mode.

use inv_core::SystemTheme;

#[cfg(windows)]
pub fn theme() -> SystemTheme {
    SystemTheme { accent: imp::accent(), dark: imp::dark() }
}

#[cfg(windows)]
pub fn watch(changed: impl Fn() + Send + Sync + 'static) {
    imp::watch(changed);
}

#[cfg(not(windows))]
pub fn theme() -> SystemTheme {
    SystemTheme { accent: None, dark: false }
}

#[cfg(not(windows))]
pub fn watch(_changed: impl Fn() + Send + Sync + 'static) {}

#[cfg(windows)]
mod imp {
    use windows::core::w;
    use windows::Foundation::TypedEventHandler;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    use windows::UI::ViewManagement::{UIColorType, UISettings};

    pub fn accent() -> Option<String> {
        let c = UISettings::new().ok()?.GetColorValue(UIColorType::Accent).ok()?;
        Some(format!("#{:02x}{:02x}{:02x}", c.R, c.G, c.B))
    }

    pub fn dark() -> bool {
        let (mut value, mut size) = (1u32, 4u32);
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                w!("AppsUseLightTheme"),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut value as *mut u32 as *mut _),
                Some(&mut size),
            )
        };
        read.is_ok() && value == 0
    }

    pub fn watch(changed: impl Fn() + Send + Sync + 'static) {
        let Ok(settings) = UISettings::new() else { return };
        let handler = TypedEventHandler::new(move |_, _| {
            changed();
            Ok(())
        });
        if settings.ColorValuesChanged(&handler).is_ok() {
            // Events stop when the object is dropped, and we want them for the life of the app.
            std::mem::forget(settings);
        }
    }
}
