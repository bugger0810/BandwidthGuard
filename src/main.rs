//! BandwidthGuard – limit and monitor the bandwidth of individual programs.
//!
//! Command-line switches
//! ---------------------
//! --minimized          start hidden in the tray (used by the autostart task)
//! --lang <code>        override the language for this run (e.g. `--lang de`)
//! --enable-autostart   create the autostart task and exit   (used by the installer)
//! --disable-autostart  remove the autostart task and exit   (used by the uninstaller)

#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]

mod app;
mod engine;
mod formatting;
mod i18n;
#[cfg(target_os = "linux")]
mod nfqueue;
mod pacing;
mod paths;
mod platform;
mod settings;
mod theme;
mod tray;
mod widgets;
mod windivert;

pub(crate) const APP_NAME: &str = "BandwidthGuard";
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const GITHUB_URL: &str = "https://github.com/bugger0810/BandwidthGuard";

fn option_value(args: &[String], name: &str) -> String {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_default()
}

fn run_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Maintenance commands used by the installer (no window).
    if args.iter().any(|a| a == "--enable-autostart") {
        return if platform::autostart::enable() { 0 } else { 1 };
    }
    if args.iter().any(|a| a == "--disable-autostart") {
        return if platform::autostart::disable() { 0 } else { 1 };
    }

    // Settings and language.
    let (mut settings, first_run) = settings::Settings::load();
    if first_run && settings.language == "auto" {
        let chosen_in_setup = settings::installer_language();
        if !chosen_in_setup.is_empty() {
            settings.language = chosen_in_setup;
        }
    }
    let override_lang = option_value(&args, "--lang");
    let language = if override_lang.is_empty() {
        settings.language.clone()
    } else {
        override_lang
    };
    i18n::set_language(&language);

    // Packet filtering needs administrator rights / CAP_NET_ADMIN. (The
    // packaged .exe already requests them through its manifest; this branch
    // is for running from source, and for Linux.)
    if !platform::is_admin() {
        if platform::relaunch_as_admin(&args) {
            return 0;
        }
        platform::message_box(APP_NAME, &i18n::t("err.need_admin"));
        return 1;
    }

    // Only one instance at a time.
    if !platform::acquire_single_instance() {
        platform::message_box(APP_NAME, &i18n::t("err.already"));
        return 0;
    }

    let start_hidden = args.iter().any(|a| a == "--minimized") || settings.start_minimized;

    if let Err(err) = app::run(settings.clone(), start_hidden) {
        platform::message_box(
            APP_NAME,
            &i18n::tf("err.start", &[("error", &err.to_string())]),
        );
        return 1;
    }
    0
}

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(run_main() as u8)
}
