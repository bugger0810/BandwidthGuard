//! Persistent user settings (stored as JSON in `%APPDATA%\BandwidthGuard`).
//!
//! Every value is validated after loading, so a damaged or edited settings
//! file can never crash the application.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::formatting::{UNIT_MBIT, UNIT_MBYTE};
use crate::i18n;
use crate::paths::{config_dir, install_dir, settings_file};

fn default_language() -> String {
    "auto".into()
}
fn default_theme() -> String {
    "auto".into()
}
fn default_limit() -> f64 {
    13.0
}
fn default_unit() -> String {
    UNIT_MBIT.into()
}
fn default_true() -> bool {
    true
}
fn default_window_width() -> u32 {
    1060
}
fn default_window_height() -> u32 {
    700
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    pub theme: String,
    pub limit: f64,
    pub unit: String,
    pub measure_only: bool,
    pub last_process: String,
    pub minimize_to_tray_on_close: bool,
    pub start_minimized: bool,
    pub window_width: u32,
    pub window_height: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: default_language(),
            theme: default_theme(),
            limit: default_limit(),
            unit: default_unit(),
            measure_only: false,
            last_process: String::new(),
            minimize_to_tray_on_close: default_true(),
            start_minimized: false,
            window_width: default_window_width(),
            window_height: default_window_height(),
        }
    }
}

impl Settings {
    /// Read the settings file; fall back to defaults if it is missing or invalid.
    /// Returns the settings and whether this is the very first start.
    pub fn load() -> (Self, bool) {
        let path = settings_file();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return (Self::default(), !path.exists());
        };
        let parsed: Self = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(_) => return (Self::default(), false),
        };
        (parsed.sanitized(), false)
    }

    /// Clamp and repair all values into valid ranges.
    pub fn sanitized(mut self) -> Self {
        if !(self.language == "auto" || i18n::is_supported(&self.language)) {
            self.language = "auto".into();
        }
        if !matches!(self.theme.as_str(), "auto" | "dark" | "light") {
            self.theme = "auto".into();
        }
        if !self.limit.is_finite() || self.limit <= 0.0 || self.limit > 100_000.0 {
            self.limit = default_limit();
        }
        if self.unit != UNIT_MBIT && self.unit != UNIT_MBYTE {
            self.unit = default_unit();
        }
        self.window_width = self.window_width.clamp(640, 10_000);
        self.window_height = self.window_height.clamp(480, 10_000);
        if self.last_process.len() > 260 {
            self.last_process.clear();
        }
        self
    }

    /// Write the settings file. Errors are ignored – settings are not critical.
    pub fn save(&self) {
        let Ok(json) = serde_json::to_string_pretty(self) else {
            return;
        };
        let _ = std::fs::create_dir_all(config_dir());
        let _ = std::fs::write(settings_file(), json);
    }
}

/// Language chosen in the setup wizard, or `""` if unavailable.
///
/// The installer writes the wizard language code into `install_lang.txt`
/// next to the executable. We only use it on the very first start.
pub fn installer_language() -> String {
    let path: PathBuf = install_dir().join("install_lang.txt");
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let code = text.trim().to_lowercase();
            if i18n::is_supported(&code) {
                code
            } else {
                String::new()
            }
        }
        Err(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_and_roundtrip() {
        let dir = std::env::temp_dir().join(format!("bg-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("settings.json");

        let loaded: Result<Settings, _> = serde_json::from_str("{}");
        assert!(loaded.is_ok());

        let mut s = Settings::default();
        s.limit = 7.5;
        s.language = "fr".into();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, serde_json::to_string_pretty(&s).unwrap()).unwrap();

        let text = std::fs::read_to_string(&file).unwrap();
        let again: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(again.limit, 7.5);
        assert_eq!(again.language, "fr");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_or_wrong_typed_file_falls_back_to_defaults() {
        assert!(serde_json::from_str::<Settings>("{ not json").is_err());
        assert!(serde_json::from_str::<Settings>(r#"{"window_width":"abc"}"#).is_err());
        assert!(serde_json::from_str::<Settings>(r#"{"limit":"abc"}"#).is_err());
    }

    #[test]
    fn sanitizes_invalid_values() {
        let broken = Settings {
            language: "klingon".into(),
            theme: "neon".into(),
            limit: f64::NAN,
            unit: "gigabit".into(),
            window_width: 10,
            window_height: 99_999_999,
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(broken.language, "auto");
        assert_eq!(broken.theme, "auto");
        assert_eq!(broken.limit, 13.0);
        assert_eq!(broken.unit, UNIT_MBIT);
        assert_eq!(broken.window_width, 640);
        assert_eq!(broken.window_height, 10_000);
    }
}
