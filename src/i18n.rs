//! Phase 1 localisation for ZCode Rune.
//!
//! Strings are embedded verbatim from `docs/i18n-phase1.json` (157 keys,
//! zh-CN + en-US). Missing keys fall back to en-US and then to the raw key,
//! matching ZCode's `createIntl` behaviour.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Supported UI locales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Locale {
    #[default]
    ZhCn,
    EnUs,
}

impl Locale {
    pub const ALL: [Locale; 2] = [Locale::ZhCn, Locale::EnUs];

    pub const fn tag(self) -> &'static str {
        match self {
            Locale::ZhCn => "zh-CN",
            Locale::EnUs => "en-US",
        }
    }

    /// Alias for `tag` (BCP-47 locale string used in the JSON and `lang` attr).
    pub const fn as_tag(self) -> &'static str {
        self.tag()
    }

    pub const fn native_name(self) -> &'static str {
        match self {
            Locale::ZhCn => "简体中文",
            Locale::EnUs => "English",
        }
    }

    pub const fn toggle(self) -> Locale {
        match self {
            Locale::ZhCn => Locale::EnUs,
            Locale::EnUs => Locale::ZhCn,
        }
    }

    /// Parse common locale tags (`zh-CN`, `zh`, `en-US`, `en`).
    pub fn from_tag(tag: &str) -> Option<Locale> {
        let lower = tag.trim().to_ascii_lowercase();
        match lower.as_str() {
            "zh" | "zh-cn" | "zh_cn" | "zh-hans" | "zh-hans-cn" | "cn" | "chinese" => {
                Some(Locale::ZhCn)
            }
            "en" | "en-us" | "en_us" | "en-gb" | "english" => Some(Locale::EnUs),
            _ => {
                if lower.starts_with("zh-") || lower.starts_with("zh_") {
                    Some(Locale::ZhCn)
                } else if lower.starts_with("en-") || lower.starts_with("en_") {
                    Some(Locale::EnUs)
                } else {
                    None
                }
            }
        }
    }

    pub fn from_tag_or_default(tag: &str) -> Locale {
        Self::from_tag(tag).unwrap_or(Locale::ZhCn)
    }

    pub fn detect_system() -> Locale {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(value) = std::env::var(key) {
                if !value.trim().is_empty() {
                    if let Some(locale) = Locale::from_tag(&value) {
                        return locale;
                    }
                }
            }
        }
        Locale::ZhCn
    }
}

const I18N_JSON: &str = include_str!("../docs/i18n-phase1.json");

#[derive(serde::Deserialize, Default)]
struct I18nFile {
    #[serde(default)]
    locales: HashMap<String, HashMap<String, String>>,
}

fn table() -> &'static HashMap<String, HashMap<String, String>> {
    static TABLE: OnceLock<HashMap<String, HashMap<String, String>>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let parsed: I18nFile = serde_json::from_str(I18N_JSON).unwrap_or_default();
        parsed.locales
    })
}

fn map_for(locale: Locale) -> Option<&'static HashMap<String, String>> {
    table().get(locale.tag())
}

/// Look up a key with en-US fallback. Returns `None` when absent from both tables.
pub fn lookup(locale: Locale, key: &str) -> Option<&'static str> {
    if let Some(value) = map_for(locale).and_then(|m| m.get(key)) {
        return Some(value.as_str());
    }
    if locale != Locale::EnUs {
        if let Some(value) = map_for(Locale::EnUs).and_then(|m| m.get(key)) {
            return Some(value.as_str());
        }
    }
    None
}

/// Translate `key`. Missing key falls back to en-US, then to the raw key itself.
pub fn t(locale: Locale, key: &str) -> String {
    lookup(locale, key).unwrap_or(key).to_string()
}

/// Translate and interpolate `{name}` placeholders.
pub fn tf(locale: Locale, key: &str, args: &[(&str, &str)]) -> String {
    let mut out = t(locale, key);
    for (name, value) in args {
        let needle = format!("{{{name}}}");
        if out.contains(&needle) {
            out = out.replace(&needle, value);
        }
    }
    out
}

/// Single-placeholder convenience wrapper around `tf`.
pub fn t1(locale: Locale, key: &str, name: &str, value: &str) -> String {
    tf(locale, key, &[(name, value)])
}

/// Number of keys embedded for a locale (157 in Phase 1).
pub fn key_count(locale: Locale) -> usize {
    map_for(locale).map(|m| m.len()).unwrap_or(0)
}
