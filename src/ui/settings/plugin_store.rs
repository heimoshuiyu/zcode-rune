//! 1:1 ZCode 4.2.1 Plugin Marketplace page.
//!
//! Exports [`view`], rendering the three store views (`store` / `detail` /
//! `manage`): title/actions header, Public/Community/Personal segmented list
//! with App Plugins, Featured and collapsible category/marketplace groups,
//! full plugin detail (hero, example prompts, component breakdown, info,
//! permissions, UI capability and advanced section), embedded Manage plugins
//! (`capabilities::plugin_view` with back link), uninstall confirmation,
//! Marketplace sources dialog and Add marketplace source dialog.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use rune::{
    Color, Cursor, El, Icon, Key, KeyEvent, ScrollSpec, TextStyle, Transition, Tx, col, el, row,
    text,
};
use rune_kit::{Kit, Loader, ScrollBar, TextInput};
use serde_json::{Value, json};

use crate::icons;
use crate::state::{AppState, SideTabKind};
use crate::theme::ZCodeTokens;

// ── Local icons (not in the shared icon table) ──────────────────────────────

macro_rules! local_icon {
    ($name:ident, $id:literal, $body:literal) => {
        const $name: Icon = Icon {
            name: $id,
            view: 24.0,
            body: concat!(
                "<g fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
                $body,
                "</g>"
            ),
        };
    };
}

local_icon!(
    ICON_STORE,
    "lucide:store",
    r#"<path d="m2 7 4.41-4.41A2 2 0 0 1 7.83 2h8.34a2 2 0 0 1 1.42.59L22 7"/><path d="M4 12v8a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-8"/><path d="M15 22v-4a2 2 0 0 0-2-2h-2a2 2 0 0 0-2 2v4"/><path d="M2 7h20"/><path d="M22 7v3a2 2 0 0 1-2 2 2.7 2.7 0 0 1-1.59-.63.7.7 0 0 0-.82 0A2.7 2.7 0 0 1 16 12a2.7 2.7 0 0 1-1.59-.63.7.7 0 0 0-.82 0A2.7 2.7 0 0 1 12 12a2.7 2.7 0 0 1-1.59-.63.7.7 0 0 0-.82 0A2.7 2.7 0 0 1 8 12a2.7 2.7 0 0 1-1.59-.63.7.7 0 0 0-.82 0A2.7 2.7 0 0 1 4 12a2 2 0 0 1-2-2V7"/>"#
);
local_icon!(
    ICON_CROWN,
    "lucide:crown",
    r#"<path d="M11.562 3.266a.5.5 0 0 1 .876 0L15.39 8.87a1 1 0 0 0 1.516.294L21.183 5.5a.5.5 0 0 1 .798.519l-2.834 10.246a1 1 0 0 1-.956.734H5.81a1 1 0 0 1-.957-.734L2.02 6.02a.5.5 0 0 1 .798-.519l4.276 3.664a1 1 0 0 0 1.516-.294z"/><path d="M5 21h14"/>"#
);
local_icon!(
    ICON_SHIELD_ALERT,
    "lucide:shield-alert",
    r#"<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="M12 8v4"/><path d="M12 16h.01"/>"#
);
local_icon!(
    ICON_POWER,
    "lucide:power",
    r#"<path d="M12 2v10"/><path d="M18.4 6.6a9 9 0 1 1-12.77.04"/>"#
);
local_icon!(
    ICON_SERVER,
    "lucide:server",
    r#"<rect width="20" height="8" x="2" y="2" rx="2" ry="2"/><rect width="20" height="8" x="2" y="14" rx="2" ry="2"/><line x1="6" x2="6.01" y1="6" y2="6"/><line x1="6" x2="6.01" y1="18" y2="18"/>"#
);
local_icon!(
    ICON_WAND_SPARKLES,
    "lucide:wand-sparkles",
    r#"<path d="m21.64 3.64-1.28-1.28a1.21 1.21 0 0 0-1.72 0L2.36 18.64a1.21 1.21 0 0 0 0 1.72l1.28 1.28a1.2 1.2 0 0 0 1.72 0L21.64 5.36a1.2 1.2 0 0 0 0-1.72"/><path d="m14 7 3 3"/><path d="M5 6v4"/><path d="M19 14v4"/><path d="M10 2v2"/><path d="M7 8H3"/><path d="M21 16h-4"/><path d="M11 3H9"/>"#
);
local_icon!(
    ICON_MESSAGES_SQUARE,
    "lucide:messages-square",
    r#"<path d="M14 9a2 2 0 0 1-2 2H6l-4 4V4a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2z"/><path d="M18 9h2a2 2 0 0 1 2 2v11l-4-4h-6a2 2 0 0 1-2-2v-1"/>"#
);

thread_local! {
    static ADD_MENU_OPEN: Cell<bool> = const { Cell::new(false) };
    static ADD_SOURCE_OPEN: Cell<bool> = const { Cell::new(false) };
    static ADD_SOURCE_ACK: Cell<bool> = const { Cell::new(false) };
    static ADD_SOURCE_PENDING: Cell<bool> = const { Cell::new(false) };
    static FORCE_PERSONAL: Cell<bool> = const { Cell::new(false) };
    static HERO_PREVIEW_OPEN: Cell<bool> = const { Cell::new(false) };
    static ADVANCED_OPEN: Cell<bool> = const { Cell::new(false) };
    static DETAIL_MENU_OPEN: Cell<bool> = const { Cell::new(false) };
    static CARD_MENU_OPEN: RefCell<Option<String>> = RefCell::new(None);
    static UNINSTALL_PENDING: RefCell<Option<String>> = RefCell::new(None);
}

const OFFICIAL_MARKETPLACE_ID: &str = "zcode-plugins-official";
const CLAUDE_MARKETPLACE_ID: &str = "claude-plugins-official";
const RETIRED_PLUGINS: &[&str] = &["restore-legacy-sessions@zcode-plugins-official"];
const CATEGORY_VISIBLE_LIMIT: usize = 6;

// ── Locale / small helpers ──────────────────────────────────────────────────

fn is_zh(s: &AppState) -> bool {
    matches!(s.locale, crate::i18n::Locale::ZhCn)
}

fn l(s: &AppState, zh: &str, en: &str) -> String {
    if is_zh(s) {
        zh.to_string()
    } else {
        en.to_string()
    }
}

fn replace_token(template: &str, name: &str, value: &str) -> String {
    template.replace(&format!("{{{name}}}"), value)
}

fn two_column_grid() -> bool {
    rune::memo::window_width().map_or(true, |width| width >= 940.0)
}

fn base_relaxed(t: &ZCodeTokens) -> TextStyle {
    TextStyle {
        line_height: 22.0,
        ..t.typography().base
    }
}

fn lg_medium(t: &ZCodeTokens) -> TextStyle {
    TextStyle {
        weight: 500.0,
        ..t.typography().lg
    }
}

fn lg_semibold(t: &ZCodeTokens) -> TextStyle {
    TextStyle {
        weight: 600.0,
        ..t.typography().lg
    }
}

fn caption_style(t: &ZCodeTokens) -> TextStyle {
    TextStyle {
        line_height: 20.0,
        ..t.typography().caption
    }
}

fn text_ui_xl(t: &ZCodeTokens) -> TextStyle {
    TextStyle {
        weight: 600.0,
        tracking: -0.2,
        ..t.typography().xl
    }
}

fn text_ui_xl_medium(t: &ZCodeTokens) -> TextStyle {
    TextStyle {
        weight: 500.0,
        tracking: -0.2,
        ..t.typography().xl
    }
}

// ── JSON helpers ────────────────────────────────────────────────────────────

fn field_str<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn field_arr<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn data_payload<'a>(data: &'a Value) -> &'a Value {
    data.get("result")
        .filter(|inner| inner.is_object())
        .unwrap_or(data)
}

fn containers_of(value: Option<&Value>) -> Vec<&Value> {
    let mut out = Vec::new();
    if let Some(v) = value {
        if v.is_object() {
            out.push(v);
            for key in ["listing", "info", "summary", "installedMeta", "manifest"] {
                if let Some(sub) = v.get(key).filter(|inner| inner.is_object()) {
                    out.push(sub);
                }
            }
        }
    }
    out
}

fn pick_str(cands: &[&Value], keys: &[&str]) -> String {
    for container in cands {
        for key in keys {
            if let Some(value) = container.get(*key) {
                if let Some(text) = value.as_str() {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        return trimmed.to_string();
                    }
                } else if value.is_object() {
                    for inner_key in ["id", "name", "value"] {
                        if let Some(inner) = value.get(inner_key).and_then(Value::as_str) {
                            let trimmed = inner.trim();
                            if !trimmed.is_empty() {
                                return trimmed.to_string();
                            }
                        }
                    }
                }
            }
        }
    }
    String::new()
}

fn pick_value<'a>(cands: &[&'a Value], keys: &[&str]) -> Option<&'a Value> {
    for container in cands {
        for key in keys {
            if let Some(value) = container.get(*key) {
                if !value.is_null() {
                    return Some(value);
                }
            }
        }
    }
    None
}

fn pick_bool(cands: &[&Value], keys: &[&str], fallback: bool) -> bool {
    for container in cands {
        for key in keys {
            if let Some(value) = container.get(*key) {
                if let Some(flag) = value.as_bool() {
                    return flag;
                }
            }
        }
    }
    fallback
}

fn string_array_value(value: Option<&Value>) -> Vec<String> {
    let Some(value) = value else {
        return Vec::new();
    };
    if let Some(items) = value.as_array() {
        return items
            .iter()
            .filter_map(|item| match item {
                Value::String(text) => {
                    let trimmed = text.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_string())
                }
                Value::Object(_) => {
                    let name = ["name", "text", "prompt", "title", "id"]
                        .iter()
                        .find_map(|key| item.get(*key).and_then(Value::as_str))
                        .map(str::trim)
                        .filter(|text| !text.is_empty())?;
                    Some(name.to_string())
                }
                _ => None,
            })
            .collect();
    }
    if let Some(text) = value.as_str() {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return vec![trimmed.to_string()];
        }
    }
    Vec::new()
}

fn collect_strings_recursive(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_strings_recursive(item, out);
            }
        }
        Value::Object(map) => {
            for value in map.values() {
                collect_strings_recursive(value, out);
            }
        }
        _ => {}
    }
}

fn localized_from_value(s: &AppState, value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        let trimmed = text.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_string());
    }
    let obj = value.as_object()?;
    let exact = if is_zh(s) {
        ["zh-CN", "zh"]
    } else {
        ["en-US", "en"]
    };
    for key in exact {
        if let Some(text) = obj.get(key).and_then(Value::as_str) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    let prefix = if is_zh(s) { "zh" } else { "en" };
    for (key, item) in obj {
        let head = key.split(['-', '_']).next().unwrap_or("");
        if head.eq_ignore_ascii_case(prefix) {
            if let Some(text) = item.as_str() {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

fn pick_localized(s: &AppState, cands: &[&Value], base_keys: &[&str], map_keys: &[&str]) -> String {
    for container in cands {
        for key in map_keys {
            if let Some(value) = container.get(*key) {
                if let Some(text) = localized_from_value(s, value) {
                    return text;
                }
            }
        }
    }
    pick_str(cands, base_keys)
}

fn pick_array<'a>(cands: &[&'a Value], keys: &[&str]) -> Vec<Value> {
    for container in cands {
        for key in keys {
            if let Some(items) = container.get(*key).and_then(Value::as_array) {
                return items.clone();
            }
        }
    }
    Vec::new()
}

fn pick_localized_list(
    s: &AppState,
    cands: &[&Value],
    base_keys: &[&str],
    map_keys: &[&str],
) -> Vec<String> {
    for container in cands {
        for key in map_keys {
            if let Some(value) = container.get(*key) {
                if let Some(map) = value.as_object() {
                    let exact = if is_zh(s) {
                        ["zh-CN", "zh"]
                    } else {
                        ["en-US", "en"]
                    };
                    for locale in exact {
                        if let Some(items) = map.get(locale) {
                            let list = string_array_value(Some(items));
                            if !list.is_empty() {
                                return list;
                            }
                        }
                    }
                    let prefix = if is_zh(s) { "zh" } else { "en" };
                    for (locale, items) in map {
                        if locale
                            .split(['-', '_'])
                            .next()
                            .unwrap_or("")
                            .eq_ignore_ascii_case(prefix)
                        {
                            let list = string_array_value(Some(items));
                            if !list.is_empty() {
                                return list;
                            }
                        }
                    }
                }
            }
        }
    }
    for container in cands {
        for key in base_keys {
            if let Some(value) = container.get(*key) {
                let list = string_array_value(Some(value));
                if !list.is_empty() {
                    return list;
                }
            }
        }
    }
    Vec::new()
}

// ── Data model / parsing ────────────────────────────────────────────────────

#[derive(Clone)]
struct MarketplaceInfo {
    id: String,
    name: String,
    url: String,
    last_updated: String,
    featured: Vec<String>,
    refresh_failure: Option<Value>,
    plugin_count: usize,
    removable_override: Option<bool>,
}

impl MarketplaceInfo {
    fn official_rank(&self) -> usize {
        if self.id == OFFICIAL_MARKETPLACE_ID {
            0
        } else if self.id == CLAUDE_MARKETPLACE_ID {
            1
        } else {
            2
        }
    }

    fn removable(&self) -> bool {
        self.removable_override.unwrap_or_else(|| {
            self.id != OFFICIAL_MARKETPLACE_ID && self.id != CLAUDE_MARKETPLACE_ID
        })
    }
}

#[derive(Clone)]
struct PluginItem {
    id: String,
    name: String,
    display_name: String,
    description: String,
    version: String,
    latest_version: String,
    author: String,
    category: String,
    marketplace: String,
    publisher_type: String,
    installed: bool,
    enabled: bool,
    update_available: bool,
    update_status: String,
    restorable: bool,
    orphaned: bool,
    is_ui_app: bool,
    featured: bool,
    hero_url: String,
    example_prompts: Vec<String>,
    permissions: Vec<String>,
    components: Value,
    root_path: String,
    diagnostics: Vec<String>,
    requires_paid_plan: bool,
    extension_summary: Option<Value>,
    regions: Vec<String>,
    ui_surfaces: Vec<String>,
    trust_pending: bool,
    install_blocked: bool,
    search_blob: String,
    raw: Value,
    index: usize,
}

impl PluginItem {
    fn is_public(&self) -> bool {
        self.marketplace == OFFICIAL_MARKETPLACE_ID && self.publisher_type != "community"
    }

    fn is_community(&self) -> bool {
        self.marketplace == OFFICIAL_MARKETPLACE_ID && self.publisher_type == "community"
    }

    fn segment(&self) -> &'static str {
        if self.is_public() {
            "public"
        } else if self.is_community() {
            "community"
        } else {
            "personal"
        }
    }
}

struct StoreDataset {
    items: Vec<PluginItem>,
    marketplaces: Vec<MarketplaceInfo>,
    featured_refs: Vec<String>,
    loading: bool,
    error: Option<String>,
}

fn normalize_category(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "other".to_string();
    }
    let lower = trimmed.to_ascii_lowercase().replace(['_', ' '], "-");
    match lower.as_str() {
        "developer-tools" | "developertools" => "developer-tools".to_string(),
        "productivity" => "productivity".to_string(),
        "utilities" | "guides" => "utilities".to_string(),
        "finance" => "finance".to_string(),
        "legal" => "legal".to_string(),
        "template" | "templates" => "template".to_string(),
        "other" => "other".to_string(),
        _ => trimmed.to_string(),
    }
}

fn category_rank(category: &str) -> (u32, String) {
    match category {
        "productivity" => (0, String::new()),
        "developer-tools" => (1, String::new()),
        "utilities" => (2, String::new()),
        "finance" => (3, String::new()),
        "legal" => (4, String::new()),
        "template" => (5, String::new()),
        "other" => (1000, String::new()),
        other => (100, other.to_ascii_lowercase()),
    }
}

fn category_label(s: &AppState, category: &str) -> String {
    match category {
        "developer-tools" => l(s, "开发者工具", "Developer Tools"),
        "productivity" => l(s, "生产力", "Productivity"),
        "utilities" => l(s, "实用工具", "Utilities"),
        "finance" => l(s, "金融", "Finance"),
        "legal" => l(s, "法律", "Legal"),
        "template" => l(s, "模板", "Templates"),
        "other" => l(s, "其他", "Other"),
        other => {
            let lower = other.to_ascii_lowercase().replace(['_', ' '], "-");
            match lower.as_str() {
                "developer-tools" => l(s, "开发者工具", "Developer Tools"),
                "productivity" => l(s, "生产力", "Productivity"),
                "utilities" | "guides" => l(s, "实用工具", "Utilities"),
                "finance" => l(s, "金融", "Finance"),
                "legal" => l(s, "法律", "Legal"),
                "template" => l(s, "模板", "Templates"),
                "writing" => l(s, "写作", "Writing"),
                "research" => l(s, "研究", "Research"),
                "data" | "data-analysis" | "analytics" => l(s, "数据分析", "Data & Analytics"),
                "media" => l(s, "媒体", "Media"),
                "design" => l(s, "设计", "Design"),
                "automation" | "automations" => l(s, "自动化", "Automation"),
                "integration" | "integrations" => l(s, "集成", "Integrations"),
                "security" => l(s, "安全", "Security"),
                "communication" => l(s, "沟通", "Communication"),
                "marketing" => l(s, "营销", "Marketing"),
                "education" => l(s, "教育", "Education"),
                "lifestyle" => l(s, "生活", "Lifestyle"),
                "operations" => l(s, "运营", "Operations"),
                _ => other.to_string(),
            }
        }
    }
}

fn humanize_slug(raw: &str) -> String {
    let base = raw.split('@').next().unwrap_or(raw).trim();
    if base.is_empty() {
        return raw.to_string();
    }
    let mut out: Vec<String> = Vec::new();
    for word in base.split(['-', '_']).filter(|part| !part.is_empty()) {
        let lower = word.to_ascii_lowercase();
        let mapped = match lower.as_str() {
            "aws" => "AWS".to_string(),
            "mcp" => "MCP".to_string(),
            "zcode" => "ZCode".to_string(),
            "pdf" => "PDF".to_string(),
            "cli" => "CLI".to_string(),
            "ui" => "UI".to_string(),
            _ => {
                let mut chars = lower.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            }
        };
        out.push(mapped);
    }
    if out.is_empty() {
        raw.to_string()
    } else {
        out.join(" ")
    }
}

fn parse_display_name(s: &AppState, cands: &[&Value], name: &str, id: &str) -> String {
    let localized = pick_localized(
        s,
        cands,
        &["displayName", "name"],
        &["displayNameI18n", "displayName_i18n"],
    );
    if !localized.is_empty() {
        // If the only available name is a bare slug, humanize for display.
        if localized == name
            && !localized.contains(' ')
            && localized == localized.to_ascii_lowercase()
            && (localized.contains('-') || localized.contains('_'))
        {
            return humanize_slug(&localized);
        }
        return localized;
    }
    if !name.is_empty() {
        let trimmed = name.trim();
        if !trimmed.contains(' ')
            && trimmed == trimmed.to_ascii_lowercase()
            && (trimmed.contains('-') || trimmed.contains('_'))
        {
            return humanize_slug(trimmed);
        }
        return trimmed.to_string();
    }
    humanize_slug(if id.is_empty() { "plugin" } else { id })
}

fn parse_marketplace_ref(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    match trimmed {
        "official" | "public" => (OFFICIAL_MARKETPLACE_ID.to_string(), String::new()),
        "community" => (OFFICIAL_MARKETPLACE_ID.to_string(), "community".to_string()),
        "personal" => (CLAUDE_MARKETPLACE_ID.to_string(), String::new()),
        "" => (String::new(), String::new()),
        other => (other.to_string(), String::new()),
    }
}

fn parse_marketplaces(s: &AppState, root: &Value) -> Vec<MarketplaceInfo> {
    let mut out: Vec<MarketplaceInfo> = Vec::new();
    let mut push_entries = |entries: &[Value]| {
        for entry in entries {
            if let Some(obj) = entry.as_object() {
                let id = pick_str(&[entry], &["id", "marketplaceId", "sourceId"]);
                if id.is_empty() {
                    continue;
                }
                let name = pick_str(&[entry], &["name", "title"]);
                let url = pick_str(&[entry], &["url", "sourceUrl", "repo"]);
                let last_updated = pick_str(&[entry], &["lastUpdated", "updatedAt", "updated_at"]);
                let featured = string_array_value(entry.get("featured"));
                let refresh_failure = entry
                    .get("refreshFailure")
                    .filter(|v| v.is_object())
                    .cloned();
                let plugin_count = entry
                    .get("pluginCount")
                    .or_else(|| entry.get("plugin_count"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                let removable_override = entry.get("removable").and_then(Value::as_bool);
                let _ = obj;
                if let Some(existing) = out.iter_mut().find(|item| item.id == id) {
                    if !name.is_empty() {
                        existing.name = name;
                    }
                    if !url.is_empty() {
                        existing.url = url;
                    }
                    if !last_updated.is_empty() {
                        existing.last_updated = last_updated;
                    }
                    if !featured.is_empty() {
                        existing.featured = featured;
                    }
                    if refresh_failure.is_some() {
                        existing.refresh_failure = refresh_failure;
                    }
                    if plugin_count > 0 {
                        existing.plugin_count = plugin_count;
                    }
                    if removable_override.is_some() {
                        existing.removable_override = removable_override;
                    }
                } else {
                    out.push(MarketplaceInfo {
                        id,
                        name,
                        url,
                        last_updated,
                        featured,
                        refresh_failure,
                        plugin_count,
                        removable_override,
                    });
                }
            }
        }
    };
    let marketplaces = root.get("marketplaces").and_then(Value::as_array);
    if let Some(entries) = marketplaces {
        push_entries(entries);
    }
    let sources = root
        .get("sources")
        .and_then(Value::as_array)
        .or_else(|| root.get("pluginSources").and_then(Value::as_array));
    if let Some(entries) = sources {
        push_entries(entries);
    }
    let _ = s;
    out
}

fn parse_item(
    s: &AppState,
    catalog: Option<&Value>,
    installed: Option<&Value>,
    index: usize,
    featured_refs: &[String],
) -> Option<PluginItem> {
    let cat_cands = containers_of(catalog);
    let inst_cands = containers_of(installed);
    let mut all_cands: Vec<&Value> = cat_cands.clone();
    all_cands.extend(inst_cands.iter().copied());

    let id = pick_str(&all_cands, &["id", "pluginId", "plugin_id"]);
    if id.is_empty() || RETIRED_PLUGINS.contains(&id.as_str()) {
        return None;
    }
    let name = {
        let raw = pick_str(&cat_cands, &["name", "pluginName"]);
        if raw.is_empty() {
            pick_str(&inst_cands, &["name", "pluginName"])
        } else {
            raw
        }
    };
    let name = if name.is_empty() {
        id.split('@').next().unwrap_or(id.as_str()).to_string()
    } else {
        name
    };
    let display_name = parse_display_name(s, &all_cands, &name, &id);

    let description = {
        let localized = pick_localized(
            s,
            &all_cands,
            &["description"],
            &["descriptionI18n", "description_i18n"],
        );
        if !localized.is_empty() {
            localized
        } else {
            pick_str(&all_cands, &["summary", "subtitle"])
        }
    };

    let raw_marketplace = pick_str(&all_cands, &["marketplaceId", "marketplace", "sourceId"]);
    let source_kind = pick_str(&all_cands, &["source"]);
    let derived_market = id
        .split_once('@')
        .map(|(_, m)| m.to_string())
        .unwrap_or_default();
    let (mut marketplace, mut publisher_type) = if raw_marketplace.is_empty() {
        parse_marketplace_ref(&source_kind)
    } else {
        (raw_marketplace, String::new())
    };
    let explicit_publisher = pick_str(&all_cands, &["publisherType", "publisher_type"]);
    if !explicit_publisher.is_empty() {
        publisher_type = explicit_publisher;
    } else if publisher_type.is_empty()
        && marketplace == OFFICIAL_MARKETPLACE_ID
        && matches!(source_kind.as_str(), "community" | "official")
    {
        publisher_type = source_kind;
    }
    if marketplace.is_empty() {
        marketplace = if derived_market.is_empty() {
            OFFICIAL_MARKETPLACE_ID.to_string()
        } else {
            derived_market
        };
    }

    let info_present = all_cands
        .iter()
        .any(|cand| cand.get("packageStatus").is_some());
    let package_missing = all_cands
        .iter()
        .any(|cand| cand.get("packageStatus").and_then(Value::as_str) == Some("missing"));
    let installed_flag = !package_missing
        && (installed.is_some()
            || pick_bool(&cat_cands, &["installed"], false)
            || pick_bool(&all_cands, &["installedMeta"], false)
            || (info_present && !package_missing));
    let enabled = if inst_cands.is_empty() {
        pick_bool(&cat_cands, &["enabled"], true)
    } else {
        pick_bool(&inst_cands, &["enabled"], true)
    };
    let mut update_status = {
        let from_inst = pick_str(&inst_cands, &["updateStatus", "update_status"]);
        if from_inst.is_empty() {
            pick_str(&cat_cands, &["updateStatus", "update_status"])
        } else {
            from_inst
        }
    };
    let update_available = pick_bool(&inst_cands, &["updateAvailable", "update_available"], false)
        || pick_bool(&cat_cands, &["updateAvailable", "update_available"], false)
        || matches!(
            update_status.as_str(),
            "update-available" | "version-changed"
        );
    if update_status.is_empty() && update_available {
        update_status = "update-available".to_string();
    }
    let latest_version = {
        let from_inst = pick_str(
            &inst_cands,
            &["latestVersion", "latest_version", "availableVersion"],
        );
        if from_inst.is_empty() {
            pick_str(
                &cat_cands,
                &["latestVersion", "latest_version", "availableVersion"],
            )
        } else {
            from_inst
        }
    };
    let version = pick_str(&all_cands, &["version"]);
    let author = {
        let raw_author = pick_str(&all_cands, &["author", "publisher", "developer"]);
        if raw_author.is_empty() {
            for container in &all_cands {
                if let Some(obj) = container.get("author").and_then(Value::as_object) {
                    if let Some(name) = obj.get("name").and_then(Value::as_str) {
                        let trimmed = name.trim();
                        if !trimmed.is_empty() {
                            // fallthrough value captured below
                            let _ = trimmed;
                        }
                    }
                }
            }
        }
        raw_author
    };
    let author = if author.is_empty() {
        let mut found = String::new();
        'outer: for container in &all_cands {
            for key in ["author", "publisher", "developer"] {
                if let Some(obj) = container.get(key).and_then(Value::as_object) {
                    if let Some(name) = obj.get("name").and_then(Value::as_str) {
                        let trimmed = name.trim();
                        if !trimmed.is_empty() {
                            found = trimmed.to_string();
                            break 'outer;
                        }
                    }
                }
            }
        }
        found
    } else {
        author
    };

    let mut categories: Vec<String> = Vec::new();
    for container in &all_cands {
        if let Some(arr) = container.get("categories").and_then(Value::as_array) {
            for item in arr {
                if let Some(text) = item.as_str() {
                    let cat = normalize_category(text);
                    if !cat.is_empty() && !categories.contains(&cat) {
                        categories.push(cat);
                    }
                }
            }
        }
        if let Some(text) = container.get("category").and_then(Value::as_str) {
            let cat = normalize_category(text);
            if !categories.contains(&cat) {
                categories.push(cat);
            }
        }
    }
    let primary_category = categories
        .first()
        .cloned()
        .unwrap_or_else(|| "other".to_string());

    let restorable = pick_bool(&all_cands, &["restorable"], false);
    let orphaned = pick_bool(&all_cands, &["orphaned"], false);
    let featured_flag = pick_bool(&all_cands, &["featured"], false);
    let featured = featured_flag
        || featured_refs.iter().any(|reference| {
            reference == &id
                || reference == &name
                || id.split('@').next() == Some(reference.as_str())
        });

    let mut ui_surfaces: Vec<String> = Vec::new();
    for container in &all_cands {
        for key in ["uiSurfaces", "ui_surfaces", "surfaces"] {
            if let Some(items) = container.get(key).and_then(Value::as_array) {
                for item in items {
                    let title = if let Some(text) = item.as_str() {
                        text.trim().to_string()
                    } else if let Some(obj) = item.as_object() {
                        let localized = item
                            .get("title")
                            .or_else(|| item.get("titleI18n"))
                            .and_then(|value| localized_from_value(s, value))
                            .unwrap_or_default();
                        if !localized.is_empty() {
                            localized
                        } else {
                            ["name", "id"]
                                .iter()
                                .find_map(|k| obj.get(*k).and_then(Value::as_str))
                                .unwrap_or("")
                                .to_string()
                        }
                    } else {
                        String::new()
                    };
                    if !title.is_empty() && !ui_surfaces.contains(&title) {
                        ui_surfaces.push(title);
                    }
                }
            }
        }
    }
    let component_types = pick_array(&all_cands, &["componentTypes", "component_types"]);
    let has_ui_component = component_types.iter().any(|value| {
        value
            .as_str()
            .is_some_and(|text| text.eq_ignore_ascii_case("ui"))
    });
    let is_ui_app = pick_bool(&all_cands, &["isUiApp", "is_ui_app", "uiApp"], false)
        || !ui_surfaces.is_empty()
        || has_ui_component;

    let hero_url = pick_str(&all_cands, &["heroUrl", "hero_url", "heroImage"]);
    let example_prompts = pick_localized_list(
        s,
        &all_cands,
        &["examplePrompts", "example_prompts"],
        &["examplePromptsI18n", "examplePrompts_i18n"],
    );

    let extension_summary = pick_value(&all_cands, &["extensionSummary", "extension_summary"])
        .filter(|value| value.is_object())
        .cloned();

    let mut permissions: Vec<String> = Vec::new();
    for value in pick_array(&all_cands, &["permissions"]) {
        if let Some(text) = value.as_str() {
            let trimmed = text.trim();
            if !trimmed.is_empty() && !permissions.contains(&trimmed.to_string()) {
                permissions.push(trimmed.to_string());
            }
        }
    }
    if let Some(summary) = &extension_summary {
        for value in field_arr(summary, "grants") {
            if let Some(text) = value.as_str() {
                let trimmed = text.trim();
                if !trimmed.is_empty() && !permissions.contains(&trimmed.to_string()) {
                    permissions.push(trimmed.to_string());
                }
            }
        }
    }

    let components = pick_value(&cat_cands, &["components"])
        .or_else(|| pick_value(&inst_cands, &["components"]))
        .cloned()
        .unwrap_or(Value::Null);
    let root_path = pick_str(&all_cands, &["rootPath", "root_path", "installPath"]);
    let mut diagnostics: Vec<String> = Vec::new();
    for value in pick_array(&all_cands, &["diagnostics", "warnings"]) {
        match value {
            Value::String(text) => {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    diagnostics.push(trimmed.to_string());
                }
            }
            Value::Object(_) => {
                let message = pick_str(&[&value], &["message", "text", "detail"]);
                if !message.is_empty() {
                    diagnostics.push(message);
                }
            }
            _ => {}
        }
    }
    let requires_paid_plan = pick_bool(
        &all_cands,
        &["requiresPaidPlan", "requires_paid_plan"],
        false,
    );
    let regions: Vec<String> = string_array_value(pick_value(&all_cands, &["regions"]))
        .into_iter()
        .map(|value| value.to_ascii_lowercase())
        .filter(|value| value == "cn" || value == "global")
        .collect();

    let trust_pending = inst_cands.iter().chain(cat_cands.iter()).any(|container| {
        container
            .get("workspaceTrust")
            .and_then(|value| value.get("state"))
            .and_then(Value::as_str)
            == Some("pending")
            || container.get("trustPending").and_then(Value::as_bool) == Some(true)
            || container.get("trusted").and_then(Value::as_bool) == Some(false)
    });

    let install_blocked = pick_bool(
        &all_cands,
        &[
            "installBlocked",
            "install_blocked",
            "incompatible",
            "requiresUpdate",
        ],
        false,
    ) || extension_summary
        .as_ref()
        .and_then(|summary| summary.get("engines"))
        .and_then(|engines| engines.get("zcode"))
        .and_then(Value::as_str)
        .is_some_and(|range| {
            let trimmed = range.trim();
            !trimmed.is_empty() && !trimmed.contains('*') && trimmed.starts_with('>')
        });

    let mut search_parts: Vec<String> = vec![
        name.clone(),
        id.clone(),
        marketplace.clone(),
        display_name.clone(),
        description.clone(),
        primary_category.clone(),
        author.clone(),
    ];
    search_parts.extend(categories.iter().cloned());
    for container in &all_cands {
        for key in ["displayNameI18n", "descriptionI18n"] {
            if let Some(map) = container.get(key) {
                collect_strings_recursive(map, &mut search_parts);
            }
        }
    }
    let search_blob = search_parts.join(" ").to_lowercase();

    let raw = catalog
        .cloned()
        .or_else(|| installed.cloned())
        .unwrap_or(Value::Null);

    Some(PluginItem {
        id,
        name,
        display_name,
        description,
        version,
        latest_version,
        author,
        category: primary_category,
        marketplace,
        publisher_type,
        installed: installed_flag,
        enabled,
        update_available,
        update_status,
        restorable,
        orphaned,
        is_ui_app,
        featured,
        hero_url,
        example_prompts,
        permissions,
        components,
        root_path,
        diagnostics,
        requires_paid_plan,
        extension_summary,
        regions,
        ui_surfaces,
        trust_pending,
        install_blocked,
        search_blob,
        raw,
        index,
    })
}

fn item_visible_for_region(s: &AppState, item: &PluginItem) -> bool {
    if item.installed || item.regions.is_empty() {
        return true;
    }
    let region = match s.auth.provider.as_deref() {
        Some("zai") => "global",
        Some("zai_cn") | Some("bigmodel") => "cn",
        _ => return true,
    };
    item.regions.iter().any(|value| value == region)
}

fn load_dataset(s: &AppState) -> StoreDataset {
    let mut error = s.m3_error("plugins.list").or_else(|| s.m3_error("plugins"));
    if let Some(message) = error {
        if message.trim().is_empty() {
            error = None;
        }
    }
    let loading = s.m3_is_loading("plugins.list") || s.m3_is_loading("plugins");
    let Some(data) = s.m3_get("plugins") else {
        return StoreDataset {
            items: Vec::new(),
            marketplaces: Vec::new(),
            featured_refs: Vec::new(),
            loading,
            error: error.map(ToOwned::to_owned),
        };
    };
    let root = data_payload(data);
    let mut marketplaces = parse_marketplaces(s, root);
    if let Some(source_data) = s
        .m3_get("pluginSources")
        .or_else(|| s.m3_get("plugins.sources"))
    {
        let payload = data_payload(source_data);
        let extra = parse_marketplaces(s, payload);
        for item in extra {
            if let Some(existing) = marketplaces.iter_mut().find(|entry| entry.id == item.id) {
                if !item.name.is_empty() {
                    existing.name = item.name;
                }
                if !item.url.is_empty() {
                    existing.url = item.url;
                }
                if !item.last_updated.is_empty() {
                    existing.last_updated = item.last_updated;
                }
                existing.featured = item.featured;
                existing.refresh_failure = item.refresh_failure;
                if item.plugin_count > 0 {
                    existing.plugin_count = item.plugin_count;
                }
            } else {
                marketplaces.push(item);
            }
        }
    }
    let mut featured_refs: Vec<String> = string_array_value(root.get("featured"));
    if featured_refs.is_empty() {
        for marketplace in &marketplaces {
            if marketplace.id == OFFICIAL_MARKETPLACE_ID && !marketplace.featured.is_empty() {
                featured_refs = marketplace.featured.clone();
                break;
            }
        }
    }
    if featured_refs.is_empty() {
        for marketplace in &marketplaces {
            if !marketplace.featured.is_empty() {
                featured_refs = marketplace.featured.clone();
                break;
            }
        }
    }

    let installed_list: Vec<Value> = root
        .get("installed")
        .and_then(Value::as_array)
        .or_else(|| root.get("installedPlugins").and_then(Value::as_array))
        .or_else(|| {
            root.get("overview")
                .and_then(|o| o.get("installedPlugins"))
                .and_then(Value::as_array)
        })
        .cloned()
        .unwrap_or_default();
    let catalog_list: Vec<Value> = root
        .get("catalog")
        .and_then(Value::as_array)
        .or_else(|| root.get("availablePlugins").and_then(Value::as_array))
        .or_else(|| {
            root.get("overview")
                .and_then(|o| o.get("availablePlugins"))
                .and_then(Value::as_array)
        })
        .cloned()
        .unwrap_or_default();

    let mut installed_by_id: HashMap<String, Value> = HashMap::new();
    for entry in &installed_list {
        let id = field_str(entry, "id").trim();
        if !id.is_empty() {
            installed_by_id.insert(id.to_string(), entry.clone());
        }
    }

    let mut items: Vec<PluginItem> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut index = 0usize;
    for entry in &catalog_list {
        let id = field_str(entry, "id").trim().to_string();
        if id.is_empty() || seen.contains(&id) {
            continue;
        }
        seen.push(id.clone());
        if let Some(item) = parse_item(
            s,
            Some(entry),
            installed_by_id.get(&id),
            index,
            &featured_refs,
        ) {
            if item_visible_for_region(s, &item) {
                items.push(item);
                index += 1;
            }
        }
    }
    for entry in &installed_list {
        let id = field_str(entry, "id").trim().to_string();
        if id.is_empty() || seen.contains(&id) {
            continue;
        }
        seen.push(id.clone());
        if let Some(item) = parse_item(s, None, Some(entry), index, &featured_refs) {
            if item_visible_for_region(s, &item) {
                items.push(item);
                index += 1;
            }
        }
    }
    for marketplace in marketplaces.iter_mut() {
        if marketplace.plugin_count == 0 {
            marketplace.plugin_count = items
                .iter()
                .filter(|item| item.marketplace == marketplace.id)
                .count();
        }
    }
    if marketplaces.is_empty() {
        let mut ids: Vec<String> = Vec::new();
        for item in &items {
            if !item.marketplace.is_empty() && !ids.contains(&item.marketplace) {
                ids.push(item.marketplace.clone());
            }
        }
        for id in ids {
            let name = if id == OFFICIAL_MARKETPLACE_ID {
                "ZCode Official".to_string()
            } else if id == CLAUDE_MARKETPLACE_ID {
                String::new()
            } else {
                id.clone()
            };
            marketplaces.push(MarketplaceInfo {
                id,
                name,
                url: String::new(),
                last_updated: String::new(),
                featured: Vec::new(),
                refresh_failure: None,
                plugin_count: 0,
                removable_override: None,
            });
        }
        for marketplace in marketplaces.iter_mut() {
            marketplace.plugin_count = items
                .iter()
                .filter(|item| item.marketplace == marketplace.id)
                .count();
        }
    }
    StoreDataset {
        items,
        marketplaces,
        featured_refs,
        loading,
        error: error.map(ToOwned::to_owned),
    }
}

fn marketplace_display_name(s: &AppState, id: &str, marketplaces: &[MarketplaceInfo]) -> String {
    if id == CLAUDE_MARKETPLACE_ID {
        return l(s, "Claude Code 插件", "Claude Code Plugins");
    }
    if let Some(found) = marketplaces.iter().find(|item| item.id == id) {
        if !found.name.trim().is_empty() {
            return found.name.trim().to_string();
        }
    }
    if id == OFFICIAL_MARKETPLACE_ID {
        return l(s, "ZCode 官方", "ZCode Official");
    }
    id.to_string()
}

fn sorted_marketplaces(s: &AppState, marketplaces: &[MarketplaceInfo]) -> Vec<MarketplaceInfo> {
    let mut out = marketplaces.to_vec();
    out.sort_by(|left, right| {
        left.official_rank()
            .cmp(&right.official_rank())
            .then_with(|| right.last_updated.cmp(&left.last_updated))
            .then_with(|| {
                marketplace_display_name(s, &left.id, marketplaces)
                    .to_lowercase()
                    .cmp(&marketplace_display_name(s, &right.id, marketplaces).to_lowercase())
            })
            .then_with(|| left.id.cmp(&right.id))
    });
    out
}

fn plugin_priority(id: &str) -> usize {
    match id.split('@').next().unwrap_or(id) {
        "pdf" => 0,
        "presentations" => 1,
        "spreadsheets" => 2,
        "documents" => 3,
        _ => 4,
    }
}

fn find_item<'a>(items: &'a [PluginItem], id: &str) -> Option<&'a PluginItem> {
    items.iter().find(|item| item.id == id)
}

fn describe_data<'a>(s: &'a AppState, item: &PluginItem) -> Option<&'a Value> {
    let data = s
        .m3_get("pluginDetail")
        .or_else(|| s.m3_get("plugins.describe"))?;
    let payload = data_payload(data);
    let plugin = payload
        .get("plugin")
        .filter(|value| value.is_object())
        .unwrap_or(payload);
    if !plugin.is_object() {
        return None;
    }
    if let Some(id) = plugin.get("id").and_then(Value::as_str) {
        if id.trim() != item.id {
            return None;
        }
    }
    Some(plugin)
}

// ── Actions / RPC ───────────────────────────────────────────────────────────

fn open_detail(s: &mut AppState, plugin_id: &str) {
    s.m3.ps_view = "detail".to_string();
    s.m3.selected_store_plugin = Some(plugin_id.to_string());
    DETAIL_MENU_OPEN.with(|cell| cell.set(false));
    CARD_MENU_OPEN.with(|cell| *cell.borrow_mut() = None);
    ADD_MENU_OPEN.with(|cell| cell.set(false));
    HERO_PREVIEW_OPEN.with(|cell| cell.set(false));
    ADVANCED_OPEN.with(|cell| cell.set(false));
    s.m3_rpc("plugins.describe", json!({ "pluginId": plugin_id }));
}

fn back_to_store(s: &mut AppState) {
    s.m3.ps_view = "store".to_string();
    s.m3.selected_store_plugin = None;
    DETAIL_MENU_OPEN.with(|cell| cell.set(false));
    HERO_PREVIEW_OPEN.with(|cell| cell.set(false));
    ADVANCED_OPEN.with(|cell| cell.set(false));
}

fn install_item(s: &mut AppState, item: &PluginItem) {
    if item.install_blocked {
        return;
    }
    if item.restorable {
        s.m3_rpc("plugins.restoreBuiltin", json!({ "pluginId": item.id }));
    } else {
        s.m3_rpc(
            "plugins.install",
            json!({ "pluginId": item.id, "scope": "user" }),
        );
    }
}

fn update_item(s: &mut AppState, plugin_id: &str) {
    s.m3_rpc("plugins.update", json!({ "pluginId": plugin_id }));
}

fn uninstall_item(s: &mut AppState, plugin_id: &str) {
    s.m3_rpc("plugins.uninstall", json!({ "pluginId": plugin_id }));
}

fn set_enabled(s: &mut AppState, plugin_id: &str, enabled: bool) {
    s.m3_rpc(
        "plugins.setEnabled",
        json!({ "pluginId": plugin_id, "enabled": enabled, "scope": "user" }),
    );
}

fn refresh_store(s: &mut AppState) {
    s.m3_rpc("plugins.sources", json!({ "action": "refresh" }));
    s.m3_rpc("plugins.list", json!({ "includeStore": true }));
}

fn request_describe(s: &mut AppState, plugin_id: &str) {
    s.m3_rpc("plugins.describe", json!({ "pluginId": plugin_id }));
}

fn toggle_group_collapsed(s: &mut AppState, group_key: &str) {
    let key = format!("collapsed:{group_key}");
    if s.m3.ps_expanded_cats.contains(&key) {
        s.m3.ps_expanded_cats.remove(&key);
    } else {
        s.m3.ps_expanded_cats.insert(key);
    }
}

fn is_group_expanded(s: &AppState, group_key: &str) -> bool {
    !s.m3
        .ps_expanded_cats
        .contains(&format!("collapsed:{group_key}"))
}

fn escape_plugin_mention_label(label: &str) -> String {
    label
        .replace('\\', "\\\\")
        .replace('[', "\\[")
        .replace(']', "\\]")
}

fn escape_plugin_mention_destination(destination: &str) -> String {
    destination.replace('\\', "\\\\").replace('>', "\\>")
}

/// Canonical plugin mention markdown: `[@Label](plugin://stable-id)`.
fn plugin_mention_markdown(item: &PluginItem) -> String {
    let label = escape_plugin_mention_label(&format!("@{}", item.display_name));
    let id = escape_plugin_mention_destination(&item.id);
    format!("[{label}](plugin://{id})")
}

fn open_try_prompt(s: &mut AppState, item: &PluginItem, prompt: &str) {
    if !item.installed {
        install_item(s, item);
        return;
    }
    s.open_main_view(crate::m3_state::MainView::Workspace);
    crate::ui::header::new_task(s);
    let mention = plugin_mention_markdown(item);
    let trimmed = prompt.trim();
    let text = if trimmed.is_empty() {
        mention
    } else {
        format!("{mention} {trimmed}")
    };
    s.set_composer_text(text);
    s.pending_focus_composer = true;
}

// ── Presentational helpers ──────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnKind {
    Primary,
    Secondary,
    Outline,
    Ghost,
    GhostDanger,
    Destructive,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnSize {
    Sm,
    Default,
    Lg,
    Icon,
    IconLg,
}

fn btn_metrics(size: BtnSize, t: &ZCodeTokens) -> (f32, f32, f32, f32) {
    match size {
        BtnSize::Sm => (24.0, 8.0, 6.0, 12.0),
        BtnSize::Default => (28.0, 8.0, 6.0, 14.0),
        BtnSize::Lg => (t.button_height_lg.max(32.0), 10.0, 8.0, 16.0),
        BtnSize::Icon => (28.0, 0.0, 8.0, 16.0),
        BtnSize::IconLg => (32.0, 0.0, 8.0, 14.0),
    }
}

fn btn_colors(kind: BtnKind, t: &ZCodeTokens) -> (Color, Color, Color, Color) {
    match kind {
        BtnKind::Primary => (
            t.primary,
            t.primary_foreground,
            t.primary.alpha(0.8),
            Color::TRANSPARENT,
        ),
        BtnKind::Secondary => (
            t.secondary,
            t.foreground,
            t.secondary.alpha(0.8),
            Color::TRANSPARENT,
        ),
        BtnKind::Outline => (
            Color::TRANSPARENT,
            t.foreground,
            t.input.alpha(0.5),
            t.border,
        ),
        BtnKind::Ghost => (
            Color::TRANSPARENT,
            t.foreground,
            t.hover,
            Color::TRANSPARENT,
        ),
        BtnKind::GhostDanger => (
            Color::TRANSPARENT,
            t.destructive,
            t.destructive_surface,
            Color::TRANSPARENT,
        ),
        BtnKind::Destructive => (
            t.destructive,
            t.destructive_foreground,
            t.destructive.alpha(0.9),
            Color::TRANSPARENT,
        ),
    }
}

fn btn(
    key: &str,
    label: &str,
    icon: Option<&'static Icon>,
    kind: BtnKind,
    size: BtnSize,
    rounded_full: bool,
    disabled: bool,
    loading: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let (height, px, radius, icon_size) = btn_metrics(size, t);
    let (fill, text_color, hover_fill, border_color) = btn_colors(kind, t);
    let radius = if rounded_full { 9999.0 } else { radius };
    let label = label.to_string();
    let mut button = row()
        .key(key.to_string())
        .h(height)
        .px(px)
        .gap(4.0)
        .items_center()
        .justify_center()
        .shrink_by(0.0)
        .radius(radius)
        .border(1.0, border_color)
        .fill(fill)
        .role("button")
        .label(label.clone())
        .disabled(disabled)
        .cursor(if disabled {
            Cursor::Default
        } else {
            Cursor::Pointer
        })
        .opacity(if disabled { 0.5 } else { 1.0 })
        .focusable(!disabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .transition(Transition::none());
    if !disabled {
        button = button.hover_fill(hover_fill);
    }
    if loading {
        button = button.child(
            Loader::new()
                .size(icon_size)
                .color(text_color)
                .period(1.0)
                .essential(true)
                .build(k),
        );
    } else if let Some(icon) = icon {
        button = button.child(rune::icon(icon, icon_size).color(text_color).a11y_hidden());
    }
    button = button.child(text(label).font(ty.base).color(text_color).nowrap());
    button.on_press(move |s: &mut AppState, tx: &mut Tx| {
        if disabled {
            return;
        }
        on_press(s, tx);
        tx.instant();
    })
}

fn icon_btn(
    key: &str,
    icon: &'static Icon,
    label: &str,
    kind: BtnKind,
    size: BtnSize,
    icon_size: f32,
    disabled: bool,
    loading: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let (height, _, radius, _) = btn_metrics(size, t);
    let width = match size {
        BtnSize::Icon | BtnSize::IconLg => height,
        _ => height,
    };
    let (fill, text_color, hover_fill, border_color) = btn_colors(kind, t);
    let mut button = row()
        .key(key.to_string())
        .size(width, height)
        .items_center()
        .justify_center()
        .shrink_by(0.0)
        .radius(radius)
        .border(1.0, border_color)
        .fill(fill)
        .role("button")
        .label(label.to_string())
        .help(label.to_string())
        .disabled(disabled)
        .cursor(if disabled {
            Cursor::Default
        } else {
            Cursor::Pointer
        })
        .opacity(if disabled { 0.5 } else { 1.0 })
        .focusable(!disabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .transition(Transition::none());
    if !disabled {
        button = button.hover_fill(hover_fill);
    }
    if loading {
        button = button.child(
            Loader::new()
                .size(icon_size)
                .color(text_color)
                .period(1.0)
                .essential(true)
                .build(k),
        );
    } else {
        button = button.child(rune::icon(icon, icon_size).color(text_color).a11y_hidden());
    }
    button.on_press(move |s: &mut AppState, tx: &mut Tx| {
        if disabled {
            return;
        }
        on_press(s, tx);
        tx.instant();
    })
}

fn menu_item(
    key: &str,
    label: &str,
    icon: &'static Icon,
    destructive: bool,
    disabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let color = if destructive {
        t.destructive
    } else {
        t.foreground
    };
    let hover = if destructive {
        t.destructive_surface
    } else {
        t.hover
    };
    let mut item = row()
        .key(key.to_string())
        .w_full()
        .h(32.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .cursor(if disabled {
            Cursor::Default
        } else {
            Cursor::Pointer
        })
        .opacity(if disabled { 0.5 } else { 1.0 })
        .focusable(!disabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("menuitem")
        .label(label.to_string())
        .transition(Transition::none());
    if !disabled {
        item = item.hover_fill(hover);
    }
    item = item
        .child(rune::icon(icon, 16.0).color(color).a11y_hidden())
        .child(text(label.to_string()).font(ty.base).color(color).nowrap());
    item.on_press(move |s: &mut AppState, tx: &mut Tx| {
        if disabled {
            return;
        }
        on_press(s, tx);
        tx.instant();
    })
}

fn switch_btn(
    key: &str,
    label: &str,
    checked: bool,
    disabled: bool,
    on_toggle: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let mut track = row()
        .key(key.to_string())
        .size(32.0, 18.0)
        .radius(9.0)
        .padding(1.0)
        .items_center()
        .role("switch")
        .label(label.to_string())
        .checked(checked)
        .fill(if checked {
            t.primary
        } else {
            t.primary.alpha(0.3)
        })
        .disabled(disabled)
        .cursor(if disabled {
            Cursor::NotAllowed
        } else {
            Cursor::Pointer
        })
        .opacity(if disabled { 0.5 } else { 1.0 })
        .focusable(!disabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .transition(Transition::none());
    track = if checked {
        track.justify_end()
    } else {
        track.justify_start()
    };
    track
        .child(
            el().key(format!("{key}-thumb"))
                .size(16.0, 16.0)
                .radius(8.0)
                .fill(t.primary_foreground),
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if disabled {
                return;
            }
            on_toggle(s, tx);
            tx.instant();
        })
}

fn status_badge(
    key: &str,
    label: &str,
    icon: Option<&'static Icon>,
    fill: Color,
    fg: Color,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let mut badge = row()
        .key(key.to_string())
        .h(18.0)
        .px(6.0)
        .gap(4.0)
        .items_center()
        .justify_center()
        .shrink_by(0.0)
        .radius(9.0)
        .fill(fill)
        .help(label.to_string());
    if let Some(icon) = icon {
        badge = badge.child(rune::icon(icon, 12.0).color(fg).a11y_hidden());
    }
    badge.child(text(label.to_string()).font(ty.sm).color(fg).nowrap())
}

fn plugin_avatar(
    item: &PluginItem,
    key_prefix: &str,
    size: f32,
    radius: f32,
    t: &ZCodeTokens,
) -> El {
    // 优先使用官方彩色插件图标；依次尝试 id、name、displayName，未命中才回退旧样式贴片。
    for key in [
        item.id.as_str(),
        item.name.as_str(),
        item.display_name.as_str(),
    ] {
        if key.trim().is_empty() {
            continue;
        }
        if let Some(icon) = crate::ui::brand_icons::plugin_icon_el(key, size, t) {
            return row()
                .key(format!("{key_prefix}-avatar-{}", item.id))
                .size(size, size)
                .shrink_by(0.0)
                .center()
                .child(icon);
        }
    }
    let slug = item
        .id
        .split('@')
        .next()
        .unwrap_or(&item.id)
        .to_ascii_lowercase();
    let label = item.display_name.to_lowercase();
    let (fill, glyph, text_color) = if slug == "pdf" || label.contains("pdf") {
        (t.destructive, "PDF", Color::WHITE)
    } else if slug == "presentations"
        || label.contains("presentation")
        || item.display_name.contains("演示")
    {
        (t.warning, "PPT", Color::WHITE)
    } else if slug == "spreadsheets"
        || label.contains("spreadsheet")
        || label.contains("excel")
        || item.display_name.contains("电子表格")
    {
        (t.success, "XLS", Color::WHITE)
    } else if slug == "documents"
        || label.contains("word")
        || item.display_name.contains("Word")
        || item.display_name.contains("文档")
    {
        (t.icon_blue, "DOC", t.background)
    } else if slug == "zcode-sites" || label.contains("sites") {
        (t.icon_purple, "", Color::WHITE)
    } else {
        (t.surface, "", t.foreground_subtle)
    };
    let mut body = row()
        .key(format!("{key_prefix}-avatar-{}", item.id))
        .size(size, size)
        .shrink_by(0.0)
        .items_center()
        .justify_center()
        .radius(radius)
        .fill(fill)
        .clip_rounded(radius);
    if glyph.is_empty() {
        let icon: &'static Icon = if slug == "zcode-sites" || label.contains("sites") {
            &icons::GLOBE
        } else if slug.contains("git") {
            &icons::GIT_BRANCH
        } else {
            &icons::BLOCKS
        };
        let icon_size = (size * 0.4).clamp(10.0, 24.0);
        body = body.child(rune::icon(icon, icon_size).color(text_color).a11y_hidden());
    } else {
        let glyph_text = if size <= 24.0 {
            glyph
                .chars()
                .next()
                .map(|c| c.to_string())
                .unwrap_or_default()
        } else {
            glyph.to_string()
        };
        let glyph_style = TextStyle::new(
            if size >= 56.0 {
                17.0
            } else if size >= 36.0 {
                11.0
            } else {
                8.0
            },
            700.0,
        )
        .lh(if size >= 56.0 {
            22.0
        } else if size >= 36.0 {
            14.0
        } else {
            10.0
        });
        body = body.child(
            text(glyph_text)
                .font(glyph_style)
                .color(text_color)
                .nowrap(),
        );
    }
    body
}

fn text_field_shell(key: &str, input: El, t: &ZCodeTokens, disabled: bool) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .min_w(0.0)
        .h(36.0)
        .items_center()
        .px(10.0)
        .gap(6.0)
        .radius(8.0)
        .border(1.0, t.input_border)
        .fill(t.input)
        .opacity(if disabled { 0.5 } else { 1.0 })
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .clip_x()
        .child(
            row()
                .key(format!("{key}-slot"))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_center()
                .clip_x()
                .child(input),
        )
}

fn error_banner(key: &str, message: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .key(key.to_string())
        .w_full()
        .min_w(0.0)
        .items_start()
        .gap(8.0)
        .rounded_panel(t, 8.0, t.destructive.alpha(0.10), t.destructive.alpha(0.30))
        .px(12.0)
        .py(8.0)
        .role("alert")
        .child(
            el().key(format!("{key}-icon"))
                .shrink_by(0.0)
                .pt(2.0)
                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.destructive)),
        )
        .child(
            text(message.to_string())
                .font(ty.base)
                .color(t.destructive)
                .wrap_anywhere()
                .grow(1.0)
                .min_w(0.0),
        )
}

trait PanelExt {
    fn rounded_panel(self, t: &ZCodeTokens, radius: f32, fill: Color, border: Color) -> Self;
}

impl PanelExt for El {
    fn rounded_panel(self, _t: &ZCodeTokens, radius: f32, fill: Color, border: Color) -> Self {
        self.radius(radius).fill(fill).border(1.0, border)
    }
}

// ── Store view ──────────────────────────────────────────────────────────────

/// 添加市场源成功后切到「个人」分段，直到用户手动点击分段按钮。
fn active_segment(s: &AppState) -> String {
    if FORCE_PERSONAL.with(|cell| cell.get()) {
        "personal".to_string()
    } else {
        s.m3.ps_segment.clone()
    }
}

fn segment_pill(
    s: &AppState,
    segment: &'static str,
    zh: &str,
    en: &str,
    key: &str,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let active = active_segment(s) == segment;
    row()
        .key(key.to_string())
        .h(28.0)
        .px(12.0)
        .items_center()
        .justify_center()
        .shrink_by(0.0)
        .radius(9999.0)
        .fill(if active {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .role("button")
        .label(l(s, zh, en))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .transition(Transition::none())
        .child(
            text(l(s, zh, en))
                .font(ty.base_medium)
                .color(if active {
                    t.foreground
                } else {
                    t.foreground_subtle
                })
                .nowrap(),
        )
        .hover_fill(if active { Color::TRANSPARENT } else { t.hover })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            FORCE_PERSONAL.with(|cell| cell.set(false));
            s.m3.ps_segment = segment.to_string();
            CARD_MENU_OPEN.with(|cell| *cell.borrow_mut() = None);
            tx.instant();
        })
}

fn store_search_box(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let input = TextInput::new(&s.m3.store_search)
        .plain()
        .width(None)
        .placeholder(l(s, "搜索插件", "Search plugins"))
        .label(l(s, "搜索插件", "Search plugins"))
        .text_style(ty.base)
        .on_edit(|s: &mut AppState| &mut s.m3.store_search)
        .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                if !s.m3.store_search.text.is_empty() {
                    s.m3.store_search.clear();
                }
                tx.instant();
                true
            } else {
                false
            }
        })
        .build(k)
        .key("plugin-store-search-input");
    row()
        .key("plugin-store-search")
        .h(28.0)
        .px(10.0)
        .gap(6.0)
        .items_center()
        .radius(9999.0)
        .border(1.0, t.input_border)
        .fill(t.input)
        .w(260.0)
        .max_w(320.0)
        .shrink()
        .min_w(140.0)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .clip_x()
        .child(
            el().key("plugin-store-search-icon").shrink_by(0.0).child(
                rune::icon(&icons::SEARCH, 14.0)
                    .color(t.foreground_subtle)
                    .a11y_hidden(),
            ),
        )
        .child(
            row()
                .key("plugin-store-search-slot")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_center()
                .clip_x()
                .child(input),
        )
}

fn store_header(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let busy = s.m3_is_loading("plugins.list") || s.m3_is_loading("plugins.sources");
    let refresh = icon_btn(
        "plugin-store-refresh",
        &icons::REFRESH_CW,
        &if busy {
            l(s, "刷新中...", "Refreshing...")
        } else {
            l(s, "刷新", "Refresh")
        },
        BtnKind::Secondary,
        BtnSize::IconLg,
        14.0,
        busy,
        busy,
        |s: &mut AppState, tx: &mut Tx| {
            refresh_store(s);
            tx.instant();
        },
        t,
        k,
    );
    let sources = icon_btn(
        "plugin-store-sources-open",
        &ICON_STORE,
        &l(s, "市场源", "Marketplace sources"),
        BtnKind::Secondary,
        BtnSize::IconLg,
        14.0,
        false,
        false,
        |s: &mut AppState, tx: &mut Tx| {
            ADD_MENU_OPEN.with(|cell| cell.set(false));
            ADD_SOURCE_OPEN.with(|cell| cell.set(false));
            s.m3.ps_sources_open = true;
            s.m3_rpc("plugins.sources", json!({ "action": "list" }));
            tx.instant();
        },
        t,
        k,
    );
    let add_label = l(s, "添加", "Add");
    let add = btn(
        "plugin-store-create",
        &add_label,
        None,
        BtnKind::Secondary,
        BtnSize::Lg,
        false,
        false,
        false,
        |_s: &mut AppState, tx: &mut Tx| {
            ADD_MENU_OPEN.with(|cell| cell.set(!cell.get()));
            tx.instant();
        },
        t,
        k,
    );
    let add = add.child(
        rune::icon(&icons::CHEVRON_DOWN, 14.0)
            .color(t.foreground_subtle)
            .a11y_hidden(),
    );
    let manage = btn(
        "plugin-store-manage-open",
        &l(s, "插件管理", "Manage plugins"),
        None,
        BtnKind::Primary,
        BtnSize::Lg,
        false,
        false,
        false,
        |s: &mut AppState, tx: &mut Tx| {
            s.m3.ps_view = "manage".to_string();
            ADD_MENU_OPEN.with(|cell| cell.set(false));
            CARD_MENU_OPEN.with(|cell| *cell.borrow_mut() = None);
            tx.instant();
        },
        t,
        k,
    );
    row()
        .key("plugin-store-header")
        .w_full()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(12.0)
        .child(
            row()
                .key("plugin-store-title-row")
                .items_center()
                .gap(8.0)
                .shrink_by(0.0)
                .child(
                    text(l(s, "插件市场", "Plugin Marketplace"))
                        .key("plugin-store-title")
                        .font(text_ui_xl(t))
                        .color(t.foreground)
                        .nowrap(),
                ),
        )
        .child(
            row()
                .key("plugin-store-header-actions")
                .flex_wrap()
                .items_center()
                .gap(8.0)
                .child(refresh)
                .child(sources)
                .child(add)
                .child(manage),
        )
}

fn add_menu(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let create_item = menu_item(
        "plugin-create-menu-item",
        &l(s, "创建插件", "Create plugin"),
        &icons::SPARKLES,
        false,
        true,
        |_s, _tx| {},
        t,
    );
    let add_source_item = menu_item(
        "plugin-store-add-source-menu-item",
        &l(s, "添加插件市场", "Add plugin marketplace"),
        &icons::PLUS,
        false,
        false,
        |s: &mut AppState, tx: &mut Tx| {
            ADD_MENU_OPEN.with(|cell| cell.set(false));
            ADD_SOURCE_OPEN.with(|cell| cell.set(true));
            ADD_SOURCE_ACK.with(|cell| cell.set(false));
            ADD_SOURCE_PENDING.with(|cell| cell.set(false));
            s.m3.ps_add_source_url.clear();
            s.m3.ps_add_source_name.clear();
            tx.instant();
        },
        t,
    );
    col()
        .key("plugin-add-menu")
        .pin(None, Some(46.0), Some(0.0), None)
        .w(220.0)
        .gap(2.0)
        .padding(4.0)
        .radius(8.0)
        .border(1.0, t.popover_border)
        .fill(t.popover)
        .shadow(6.0, 20.0, Color::BLACK.alpha(0.25))
        .role("menu")
        .transition(Transition::none())
        .on_escape(|_s: &mut AppState, tx: &mut Tx| {
            ADD_MENU_OPEN.with(|cell| cell.set(false));
            tx.instant();
        })
        .child(
            text(l(s, "添加", "Add"))
                .key("plugin-add-menu-label")
                .font(ty.xs_medium)
                .color(t.foreground_subtle),
        )
        .child(create_item)
        .child(add_source_item)
}

fn card_badges(s: &AppState, item: &PluginItem, t: &ZCodeTokens, key_prefix: &str) -> Vec<El> {
    let mut badges = Vec::new();
    if item.requires_paid_plan {
        badges.push(
            status_badge(
                &format!("{key_prefix}-paid-badge-{}", item.id),
                &l(s, "编程套餐", "Coding Plan"),
                Some(&ICON_CROWN),
                t.warning_surface,
                t.warning_surface_foreground,
                t,
            )
            .help(l(
                s,
                "这个插件搭配编程套餐可以更好地工作",
                "This plugin works better with a Coding Plan",
            )),
        );
    }
    if item.update_available && item.installed && !item.orphaned {
        badges.push(status_badge(
            &format!("{key_prefix}-update-badge-{}", item.id),
            &l(s, "可更新", "Update"),
            Some(&icons::DOWNLOAD),
            t.success_surface,
            t.success_surface_foreground,
            t,
        ));
    }
    if item.trust_pending {
        badges.push(
            status_badge(
                &format!("{key_prefix}-trust-badge-{}", item.id),
                &l(s, "待信任", "Pending trust"),
                Some(&ICON_SHIELD_ALERT),
                t.warning_surface,
                t.warning_surface_foreground,
                t,
            )
            .help(l(
                s,
                "这个插件来自项目配置，信任前不会加载。信任后，新会话会运行它的 Hook、MCP、技能、命令和 Agent。",
                "This plugin comes from the project configuration and does not load until you trust it. After that, new sessions run its hooks, MCP servers, skills, commands, and agents.",
            )),
        );
    }
    badges
}

fn install_button(
    s: &AppState,
    item: &PluginItem,
    key_prefix: &str,
    detail: bool,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let busy = s.m3_is_loading("plugins.install") || s.m3_is_loading("plugins.restoreBuiltin");
    let size = if detail {
        BtnSize::Lg
    } else {
        BtnSize::Default
    };
    if item.install_blocked {
        return btn(
            &format!("{key_prefix}-install-{}", item.id),
            &l(s, "需要更新 ZCode", "Requires newer ZCode"),
            None,
            BtnKind::Secondary,
            size,
            true,
            true,
            false,
            |_s, _tx| {},
            t,
            k,
        );
    }
    let id = item.id.clone();
    let item_clone = item.clone();
    let label = if busy {
        l(s, "安装中…", "Installing…")
    } else {
        l(s, "安装", "Install")
    };
    btn(
        &format!("{key_prefix}-install-{}", item.id),
        &label,
        None,
        BtnKind::Secondary,
        size,
        true,
        busy,
        busy,
        move |s: &mut AppState, tx: &mut Tx| {
            install_item(s, &item_clone);
            let _ = &id;
            tx.instant();
        },
        t,
        k,
    )
}

fn update_button(
    s: &AppState,
    item: &PluginItem,
    key_prefix: &str,
    size: BtnSize,
    t: &ZCodeTokens,
    k: &Kit,
) -> Option<El> {
    if !item.installed || !item.update_available || item.orphaned {
        return None;
    }
    let busy = s.m3_is_loading("plugins.update");
    let id = item.id.clone();
    Some(btn(
        &format!("{key_prefix}-update-{}", item.id),
        &l(s, "更新", "Update"),
        Some(&icons::DOWNLOAD),
        BtnKind::Secondary,
        size,
        true,
        busy,
        busy,
        move |s: &mut AppState, tx: &mut Tx| {
            update_item(s, &id);
            tx.instant();
        },
        t,
        k,
    ))
}

fn plugin_opens_file_tab(item: &PluginItem) -> bool {
    let mut blob = item.id.to_ascii_lowercase();
    for extra in [item.name.as_str(), item.display_name.as_str()] {
        blob.push(' ');
        blob.push_str(&extra.to_lowercase());
    }
    [
        "pdf",
        "document",
        "word",
        "docx",
        "presentation",
        "ppt",
        "spreadsheet",
        "excel",
        "xlsx",
        "文档",
        "表格",
        "演示",
    ]
    .iter()
    .any(|needle| blob.contains(needle))
}

fn open_ui_button(
    s: &AppState,
    item: &PluginItem,
    key_prefix: &str,
    size: BtnSize,
    t: &ZCodeTokens,
    k: &Kit,
) -> Option<El> {
    if !item.installed || !item.is_ui_app || item.trust_pending {
        return None;
    }
    let label = l(s, "打开", "Open");
    let opens_file = plugin_opens_file_tab(item);
    let runtime_notice = l(
        s,
        "当前环境暂不支持打开插件界面，请在桌面本地项目中使用。",
        "Plugin UI is available in local desktop projects only.",
    );
    let display_name = item.display_name.clone();
    Some(btn(
        &format!("{key_prefix}-open-ui-{}", item.id),
        &label,
        None,
        BtnKind::Secondary,
        size,
        true,
        false,
        false,
        move |s: &mut AppState, tx: &mut Tx| {
            if opens_file {
                // 文档类应用插件对应侧边 File 标签；打开后关闭设置层以便直接看到面板。
                s.open_or_focus_side_tab(SideTabKind::File, None, Some(display_name.clone()));
                s.settings_open = false;
            } else {
                s.push_ui_notice(runtime_notice.clone());
            }
            tx.instant();
        },
        t,
        k,
    ))
}

fn item_menu_panel(
    s: &AppState,
    item: &PluginItem,
    show_enabled: bool,
    t: &ZCodeTokens,
    prefix: &str,
) -> El {
    let ty = t.typography();
    let busy = s.m3_is_loading("plugins.uninstall") || s.m3_is_loading("plugins.setEnabled");
    let mut menu = col()
        .key(format!("{prefix}-menu-list"))
        .w(180.0)
        .gap(2.0)
        .padding(4.0)
        .radius(8.0)
        .border(1.0, t.popover_border)
        .fill(t.popover)
        .shadow(6.0, 20.0, Color::BLACK.alpha(0.25))
        .transition(Transition::none());
    let _ = ty;
    if show_enabled && item.installed && !item.trust_pending {
        let id = item.id.clone();
        let next = !item.enabled;
        let label = if item.enabled {
            l(s, "停用", "Disable")
        } else {
            l(s, "启用", "Enable")
        };
        menu = menu.child(menu_item(
            &format!("{prefix}-menu-enabled"),
            &label,
            &ICON_POWER,
            false,
            busy,
            move |s: &mut AppState, tx: &mut Tx| {
                set_enabled(s, &id, next);
                DETAIL_MENU_OPEN.with(|cell| cell.set(false));
                CARD_MENU_OPEN.with(|cell| *cell.borrow_mut() = None);
                tx.instant();
            },
            t,
        ));
        menu = menu.child(
            el().key(format!("{prefix}-menu-separator"))
                .w_full()
                .h(1.0)
                .my(2.0)
                .fill(t.border),
        );
    }
    if item.installed {
        let id = item.id.clone();
        menu = menu.child(menu_item(
            &format!("{prefix}-menu-uninstall"),
            &l(s, "卸载", "Uninstall"),
            &icons::TRASH_2,
            true,
            busy,
            move |_s: &mut AppState, tx: &mut Tx| {
                UNINSTALL_PENDING.with(|cell| *cell.borrow_mut() = Some(id.clone()));
                DETAIL_MENU_OPEN.with(|cell| cell.set(false));
                CARD_MENU_OPEN.with(|cell| *cell.borrow_mut() = None);
                tx.instant();
            },
            t,
        ));
    }
    menu
}

fn plugin_card(s: &AppState, item: &PluginItem, scope: &str, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let id = item.id.clone();
    let card_open_id = item.id.clone();
    // 同一插件可能同时出现在 Featured 和分类区，用方块作用域保证 key 全局唯一。
    let root_key = format!("plugin-store-card-{scope}-{}", item.id);
    let card = row()
        .key(root_key.clone())
        .w_full()
        .min_w(0.0)
        .items_center()
        .gap(12.0)
        .radius(12.0)
        .px(8.0)
        .py(12.0)
        .role("button")
        .label(item.display_name.clone())
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .hover_fill(t.hover)
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            open_detail(s, &card_open_id);
            tx.instant();
        })
        .child(plugin_avatar(item, &root_key, 36.0, 10.0, t))
        .child(
            col()
                .key(format!("{root_key}-copy"))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child({
                    let mut title_row = row()
                        .key(format!("{root_key}-title"))
                        .min_w(0.0)
                        .items_center()
                        .gap(6.0)
                        .flex_wrap()
                        .child(
                            text(item.display_name.clone())
                                .font(ty.base_medium)
                                .color(t.foreground)
                                .truncate()
                                .shrink()
                                .min_w(0.0),
                        );
                    for badge in card_badges(s, item, t, &root_key) {
                        title_row = title_row.child(badge);
                    }
                    title_row
                })
                .child({
                    let mut body = col()
                        .key(format!("{root_key}-body"))
                        .min_w(0.0)
                        .gap(0.0);
                    if item.orphaned {
                        body = body.child(
                            row()
                                .key(format!("{root_key}-source-degraded"))
                                .items_center()
                                .gap(4.0)
                                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 12.0, t.warning))
                                .child(
                                    text(l(
                                        s,
                                        "市场来源已缺失。插件仍可使用，但暂时无法更新。",
                                        "Marketplace source is missing. This plugin remains usable, but updates are unavailable.",
                                    ))
                                    .font(ty.sm)
                                    .color(t.warning)
                                    .truncate()
                                    .min_w(0.0),
                                ),
                        );
                    }
                    body = body.child(
                        text(item.description.clone())
                            .font(caption_style(t))
                            .color(t.foreground_subtle)
                            .truncate()
                            .min_w(0.0),
                    );
                    body
                }),
        )
        .child({
            let mut actions = row()
                .key(format!("{root_key}-actions"))
                .shrink_by(0.0)
                .items_center()
                .gap(6.0);
            if item.installed {
                if let Some(update) = update_button(s, item, &root_key, BtnSize::Default, t, k) {
                    actions = actions.child(update);
                }
                if item.raw.get("packageStatus").and_then(Value::as_str) != Some("missing") {
                    let menu_id = item.id.clone();
                    actions = actions.child(icon_btn(
                        &format!("{root_key}-item-menu"),
                        &icons::ELLIPSIS,
                        &l(s, "更多操作", "More actions"),
                        BtnKind::Ghost,
                        BtnSize::Icon,
                        16.0,
                        false,
                        false,
                        move |_s: &mut AppState, tx: &mut Tx| {
                            CARD_MENU_OPEN.with(|cell| {
                                let mut slot = cell.borrow_mut();
                                if slot.as_deref() == Some(menu_id.as_str()) {
                                    *slot = None;
                                } else {
                                    *slot = Some(menu_id.clone());
                                }
                            });
                            tx.instant();
                        },
                        t,
                        k,
                    ));
                }
                if let Some(open_ui) = open_ui_button(s, item, &root_key, BtnSize::Sm, t, k) {
                    actions = actions.child(open_ui);
                }
                let switch_id = item.id.clone();
                let enabled = item.enabled;
                let disabled = s.m3_is_loading("plugins.setEnabled") || item.trust_pending;
                let switch_label = format!(
                    "{}: {}",
                    item.display_name,
                    if enabled {
                        l(s, "停用", "Disable")
                    } else {
                        l(s, "启用", "Enable")
                    }
                );
                actions = actions.child(switch_btn(
                    &format!("{root_key}-enabled-switch"),
                    &switch_label,
                    enabled,
                    disabled,
                    move |s: &mut AppState, tx: &mut Tx| {
                        set_enabled(s, &switch_id, !enabled);
                        tx.instant();
                    },
                    t,
                ));
            } else {
                actions = actions.child(install_button(s, item, &root_key, false, t, k));
            }
            actions
        });

    let menu_open = CARD_MENU_OPEN.with(|cell| cell.borrow().as_deref() == Some(id.as_str()));
    if !menu_open {
        return card;
    }
    let mut cell = col()
        .key(format!("{root_key}-cell"))
        .min_w(0.0)
        .gap(0.0)
        .child(card);
    cell = cell.child(
        row()
            .key(format!("{root_key}-menu-wrap"))
            .w_full()
            .justify_end()
            .pt(4.0)
            .child(item_menu_panel(s, item, false, t, &root_key)),
    );
    cell
}

fn card_grid(s: &AppState, items: &[&PluginItem], scope: &str, t: &ZCodeTokens, k: &Kit) -> El {
    let cols = if two_column_grid() { 2 } else { 1 };
    let mut grid = el()
        .key(format!("plugin-store-card-grid-{scope}"))
        .w_full()
        .min_w(0.0)
        .equal_columns(cols)
        .gaps(4.0, 24.0);
    for item in items {
        grid = grid.child(plugin_card(s, item, scope, t, k));
    }
    grid
}

fn store_section(key: &str, title: &str, content: El, t: &ZCodeTokens) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .min_w(0.0)
        .py(16.0)
        .gap(0.0)
        .child(
            row()
                .key(format!("{key}-heading"))
                .w_full()
                .px(8.0)
                .pb(8.0)
                .child(
                    text(title.to_string())
                        .key(format!("{key}-title"))
                        .font(lg_medium(t))
                        .color(t.foreground),
                ),
        )
        .child(
            el().key(format!("{key}-rule"))
                .w_full()
                .h(1.0)
                .fill(t.surface),
        )
        .child(
            col()
                .key(format!("{key}-content"))
                .w_full()
                .mt(8.0)
                .child(content),
        )
}

fn collapsible_group(
    s: &AppState,
    group_key: &str,
    items: &[&PluginItem],
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let expanded = is_group_expanded(s, group_key);
    let visible: Vec<&PluginItem> = if expanded {
        items.to_vec()
    } else {
        items.iter().copied().take(CATEGORY_VISIBLE_LIMIT).collect()
    };
    let hidden: Vec<&PluginItem> = if expanded {
        Vec::new()
    } else {
        items.iter().copied().skip(CATEGORY_VISIBLE_LIMIT).collect()
    };
    let mut group = col()
        .key(format!("plugin-store-group-{group_key}"))
        .w_full()
        .min_w(0.0)
        .gap(0.0)
        .child(card_grid(s, &visible, group_key, t, k));
    let toggle_key = format!("plugin-group-toggle-{group_key}");
    if !hidden.is_empty() {
        let separator = l(s, "、", ", ");
        let names: Vec<String> = hidden
            .iter()
            .take(2)
            .map(|item| item.display_name.clone())
            .collect();
        let names_text = names.join(&separator);
        let label = if hidden.len() > names.len() {
            replace_token(
                &replace_token(
                    &l(
                        s,
                        "查看 {names}，以及另外 {count} 个",
                        "See {names}, and {count} more",
                    ),
                    "names",
                    &names_text,
                ),
                "count",
                &(hidden.len() - names.len()).to_string(),
            )
        } else {
            replace_token(&l(s, "查看 {names}", "See {names}"), "names", &names_text)
        };
        let toggle_owned = group_key.to_string();
        let mut toggle = row()
            .key(toggle_key.clone())
            .w_full()
            .min_w(0.0)
            .items_center()
            .gap(8.0)
            .mt(8.0)
            .px(8.0)
            .py(8.0)
            .radius(12.0)
            .role("button")
            .label(label.clone())
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .hover_fill(t.hover)
            .transition(Transition::none())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                toggle_group_collapsed(s, &toggle_owned);
                tx.instant();
            })
            .child(
                row()
                    .key(format!("plugin-group-hidden-avatars-{group_key}"))
                    .shrink_by(0.0)
                    .items_center()
                    .gap(6.0)
                    .children(
                        hidden
                            .iter()
                            .take(3)
                            .enumerate()
                            .map(|(index, item)| {
                                plugin_avatar(
                                    item,
                                    &format!("plugin-group-hidden-{group_key}-{index}"),
                                    20.0,
                                    6.0,
                                    t,
                                )
                            })
                            .collect::<Vec<_>>(),
                    ),
            )
            .child(
                text(label)
                    .font(t.typography().base)
                    .color(t.foreground_subtle)
                    .truncate()
                    .min_w(0.0),
            );
        toggle = toggle.hover_fill(t.hover);
        group = group.child(toggle);
    } else if expanded && items.len() > CATEGORY_VISIBLE_LIMIT {
        let toggle_owned = group_key.to_string();
        let label = l(s, "收起", "Show less");
        group = group.child(
            row()
                .key(toggle_key)
                .mt(8.0)
                .px(8.0)
                .py(8.0)
                .radius(12.0)
                .items_center()
                .justify_center()
                .role("button")
                .label(label.clone())
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .hover_fill(t.hover)
                .transition(Transition::none())
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    toggle_group_collapsed(s, &toggle_owned);
                    tx.instant();
                })
                .child(
                    text(label)
                        .font(t.typography().base)
                        .color(t.foreground_subtle),
                ),
        );
    }
    group
}

fn sort_items(mut items: Vec<PluginItem>) -> Vec<PluginItem> {
    items.sort_by(|left, right| {
        category_rank(&left.category)
            .cmp(&category_rank(&right.category))
            .then_with(|| plugin_priority(&left.id).cmp(&plugin_priority(&right.id)))
            .then_with(|| {
                left.display_name
                    .to_lowercase()
                    .cmp(&right.display_name.to_lowercase())
            })
            .then_with(|| left.index.cmp(&right.index))
    });
    items
}

fn select_featured(items: &[&PluginItem], featured_refs: &[String]) -> Vec<PluginItem> {
    let public_items: Vec<&PluginItem> = items
        .iter()
        .copied()
        .filter(|item| !item.is_ui_app)
        .collect();
    let mut out: Vec<PluginItem> = Vec::new();
    for reference in featured_refs {
        if let Some(found) = public_items.iter().find(|item| {
            item.name == *reference
                || item.id == *reference
                || item.id.split('@').next() == Some(reference.as_str())
        }) {
            if !out.iter().any(|existing| existing.id == found.id) {
                out.push((*found).clone());
            }
        }
    }
    for item in &public_items {
        if item.featured && !out.iter().any(|existing| existing.id == item.id) {
            out.push((*item).clone());
        }
    }
    out
}

fn category_groups(items: &[&PluginItem]) -> Vec<(String, Vec<PluginItem>)> {
    let mut groups: Vec<(String, Vec<PluginItem>)> = Vec::new();
    for item in items {
        let key = item.category.clone();
        if let Some((_, entries)) = groups.iter_mut().find(|(cat, _)| cat == &key) {
            entries.push((*item).clone());
        } else {
            groups.push((key, vec![(*item).clone()]));
        }
    }
    groups.sort_by(|left, right| category_rank(&left.0).cmp(&category_rank(&right.0)));
    for (_, entries) in groups.iter_mut() {
        let sorted = sort_items(entries.clone());
        *entries = sorted;
    }
    groups
}

fn store_list_view(s: &AppState, data: &StoreDataset, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let segment = match active_segment(s).as_str() {
        "community" => "community",
        "personal" => "personal",
        _ => "public",
    };
    let keyword = s.m3.store_search.text.trim().to_lowercase();
    let segment_items: Vec<&PluginItem> = data
        .items
        .iter()
        .filter(|item| item.segment() == segment)
        .collect();
    let ui_items: Vec<PluginItem> = segment_items
        .iter()
        .copied()
        .filter(|item| item.is_ui_app)
        .cloned()
        .collect();
    let ui_refs: Vec<&PluginItem> = ui_items.iter().collect();

    let mut list = col()
        .key("plugin-store-list")
        .w_full()
        .min_w(0.0)
        .gap(24.0)
        .transition(Transition::none());

    let top_row = row()
        .key("plugin-store-list-top")
        .w_full()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(12.0)
        .child(
            row()
                .key("plugin-store-segments")
                .items_center()
                .flex_wrap()
                .gap(6.0)
                .child(segment_pill(
                    s,
                    "public",
                    "公开",
                    "Public",
                    "plugin-store-segment-public",
                    t,
                ))
                .child(segment_pill(
                    s,
                    "community",
                    "社区",
                    "Community",
                    "plugin-store-segment-community",
                    t,
                ))
                .child(segment_pill(
                    s,
                    "personal",
                    "个人",
                    "Personal",
                    "plugin-store-segment-personal",
                    t,
                )),
        )
        .child(store_search_box(s, t, k));
    list = list.child(top_row);

    if !keyword.is_empty() {
        let mut results: Vec<&PluginItem> = segment_items
            .iter()
            .copied()
            .filter(|item| item.search_blob.contains(&keyword))
            .collect();
        results.sort_by(|left, right| {
            left.display_name
                .to_lowercase()
                .cmp(&right.display_name.to_lowercase())
        });
        let title = replace_token(
            &l(s, "搜索结果（{count}）", "Search results ({count})"),
            "count",
            &results.len().to_string(),
        );
        let content = if results.is_empty() {
            col()
                .key("plugin-store-search-empty")
                .w_full()
                .min_w(0.0)
                .child(
                    text(l(s, "没有匹配的插件", "No plugins match your search"))
                        .font(ty.base)
                        .color(t.foreground_subtle),
                )
        } else {
            card_grid(s, &results, "search", t, k)
        };
        list = list.child(store_section(
            "plugin-store-search-results",
            &title,
            content,
            t,
        ));
        return list;
    }

    if !ui_items.is_empty() {
        let ui_section =
            col()
                .key("plugin-store-ui-section")
                .w_full()
                .min_w(0.0)
                .py(16.0)
                .gap(0.0)
                .child(
                    row()
                        .key("plugin-store-ui-heading")
                        .w_full()
                        .px(8.0)
                        .pb(8.0)
                        .child(
                            text(l(s, "应用插件", "App plugins"))
                                .font(lg_medium(t))
                                .color(t.foreground),
                        ),
                )
                .child(
                    el().key("plugin-store-ui-rule")
                        .w_full()
                        .h(1.0)
                        .fill(t.surface),
                )
                .child(col().key("plugin-store-ui-content").w_full().mt(8.0).child(
                    collapsible_group(s, &format!("ui:{segment}"), &ui_refs, t, k),
                ));
        list = list.child(ui_section);
    }

    if segment != "personal" {
        if segment == "community" && segment_items.is_empty() && !data.loading {
            list = list.child(
                row()
                    .key("plugin-store-community-empty")
                    .w_full()
                    .justify_center()
                    .py(32.0)
                    .child(
                        text(l(s, "暂无社区插件", "No community plugins yet"))
                            .font(ty.base)
                            .color(t.foreground_subtle),
                    ),
            );
        }
        let public_items: Vec<&PluginItem> = segment_items
            .iter()
            .copied()
            .filter(|item| !item.is_ui_app)
            .collect();
        let featured = select_featured(&segment_items, &data.featured_refs);
        let featured_refs: Vec<&PluginItem> = featured.iter().collect();
        // 精选/先前分类已渲染的插件不再在后续分类重复出现。
        let mut seen_ids: HashSet<String> = featured.iter().map(|item| item.id.clone()).collect();
        let mut groups = category_groups(&public_items);
        for (_, entries) in groups.iter_mut() {
            entries.retain(|item| seen_ids.insert(item.id.clone()));
        }
        groups.retain(|(_, entries)| !entries.is_empty());
        if data.loading
            || !groups.is_empty()
            || !featured.is_empty()
            || (segment == "public" && ui_items.is_empty())
        {
            if featured.is_empty() && groups.is_empty() {
                let label = if data.loading {
                    l(s, "正在加载插件…", "Loading plugins…")
                } else {
                    l(s, "暂无市场插件", "No marketplace plugins found")
                };
                list = list.child(
                    row()
                        .key("plugin-store-market-empty")
                        .w_full()
                        .min_w(0.0)
                        .px(16.0)
                        .py(12.0)
                        .radius(12.0)
                        .border(1.0, t.border)
                        .child(text(label).font(ty.base).color(t.foreground_subtle).wrap()),
                );
            } else {
                if !featured.is_empty() {
                    list = list.child(store_section(
                        "plugin-store-featured",
                        &l(s, "精选", "Featured"),
                        card_grid(s, &featured_refs, "featured", t, k),
                        t,
                    ));
                }
                for (category, entries) in groups {
                    let refs: Vec<&PluginItem> = entries.iter().collect();
                    let title = category_label(s, &category);
                    let group = collapsible_group(s, &format!("category:{category}"), &refs, t, k);
                    list = list.child(store_section(
                        &format!("plugin-store-category-{category}"),
                        &title,
                        group,
                        t,
                    ));
                }
            }
        }
    } else {
        let personal_items: Vec<&PluginItem> = segment_items
            .iter()
            .copied()
            .filter(|item| !item.is_ui_app)
            .collect();
        let mut grouped: Vec<(String, Vec<PluginItem>)> = Vec::new();
        for item in &personal_items {
            if let Some((_, entries)) = grouped
                .iter_mut()
                .find(|(marketplace, _)| marketplace == &item.marketplace)
            {
                entries.push((*item).clone());
            } else {
                grouped.push((item.marketplace.clone(), vec![(*item).clone()]));
            }
        }
        grouped.sort_by(|left, right| {
            let left_updated = data
                .marketplaces
                .iter()
                .find(|m| m.id == left.0)
                .map(|m| m.last_updated.clone())
                .unwrap_or_default();
            let right_updated = data
                .marketplaces
                .iter()
                .find(|m| m.id == right.0)
                .map(|m| m.last_updated.clone())
                .unwrap_or_default();
            right_updated.cmp(&left_updated).then_with(|| {
                marketplace_display_name(s, &left.0, &data.marketplaces)
                    .cmp(&marketplace_display_name(s, &right.0, &data.marketplaces))
            })
        });
        if grouped.is_empty() {
            list = list.child(
                row()
                    .key("plugin-store-personal-empty")
                    .w_full()
                    .min_w(0.0)
                    .px(16.0)
                    .py(12.0)
                    .radius(12.0)
                    .border(1.0, t.border)
                    .child(
                        text(l(
                            s,
                            "个人来源还没有插件。用右上角「创建」添加市场源。",
                            "No plugins from personal sources yet. Use Create to add a marketplace source.",
                        ))
                        .font(ty.base)
                        .color(t.foreground_subtle)
                        .wrap()
                        .w_full()
                        .min_w(0.0),
                    ),
            );
        } else {
            for (marketplace, mut entries) in grouped {
                entries.sort_by(|left, right| {
                    left.display_name
                        .to_lowercase()
                        .cmp(&right.display_name.to_lowercase())
                });
                let refs: Vec<&PluginItem> = entries.iter().collect();
                let title = marketplace_display_name(s, &marketplace, &data.marketplaces);
                let group =
                    collapsible_group(s, &format!("marketplace:{marketplace}"), &refs, t, k);
                list = list.child(store_section(
                    &format!("plugin-store-marketplace-{marketplace}"),
                    &title,
                    group,
                    t,
                ));
            }
        }
    }
    list
}

// ── Detail view ─────────────────────────────────────────────────────────────

fn https_url(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        String::new()
    }
}

fn pick_https(cands: &[&Value], keys: &[&str]) -> String {
    for container in cands {
        for key in keys {
            if let Some(value) = container.get(*key) {
                if let Some(text) = value.as_str() {
                    let url = https_url(text);
                    if !url.is_empty() {
                        return url;
                    }
                } else if let Some(obj) = value.as_object() {
                    if let Some(text) = obj.get("url").and_then(Value::as_str) {
                        let url = https_url(text);
                        if !url.is_empty() {
                            return url;
                        }
                    }
                }
            }
        }
    }
    String::new()
}

fn parse_component_items(value: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    if let Some(items) = value.as_array() {
        for item in items {
            match item {
                Value::String(text) => {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        out.push((trimmed.to_string(), String::new()));
                    }
                }
                Value::Object(map) => {
                    let name = ["name", "id", "title", "displayName"]
                        .iter()
                        .find_map(|key| map.get(*key).and_then(Value::as_str))
                        .map(str::trim)
                        .filter(|text| !text.is_empty());
                    if let Some(name) = name {
                        let desc = ["description", "summary", "detail"]
                            .iter()
                            .find_map(|key| map.get(*key).and_then(Value::as_str))
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        out.push((name.to_string(), desc));
                    }
                }
                _ => {}
            }
        }
        return out;
    }
    if let Some(map) = value.as_object() {
        if let Some(items) = map.get("items").and_then(Value::as_array) {
            return parse_component_items(&Value::Array(items.clone()));
        }
        for (key, item) in map {
            match item {
                Value::String(text) => {
                    out.push((key.clone(), text.trim().to_string()));
                }
                Value::Bool(true) => {
                    out.push((key.clone(), String::new()));
                }
                Value::Object(obj) => {
                    let name = ["name", "id", "title"]
                        .iter()
                        .find_map(|field| obj.get(*field).and_then(Value::as_str))
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                        .unwrap_or(key.as_str());
                    let desc = ["description", "summary", "detail"]
                        .iter()
                        .find_map(|field| obj.get(*field).and_then(Value::as_str))
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    out.push((name.to_string(), desc));
                }
                _ => {}
            }
        }
    }
    out
}

fn kind_from_key(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "mcp" | "mcps" | "mcpservers" | "mcp_servers" | "mcp-servers" => Some("mcp"),
        "skill" | "skills" => Some("skill"),
        "command" | "commands" => Some("command"),
        "agent" | "agents" | "subagent" | "subagents" | "sub_agents" => Some("agent"),
        "hook" | "hooks" => Some("hook"),
        _ => None,
    }
}

fn merge_component_value(
    by_kind: &mut HashMap<&'static str, Vec<(String, String)>>,
    value: &Value,
) {
    if let Some(groups) = value.as_array() {
        for group in groups {
            let Some(obj) = group.as_object() else {
                continue;
            };
            let kind_raw = obj
                .get("kind")
                .or_else(|| obj.get("type"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let Some(kind) = kind_from_key(kind_raw) else {
                continue;
            };
            let items = obj
                .get("items")
                .map(parse_component_items)
                .unwrap_or_default();
            if !items.is_empty() {
                by_kind.entry(kind).or_default().extend(items);
            }
        }
    } else if let Some(map) = value.as_object() {
        for (key, group_value) in map {
            let Some(kind) = kind_from_key(key) else {
                continue;
            };
            let items = parse_component_items(group_value);
            if !items.is_empty() {
                by_kind.entry(kind).or_default().extend(items);
            }
        }
    }
}

fn component_sections(
    item: &PluginItem,
    describe: Option<&Value>,
) -> Vec<(&'static str, Vec<(String, String)>)> {
    let mut by_kind: HashMap<&'static str, Vec<(String, String)>> = HashMap::new();
    if let Some(plugin) = describe {
        if let Some(components) = plugin.get("components") {
            merge_component_value(&mut by_kind, components);
        }
        if by_kind.is_empty() {
            if let Some(info) = plugin.get("info").and_then(|v| v.get("components")) {
                merge_component_value(&mut by_kind, info);
            }
        }
    }
    if by_kind.is_empty() && (item.installed || describe.is_none()) && !item.components.is_null() {
        merge_component_value(&mut by_kind, &item.components);
    }
    let order: [&'static str; 5] = ["mcp", "skill", "command", "agent", "hook"];
    let mut out = Vec::new();
    for kind in order {
        if let Some(items) = by_kind.remove(kind) {
            if !items.is_empty() {
                let mut dedup: Vec<(String, String)> = Vec::new();
                for entry in items {
                    if let Some(existing) = dedup.iter_mut().find(|(name, _)| name == &entry.0) {
                        if existing.1.is_empty() && !entry.1.is_empty() {
                            existing.1 = entry.1;
                        }
                    } else {
                        dedup.push(entry);
                    }
                }
                out.push((kind, dedup));
            }
        }
    }
    out
}

fn component_label(s: &AppState, kind: &str) -> String {
    match kind {
        "mcp" => l(s, "MCP 服务器", "MCP servers"),
        "skill" => l(s, "技能", "Skills"),
        "command" => l(s, "命令", "Commands"),
        "agent" => l(s, "子智能体", "Subagents"),
        "hook" => l(s, "Hooks", "Hooks"),
        _ => kind.to_string(),
    }
}

fn component_icon(kind: &str) -> &'static Icon {
    match kind {
        "mcp" => &ICON_SERVER,
        "skill" => &ICON_WAND_SPARKLES,
        "command" => &icons::SQUARE_TERMINAL,
        "agent" => &icons::BOT,
        "hook" => &icons::ANCHOR,
        _ => &icons::BLOCKS,
    }
}

fn grant_label(s: &AppState, grant: &str) -> String {
    match grant {
        "sessions.read" => l(s, "读取会话", "Read sessions"),
        "sessions.write" => l(s, "读写会话", "Read and change sessions"),
        "sessions.fullAccess" => l(
            s,
            "读写会话（含完全访问）",
            "Read and change sessions, with full access",
        ),
        "notifications" => l(s, "发送系统通知", "Send system notifications"),
        other => other.to_string(),
    }
}

fn detail_item_merged<'a>(
    s: &'a AppState,
    item: &'a PluginItem,
) -> (PluginItem, Option<&'a Value>) {
    let describe = describe_data(s, item);
    let mut merged = item.clone();
    if let Some(plugin) = describe {
        let cands = containers_of(Some(plugin));
        if merged.components.is_null() {
            if let Some(components) = pick_value(&cands, &["components"]) {
                merged.components = components.clone();
            }
        }
        if merged.description.is_empty() {
            merged.description = pick_str(&cands, &["description"]);
        }
        if merged.version.is_empty() {
            merged.version = pick_str(&cands, &["version"]);
        }
        if merged.author.is_empty() {
            merged.author = pick_str(&cands, &["author", "publisher", "developer"]);
        }
        if merged.root_path.is_empty() {
            merged.root_path = pick_str(&cands, &["rootPath", "root_path", "installPath"]);
        }
        if merged.diagnostics.is_empty() {
            merged.diagnostics =
                string_array_value(pick_value(&cands, &["diagnostics", "warnings"]));
        }
        if merged.example_prompts.is_empty() {
            merged.example_prompts = pick_localized_list(
                s,
                &cands,
                &["examplePrompts", "example_prompts"],
                &["examplePromptsI18n", "examplePrompts_i18n"],
            );
        }
        if merged.permissions.is_empty() {
            merged.permissions = string_array_value(pick_value(&cands, &["permissions"]));
        }
        if merged.ui_surfaces.is_empty() {
            for container in &cands {
                if let Some(items) = container
                    .get("uiSurfaces")
                    .or_else(|| container.get("surfaces"))
                    .and_then(Value::as_array)
                {
                    for item in items {
                        let title = if let Some(text) = item.as_str() {
                            text.trim().to_string()
                        } else if let Some(obj) = item.as_object() {
                            ["title", "name", "id"]
                                .iter()
                                .find_map(|key| obj.get(*key).and_then(Value::as_str))
                                .unwrap_or("")
                                .to_string()
                        } else {
                            String::new()
                        };
                        if !title.is_empty() && !merged.ui_surfaces.contains(&title) {
                            merged.ui_surfaces.push(title);
                        }
                    }
                }
            }
        }
    }
    (merged, describe)
}

fn detail_hero(s: &AppState, item: &PluginItem, t: &ZCodeTokens, k: &Kit) -> Option<El> {
    let hero_url = https_url(&item.hero_url);
    if hero_url.is_empty() && item.example_prompts.is_empty() {
        return None;
    }
    let mut hero_inner = col()
        .key("plugin-store-hero-inner")
        .w_full()
        .items_center()
        .justify_center()
        .gap(16.0)
        .padding(20.0);
    if item.example_prompts.is_empty() {
        hero_inner = hero_inner
            .child(plugin_avatar(
                item,
                "plugin-store-hero-fallback",
                72.0,
                20.0,
                t,
            ))
            .child(
                text(item.display_name.clone())
                    .font(lg_semibold(t))
                    .color(t.foreground)
                    .align(rune::Align::Center),
            );
    } else {
        let item_clone = item.clone();
        for (index, prompt) in item.example_prompts.iter().enumerate() {
            let prompt_owned = prompt.clone();
            let item_for_click = item_clone.clone();
            let pill = row()
                .key(format!("plugin-store-example-prompt-{index}"))
                .w_full()
                .max_w(640.0)
                .items_center()
                .gap(10.0)
                .px(14.0)
                .py(10.0)
                .radius(24.0)
                .fill(Color::BLACK.alpha(0.75))
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, Color::WHITE.alpha(0.7))
                .role("button")
                .label(prompt.clone())
                .transition(Transition::none())
                .child(plugin_avatar(
                    &item_clone,
                    &format!("plugin-store-example-prompt-{index}"),
                    28.0,
                    8.0,
                    t,
                ))
                .child(
                    text(item.display_name.clone())
                        .font(t.typography().base_medium)
                        .color(Color::WHITE.alpha(0.7))
                        .nowrap()
                        .shrink_by(0.0),
                )
                .child(
                    text(prompt.clone())
                        .font(t.typography().base)
                        .color(Color::WHITE)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    row()
                        .key(format!("plugin-store-example-prompt-arrow-{index}"))
                        .size(36.0, 36.0)
                        .items_center()
                        .justify_center()
                        .shrink_by(0.0)
                        .radius(18.0)
                        .fill(Color::WHITE.alpha(0.15))
                        .child(
                            rune::icon(&icons::ARROW_RIGHT, 16.0)
                                .color(Color::WHITE)
                                .a11y_hidden(),
                        ),
                )
                .hover_fill(Color::BLACK.alpha(0.85))
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    open_try_prompt(s, &item_for_click, &prompt_owned);
                    tx.instant();
                });
            hero_inner = hero_inner.child(pill);
        }
    }
    let hero = col()
        .key("plugin-store-hero-wrapper")
        .w_full()
        .min_w(0.0)
        .radius(12.0)
        .clip_rounded(12.0)
        .border(1.0, t.border)
        .fill(t.background_alt)
        .gradient(t.primary.alpha(0.08), t.icon_blue.alpha(0.12))
        .child(
            col()
                .key("plugin-store-hero-overlay")
                .w_full()
                .min_w(0.0)
                .child(hero_inner),
        );
    let mut wrap = el()
        .key("plugin-store-hero")
        .w_full()
        .min_w(0.0)
        .child(hero);
    if !hero_url.is_empty() {
        wrap = wrap.child(
            icon_btn(
                "plugin-store-preview-open",
                &icons::MAXIMIZE_2,
                &l(s, "放大效果图", "Enlarge preview"),
                BtnKind::Secondary,
                BtnSize::Icon,
                16.0,
                false,
                false,
                |_s: &mut AppState, tx: &mut Tx| {
                    HERO_PREVIEW_OPEN.with(|cell| cell.set(true));
                    tx.instant();
                },
                t,
                k,
            )
            .pin(None, Some(12.0), Some(12.0), None),
        );
    }
    Some(wrap)
}

fn grant_notice_section(s: &AppState, item: &PluginItem, t: &ZCodeTokens) -> Option<El> {
    if item.installed {
        if item.permissions.is_empty() {
            return None;
        }
        let ty = t.typography();
        let section = col()
            .key("extension-permissions")
            .w_full()
            .min_w(0.0)
            .gap(8.0)
            .child(
                row()
                    .key("extension-permissions-heading")
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
                    .pb(8.0)
                    .child(
                        text(l(s, "权限", "Permissions"))
                            .font(lg_semibold(t))
                            .color(t.foreground),
                    )
                    .child(status_badge(
                        "extension-permissions-status",
                        &if item.enabled {
                            l(s, "已授予", "Granted")
                        } else {
                            l(s, "已授予（插件未启用）", "Granted (plugin disabled)")
                        },
                        None,
                        t.success_surface,
                        t.success_surface_foreground,
                        t,
                    )),
            )
            .child(
                col()
                    .key("extension-permissions-grants")
                    .w_full()
                    .gap(4.0)
                    .children(
                        item.permissions
                            .iter()
                            .enumerate()
                            .map(|(index, grant)| {
                                row()
                                    .key(format!("extension-permissions-grant-{index}"))
                                    .w_full()
                                    .min_w(0.0)
                                    .child(
                                        text(grant_label(s, grant))
                                            .font(ty.base)
                                            .color(t.foreground_subtle),
                                    )
                            })
                            .collect::<Vec<_>>(),
                    ),
            )
            .child(
                text(l(
                    s,
                    "任何已启用的扩展在技术上都能使用这些权限。",
                    "Any enabled extension can technically use these permissions.",
                ))
                .font(ty.base)
                .color(t.foreground_subtle)
                .wrap(),
            );
        return Some(section);
    }
    let notice_present = item.extension_summary.is_some()
        || !item.permissions.is_empty()
        || item
            .raw
            .get("extensionSummary")
            .is_some_and(|value| value.is_object());
    if !notice_present {
        return None;
    }
    let ty = t.typography();
    let mut section = col()
        .key("plugin-store-extension-notice")
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .child(
            row()
                .key("plugin-store-extension-heading")
                .w_full()
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
                .pb(8.0)
                .child(
                    text(l(s, "含常驻代码", "Includes resident code"))
                        .font(lg_semibold(t))
                        .color(t.foreground),
                ),
        )
        .child(
            text(l(
                s,
                "启用后，插件的扩展代码在 ZCode 里常驻运行。",
                "When enabled, the plugin's extension code keeps running inside ZCode.",
            ))
            .font(ty.base)
            .color(t.foreground)
            .wrap()
            .w_full()
            .min_w(0.0),
        )
        .child(
            text(l(s, "申请的权限", "Requested permissions"))
                .font(ty.base_medium)
                .color(t.foreground),
        );
    if item.permissions.is_empty() {
        section = section.child(
            text(l(s, "不申请权限", "No permissions requested"))
                .key("plugin-store-extension-no-grants")
                .font(ty.base)
                .color(t.foreground_subtle),
        );
    } else {
        let mut list = col().key("plugin-store-extension-grants").w_full().gap(4.0);
        for (index, grant) in item.permissions.iter().enumerate() {
            list = list.child(
                text(grant_label(s, grant))
                    .key(format!("plugin-store-extension-grant-{index}"))
                    .font(ty.base)
                    .color(t.foreground_subtle),
            );
        }
        section = section.child(list);
    }
    if item
        .permissions
        .iter()
        .any(|grant| grant == "sessions.fullAccess")
    {
        section = section.child(
            row()
                .key("plugin-store-extension-full-access")
                .w_full()
                .min_w(0.0)
                .px(12.0)
                .py(8.0)
                .radius(8.0)
                .fill(t.warning_surface)
                .child(
                    text(l(
                        s,
                        "完全访问：插件可以把它项目里的会话切到完全访问，Agent 读写文件、运行命令、访问网络都不再询问。只授予你信任的插件。",
                        "Full access: the plugin can switch sessions in its project to full access, so the Agent reads and writes files, runs commands and uses the network without asking. Only grant this to plugins you trust.",
                    ))
                    .font(ty.base)
                    .color(t.warning_surface_foreground)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
                ),
        );
    }
    section = section.child(
        text(l(
            s,
            "这里只是说明。安装后，要在授权对话框里授权，插件才能使用这些权限。",
            "For information only. After you install, the plugin can use these permissions only after you grant them in the permission dialog.",
        ))
        .font(ty.sm)
        .color(t.foreground_subtle)
        .wrap()
        .w_full()
        .min_w(0.0),
    );
    Some(section)
}

fn detail_view(s: &AppState, data: &StoreDataset, t: &ZCodeTokens, k: &Kit) -> Option<El> {
    let plugin_id = s.m3.selected_store_plugin.clone()?;
    let base_item = find_item(&data.items, &plugin_id)?;
    let (item, describe) = detail_item_merged(s, base_item);
    let ty = t.typography();
    let mut root = col()
        .key("plugin-store-detail")
        .w_full()
        .min_w(0.0)
        .gap(20.0)
        .transition(Transition::none());

    // Back link is rendered by the page root; detail content starts with header.
    let mut title_left = row()
        .key("plugin-store-detail-title-left")
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .gap(8.0)
        .child(
            text(item.display_name.clone())
                .key("plugin-store-detail-title")
                .font(text_ui_xl_medium(t))
                .color(t.foreground)
                .wrap()
                .min_w(0.0),
        );
    for badge in card_badges(s, &item, t, "plugin-store-detail") {
        title_left = title_left.child(badge);
    }
    let mut actions = row()
        .key("plugin-store-detail-actions")
        .flex_wrap()
        .items_center()
        .gap(8.0);
    if item.installed {
        if let Some(update) = update_button(s, &item, "plugin-store-card", BtnSize::Lg, t, k) {
            actions = actions.child(update);
        }
        let menu_open = DETAIL_MENU_OPEN.with(|cell| cell.get());
        actions = actions.child(icon_btn(
            "plugin-store-item-menu",
            &icons::ELLIPSIS,
            &l(s, "更多操作", "More actions"),
            BtnKind::Outline,
            BtnSize::IconLg,
            16.0,
            false,
            false,
            |_s: &mut AppState, tx: &mut Tx| {
                DETAIL_MENU_OPEN.with(|cell| cell.set(!cell.get()));
                tx.instant();
            },
            t,
            k,
        ));
        let _ = menu_open;
        if let Some(open_ui) = open_ui_button(s, &item, "plugin-store", BtnSize::Lg, t, k) {
            actions = actions.child(open_ui);
        } else {
            let item_clone = item.clone();
            actions = actions.child(btn(
                "plugin-store-try-now",
                &l(s, "立即试用", "Try now"),
                Some(&ICON_MESSAGES_SQUARE),
                BtnKind::Primary,
                BtnSize::Lg,
                false,
                false,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    open_try_prompt(s, &item_clone, "");
                    tx.instant();
                },
                t,
                k,
            ));
        }
    } else {
        actions = actions.child(install_button(s, &item, "plugin-store-detail", true, t, k));
    }
    let title_row = row()
        .key("plugin-store-title-actions")
        .w_full()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(12.0)
        .child(title_left)
        .child(actions);
    let mut header = col()
        .key("plugin-store-detail-header")
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .child(plugin_avatar(
            &item,
            "plugin-store-detail-header",
            64.0,
            16.0,
            t,
        ))
        .child(title_row);
    if !item.description.is_empty() {
        header = header.child(
            text(item.description.clone())
                .key("plugin-store-description")
                .font(base_relaxed(t))
                .color(t.foreground_subtle)
                .wrap()
                .w_full()
                .min_w(0.0),
        );
    }
    if item.orphaned {
        header = header.child(
            row()
                .key("plugin-store-source-degraded")
                .w_full()
                .min_w(0.0)
                .items_center()
                .gap(6.0)
                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.warning))
                .child(
                    text(l(
                        s,
                        "市场来源已缺失。插件仍可使用，但暂时无法更新。",
                        "Marketplace source is missing. This plugin remains usable, but updates are unavailable.",
                    ))
                    .font(ty.base)
                    .color(t.warning)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
                ),
        );
    }
    if item.install_blocked && !item.installed {
        header = header.child(
            row()
                .key("plugin-store-extension-incompatible")
                .w_full()
                .min_w(0.0)
                .items_center()
                .gap(6.0)
                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.warning))
                .child(
                    text(l(
                        s,
                        "这个插件需要更新版本的 ZCode。更新 ZCode 后再安装。",
                        "This plugin needs a newer version of ZCode. Update ZCode, then install it.",
                    ))
                    .font(ty.base)
                    .color(t.warning)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
                ),
        );
    }
    if DETAIL_MENU_OPEN.with(|cell| cell.get()) && item.installed {
        header = header.child(
            row()
                .key("plugin-store-detail-menu-row")
                .w_full()
                .justify_end()
                .child(item_menu_panel(s, &item, true, t, "plugin-store-detail")),
        );
    }
    root = root.child(header);

    if let Some(hero) = detail_hero(s, &item, t, k) {
        root = root.child(hero);
    }

    // Component breakdown.
    let describing = s.m3_is_loading("plugins.describe") || s.m3_is_loading("pluginDetail");
    let describe_error = s
        .m3_error("pluginDetail")
        .or_else(|| s.m3_error("plugins.describe"));
    // 未安装条目以 plugins.describe 为权威；加载中或缺省时不回退到目录占位组件。
    let sections = if item.installed || describe.is_some() {
        component_sections(&item, describe)
    } else {
        Vec::new()
    };
    let has_sections = !sections.is_empty();
    let mut component_col = col()
        .key("plugin-store-components")
        .w_full()
        .min_w(0.0)
        .gap(20.0);
    let mut components_rendered = false;
    if !item.installed && sections.is_empty() {
        if describe_error.is_some_and(|msg| !msg.trim().is_empty()) {
            let retry_id = item.id.clone();
            components_rendered = true;
            component_col = component_col.child(
                row()
                    .key("plugin-store-components-error")
                    .w_full()
                    .min_w(0.0)
                    .items_center()
                    .justify_between()
                    .gap(8.0)
                    .px(12.0)
                    .py(8.0)
                    .radius(12.0)
                    .border(1.0, t.warning.alpha(0.30))
                    .fill(t.warning.alpha(0.10))
                    .child(
                        text(l(
                            s,
                            "组件清单加载失败，仅展示可得信息。",
                            "Couldn't load the component list. Showing available info only.",
                        ))
                        .font(ty.base)
                        .color(t.foreground_subtle)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                    )
                    .child(btn(
                        "plugin-store-components-retry",
                        &l(s, "重试", "Retry"),
                        Some(&icons::REFRESH_CW),
                        BtnKind::Outline,
                        BtnSize::Sm,
                        false,
                        false,
                        false,
                        move |s: &mut AppState, tx: &mut Tx| {
                            request_describe(s, &retry_id);
                            tx.instant();
                        },
                        t,
                        k,
                    )),
            );
        } else if describing || describe.is_none() {
            components_rendered = true;
            component_col = component_col.child(
                row()
                    .key("plugin-store-components-loading")
                    .items_center()
                    .gap(8.0)
                    .py(8.0)
                    .child(
                        Loader::new()
                            .size(14.0)
                            .color(t.foreground_subtle)
                            .period(1.0)
                            .essential(true)
                            .build(k),
                    )
                    .child(
                        text(l(s, "正在加载组件…", "Loading components…"))
                            .font(ty.base)
                            .color(t.foreground_subtle),
                    ),
            );
        }
    } else if !sections.is_empty() {
        for (kind, entries) in sections {
            let mut section = col()
                .key(format!("plugin-store-component-section-{kind}"))
                .w_full()
                .min_w(0.0)
                .gap(0.0)
                .child(
                    row()
                        .key(format!("plugin-store-component-heading-{kind}"))
                        .w_full()
                        .items_baseline()
                        .gap(8.0)
                        .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
                        .pb(8.0)
                        .child(
                            text(component_label(s, kind))
                                .font(lg_semibold(t))
                                .color(t.foreground),
                        )
                        .child(
                            text(entries.len().to_string())
                                .font(ty.base)
                                .color(t.foreground_subtle),
                        ),
                );
            let mut list = col()
                .key(format!("plugin-store-component-list-{kind}"))
                .w_full()
                .min_w(0.0)
                .mt(4.0);
            for (index, (name, desc)) in entries.iter().enumerate() {
                let mut row_el = row()
                    .key(format!("plugin-store-component-item-{kind}-{index}"))
                    .w_full()
                    .min_w(0.0)
                    .items_center()
                    .gap(12.0)
                    .py(10.0)
                    .child(
                        row()
                            .key(format!("plugin-store-component-icon-{kind}-{index}"))
                            .size(28.0, 28.0)
                            .shrink_by(0.0)
                            .items_center()
                            .justify_center()
                            .radius(8.0)
                            .fill(t.surface)
                            .child(
                                rune::icon(component_icon(kind), 16.0)
                                    .color(t.foreground_subtle)
                                    .a11y_hidden(),
                            ),
                    )
                    .child(
                        col()
                            .key(format!("plugin-store-component-copy-{kind}-{index}"))
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(name.clone())
                                    .font(ty.base_medium)
                                    .color(t.foreground)
                                    .truncate()
                                    .w_full()
                                    .min_w(0.0),
                            ),
                    );
                if !desc.is_empty() {
                    row_el = row_el.child(
                        text(desc.clone())
                            .font(ty.base)
                            .color(t.foreground_subtle)
                            .truncate()
                            .grow(1.0)
                            .min_w(0.0),
                    );
                }
                if index > 0 {
                    row_el = row_el.border_sides([0.5, 0.0, 0.0, 0.0], t.border);
                }
                list = list.child(row_el);
            }
            section = section.child(list);
            components_rendered = true;
            component_col = component_col.child(section);
        }
    }
    if describe_error.is_some_and(|msg| !msg.trim().is_empty()) {
        if !item.installed && has_sections {
            let retry_id = item.id.clone();
            component_col = component_col.child(btn(
                "plugin-store-components-retry",
                &l(s, "重试", "Retry"),
                Some(&icons::REFRESH_CW),
                BtnKind::Outline,
                BtnSize::Sm,
                false,
                false,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    request_describe(s, &retry_id);
                    tx.instant();
                },
                t,
                k,
            ));
        }
    }
    if components_rendered {
        root = root.child(component_col);
    }

    // Info section.
    let mut info_cands = containers_of(describe);
    info_cands.extend(containers_of(Some(&item.raw)));
    let developer = if !item.author.is_empty() {
        item.author.clone()
    } else {
        let plugin_author = describe
            .map(|plugin| {
                pick_str(
                    &containers_of(Some(plugin)),
                    &["author", "publisher", "developer"],
                )
            })
            .unwrap_or_default();
        plugin_author
    };
    let category = category_label(s, &item.category);
    let version = item.version.clone();
    let website = pick_https(&info_cands, &["homepage", "website"]);
    let privacy = pick_https(&info_cands, &["privacyPolicy", "privacy_policy"]);
    let terms = pick_https(&info_cands, &["termsOfService", "terms_of_service"]);
    let info_rows: Vec<(String, String, bool)> = vec![
        (l(s, "开发者", "Developer"), developer, false),
        (l(s, "类别", "Category"), category, false),
        (l(s, "版本", "Version"), version, false),
        (l(s, "网站", "Website"), website, true),
        (l(s, "隐私政策", "Privacy policy"), privacy, true),
        (l(s, "服务条款", "Terms of service"), terms, true),
    ]
    .into_iter()
    .filter(|(_, value, _)| !value.trim().is_empty())
    .collect();
    if !info_rows.is_empty() {
        let mut info_col = col()
            .key("plugin-store-info")
            .w_full()
            .min_w(0.0)
            .gap(12.0)
            .child(
                row()
                    .key("plugin-store-info-heading")
                    .w_full()
                    .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
                    .pb(8.0)
                    .child(
                        text(l(s, "信息", "Information"))
                            .font(lg_semibold(t))
                            .color(t.foreground),
                    ),
            );
        for (index, (label, value, is_link)) in info_rows.into_iter().enumerate() {
            let row_el = row()
                .key(format!("plugin-store-info-row-{index}"))
                .w_full()
                .min_w(0.0)
                .items_center()
                .gap(12.0)
                .child(
                    text(label.clone())
                        .font(ty.base)
                        .color(t.foreground_subtle)
                        .w(128.0)
                        .shrink_by(0.0)
                        .nowrap(),
                )
                .child(if is_link {
                    let url = value.clone();
                    let click_url = url.clone();
                    let aria = format!("{label}: {url}");
                    row()
                        .key(format!("plugin-store-info-link-{index}"))
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            icon_btn(
                                &format!("plugin-store-info-open-{index}"),
                                &icons::EXTERNAL_LINK,
                                &aria,
                                BtnKind::Ghost,
                                BtnSize::Icon,
                                14.0,
                                false,
                                false,
                                move |_s: &mut AppState, tx: &mut Tx| {
                                    let _ = tx.open_url(&click_url);
                                },
                                t,
                                k,
                            )
                            .help(url.clone()),
                        )
                } else {
                    text(value)
                        .font(ty.base)
                        .color(t.foreground)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0)
                });
            info_col = info_col.child(row_el);
        }
        root = root.child(info_col);
    }

    if let Some(notice) = grant_notice_section(s, &item, t) {
        root = root.child(notice);
    }

    if item.is_ui_app {
        let mut ui_col = col()
            .key("plugin-store-ui-capability")
            .w_full()
            .min_w(0.0)
            .gap(8.0)
            .child(
                text(l(
                    s,
                    "提供可在侧边面板打开的交互界面。",
                    "Provides interactive interfaces that open in the side pane.",
                ))
                .font(lg_semibold(t))
                .color(t.foreground),
            );
        for (index, surface) in item.ui_surfaces.iter().enumerate() {
            ui_col = ui_col.child(
                text(surface.clone())
                    .key(format!("plugin-store-ui-surface-{index}"))
                    .font(ty.base)
                    .color(t.foreground_subtle),
            );
        }
        root = root.child(ui_col);
    }

    // Advanced section (only when installed detail info exists, matching ZCode injection).
    if item.installed {
        let open = ADVANCED_OPEN.with(|cell| cell.get());
        let mut advanced = col()
            .key("plugin-store-advanced")
            .w_full()
            .min_w(0.0)
            .gap(12.0)
            .pt(12.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], t.border);
        advanced = advanced.child(
            row()
                .key("plugin-store-advanced-toggle")
                .items_center()
                .gap(8.0)
                .role("button")
                .label(l(s, "高级信息", "Advanced details"))
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .on_press(|_s: &mut AppState, tx: &mut Tx| {
                    ADVANCED_OPEN.with(|cell| cell.set(!cell.get()));
                    tx.instant();
                })
                .child(
                    rune::icon(
                        if open {
                            &icons::CHEVRON_DOWN
                        } else {
                            &icons::CHEVRON_RIGHT
                        },
                        14.0,
                    )
                    .color(t.foreground_subtle)
                    .a11y_hidden(),
                )
                .child(
                    text(l(s, "高级信息", "Advanced details"))
                        .font(ty.base_medium)
                        .color(t.foreground_subtle),
                ),
        );
        if open {
            if item.update_available && item.installed && !item.orphaned {
                let update_label = if item.update_status == "update-available" {
                    replace_token(
                        &l(
                            s,
                            "有可用更新 → v{version}",
                            "Update available → v{version}",
                        ),
                        "version",
                        &item.latest_version,
                    )
                } else {
                    l(s, "有不同版本可用", "A different version is available")
                };
                let update_id = item.id.clone();
                advanced = advanced.child(
                    row()
                        .key("plugin-store-detail-update-card")
                        .w_full()
                        .min_w(0.0)
                        .items_center()
                        .justify_between()
                        .gap(8.0)
                        .px(12.0)
                        .py(8.0)
                        .radius(12.0)
                        .border(1.0, t.border)
                        .fill(t.card)
                        .child(
                            col()
                                .key("plugin-store-detail-update-copy")
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text(update_label).font(ty.base_medium).color(t.foreground))
                                .child(
                                    text(l(s, "将在新会话中生效", "Takes effect in new sessions"))
                                        .font(ty.xs)
                                        .color(t.foreground_subtle),
                                ),
                        )
                        .child(btn(
                            "plugin-store-detail-update",
                            &l(s, "更新", "Update"),
                            None,
                            BtnKind::Outline,
                            BtnSize::Sm,
                            false,
                            s.m3_is_loading("plugins.update"),
                            s.m3_is_loading("plugins.update"),
                            move |s: &mut AppState, tx: &mut Tx| {
                                update_item(s, &update_id);
                                tx.instant();
                            },
                            t,
                            k,
                        )),
                );
            }
            if !item.diagnostics.is_empty() {
                let mut warnings = col()
                    .key("plugin-store-detail-warnings")
                    .w_full()
                    .gap(4.0)
                    .child(
                        text(l(s, "警告", "Warnings"))
                            .font(ty.xs_medium)
                            .color(t.foreground),
                    );
                for (index, warning) in item.diagnostics.iter().enumerate() {
                    warnings = warnings.child(
                        text(warning.clone())
                            .key(format!("plugin-store-detail-warning-{index}"))
                            .font(ty.xs)
                            .color(t.warning)
                            .wrap(),
                    );
                }
                advanced = advanced.child(warnings);
            }
            if !item.root_path.is_empty() {
                advanced = advanced.child(
                    row()
                        .key("plugin-store-detail-root-path")
                        .w_full()
                        .min_w(0.0)
                        .items_center()
                        .gap(12.0)
                        .child(
                            text(l(s, "根路径", "Root path"))
                                .font(ty.base)
                                .color(t.foreground_subtle)
                                .w(128.0)
                                .shrink_by(0.0),
                        )
                        .child(
                            text(item.root_path.clone())
                                .font(ty.mono)
                                .color(t.foreground)
                                .truncate()
                                .grow(1.0)
                                .min_w(0.0),
                        ),
                );
            }
            if let Some(plugin) = describe {
                if let Some(hooks) = plugin.get("hookDetails").and_then(Value::as_array) {
                    if !hooks.is_empty() {
                        let mut hook_col = col()
                            .key("plugin-store-detail-hooks")
                            .w_full()
                            .gap(6.0)
                            .child(
                                text(l(s, "Hooks", "Hooks"))
                                    .font(ty.base_medium)
                                    .color(t.foreground),
                            );
                        for (index, hook) in hooks.iter().enumerate() {
                            let summary =
                                hook.as_str().map(ToOwned::to_owned).unwrap_or_else(|| {
                                    pick_str(
                                        &[hook],
                                        &["command", "event", "name", "statusMessage"],
                                    )
                                });
                            if !summary.is_empty() {
                                hook_col = hook_col.child(
                                    text(summary)
                                        .key(format!("plugin-store-detail-hook-{index}"))
                                        .font(ty.sm)
                                        .color(t.foreground_subtle),
                                );
                            }
                        }
                        advanced = advanced.child(hook_col);
                    }
                }
            }
        }
        root = root.child(advanced);
    }
    Some(root)
}

// ── Manage view ─────────────────────────────────────────────────────────────

fn manage_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    col()
        .key("plugin-store-manage")
        .w_full()
        .min_w(0.0)
        .gap(16.0)
        .transition(Transition::none())
        .child(
            row()
                .key("plugin-store-manage-header")
                .w_full()
                .items_center()
                .gap(8.0)
                .child(icon_btn(
                    "plugin-store-manage-back",
                    &icons::ARROW_LEFT,
                    &l(s, "返回", "Back"),
                    BtnKind::Ghost,
                    BtnSize::Icon,
                    16.0,
                    false,
                    false,
                    |s: &mut AppState, tx: &mut Tx| {
                        back_to_store(s);
                        tx.instant();
                    },
                    t,
                    k,
                ))
                .child(
                    text(l(s, "插件管理", "Manage plugins"))
                        .font(text_ui_xl(t))
                        .color(t.foreground),
                ),
        )
        .child(
            col()
                .key("plugin-store-manage-body")
                .w_full()
                .min_w(0.0)
                .child(super::capabilities::plugin_view(s, t, k)),
        )
}

// ── Modal overlays ──────────────────────────────────────────────────────────

fn modal_layer(
    key: &str,
    card: El,
    est_height: f32,
    on_close: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let cancel = std::rc::Rc::new(on_close);
    let cancel_scrim = cancel.clone();
    let cancel_escape = cancel.clone();
    let scrim = el()
        .key(format!("{key}-scrim"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(Color::BLACK.alpha(0.50))
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            cancel_scrim(s, tx);
            tx.instant();
        });
    let window_height = rune::memo::window_height().unwrap_or(900.0);
    let top_pad = ((window_height - 48.0 - est_height) * 0.5).clamp(24.0, 480.0);
    let host = el()
        .key(format!("{key}-host"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .items_center()
        .justify_start()
        .px(24.0)
        .pt(top_pad)
        .pb(24.0)
        .child(card);
    col()
        .key(format!("{key}-layer"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .w_full()
        .h_full()
        .transition(Transition::none())
        .on_escape(move |s: &mut AppState, tx: &mut Tx| {
            cancel_escape(s, tx);
            tx.instant();
        })
        .child(scrim)
        .child(host)
}

fn uninstall_dialog(s: &AppState, data: &StoreDataset, t: &ZCodeTokens, k: &Kit) -> Option<El> {
    let id = UNINSTALL_PENDING.with(|cell| cell.borrow().clone())?;
    let name = data
        .items
        .iter()
        .find(|item| item.id == id)
        .map(|item| item.display_name.clone())
        .unwrap_or_else(|| id.clone());
    let ty = t.typography();
    let pending = s.m3_is_loading("plugins.uninstall");
    let title = replace_token(&l(s, "卸载 {name}？", "Uninstall {name}?"), "name", &name);
    let id_cancel = id.clone();
    let id_confirm = id.clone();
    let card = col()
        .key("plugin-store-uninstall-dialog")
        .w(420.0)
        .max_w_frac(0.9)
        .gap(12.0)
        .radius(16.0)
        .border(1.0, t.popover_border)
        .fill(t.popover)
        .shadow(8.0, 28.0, Color::BLACK.alpha(0.30))
        .padding(20.0)
        .role("alertdialog")
        .label(title.clone())
        .child(
            text(title)
                .font(lg_medium(t))
                .color(t.foreground)
                .wrap()
                .w_full()
                .min_w(0.0),
        )
        .child(
            text(l(
                s,
                "将删除该插件的缓存文件、数据目录以及已保存的配置。此操作无法撤销。",
                "This removes the plugin's cached files, its data directory, and any saved configuration. This cannot be undone.",
            ))
            .font(ty.base)
            .color(t.foreground_subtle)
            .wrap()
            .w_full()
            .min_w(0.0),
        )
        .child(
            row()
                .key("plugin-store-uninstall-actions")
                .w_full()
                .items_center()
                .justify_end()
                .gap(8.0)
                .child(btn(
                    "plugin-store-uninstall-cancel",
                    &l(s, "取消", "Cancel"),
                    None,
                    BtnKind::Outline,
                    BtnSize::Default,
                    false,
                    pending,
                    false,
                    move |_s: &mut AppState, tx: &mut Tx| {
                        let _ = &id_cancel;
                        UNINSTALL_PENDING.with(|cell| *cell.borrow_mut() = None);
                        tx.instant();
                    },
                    t,
                    k,
                ))
                .child(btn(
                    "plugin-store-uninstall-confirm",
                    &l(s, "卸载", "Uninstall"),
                    None,
                    BtnKind::Destructive,
                    BtnSize::Default,
                    false,
                    pending,
                    pending,
                    move |s: &mut AppState, tx: &mut Tx| {
                        uninstall_item(s, &id_confirm);
                        UNINSTALL_PENDING.with(|cell| *cell.borrow_mut() = None);
                        if s.m3.selected_store_plugin.as_deref() == Some(id_confirm.as_str()) {
                            s.m3.ps_view = "store".to_string();
                            s.m3.selected_store_plugin = None;
                        }
                        tx.instant();
                    },
                    t,
                    k,
                )),
        );
    Some(modal_layer(
        "plugin-store-uninstall",
        card,
        220.0,
        |_s, _tx| {
            UNINSTALL_PENDING.with(|cell| *cell.borrow_mut() = None);
        },
    ))
}

fn format_time_value(s: &AppState, raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(number) = trimmed.parse::<i64>() {
        let millis = if number > 10_000_000_000 {
            number
        } else {
            number.saturating_mul(1000)
        };
        let total_seconds = millis / 1000;
        let days = total_seconds.div_euclid(86_400);
        let seconds_of_day = total_seconds.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        let hour = seconds_of_day / 3600;
        let minute = (seconds_of_day % 3600) / 60;
        let label = if is_zh(s) { "年" } else { "-" };
        let _ = label;
        return format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}");
    }
    let cleaned = trimmed.replace('T', " ");
    cleaned.trim_end_matches('Z').chars().take(16).collect()
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn sources_dialog(s: &AppState, data: &StoreDataset, t: &ZCodeTokens, k: &Kit) -> Option<El> {
    if !s.m3.ps_sources_open {
        return None;
    }
    let ty = t.typography();
    let sources = sorted_marketplaces(s, &data.marketplaces);
    let mut list = col()
        .key("plugin-store-sources-list")
        .w_full()
        .min_w(0.0)
        .gap(4.0);
    let sources_busy = s.m3_is_loading("plugins.sources");
    if sources.is_empty() {
        list = list.child(
            text(l(
                s,
                "还没有登记任何市场源",
                "No marketplace sources registered yet",
            ))
            .font(ty.base)
            .color(t.foreground_subtle)
            .px(4.0)
            .py(8.0),
        );
    } else {
        for source in &sources {
            let name = marketplace_display_name(s, &source.id, &data.marketplaces);
            let mut info = col()
                .key(format!("plugin-store-source-info-{}", source.id))
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(name)
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .truncate()
                        .w_full()
                        .min_w(0.0),
                );
            let mut meta = replace_token(
                &l(s, "{count} 个插件", "{count} plugins"),
                "count",
                &(if source.plugin_count == 0 {
                    data.items
                        .iter()
                        .filter(|item| item.marketplace == source.id)
                        .count()
                } else {
                    source.plugin_count
                })
                .to_string(),
            );
            if !source.last_updated.is_empty() {
                let time = format_time_value(s, &source.last_updated);
                if !time.is_empty() {
                    meta.push_str(" · ");
                    meta.push_str(&replace_token(
                        &l(s, "更新于 {time}", "Updated {time}"),
                        "time",
                        &time,
                    ));
                }
            }
            info = info.child(
                text(meta)
                    .font(ty.base)
                    .color(t.foreground_subtle)
                    .truncate()
                    .w_full()
                    .min_w(0.0),
            );
            if let Some(failure) = &source.refresh_failure {
                if source.id != CLAUDE_MARKETPLACE_ID {
                    let failed_at = field_str(failure, "failedAt");
                    let message = field_str(failure, "message");
                    let time = format_time_value(s, failed_at);
                    let mut failure_text = if time.is_empty() {
                        l(s, "刷新失败", "Refresh failed")
                    } else {
                        replace_token(
                            &l(s, "刷新失败于 {time}", "Refresh failed at {time}"),
                            "time",
                            &time,
                        )
                    };
                    if !message.trim().is_empty() {
                        failure_text.push_str(": ");
                        failure_text.push_str(message.trim());
                    }
                    info = info.child(
                        row()
                            .key(format!("plugin-store-source-refresh-failure-{}", source.id))
                            .w_full()
                            .min_w(0.0)
                            .items_start()
                            .gap(4.0)
                            .child(el().pt(2.0).shrink_by(0.0).child(icons::icon_el(
                                &icons::TRIANGLE_ALERT,
                                14.0,
                                t.destructive,
                            )))
                            .child(
                                text(failure_text)
                                    .font(ty.base)
                                    .color(t.destructive)
                                    .wrap_anywhere()
                                    .grow(1.0)
                                    .min_w(0.0),
                            ),
                    );
                }
            }
            let update_id = source.id.clone();
            let remove_id = source.id.clone();
            let mut actions = row()
                .key(format!("plugin-store-source-actions-{}", source.id))
                .shrink_by(0.0)
                .items_center()
                .gap(4.0)
                .child(icon_btn(
                    &format!("plugin-store-source-update-{}", source.id),
                    &icons::REFRESH_CW,
                    &l(s, "刷新该市场", "Refresh this marketplace"),
                    BtnKind::Ghost,
                    BtnSize::IconLg,
                    14.0,
                    sources_busy,
                    sources_busy,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.m3_rpc(
                            "plugins.sources",
                            json!({ "action": "refresh", "sourceId": update_id }),
                        );
                        tx.instant();
                    },
                    t,
                    k,
                ));
            if source.removable() {
                actions = actions.child(icon_btn(
                    &format!("plugin-store-source-remove-{}", source.id),
                    &icons::TRASH_2,
                    &l(s, "移除该市场", "Remove this marketplace"),
                    BtnKind::GhostDanger,
                    BtnSize::IconLg,
                    14.0,
                    sources_busy,
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.m3_rpc(
                            "plugins.sources",
                            json!({ "action": "remove", "sourceId": remove_id }),
                        );
                        tx.instant();
                    },
                    t,
                    k,
                ));
            }
            list = list.child(
                row()
                    .key(format!("plugin-store-source-row-{}", source.id))
                    .w_full()
                    .min_w(0.0)
                    .items_center()
                    .gap(12.0)
                    .px(8.0)
                    .py(8.0)
                    .radius(8.0)
                    .hover_fill(t.hover)
                    .child(info)
                    .child(actions),
            );
        }
    }
    let scroll_list = col()
        .key("plugin-store-sources-scroll")
        .w_full()
        .min_w(0.0)
        .max_h(380.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(list)
        .scroll_bar(k);
    let error_text = s.m3_error("plugins.sources").map(ToOwned::to_owned);
    let mut card = col()
        .key("plugin-store-sources-dialog")
        .w(480.0)
        .max_w_frac(0.9)
        .gap(12.0)
        .radius(16.0)
        .border(1.0, t.popover_border)
        .fill(t.popover)
        .shadow(8.0, 28.0, Color::BLACK.alpha(0.30))
        .padding(20.0)
        .role("dialog")
        .label(l(s, "市场源", "Marketplace sources"))
        .child(
            row()
                .key("plugin-store-sources-heading")
                .w_full()
                .items_center()
                .justify_between()
                .gap(8.0)
                .child(
                    text(l(s, "市场源", "Marketplace sources"))
                        .font(lg_medium(t))
                        .color(t.foreground),
                )
                .child(icon_btn(
                    "plugin-store-sources-close",
                    &icons::X,
                    &l(s, "关闭", "Close"),
                    BtnKind::Ghost,
                    BtnSize::Icon,
                    16.0,
                    false,
                    false,
                    |s: &mut AppState, tx: &mut Tx| {
                        s.m3.ps_sources_open = false;
                        tx.instant();
                    },
                    t,
                    k,
                )),
        )
        .child(scroll_list);
    if let Some(error) = error_text.filter(|msg| !msg.trim().is_empty()) {
        card = card.child(error_banner("plugin-store-sources-error", &error, t));
    }
    Some(modal_layer(
        "plugin-store-sources",
        card,
        380.0,
        |s, _tx| {
            s.m3.ps_sources_open = false;
        },
    ))
}

fn add_source_dialog(s: &AppState, t: &ZCodeTokens, k: &Kit) -> Option<El> {
    if !ADD_SOURCE_OPEN.with(|cell| cell.get()) {
        return None;
    }
    let ty = t.typography();
    let loading = s.m3_is_loading("plugins.sources");
    let mut pending = ADD_SOURCE_PENDING.with(|cell| cell.get());
    let error = s
        .m3_error("pluginSources")
        .map(ToOwned::to_owned)
        .filter(|msg| !msg.trim().is_empty());
    if pending {
        if error.is_some() {
            // 失败保留输入与弹框，便于按错误修改后重试。
            ADD_SOURCE_PENDING.with(|cell| cell.set(false));
            pending = false;
        } else if !loading {
            // 成功才清空并关闭弹框，并切到「个人」分段让新来源立即可见。
            ADD_SOURCE_PENDING.with(|cell| cell.set(false));
            ADD_SOURCE_ACK.with(|cell| cell.set(false));
            ADD_SOURCE_OPEN.with(|cell| cell.set(false));
            FORCE_PERSONAL.with(|cell| cell.set(true));
            return None;
        }
    }
    let ack = ADD_SOURCE_ACK.with(|cell| cell.get());
    let url_text = s.m3.ps_add_source_url.text.trim().to_string();
    let source_input = TextInput::new(&s.m3.ps_add_source_url)
        .plain()
        .width(None)
        .placeholder(l(
            s,
            "GitHub 仓库、Git URL、文件或目录",
            "GitHub repo, git URL, file, or directory",
        ))
        .label(l(
            s,
            "GitHub 仓库、Git URL、文件或目录",
            "GitHub repo, git URL, file, or directory",
        ))
        .text_style(ty.base)
        .disabled(pending)
        .on_edit(|s: &mut AppState| &mut s.m3.ps_add_source_url)
        .build(k)
        .key("plugin-store-add-source-input");
    let name_input = TextInput::new(&s.m3.ps_add_source_name)
        .plain()
        .width(None)
        .placeholder(l(s, "名称（可选）", "Name (optional)"))
        .label(l(s, "名称（可选）", "Name (optional)"))
        .text_style(ty.base)
        .disabled(pending)
        .on_edit(|s: &mut AppState| &mut s.m3.ps_add_source_name)
        .build(k)
        .key("plugin-store-add-source-name");
    let mut checkbox = el()
        .key("plugin-store-add-source-checkbox")
        .size(16.0, 16.0)
        .shrink_by(0.0)
        .items_center()
        .justify_center()
        .radius(4.0)
        .border(1.0, if ack { t.primary } else { t.input_border })
        .fill(if ack { t.primary } else { t.input });
    checkbox = checkbox.child(if ack {
        icons::icon_el(&icons::CHECK, 14.0, t.primary_foreground).key("check")
    } else {
        el().key("blank").size(14.0, 14.0)
    });
    let can_submit = ack && !url_text.is_empty() && !pending;
    let mut card = col()
        .key("plugin-store-add-source-dialog")
        .w(420.0)
        .max_w_frac(0.9)
        .gap(12.0)
        .radius(16.0)
        .border(1.0, t.popover_border)
        .fill(t.popover)
        .shadow(8.0, 28.0, Color::BLACK.alpha(0.30))
        .padding(20.0)
        .role("dialog")
        .label(l(s, "添加插件市场", "Add marketplace"))
        .child(
            row()
                .key("plugin-store-add-source-heading")
                .w_full()
                .items_center()
                .justify_between()
                .gap(8.0)
                .child(
                    text(l(s, "添加插件市场", "Add marketplace"))
                        .font(lg_medium(t))
                        .color(t.foreground),
                )
                .child(icon_btn(
                    "plugin-store-add-source-close",
                    &icons::X,
                    &l(s, "关闭", "Close"),
                    BtnKind::Ghost,
                    BtnSize::Icon,
                    16.0,
                    false,
                    false,
                    |_s: &mut AppState, tx: &mut Tx| {
                        ADD_SOURCE_OPEN.with(|cell| cell.set(false));
                        ADD_SOURCE_ACK.with(|cell| cell.set(false));
                        ADD_SOURCE_PENDING.with(|cell| cell.set(false));
                        tx.instant();
                    },
                    t,
                    k,
                )),
        )
        .child(
            row()
                .key("plugin-store-add-source-risk-warning")
                .w_full()
                .min_w(0.0)
                .px(12.0)
                .py(12.0)
                .radius(12.0)
                .fill(t.warning_surface)
                .child(
                    text(l(
                        s,
                        "非官方插件市场可能包含恶意插件，损害设备。请先核实来源并做好风险防范，再添加。",
                        "Unofficial plugin marketplaces may contain malicious plugins that can harm your device. Verify the source and take precautions before adding.",
                    ))
                    .font(ty.base)
                    .color(t.warning_surface_foreground)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
                ),
        );
    if let Some(error) = &error {
        let error_box = col()
            .key("plugin-store-add-source-error")
            .w_full()
            .min_w(0.0)
            .max_h(200.0)
            .scroll(ScrollSpec::default())
            .rounded_panel(t, 8.0, t.destructive.alpha(0.10), t.destructive.alpha(0.30))
            .px(12.0)
            .py(8.0)
            .role("alert")
            .child(
                text(error.clone())
                    .font(ty.base)
                    .color(t.destructive)
                    .wrap_anywhere()
                    .w_full()
                    .min_w(0.0),
            )
            .scroll_bar(k);
        card = card.child(error_box);
    }
    card = card
        .child(text_field_shell(
            "plugin-store-add-source-url-shell",
            source_input,
            t,
            pending,
        ))
        .child(text_field_shell(
            "plugin-store-add-source-name-shell",
            name_input,
            t,
            pending,
        ))
        .child(
            row()
                .key("plugin-store-add-source-risk-acknowledgement")
                .w_full()
                .min_w(0.0)
                .items_start()
                .gap(8.0)
                .pt(2.0)
                .role("checkbox")
                .checked(ack)
                .label(l(
                    s,
                    "我已了解风险，并已核实来源、做好风险防范。",
                    "I understand the risks, have verified the source, and have taken precautions.",
                ))
                .opacity(if pending { 0.5 } else { 1.0 })
                .cursor(if pending {
                    Cursor::NotAllowed
                } else {
                    Cursor::Pointer
                })
                .disabled(pending)
                .focusable(!pending)
                .focus_ring(2.0, 1.0, t.border_focus)
                .on_press(|_s: &mut AppState, tx: &mut Tx| {
                    if ADD_SOURCE_PENDING.with(|cell| cell.get()) {
                        return;
                    }
                    ADD_SOURCE_ACK.with(|cell| cell.set(!cell.get()));
                    tx.instant();
                })
                .child(checkbox)
                .child(
                    text(l(
                        s,
                        "我已了解风险，并已核实来源、做好风险防范。",
                        "I understand the risks, have verified the source, and have taken precautions.",
                    ))
                    .font(ty.base)
                    .color(t.foreground)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
                ),
        )
        .child(
            row()
                .key("plugin-store-add-source-actions")
                .w_full()
                .items_center()
                .justify_end()
                .gap(8.0)
                .child(btn(
                    "plugin-store-add-source-cancel",
                    &l(s, "取消", "Cancel"),
                    None,
                    BtnKind::Outline,
                    BtnSize::Default,
                    false,
                    pending,
                    false,
                    |_s: &mut AppState, tx: &mut Tx| {
                        ADD_SOURCE_OPEN.with(|cell| cell.set(false));
                        ADD_SOURCE_ACK.with(|cell| cell.set(false));
                        ADD_SOURCE_PENDING.with(|cell| cell.set(false));
                        tx.instant();
                    },
                    t,
                    k,
                ))
                .child(btn(
                    "plugin-store-add-source-submit",
                    &l(s, "添加", "Add"),
                    Some(&icons::PLUS),
                    BtnKind::Primary,
                    BtnSize::Default,
                    false,
                    !can_submit,
                    pending,
                    move |s: &mut AppState, tx: &mut Tx| {
                        if ADD_SOURCE_PENDING.with(|cell| cell.get()) {
                            return;
                        }
                        let url = s.m3.ps_add_source_url.text.trim().to_string();
                        let name = s.m3.ps_add_source_name.text.trim().to_string();
                        if url.is_empty() || !ADD_SOURCE_ACK.with(|cell| cell.get()) {
                            return;
                        }
                        let mut payload = json!({ "action": "add", "url": url });
                        if !name.is_empty() {
                            payload["name"] = json!(name);
                        }
                        ADD_SOURCE_PENDING.with(|cell| cell.set(true));
                        s.m3_rpc("plugins.sources", payload);
                        tx.instant();
                    },
                    t,
                    k,
                )),
        );
    Some(modal_layer(
        "plugin-store-add-source",
        card,
        420.0,
        |_s, _tx| {
            ADD_SOURCE_OPEN.with(|cell| cell.set(false));
            ADD_SOURCE_ACK.with(|cell| cell.set(false));
            ADD_SOURCE_PENDING.with(|cell| cell.set(false));
        },
    ))
}

fn hero_preview_dialog(s: &AppState, data: &StoreDataset, t: &ZCodeTokens, k: &Kit) -> Option<El> {
    if !HERO_PREVIEW_OPEN.with(|cell| cell.get()) {
        return None;
    }
    let id = s.m3.selected_store_plugin.as_deref()?;
    let item = find_item(&data.items, id)?;
    let ty = t.typography();
    let card = col()
        .key("plugin-store-hero-preview-dialog")
        .w_full()
        .max_w_frac(0.9)
        .gap(12.0)
        .radius(16.0)
        .border(1.0, t.popover_border)
        .fill(t.popover)
        .shadow(8.0, 28.0, Color::BLACK.alpha(0.30))
        .padding(16.0)
        .role("dialog")
        .label(item.display_name.clone())
        .child(
            row()
                .key("plugin-store-hero-preview-header")
                .w_full()
                .items_center()
                .justify_between()
                .gap(8.0)
                .child(
                    text(item.display_name.clone())
                        .font(lg_medium(t))
                        .color(t.foreground),
                )
                .child(icon_btn(
                    "plugin-store-hero-preview-close",
                    &icons::X,
                    &l(s, "关闭", "Close"),
                    BtnKind::Ghost,
                    BtnSize::Icon,
                    16.0,
                    false,
                    false,
                    |_s: &mut AppState, tx: &mut Tx| {
                        HERO_PREVIEW_OPEN.with(|cell| cell.set(false));
                        tx.instant();
                    },
                    t,
                    k,
                )),
        )
        .child(
            col()
                .key("plugin-store-hero-preview-banner")
                .w_full()
                .h(320.0)
                .items_center()
                .justify_center()
                .gap(16.0)
                .radius(12.0)
                .fill(t.background_alt)
                .gradient(t.primary.alpha(0.08), t.icon_blue.alpha(0.12))
                .border(1.0, t.border)
                .child(plugin_avatar(
                    item,
                    "plugin-store-hero-preview",
                    96.0,
                    24.0,
                    t,
                ))
                .child(
                    text(item.display_name.clone())
                        .font(ty.xl)
                        .color(t.foreground),
                ),
        );
    Some(modal_layer(
        "plugin-store-hero-preview",
        card,
        420.0,
        |_s, _tx| {
            HERO_PREVIEW_OPEN.with(|cell| cell.set(false));
        },
    ))
}

// ── Page root ───────────────────────────────────────────────────────────────

/// Render the Plugin Marketplace page body (wrapped by the shell page scroll).
pub fn view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let data = load_dataset(s);
    let view_name = match s.m3.ps_view.as_str() {
        "detail" => "detail",
        "manage" => "manage",
        _ => "store",
    };
    let add_source_open = ADD_SOURCE_OPEN.with(|cell| cell.get());
    let sources_open = s.m3.ps_sources_open;
    let detail_id = s.m3.selected_store_plugin.clone();
    let detail_available = view_name == "detail"
        && detail_id
            .as_deref()
            .and_then(|id| find_item(&data.items, id))
            .is_some();
    let effective_view = if view_name == "detail" && !detail_available {
        "store"
    } else {
        view_name
    };

    let mut root = col()
        .key("plugin-store-root")
        .w_full()
        .min_w(0.0)
        .gap(20.0)
        .transition(Transition::none());

    if effective_view == "store" {
        root = root.child(store_header(s, t, k));
    } else if effective_view == "detail" {
        root = root.child(
            row()
                .key("plugin-store-detail-back-row")
                .w_full()
                .items_center()
                .gap(8.0)
                .child(btn(
                    "plugin-store-detail-back",
                    &l(s, "返回", "Back"),
                    Some(&icons::ARROW_LEFT),
                    BtnKind::Ghost,
                    BtnSize::Default,
                    false,
                    false,
                    false,
                    |s: &mut AppState, tx: &mut Tx| {
                        back_to_store(s);
                        tx.instant();
                    },
                    t,
                    k,
                )),
        );
    }

    if let Some(error) = data.error.as_deref().filter(|msg| !msg.trim().is_empty()) {
        if !sources_open && !add_source_open {
            root = root.child(error_banner("plugin-store-error", error, t));
        }
    }

    let body = match effective_view {
        "manage" => manage_view(s, t, k),
        "detail" => detail_view(s, &data, t, k).unwrap_or_else(|| store_list_view(s, &data, t, k)),
        _ => store_list_view(s, &data, t, k),
    };
    root = root.child(body);

    if effective_view == "store" && ADD_MENU_OPEN.with(|cell| cell.get()) {
        root = root.child(add_menu(s, t));
    }

    if let Some(dialog) = uninstall_dialog(s, &data, t, k) {
        root = root.child(dialog);
    }
    if let Some(dialog) = sources_dialog(s, &data, t, k) {
        root = root.child(dialog);
    }
    if let Some(dialog) = add_source_dialog(s, t, k) {
        root = root.child(dialog);
    }
    if let Some(dialog) = hero_preview_dialog(s, &data, t, k) {
        root = root.child(dialog);
    }
    root
}
