//! Settings › Model provider (1:1 ModelProviderSection): family navigation,
//! coding-plan / upgrade cards, 37-template picker, personal provider editor
//! and model metadata form.

use super::*;
use crate::icons;
use crate::theme::ZCodeTokens;

use rune::{Color, Cursor, El, Key, KeyEvent, TextStyle, Transition, Tx, col, el, row, text};
use rune_kit::{Kit, Loader, TextArea, TextAreaMetrics, TextInput};
use serde_json::{Value, json};

const API_FORMATS: &[(&str, &str, &str, &str)] = &[
    (
        "anthropic-messages",
        "Anthropic Messages",
        "Anthropic messages",
        "/v1/messages",
    ),
    (
        "openai-chat-completions",
        "Chat Completions",
        "Chat completions",
        "/chat/completions",
    ),
    ("openai-responses", "Responses", "Responses", "/responses"),
    (
        "google-interactions",
        "Google Interactions",
        "Google Interactions",
        "/interactions",
    ),
    (
        "google-generative-ai",
        "Google generateContent",
        "Google generateContent",
        "/models/{model}:streamGenerateContent",
    ),
];

const ZHIPU_TEMPLATE_ORDER: &[&str] = &[
    "bigmodel-api",
    "zai-api",
    "bigmodel-standard-api",
    "zai-standard-api",
];

// ── JSON helpers ────────────────────────────────────────────────────────────

fn vstr<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn vbool(value: &Value, key: &str, default: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn arr<'a>(value: Option<&'a Value>, key: &str) -> &'a [Value] {
    value
        .and_then(|v| v.get(key))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn str_vec(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn scalar_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn is_custom_provider(provider: &Value) -> bool {
    vstr(provider, "kind") == "custom"
}

fn custom_providers<'a>(data: Option<&'a Value>) -> Vec<&'a Value> {
    arr(data, "providers")
        .iter()
        .filter(|provider| is_custom_provider(provider))
        .collect()
}

fn active_families(data: Option<&Value>) -> Vec<Value> {
    let all = arr(data, "families");
    let active_domain = data.map(|value| vstr(value, "domain")).unwrap_or("").trim();
    let mut families: Vec<Value> = Vec::new();
    for family in all {
        let family_domain = vstr(family, "domain").trim();
        if !active_domain.is_empty() && !family_domain.is_empty() && family_domain != active_domain
        {
            continue;
        }
        let id = vstr(family, "id");
        if !id.is_empty()
            && families
                .iter()
                .any(|existing: &Value| vstr(existing, "id") == id)
        {
            continue;
        }
        families.push(family.clone());
    }
    families
}

fn strip_node_prefix(raw: &str) -> &str {
    for prefix in ["preset:", "custom:", "coding-plan:"] {
        if let Some(rest) = raw.strip_prefix(prefix) {
            return rest;
        }
    }
    raw
}

fn family_status(family: &Value) -> &'static str {
    match vstr(family, "status") {
        "ready" => "ready",
        "unavailable" => "unavailable",
        "disabled" => "disabled",
        _ => {
            if vbool(family, "connected", false) {
                "ready"
            } else {
                "disabled"
            }
        }
    }
}

fn provider_status(provider: &Value) -> &'static str {
    if !vbool(provider, "enabled", true) {
        return "disabled";
    }
    if vstr(provider, "status") == "unavailable"
        || provider.get("connected").and_then(Value::as_bool) == Some(false)
    {
        return "unavailable";
    }
    "ready"
}

fn status_dot(s: &AppState, status: &str, t: &ZCodeTokens) -> El {
    let (color, label) = match status {
        "ready" => (t.success, loc(s, "就绪", "Ready")),
        "unavailable" => (t.warning, loc(s, "未就绪", "Not ready")),
        _ => (t.foreground_subtle, loc(s, "未启用", "Disabled")),
    };
    el().size(8.0, 8.0)
        .shrink_by(0.0)
        .radius(4.0)
        .fill(color)
        .label(label.clone())
        .help(label)
}

fn family_plans(family: &Value) -> &[Value] {
    family
        .get("plans")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn normalize_api_format(raw: &str) -> &str {
    match raw.trim() {
        "" | "anthropic" | "anthropic-messages" => "anthropic-messages",
        "openai" | "openai-chat" => "openai-chat-completions",
        "responses" => "openai-responses",
        other => other,
    }
}

fn api_format_title(value: &str, zh: bool) -> String {
    let canonical = normalize_api_format(value);
    API_FORMATS
        .iter()
        .find(|(v, _, _, _)| *v == canonical)
        .map(|(_, zh_title, en_title, _)| {
            if zh {
                (*zh_title).to_string()
            } else {
                (*en_title).to_string()
            }
        })
        .unwrap_or_else(|| canonical.to_string())
}

fn api_format_full_label(value: &str, zh: bool) -> String {
    let canonical = normalize_api_format(value);
    API_FORMATS
        .iter()
        .find(|(v, _, _, _)| *v == canonical)
        .map(|(_, zh_title, en_title, path)| {
            let title = if zh { zh_title } else { en_title };
            format!("{title} ({path})")
        })
        .unwrap_or_else(|| canonical.to_string())
}

fn connection_mode_label(s: &AppState, mode: &str) -> String {
    match connection_mode_key(mode) {
        "coding" => loc(s, "个人套餐", "Individual Plan"),
        "team" => loc(s, "团队套餐", "Team Plan"),
        "start" => loc(s, "体验套餐", "Start Plan"),
        other => {
            if other.is_empty() {
                mode.trim().to_string()
            } else {
                other.to_string()
            }
        }
    }
}

fn connection_mode_key(raw: &str) -> &'static str {
    let lowered = raw.trim().to_lowercase();
    match lowered.as_str() {
        "coding"
        | "coding-plan"
        | "coding_plan"
        | "individual"
        | "individual-coding-plan"
        | "personal" => "coding",
        "team" | "team-plan" | "team_plan" | "team-coding-plan" | "enterprise"
        | "enterprise-plan" => "team",
        "start" | "start-plan" | "start_plan" | "trial" => "start",
        _ => "",
    }
}

fn upgrade_url_for(data: &Value, family: &Value, plan: Option<&Value>) -> String {
    if let Some(plan) = plan {
        let url = vstr(plan, "upgradeUrl").trim();
        if !url.is_empty() {
            return url.to_string();
        }
    }
    for item in family_plans(family) {
        let url = vstr(item, "upgradeUrl").trim();
        if !url.is_empty() {
            return url.to_string();
        }
    }
    if let Some(coding_plan) = data.get("codingPlan") {
        let url = vstr(coding_plan, "upgradeUrl").trim();
        if !url.is_empty() {
            return url.to_string();
        }
    }
    "https://zcode.z.ai/coding-plan".to_string()
}

fn parse_positive_u64(text: &str) -> Result<Option<u64>, ()> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    match trimmed.parse::<u64>() {
        Ok(value) if value > 0 => Ok(Some(value)),
        _ => Err(()),
    }
}

fn parse_header_lines(text: &str) -> Result<Option<Value>, ()> {
    let mut map = serde_json::Map::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            return Err(());
        };
        let key = key.trim();
        if key.is_empty() {
            return Err(());
        }
        map.insert(key.to_string(), Value::String(value.trim().to_string()));
    }
    if map.is_empty() {
        Ok(None)
    } else {
        Ok(Some(Value::Object(map)))
    }
}

fn compact_number(value: f64) -> String {
    if value >= 1_000_000.0 {
        let scaled = value / 1_000_000.0;
        if (scaled.fract()).abs() < 0.05 {
            format!("{scaled:.0}M")
        } else {
            format!("{scaled:.1}M")
        }
    } else if value >= 1_000.0 {
        let scaled = value / 1_000.0;
        if (scaled.fract()).abs() < 0.05 {
            format!("{scaled:.0}K")
        } else {
            format!("{scaled:.1}K")
        }
    } else {
        format!("{value:.0}")
    }
}

fn compact_context(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Ok(value) = trimmed.parse::<f64>() {
        compact_number(value)
    } else {
        trimmed.to_string()
    }
}

fn template_group(template: &Value) -> &'static str {
    match vstr(template, "group") {
        "zhipu" => "zhipu",
        "other" => "other",
        _ => {
            let id = vstr(template, "id");
            if id.contains("bigmodel") || id.contains("zai") || id.contains("zhipu") {
                "zhipu"
            } else {
                "other"
            }
        }
    }
}

fn template_name(s: &AppState, template: &Value) -> String {
    let name = vstr(template, "name").trim();
    let name_zh = vstr(template, "nameZh").trim();
    let id = vstr(template, "id").trim();
    if is_zh(s) {
        if !name_zh.is_empty() {
            name_zh.to_string()
        } else if !name.is_empty() {
            name.to_string()
        } else {
            id.to_string()
        }
    } else if !name.is_empty() {
        name.to_string()
    } else if !name_zh.is_empty() {
        name_zh.to_string()
    } else {
        id.to_string()
    }
}

// ── Shared local UI helpers ─────────────────────────────────────────────────

fn input_box(control: El, t: &ZCodeTokens) -> El {
    row()
        .w_full()
        .min_h(34.0)
        .px(8.0)
        .items_center()
        .radius(t.radius_md)
        .fill(t.input)
        .border(1.0, t.input_border)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .child(control)
}

fn input_box_with_trailing(control: El, trailing: El, t: &ZCodeTokens) -> El {
    row()
        .w_full()
        .min_h(34.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .radius(t.radius_md)
        .fill(t.input)
        .border(1.0, t.input_border)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .child(row().grow(1.0).min_w(0.0).items_center().child(control))
        .child(trailing)
}

fn area_box(control: El, t: &ZCodeTokens) -> El {
    col()
        .w_full()
        .fill(t.input)
        .border(1.0, t.input_border)
        .radius(t.radius_md)
        .px(8.0)
        .py(6.0)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .child(control)
}

fn field_box(key: &str, label: &str, hint: &str, control: El, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let mut field = col()
        .key(key.to_string())
        .w_full()
        .gap(5.0)
        .child(
            text(label.to_string())
                .font(ty.sm_medium)
                .color(t.foreground_subtle),
        )
        .child(control);
    if !hint.trim().is_empty() {
        field = field.child(
            text(hint.to_string())
                .font(ty.xs)
                .color(t.foreground_subtle)
                .w_full()
                .min_w(0.0)
                .wrap(),
        );
    }
    field
}

fn chip(label: String, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .h(22.0)
        .px(7.0)
        .items_center()
        .justify_center()
        .radius(6.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .child(text(label).font(ty.xs_medium).color(t.foreground_subtle))
}

fn monogram(label: &str, seed: &str, size: f32, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let initial = label
        .chars()
        .find(|ch| !ch.is_whitespace())
        .map(|ch| ch.to_uppercase().to_string())
        .unwrap_or_else(|| "Z".to_string());
    let lowered = seed.to_lowercase();
    let (fill, ink) = if lowered.contains("bigmodel") || lowered.contains("zhipu") {
        (t.icon_blue.alpha(0.18), t.icon_blue)
    } else if lowered.contains("zai") || lowered.contains("z.ai") {
        (t.icon_purple.alpha(0.18), t.icon_purple)
    } else {
        (t.surface_hover, t.foreground_subtle)
    };
    let font = if size >= 28.0 {
        ty.base_medium
    } else {
        ty.sm_medium
    };
    row()
        .size(size, size)
        .shrink_by(0.0)
        .center()
        .radius(if size >= 28.0 { 8.0 } else { 6.0 })
        .fill(fill)
        .child(text(initial).font(font).color(ink))
}

/// 官方彩色品牌图标；只有所有 key 都未命中时才回退到既有字母 monogram。
fn provider_brand(keys: &[&str], label: &str, seed: &str, size: f32, t: &ZCodeTokens) -> El {
    let is_dark = t.mode.is_dark();
    for key in keys {
        if key.trim().is_empty() {
            continue;
        }
        if let Some(icon) = crate::ui::brand_icons::provider_icon_el(key, size, is_dark, t) {
            return icon;
        }
    }
    monogram(label, seed, size, t)
}

fn primary_icon_btn(
    key: &str,
    icon: &'static rune::Icon,
    label: &str,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    row()
        .key(key.to_string())
        .h(30.0)
        .px(10.0)
        .gap(6.0)
        .items_center()
        .justify_center()
        .radius(8.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.to_string())
        .fill(t.brand)
        .hover(t.brand.alpha(0.88))
        .press(t.selected)
        .press_scale(0.98)
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            on_press(s, tx);
            tx.instant();
        })
        .child(
            rune::icon(icon, 14.0)
                .color(t.primary_foreground)
                .a11y_hidden(),
        )
        .child(
            text(label.to_string())
                .font(ty.sm_medium)
                .color(t.primary_foreground),
        )
}

fn tiny_icon_btn(
    key: &str,
    icon: &'static rune::Icon,
    label: &str,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    el().key(key.to_string())
        .size(22.0, 22.0)
        .shrink_by(0.0)
        .center()
        .radius(6.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.to_string())
        .help(label.to_string())
        .fill(Color::TRANSPARENT)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .opacity(if enabled { 1.0 } else { 0.3 })
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
            tx.instant();
        })
        .child(
            rune::icon(icon, 13.0)
                .color(t.foreground_subtle)
                .a11y_hidden(),
        )
}

fn small_btn(
    key: &str,
    label: &str,
    enabled: bool,
    danger: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let ink = if danger { t.destructive } else { t.foreground };
    let hover = if danger {
        t.destructive_surface
    } else {
        t.hover
    };
    row()
        .key(key.to_string())
        .h(28.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .justify_center()
        .radius(6.0)
        .border(
            1.0,
            if danger {
                t.destructive.alpha(0.4)
            } else {
                t.border
            },
        )
        .fill(Color::TRANSPARENT)
        .hover(hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.to_string())
        .opacity(if enabled { 1.0 } else { 0.35 })
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
            tx.instant();
        })
        .child(text(label.to_string()).font(ty.xs_medium).color(ink))
}

fn search_clear_btn(
    key: &str,
    label: &str,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    el().key(key.to_string())
        .size(22.0, 22.0)
        .shrink_by(0.0)
        .center()
        .radius(6.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.to_string())
        .help(label.to_string())
        .fill(Color::TRANSPARENT)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            on_press(s, tx);
            tx.instant();
        })
        .child(
            rune::icon(&icons::X, 12.0)
                .color(t.foreground_subtle)
                .a11y_hidden(),
        )
}

// ── Draft hydration / actions ───────────────────────────────────────────────

fn hydrate_mp_edit(s: &mut AppState, provider_id: &str) -> bool {
    if s.m3.mp_edit_loaded_id.as_deref() == Some(provider_id) {
        return false;
    }
    let provider = {
        let Some(data) = s.m3_get("providers") else {
            return false;
        };
        data.get("providers")
            .and_then(Value::as_array)
            .and_then(|list| list.iter().find(|p| vstr(p, "id") == provider_id))
            .cloned()
    };
    let Some(provider) = provider else {
        return false;
    };
    s.m3.mp_edit_name
        .replace_text(vstr(&provider, "label").to_string());
    s.m3.mp_edit_base_url
        .replace_text(vstr(&provider, "baseUrl").to_string());
    s.m3.mp_edit_api_format = normalize_api_format(vstr(&provider, "apiFormat")).to_string();
    s.m3.mp_edit_api_key.replace_text(String::new());
    s.m3.mp_edit_headers.replace_text(String::new());
    s.m3.mp_edit_loaded_id = Some(provider_id.to_string());
    s.m3.mp_model_form_open = false;
    s.m3.mp_model_edit_id = None;
    s.m3.mp_family_mode_open = false;
    s.m3.data.remove("mpApiFormatOpen");
    s.m3.data.remove("mpApiKeyReveal");
    s.m3.errors.remove("mpProviderForm");
    s.m3.errors.remove("mpModelForm");
    true
}

fn open_model_add(s: &mut AppState) {
    s.m3.mp_model_form_open = true;
    s.m3.mp_model_edit_id = None;
    s.m3.mp_model_id.replace_text(String::new());
    s.m3.mp_model_name.replace_text(String::new());
    s.m3.mp_model_context.replace_text(String::new());
    s.m3.mp_model_max_out.replace_text(String::new());
    s.m3.mp_model_vision = false;
    s.m3.mp_model_reasoning = false;
    s.m3.mp_model_tools = true;
    s.m3.errors.remove("mpModelForm");
}

fn open_model_edit(s: &mut AppState, model: &Value) {
    let model_id = vstr(model, "id").to_string();
    let name = vstr(model, "name").to_string();
    let context = scalar_text(model.get("contextWindow"));
    let max_out = scalar_text(model.get("maxOutputTokens"));
    s.m3.mp_model_form_open = true;
    s.m3.mp_model_edit_id = Some(model_id.clone());
    s.m3.mp_model_id.replace_text(model_id);
    s.m3.mp_model_name.replace_text(name);
    s.m3.mp_model_context.replace_text(context);
    s.m3.mp_model_max_out.replace_text(max_out);
    s.m3.mp_model_vision = vbool(model, "vision", false);
    s.m3.mp_model_reasoning = vbool(model, "reasoning", false);
    s.m3.mp_model_tools = vbool(model, "tools", true);
    s.m3.errors.remove("mpModelForm");
}

// ── Page shell ──────────────────────────────────────────────────────────────

pub fn view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let data = s.m3_get("providers");
    let loading = s.m3_is_loading("providers.get") || s.m3_is_loading("providers");
    let load_error = s.m3_error("providers").map(ToOwned::to_owned);

    let families = active_families(data);
    let customs = custom_providers(data);
    let templates = arr(data, "templates");

    let raw_selected = s.m3.mp_selected_id.as_deref().map(str::trim).unwrap_or("");
    let normalized = strip_node_prefix(raw_selected);

    let mut selected_custom: Option<String> = None;
    if !normalized.is_empty() {
        if let Some(provider) = customs.iter().find(|p| vstr(p, "id") == normalized) {
            selected_custom = Some(vstr(provider, "id").to_string());
        }
    }

    let start_focus_id: Option<String> = raw_selected
        .strip_prefix("start:")
        .map(str::to_string)
        .filter(|id| {
            families.iter().any(|family| {
                vstr(family, "id") == id.as_str() || vstr(family, "domain") == id.as_str()
            })
        });

    let mut selected_family: Option<String> = None;
    if selected_custom.is_none() {
        if let Some(id) = start_focus_id.clone() {
            selected_family = families
                .iter()
                .find(|family| {
                    vstr(family, "id") == id.as_str() || vstr(family, "domain") == id.as_str()
                })
                .map(|family| vstr(family, "id").to_string());
        } else if !normalized.is_empty() {
            selected_family = families
                .iter()
                .find(|family| {
                    let fid = vstr(family, "id");
                    let domain = vstr(family, "domain");
                    fid == normalized || (!domain.is_empty() && domain == normalized)
                })
                .map(|family| vstr(family, "id").to_string());
        }
    }

    if selected_custom.is_none() && selected_family.is_none() {
        if let Some(family) = families.first() {
            selected_family = Some(vstr(family, "id").to_string());
        } else if let Some(provider) = customs.first() {
            selected_custom = Some(vstr(provider, "id").to_string());
        }
    }

    let start_focus = selected_family
        .as_deref()
        .is_some_and(|fid| start_focus_id.as_deref() == Some(fid));

    let header = page_header(s, t, k, loading);
    let mut root = col()
        .key("settings-model-provider")
        .w_full()
        .gap(16.0)
        .child(section_header(&loc(s, "模型设置", "Model settings"), "", t))
        .child(header);

    let Some(data) = data else {
        if let Some(error) = load_error {
            let retry = pill_btn(
                "mp-load-retry",
                &loc(s, "重试", "Retry"),
                false,
                true,
                false,
                |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    s.m3_rpc("providers.get", json!({}));
                },
                t,
            );
            return root.child(
                col()
                    .key("mp-load-error")
                    .w_full()
                    .gap(10.0)
                    .items_start()
                    .child(error_box(&error, t).key("mp-load-error-box"))
                    .child(retry),
            );
        }
        return root.child(
            col()
                .key("mp-loading-shell")
                .w_full()
                .min_h(520.0)
                .radius(12.0)
                .fill(t.card)
                .border(1.0, t.border)
                .items_center()
                .justify_center()
                .child(
                    loading_box(
                        &loc(s, "正在加载模型供应商…", "Loading model providers…"),
                        t,
                        k,
                    )
                    .key("mp-loading"),
                ),
        );
    };

    let selected_family_ref = selected_family.as_deref();
    let selected_custom_ref = selected_custom.as_deref();
    let start_focus_family = if start_focus {
        selected_family_ref
    } else {
        None
    };

    let nav = nav_pane(
        s,
        t,
        &families,
        &customs,
        selected_family_ref,
        selected_custom_ref,
        start_focus_family,
    );

    let detail = if s.m3.mp_adding_template {
        template_picker(s, t, k, data)
    } else if let Some(provider_id) = selected_custom_ref {
        match customs
            .iter()
            .find(|provider| vstr(provider, "id") == provider_id)
            .copied()
        {
            Some(provider) => custom_detail(s, t, k, provider, templates),
            None => empty_box(
                &loc(s, "供应商不可用", "Provider unavailable"),
                &loc(
                    s,
                    "要查看的供应商不可用，请选择其他供应商。",
                    "The requested provider is unavailable. Choose another provider.",
                ),
                t,
            ),
        }
    } else if let Some(family_id) = selected_family_ref {
        match families
            .iter()
            .find(|family| vstr(family, "id") == family_id)
        {
            Some(family) => family_detail(s, t, data, family, start_focus),
            None => empty_box(
                &loc(s, "供应商不可用", "Provider unavailable"),
                &loc(
                    s,
                    "要查看的供应商不可用，请选择其他供应商。",
                    "The requested provider is unavailable. Choose another provider.",
                ),
                t,
            ),
        }
    } else if data.get("available").and_then(Value::as_bool) == Some(false) {
        empty_box(
            &loc(s, "模型供应商暂不可用", "Model providers unavailable"),
            &loc(s, "请刷新后重试。", "Refresh and try again."),
            t,
        )
    } else {
        loading_box(
            &loc(s, "正在加载模型供应商…", "Loading model providers…"),
            t,
            k,
        )
    };

    let split = row()
        .key("mp-split")
        .w_full()
        .min_h(520.0)
        .items_stretch()
        .radius(12.0)
        .fill(t.card)
        .border(1.0, t.border)
        .clip_rounded(12.0)
        .child(nav)
        .child(
            col()
                .key("mp-detail-pane")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .padding(20.0)
                .gap(14.0)
                .child(detail),
        );

    root = root.child(split);
    root = root.on_layout_tx(move |s: &mut AppState, _rect: [f32; 4], tx: &mut Tx| {
        let requested =
            s.m3.data
                .get("mpCreditsRequested")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        if !requested
            && s.m3_get("codingPlanCredits").is_none()
            && s.m3_error("codingPlanCredits").is_none()
            && !s.m3_is_loading("providers.getCodingPlanCredits")
        {
            s.m3.data
                .insert("mpCreditsRequested".to_string(), json!(true));
            s.m3_rpc("providers.getCodingPlanCredits", json!({}));
            tx.instant();
        }
        if !s.m3.mp_adding_template {
            let selected_id =
                s.m3.mp_selected_id
                    .as_deref()
                    .map(str::trim)
                    .map(strip_node_prefix)
                    .map(str::to_string);
            if let Some(selected_id) = selected_id {
                let data = s.m3_get("providers").cloned();
                let is_custom = custom_providers(data.as_ref())
                    .iter()
                    .any(|provider| vstr(provider, "id") == selected_id.as_str());
                if is_custom && s.m3.mp_edit_loaded_id.as_deref() != Some(selected_id.as_str()) {
                    if hydrate_mp_edit(s, &selected_id) {
                        tx.instant();
                    }
                }
            }
        }
        let pending =
            s.m3.data
                .get("mpCreatePending")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        if !pending {
            return;
        }
        let known: Vec<String> =
            s.m3.data
                .get("mpCreateKnownIds")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
        let data = s.m3_get("providers").cloned();
        let new_id = custom_providers(data.as_ref()).iter().find_map(|provider| {
            let id = vstr(provider, "id").to_string();
            if known.iter().any(|known_id| known_id == &id) {
                None
            } else {
                Some(id)
            }
        });
        if let Some(id) = new_id {
            hydrate_mp_edit(s, &id);
            s.m3.mp_selected_id = Some(id);
            s.m3.mp_adding_template = false;
            s.m3.mp_template_search.replace_text(String::new());
            s.m3.mp_family_mode_open = false;
            s.m3.confirm_delete_key = None;
            s.m3.data.remove("mpCreatePending");
            s.m3.data.remove("mpCreateKnownIds");
            tx.instant();
        } else if !s.m3_is_loading("providers.saveCustom")
            && !s.m3_is_loading("providers.get")
            && s.m3_error("providers").is_some()
        {
            s.m3.data.remove("mpCreatePending");
            s.m3.data.remove("mpCreateKnownIds");
        }
    });
    root
}

fn page_header(s: &AppState, t: &ZCodeTokens, k: &Kit, loading: bool) -> El {
    let ty = t.typography();
    let refresh: El = if loading {
        row()
            .key("mp-refresh-loading")
            .size(28.0, 28.0)
            .shrink_by(0.0)
            .center()
            .child(
                Loader::new()
                    .size(14.0)
                    .color(t.foreground_subtle)
                    .period(1.0)
                    .essential(true)
                    .build(k),
            )
    } else {
        icon_btn(
            "mp-refresh",
            &icons::REFRESH_CW,
            &loc(s, "刷新", "Refresh"),
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.m3_rpc("providers.get", json!({}));
                s.m3_rpc("providers.getCodingPlanCredits", json!({}));
                let _ = s.request_auth_status();
            },
            t,
        )
    };
    let add_provider = primary_icon_btn(
        "mp-add-provider",
        &icons::PLUS,
        &loc(s, "添加供应商", "Add provider"),
        |s: &mut AppState, tx: &mut Tx| {
            s.m3.mp_adding_template = true;
            s.m3.mp_template_search.replace_text(String::new());
            s.m3.confirm_delete_key = None;
            s.m3.mp_family_mode_open = false;
            tx.instant();
        },
        t,
    );

    row()
        .key("mp-header-row")
        .w_full()
        .items_center()
        .gap(10.0)
        .flex_wrap()
        .child(
            text(loc(
                s,
                "管理自定义模型供应商，配置后可在聊天时选择使用。",
                "Manage custom model providers. Once configured, they can be selected during chat.",
            ))
            .font(ty.sm)
            .color(t.foreground_subtle)
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .wrap(),
        )
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(refresh)
                .child(add_provider),
        )
}

// ── Left navigation ─────────────────────────────────────────────────────────

fn nav_row_base(key: String, selected: bool, t: &ZCodeTokens) -> El {
    row()
        .key(key)
        .w_full()
        .h(34.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .transition(Transition::none())
}

fn nav_group_title(s: &AppState, key: &str, zh: &str, en: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    text(loc(s, zh, en))
        .key(key.to_string())
        .font(ty.xs_medium)
        .color(t.foreground_subtle)
        .w_full()
        .padding(8.0)
}

fn nav_pane(
    s: &AppState,
    t: &ZCodeTokens,
    families: &[Value],
    customs: &[&Value],
    selected_family: Option<&str>,
    selected_custom: Option<&str>,
    start_focus_family: Option<&str>,
) -> El {
    let ty = t.typography();
    let mut nav = col()
        .key("mp-nav")
        .w(224.0)
        .shrink_by(0.0)
        .fill(t.background)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.border)
        .padding(10.0)
        .gap(4.0);

    nav = nav.child(nav_group_title(
        s,
        "mp-nav-group-preset",
        "智谱",
        "Zhipu",
        t,
    ));

    if families.is_empty() {
        nav = nav.child(
            text(loc(s, "暂无预设供应商", "No preset providers"))
                .key("mp-nav-preset-empty")
                .font(ty.xs)
                .color(t.foreground_subtlest)
                .padding(8.0),
        );
    }

    for family in families {
        let family_id = vstr(family, "id").to_string();
        let family_label = {
            let label = vstr(family, "label").trim();
            if label.is_empty() {
                family_id.clone()
            } else {
                label.to_string()
            }
        };
        let status = family_status(family);
        let is_start_selected = start_focus_family == Some(family_id.as_str());
        let selected = !is_start_selected && selected_family == Some(family_id.as_str());
        let label_for_aria = family_label.clone();
        let id_click = family_id.clone();

        let mut family_row = nav_row_base(format!("mp-nav-family-{}", family_id), selected, t)
            .label(label_for_aria.clone())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.m3.mp_selected_id = Some(id_click.clone());
                s.m3.mp_adding_template = false;
                s.m3.mp_family_mode_open = false;
                s.m3.confirm_delete_key = None;
                s.m3_rpc("providers.getCodingPlanCredits", json!({}));
                tx.instant();
            })
            .child(provider_brand(
                &[family_id.as_str(), family_label.as_str()],
                &family_label,
                &family_id,
                20.0,
                t,
            ))
            .child(
                text(family_label.clone())
                    .font(ty.sm)
                    .color(t.foreground)
                    .shrink_by(0.0)
                    .nowrap(),
            );
        if let Some(account) = family
            .get("accountLabel")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            // 优先保留完整供应商名称（如 BigModel），窄列下改为截断右侧账号邮箱。
            family_row = family_row.child(
                row().grow(1.0).shrink().min_w(0.0).justify_end().child(
                    text(account.to_string())
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .min_w(0.0)
                        .shrink()
                        .truncate(),
                ),
            );
        } else {
            family_row = family_row.child(el().grow(1.0).min_w(0.0));
        }
        // 4.2.1：状态点在行最右侧，品牌图标占左侧视觉位。
        family_row = family_row.child(status_dot(s, status, t));
        nav = nav.child(family_row);

        // Start Plan entry under each family.
        let start_plan = family_plans(family)
            .iter()
            .find(|plan| vstr(plan, "kind") == "start");
        let start_active = start_plan.is_some_and(|plan| vbool(plan, "active", false));
        let start_status = if start_active {
            "ready"
        } else if family_status(family) == "disabled" {
            "disabled"
        } else {
            "unavailable"
        };
        let start_selected = is_start_selected;
        let start_id_click = family_id.clone();
        let start_row = nav_row_base(format!("mp-nav-start-{}", family_id), start_selected, t)
            .label("Start Plan".to_string())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.m3.mp_selected_id = Some(format!("start:{}", start_id_click));
                s.m3.mp_adding_template = false;
                s.m3.mp_family_mode_open = false;
                s.m3.confirm_delete_key = None;
                tx.instant();
            })
            .child(provider_brand(
                &["start-plan", family_id.as_str(), family_label.as_str()],
                "Start Plan",
                &family_id,
                18.0,
                t,
            ))
            .child(
                text("Start Plan".to_string())
                    .font(ty.sm)
                    .color(t.foreground)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .truncate(),
            )
            .child(status_dot(s, start_status, t));
        nav = nav.child(start_row);
    }

    if !customs.is_empty() {
        nav = nav.child(nav_group_title(
            s,
            "mp-nav-group-custom",
            "自定义",
            "Custom",
            t,
        ));
        let count = customs.len();
        for (index, provider) in customs.iter().enumerate() {
            let provider_id = vstr(provider, "id").to_string();
            let label = {
                let label = vstr(provider, "label").trim();
                if label.is_empty() {
                    provider_id.clone()
                } else {
                    label.to_string()
                }
            };
            let status = provider_status(provider);
            let selected = selected_custom == Some(provider_id.as_str());
            let id_click = provider_id.clone();
            let label_click = label.clone();
            let select_area =
                nav_row_base(format!("mp-nav-custom-select-{}", provider_id), selected, t)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .w_full()
                    .label(label.clone())
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        hydrate_mp_edit(s, &id_click);
                        s.m3.mp_selected_id = Some(id_click.clone());
                        s.m3.mp_adding_template = false;
                        s.m3.mp_family_mode_open = false;
                        s.m3.confirm_delete_key = None;
                        tx.instant();
                    })
                    .child(provider_brand(
                        &[provider_id.as_str(), label.as_str()],
                        &label,
                        &provider_id,
                        20.0,
                        t,
                    ))
                    .child(
                        text(label_click)
                            .font(ty.sm)
                            .color(t.foreground)
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(status_dot(s, status, t));

            let id_up = provider_id.clone();
            let can_up = index > 0;
            let up_btn = tiny_icon_btn(
                &format!("mp-provider-up-{}", provider_id),
                &icons::CHEVRON_UP,
                &loc(s, "上移", "Move up"),
                can_up,
                move |s: &mut AppState, _tx: &mut Tx| {
                    reorder_custom_provider(s, &id_up, true);
                },
                t,
            );
            let id_down = provider_id.clone();
            let can_down = index + 1 < count;
            let down_btn = tiny_icon_btn(
                &format!("mp-provider-down-{}", provider_id),
                &icons::CHEVRON_DOWN,
                &loc(s, "下移", "Move down"),
                can_down,
                move |s: &mut AppState, _tx: &mut Tx| {
                    reorder_custom_provider(s, &id_down, false);
                },
                t,
            );

            nav = nav.child(
                row()
                    .key(format!("mp-nav-custom-row-{}", provider_id))
                    .w_full()
                    .items_center()
                    .gap(2.0)
                    .child(select_area)
                    .child(up_btn)
                    .child(down_btn),
            );
        }
    }

    nav
}

fn reorder_custom_provider(s: &mut AppState, provider_id: &str, move_up: bool) {
    let data = s.m3_get("providers").cloned();
    let list = custom_providers(data.as_ref());
    let mut ids: Vec<String> = list.iter().map(|p| vstr(p, "id").to_string()).collect();
    let Some(index) = ids.iter().position(|id| id == provider_id) else {
        return;
    };
    let target = if move_up {
        if index == 0 {
            return;
        }
        index - 1
    } else {
        if index + 1 >= ids.len() {
            return;
        }
        index + 1
    };
    ids.swap(index, target);
    s.m3_rpc("providers.reorder", json!({ "orderedIds": ids }));
    s.m3.errors.remove("providers");
}

// ── Template picker ─────────────────────────────────────────────────────────

fn template_matches(template: &Value, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let models = str_vec(template, "defaultModels").join(" ");
    let fields: [&str; 6] = [
        vstr(template, "id"),
        vstr(template, "name"),
        vstr(template, "nameZh"),
        vstr(template, "apiFormat"),
        vstr(template, "baseUrl"),
        models.as_str(),
    ];
    fields
        .iter()
        .any(|field| field.to_lowercase().contains(query))
}

fn template_card(s: &AppState, t: &ZCodeTokens, template: &Value, creating: bool) -> El {
    let ty = t.typography();
    let template_id = vstr(template, "id").to_string();
    let name = template_name(s, template);
    let format_short = api_format_title(vstr(template, "apiFormat"), is_zh(s));
    let model_count = str_vec(template, "defaultModels").len();
    let meta = if model_count > 0 {
        if is_zh(s) {
            format!("{} · {} 个模型", format_short, model_count)
        } else {
            format!("{} · {} models", format_short, model_count)
        }
    } else {
        format_short
    };
    let base_url = vstr(template, "baseUrl").trim().to_string();
    let locale = if is_zh(s) { "zh-CN" } else { "en-US" };
    let id_click = template_id.clone();
    let name_for_label = name.clone();

    let mut inner = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(name.clone())
                .font(ty.sm_medium)
                .color(t.foreground)
                .truncate(),
        )
        .child(text(meta).font(ty.xs).color(t.foreground_subtle).truncate());
    if !base_url.is_empty() {
        inner = inner.child(
            text(base_url)
                .font(ty.xs)
                .color(t.foreground_subtlest)
                .truncate(),
        );
    }

    col()
        .key(format!("mp-template-{}", template_id))
        .w(200.0)
        .min_h(74.0)
        .padding(10.0)
        .gap(4.0)
        .radius(10.0)
        .fill(t.background)
        .border(1.0, t.border)
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(name_for_label)
        .transition(Transition::none())
        .opacity(if creating { 0.55 } else { 1.0 })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if s.m3_is_loading("providers.createFromTemplate")
                || s.m3_is_loading("providers.saveCustom")
            {
                return;
            }
            s.m3_rpc(
                "providers.createFromTemplate",
                json!({ "templateId": id_click.clone(), "locale": locale }),
            );
            tx.instant();
        })
        .child(
            row()
                .w_full()
                .items_start()
                .gap(8.0)
                .child(provider_brand(
                    &[template_id.as_str(), name.as_str()],
                    &name,
                    &template_id,
                    24.0,
                    t,
                ))
                .child(inner),
        )
}

fn custom_template_card(s: &AppState, t: &ZCodeTokens, creating: bool) -> El {
    let ty = t.typography();
    let label = loc(s, "创建自定义供应商", "Create custom provider");
    let desc = loc(s, "从空白配置开始", "Start from a blank configuration");
    let provider_name = loc(s, "新供应商", "New provider");
    let label_for_aria = label.clone();
    col()
        .key("mp-template-custom")
        .w(200.0)
        .min_h(74.0)
        .padding(10.0)
        .gap(4.0)
        .radius(10.0)
        .fill(t.background)
        .border(1.0, t.border)
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label_for_aria)
        .transition(Transition::none())
        .opacity(if creating { 0.55 } else { 1.0 })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if s.m3_is_loading("providers.createFromTemplate")
                || s.m3_is_loading("providers.saveCustom")
            {
                return;
            }
            let data = s.m3_get("providers").cloned();
            let known: Vec<String> = custom_providers(data.as_ref())
                .iter()
                .map(|provider| vstr(provider, "id").to_string())
                .collect();
            s.m3.data.insert("mpCreatePending".to_string(), json!(true));
            s.m3.data
                .insert("mpCreateKnownIds".to_string(), json!(known));
            s.m3_rpc(
                "providers.saveCustom",
                json!({
                    "label": provider_name.clone(),
                    "baseUrl": "https://api.example.com/v1",
                    "apiFormat": "anthropic-messages",
                    "enabled": true,
                    "models": [],
                }),
            );
            tx.instant();
        })
        .child(
            row()
                .w_full()
                .items_start()
                .gap(8.0)
                .child(
                    row()
                        .size(26.0, 26.0)
                        .shrink_by(0.0)
                        .center()
                        .radius(6.0)
                        .fill(t.surface_hover)
                        .child(
                            rune::icon(&icons::PLUS, 14.0)
                                .color(t.foreground_subtle)
                                .a11y_hidden(),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(label)
                                .font(ty.sm_medium)
                                .color(t.foreground)
                                .truncate(),
                        )
                        .child(text(desc).font(ty.xs).color(t.foreground_subtle).truncate()),
                ),
        )
}

fn template_group_grid(cards: Vec<El>) -> El {
    let mut grid = row().w_full().gap(10.0).flex_wrap();
    for card in cards {
        grid = grid.child(card);
    }
    grid
}

fn template_picker(s: &AppState, t: &ZCodeTokens, k: &Kit, data: &Value) -> El {
    let ty = t.typography();
    let templates = arr(Some(data), "templates");
    let query = s.m3.mp_template_search.text.trim().to_lowercase();
    let creating =
        s.m3_is_loading("providers.createFromTemplate") || s.m3_is_loading("providers.saveCustom");

    let back_btn = icon_btn(
        "mp-template-back",
        &icons::ARROW_LEFT,
        &loc(s, "返回供应商详情", "Back to provider details"),
        move |s: &mut AppState, tx: &mut Tx| {
            s.m3.mp_adding_template = false;
            s.m3.mp_template_search.replace_text(String::new());
            tx.instant();
        },
        t,
    );

    let mut root = col().key("mp-template-picker").w_full().gap(14.0);

    root = root.child(
        row()
            .key("mp-template-header")
            .w_full()
            .items_center()
            .gap(8.0)
            .child(back_btn)
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(loc(s, "添加供应商", "Add provider"))
                            .font(ty.base_medium)
                            .color(t.foreground),
                    )
                    .child(
                        text(loc(
                            s,
                            "选择一个供应商模板快速创建，或创建自定义供应商。",
                            "Choose a provider template to get started, or create a custom provider.",
                        ))
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .w_full()
                        .min_w(0.0)
                        .wrap(),
                    ),
            ),
    );

    let search_input = TextInput::new(&s.m3.mp_template_search)
        .plain()
        .width(None)
        .height(32.0)
        .placeholder(loc(s, "搜索供应商", "Search providers"))
        .text_style(ty.base)
        .on_edit(|s: &mut AppState| &mut s.m3.mp_template_search)
        .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant())
        .on_key_preview(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                if s.m3.mp_template_search.text.is_empty() {
                    s.m3.mp_adding_template = false;
                } else {
                    s.m3.mp_template_search.replace_text(String::new());
                }
                tx.instant();
                true
            } else {
                false
            }
        })
        .build(k)
        .key("mp-template-search-input");

    let mut search_row = row()
        .key("mp-template-search")
        .w_full()
        .h(36.0)
        .items_center()
        .gap(6.0)
        .px(10.0)
        .radius(t.radius_md)
        .fill(t.input)
        .border(1.0, t.input_border)
        .child(icons::icon_el(&icons::SEARCH, 14.0, t.foreground_subtle))
        .child(
            row()
                .key("mp-template-search-input-container")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_center()
                .clip_x()
                .child(search_input),
        );
    if !s.m3.mp_template_search.text.is_empty() {
        search_row = search_row.child(search_clear_btn(
            "mp-template-search-clear",
            &loc(s, "清空搜索", "Clear search"),
            |s: &mut AppState, _tx: &mut Tx| {
                s.m3.mp_template_search.replace_text(String::new());
            },
            t,
        ));
    }
    root = root.child(
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(row().grow(1.0).min_w(0.0).max_w(380.0).child(search_row)),
    );

    if let Some(error) = s
        .m3_error("providers.createFromTemplate")
        .or_else(|| s.m3_error("providers"))
    {
        root = root.child(error_box(error, t).key("mp-template-error"));
    }
    if creating {
        root = root.child(
            row()
                .key("mp-template-creating")
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    Loader::new()
                        .size(14.0)
                        .color(t.foreground_subtle)
                        .period(1.0)
                        .essential(true)
                        .build(k),
                )
                .child(
                    text(loc(s, "正在创建供应商…", "Creating provider…"))
                        .font(ty.xs)
                        .color(t.foreground_subtle),
                ),
        );
    }

    let mut zhipu: Vec<&Value> = templates
        .iter()
        .filter(|template| {
            template_group(template) == "zhipu" && template_matches(template, &query)
        })
        .collect();
    zhipu.sort_by_key(|template| {
        let id = vstr(template, "id");
        ZHIPU_TEMPLATE_ORDER
            .iter()
            .position(|candidate| *candidate == id)
            .unwrap_or(ZHIPU_TEMPLATE_ORDER.len())
    });

    let other: Vec<&Value> = templates
        .iter()
        .filter(|template| {
            template_group(template) == "other" && template_matches(template, &query)
        })
        .collect();

    let custom_label_zh = "创建自定义供应商".to_lowercase();
    let custom_label_en = "create custom provider".to_lowercase();
    let custom_matches = query.is_empty()
        || custom_label_zh.contains(&query)
        || custom_label_en.contains(&query)
        || "自定义".contains(&query);

    let mut any_shown = !zhipu.is_empty() || !other.is_empty() || custom_matches;

    if !zhipu.is_empty() {
        root = root.child(nav_group_title(
            s,
            "mp-template-group-zhipu",
            "智谱",
            "Zhipu",
            t,
        ));
        let cards: Vec<El> = zhipu
            .into_iter()
            .map(|template| template_card(s, t, template, creating))
            .collect();
        root = root.child(template_group_grid(cards));
    }

    let mut other_cards: Vec<El> = Vec::new();
    if custom_matches {
        other_cards.push(custom_template_card(s, t, creating));
        any_shown = true;
    }
    for template in other {
        other_cards.push(template_card(s, t, template, creating));
        any_shown = true;
    }
    if !other_cards.is_empty() {
        root = root.child(nav_group_title(
            s,
            "mp-template-group-other",
            "其他",
            "Other",
            t,
        ));
        root = root.child(template_group_grid(other_cards));
    }

    if !any_shown {
        root = root.child(
            empty_box(
                &loc(s, "没有匹配的供应商", "No matching providers"),
                &loc(
                    s,
                    "尝试更换搜索关键词，或创建自定义供应商。",
                    "Try another search term, or create a custom provider.",
                ),
                t,
            )
            .key("mp-template-empty"),
        );
    }

    root
}

// ── Family preset detail ────────────────────────────────────────────────────

fn family_detail(
    s: &AppState,
    t: &ZCodeTokens,
    data: &Value,
    family: &Value,
    start_focus: bool,
) -> El {
    let ty = t.typography();
    let family_id = vstr(family, "id").to_string();
    let family_label = {
        let label = vstr(family, "label").trim();
        if label.is_empty() {
            family_id.clone()
        } else {
            label.to_string()
        }
    };
    let status = family_status(family);
    let connected = vbool(family, "connected", false);
    let plans = family_plans(family);

    let mut root = col()
        .key(format!("mp-family-detail-{}", family_id))
        .w_full()
        .gap(14.0);

    if let Some(error) = s.m3_error("providers") {
        root = root.child(error_box(error, t).key("mp-provider-list-error"));
    }

    let header_title = if start_focus {
        loc(s, "Start Plan", "Start Plan")
    } else {
        family_label.clone()
    };

    // Connection mode options (Start excluded).
    let mut options: Vec<(String, String, Value)> = Vec::new();
    for plan in plans {
        let kind = vstr(plan, "kind");
        let mode_key = match kind {
            "coding" => "coding",
            "team" | "enterprise" => "team",
            _ => continue,
        };
        let label = if mode_key == "coding" {
            loc(s, "个人套餐", "Individual Plan")
        } else {
            let name = vstr(plan, "name").trim();
            if name.is_empty() {
                loc(s, "团队套餐", "Team Plan")
            } else {
                name.to_string()
            }
        };
        if !options.iter().any(|(existing_mode, existing_label, _)| {
            existing_mode == mode_key && existing_label == &label
        }) {
            options.push((mode_key.to_string(), label, plan.clone()));
        }
    }
    if options.is_empty() {
        options.push((
            "coding".to_string(),
            loc(s, "个人套餐", "Individual Plan"),
            json!({ "id": "coding", "kind": "coding" }),
        ));
    }

    let mode_raw = vstr(family, "connectionMode").trim();
    let raw_mode_key = connection_mode_key(mode_raw);
    let current_mode = if !raw_mode_key.is_empty() {
        raw_mode_key.to_string()
    } else {
        plans
            .iter()
            .find(|plan| vbool(plan, "active", false) && vstr(plan, "kind") != "start")
            .map(|plan| match vstr(plan, "kind") {
                "team" | "enterprise" => "team".to_string(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| options[0].0.clone())
    };
    let current_label = options
        .iter()
        .find(|(mode_key, _, _)| mode_key == &current_mode)
        .map(|(_, label, _)| label.clone())
        .unwrap_or_else(|| connection_mode_label(s, mode_raw));
    let current_label = if current_label.trim().is_empty() {
        loc(s, "选择", "Select")
    } else {
        current_label
    };
    let mode_open = s.m3.mp_family_mode_open;

    let trigger = row()
        .key("mp-family-mode-trigger")
        .h(32.0)
        .min_w(148.0)
        .shrink_by(0.0)
        .items_center()
        .justify_between()
        .px(10.0)
        .gap(8.0)
        .radius(8.0)
        .fill(t.input)
        .border(
            1.0,
            if mode_open {
                t.border_focus
            } else {
                t.input_border
            },
        )
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(format!(
            "{}: {}",
            loc(s, "连接方式", "Connection mode"),
            current_label
        ))
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.m3.mp_family_mode_open = !s.m3.mp_family_mode_open;
            tx.instant();
        })
        .child(
            text(current_label.clone())
                .font(ty.sm)
                .color(t.foreground)
                .truncate(),
        )
        .child(icons::icon_el(
            if mode_open {
                &icons::CHEVRON_UP
            } else {
                &icons::CHEVRON_DOWN
            },
            14.0,
            t.foreground_subtle,
        ));

    // 4.2.1：标签与下拉在头部右侧并排，不挤压标题；窄宽度由 header 的 flex_wrap 换行。
    let mode_control = row()
        .key("mp-family-mode-control")
        .items_center()
        .gap(8.0)
        .shrink_by(0.0)
        .child(
            text(loc(s, "连接方式", "Connection mode"))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .nowrap(),
        )
        .child(trigger);
    let mut mode_col = col()
        .key("mp-family-mode")
        .items_end()
        .gap(4.0)
        .shrink_by(0.0)
        .child(mode_control);
    if mode_open {
        let mut menu = col()
            .key("mp-family-mode-menu")
            .w(190.0)
            .padding(4.0)
            .gap(2.0)
            .radius(8.0)
            .fill(t.popover)
            .border(1.0, t.popover_border);
        for (index, (mode_key, label, plan)) in options.iter().enumerate() {
            let selected = mode_key == &current_mode;
            let family_id_click = family_id.clone();
            let mode_click = mode_key.clone();
            let plan_click = plan.clone();
            let label_click = label.clone();
            let mut option_row = row()
                .key(format!("mp-family-mode-opt-{}-{}", family_id, index))
                .w_full()
                .h(30.0)
                .px(8.0)
                .gap(6.0)
                .items_center()
                .justify_between()
                .radius(6.0)
                .fill(if selected {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .hover(t.hover)
                .press(t.selected)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("button")
                .label(label_click.clone())
                .transition(Transition::none())
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.m3.mp_family_mode_open = false;
                    s.m3.mp_selected_id = Some(family_id_click.clone());
                    let mut params = json!({
                        "familyId": family_id_click.clone(),
                        "mode": mode_click.clone(),
                        "planId": vstr(&plan_click, "id"),
                    });
                    if let Some(obj) = params.as_object_mut() {
                        for key in ["productId", "organizationId", "projectId"] {
                            let value = vstr(&plan_click, key).trim();
                            if !value.is_empty() {
                                obj.insert(key.to_string(), json!(value));
                            }
                        }
                    }
                    s.m3_rpc("providers.setFamilySelection", params);
                    tx.instant();
                })
                .child(text(label_click).font(ty.sm).color(t.foreground));
            if selected {
                option_row = option_row.child(icons::icon_el(&icons::CHECK, 12.0, t.foreground));
            }
            menu = menu.child(option_row);
        }
        mode_col = mode_col.child(menu);
    }

    root = root.child(
        row()
            .key("mp-family-header")
            .w_full()
            .items_center()
            .gap(10.0)
            .flex_wrap()
            .child(provider_brand(
                &[
                    family_id.as_str(),
                    family_label.as_str(),
                    header_title.as_str(),
                ],
                &header_title,
                &family_id,
                28.0,
                t,
            ))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(header_title)
                            .font(ty.lg)
                            .color(t.foreground)
                            .truncate(),
                    )
                    .child(
                        row()
                            .items_center()
                            .gap(6.0)
                            .child(status_dot(s, status, t))
                            .child(
                                text(match status {
                                    "ready" => loc(s, "就绪", "Ready"),
                                    "unavailable" => loc(s, "未就绪", "Not ready"),
                                    _ => loc(s, "未启用", "Disabled"),
                                })
                                .font(ty.xs)
                                .color(t.foreground_subtle),
                            ),
                    ),
            )
            .child(mode_col),
    );

    // Coding Plan status card.
    let active_coding = plans
        .iter()
        .find(|plan| vstr(plan, "kind") == "coding" && vbool(plan, "active", false))
        .or_else(|| plans.iter().find(|plan| vstr(plan, "kind") == "coding"));
    let plan_name = active_coding
        .map(|plan| vstr(plan, "name").trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_default();
    let has_active_plan = plans
        .iter()
        .any(|plan| vstr(plan, "kind") == "coding" && vbool(plan, "active", false));
    let (status_badge, status_tone) = match status {
        "ready" => {
            if has_active_plan {
                (loc(s, "已开通", "Subscribed"), BadgeTone::Success)
            } else if connected {
                (loc(s, "已连接", "Connected"), BadgeTone::Success)
            } else {
                (loc(s, "就绪", "Ready"), BadgeTone::Success)
            }
        }
        "unavailable" => (loc(s, "获取失败", "Fetch failed"), BadgeTone::Warning),
        _ => (loc(s, "未启用", "Disabled"), BadgeTone::Neutral),
    };

    let mut coding_header = row()
        .key("mp-coding-header")
        .w_full()
        .items_center()
        .gap(8.0)
        .flex_wrap()
        .child(
            text(loc(s, "编程套餐", "Coding Plan"))
                .font(ty.base_medium)
                .color(t.foreground),
        )
        .child(badge(&status_badge, status_tone, t).key("mp-coding-status"));
    if !plan_name.is_empty() {
        coding_header = coding_header.child(el().grow(1.0)).child(
            text(plan_name)
                .key("mp-coding-plan-name")
                .font(ty.xs)
                .color(t.foreground_subtle)
                .truncate(),
        );
    }

    let mut coding_card = col()
        .key("mp-coding-card")
        .w_full()
        .gap(12.0)
        .padding(16.0)
        .radius(12.0)
        .fill(t.background)
        .border(1.0, t.border)
        .child(coding_header);

    if connected {
        let account_label = {
            let label = vstr(family, "accountLabel").trim();
            if !label.is_empty() {
                label.to_string()
            } else if s.auth.authenticated
                && s.auth
                    .account_label
                    .as_deref()
                    .is_some_and(|value| !value.trim().is_empty())
            {
                s.auth.account_label.clone().unwrap_or_default()
            } else {
                family_label.clone()
            }
        };
        let account_row = row()
            .key("mp-account-connected")
            .w_full()
            .items_center()
            .gap(8.0)
            .flex_wrap()
            .child(icons::icon_el(&icons::USER, 16.0, t.foreground_subtle))
            .child(
                text(account_label)
                    .font(ty.sm)
                    .color(t.foreground)
                    .truncate(),
            )
            .child(badge(&loc(s, "已连接", "Connected"), BadgeTone::Success, t))
            .child(el().grow(1.0))
            .child(
                pill_btn(
                    "mp-family-logout",
                    &loc(s, "退出登录", "Sign out"),
                    false,
                    false,
                    false,
                    |s: &mut AppState, tx: &mut Tx| {
                        s.request_auth_logout();
                        tx.instant();
                    },
                    t,
                )
                .border(1.0, t.border),
            );
        coding_card = coding_card.child(account_row);
    } else {
        let provider_arg: Option<&'static str> = {
            let haystack = format!(
                "{} {}",
                family_id.to_lowercase(),
                vstr(family, "domain").to_lowercase()
            );
            if haystack.contains("bigmodel") {
                Some("bigmodel")
            } else {
                None
            }
        };
        let connect_label = format!("{} {}", loc(s, "连接", "Connect"), family_label);
        coding_card = coding_card.child(
            row()
                .key("mp-account-disconnected")
                .w_full()
                .items_center()
                .gap(10.0)
                .flex_wrap()
                .child(
                    text(loc(
                        s,
                        "连接账号以查看编程套餐额度与权益。",
                        "Connect your account to view Coding Plan quota and benefits.",
                    ))
                    .font(ty.sm)
                    .color(t.foreground_subtle)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .wrap(),
                )
                .child(pill_btn(
                    "mp-family-connect",
                    &connect_label,
                    false,
                    true,
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        let _ = s.request_auth_start_oauth(provider_arg);
                        tx.instant();
                    },
                    t,
                )),
        );
    }

    if let Some(pending) = s.auth_pending.as_ref() {
        let url = pending.authorize_url.trim().to_string();
        if !url.is_empty() {
            coding_card = coding_card.child(
                row()
                    .key("mp-auth-pending")
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .flex_wrap()
                    .child(icons::icon_el(&icons::INFO, 14.0, t.foreground_subtle))
                    .child(
                        text(loc(
                            s,
                            "等待浏览器完成授权",
                            "Waiting for browser authorization",
                        ))
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .wrap(),
                    )
                    .child(
                        pill_btn(
                            "mp-auth-open",
                            &loc(s, "打开授权链接", "Open authorization URL"),
                            false,
                            false,
                            false,
                            move |_s: &mut AppState, tx: &mut Tx| {
                                let _ = tx.open_url(&url);
                                tx.instant();
                            },
                            t,
                        )
                        .border(1.0, t.border),
                    ),
            );
        }
    }

    // Coding Plan remaining quota.
    let credits_data = s.m3_get("codingPlanCredits");
    let credits_balance = credits_data.and_then(|value| value.get("balance"));
    let pct = credits_balance
        .and_then(|balance| balance.get("remainingPercent"))
        .and_then(Value::as_f64)
        .or_else(|| {
            data.get("codingPlan")
                .and_then(|plan| plan.get("creditsRemainingPct"))
                .and_then(Value::as_f64)
        })
        .map(|value| value.clamp(0.0, 100.0));
    let package_count = credits_balance
        .and_then(|balance| balance.get("packageCount"))
        .and_then(Value::as_u64)
        .or_else(|| {
            data.get("codingPlan")
                .and_then(|plan| plan.get("packageCount"))
                .and_then(Value::as_u64)
        });
    let pct_text = pct
        .map(|value| format!("{value:.0}%"))
        .unwrap_or_else(|| "--".to_string());
    let mut quota = col()
        .key("mp-quota-section")
        .w_full()
        .gap(6.0)
        .child(
            row()
                .key("mp-quota-header")
                .w_full()
                .items_center()
                .gap(8.0)
                .flex_wrap()
                .child(
                    text(loc(s, "剩余额度", "Quota remaining"))
                        .font(ty.sm)
                        .color(t.foreground_subtle),
                )
                .child(el().grow(1.0))
                .child(text(pct_text).font(ty.sm_medium).color(t.foreground))
                .child(tiny_icon_btn(
                    "mp-credits-refresh",
                    &icons::REFRESH_CW,
                    &loc(s, "刷新额度", "Refresh quota"),
                    true,
                    |s: &mut AppState, _tx: &mut Tx| {
                        s.m3_rpc("providers.getCodingPlanCredits", json!({}));
                    },
                    t,
                )),
        )
        .child(progress_bar(
            ((pct.unwrap_or(0.0) / 100.0) as f32).clamp(0.0, 1.0),
            t,
        ));
    if let Some(count) = package_count {
        quota = quota.child(
            text(format!("{}: {}", loc(s, "加油包", "Credits packs"), count))
                .font(ty.xs)
                .color(t.foreground_subtle),
        );
    }
    coding_card = coding_card.child(quota);
    root = root.child(coding_card);

    // Gradient-tinted purchase banners.
    let coding_plan = plans.iter().find(|plan| vstr(plan, "kind") == "coding");
    let team_plan = plans
        .iter()
        .find(|plan| matches!(vstr(plan, "kind"), "team" | "enterprise"));

    let personal_price = loc(s, "¥118.00 人民币 起", "¥118.00 CNY+");
    let team_price = loc(s, "¥598.00 人民币 起", "¥598.00 CNY+");
    let personal_desc = coding_plan
        .map(|plan| vstr(plan, "desc").trim().to_string())
        .filter(|desc| !desc.is_empty())
        .unwrap_or_else(|| {
            loc(
                s,
                "适合个人开发者，独享 Coding Plan 额度。",
                "For individual developers with dedicated Coding Plan quota.",
            )
        });
    let team_desc = team_plan
        .map(|plan| vstr(plan, "desc").trim().to_string())
        .filter(|desc| !desc.is_empty())
        .unwrap_or_else(|| {
            loc(
                s,
                "适合团队协作，支持席位和集中结算。",
                "For team collaboration with seats and centralized billing.",
            )
        });
    let personal_url = upgrade_url_for(data, family, coding_plan);
    let team_url = upgrade_url_for(data, family, team_plan);

    // 4.2.1：个人/团队升级卡纵向全宽堆叠，采用克制的蓝色与青色浅底。
    root = root.child(
        col()
            .key("mp-purchase-banners")
            .w_full()
            .gap(12.0)
            .child(purchase_banner(
                "mp-banner-personal",
                &loc(s, "个人套餐", "Individual Plan"),
                &personal_price,
                &personal_desc,
                personal_url,
                &icons::USER,
                t.icon_blue,
                t,
            ))
            .child(purchase_banner(
                "mp-banner-team",
                &loc(s, "团队套餐", "Team Plan"),
                &team_price,
                &team_desc,
                team_url,
                &icons::ROCKET,
                t.terminal_cyan,
                t,
            )),
    );

    // Start / Team / Enterprise plan cards.
    let mut cards = row().key("mp-plan-cards").w_full().gap(10.0).flex_wrap();
    let start_plan = plans.iter().find(|plan| vstr(plan, "kind") == "start");
    let start_title = start_plan
        .map(|plan| vstr(plan, "name").trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| loc(s, "体验套餐", "Start Plan"));
    let start_desc = start_plan
        .map(|plan| vstr(plan, "desc").trim().to_string())
        .filter(|desc| !desc.is_empty())
        .unwrap_or_else(|| {
            loc(
                s,
                "登录后查看和使用体验套餐。",
                "Log in to view and use your Start Plan.",
            )
        });
    let start_price = start_plan
        .map(|plan| vstr(plan, "priceText").trim().to_string())
        .filter(|price| !price.is_empty())
        .unwrap_or_default();
    let start_active = start_plan.is_some_and(|plan| vbool(plan, "active", false));
    let start_url = upgrade_url_for(data, family, start_plan);
    cards = cards.child(plan_card(
        s,
        t,
        "mp-plan-start",
        start_title,
        start_desc,
        start_price,
        start_active,
        Some((loc(s, "升级", "Upgrade"), start_url)),
        start_focus,
    ));

    let team_like: Vec<&Value> = plans
        .iter()
        .filter(|plan| matches!(vstr(plan, "kind"), "team" | "enterprise"))
        .collect();
    if team_like.is_empty() {
        let fallback_url = upgrade_url_for(data, family, None);
        cards = cards.child(plan_card(
            s,
            t,
            "mp-plan-team-fallback",
            loc(s, "团队套餐", "Team Plan"),
            loc(
                s,
                "适合团队协作，支持席位和集中结算。",
                "For team collaboration with seats and centralized billing.",
            ),
            loc(s, "¥598.00 人民币 起", "¥598.00 CNY+"),
            false,
            Some((loc(s, "升级", "Upgrade"), fallback_url)),
            false,
        ));
    } else {
        for (index, plan) in team_like.iter().enumerate() {
            let plan_id = {
                let id = vstr(plan, "id").trim();
                if id.is_empty() {
                    format!("team-{index}")
                } else {
                    id.to_string()
                }
            };
            let title = {
                let name = vstr(plan, "name").trim();
                if name.is_empty() {
                    loc(s, "团队套餐", "Team Plan")
                } else {
                    name.to_string()
                }
            };
            let desc = {
                let desc = vstr(plan, "desc").trim();
                if desc.is_empty() {
                    loc(
                        s,
                        "适合团队协作，支持席位和集中结算。",
                        "For team collaboration with seats and centralized billing.",
                    )
                } else {
                    desc.to_string()
                }
            };
            let price = {
                let price = vstr(plan, "priceText").trim();
                if price.is_empty() {
                    loc(s, "¥598.00 人民币 起", "¥598.00 CNY+")
                } else {
                    price.to_string()
                }
            };
            let url = upgrade_url_for(data, family, Some(*plan));
            cards = cards.child(plan_card(
                s,
                t,
                &format!("mp-plan-team-{}", plan_id),
                title,
                desc,
                price,
                vbool(plan, "active", false),
                Some((loc(s, "升级", "Upgrade"), url)),
                false,
            ));
        }
    }
    root = root.child(cards);

    root
}

fn purchase_banner(
    key: &str,
    title: &str,
    price: &str,
    desc: &str,
    url: String,
    icon: &'static rune::Icon,
    tint: Color,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let label = format!("{title} {price}");
    row()
        .key(key.to_string())
        .w_full()
        .min_w(0.0)
        .padding(14.0)
        .gap(12.0)
        .items_center()
        .radius(12.0)
        .fill(tint.alpha(0.04))
        .gradient(tint.alpha(0.16), tint.alpha(0.03))
        .border(1.0, tint.alpha(0.28))
        .hover(tint.alpha(0.16))
        .press(tint.alpha(0.22))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label)
        .transition(Transition::none())
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            let _ = tx.open_url(&url);
            tx.instant();
        })
        .child(
            row()
                .size(34.0, 34.0)
                .shrink_by(0.0)
                .center()
                .radius(9.0)
                .fill(tint.alpha(0.20))
                .child(rune::icon(icon, 16.0).color(tint).a11y_hidden()),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(8.0)
                        .flex_wrap()
                        .child(
                            text(title.to_string())
                                .font(ty.sm_medium)
                                .color(t.foreground),
                        )
                        .child(
                            text(price.to_string())
                                .font(ty.sm_medium)
                                .color(t.foreground),
                        ),
                )
                .child(
                    text(desc.to_string())
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .w_full()
                        .min_w(0.0)
                        .wrap(),
                ),
        )
        .child(icons::icon_el(
            &icons::ARROW_RIGHT,
            16.0,
            t.foreground_subtle,
        ))
}

fn plan_card(
    s: &AppState,
    t: &ZCodeTokens,
    key: &str,
    title: String,
    desc: String,
    price: String,
    active: bool,
    cta: Option<(String, String)>,
    highlight: bool,
) -> El {
    let ty = t.typography();
    let mut card_el = col()
        .key(key.to_string())
        .grow(1.0)
        .min_w(220.0)
        .gap(8.0)
        .padding(14.0)
        .radius(10.0)
        .fill(t.background)
        .border(1.0, if highlight { t.brand } else { t.border })
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .flex_wrap()
                .child(
                    text(title)
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                )
                .child(badge(
                    &if active {
                        loc(s, "生效中", "Active")
                    } else {
                        loc(s, "未开通", "Not subscribed")
                    },
                    if active {
                        BadgeTone::Success
                    } else {
                        BadgeTone::Neutral
                    },
                    t,
                )),
        )
        .child(
            text(desc)
                .font(ty.xs)
                .color(t.foreground_subtle)
                .w_full()
                .min_w(0.0)
                .wrap(),
        );
    let mut bottom = row().w_full().items_center().gap(8.0).flex_wrap();
    if !price.trim().is_empty() {
        bottom = bottom.child(
            text(price)
                .font(ty.sm_medium)
                .color(t.foreground)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap(),
        );
    } else {
        bottom = bottom.child(el().grow(1.0));
    }
    if let Some((label, url)) = cta {
        if !url.trim().is_empty() {
            bottom = bottom.child(
                pill_btn(
                    &format!("{}-cta", key),
                    &label,
                    false,
                    false,
                    false,
                    move |_s: &mut AppState, tx: &mut Tx| {
                        let _ = tx.open_url(&url);
                        tx.instant();
                    },
                    t,
                )
                .border(1.0, t.border),
            );
        }
    }
    card_el = card_el.child(bottom);
    card_el
}

// ── Personal provider detail ────────────────────────────────────────────────

fn custom_detail(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    provider: &Value,
    templates: &[Value],
) -> El {
    let ty = t.typography();
    let provider_id = vstr(provider, "id").to_string();
    let label = {
        let label = vstr(provider, "label").trim();
        if label.is_empty() {
            provider_id.clone()
        } else {
            label.to_string()
        }
    };
    let enabled = vbool(provider, "enabled", true);
    let has_key = vbool(provider, "hasApiKey", false);
    let masked_key = {
        let masked = vstr(provider, "apiKeyMasked").trim();
        if masked.is_empty() {
            "••••".to_string()
        } else {
            masked.to_string()
        }
    };
    let header_keys = str_vec(provider, "headerKeys");
    let has_headers = vbool(provider, "hasHeaders", false);
    let template = templates
        .iter()
        .find(|tpl| vstr(tpl, "id") == vstr(provider, "templateId"));
    let template_label = template.map(|tpl| template_name(s, tpl));
    let manage_url = template
        .map(|tpl| vstr(tpl, "manageUrl").trim().to_string())
        .filter(|url| !url.is_empty());

    let layout_id = provider_id.clone();
    let mut root = col()
        .key(format!("mp-custom-detail-{}", provider_id))
        .w_full()
        .gap(16.0)
        .on_layout_tx(move |s: &mut AppState, _rect: [f32; 4], tx: &mut Tx| {
            if hydrate_mp_edit(s, &layout_id) {
                tx.instant();
            }
        });

    let id_toggle = provider_id.clone();
    let enabled_click = enabled;
    let toggle = toggle_btn(
        &format!("mp-provider-enabled-{}", provider_id),
        enabled,
        move |s: &mut AppState, _tx: &mut Tx| {
            s.m3_rpc(
                "providers.setEnabled",
                json!({ "providerId": id_toggle.clone(), "enabled": !enabled_click }),
            );
        },
        t,
    );

    let subtitle = match &template_label {
        Some(name) => format!("{} · {}", loc(s, "自定义供应商", "Custom provider"), name),
        None => loc(s, "自定义供应商", "Custom provider"),
    };

    root = root.child(
        row()
            .key("mp-custom-header")
            .w_full()
            .items_center()
            .gap(10.0)
            .flex_wrap()
            .child(provider_brand(
                &[
                    provider_id.as_str(),
                    label.as_str(),
                    template_label.as_deref().unwrap_or(""),
                ],
                &label,
                &provider_id,
                28.0,
                t,
            ))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(label.clone())
                            .font(ty.lg)
                            .color(t.foreground)
                            .truncate(),
                    )
                    .child(
                        text(subtitle)
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .truncate(),
                    ),
            )
            .child(
                row()
                    .items_center()
                    .gap(6.0)
                    .child(
                        text(if enabled {
                            loc(s, "已启用", "Enabled")
                        } else {
                            loc(s, "已禁用", "Disabled")
                        })
                        .font(ty.sm)
                        .color(t.foreground_subtle),
                    )
                    .child(toggle),
            ),
    );

    if let Some(error) = s.m3_error("providers") {
        root = root.child(error_box(error, t).key("mp-provider-error"));
    }

    let delete_tag = format!("mp-provider:{}", provider_id);
    let confirming = s.m3.confirm_delete_key.as_deref() == Some(delete_tag.as_str());
    if confirming {
        let title = if is_zh(s) {
            format!("删除供应商“{}”？", label)
        } else {
            format!("Delete provider \"{}\"?", label)
        };
        let id_delete = provider_id.clone();
        let tag_cancel = delete_tag.clone();
        let confirm_panel = col()
            .key("mp-provider-delete-confirm")
            .w_full()
            .gap(10.0)
            .padding(14.0)
            .radius(10.0)
            .fill(t.destructive_surface)
            .border(1.0, t.destructive)
            .child(
                text(title)
                    .font(ty.base_medium)
                    .color(t.destructive_surface_foreground),
            )
            .child(
                text(loc(
                    s,
                    "删除后将移除这条自定义 Provider 配置，当前设置页中的相关内容不会自动恢复。",
                    "This removes the custom provider configuration. Related edits on the current settings page will not be restored automatically.",
                ))
                .font(ty.sm)
                .color(t.destructive_surface_foreground)
                .w_full()
                .min_w(0.0)
                .wrap(),
            )
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .flex_wrap()
                    .child(pill_btn(
                        "mp-provider-delete-confirm-yes",
                        &loc(s, "确认删除", "Delete provider"),
                        false,
                        true,
                        true,
                        move |s: &mut AppState, tx: &mut Tx| {
                            s.m3.confirm_delete_key = None;
                            if s.m3.mp_edit_loaded_id.as_deref()
                                == Some(id_delete.as_str())
                            {
                                s.m3.mp_edit_loaded_id = None;
                            }
                            let selected_matches = s
                                .m3
                                .mp_selected_id
                                .as_deref()
                                .is_some_and(|value| {
                                    strip_node_prefix(value.trim()) == id_delete.as_str()
                                });
                            if selected_matches {
                                s.m3.mp_selected_id = None;
                            }
                            s.m3.mp_model_form_open = false;
                            s.m3.mp_model_edit_id = None;
                            s.m3.mp_family_mode_open = false;
                            s.m3_rpc(
                                "providers.deleteCustom",
                                json!({ "providerId": id_delete.clone() }),
                            );
                            tx.instant();
                        },
                        t,
                    ))
                    .child(pill_btn(
                        "mp-provider-delete-confirm-cancel",
                        &loc(s, "取消", "Cancel"),
                        false,
                        false,
                        false,
                        move |s: &mut AppState, tx: &mut Tx| {
                            if s.m3.confirm_delete_key.as_deref()
                                == Some(tag_cancel.as_str())
                            {
                                s.m3.confirm_delete_key = None;
                            }
                            tx.instant();
                        },
                        t,
                    )),
            );
        root = root.child(confirm_panel);
    }

    // Editor form.
    let name_input = input_box(
        TextInput::new(&s.m3.mp_edit_name)
            .plain()
            .width(None)
            .height(32.0)
            .placeholder(loc(s, "供应商名称", "Provider name"))
            .text_style(ty.base)
            .on_edit(|s: &mut AppState| &mut s.m3.mp_edit_name)
            .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant())
            .build(k)
            .key("mp-provider-name-input"),
        t,
    );

    let format_open =
        s.m3.data
            .get("mpApiFormatOpen")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let current_format = normalize_api_format(&s.m3.mp_edit_api_format).to_string();
    let current_format_label = api_format_full_label(&current_format, is_zh(s));
    let format_trigger = row()
        .key("mp-api-format-trigger")
        .w_full()
        .min_h(34.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .justify_between()
        .radius(t.radius_md)
        .fill(t.input)
        .border(
            1.0,
            if format_open {
                t.border_focus
            } else {
                t.input_border
            },
        )
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(format!(
            "{}: {}",
            loc(s, "API 格式", "API format"),
            current_format_label
        ))
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.m3.data
                .insert("mpApiFormatOpen".to_string(), json!(!format_open));
            tx.instant();
        })
        .child(
            text(current_format_label)
                .font(ty.sm)
                .color(t.foreground)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(icons::icon_el(
            if format_open {
                &icons::CHEVRON_UP
            } else {
                &icons::CHEVRON_DOWN
            },
            14.0,
            t.foreground_subtle,
        ));

    let mut format_control = col()
        .key("mp-api-format-control")
        .w_full()
        .gap(4.0)
        .child(format_trigger);
    if format_open {
        let mut menu = col()
            .key("mp-api-format-menu")
            .w_full()
            .padding(4.0)
            .gap(2.0)
            .radius(8.0)
            .fill(t.popover)
            .border(1.0, t.popover_border);
        for (value, zh_title, en_title, path) in API_FORMATS {
            let selected = *value == current_format.as_str();
            let value_click = (*value).to_string();
            let title_click = if is_zh(s) {
                (*zh_title).to_string()
            } else {
                (*en_title).to_string()
            };
            let full_label = format!("{} ({})", title_click, path);
            let mut option_row = row()
                .key(format!("mp-api-format-opt-{}", value))
                .w_full()
                .min_h(34.0)
                .px(8.0)
                .py(6.0)
                .gap(8.0)
                .items_center()
                .justify_between()
                .radius(6.0)
                .fill(if selected {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .hover(t.hover)
                .press(t.selected)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("button")
                .label(full_label)
                .transition(Transition::none())
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.m3.mp_edit_api_format = value_click.clone();
                    s.m3.data
                        .insert("mpApiFormatOpen".to_string(), json!(false));
                    tx.instant();
                })
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(1.0)
                        .child(text(title_click).font(ty.sm).color(t.foreground))
                        .child(
                            text((*path).to_string())
                                .font(ty.xs)
                                .color(t.foreground_subtle)
                                .truncate(),
                        ),
                );
            if selected {
                option_row = option_row.child(icons::icon_el(&icons::CHECK, 12.0, t.foreground));
            }
            menu = menu.child(option_row);
        }
        format_control = format_control.child(menu);
    }

    let base_url_input = input_box(
        TextInput::new(&s.m3.mp_edit_base_url)
            .plain()
            .width(None)
            .height(32.0)
            .placeholder("https://api.example.com/v1")
            .text_style(ty.base)
            .on_edit(|s: &mut AppState| &mut s.m3.mp_edit_base_url)
            .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant())
            .build(k)
            .key("mp-provider-base-url-input"),
        t,
    );

    let key_reveal =
        s.m3.data
            .get("mpApiKeyReveal")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let key_placeholder = if has_key {
        "••••".to_string()
    } else {
        loc(s, "输入 API Key", "Enter API key")
    };
    let mut key_builder = TextInput::new(&s.m3.mp_edit_api_key)
        .plain()
        .width(None)
        .height(32.0)
        .placeholder(key_placeholder)
        .text_style(ty.base)
        .on_edit(|s: &mut AppState| &mut s.m3.mp_edit_api_key)
        .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant());
    if !key_reveal {
        key_builder = key_builder.secure();
    }
    let key_input = key_builder.build(k).key("mp-provider-api-key-input");
    let eye_btn = icon_btn(
        "mp-api-key-reveal",
        &icons::EYE,
        &if key_reveal {
            loc(s, "隐藏 API Key", "Hide API key")
        } else {
            loc(s, "显示 API Key", "Show API key")
        },
        move |s: &mut AppState, tx: &mut Tx| {
            s.m3.data
                .insert("mpApiKeyReveal".to_string(), json!(!key_reveal));
            tx.instant();
        },
        t,
    );
    let key_box = input_box_with_trailing(key_input, eye_btn, t);

    let mut key_field = col().key("mp-provider-key-field").w_full().gap(5.0);
    let mut key_label_row = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .flex_wrap()
        .child(
            text("API Key".to_string())
                .font(ty.sm_medium)
                .color(t.foreground_subtle),
        );
    if let Some(url) = manage_url.clone() {
        key_label_row = key_label_row.child(
            pill_btn(
                "mp-provider-get-key",
                &loc(s, "获取 API Key", "Get API key"),
                false,
                false,
                false,
                move |_s: &mut AppState, tx: &mut Tx| {
                    let _ = tx.open_url(&url);
                    tx.instant();
                },
                t,
            )
            .border(1.0, t.border),
        );
    }
    key_field = key_field.child(key_label_row).child(key_box);
    if has_key {
        key_field = key_field.child(
            row()
                .key("mp-provider-key-saved")
                .w_full()
                .items_center()
                .gap(6.0)
                .flex_wrap()
                .child(chip(masked_key, t).key("mp-provider-key-mask"))
                .child(
                    text(loc(
                        s,
                        "已保存密钥，留空保持不变。",
                        "Saved key; leave blank to keep it.",
                    ))
                    .font(ty.xs)
                    .color(t.foreground_subtle)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .wrap(),
                ),
        );
    } else {
        key_field = key_field.child(
            text(loc(
                s,
                "密钥仅写入，不会读取显示。",
                "Write-only; saved keys are never displayed.",
            ))
            .key("mp-provider-key-write-only")
            .font(ty.xs)
            .color(t.foreground_subtle)
            .w_full()
            .min_w(0.0)
            .wrap(),
        );
    }

    let mut editor_kit = k.clone();
    editor_kit.metrics.text_area = Some(TextAreaMetrics {
        style: TextStyle::new(t.text_base, 400.0).lh(20.0),
        padding: 0.0,
    });
    let headers_placeholder = if has_headers || !header_keys.is_empty() {
        loc(
            s,
            "输入新的 Key: Value 以更新请求头，留空保持已有请求头",
            "Enter new Key: Value lines to update headers; leave blank to keep existing ones",
        )
    } else {
        "Authorization: Bearer ...\nX-Custom-Header: value".to_string()
    };
    let headers_input = TextArea::new(&s.m3.mp_edit_headers)
        .plain()
        .width(None)
        .auto_grow(3, 6)
        .return_inserts_newline(true)
        .placeholder(headers_placeholder)
        .on_edit(|s: &mut AppState| &mut s.m3.mp_edit_headers)
        .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant())
        .on_key_preview(move |_s: &mut AppState, ev: &KeyEvent, _tx: &mut Tx| ev.key == Key::Escape)
        .build(&editor_kit)
        .key("mp-provider-headers-input");
    let mut headers_field = col()
        .key("mp-provider-headers-field")
        .w_full()
        .gap(5.0)
        .child(
            text(loc(s, "自定义请求头", "Custom headers"))
                .font(ty.sm_medium)
                .color(t.foreground_subtle),
        )
        .child(area_box(headers_input, t))
        .child(
            text(loc(
                s,
                "每行一个 Key: Value；请求头仅写入，留空保留已有请求头。",
                "One Key: Value per line. Headers are write-only; leave blank to keep existing headers.",
            ))
            .font(ty.xs)
            .color(t.foreground_subtle)
            .w_full()
            .min_w(0.0)
            .wrap(),
        );
    if !header_keys.is_empty() || has_headers {
        let mut chips = row()
            .key("mp-header-chips")
            .w_full()
            .gap(6.0)
            .items_center()
            .flex_wrap();
        for (index, header_key) in header_keys.iter().enumerate() {
            chips =
                chips.child(chip(header_key.clone(), t).key(format!("mp-header-key-{}", index)));
        }
        if header_keys.is_empty() {
            chips = chips.child(
                chip(loc(s, "已配置请求头", "Headers configured"), t).key("mp-header-configured"),
            );
        }
        headers_field = headers_field.child(chips);
    }

    let save_loading = s.m3_is_loading("providers.saveCustom");
    let id_save = provider_id.clone();
    let default_format = current_format.clone();
    let form_error = s.m3_error("mpProviderForm").map(ToOwned::to_owned);

    let mut form = col()
        .key("mp-provider-form")
        .w_full()
        .gap(12.0)
        .padding(16.0)
        .radius(12.0)
        .fill(t.background)
        .border(1.0, t.border)
        .child(field_box(
            "mp-provider-name-field",
            &loc(s, "名称", "Name"),
            "",
            name_input,
            t,
        ))
        .child(field_box(
            "mp-provider-format-field",
            &loc(s, "API 格式", "API format"),
            "",
            format_control,
            t,
        ))
        .child(field_box(
            "mp-provider-base-field",
            "Base URL",
            "",
            base_url_input,
            t,
        ))
        .child(key_field)
        .child(headers_field);

    if let Some(error) = form_error {
        form = form.child(error_box(&error, t).key("mp-provider-form-error"));
    }

    let mut actions = row()
        .key("mp-provider-actions")
        .w_full()
        .items_center()
        .gap(8.0)
        .flex_wrap()
        .child(pill_btn(
            "mp-provider-save",
            &loc(s, "保存", "Save"),
            false,
            true,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                if s.m3.mp_edit_loaded_id.as_deref() != Some(id_save.as_str()) {
                    hydrate_mp_edit(s, &id_save);
                }
                let name = s.m3.mp_edit_name.text.trim().to_string();
                if name.is_empty() {
                    let message = loc(s, "名称不能为空。", "Name is required.");
                    s.m3.errors.insert("mpProviderForm".to_string(), message);
                    tx.instant();
                    return;
                }
                let base_url = s.m3.mp_edit_base_url.text.trim().to_string();
                let api_format = {
                    let raw = s.m3.mp_edit_api_format.trim();
                    if raw.is_empty() {
                        default_format.clone()
                    } else {
                        normalize_api_format(raw).to_string()
                    }
                };
                let api_key = s.m3.mp_edit_api_key.text.trim().to_string();
                let headers_input = s.m3.mp_edit_headers.text.clone();
                let headers = match parse_header_lines(&headers_input) {
                    Ok(value) => value,
                    Err(()) => {
                        let message = loc(
                            s,
                            "请求头格式应为每行 Key: Value。",
                            "Headers must be one Key: Value per line.",
                        );
                        s.m3.errors.insert("mpProviderForm".to_string(), message);
                        tx.instant();
                        return;
                    }
                };
                let mut params = json!({
                    "id": id_save.clone(),
                    "label": name,
                    "baseUrl": base_url,
                    "apiFormat": api_format,
                });
                if !api_key.is_empty() {
                    params["apiKey"] = json!(api_key);
                }
                if let Some(headers) = headers {
                    params["headers"] = headers;
                }
                s.m3.errors.remove("mpProviderForm");
                s.m3_rpc("providers.saveCustom", params);
                tx.instant();
            },
            t,
        ));
    if save_loading {
        actions = actions.child(
            row()
                .key("mp-provider-saving")
                .items_center()
                .gap(6.0)
                .child(
                    Loader::new()
                        .size(14.0)
                        .color(t.foreground_subtle)
                        .period(1.0)
                        .essential(true)
                        .build(k),
                )
                .child(
                    text(loc(s, "保存中…", "Saving…"))
                        .font(ty.xs)
                        .color(t.foreground_subtle),
                ),
        );
    }
    actions = actions.child(el().grow(1.0));
    let tag_delete = delete_tag.clone();
    actions = actions.child(pill_btn(
        "mp-provider-delete",
        &loc(s, "删除", "Delete"),
        false,
        false,
        true,
        move |s: &mut AppState, tx: &mut Tx| {
            s.m3.confirm_delete_key = Some(tag_delete.clone());
            tx.instant();
        },
        t,
    ));
    form = form.child(actions);

    root = root.child(form);
    root = root.child(models_section(s, t, k, &provider_id, provider, enabled));
    root
}

// ── Models section & model form ─────────────────────────────────────────────

fn models_section(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    provider_id: &str,
    provider: &Value,
    enabled: bool,
) -> El {
    let ty = t.typography();
    let models = provider
        .get("models")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let add_btn = primary_icon_btn(
        "mp-model-add",
        &icons::PLUS,
        &loc(s, "添加模型", "Add model"),
        move |s: &mut AppState, _tx: &mut Tx| {
            open_model_add(s);
        },
        t,
    );

    let mut root = col().key("mp-models-section").w_full().gap(10.0).child(
        row()
            .key("mp-models-header")
            .w_full()
            .items_center()
            .gap(8.0)
            .flex_wrap()
            .child(
                text(loc(s, "模型列表", "Model list"))
                    .font(ty.base_medium)
                    .color(t.foreground)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .child(add_btn),
    );

    if s.m3.mp_model_form_open {
        root = root.child(model_form(s, t, k, provider_id));
    }

    if models.is_empty() {
        root = root.child(
            empty_box(
                &loc(s, "暂无模型", "No models"),
                &loc(
                    s,
                    "当前没有配置模型，添加模型后可在聊天中使用。",
                    "No models are configured. Add a model to use it in chat.",
                ),
                t,
            )
            .key("mp-models-empty"),
        );
    } else {
        for (index, model) in models.iter().enumerate() {
            let model_id = vstr(model, "id").trim().to_string();
            let model_name = vstr(model, "name").trim().to_string();
            let is_custom_model = model
                .get("isCustom")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let context_raw = scalar_text(model.get("contextWindow"));
            let context_raw = context_raw.trim().to_string();

            let mut info = row().w_full().items_center().gap(6.0).flex_wrap().child(
                text(if model_id.is_empty() {
                    "(model)".to_string()
                } else {
                    model_id.clone()
                })
                .font(ty.mono_sm)
                .color(t.foreground)
                .truncate(),
            );
            if !context_raw.is_empty() {
                info = info.child(
                    chip(
                        format!(
                            "{} {}",
                            loc(s, "上下文", "Context"),
                            compact_context(&context_raw)
                        ),
                        t,
                    )
                    .key(format!("mp-model-context-{}-{}", provider_id, index))
                    .help(format!(
                        "{}: {}",
                        loc(s, "上下文窗口", "Context window"),
                        context_raw
                    )),
                );
            }
            if vbool(model, "vision", false) {
                info = info.child(
                    chip(loc(s, "视觉", "Vision"), t)
                        .key(format!("mp-model-vision-badge-{}-{}", provider_id, index)),
                );
            }
            if vbool(model, "reasoning", false) {
                info = info.child(chip(loc(s, "推理", "Reasoning"), t).key(format!(
                    "mp-model-reasoning-badge-{}-{}",
                    provider_id, index
                )));
            }
            if vbool(model, "tools", false) {
                info = info.child(
                    chip(loc(s, "工具", "Tools"), t)
                        .key(format!("mp-model-tools-badge-{}-{}", provider_id, index)),
                );
            }

            let mut left = col().grow(1.0).shrink().min_w(180.0).gap(3.0).child(info);
            if !model_name.is_empty() && model_name != model_id {
                left = left.child(
                    text(model_name)
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .truncate(),
                );
            }

            let pid_test = provider_id.to_string();
            let mid_test = model_id.clone();
            let test_btn = small_btn(
                &format!("mp-model-test-{}-{}", provider_id, index),
                &loc(s, "测试连通性", "Test connectivity"),
                enabled && !model_id.trim().is_empty(),
                false,
                move |s: &mut AppState, _tx: &mut Tx| {
                    s.m3_rpc(
                        "providers.test",
                        json!({
                            "providerId": pid_test.clone(),
                            "modelId": mid_test.clone(),
                        }),
                    );
                },
                t,
            );

            let model_edit = model.clone();
            let edit_btn = small_btn(
                &format!("mp-model-edit-{}-{}", provider_id, index),
                &loc(s, "编辑", "Edit"),
                true,
                false,
                move |s: &mut AppState, _tx: &mut Tx| {
                    open_model_edit(s, &model_edit);
                },
                t,
            );

            let mut actions = row()
                .items_center()
                .gap(6.0)
                .flex_wrap()
                .child(test_btn)
                .child(edit_btn);

            if is_custom_model {
                let pid_delete = provider_id.to_string();
                let mid_delete = model_id.clone();
                actions = actions.child(small_btn(
                    &format!("mp-model-delete-{}-{}", provider_id, index),
                    &loc(s, "删除", "Delete"),
                    !model_id.trim().is_empty(),
                    true,
                    move |s: &mut AppState, _tx: &mut Tx| {
                        s.m3_rpc(
                            "providers.deleteModel",
                            json!({
                                "providerId": pid_delete.clone(),
                                "modelId": mid_delete.clone(),
                            }),
                        );
                    },
                    t,
                ));
            }

            root = root.child(
                row()
                    .key(format!(
                        "mp-model-row-{}-{}-{}",
                        provider_id, index, model_id
                    ))
                    .w_full()
                    .items_center()
                    .gap(10.0)
                    .flex_wrap()
                    .padding(10.0)
                    .radius(10.0)
                    .fill(t.background)
                    .border(1.0, t.border)
                    .child(left)
                    .child(actions),
            );
        }
    }

    if s.m3_is_loading("providers.test") || s.m3_is_loading("providerTest") {
        root = root.child(
            row()
                .key("mp-test-result-loading")
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    Loader::new()
                        .size(14.0)
                        .color(t.foreground_subtle)
                        .period(1.0)
                        .essential(true)
                        .build(k),
                )
                .child(
                    text(loc(s, "正在测试连通性…", "Testing connectivity…"))
                        .font(ty.xs)
                        .color(t.foreground_subtle),
                ),
        );
    }

    if let Some(error) = s
        .m3_error("providerTest")
        .or_else(|| s.m3_error("providers.test"))
    {
        root = root.child(error_box(error, t).key("mp-test-result-error"));
    } else if let Some(result) = s.m3_get("providerTest") {
        let result_provider = vstr(result, "providerId");
        let relevant = result_provider.is_empty() || result_provider == provider_id;
        if relevant {
            let ok = result
                .get("ok")
                .and_then(Value::as_bool)
                .or_else(|| result.get("success").and_then(Value::as_bool))
                .unwrap_or(false);
            let latency = result
                .get("latencyMs")
                .and_then(Value::as_f64)
                .or_else(|| result.get("latency_ms").and_then(Value::as_f64));
            let message = {
                let raw = vstr(result, "message").trim().to_string();
                if !raw.is_empty() {
                    raw
                } else if let Some(error) = result.get("error") {
                    let nested = error.get("message").and_then(Value::as_str).unwrap_or("");
                    if !nested.trim().is_empty() {
                        nested.trim().to_string()
                    } else {
                        error.as_str().unwrap_or("").trim().to_string()
                    }
                } else {
                    String::new()
                }
            };
            let model_id = vstr(result, "modelId").trim().to_string();
            if ok {
                let mut success = row()
                    .key("mp-test-result-success")
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .flex_wrap()
                    .padding(10.0)
                    .radius(8.0)
                    .fill(t.success_surface)
                    .border(1.0, t.success)
                    .child(icons::icon_el(
                        &icons::CHECK,
                        14.0,
                        t.success_surface_foreground,
                    ))
                    .child(
                        text(loc(s, "连接成功", "Connected"))
                            .font(ty.sm_medium)
                            .color(t.success_surface_foreground),
                    );
                if !model_id.is_empty() {
                    success = success.child(
                        text(model_id)
                            .font(ty.xs)
                            .color(t.success_surface_foreground),
                    );
                }
                if let Some(latency) = latency {
                    success = success.child(
                        text(format!("{latency:.0} ms"))
                            .font(ty.xs)
                            .color(t.success_surface_foreground),
                    );
                }
                if !message.is_empty() {
                    success = success.child(
                        text(message)
                            .font(ty.xs)
                            .color(t.success_surface_foreground)
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .wrap(),
                    );
                }
                root = root.child(success);
            } else {
                let reason = if message.is_empty() {
                    loc(s, "连接失败", "Connection failed")
                } else if is_zh(s) {
                    format!("连接失败：{}", message)
                } else {
                    format!("Connection failed: {}", message)
                };
                root = root.child(error_box(&reason, t).key("mp-test-result-failure"));
            }
        }
    }

    root
}

fn model_form(s: &AppState, t: &ZCodeTokens, k: &Kit, provider_id: &str) -> El {
    let ty = t.typography();
    let editing = s.m3.mp_model_edit_id.clone();
    let title = if editing.is_some() {
        loc(s, "编辑模型配置", "Edit model settings")
    } else {
        loc(s, "添加模型", "Add model")
    };

    let id_input = input_box(
        TextInput::new(&s.m3.mp_model_id)
            .plain()
            .width(None)
            .height(32.0)
            .placeholder(loc(s, "模型 ID", "Model ID"))
            .text_style(ty.base)
            .on_edit(|s: &mut AppState| &mut s.m3.mp_model_id)
            .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant())
            .build(k)
            .key("mp-model-id-input"),
        t,
    );
    let name_input = input_box(
        TextInput::new(&s.m3.mp_model_name)
            .plain()
            .width(None)
            .height(32.0)
            .placeholder(loc(s, "显示名称（可选）", "Display name (optional)"))
            .text_style(ty.base)
            .on_edit(|s: &mut AppState| &mut s.m3.mp_model_name)
            .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant())
            .build(k)
            .key("mp-model-name-input"),
        t,
    );
    let context_input = input_box(
        TextInput::new(&s.m3.mp_model_context)
            .plain()
            .width(None)
            .height(32.0)
            .placeholder("131072")
            .text_style(ty.base)
            .on_edit(|s: &mut AppState| &mut s.m3.mp_model_context)
            .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant())
            .build(k)
            .key("mp-model-context-input"),
        t,
    );
    let max_out_input = input_box(
        TextInput::new(&s.m3.mp_model_max_out)
            .plain()
            .width(None)
            .height(32.0)
            .placeholder("8192")
            .text_style(ty.base)
            .on_edit(|s: &mut AppState| &mut s.m3.mp_model_max_out)
            .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant())
            .build(k)
            .key("mp-model-max-out-input"),
        t,
    );

    let vision_toggle = toggle_btn(
        "mp-model-vision-toggle",
        s.m3.mp_model_vision,
        |s: &mut AppState, _tx: &mut Tx| {
            s.m3.mp_model_vision = !s.m3.mp_model_vision;
        },
        t,
    );
    let reasoning_toggle = toggle_btn(
        "mp-model-reasoning-toggle",
        s.m3.mp_model_reasoning,
        |s: &mut AppState, _tx: &mut Tx| {
            s.m3.mp_model_reasoning = !s.m3.mp_model_reasoning;
        },
        t,
    );
    let tools_toggle = toggle_btn(
        "mp-model-tools-toggle",
        s.m3.mp_model_tools,
        |s: &mut AppState, _tx: &mut Tx| {
            s.m3.mp_model_tools = !s.m3.mp_model_tools;
        },
        t,
    );

    let toggle_row = row()
        .key("mp-model-toggles")
        .w_full()
        .gap(14.0)
        .items_center()
        .flex_wrap()
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(
                    text(loc(s, "视觉", "Vision"))
                        .font(ty.sm)
                        .color(t.foreground),
                )
                .child(vision_toggle),
        )
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(
                    text(loc(s, "推理", "Reasoning"))
                        .font(ty.sm)
                        .color(t.foreground),
                )
                .child(reasoning_toggle),
        )
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(
                    text(loc(s, "工具调用", "Tools"))
                        .font(ty.sm)
                        .color(t.foreground),
                )
                .child(tools_toggle),
        );

    let error = s.m3_error("mpModelForm").map(ToOwned::to_owned);
    let pid_save = provider_id.to_string();

    let mut form = col()
        .key("mp-model-form")
        .w_full()
        .gap(10.0)
        .padding(14.0)
        .radius(10.0)
        .fill(t.card)
        .border(1.0, t.border)
        .child(text(title).font(ty.base_medium).color(t.foreground))
        .child(field_box(
            "mp-model-id-field",
            &loc(s, "模型 ID", "Model ID"),
            "",
            id_input,
            t,
        ))
        .child(field_box(
            "mp-model-name-field",
            &loc(s, "名称", "Name"),
            "",
            name_input,
            t,
        ))
        .child(
            row()
                .w_full()
                .gap(10.0)
                .flex_wrap()
                .child(col().grow(1.0).min_w(180.0).child(field_box(
                    "mp-model-context-field",
                    &loc(s, "上下文窗口", "Context window"),
                    "",
                    context_input,
                    t,
                )))
                .child(col().grow(1.0).min_w(180.0).child(field_box(
                    "mp-model-max-out-field",
                    &loc(s, "最大输出 Token", "Max output tokens"),
                    "",
                    max_out_input,
                    t,
                ))),
        )
        .child(toggle_row);

    if let Some(error) = error {
        form = form.child(error_box(&error, t).key("mp-model-form-error"));
    }

    form = form.child(
        row()
            .key("mp-model-form-actions")
            .w_full()
            .items_center()
            .gap(8.0)
            .flex_wrap()
            .child(pill_btn(
                "mp-model-save",
                &loc(s, "保存", "Save"),
                false,
                true,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    let model_id = s.m3.mp_model_id.text.trim().to_string();
                    if model_id.is_empty() {
                        let message = loc(s, "模型 ID 不能为空。", "Model ID is required.");
                        s.m3.errors.insert("mpModelForm".to_string(), message);
                        tx.instant();
                        return;
                    }
                    let context = match parse_positive_u64(&s.m3.mp_model_context.text) {
                        Ok(value) => value,
                        Err(()) => {
                            let message = loc(
                                s,
                                "上下文窗口必须是正整数。",
                                "Context window must be a positive integer.",
                            );
                            s.m3.errors.insert("mpModelForm".to_string(), message);
                            tx.instant();
                            return;
                        }
                    };
                    let max_out = match parse_positive_u64(&s.m3.mp_model_max_out.text) {
                        Ok(value) => value,
                        Err(()) => {
                            let message = loc(
                                s,
                                "最大输出 Token 必须是正整数。",
                                "Max output tokens must be a positive integer.",
                            );
                            s.m3.errors.insert("mpModelForm".to_string(), message);
                            tx.instant();
                            return;
                        }
                    };
                    let name = s.m3.mp_model_name.text.trim().to_string();
                    let vision = s.m3.mp_model_vision;
                    let reasoning = s.m3.mp_model_reasoning;
                    let tools = s.m3.mp_model_tools;
                    let mut model = serde_json::Map::new();
                    model.insert("id".to_string(), json!(model_id));
                    if !name.is_empty() {
                        model.insert("name".to_string(), json!(name));
                    }
                    if let Some(value) = context {
                        model.insert("contextWindow".to_string(), json!(value));
                    }
                    if let Some(value) = max_out {
                        model.insert("maxOutputTokens".to_string(), json!(value));
                    }
                    model.insert("vision".to_string(), json!(vision));
                    model.insert("reasoning".to_string(), json!(reasoning));
                    model.insert("tools".to_string(), json!(tools));
                    let model_value = Value::Object(model);
                    let original = s.m3.mp_model_edit_id.clone();
                    let params = match original {
                        Some(model_id) => json!({
                            "providerId": pid_save.clone(),
                            "modelId": model_id,
                            "model": model_value,
                        }),
                        None => json!({
                            "providerId": pid_save.clone(),
                            "model": model_value,
                        }),
                    };
                    let method = if s.m3.mp_model_edit_id.is_some() {
                        "providers.updateModel"
                    } else {
                        "providers.addModel"
                    };
                    s.m3.errors.remove("mpModelForm");
                    s.m3_rpc(method, params);
                    tx.instant();
                },
                t,
            ))
            .child(pill_btn(
                "mp-model-cancel",
                &loc(s, "取消", "Cancel"),
                false,
                false,
                false,
                |s: &mut AppState, tx: &mut Tx| {
                    s.m3.mp_model_form_open = false;
                    s.m3.mp_model_edit_id = None;
                    s.m3.errors.remove("mpModelForm");
                    tx.instant();
                },
                t,
            )),
    );

    form
}
