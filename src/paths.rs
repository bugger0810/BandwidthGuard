//! Central place for every file-system location the app uses.

use std::path::PathBuf;

/// Per-user settings folder: `%APPDATA%\BandwidthGuard` on Windows,
/// `$XDG_CONFIG_HOME/bandwidthguard` (or `~/.config/bandwidthguard`) on Linux.
pub fn config_dir() -> PathBuf {
    #[cfg(windows)]
    {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("BandwidthGuard")
    }
    #[cfg(not(windows))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("bandwidthguard")
    }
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
