//! Tiny translation layer.
//!
//! Translations live in `locales/<code>.json` and are embedded into the
//! executable. English is the reference.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// Language code -> name of the language written in that language.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("de", "Deutsch"),
    ("en", "English"),
    ("es", "Español"),
    ("fr", "Français"),
    ("it", "Italiano"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("pt", "Português"),
    ("ru", "Русский"),
    ("tr", "Türkçe"),
];

pub const DEFAULT_LANGUAGE: &str = "en";

/// Locale files, embedded at compile time.
const FILES: &[(&str, &str)] = &[
    ("de", include_str!("../locales/de.json")),
    ("en", include_str!("../locales/en.json")),
    ("es", include_str!("../locales/es.json")),
    ("fr", include_str!("../locales/fr.json")),
    ("it", include_str!("../locales/it.json")),
    ("nl", include_str!("../locales/nl.json")),
    ("pl", include_str!("../locales/pl.json")),
    ("pt", include_str!("../locales/pt.json")),
    ("ru", include_str!("../locales/ru.json")),
    ("tr", include_str!("../locales/tr.json")),
];

type Map = HashMap<String, String>;

fn all_locales() -> &'static HashMap<String, Map> {
    static ALL: OnceLock<HashMap<String, Map>> = OnceLock::new();
    ALL.get_or_init(|| {
        FILES
            .iter()
            .filter_map(|(code, json)| {
                let map: Map = serde_json::from_str(json).ok()?;
                Some((code.to_string(), map))
            })
            .collect()
    })
}

static CURRENT: OnceLock<RwLock<(String, Map)>> = OnceLock::new();

fn state() -> &'static RwLock<(String, Map)> {
    CURRENT.get_or_init(|| RwLock::new((DEFAULT_LANGUAGE.to_string(), Map::new())))
}

/// True if `code` is one of the supported languages (not "auto").
pub fn is_supported(code: &str) -> bool {
    LANGUAGES.iter().any(|(c, _)| *c == code)
}

/// Activate a language ("auto" = follow Windows). Returns the resolved code.
pub fn set_language(requested: &str) -> String {
    let code = if requested == "auto" || !is_supported(requested) {
        detect_system_language()
    } else {
        requested.to_string()
    };
    let empty = Map::new();
    let all = all_locales();
    let map = all.get(&code).unwrap_or(&empty).clone();
    if let Ok(mut guard) = state().write() {
        *guard = (code.clone(), map);
    }
    code
}

/// The language that is active right now.
pub fn current_language() -> String {
    state()
        .read()
        .map(|g| g.0.clone())
        .unwrap_or_else(|_| DEFAULT_LANGUAGE.to_string())
}

/// Translate `key`; falls back to English, then to the key itself.
pub fn t(key: &str) -> String {
    tf(key, &[])
}

/// Translate `key` and replace `{name}` placeholders with the given values.
pub fn tf(key: &str, args: &[(&str, &str)]) -> String {
    let mut text = {
        let guard = state().read().ok();
        let own = guard
            .as_ref()
            .and_then(|g| g.1.get(key).cloned());
        own.or_else(|| {
            all_locales()
                .get(DEFAULT_LANGUAGE)
                .and_then(|m| m.get(key).cloned())
        })
        .unwrap_or_else(|| key.to_string())
    };
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

/// Name of a language as written in that language.
pub fn language_name(code: &str) -> &'static str {
    LANGUAGES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, name)| *name)
        .unwrap_or("English")
}

#[cfg(windows)]
fn detect_system_language() -> String {
    // Low 10 bits of the Windows LANGID -> our language code.
    const PRIMARY: &[(u16, &str)] = &[
        (0x07, "de"),
        (0x09, "en"),
        (0x0A, "es"),
        (0x0C, "fr"),
        (0x10, "it"),
        (0x13, "nl"),
        (0x15, "pl"),
        (0x16, "pt"),
        (0x19, "ru"),
        (0x1F, "tr"),
    ];
    let lang_id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    let primary = lang_id & 0x3FF;
    PRIMARY
        .iter()
        .find(|(id, _)| *id == primary)
        .map(|(_, code)| code.to_string())
        .unwrap_or_else(|| DEFAULT_LANGUAGE.to_string())
}

#[cfg(target_os = "linux")]
fn detect_system_language() -> String {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(key) {
            if let Some(code) = language_from_locale(&value) {
                return code;
            }
        }
    }
    DEFAULT_LANGUAGE.to_string()
}

/// `de_DE.UTF-8` -> `Some("de")`; unknown or `C` -> `None`.
#[cfg(target_os = "linux")]
fn language_from_locale(locale: &str) -> Option<String> {
    let prefix = locale.split(['.', '@']).next().unwrap_or(locale);
    let code = prefix.split('_').next().unwrap_or(prefix).to_lowercase();
    if is_supported(&code) {
        Some(code)
    } else {
        None
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn detect_system_language() -> String {
    DEFAULT_LANGUAGE.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_the_same_keys() {
        let all = all_locales();
        let reference: Vec<&String> = all["en"].keys().collect();
        assert_eq!(LANGUAGES.len(), all.len());
        for (code, _) in LANGUAGES {
            let map = &all[*code];
            assert_eq!(map.len(), reference.len(), "{code}");
            for key in &reference {
                assert!(map.contains_key(*key), "{code} misses {key}");
            }
        }
    }

    #[test]
    fn translation_and_placeholders() {
        set_language("de");
        assert_eq!(t("ctl.start"), "Start");
        let text = tf(
            "tray.active",
            &[("count", "3"), ("down", "1 Mbit/s"), ("up", "0 Mbit/s")],
        );
        assert!(text.starts_with("3 aktiv"), "{text}");
    }

    #[test]
    fn unknown_key_returns_key() {
        set_language("en");
        assert_eq!(t("does.not.exist"), "does.not.exist");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_language_from_locale() {
        assert_eq!(language_from_locale("de_DE.UTF-8"), Some("de".to_string()));
        assert_eq!(language_from_locale("pt_BR"), Some("pt".to_string()));
        assert_eq!(language_from_locale("tr_TR@euro"), Some("tr".to_string()));
        assert_eq!(language_from_locale("C"), None);
        assert_eq!(language_from_locale("xx_YY"), None);
    }

    #[test]
    fn unknown_language_falls_back() {
        let code = set_language("xx");
        assert!(is_supported(&code));
    }
}
