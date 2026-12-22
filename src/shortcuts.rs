//! Keyboard shortcut command table, binding parser/serializer, recorder, effective
//! binding resolver, conflict detector and override builders ported 1:1 from ZCode
//! (`packages/shared/src/shortcutCommands.ts` and `packages/ui/src/shortcuts/*`).
//!
//! All key knowledge stays in this module: bindings are canonical Electron-style
//! strings such as `CmdOrCtrl+Shift+p`, while consumers only deal in command ids.

use std::collections::HashMap;

use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutChannel {
    Window,
    Menu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutScope {
    Global,
    Composer,
}

#[derive(Debug, Clone, Copy)]
pub struct ShortcutCommand {
    pub id: &'static str,
    pub channel: ShortcutChannel,
    pub scope: ShortcutScope,
    pub default_bindings: &'static [&'static str],
    pub label_zh: &'static str,
    pub label_en: &'static str,
}

use ShortcutChannel::{Menu, Window};
use ShortcutScope::{Composer, Global};

/// Exact 26 official ZCode shortcut commands (same order, ids, channels, scopes,
/// defaults and zh/en labels as `packages/shared/src/shortcutCommands.ts:14-107`).
pub const COMMANDS: &[ShortcutCommand] = &[
    ShortcutCommand {
        id: "openCommandCenter",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+k", "CmdOrCtrl+Shift+p"],
        label_zh: "打开命令中心",
        label_en: "Open Command Center",
    },
    ShortcutCommand {
        id: "openSettings",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+,"],
        label_zh: "打开设置",
        label_en: "Open Settings",
    },
    ShortcutCommand {
        id: "findInTask",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+f"],
        label_zh: "任务内查找",
        label_en: "Find in Task",
    },
    ShortcutCommand {
        id: "toggleSidebar",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+b"],
        label_zh: "切换左侧栏",
        label_en: "Toggle Sidebar",
    },
    ShortcutCommand {
        id: "switchTheme",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+Shift+l"],
        label_zh: "切换深色/浅色主题",
        label_en: "Toggle Light/Dark Theme",
    },
    ShortcutCommand {
        id: "toggleTerminal",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+j"],
        label_zh: "切换终端",
        label_en: "Toggle Terminal",
    },
    ShortcutCommand {
        id: "toggleSidePane",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+Alt+b"],
        label_zh: "切换右侧面板",
        label_en: "Toggle Side Pane",
    },
    ShortcutCommand {
        id: "toggleSidePaneFullView",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+Shift+f"],
        label_zh: "进入或退出全视图",
        label_en: "Enter or Exit Full View",
    },
    ShortcutCommand {
        id: "previousConversation",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+Shift+["],
        label_zh: "上一个任务",
        label_en: "Previous Task",
    },
    ShortcutCommand {
        id: "nextConversation",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+Shift+]"],
        label_zh: "下一个任务",
        label_en: "Next Task",
    },
    ShortcutCommand {
        id: "navigateBack",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+["],
        label_zh: "后退",
        label_en: "Navigate Back",
    },
    ShortcutCommand {
        id: "navigateForward",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+]"],
        label_zh: "前进",
        label_en: "Navigate Forward",
    },
    ShortcutCommand {
        id: "openModelMenu",
        channel: Window,
        scope: Global,
        default_bindings: &["Ctrl+m"],
        label_zh: "打开模型菜单",
        label_en: "Open Model Menu",
    },
    ShortcutCommand {
        id: "cycleSessionMode",
        channel: Window,
        scope: Global,
        default_bindings: &["Ctrl+Shift+m"],
        label_zh: "切换会话模式",
        label_en: "Cycle Session Mode",
    },
    ShortcutCommand {
        id: "cycleThoughtLevel",
        channel: Window,
        scope: Global,
        default_bindings: &["Ctrl+t"],
        label_zh: "切换思考深度",
        label_en: "Cycle Thought Level",
    },
    ShortcutCommand {
        id: "newTask",
        channel: Menu,
        scope: Global,
        default_bindings: &["CmdOrCtrl+n"],
        label_zh: "新建任务",
        label_en: "New Task",
    },
    ShortcutCommand {
        id: "openWorkspace",
        channel: Menu,
        scope: Global,
        default_bindings: &["CmdOrCtrl+o"],
        label_zh: "打开工作区",
        label_en: "Open Workspace",
    },
    ShortcutCommand {
        id: "closeActiveContext",
        channel: Menu,
        scope: Global,
        default_bindings: &["CmdOrCtrl+w"],
        label_zh: "关闭当前上下文",
        label_en: "Close Current Context",
    },
    ShortcutCommand {
        id: "zoomIn",
        channel: Menu,
        scope: Global,
        default_bindings: &["CmdOrCtrl+="],
        label_zh: "放大",
        label_en: "Zoom In",
    },
    ShortcutCommand {
        id: "zoomOut",
        channel: Menu,
        scope: Global,
        default_bindings: &["CmdOrCtrl+-"],
        label_zh: "缩小",
        label_en: "Zoom Out",
    },
    ShortcutCommand {
        id: "resetZoom",
        channel: Menu,
        scope: Global,
        default_bindings: &["CmdOrCtrl+0"],
        label_zh: "恢复缩放",
        label_en: "Reset Zoom",
    },
    ShortcutCommand {
        id: "composerSend",
        channel: Window,
        scope: Composer,
        default_bindings: &["Enter"],
        label_zh: "发送消息",
        label_en: "Send Message",
    },
    ShortcutCommand {
        id: "composerInsertNewline",
        channel: Window,
        scope: Composer,
        default_bindings: &["Shift+Enter"],
        label_zh: "输入框换行",
        label_en: "Insert Newline in Composer",
    },
    ShortcutCommand {
        id: "toggleInterfaceMode",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+Shift+u"],
        label_zh: "切换编程/办公模式",
        label_en: "Toggle coding/office mode",
    },
    ShortcutCommand {
        id: "openOnboarding",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+Shift+o"],
        label_zh: "显示/隐藏新用户引导",
        label_en: "Toggle onboarding",
    },
    ShortcutCommand {
        id: "toggleVoiceInput",
        channel: Window,
        scope: Global,
        default_bindings: &["CmdOrCtrl+Shift+d"],
        label_zh: "开始或结束语音输入",
        label_en: "Start or Stop Voice Input",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordError {
    NoModifier,
    UnsupportedKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordOutcome {
    Pending,
    Binding(String),
    Invalid(RecordError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictResult {
    None,
    Duplicate,
    Reserved,
    Occupied { owner_id: &'static str },
}

pub fn is_mac() -> bool {
    cfg!(target_os = "macos")
}

pub fn find_command(id: &str) -> Option<&'static ShortcutCommand> {
    COMMANDS.iter().find(|command| command.id == id)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedBinding {
    cmd_or_ctrl: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
    alt_gr: bool,
    key: String,
}

fn is_named_shortcut_key(raw: &str) -> bool {
    matches!(
        raw,
        "F1" | "F2"
            | "F3"
            | "F4"
            | "F5"
            | "F6"
            | "F7"
            | "F8"
            | "F9"
            | "F10"
            | "F11"
            | "F12"
            | "ArrowUp"
            | "ArrowDown"
            | "ArrowLeft"
            | "ArrowRight"
            | "Home"
            | "End"
            | "PageUp"
            | "PageDown"
            | "Delete"
            | "Insert"
            | "Enter"
    )
}

fn is_allowed_single_char(ch: char) -> bool {
    ch.is_ascii_lowercase()
        || ch.is_ascii_digit()
        || matches!(
            ch,
            '[' | ']' | '=' | '-' | ',' | '.' | '/' | ';' | '\'' | '\\' | '`'
        )
}

fn normalize_shortcut_key(raw: &str) -> Option<String> {
    let aliased = match raw {
        "Plus" | "Equal" => "=",
        "Minus" => "-",
        _ => raw,
    };
    let mut chars = aliased.chars();
    let first = chars.next()?;
    if chars.next().is_none() && is_allowed_single_char(first) {
        return Some(aliased.to_string());
    }
    if is_named_shortcut_key(aliased) {
        return Some(aliased.to_string());
    }
    None
}

fn parse_shortcut_binding(binding: &str) -> Option<ParsedBinding> {
    let mut tokens: Vec<&str> = binding.split('+').collect();
    let key_token = tokens.pop()?;
    if key_token.is_empty() {
        return None;
    }
    let mut parsed = ParsedBinding {
        cmd_or_ctrl: false,
        ctrl: false,
        alt: false,
        shift: false,
        alt_gr: false,
        key: String::new(),
    };
    for token in tokens {
        let slot = match token {
            "CmdOrCtrl" => &mut parsed.cmd_or_ctrl,
            "Ctrl" => &mut parsed.ctrl,
            "Alt" => &mut parsed.alt,
            "Shift" => &mut parsed.shift,
            "AltGr" => &mut parsed.alt_gr,
            _ => return None,
        };
        if *slot {
            return None;
        }
        *slot = true;
    }
    parsed.key = normalize_shortcut_key(key_token)?;
    Some(parsed)
}

fn serialize_parsed_binding(parsed: &ParsedBinding) -> Option<String> {
    let key = normalize_shortcut_key(&parsed.key)?;
    let mut parts: Vec<&str> = Vec::new();
    if parsed.cmd_or_ctrl {
        parts.push("CmdOrCtrl");
    }
    if parsed.ctrl {
        parts.push("Ctrl");
    }
    if parsed.alt {
        parts.push("Alt");
    }
    if parsed.shift {
        parts.push("Shift");
    }
    if parsed.alt_gr {
        parts.push("AltGr");
    }
    parts.push(&key);
    Some(parts.join("+"))
}

fn canonical_shortcut_binding_key(binding: &str, mac: bool) -> Option<String> {
    let parsed = parse_shortcut_binding(binding)?;
    let bit = |value: bool| if value { '1' } else { '0' };
    if mac {
        let primary = parsed.cmd_or_ctrl || parsed.alt_gr;
        let alt = parsed.alt || parsed.alt_gr;
        Some(format!(
            "{}{}{}{}:{}",
            bit(primary),
            bit(parsed.ctrl),
            bit(alt),
            bit(parsed.shift),
            parsed.key
        ))
    } else {
        let primary = parsed.cmd_or_ctrl || parsed.ctrl || parsed.alt_gr;
        let alt = parsed.alt || parsed.alt_gr;
        Some(format!(
            "{}{}{}:{}",
            bit(primary),
            bit(alt),
            bit(parsed.shift),
            parsed.key
        ))
    }
}

fn unshifted_symbol(ch: char) -> Option<char> {
    match ch {
        '!' => Some('1'),
        '@' => Some('2'),
        '#' => Some('3'),
        '$' => Some('4'),
        '%' => Some('5'),
        '^' => Some('6'),
        '&' => Some('7'),
        '*' => Some('8'),
        '(' => Some('9'),
        ')' => Some('0'),
        '_' => Some('-'),
        '+' => Some('='),
        '{' => Some('['),
        '}' => Some(']'),
        '|' => Some('\\'),
        ':' => Some(';'),
        '"' => Some('\''),
        '<' => Some(','),
        '>' => Some('.'),
        '?' => Some('/'),
        '~' => Some('`'),
        _ => None,
    }
}

fn normalize_event_char(ch: char) -> Option<char> {
    let mapped = unshifted_symbol(ch).unwrap_or(ch);
    if mapped.is_ascii_uppercase() {
        Some(mapped.to_ascii_lowercase())
    } else if is_allowed_single_char(mapped) {
        Some(mapped)
    } else {
        None
    }
}

fn event_record_key(key: &rune::Key) -> Option<String> {
    match key {
        rune::Key::Text(text) => {
            let mut chars = text.chars();
            let first = chars.next()?;
            if chars.next().is_none() {
                normalize_event_char(first).map(|ch| ch.to_string())
            } else if is_named_shortcut_key(text) {
                Some(text.clone())
            } else {
                None
            }
        }
        rune::Key::Command(ch) => normalize_event_char(*ch).map(|ch| ch.to_string()),
        rune::Key::Function(n) if (1..=12).contains(n) => Some(format!("F{n}")),
        rune::Key::Enter => Some("Enter".to_string()),
        rune::Key::Delete => Some("Delete".to_string()),
        rune::Key::Insert => Some("Insert".to_string()),
        rune::Key::Home => Some("Home".to_string()),
        rune::Key::End => Some("End".to_string()),
        rune::Key::PageUp => Some("PageUp".to_string()),
        rune::Key::PageDown => Some("PageDown".to_string()),
        rune::Key::Left => Some("ArrowLeft".to_string()),
        rune::Key::Right => Some("ArrowRight".to_string()),
        rune::Key::Up => Some("ArrowUp".to_string()),
        rune::Key::Down => Some("ArrowDown".to_string()),
        _ => None,
    }
}

type EventMods = (bool, bool, bool, bool);

/// Convert Rune modifier flags into ZCode's browser-style (meta, ctrl, alt, shift).
fn event_modifiers(ev: &rune::KeyEvent, mac: bool) -> EventMods {
    let m = ev.mods;
    if mac {
        (m.logo || m.cmd, m.ctrl, m.alt, m.shift)
    } else {
        (m.logo, m.ctrl || m.cmd, m.alt, m.shift)
    }
}

fn event_key_matches(ev: &rune::KeyEvent, key: &str) -> bool {
    match &ev.key {
        rune::Key::Text(text) => {
            if text == key {
                return true;
            }
            let mut chars = text.chars();
            let Some(first) = chars.next() else {
                return false;
            };
            if chars.next().is_some() {
                return false;
            }
            normalize_event_char(first).is_some_and(|ch| {
                let mut key_chars = key.chars();
                key_chars.next() == Some(ch) && key_chars.next().is_none()
            })
        }
        rune::Key::Command(ch) => normalize_event_char(*ch).is_some_and(|ch| {
            let mut key_chars = key.chars();
            key_chars.next() == Some(ch) && key_chars.next().is_none()
        }),
        rune::Key::Function(n) => format!("F{n}") == key,
        rune::Key::Enter => key == "Enter",
        rune::Key::Delete => key == "Delete",
        rune::Key::Insert => key == "Insert",
        rune::Key::Home => key == "Home",
        rune::Key::End => key == "End",
        rune::Key::PageUp => key == "PageUp",
        rune::Key::PageDown => key == "PageDown",
        rune::Key::Left => key == "ArrowLeft",
        rune::Key::Right => key == "ArrowRight",
        rune::Key::Up => key == "ArrowUp",
        rune::Key::Down => key == "ArrowDown",
        _ => false,
    }
}

fn modifiers_match(parsed: &ParsedBinding, ev: &rune::KeyEvent, mac: bool) -> bool {
    let (meta, ctrl, alt, shift) = event_modifiers(ev, mac);
    let want_primary_or_ctrl = parsed.alt_gr || parsed.cmd_or_ctrl || (!mac && parsed.ctrl);
    let want_ctrl = !parsed.alt_gr && !parsed.cmd_or_ctrl && parsed.ctrl && mac;
    let want_alt = parsed.alt_gr || parsed.alt;

    if !want_primary_or_ctrl && !want_ctrl && (meta || ctrl) {
        return false;
    }
    if want_primary_or_ctrl {
        let ok = if mac { meta && !ctrl } else { ctrl && !meta };
        if !ok {
            return false;
        }
    }
    if want_ctrl && (!ctrl || meta) {
        return false;
    }
    if want_alt != alt {
        return false;
    }
    parsed.shift == shift
}

/// Record a Rune key event into a canonical binding string using ZCode's recording rules.
pub fn record_shortcut_from_key_event(ev: &rune::KeyEvent, mac: bool) -> RecordOutcome {
    if matches!(ev.key, rune::Key::Modifier { .. }) {
        return RecordOutcome::Pending;
    }
    let Some(raw_key) = event_record_key(&ev.key) else {
        return RecordOutcome::Invalid(RecordError::UnsupportedKey);
    };
    let Some(key) = normalize_shortcut_key(&raw_key) else {
        return RecordOutcome::Invalid(RecordError::UnsupportedKey);
    };
    let (meta, ctrl, alt, shift) = event_modifiers(ev, mac);
    let has_modifier = meta || ctrl || alt || shift;
    let named_key = key.chars().count() > 1;
    if !has_modifier && !named_key {
        return RecordOutcome::Invalid(RecordError::NoModifier);
    }
    let parsed = ParsedBinding {
        cmd_or_ctrl: if mac { meta && !ctrl } else { ctrl && !meta },
        ctrl: if mac { ctrl && !meta } else { false },
        alt,
        shift,
        alt_gr: false,
        key,
    };
    if (meta || ctrl) && !parsed.cmd_or_ctrl && !parsed.ctrl {
        return RecordOutcome::Invalid(RecordError::UnsupportedKey);
    }
    match serialize_parsed_binding(&parsed) {
        Some(binding) => RecordOutcome::Binding(binding),
        None => RecordOutcome::Invalid(RecordError::UnsupportedKey),
    }
}

/// Match a Rune key event against a binding string with exact modifier matching.
pub fn matches_binding(ev: &rune::KeyEvent, binding: &str, mac: bool) -> bool {
    let Some(parsed) = parse_shortcut_binding(binding) else {
        return false;
    };
    if !modifiers_match(&parsed, ev, mac) {
        return false;
    }
    event_key_matches(ev, &parsed.key)
}

/// Format a binding into per-key display tokens (macOS symbols or Windows/Linux words).
pub fn format_binding_parts(binding: &str, mac: bool) -> Vec<String> {
    let Some(parsed) = parse_shortcut_binding(binding) else {
        return vec![binding.to_string()];
    };
    let display_key = if parsed.key == "=" {
        "+".to_string()
    } else if parsed.key.chars().count() == 1 {
        parsed.key.to_ascii_uppercase()
    } else {
        parsed.key.clone()
    };
    let mut parts = Vec::new();
    if mac {
        if parsed.alt_gr {
            parts.push("⌃".to_string());
            parts.push("⌥".to_string());
        } else {
            if parsed.ctrl {
                parts.push("⌃".to_string());
            }
            if parsed.alt {
                parts.push("⌥".to_string());
            }
        }
        if parsed.shift {
            parts.push("⇧".to_string());
        }
        if parsed.cmd_or_ctrl {
            parts.push("⌘".to_string());
        }
        parts.push(display_key);
    } else {
        if parsed.cmd_or_ctrl || parsed.ctrl {
            parts.push("Ctrl".to_string());
        }
        if parsed.alt_gr || parsed.alt {
            parts.push("Alt".to_string());
        }
        if parsed.shift {
            parts.push("Shift".to_string());
        }
        parts.push(display_key);
    }
    parts
}

pub fn format_binding_label(binding: &str, mac: bool) -> String {
    let parts = format_binding_parts(binding, mac);
    let separator = if mac { " " } else { "+" };
    parts.join(separator)
}

fn overrides_map(value: &Value) -> Option<&Map<String, Value>> {
    let object = value.as_object()?;
    if let Some(inner) = object.get("shortcutBindings") {
        return inner.as_object();
    }
    Some(object)
}

fn clone_override_map(value: &Value) -> Map<String, Value> {
    overrides_map(value).cloned().unwrap_or_default()
}

fn resolve_effective_bindings_impl(
    overrides: &Value,
    mac: bool,
) -> HashMap<&'static str, Vec<String>> {
    let object = overrides_map(overrides);
    let mut explicit: HashMap<&'static str, Vec<String>> = HashMap::new();
    if let Some(map) = object {
        for entry in COMMANDS {
            let Some(value) = map.get(entry.id) else {
                continue;
            };
            let Some(array) = value.as_array() else {
                continue;
            };
            let raw_len = array.len();
            let mut valid = Vec::new();
            for item in array {
                if let Some(binding) = item.as_str() {
                    if parse_shortcut_binding(binding).is_some() {
                        valid.push(binding.to_string());
                    }
                }
            }
            if raw_len > 0 && valid.is_empty() {
                continue;
            }
            explicit.insert(entry.id, valid);
        }
    }

    let mut effective: HashMap<&'static str, Vec<String>> = HashMap::new();
    for entry in COMMANDS {
        if let Some(own) = explicit.get(entry.id) {
            effective.insert(entry.id, own.clone());
            continue;
        }
        if entry.channel == Menu || explicit.is_empty() {
            effective.insert(
                entry.id,
                entry
                    .default_bindings
                    .iter()
                    .map(|binding| (*binding).to_string())
                    .collect(),
            );
            continue;
        }
        let kept: Vec<String> = entry
            .default_bindings
            .iter()
            .filter(|binding| !is_taken_by_other_explicit(entry, binding, &explicit, mac))
            .map(|binding| (*binding).to_string())
            .collect();
        effective.insert(entry.id, kept);
    }
    effective
}

fn is_taken_by_other_explicit(
    entry: &ShortcutCommand,
    binding: &str,
    explicit: &HashMap<&'static str, Vec<String>>,
    mac: bool,
) -> bool {
    let Some(key) = canonical_shortcut_binding_key(binding, mac) else {
        return false;
    };
    for other in COMMANDS {
        if other.id == entry.id || other.scope != entry.scope {
            continue;
        }
        if let Some(other_bindings) = explicit.get(other.id) {
            if other_bindings.iter().any(|candidate| {
                canonical_shortcut_binding_key(candidate, mac).as_deref() == Some(key.as_str())
            }) {
                return true;
            }
        }
    }
    false
}

pub fn resolve_effective_bindings(overrides: &Value) -> HashMap<&'static str, Vec<String>> {
    resolve_effective_bindings_impl(overrides, is_mac())
}

const RESERVED_EDIT_KEYS: [&str; 9] = ["c", "v", "x", "z", "a", "y", "s", "p", "l"];
const RESERVED_EXTRA_BINDINGS: [&str; 6] = [
    "CmdOrCtrl+Shift+z",
    "CmdOrCtrl+r",
    "CmdOrCtrl+Shift+r",
    "CmdOrCtrl+Shift+i",
    "CmdOrCtrl+Shift+j",
    "CmdOrCtrl+Shift+c",
];
const FUNCTION_KEYS: [&str; 12] = [
    "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
];
const RESERVED_NAMED_KEYS: [&str; 5] = ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Enter"];

fn canonical_matches(binding: &str, canonical_key: &str, mac: bool) -> bool {
    canonical_shortcut_binding_key(binding, mac).as_deref() == Some(canonical_key)
}

fn is_reserved_canonical(canonical_key: &str, mac: bool) -> bool {
    for key in RESERVED_EDIT_KEYS {
        if canonical_matches(&format!("CmdOrCtrl+{key}"), canonical_key, mac) {
            return true;
        }
    }
    for binding in RESERVED_EXTRA_BINDINGS {
        if canonical_matches(binding, canonical_key, mac) {
            return true;
        }
    }
    for function_key in FUNCTION_KEYS {
        if canonical_matches(function_key, canonical_key, mac)
            || canonical_matches(&format!("CmdOrCtrl+{function_key}"), canonical_key, mac)
            || canonical_matches(
                &format!("CmdOrCtrl+Shift+{function_key}"),
                canonical_key,
                mac,
            )
        {
            return true;
        }
    }
    for named in RESERVED_NAMED_KEYS {
        if canonical_matches(named, canonical_key, mac) {
            return true;
        }
    }
    false
}

fn compute_conflict(
    command_id: &str,
    binding: &str,
    overrides: &Value,
    mac: bool,
    include_duplicate: bool,
    menu_channel_reserved: bool,
) -> ConflictResult {
    let command_scope = find_command(command_id)
        .map(|command| command.scope)
        .unwrap_or(Global);
    let new_key = canonical_shortcut_binding_key(binding, mac);
    let effective = resolve_effective_bindings_impl(overrides, mac);

    if include_duplicate {
        if let Some(new_key) = &new_key {
            if let Some(own) = effective.get(command_id) {
                if own.iter().any(|candidate| {
                    canonical_shortcut_binding_key(candidate, mac).as_deref()
                        == Some(new_key.as_str())
                }) {
                    return ConflictResult::Duplicate;
                }
            }
        }
    }

    if mac && binding == "CmdOrCtrl+m" {
        return ConflictResult::Reserved;
    }
    if command_scope == Global {
        if let Some(key) = &new_key {
            if is_reserved_canonical(key, mac) {
                return ConflictResult::Reserved;
            }
        }
    }

    for entry in COMMANDS {
        if entry.id == command_id || entry.scope != command_scope {
            continue;
        }
        let Some(bindings) = effective.get(entry.id) else {
            continue;
        };
        for candidate in bindings {
            let candidate_key = canonical_shortcut_binding_key(candidate, mac);
            if new_key.is_some() && candidate_key == new_key {
                if menu_channel_reserved && entry.channel == Menu {
                    return ConflictResult::Reserved;
                }
                return ConflictResult::Occupied { owner_id: entry.id };
            }
        }
    }
    ConflictResult::None
}

/// Check whether `binding` can be assigned to `command_id`.
pub fn check_conflict(
    command_id: &str,
    binding: &str,
    overrides: &Value,
    mac: bool,
) -> ConflictResult {
    compute_conflict(command_id, binding, overrides, mac, true, false)
}

fn strings_to_value(bindings: &[String]) -> Value {
    Value::Array(bindings.iter().cloned().map(Value::String).collect())
}

/// Build overrides after recording a binding: replace at `binding_index`, or append
/// to the effective list when `None` (unassigned placeholder / new binding).
pub fn build_overrides_after_replace(
    overrides: &Value,
    command_id: &str,
    binding_index: Option<usize>,
    new_binding: &str,
) -> Value {
    let mac = is_mac();
    let effective = resolve_effective_bindings_impl(overrides, mac);
    let mut next = clone_override_map(overrides);
    let mut bindings = effective.get(command_id).cloned().unwrap_or_default();
    match binding_index {
        Some(index) => {
            if let Some(slot) = bindings.get_mut(index) {
                *slot = new_binding.to_string();
            }
        }
        None => bindings.push(new_binding.to_string()),
    }
    next.insert(command_id.to_string(), strings_to_value(&bindings));
    Value::Object(next)
}

/// Build overrides after confirming a steal: write the new binding on the target
/// command and remove canonical-equal bindings from other same-scope commands
/// (possibly leaving an explicit empty array = unassigned).
pub fn build_overrides_after_steal(
    overrides: &Value,
    command_id: &str,
    binding_index: Option<usize>,
    new_binding: &str,
) -> Value {
    let mac = is_mac();
    let new_key = canonical_shortcut_binding_key(new_binding, mac);
    let effective = resolve_effective_bindings_impl(overrides, mac);
    let command_scope = find_command(command_id)
        .map(|command| command.scope)
        .unwrap_or(Global);
    let mut next = clone_override_map(overrides);
    let mut target_bindings = effective.get(command_id).cloned().unwrap_or_default();
    match binding_index {
        Some(index) => {
            if let Some(slot) = target_bindings.get_mut(index) {
                *slot = new_binding.to_string();
            }
        }
        None => target_bindings.push(new_binding.to_string()),
    }
    next.insert(command_id.to_string(), strings_to_value(&target_bindings));

    for entry in COMMANDS {
        if entry.id == command_id || entry.scope != command_scope {
            continue;
        }
        let current = effective.get(entry.id).cloned().unwrap_or_default();
        let remaining: Vec<String> = current
            .iter()
            .filter(|binding| {
                let candidate = canonical_shortcut_binding_key(binding, mac);
                new_key.is_none() || candidate != new_key
            })
            .cloned()
            .collect();
        if remaining.len() != current.len() {
            next.insert(entry.id.to_string(), strings_to_value(&remaining));
        }
    }
    Value::Object(next)
}

/// Restore default bindings by removing the command's override entry. Returns
/// `Err(owner_id)` when the command's default binding is occupied by another command.
pub fn build_overrides_after_clear(
    overrides: &Value,
    command_id: &str,
) -> Result<Value, &'static str> {
    let mac = is_mac();
    let mut next = clone_override_map(overrides);
    let has_override = overrides_map(overrides).is_some_and(|map| map.contains_key(command_id));
    if !has_override {
        return Ok(Value::Object(next));
    }
    if let Some(command) = find_command(command_id) {
        if let Some(default_binding) = command.default_bindings.first() {
            if let ConflictResult::Occupied { owner_id } =
                compute_conflict(command_id, default_binding, overrides, mac, false, false)
            {
                return Err(owner_id);
            }
        }
    }
    next.remove(command_id);
    Ok(Value::Object(next))
}

/// Clear a command's shortcut to explicit unassigned (`[]`) instead of
/// restoring defaults. The explicit empty array suppresses the default bindings.
pub fn build_overrides_after_unassign(overrides: &Value, command_id: &str) -> Value {
    let mut next = clone_override_map(overrides);
    next.insert(command_id.to_string(), Value::Array(Vec::new()));
    Value::Object(next)
}

/// Whether two binding strings are the same physical shortcut on this platform.
pub fn is_same_binding(a: &str, b: &str) -> bool {
    let mac = is_mac();
    match (
        canonical_shortcut_binding_key(a, mac),
        canonical_shortcut_binding_key(b, mac),
    ) {
        (Some(key_a), Some(key_b)) => key_a == key_b,
        _ => false,
    }
}

/// Formatted label for a command's primary effective binding, or empty when unassigned.
pub fn primary_label(command_id: &str, overrides: &Value, mac: bool) -> String {
    let effective = resolve_effective_bindings_impl(overrides, mac);
    effective
        .get(command_id)
        .and_then(|bindings| bindings.first())
        .map(|binding| format_binding_label(binding, mac))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Key, KeyEvent, Modifier, Mods};
    use serde_json::json;

    fn key_event(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods }
    }

    #[test]
    fn command_table_and_effective_resolution_match_zcode() {
        assert_eq!(COMMANDS.len(), 26);
        assert_eq!(
            find_command("openCommandCenter").map(|command| command.default_bindings),
            Some(&["CmdOrCtrl+k", "CmdOrCtrl+Shift+p"][..])
        );
        assert_eq!(
            find_command("openModelMenu").unwrap().default_bindings,
            &["Ctrl+m"][..]
        );
        assert_eq!(find_command("composerSend").unwrap().scope, Composer);
        assert_eq!(find_command("newTask").unwrap().channel, Menu);
        assert_eq!(find_command("newTask").unwrap().label_en, "New Task");
        assert_eq!(
            find_command("toggleVoiceInput").unwrap().label_zh,
            "开始或结束语音输入"
        );

        let defaults = resolve_effective_bindings(&json!({}));
        assert_eq!(defaults["toggleTerminal"], vec!["CmdOrCtrl+j".to_string()]);
        assert_eq!(defaults["composerSend"], vec!["Enter".to_string()]);

        let explicit_empty = resolve_effective_bindings(&json!({ "toggleSidebar": [] }));
        assert!(explicit_empty["toggleSidebar"].is_empty());

        let invalid_fallback = resolve_effective_bindings(&json!({ "toggleSidebar": ["NotAKey"] }));
        assert_eq!(
            invalid_fallback["toggleSidebar"],
            vec!["CmdOrCtrl+b".to_string()]
        );

        // An explicit override takes precedence over another command's default binding.
        let yielded = resolve_effective_bindings(&json!({
            "findInTask": ["CmdOrCtrl+Shift+d"],
            "toggleSidebar": []
        }));
        assert!(yielded["toggleVoiceInput"].is_empty());
        assert_eq!(yielded["findInTask"], vec!["CmdOrCtrl+Shift+d".to_string()]);
        // Explicit menu-channel defaults never yield.
        let menu = resolve_effective_bindings(&json!({
            "findInTask": ["CmdOrCtrl+n"]
        }));
        assert_eq!(menu["newTask"], vec!["CmdOrCtrl+n".to_string()]);
    }

    #[test]
    fn recording_matching_conflicts_and_labels_follow_zcode_rules() {
        let ctrl_shift_p = key_event(
            Key::Text("P".to_string()),
            Mods {
                cmd: true,
                ctrl: true,
                shift: true,
                ..Mods::NONE
            },
        );
        assert_eq!(
            record_shortcut_from_key_event(&ctrl_shift_p, false),
            RecordOutcome::Binding("CmdOrCtrl+Shift+p".to_string())
        );
        let mac_cmd_p = key_event(
            Key::Text("p".to_string()),
            Mods {
                cmd: true,
                logo: true,
                shift: true,
                ..Mods::NONE
            },
        );
        assert_eq!(
            record_shortcut_from_key_event(&mac_cmd_p, true),
            RecordOutcome::Binding("CmdOrCtrl+Shift+p".to_string())
        );
        let mac_ctrl_p = key_event(
            Key::Text("p".to_string()),
            Mods {
                ctrl: true,
                ..Mods::NONE
            },
        );
        assert_eq!(
            record_shortcut_from_key_event(&mac_ctrl_p, true),
            RecordOutcome::Binding("Ctrl+p".to_string())
        );
        let shifted_digit = key_event(
            Key::Text("&".to_string()),
            Mods {
                cmd: true,
                ctrl: true,
                shift: true,
                ..Mods::NONE
            },
        );
        assert_eq!(
            record_shortcut_from_key_event(&shifted_digit, false),
            RecordOutcome::Binding("CmdOrCtrl+Shift+7".to_string())
        );
        let bare_f5 = key_event(Key::Function(5), Mods::NONE);
        assert_eq!(
            record_shortcut_from_key_event(&bare_f5, false),
            RecordOutcome::Binding("F5".to_string())
        );
        assert_eq!(
            record_shortcut_from_key_event(
                &key_event(Key::Text("a".to_string()), Mods::NONE),
                false
            ),
            RecordOutcome::Invalid(RecordError::NoModifier)
        );
        assert_eq!(
            record_shortcut_from_key_event(
                &key_event(
                    Key::Modifier {
                        modifier: Modifier::ShiftLeft,
                        pressed: true
                    },
                    Mods::SHIFT
                ),
                false
            ),
            RecordOutcome::Pending
        );

        assert!(matches_binding(&ctrl_shift_p, "CmdOrCtrl+Shift+p", false));
        assert!(!matches_binding(&ctrl_shift_p, "CmdOrCtrl+p", false));
        assert!(is_same_binding("CmdOrCtrl+m", "Ctrl+m"));
        assert!(!is_same_binding("CmdOrCtrl+m", "CmdOrCtrl+Shift+m"));

        assert_eq!(
            format_binding_parts("CmdOrCtrl+Shift+p", true),
            vec!["⇧", "⌘", "P"]
        );
        assert_eq!(
            format_binding_parts("CmdOrCtrl+Alt+Shift+p", false),
            vec!["Ctrl", "Alt", "Shift", "P"]
        );
        assert_eq!(format_binding_label("CmdOrCtrl+=", false), "Ctrl++");
        assert_eq!(primary_label("toggleSidebar", &json!({}), false), "Ctrl+B");
        assert_eq!(primary_label("toggleSidebar", &json!({}), true), "⌘ B");
        assert_eq!(
            primary_label("toggleSidebar", &json!({ "toggleSidebar": [] }), false),
            ""
        );

        assert_eq!(
            check_conflict("findInTask", "CmdOrCtrl+c", &json!({}), false),
            ConflictResult::Reserved
        );
        assert_eq!(
            check_conflict("findInTask", "CmdOrCtrl+b", &json!({}), false),
            ConflictResult::Occupied {
                owner_id: "toggleSidebar"
            }
        );
        assert_eq!(
            check_conflict("toggleSidebar", "CmdOrCtrl+b", &json!({}), false),
            ConflictResult::Duplicate
        );
        assert_eq!(
            check_conflict("findInTask", "CmdOrCtrl+m", &json!({}), true),
            ConflictResult::Reserved
        );
    }

    #[test]
    fn override_builders_replace_steal_and_clear_with_explicit_empty() {
        let replaced =
            build_overrides_after_replace(&json!({}), "openCommandCenter", Some(0), "CmdOrCtrl+x");
        assert_eq!(
            replaced["openCommandCenter"],
            json!(["CmdOrCtrl+x", "CmdOrCtrl+Shift+p"])
        );

        let appended = build_overrides_after_replace(
            &json!({ "toggleVoiceInput": [] }),
            "toggleVoiceInput",
            None,
            "CmdOrCtrl+Shift+v",
        );
        assert_eq!(appended["toggleVoiceInput"], json!(["CmdOrCtrl+Shift+v"]));

        let stolen = build_overrides_after_steal(&json!({}), "findInTask", Some(0), "CmdOrCtrl+b");
        assert_eq!(stolen["findInTask"], json!(["CmdOrCtrl+b"]));
        assert_eq!(stolen["toggleSidebar"], json!([]));
        assert_eq!(stolen["openCommandCenter"], Value::Null);

        let cleared = build_overrides_after_clear(
            &json!({ "toggleSidebar": ["CmdOrCtrl+x"] }),
            "toggleSidebar",
        )
        .expect("default is free");
        assert_eq!(cleared, json!({}));

        let blocked = build_overrides_after_clear(
            &json!({
                "findInTask": ["CmdOrCtrl+b"],
                "toggleSidebar": []
            }),
            "toggleSidebar",
        );
        assert_eq!(blocked, Err("findInTask"));
    }

    #[test]
    fn unassign_overrides_writes_explicit_empty_array() {
        let unassigned = build_overrides_after_unassign(&json!({}), "openSettings");
        assert_eq!(unassigned, json!({ "openSettings": [] }));
        let effective = resolve_effective_bindings(&unassigned);
        assert!(effective["openSettings"].is_empty());

        let preserved = build_overrides_after_unassign(
            &json!({ "toggleSidebar": ["CmdOrCtrl+Alt+x"] }),
            "openSettings",
        );
        assert_eq!(preserved["toggleSidebar"], json!(["CmdOrCtrl+Alt+x"]));
        assert_eq!(preserved["openSettings"], json!([]));
    }
}
