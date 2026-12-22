//! Local Rune preferences persistence (rune-ui-prefs.json).
//!
//! Rune-only preferences and offline last-known cache of shared ZCode settings
//! live in `{ZCODE_DESKTOP_HOME_DIR || HOME || USERPROFILE}/.zcode/v2/rune-ui-prefs.json`.
//! Explicit `ZCODE_RUNE_CONFIG_PATH` wins; an isolated non-default
//! `XDG_CONFIG_HOME` (with no `ZCODE_DESKTOP_HOME_DIR`) keeps the legacy
//! `{XDG_CONFIG_HOME}/zcode-rune/settings.json` location for tests/--scene.
//! Headless `--scene` runs skip saving so snapshots never mutate preferences.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::state::ThemePref;

pub const CONFIG_DIR_NAME: &str = "zcode-rune";
pub const SETTINGS_FILE_NAME: &str = "rune-ui-prefs.json";
pub const LEGACY_SETTINGS_FILE_NAME: &str = "settings.json";
pub const DEFAULT_DEMO_RATE: f64 = 50.0;
pub const DEFAULT_DEMO_CHUNK_CHARS: u32 = 160;
pub const DEFAULT_UI_FONT_SIZE: f32 = 14.0;
pub const DEFAULT_CODE_THEME_LIGHT: &str = "GitHub Light";
pub const DEFAULT_CODE_THEME_DARK: &str = "GitHub Dark";
pub const DEFAULT_CODE_FONT_SIZE: f32 = 12.0;
pub const CODE_FONT_SIZE_MIN: f32 = 10.0;
pub const CODE_FONT_SIZE_MAX: f32 = 20.0;
pub const DEFAULT_SIDEBAR_WIDTH: f32 = 264.0;
pub const DEFAULT_LOCALE_TAG: &str = "zh-CN";

fn serialize_theme_pref<S: Serializer>(pref: &ThemePref, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(pref.as_str())
}

fn deserialize_theme_pref<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<ThemePref, D::Error> {
    let raw = String::deserialize(deserializer)?;
    Ok(ThemePref::from_str_lossy(&raw))
}

/// User preferences persisted across launches. Rune-only fields plus
/// last-known cache of the four shared ZCode setting.json groups; live mode
/// treats ZCode's setting.json as authoritative for the shared fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PersistedSettings {
    #[serde(
        serialize_with = "serialize_theme_pref",
        deserialize_with = "deserialize_theme_pref"
    )]
    pub theme_pref: ThemePref,
    /// BCP-47 locale tag (`zh-CN` / `en-US`).
    pub locale: String,
    pub ui_font_size_px: f32,
    pub font_smoothing: bool,
    pub code_theme_light: String,
    pub code_theme_dark: String,
    pub code_line_numbers: bool,
    pub code_wrap: bool,
    pub code_font_size: f32,
    pub notification_enabled: bool,
    pub notification_sound_enabled: bool,
    pub sidebar_open: bool,
    pub sidebar_width: f32,
    pub side_pane_open: bool,
    pub side_pane_width: f32,
    pub reduced_motion: bool,
    pub show_thinking: bool,
    pub followup_mode: String,
    pub mode: String,
    pub plan_enabled: bool,
    #[serde(default)]
    pub welcome_skipped: bool,
    pub demo_rate: f64,
    pub demo_chunk_chars: u32,
    pub window_width: f32,
    pub window_height: f32,
    pub window_maximized: bool,
}

impl Default for PersistedSettings {
    fn default() -> Self {
        Self {
            theme_pref: ThemePref::Dark,
            locale: DEFAULT_LOCALE_TAG.to_string(),
            ui_font_size_px: DEFAULT_UI_FONT_SIZE,
            font_smoothing: true,
            code_theme_light: DEFAULT_CODE_THEME_LIGHT.to_string(),
            code_theme_dark: DEFAULT_CODE_THEME_DARK.to_string(),
            code_line_numbers: true,
            code_wrap: false,
            code_font_size: DEFAULT_CODE_FONT_SIZE,
            notification_enabled: true,
            notification_sound_enabled: true,
            sidebar_open: true,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            side_pane_open: false,
            side_pane_width: 0.0,
            reduced_motion: false,
            show_thinking: true,
            followup_mode: "queue".to_string(),
            mode: "build".to_string(),
            plan_enabled: false,
            welcome_skipped: false,
            demo_rate: DEFAULT_DEMO_RATE,
            demo_chunk_chars: DEFAULT_DEMO_CHUNK_CHARS,
            window_width: 1280.0,
            window_height: 800.0,
            window_maximized: false,
        }
    }
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

/// Resolve the Rune preferences path from explicit env-like values.
pub fn resolve_settings_path(
    explicit_path: Option<&str>,
    zcode_desktop_home_dir: Option<&str>,
    home: Option<&str>,
    userprofile: Option<&str>,
    xdg_config_home: Option<&str>,
) -> PathBuf {
    if let Some(path) = non_empty(explicit_path) {
        return PathBuf::from(path);
    }
    let desktop_home = non_empty(zcode_desktop_home_dir);
    let home_value = desktop_home
        .or_else(|| non_empty(home))
        .or_else(|| non_empty(userprofile));
    if desktop_home.is_none() {
        if let Some(xdg) = non_empty(xdg_config_home) {
            let xdg_trimmed = xdg.trim_end_matches('/');
            let base_home = non_empty(home).or_else(|| non_empty(userprofile));
            let default_xdg = match base_home {
                Some(base) => format!("{}/.config", base.trim_end_matches('/')),
                None => ".config".to_string(),
            };
            if xdg_trimmed != default_xdg.trim_end_matches('/') {
                return PathBuf::from(xdg)
                    .join(CONFIG_DIR_NAME)
                    .join(LEGACY_SETTINGS_FILE_NAME);
            }
        }
    }
    match home_value {
        Some(base) => PathBuf::from(base)
            .join(".zcode")
            .join("v2")
            .join(SETTINGS_FILE_NAME),
        None => PathBuf::from(".zcode").join("v2").join(SETTINGS_FILE_NAME),
    }
}

/// Resolve the Rune config directory from explicit env values.
pub fn config_root_dir_with(xdg_config_home: Option<&str>, home: Option<&str>) -> PathBuf {
    resolve_settings_path(None, None, home, None, xdg_config_home)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Resolve the Rune config directory from the process environment.
pub fn config_root_dir() -> PathBuf {
    if let Some(explicit_path) = env_non_empty("ZCODE_RUNE_CONFIG_PATH") {
        return PathBuf::from(explicit_path)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
    }
    let path = resolve_settings_path(
        None,
        env_non_empty("ZCODE_DESKTOP_HOME_DIR").as_deref(),
        env_non_empty("HOME").as_deref(),
        env_non_empty("USERPROFILE").as_deref(),
        env_non_empty("XDG_CONFIG_HOME").as_deref(),
    );
    path.parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Resolve `rune-ui-prefs.json` from explicit env values (used by unit tests).
pub fn settings_path_with(xdg_config_home: Option<&str>, home: Option<&str>) -> PathBuf {
    resolve_settings_path(None, None, home, None, xdg_config_home)
}

/// Full path to the Rune preferences file.
pub fn settings_path() -> PathBuf {
    if let Some(explicit) = env_non_empty("ZCODE_RUNE_CONFIG_PATH") {
        return PathBuf::from(explicit);
    }
    resolve_settings_path(
        None,
        env_non_empty("ZCODE_DESKTOP_HOME_DIR").as_deref(),
        env_non_empty("HOME").as_deref(),
        env_non_empty("USERPROFILE").as_deref(),
        env_non_empty("XDG_CONFIG_HOME").as_deref(),
    )
}

fn legacy_settings_path() -> PathBuf {
    let home = env_non_empty("ZCODE_DESKTOP_HOME_DIR")
        .or_else(|| env_non_empty("HOME"))
        .or_else(|| env_non_empty("USERPROFILE"));
    match home {
        Some(base) => PathBuf::from(base)
            .join(".config")
            .join(CONFIG_DIR_NAME)
            .join(LEGACY_SETTINGS_FILE_NAME),
        None => PathBuf::from(".config")
            .join(CONFIG_DIR_NAME)
            .join(LEGACY_SETTINGS_FILE_NAME),
    }
}

/// True when the binary was launched for headless `--scene` rendering.
pub fn running_under_scene() -> bool {
    std::env::args()
        .skip(1)
        .any(|arg| arg == "--scene" || arg.starts_with("--scene="))
}

/// Load settings from an explicit path.
pub fn load_from_path(path: &Path) -> io::Result<PersistedSettings> {
    let text = fs::read_to_string(path)?;
    serde_json::from_str::<PersistedSettings>(&text).map_err(|err| {
        io::Error::new(
            ErrorKind::InvalidData,
            format!("invalid settings JSON: {err}"),
        )
    })
}

/// Load persisted settings; `Ok(None)` when neither current nor legacy file exists.
pub fn load() -> io::Result<Option<PersistedSettings>> {
    let path = settings_path();
    if let Some(settings) = load_optional(&path)? {
        return Ok(Some(settings));
    }
    let legacy = legacy_settings_path();
    if legacy != path {
        return load_optional(&legacy);
    }
    Ok(None)
}

/// Load settings from `path`; missing file returns `Ok(None)`.
pub fn load_optional(path: &Path) -> io::Result<Option<PersistedSettings>> {
    match load_from_path(path) {
        Ok(settings) => Ok(Some(settings)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

/// Save settings to an explicit path atomically (`.tmp` sibling + rename).
pub fn save_to_path(path: &Path, settings: &PersistedSettings) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let mut json = serde_json::to_string_pretty(settings)
        .map_err(|err| io::Error::new(ErrorKind::InvalidData, err))?;
    json.push('\n');
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| SETTINGS_FILE_NAME.to_string());
    let tmp_path = path.with_file_name(format!("{file_name}.tmp"));
    {
        let mut file = File::create(&tmp_path)?;
        file.write_all(json.as_bytes())?;
        file.flush()?;
        file.sync_all()?;
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

/// Save settings to the resolved user path, skipping `--scene` runs.
/// Returns `Ok(None)` when saving was skipped.
pub fn save(settings: &PersistedSettings) -> io::Result<Option<PathBuf>> {
    if running_under_scene() {
        return Ok(None);
    }
    let path = settings_path();
    save_to_path(&path, settings)?;
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persist_settings_round_trip_is_atomic() {
        assert_eq!(
            settings_path_with(Some("/tmp/xdg"), Some("/home/u")),
            PathBuf::from("/tmp/xdg/zcode-rune/settings.json")
        );
        assert_eq!(
            settings_path_with(None, Some("/home/u")),
            PathBuf::from("/home/u/.zcode/v2/rune-ui-prefs.json")
        );
        assert_eq!(
            settings_path_with(Some("/home/u/.config"), Some("/home/u")),
            PathBuf::from("/home/u/.zcode/v2/rune-ui-prefs.json")
        );
        assert_eq!(
            resolve_settings_path(None, Some("/zdh"), Some("/home/u"), None, Some("/tmp/xdg")),
            PathBuf::from("/zdh/.zcode/v2/rune-ui-prefs.json")
        );
        assert_eq!(
            resolve_settings_path(
                Some("/explicit/prefs.json"),
                Some("/zdh"),
                Some("/home/u"),
                None,
                Some("/tmp/xdg")
            ),
            PathBuf::from("/explicit/prefs.json")
        );

        let dir =
            std::env::temp_dir().join(format!("zcode-rune-persist-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("rune-ui-prefs.json");
        let mut expected = PersistedSettings::default();
        expected.theme_pref = ThemePref::Light;
        expected.locale = "en-US".to_string();
        expected.ui_font_size_px = 16.0;
        expected.font_smoothing = false;
        expected.code_theme_light = "Vitesse Light".to_string();
        expected.code_theme_dark = "Vitesse Dark".to_string();
        expected.code_line_numbers = false;
        expected.code_wrap = true;
        expected.code_font_size = 13.0;
        expected.notification_enabled = false;
        expected.notification_sound_enabled = false;
        expected.sidebar_open = true;
        expected.sidebar_width = 320.0;
        expected.side_pane_open = true;
        expected.side_pane_width = 512.0;
        expected.reduced_motion = true;
        expected.show_thinking = false;
        expected.followup_mode = "guide".to_string();
        expected.mode = "plan".to_string();
        expected.plan_enabled = true;
        expected.welcome_skipped = true;
        expected.demo_rate = 120.0;
        expected.demo_chunk_chars = 200;
        expected.window_width = 1440.0;
        expected.window_height = 900.0;
        expected.window_maximized = true;

        save_to_path(&path, &expected).expect("atomic save");
        assert!(path.exists(), "settings file written");
        assert!(
            !dir.join("rune-ui-prefs.json.tmp").exists(),
            "tmp file renamed away"
        );
        let loaded = load_from_path(&path).expect("load saved settings");
        assert_eq!(loaded, expected);
        assert_eq!(load_optional(&path).unwrap(), Some(expected));

        fs::write(
            &path,
            r#"{"themePref":"zai-light","locale":"zh-CN","futureField":1}"#,
        )
        .unwrap();
        let partial = load_from_path(&path).unwrap();
        assert_eq!(partial.theme_pref, ThemePref::Light);
        assert_eq!(partial.ui_font_size_px, DEFAULT_UI_FONT_SIZE);
        assert_eq!(partial.demo_rate, DEFAULT_DEMO_RATE);
        assert_eq!(partial.followup_mode, "queue");
        assert_eq!(partial.font_smoothing, true);
        assert_eq!(partial.code_theme_light, DEFAULT_CODE_THEME_LIGHT);
        assert_eq!(partial.code_theme_dark, DEFAULT_CODE_THEME_DARK);
        assert_eq!(partial.code_line_numbers, true);
        assert_eq!(partial.code_wrap, false);
        assert_eq!(partial.code_font_size, DEFAULT_CODE_FONT_SIZE);
        assert_eq!(partial.notification_enabled, true);
        assert_eq!(partial.notification_sound_enabled, true);
        assert_eq!(partial.welcome_skipped, false);
        let _ = fs::remove_dir_all(&dir);
    }
}
