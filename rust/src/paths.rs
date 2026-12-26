//! Central place for every file-system location the app uses.

use std::path::PathBuf;

/// Per-user settings folder: `%APPDATA%\BandwidthGuard`.
pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("BandwidthGuard")
}

pub fn settings_file() -> PathBuf {
    config_dir().join("settings.json")
}

/// Folder that contains the executable (the installation folder when installed).
pub fn install_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}
