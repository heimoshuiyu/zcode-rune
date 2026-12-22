//! Settings › Agent capabilities: Personalization, Agent behavior, Memory,
//! Subagents, Plugins, MCP, Skills, Commands and Hooks.

use super::*;
use crate::icons;
use crate::m3_state::*;
use crate::state::*;
use crate::theme::ZCodeTokens;

use rune::{Color, Cursor, El, Icon, Key, KeyEvent, TextEdit, TextStyle, Tx, col, row, text};
use rune_kit::{Kit, TextArea, TextAreaMetrics, TextInput};
use serde_json::{Value, json};

pub fn view(section: SettingsSection, s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    match section {
        SettingsSection::Personalization => personalization_view(s, t, k),
        SettingsSection::AgentBehavior => agent_behavior_view(s, t, k),
        SettingsSection::Memory => memory_view(s, t, k),
        SettingsSection::Subagents => subagents_view(s, t, k),
        SettingsSection::Plugin => plugin_view(s, t, k),
        SettingsSection::Mcp => mcp_view(s, t, k),
        SettingsSection::Skill => skill_view(s, t, k),
        SettingsSection::Commands => commands_view(s, t, k),
        SettingsSection::Hooks => hooks_view(s, t, k),
        _ => empty_box(
            &loc(s, "此分组暂不包含该设置", "No settings in this group"),
            "",
            t,
        ),
    }
}

// ── Shared local helpers ─────────────────────────────────────────────────────

fn clear_edit(edit: &mut TextEdit) {
    edit.text.clear();
    edit.set_caret(0);
}

fn set_edit(edit: &mut TextEdit, value: String) {
    edit.text = value;
    edit.set_caret(edit.text.len());
}

fn loading_any(s: &AppState, keys: &[&str]) -> bool {
    keys.iter().any(|key| s.m3_is_loading(key))
}

fn error_any(s: &AppState, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| s.m3_error(key).map(str::to_string))
}

fn active_workspace(s: &AppState) -> Option<String> {
    s.active_session_id
        .as_deref()
        .and_then(|sid| s.session_workspace(sid))
}

fn workspace_params(s: &AppState) -> Value {
    match active_workspace(s) {
        Some(ws) => json!({ "workspacePath": ws }),
        None => json!({}),
    }
}

fn vstr<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn vbool(value: &Value, key: &str, default: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn vstr_vec(value: &Value, key: &str) -> Vec<String> {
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

fn field_arr<'a>(value: Option<&'a Value>, field: &str) -> &'a [Value] {
    value
        .and_then(|v| v.get(field))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn matches_query(query: &str, parts: &[&str]) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    parts.iter().any(|part| part.to_lowercase().contains(&q))
}

fn input_box(control: El, t: &ZCodeTokens) -> El {
    row()
        .w_full()
        .min_h(34.0)
        .px(8.0)
        .items_center()
        .radius(t.radius_md)
        .fill(t.input)
        .border(1.0, t.input_border)
        .child(control)
}

fn area_box(control: El, t: &ZCodeTokens) -> El {
    col()
        .w_full()
        .fill(t.input)
        .border(1.0, t.input_border)
        .radius(t.radius_md)
        .px(8.0)
        .py(6.0)
        .child(control)
}

fn field_box(label: String, control: El, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    col()
        .w_full()
        .gap(4.0)
        .child(text(label).font(ty.sm_medium).color(t.foreground_subtle))
        .child(control)
}

fn base_input(
    edit: &TextEdit,
    placeholder: String,
    on_edit: impl for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + 'static,
    t: &ZCodeTokens,
) -> TextInput {
    let ty = t.typography();
    TextInput::new(edit)
        .plain()
        .width(None)
        .height(32.0)
        .placeholder(placeholder)
        .text_style(ty.base)
        .on_edit(on_edit)
}

fn escape_input(
    input: TextInput,
    on_escape: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> TextInput {
    input.on_key_preview(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
        if ev.key == Key::Escape {
            on_escape(s, tx);
            true
        } else {
            false
        }
    })
}

fn area_input(
    edit: &TextEdit,
    placeholder: String,
    min_rows: usize,
    max_rows: usize,
    on_edit: impl for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + 'static,
    on_change: impl Fn(&mut AppState, &mut Tx) + 'static,
    on_escape: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let mut editor_kit = k.clone();
    editor_kit.metrics.text_area = Some(TextAreaMetrics {
        style: TextStyle::new(t.text_base, 400.0).lh(20.0),
        padding: 0.0,
    });
    TextArea::new(edit)
        .plain()
        .width(None)
        .auto_grow(min_rows, max_rows)
        .return_inserts_newline(true)
        .placeholder(placeholder)
        .on_edit(on_edit)
        .on_change(move |s: &mut AppState, tx: &mut Tx| {
            on_change(s, tx);
            tx.instant();
        })
        .on_key_preview(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                on_escape(s, tx);
                true
            } else {
                false
            }
        })
        .build(&editor_kit)
}

fn patch_official(s: &mut AppState, key: &str, value: Value) {
    if !s.official_settings.is_object() {
        s.official_settings = json!({});
    }
    if let Some(obj) = s.official_settings.as_object_mut() {
        obj.insert(key.to_string(), value.clone());
    }
    let mut patch = serde_json::Map::new();
    patch.insert(key.to_string(), value);
    s.patch_shared_settings(Value::Object(patch));
}

fn official_toggle(s: &AppState, key: &str, default: bool, ui_key: &str, t: &ZCodeTokens) -> El {
    let current = s.official_bool(key, default);
    let key_owned = key.to_string();
    toggle_btn(
        ui_key,
        current,
        move |s: &mut AppState, tx: &mut Tx| {
            let next = !s.official_bool(&key_owned, default);
            patch_official(s, &key_owned, Value::Bool(next));
            tx.instant();
        },
        t,
    )
}

fn official_pills(
    s: &AppState,
    key: &str,
    current: &str,
    options: &[(&str, &str, &str)],
    ui_prefix: &str,
    t: &ZCodeTokens,
) -> El {
    let mut control = row().items_center().gap(6.0).flex_wrap();
    for (value, zh, en) in options {
        let label = loc(s, zh, en);
        let active = current == *value;
        let key_owned = key.to_string();
        let val_owned = value.to_string();
        control = control.child(pill_btn(
            &format!("{ui_prefix}-{}", value),
            &label,
            active,
            active,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                patch_official(s, &key_owned, Value::String(val_owned.clone()));
                tx.instant();
            },
            t,
        ));
    }
    control
}

fn cancel_button(
    key: &str,
    label: &str,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    pill_btn(key, label, false, false, false, on_press, t)
}

fn save_button(
    key: &str,
    label: &str,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    pill_btn(key, label, false, true, false, on_press, t)
}

fn confirm_action_button(
    s: &AppState,
    key: &str,
    tag: &str,
    label_zh: &str,
    label_en: &str,
    confirm_zh: &str,
    confirm_en: &str,
    on_confirm: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let armed = s.m3.confirm_delete_key.as_deref() == Some(tag);
    let label = if armed {
        loc(s, confirm_zh, confirm_en)
    } else {
        loc(s, label_zh, label_en)
    };
    let tag_owned = tag.to_string();
    pill_btn(
        key,
        &label,
        armed,
        false,
        true,
        move |s: &mut AppState, tx: &mut Tx| {
            if s.m3.confirm_delete_key.as_deref() == Some(tag_owned.as_str()) {
                s.m3.confirm_delete_key = None;
                on_confirm(s, tx);
            } else {
                s.m3.confirm_delete_key = Some(tag_owned.clone());
            }
            tx.instant();
        },
        t,
    )
}

macro_rules! search_field {
    ($s:ident, $field:ident, $row_key:expr, $placeholder:expr, $k:ident, $t:ident) => {{
        let ty = $t.typography();
        let input = TextInput::new(&$s.m3.$field)
            .plain()
            .width(None)
            .height(32.0)
            .placeholder($placeholder)
            .text_style(ty.base)
            .on_edit(|s: &mut AppState| &mut s.m3.$field)
            .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant())
            .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
                if ev.key == Key::Escape {
                    clear_edit(&mut s.m3.$field);
                    tx.instant();
                    true
                } else {
                    false
                }
            })
            .build($k)
            .key(concat!($row_key, "-input"));
        row()
            .key($row_key)
            .w_full()
            .h(36.0)
            .items_center()
            .gap(6.0)
            .px(10.0)
            .radius($t.radius_md)
            .fill($t.input)
            .border(1.0, $t.input_border)
            .child(icons::icon_el(&icons::SEARCH, 14.0, $t.foreground_subtle))
            .child(
                row()
                    .key(concat!($row_key, "-input-container"))
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .items_center()
                    .clip_x()
                    .child(input),
            )
    }};
}

// ── External Agent Import + shared Wave 28a helpers ──────────────────────────

fn outline_btn(
    key: &str,
    label: String,
    icon: Option<&'static Icon>,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let mut button = row()
        .key(key.to_string())
        .h(32.0)
        .px(10.0)
        .gap(6.0)
        .shrink_by(0.0)
        .items_center()
        .justify_center()
        .radius(8.0)
        .fill(Color::TRANSPARENT)
        .border(1.0, t.border)
        .hover(if enabled { t.hover } else { Color::TRANSPARENT })
        .press(if enabled {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .focusable(enabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.clone())
        .opacity(if enabled { 1.0 } else { 0.45 })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
        });
    if let Some(icon) = icon {
        button = button.child(icons::icon_el(icon, 14.0, t.foreground_subtle));
    }
    button.child(text(label).font(ty.sm_medium).color(t.foreground))
}

fn checkbox_box(checked: bool, t: &ZCodeTokens) -> El {
    let mut box_el = row()
        .size(16.0, 16.0)
        .shrink_by(0.0)
        .radius(4.0)
        .items_center()
        .justify_center()
        .border(1.0, if checked { t.brand } else { t.border })
        .fill(if checked { t.brand } else { Color::TRANSPARENT });
    if checked {
        box_el = box_el.child(
            icons::icon_el(&icons::CHECK, 11.0, t.primary_foreground).key("import-check-mark"),
        );
    }
    box_el
}

fn open_import_modal(s: &mut AppState, tx: &mut Tx, kind: &str) {
    s.m3.import_modal_open = true;
    s.m3.import_selected_ids.clear();
    s.m3.data.remove("mcpMoreOpen");
    s.m3.data.insert("importModalKind".to_string(), json!(kind));
    s.m3.data.remove("importModalError");
    s.m3_rpc("settingsSync.detect", workspace_params(s));
    tx.instant();
}

fn close_import_modal(s: &mut AppState, tx: &mut Tx) {
    s.m3.import_modal_open = false;
    s.m3.import_selected_ids.clear();
    tx.instant();
}

fn import_modal_title(s: &AppState, kind: &str) -> String {
    match kind {
        "mcp" => loc(
            s,
            "导入外部 Agent MCP 服务器",
            "Import external agent MCP servers",
        ),
        "skill" => loc(s, "导入外部 Agent 技能", "Import external agent skills"),
        "command" => loc(s, "导入外部 Agent 命令", "Import external agent commands"),
        "hook" => loc(s, "导入外部 Agent Hooks", "Import external agent hooks"),
        "agents" => loc(s, "从外部 Agent 导入", "Import from external agents"),
        _ => loc(s, "从外部 Agent 导入", "Import from external agents"),
    }
}

fn import_modal_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> Option<El> {
    if !s.m3.import_modal_open {
        return None;
    }
    let ty = t.typography();
    let kind =
        s.m3.data
            .get("importModalKind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
    let keys = ["settingsSync.detect", "settingsSyncDetect"];
    let loading = loading_any(s, &keys);
    let error = error_any(s, &keys).or_else(|| {
        s.m3.data
            .get("importModalError")
            .and_then(Value::as_str)
            .map(str::to_string)
    });
    let detect = s
        .m3_get("settingsSyncDetect")
        .or_else(|| s.m3_get("settingsSync.detect"));
    let available = detect
        .map(|value| vbool(value, "available", true))
        .unwrap_or(true);
    let candidates: Vec<Value> = detect
        .and_then(|value| value.get("candidates"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|item| kind.is_empty() || vstr(item, "kind") == kind.as_str())
        .collect();
    let mut body = col()
        .key("settings-import-modal")
        .w_full()
        .gap(10.0)
        .padding(14.0)
        .radius(12.0)
        .fill(t.card)
        .border(1.0, t.border);
    body = body.child(
        row()
            .key("settings-import-header")
            .w_full()
            .items_center()
            .gap(8.0)
            .child(
                text(import_modal_title(s, &kind))
                    .font(ty.base_medium)
                    .color(t.foreground)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(icon_btn(
                "settings-import-rescan",
                &icons::REFRESH_CW,
                &loc(s, "重新扫描", "Rescan"),
                |s: &mut AppState, tx: &mut Tx| {
                    s.m3.import_selected_ids.clear();
                    s.m3_rpc("settingsSync.detect", workspace_params(s));
                    tx.instant();
                },
                t,
            ))
            .child(icon_btn(
                "settings-import-close",
                &icons::X,
                &loc(s, "关闭", "Close"),
                |s: &mut AppState, tx: &mut Tx| close_import_modal(s, tx),
                t,
            )),
    );
    if let Some(err) = error {
        body = body.child(error_box(&err, t).key("settings-import-error"));
    } else if !available && detect.is_some() {
        body = body.child(
            text(loc(
                s,
                "外部 Agent 设置同步不可用。",
                "External agent settings sync is unavailable.",
            ))
            .key("settings-import-unavailable")
            .font(ty.sm)
            .color(t.foreground_subtle)
            .wrap(),
        );
    } else if loading && detect.is_none() {
        body = body.child(
            loading_box(
                &loc(
                    s,
                    "正在扫描外部 Agent 配置...",
                    "Scanning external agent configuration...",
                ),
                t,
                k,
            )
            .key("settings-import-loading"),
        );
    } else if candidates.is_empty() {
        body = body.child(
            text(loc(s, "未发现可导入的配置。", "No importable items found."))
                .key("settings-import-empty")
                .font(ty.sm)
                .color(t.foreground_subtle)
                .wrap(),
        );
    } else {
        let mut list = col().key("settings-import-list").w_full().gap(6.0);
        for (index, item) in candidates.iter().enumerate() {
            let id = vstr(item, "id").to_string();
            let name = if vstr(item, "name").trim().is_empty() {
                id.clone()
            } else {
                vstr(item, "name").to_string()
            };
            let source = vstr(item, "source").to_string();
            let description = vstr(item, "description").to_string();
            let already_exists = vbool(item, "alreadyExists", false);
            let selected = s.m3.import_selected_ids.contains(id.as_str());
            let id_toggle = id.clone();
            let mut candidate = row()
                .key(format!("settings-import-candidate-{index}-{id}"))
                .w_full()
                .items_center()
                .gap(8.0)
                .px(8.0)
                .py(6.0)
                .radius(8.0)
                .fill(if selected { t.selected } else { t.background })
                .hover(t.hover)
                .press(t.selected)
                .cursor(if already_exists {
                    Cursor::Default
                } else {
                    Cursor::Pointer
                })
                .focusable(!already_exists)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("checkbox")
                .label(format!("{} {}", name, source))
                .opacity(if already_exists { 0.55 } else { 1.0 })
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    if already_exists {
                        return;
                    }
                    if !s.m3.import_selected_ids.remove(id_toggle.as_str()) {
                        s.m3.import_selected_ids.insert(id_toggle.clone());
                    }
                    tx.instant();
                })
                .child(checkbox_box(selected, t))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(name)
                                .font(ty.sm_medium)
                                .color(t.foreground)
                                .truncate()
                                .min_w(0.0),
                        )
                        .child(
                            text(if description.is_empty() {
                                source.clone()
                            } else if source.is_empty() {
                                description
                            } else {
                                format!("{source} · {description}")
                            })
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .truncate()
                            .min_w(0.0),
                        ),
                );
            if already_exists {
                candidate = candidate.child(
                    badge(&loc(s, "已存在", "Already exists"), BadgeTone::Warning, t)
                        .key(format!("settings-import-badge-{index}")),
                );
            } else if !source.is_empty() {
                candidate = candidate.child(
                    badge(&source, BadgeTone::Neutral, t)
                        .key(format!("settings-import-badge-{index}")),
                );
            }
            list = list.child(candidate);
        }
        body = body.child(list);
    }
    let selected_ids: Vec<String> = candidates
        .iter()
        .filter(|item| !vbool(item, "alreadyExists", false))
        .filter(|item| s.m3.import_selected_ids.contains(vstr(item, "id")))
        .map(|item| vstr(item, "id").to_string())
        .collect();
    let can_confirm = !selected_ids.is_empty();
    let confirm_label = if selected_ids.is_empty() {
        loc(s, "导入", "Import")
    } else {
        format!("{} ({})", loc(s, "导入", "Import"), selected_ids.len())
    };
    let kind_refresh = kind.clone();
    let mut confirm = save_button(
        "settings-import-confirm",
        &confirm_label,
        move |s: &mut AppState, tx: &mut Tx| {
            if selected_ids.is_empty() {
                return;
            }
            let mut params = workspace_params(s);
            params["ids"] = json!(selected_ids);
            s.m3_rpc("settingsSync.importSelected", params);
            match kind_refresh.as_str() {
                "mcp" => s.m3_rpc("mcp.list", workspace_params(s)),
                "skill" => s.m3_rpc("skills.list", workspace_params(s)),
                "command" => {
                    let mut list_params = workspace_params(s);
                    list_params["includeDisabled"] = json!(true);
                    s.m3_rpc("commands.list", list_params);
                }
                "hook" => s.m3_rpc("hooks.list", workspace_params(s)),
                _ => {}
            }
            s.m3.import_modal_open = false;
            s.m3.import_selected_ids.clear();
            tx.instant();
        },
        t,
    );
    if !can_confirm {
        confirm = confirm.opacity(0.45);
    }
    body = body.child(
        row()
            .key("settings-import-actions")
            .w_full()
            .items_center()
            .justify_between()
            .gap(8.0)
            .child(
                text(loc(
                    s,
                    "仅导入选中的条目，不覆盖已有配置。",
                    "Only selected items are imported; existing entries are not overwritten.",
                ))
                .font(ty.xs)
                .color(t.foreground_subtle)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
            )
            .child(
                row()
                    .items_center()
                    .gap(6.0)
                    .child(cancel_button(
                        "settings-import-cancel",
                        &loc(s, "取消", "Cancel"),
                        |s: &mut AppState, tx: &mut Tx| close_import_modal(s, tx),
                        t,
                    ))
                    .child(confirm),
            ),
    );
    Some(body)
}

fn mcp_search_query(s: &AppState) -> String {
    s.m3_get("mcpSearch")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_lowercase()
}

fn mcp_search_box(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let query = s
        .m3_get("mcpSearch")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let placeholder = loc(s, "搜索 MCP 服务器...", "Search MCP servers...");
    let label = if query.is_empty() {
        placeholder.clone()
    } else {
        query.clone()
    };
    let mut box_el = row()
        .key("settings-mcp-search")
        .w(300.0)
        .h(32.0)
        .min_w(0.0)
        .items_center()
        .gap(6.0)
        .px(10.0)
        .radius(9999.0)
        .fill(t.input)
        .border(1.0, t.input_border)
        .child(icons::icon_el(&icons::SEARCH, 13.0, t.foreground_subtle))
        .child(
            row()
                .key("settings-mcp-search-input")
                .grow(1.0)
                .min_w(0.0)
                .h(28.0)
                .items_center()
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("textbox")
                .label(label.clone())
                .on_press(|_s: &mut AppState, tx: &mut Tx| {
                    tx.focus("settings-mcp-search-input", false);
                    tx.instant();
                })
                .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
                    let mut value = s
                        .m3_get("mcpSearch")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    match &ev.key {
                        Key::Text(text) => {
                            for ch in text.chars() {
                                if !ch.is_control() {
                                    value.push(ch);
                                }
                            }
                        }
                        Key::Backspace => {
                            value.pop();
                        }
                        Key::Escape => value.clear(),
                        _ => return false,
                    }
                    s.m3.data.insert("mcpSearch".to_string(), json!(value));
                    tx.instant();
                    true
                })
                .child(
                    text(label)
                        .font(ty.sm)
                        .color(if query.is_empty() {
                            t.foreground_subtle
                        } else {
                            t.foreground
                        })
                        .truncate()
                        .min_w(0.0),
                ),
        );
    if !query.is_empty() {
        box_el = box_el.child(icon_btn(
            "settings-mcp-search-clear",
            &icons::X,
            &loc(s, "清除搜索", "Clear search"),
            |s: &mut AppState, tx: &mut Tx| {
                s.m3.data.insert("mcpSearch".to_string(), json!(""));
                tx.instant();
            },
            t,
        ));
    }
    box_el
}

fn normalize_oauth_status(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "not_applicable" | "not-applicable" | "none" | "n/a"
    ) {
        String::new()
    } else {
        trimmed.to_string()
    }
}

fn value_auth_url(value: &Value) -> Option<String> {
    value
        .pointer("/authorization/authorizationUrl")
        .and_then(Value::as_str)
        .or_else(|| value.get("authorizationUrl").and_then(Value::as_str))
        .or_else(|| value.get("authorizeUrl").and_then(Value::as_str))
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(str::to_string)
}

fn mcp_auth_url(server: &Value) -> Option<String> {
    value_auth_url(server)
}

fn mcp_oauth_status(server: &Value) -> String {
    let raw = server
        .get("oauthStatus")
        .and_then(Value::as_str)
        .or_else(|| {
            server
                .pointer("/authorization/status")
                .and_then(Value::as_str)
        })
        .unwrap_or("");
    normalize_oauth_status(raw)
}

fn mcp_oauth_pending_result<'a>(s: &'a AppState, server_name: &str) -> Option<&'a Value> {
    let pending =
        s.m3.data
            .get("mcpOAuthPendingServer")
            .and_then(Value::as_str)?;
    if pending != server_name {
        return None;
    }
    s.m3_get("mcpOAuth")
}

fn mcp_is_plugin(server: &Value) -> bool {
    let scope = vstr(server, "scope");
    let source = vstr(server, "source");
    let id = vstr(server, "id");
    let name = vstr(server, "name");
    scope == "plugin"
        || source == "plugin"
        || id.starts_with("plugin:")
        || name.starts_with("plugin:")
}

fn mcp_status_tone(status: &str) -> BadgeTone {
    let normalized = status.trim().to_ascii_lowercase();
    // 修复点：旧代码用 status.contains("connect") 判断已连接，会把 "disconnected" 误判为绿色。
    // 改为按归一后的完整状态精确匹配；断开/停止/禁用/未知状态保持中性或警告色，绝不显示绿色。
    match normalized.as_str() {
        "connected" | "ready" | "authorized" | "authorised" => BadgeTone::Success,
        "error" | "failed" | "fail" | "untrusted" => BadgeTone::Danger,
        "pending" | "connecting" | "waiting" | "authorizing" => BadgeTone::Warning,
        _ => BadgeTone::Neutral,
    }
}

fn mcp_status_dot_color(status: &str, error: &str, t: &ZCodeTokens) -> Color {
    let normalized = status.trim().to_ascii_lowercase();
    if !error.trim().is_empty()
        || matches!(
            normalized.as_str(),
            "error" | "failed" | "fail" | "untrusted"
        )
    {
        t.destructive
    } else if matches!(
        normalized.as_str(),
        "connected" | "ready" | "authorized" | "authorised"
    ) {
        t.success
    } else {
        t.foreground_subtlest
    }
}

fn mcp_plugin_icon_tile(
    plugin_name: &str,
    display_name: &str,
    server: &Value,
    t: &ZCodeTokens,
) -> El {
    for candidate in [
        plugin_name,
        display_name,
        vstr(server, "pluginName"),
        vstr(server, "pluginId"),
        vstr(server, "id"),
        vstr(server, "name"),
    ] {
        if candidate.trim().is_empty() {
            continue;
        }
        if let Some(found) = crate::ui::brand_icons::plugin_icon_el(candidate, 28.0, t) {
            return found;
        }
    }
    el().size(28.0, 28.0)
        .shrink_by(0.0)
        .radius(8.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .items_center()
        .justify_center()
        .child(icons::icon_el(&icons::BLOCKS, 14.0, t.foreground_subtle))
}

fn mcp_plugin_group(server: &Value) -> (String, String) {
    let explicit = vstr(server, "pluginName").trim();
    let id = vstr(server, "id");
    let name = vstr(server, "name");
    let source = if id.starts_with("plugin:") {
        id
    } else if name.starts_with("plugin:") {
        name
    } else {
        id
    };
    let parts: Vec<&str> = source.split(':').collect();
    let group = if !explicit.is_empty() {
        explicit.to_string()
    } else if parts.len() >= 3 && parts[0] == "plugin" {
        parts[1..parts.len() - 1].join(":")
    } else if parts.len() >= 2 && parts[0] == "plugin" {
        parts[1].to_string()
    } else {
        loc_dummy_plugin_name().to_string()
    };
    let display = if name.starts_with("plugin:") {
        name.rsplit(':').next().unwrap_or(name).to_string()
    } else {
        name.to_string()
    };
    let display = if display.trim().is_empty() {
        parts.last().unwrap_or(&"MCP").to_string()
    } else {
        display
    };
    (group, display)
}

fn loc_dummy_plugin_name() -> &'static str {
    "Plugin"
}

// ── Personalization ──────────────────────────────────────────────────────────

fn personalization_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let keys = ["instructions", "instructions.get", "instructions.save"];
    let bytes = s.m3.instructions_editor.text.len();
    let max = s.m3.instructions_max_bytes;
    let count_label = if max > 0 {
        loc(
            s,
            &format!("{bytes} / {max} 字节"),
            &format!("{bytes} / {max} bytes"),
        )
    } else {
        loc(s, &format!("{bytes} 字节"), &format!("{bytes} bytes"))
    };
    let editor = area_input(
        &s.m3.instructions_editor,
        loc(
            s,
            "编辑 ~/.zcode/AGENTS.md 中的个性化指令...",
            "Edit personal instructions in ~/.zcode/AGENTS.md...",
        ),
        10,
        26,
        |s: &mut AppState| &mut s.m3.instructions_editor,
        |s: &mut AppState, _tx: &mut Tx| {
            s.m3.instructions_dirty = true;
        },
        |_s: &mut AppState, _tx: &mut Tx| {},
        t,
        k,
    );
    let mut card_el = card(t).key("settings-personalization-card");
    if let Some(err) = error_any(s, &keys) {
        card_el = card_el.child(error_box(&err, t).key("settings-personalization-error"));
    } else if loading_any(s, &keys) && s.m3.instructions_editor.text.is_empty() {
        card_el = card_el.child(
            loading_box(&loc(s, "正在加载指令...", "Loading instructions..."), t, k)
                .key("settings-personalization-loading"),
        );
    }
    card_el = card_el.child(area_box(editor, t).key("settings-personalization-editor"));
    let mut meta = col()
        .key("settings-personalization-meta")
        .gap(3.0)
        .grow(1.0)
        .min_w(0.0);
    meta = meta.child(
        text(count_label)
            .font(ty.sm)
            .color(if max > 0 && bytes > max {
                t.destructive
            } else {
                t.foreground_subtle
            })
            .key("settings-personalization-count"),
    );
    if !s.m3.instructions_path.trim().is_empty() {
        meta = meta.child(
            text(s.m3.instructions_path.clone())
                .font(ty.xs)
                .color(t.foreground_subtlest)
                .truncate_fade()
                .key("settings-personalization-path"),
        );
    }
    let status = if s.m3.instructions_dirty {
        badge(&loc(s, "未保存", "Unsaved"), BadgeTone::Warning, t)
    } else {
        badge(&loc(s, "已保存", "Saved"), BadgeTone::Success, t)
    }
    .key("settings-personalization-status");
    meta = meta.child(status);
    let save = save_button(
        "settings-personalization-save",
        &loc(s, "保存", "Save"),
        |s: &mut AppState, tx: &mut Tx| {
            let content = s.m3.instructions_editor.text.clone();
            s.m3_rpc("instructions.save", json!({ "content": content }));
            tx.instant();
        },
        t,
    );
    let reload = cancel_button(
        "settings-personalization-reload",
        &loc(s, "重新加载", "Reload"),
        |s: &mut AppState, tx: &mut Tx| {
            s.m3.instructions_dirty = false;
            s.m3_rpc("instructions.get", json!({}));
            tx.instant();
        },
        t,
    );
    card_el = card_el.child(
        row()
            .key("settings-personalization-footer")
            .w_full()
            .items_center()
            .justify_between()
            .gap(12.0)
            .child(meta)
            .child(
                row()
                    .key("settings-personalization-actions")
                    .shrink()
                    .items_center()
                    .gap(6.0)
                    .flex_wrap()
                    .child(outline_btn(
                        "settings-personalization-copy-claude",
                        loc(s, "从 CLAUDE.md 复制", "Copy from CLAUDE.md"),
                        Some(&icons::FILE_TEXT),
                        true,
                        |s: &mut AppState, tx: &mut Tx| {
                            s.m3_rpc("settingsSync.copyClaudeAgents", workspace_params(s));
                            tx.instant();
                        },
                        t,
                    ))
                    .child(reload)
                    .child(save),
            ),
    );
    let subtitle = loc(
        s,
        "自定义 AGENTS.md 指令，让 Agent 按你的偏好工作。",
        "Customize AGENTS.md instructions to tailor how the agent works.",
    );
    col()
        .key("settings-capabilities-personalization")
        .w_full()
        .gap(14.0)
        .child(section_header(
            &loc(s, "个性化", "Personalization"),
            &subtitle,
            t,
        ))
        .child(card_el)
}

// ── Agent behavior ───────────────────────────────────────────────────────────

fn agent_behavior_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let _ = k;
    let mut card_el = card(t).key("settings-agent-behavior-card");
    card_el = card_el
        .child(setting_row(
            &loc(s, "显示推理过程", "Show reasoning"),
            &loc(
                s,
                "在消息流中显示完整的思考过程；关闭后每轮仍保留首个推理项。",
                "Show full reasoning inside the message stream. When off, the first reasoning item in each turn remains visible.",
            ),
            official_toggle(
                s,
                "messageStreamShowReasoning",
                true,
                "settings-agent-show-reasoning",
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "显示待办列表", "Show todos"),
            &loc(
                s,
                "在消息流中显示 Todo 工具卡片。",
                "Show Todo tool cards inside the message stream.",
            ),
            official_toggle(
                s,
                "messageStreamShowTodos",
                false,
                "settings-agent-show-todos",
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "后续消息行为", "Interaction behavior"),
            &loc(
                s,
                "运行中发送后续消息时，加入队列或在下一轮工具调用后引导执行。",
                "While ZCode is running, add follow-up actions to the queue or guide them to run after the next tool call.",
            ),
            official_pills(
                s,
                "zcodeInteractionBehavior",
                match s.official_str("zcodeInteractionBehavior") {
                    "" => "queue",
                    value => value,
                },
                &[("queue", "排队", "Queue"), ("guide", "引导", "Guide")],
                "settings-agent-interaction",
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "自动继续提问", "Automatically continue questions"),
            &loc(
                s,
                "开启后，Agent 提问在 5 分钟无人回答后自动继续；关闭后始终等待回答。",
                "When enabled, Agent questions automatically continue after 5 minutes without an answer. When disabled, current and future questions wait for your response.",
            ),
            official_toggle(
                s,
                "askUserQuestionAutoResolutionEnabled",
                true,
                "settings-agent-askuser-auto",
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "自动推荐插件", "Automatic plugin recommendations"),
            &loc(
                s,
                "允许 Agent 在对话中查找并推荐插件，安装前仍会确认。",
                "Let the agent find and recommend plugins in conversations. Installation still requires confirmation.",
            ),
            official_toggle(
                s,
                "pluginAutoRecommendationEnabled",
                false,
                "settings-agent-plugin-auto",
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "保留完整模型 I/O", "Keep complete model I/O"),
            &loc(
                s,
                "保留完整的模型请求与响应，不压缩、不限制大小、不自动删除。",
                "Keep complete model requests and responses without compression, size limits, or automatic deletion.",
            ),
            official_toggle(
                s,
                "modelIoFullRetentionEnabled",
                false,
                "settings-agent-model-io",
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "Token 预算提醒", "Token budget reminder"),
            &loc(
                s,
                "向模型提示固定 Token 预算与每轮剩余额度；仅作提醒，不限制用量。",
                "Give the model a fixed token budget and the amount left each turn. It is only a reminder and does not limit usage.",
            ),
            official_toggle(
                s,
                "totalTokensReminderEnabled",
                false,
                "settings-agent-token-reminder",
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "子代理始终后台运行", "Always run subagents in the background"),
            &loc(
                s,
                "子代理总是后台启动并在后续轮次返回结果；关闭后由模型决定前台或后台。",
                "Subagents always start in the background and their results arrive in a later turn. Turn this off to let the model choose.",
            ),
            official_toggle(
                s,
                "agentAlwaysBackgroundEnabled",
                true,
                "settings-agent-always-background",
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "原生搜索增强", "Native search enhancements"),
            &loc(
                s,
                "启用原生搜索增强能力。",
                "Enable native search enhancements.",
            ),
            official_toggle(
                s,
                "nativeSearchEnhancementsEnabled",
                true,
                "settings-agent-native-search",
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "主动任务建议", "Proactive suggestions"),
            &loc(
                s,
                "允许 Agent 主动提供后续任务建议。",
                "Allow the agent to proactively suggest follow-up tasks.",
            ),
            official_toggle(
                s,
                "proactiveSuggestionsEnabled",
                false,
                "settings-agent-proactive-suggestions",
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "工具搜索", "Tool search"),
            &loc(
                s,
                "自动选择原生或本地搜索；本地按需加载工具；关闭则发送完整工具目录。",
                "Auto selects native or local search for the model. Local loads tools on demand. Off sends the full tool catalog.",
            ),
            official_pills(
                s,
                "toolSearchMode",
                match s.official_str("toolSearchMode") {
                    "" => "off",
                    value => value,
                },
                &[
                    ("auto", "自动", "Auto"),
                    ("local", "本地", "Local"),
                    ("off", "关闭", "Off"),
                ],
                "settings-agent-tool-search",
                t,
            ),
            t,
        ))
        .child(setting_row(
            &loc(s, "动态工作流", "Dynamic workflows"),
            &loc(
                s,
                "允许模型编排多个并行子代理；可关闭、仅在 /workflow 时启用或始终开启。",
                "Let the model orchestrate many subagents working in parallel. Choose Off, On command, or Always on.",
            ),
            official_pills(
                s,
                "dynamicWorkflowMode",
                match s.official_str("dynamicWorkflowMode") {
                    "onDemand" => "onDemand",
                    "alwaysOn" => "alwaysOn",
                    _ => "disabled",
                },
                &[
                    ("disabled", "关闭", "Off"),
                    ("onDemand", "命令触发", "On command"),
                    ("alwaysOn", "始终开启", "Always on"),
                ],
                "settings-agent-dynamic-workflow",
                t,
            ),
            t,
        ));
    let reply_language = s.official_str("replyLanguage").to_string();
    let current_language = if reply_language.is_empty() {
        loc(s, "跟随对话语言", "Follow conversation language")
    } else {
        reply_language.clone()
    };
    let mut reply_control = row().items_center().gap(6.0).flex_wrap();
    for value in ["English", "简体中文", "日本語"] {
        let active = reply_language == value;
        let val_owned = value.to_string();
        reply_control = reply_control.child(pill_btn(
            &format!("settings-agent-reply-language-{}", value),
            value,
            active,
            active,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                patch_official(s, "replyLanguage", Value::String(val_owned.clone()));
                tx.instant();
            },
            t,
        ));
    }
    card_el = card_el.child(setting_row(
        &loc(s, "回复语言", "Reply language"),
        &loc(
            s,
            &format!("当前：{current_language}。Agent 用该语言回复。"),
            &format!("Current: {current_language}. The agent replies in this language."),
        ),
        reply_control,
        t,
    ));
    col()
        .key("settings-capabilities-agent-behavior")
        .w_full()
        .gap(14.0)
        .child(section_header(
            &loc(s, "行为与工具", "Agent Behavior"),
            &loc(
                s,
                "这些偏好与官方 setting.json 同步，切换后立即生效。",
                "These preferences sync with the official setting.json and apply immediately.",
            ),
            t,
        ))
        .child(card_el)
}

// ── Memory ───────────────────────────────────────────────────────────────────

fn memory_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let memory_keys = ["memory", "memory.load", "memory.save", "memory.clear"];
    let mut user_card = card(t).key("settings-memory-user-card");
    user_card = user_card.child(
        setting_row(
            &loc(s, "启用记忆", "Enable memory"),
            &loc(
                s,
                "允许 Agent 跨会话记住用户偏好与项目上下文。",
                "Allow the agent to remember user preferences and project context across sessions.",
            ),
            official_toggle(s, "memoryEnabled", false, "settings-memory-enabled", t),
            t,
        )
        .key("settings-memory-enabled-row"),
    );
    user_card = user_card.child(
        text(loc(s, "用户记忆", "User memory"))
            .font(ty.base_medium)
            .color(t.foreground)
            .key("settings-memory-user-title"),
    );
    if let Some(err) = error_any(s, &memory_keys) {
        user_card = user_card.child(error_box(&err, t).key("settings-memory-error"));
    } else if loading_any(s, &memory_keys) && s.m3.memory_editor.text.is_empty() {
        user_card = user_card.child(
            loading_box(&loc(s, "正在加载记忆...", "Loading memory..."), t, k)
                .key("settings-memory-loading"),
        );
    }
    let editor = area_input(
        &s.m3.memory_editor,
        loc(
            s,
            "记录你希望 Agent 长期记住的信息...",
            "Write things you want the agent to remember...",
        ),
        8,
        22,
        |s: &mut AppState| &mut s.m3.memory_editor,
        |s: &mut AppState, _tx: &mut Tx| {
            s.m3.memory_dirty = true;
        },
        |_s: &mut AppState, _tx: &mut Tx| {},
        t,
        k,
    );
    user_card = user_card.child(area_box(editor, t).key("settings-memory-editor"));
    let memory_dir = s
        .m3_get("memory")
        .map(|v| vstr(v, "directory").to_string())
        .unwrap_or_default();
    let mut meta = col()
        .key("settings-memory-meta")
        .gap(2.0)
        .grow(1.0)
        .min_w(0.0);
    if !memory_dir.is_empty() {
        meta = meta.child(
            text(memory_dir)
                .font(ty.xs)
                .color(t.foreground_subtlest)
                .truncate_fade()
                .key("settings-memory-dir"),
        );
    }
    if s.m3.memory_dirty {
        meta = meta.child(
            badge(&loc(s, "未保存", "Unsaved"), BadgeTone::Warning, t).key("settings-memory-dirty"),
        );
    }
    let save = save_button(
        "settings-memory-save",
        &loc(s, "保存", "Save"),
        |s: &mut AppState, tx: &mut Tx| {
            let content = s.m3.memory_editor.text.clone();
            s.m3_rpc("memory.save", json!({ "content": content }));
            tx.instant();
        },
        t,
    );
    let clear = confirm_action_button(
        s,
        "settings-memory-clear",
        "memory:clear",
        "清空记忆",
        "Clear memory",
        "确认清空",
        "Confirm clear",
        |s: &mut AppState, tx: &mut Tx| {
            s.m3_rpc("memory.clear", json!({}));
            clear_edit(&mut s.m3.memory_editor);
            s.m3.memory_dirty = false;
            tx.instant();
        },
        t,
    );
    let reload = cancel_button(
        "settings-memory-reload",
        &loc(s, "重新加载", "Reload"),
        |s: &mut AppState, tx: &mut Tx| {
            s.m3.memory_dirty = false;
            s.m3_rpc("memory.load", json!({}));
            tx.instant();
        },
        t,
    );
    user_card = user_card.child(
        row()
            .key("settings-memory-footer")
            .w_full()
            .items_center()
            .justify_between()
            .gap(12.0)
            .child(meta)
            .child(
                row()
                    .key("settings-memory-actions")
                    .shrink()
                    .items_center()
                    .gap(6.0)
                    .child(reload)
                    .child(clear)
                    .child(save),
            ),
    );

    let project_keys = [
        "projectMemories",
        "memory.listProject",
        "memory.readProject",
    ];
    let mut projects_card = card(t).key("settings-memory-projects-card");
    projects_card = projects_card.child(
        row()
            .key("settings-memory-projects-header")
            .w_full()
            .items_center()
            .justify_between()
            .gap(12.0)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(loc(s, "项目记忆", "Project memories"))
                            .font(ty.base_medium)
                            .color(t.foreground),
                    )
                    .child(
                        text(loc(
                            s,
                            "按项目保存的记忆文件，点击查看内容。",
                            "Memory files stored per project. Open one to read its content.",
                        ))
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .wrap(),
                    ),
            )
            .child(cancel_button(
                "settings-memory-projects-refresh",
                &loc(s, "刷新", "Refresh"),
                |s: &mut AppState, tx: &mut Tx| {
                    let params = workspace_params(s);
                    s.m3_rpc("memory.listProject", params);
                    tx.instant();
                },
                t,
            )),
    );
    if let Some(err) = error_any(s, &project_keys) {
        projects_card =
            projects_card.child(error_box(&err, t).key("settings-memory-projects-error"));
    }
    if loading_any(s, &project_keys) && field_arr(s.m3_get("projectMemories"), "items").is_empty() {
        projects_card = projects_card.child(
            loading_box(
                &loc(s, "正在加载项目记忆...", "Loading project memories..."),
                t,
                k,
            )
            .key("settings-memory-projects-loading"),
        );
    }
    let items = field_arr(s.m3_get("projectMemories"), "items");
    if items.is_empty() && !loading_any(s, &project_keys) {
        projects_card = projects_card.child(
            empty_box(
                &loc(s, "暂无项目记忆", "No project memories"),
                &loc(
                    s,
                    "当项目产生记忆文件后会显示在这里。",
                    "Project memory files will appear here once created.",
                ),
                t,
            )
            .key("settings-memory-projects-empty"),
        );
    } else {
        for (index, item) in items.iter().enumerate() {
            let path = vstr(item, "path").to_string();
            let fallback_name = path.rsplit('/').next().unwrap_or(path.as_str()).to_string();
            let name = if vstr(item, "name").trim().is_empty() {
                fallback_name
            } else {
                vstr(item, "name").to_string()
            };
            let scope = vstr(item, "scope").to_string();
            let mut desc = String::new();
            if !scope.is_empty() {
                desc.push_str(&format!("{}{}", loc(s, "范围：", "Scope: "), scope));
            }
            if let Some(size) = item.get("sizeBytes").and_then(Value::as_u64) {
                if !desc.is_empty() {
                    desc.push_str(" · ");
                }
                desc.push_str(&format!("{size} B"));
            }
            let key = format!("settings-memory-project-view-{index}");
            let path_owned = path.clone();
            let view_btn = pill_btn(
                &key,
                &loc(s, "查看", "View"),
                s.m3.selected_project_memory.as_deref() == Some(path.as_str()),
                false,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.m3.selected_project_memory = Some(path_owned.clone());
                    let mut params = json!({ "path": path_owned });
                    if let Some(ws) = active_workspace(s) {
                        params["workspacePath"] = Value::String(ws);
                    }
                    s.m3_rpc("memory.readProject", params);
                    tx.instant();
                },
                t,
            );
            let row_key = if path.is_empty() {
                format!("settings-memory-project-row-{index}")
            } else {
                format!("settings-memory-project-row-{path}")
            };
            projects_card =
                projects_card.child(setting_row(&name, &desc, view_btn, t).key(row_key));
        }
    }

    let mut root = col()
        .key("settings-capabilities-memory")
        .w_full()
        .gap(14.0)
        .child(section_header(
            &loc(s, "记忆", "Memory"),
            &loc(
                s,
                "管理用户记忆与项目记忆文件；清空后不可恢复。",
                "Manage user memory and project memory files. Clearing cannot be undone.",
            ),
            t,
        ))
        .child(user_card)
        .child(projects_card);

    if let Some(selected) = s.m3.selected_project_memory.clone() {
        let mut reader = card(t).key("settings-memory-reader-card");
        reader = reader.child(
            row()
                .key("settings-memory-reader-header")
                .w_full()
                .items_center()
                .justify_between()
                .gap(12.0)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(loc(s, "记忆内容", "Memory content"))
                                .font(ty.base_medium)
                                .color(t.foreground),
                        )
                        .child(
                            text(selected.clone())
                                .font(ty.xs)
                                .color(t.foreground_subtlest)
                                .truncate_fade(),
                        ),
                )
                .child(cancel_button(
                    "settings-memory-reader-close",
                    &loc(s, "关闭", "Close"),
                    |s: &mut AppState, tx: &mut Tx| {
                        s.m3.selected_project_memory = None;
                        tx.instant();
                    },
                    t,
                )),
        );
        if let Some(err) = error_any(s, &["projectMemoryContent", "memory.readProject"]) {
            reader = reader.child(error_box(&err, t).key("settings-memory-reader-error"));
        } else if loading_any(s, &["projectMemoryContent", "memory.readProject"]) {
            reader = reader.child(
                loading_box(&loc(s, "正在读取记忆...", "Loading memory..."), t, k)
                    .key("settings-memory-reader-loading"),
            );
        } else if let Some(content) = s
            .m3_get("projectMemoryContent")
            .and_then(|v| v.get("content"))
            .and_then(Value::as_str)
            .filter(|content| !content.trim().is_empty())
        {
            reader = reader.child(
                text(content.to_string())
                    .font(ty.base)
                    .color(t.foreground)
                    .wrap()
                    .wrap_anywhere()
                    .selectable(true)
                    .key("settings-memory-reader-content"),
            );
        } else {
            reader = reader.child(
                empty_box(&loc(s, "记忆文件为空", "Memory file is empty"), "", t)
                    .key("settings-memory-reader-empty"),
            );
        }
        root = root.child(reader);
    }
    root
}

// ── Subagents ────────────────────────────────────────────────────────────────

fn subagent_override_value(agent: &Value) -> String {
    if let Some(override_value) = agent.get("modelSelectionOverride") {
        if let Some(text) = override_value.as_str() {
            if !text.trim().is_empty() {
                return text.trim().to_string();
            }
        }
        if let Some(model) = override_value.get("model").and_then(Value::as_str) {
            if !model.trim().is_empty() {
                return model.trim().to_string();
            }
        }
        if let Some(model_id) = override_value.get("modelId").and_then(Value::as_str) {
            if !model_id.trim().is_empty() {
                return model_id.trim().to_string();
            }
        }
        let provider = override_value
            .get("providerId")
            .and_then(Value::as_str)
            .unwrap_or("");
        let model = override_value
            .get("modelId")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !model.is_empty() {
            return if provider.is_empty() {
                model.to_string()
            } else {
                format!("{provider}/{model}")
            };
        }
    }
    vstr(agent, "modelOverride").trim().to_string()
}

fn subagent_tools_text(agent: &Value) -> String {
    agent
        .get("tools")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

fn subagent_thought_value(agent: &Value) -> String {
    let direct = vstr(agent, "thoughtLevel").trim();
    if !direct.is_empty() {
        return direct.to_string();
    }
    agent
        .pointer("/modelSelection/options/reasoningLevel")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn subagent_close_override_editor(s: &mut AppState) {
    s.m3.data.remove("subagentOverrideId");
    s.m3.data.remove("subagentOverrideSource");
}

fn subagents_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let keys = [
        "subagents",
        "subagents.list",
        "subagents.save",
        "subagents.delete",
        "subagents.setEnabled",
        "subagents.setModelOverride",
    ];
    let mut list_card = card(t).key("settings-subagents-card");
    let add_label = loc(s, "添加子代理", "Add subagent");
    list_card = list_card.child(
        row()
            .key("settings-subagents-header")
            .w_full()
            .items_center()
            .justify_between()
            .gap(12.0)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(loc(s, "子代理列表", "Subagents"))
                            .font(ty.base_medium)
                            .color(t.foreground),
                    )
                    .child(
                        text(loc(
                            s,
                            "管理内置、插件与自定义子代理。",
                            "Manage built-in, plugin, and custom subagents.",
                        ))
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .wrap(),
                    ),
            )
            .child(save_button(
                "settings-subagent-add",
                &add_label,
                |s: &mut AppState, tx: &mut Tx| {
                    clear_edit(&mut s.m3.subagent_name);
                    clear_edit(&mut s.m3.subagent_desc);
                    clear_edit(&mut s.m3.subagent_model);
                    clear_edit(&mut s.m3.subagent_instructions);
                    clear_edit(&mut s.m3.subagent_tools);
                    s.m3.subagent_thought.clear();
                    s.m3.subagent_perm.clear();
                    s.m3.subagent_edit_id = None;
                    s.m3.subagent_form_open = true;
                    subagent_close_override_editor(s);
                    tx.instant();
                },
                t,
            )),
    );
    if let Some(err) = error_any(s, &keys) {
        list_card = list_card.child(error_box(&err, t).key("settings-subagents-error"));
    }
    let agents = field_arr(s.m3_get("subagents"), "agents");
    if loading_any(s, &keys) && agents.is_empty() {
        list_card = list_card.child(
            loading_box(&loc(s, "正在加载子代理...", "Loading subagents..."), t, k)
                .key("settings-subagents-loading"),
        );
    } else if agents.is_empty() {
        list_card = list_card.child(
            empty_box(
                &loc(s, "暂无子代理", "No subagents"),
                &loc(
                    s,
                    "点击上方按钮创建自定义子代理。",
                    "Use the button above to create a custom subagent.",
                ),
                t,
            )
            .key("settings-subagents-empty"),
        );
    } else {
        for (index, agent) in agents.iter().enumerate() {
            let id = vstr(agent, "id").to_string();
            let name = if vstr(agent, "name").trim().is_empty() {
                id.clone()
            } else {
                vstr(agent, "name").to_string()
            };
            let description = vstr(agent, "description").to_string();
            let source = vstr(agent, "source").to_string();
            let enabled = vbool(agent, "enabled", true);
            let model = vstr(agent, "model").to_string();
            let permission = vstr(agent, "permissionMode").to_string();
            let thought = subagent_thought_value(agent);
            let tools_text = subagent_tools_text(agent);
            let override_value = subagent_override_value(agent);
            let (source_label, tone) = match source.as_str() {
                "builtin" => (loc(s, "内置", "Built-in"), BadgeTone::Neutral),
                "plugin" => (loc(s, "插件", "Plugin"), BadgeTone::Warning),
                "user" => (loc(s, "用户", "User"), BadgeTone::Accent),
                _ => (source.clone(), BadgeTone::Neutral),
            };
            let mut desc = description;
            if !model.is_empty() {
                if !desc.is_empty() {
                    desc.push_str(" · ");
                }
                desc.push_str(&format!("Model: {model}"));
            }
            if !permission.is_empty() {
                if !desc.is_empty() {
                    desc.push_str(" · ");
                }
                desc.push_str(&format!("permission: {permission}"));
            }
            if !thought.is_empty() {
                if !desc.is_empty() {
                    desc.push_str(" · ");
                }
                desc.push_str(&format!("thought: {thought}"));
            }
            if !tools_text.is_empty() {
                if !desc.is_empty() {
                    desc.push_str(" · ");
                }
                desc.push_str(&format!("tools: {tools_text}"));
            }
            let mut control = row()
                .key(format!("settings-subagent-control-{index}"))
                .items_center()
                .gap(6.0)
                .flex_wrap();
            control = control.child(
                badge(&source_label, tone, t).key(format!("settings-subagent-source-{index}")),
            );
            if !override_value.is_empty() {
                control = control.child(
                    badge(
                        &format!("{}: {override_value}", loc(s, "模型覆盖", "Model override")),
                        BadgeTone::Accent,
                        t,
                    )
                    .key(format!("settings-subagent-override-badge-{index}")),
                );
            }
            {
                let id_toggle = id.clone();
                control = control.child(toggle_btn(
                    &format!("settings-subagent-toggle-{index}"),
                    enabled,
                    move |s: &mut AppState, tx: &mut Tx| {
                        let mut params = workspace_params(s);
                        params["id"] = json!(id_toggle.clone());
                        params["enabled"] = json!(!enabled);
                        s.m3_rpc("subagents.setEnabled", params);
                        tx.instant();
                    },
                    t,
                ));
            }
            if (source == "builtin" || source == "plugin") && !id.is_empty() {
                let override_id = id.clone();
                let override_source = source.clone();
                let override_model = override_value.clone();
                control = control.child(pill_btn(
                    &format!("settings-subagent-override-{index}"),
                    &if override_value.is_empty() {
                        loc(s, "覆盖模型", "Override model")
                    } else {
                        loc(s, "修改模型覆盖", "Change model override")
                    },
                    false,
                    false,
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.m3.subagent_form_open = false;
                        s.m3.subagent_edit_id = None;
                        s.m3.data
                            .insert("subagentOverrideId".to_string(), json!(override_id.clone()));
                        s.m3.data.insert(
                            "subagentOverrideSource".to_string(),
                            json!(override_source.clone()),
                        );
                        set_edit(&mut s.m3.subagent_model, override_model.clone());
                        tx.instant();
                    },
                    t,
                ));
            }
            if source == "user" && !id.is_empty() {
                let edit_id = id.clone();
                let edit_name = name.clone();
                let edit_desc = vstr(agent, "description").to_string();
                let edit_model = vstr(agent, "model").to_string();
                let edit_instructions = vstr(agent, "instructions").to_string();
                let edit_tools = tools_text.clone();
                let edit_thought = thought.clone();
                let edit_perm = permission.clone();
                control = control.child(pill_btn(
                    &format!("settings-subagent-edit-{index}"),
                    &loc(s, "编辑", "Edit"),
                    false,
                    false,
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        set_edit(&mut s.m3.subagent_name, edit_name.clone());
                        set_edit(&mut s.m3.subagent_desc, edit_desc.clone());
                        set_edit(&mut s.m3.subagent_model, edit_model.clone());
                        set_edit(&mut s.m3.subagent_instructions, edit_instructions.clone());
                        set_edit(&mut s.m3.subagent_tools, edit_tools.clone());
                        s.m3.subagent_thought = edit_thought.clone();
                        s.m3.subagent_perm = edit_perm.clone();
                        s.m3.subagent_edit_id = Some(edit_id.clone());
                        s.m3.subagent_form_open = true;
                        subagent_close_override_editor(s);
                        tx.instant();
                    },
                    t,
                ));
                let delete_id = id.clone();
                control = control.child(confirm_action_button(
                    s,
                    &format!("settings-subagent-delete-{index}"),
                    &format!("subagent:{id}"),
                    "删除",
                    "Delete",
                    "确认删除",
                    "Confirm",
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.m3_rpc("subagents.delete", json!({ "id": delete_id.clone() }));
                        tx.instant();
                    },
                    t,
                ));
            }
            let row_key = if id.is_empty() {
                format!("settings-subagent-row-{index}")
            } else {
                format!("settings-subagent-row-{id}")
            };
            list_card = list_card.child(setting_row(&name, &desc, control, t).key(row_key));
            let override_editing =
                s.m3.data.get("subagentOverrideId").and_then(Value::as_str) == Some(id.as_str());
            if override_editing && (source == "builtin" || source == "plugin") {
                let override_id = id.clone();
                let override_source = source.clone();
                let override_input = escape_input(
                    base_input(
                        &s.m3.subagent_model,
                        loc(
                            s,
                            "输入模型 ID（留空恢复默认）",
                            "Model ID (blank restores default)",
                        ),
                        |s: &mut AppState| &mut s.m3.subagent_model,
                        t,
                    ),
                    |s: &mut AppState, tx: &mut Tx| {
                        subagent_close_override_editor(s);
                        tx.instant();
                    },
                )
                .build(k)
                .key(format!("settings-subagent-override-input-{index}"));
                let save_id = override_id.clone();
                let save_source = override_source.clone();
                let save_override = save_button(
                    &format!("settings-subagent-override-save-{index}"),
                    &loc(s, "保存覆盖", "Save override"),
                    move |s: &mut AppState, tx: &mut Tx| {
                        let mut params = workspace_params(s);
                        params["id"] = json!(save_id.clone());
                        params["source"] = json!(save_source.clone());
                        let model = s.m3.subagent_model.text.trim().to_string();
                        if !model.is_empty() {
                            params["model"] = json!(model);
                        }
                        s.m3_rpc("subagents.setModelOverride", params);
                        subagent_close_override_editor(s);
                        clear_edit(&mut s.m3.subagent_model);
                        tx.instant();
                    },
                    t,
                );
                let clear_id = override_id.clone();
                let clear_source = override_source.clone();
                let clear_override = outline_btn(
                    &format!("settings-subagent-override-clear-{index}"),
                    loc(s, "清除覆盖", "Clear override"),
                    None,
                    true,
                    move |s: &mut AppState, tx: &mut Tx| {
                        let mut params = workspace_params(s);
                        params["id"] = json!(clear_id.clone());
                        params["source"] = json!(clear_source.clone());
                        s.m3_rpc("subagents.setModelOverride", params);
                        subagent_close_override_editor(s);
                        clear_edit(&mut s.m3.subagent_model);
                        tx.instant();
                    },
                    t,
                );
                let cancel_override = cancel_button(
                    &format!("settings-subagent-override-cancel-{index}"),
                    &loc(s, "取消", "Cancel"),
                    |s: &mut AppState, tx: &mut Tx| {
                        subagent_close_override_editor(s);
                        clear_edit(&mut s.m3.subagent_model);
                        tx.instant();
                    },
                    t,
                );
                list_card = list_card.child(
                    col()
                        .key(format!("settings-subagent-override-editor-{index}"))
                        .w_full()
                        .gap(8.0)
                        .padding(10.0)
                        .radius(8.0)
                        .fill(t.background)
                        .border(1.0, t.border)
                        .child(
                            text(loc(
                                s,
                                "覆盖内置/插件子代理使用的模型",
                                "Override the model used by this built-in/plugin subagent",
                            ))
                            .font(ty.sm_medium)
                            .color(t.foreground_subtle),
                        )
                        .child(input_box(override_input, t))
                        .child(
                            row()
                                .w_full()
                                .items_center()
                                .justify_end()
                                .gap(6.0)
                                .flex_wrap()
                                .child(cancel_override)
                                .child(clear_override)
                                .child(save_override),
                        ),
                );
            }
        }
    }

    let mut root = col()
        .key("settings-capabilities-subagents")
        .w_full()
        .gap(14.0)
        .child(section_header(
            &loc(s, "子智能体", "Subagents"),
            &loc(
                s,
                "自定义子代理可复用提示词、模型与权限配置。",
                "Custom subagents reuse prompts, models, and permission settings.",
            ),
            t,
        ))
        .child(list_card);

    if s.m3.subagent_form_open {
        let title = if s.m3.subagent_edit_id.is_some() {
            loc(s, "编辑子代理", "Edit subagent")
        } else {
            loc(s, "添加子代理", "Add subagent")
        };
        let mut form = card(t).key("settings-subagent-form");
        form = form.child(
            text(title)
                .font(ty.base_medium)
                .color(t.foreground)
                .key("settings-subagent-form-title"),
        );
        let close_form = |s: &mut AppState, tx: &mut Tx| {
            s.m3.subagent_form_open = false;
            subagent_close_override_editor(s);
            tx.instant();
        };
        let name_input = escape_input(
            base_input(
                &s.m3.subagent_name,
                loc(s, "例如：code-reviewer", "e.g. code-reviewer"),
                |s: &mut AppState| &mut s.m3.subagent_name,
                t,
            ),
            close_form,
        )
        .build(k);
        let desc_input = escape_input(
            base_input(
                &s.m3.subagent_desc,
                loc(s, "简要描述", "Short description"),
                |s: &mut AppState| &mut s.m3.subagent_desc,
                t,
            ),
            close_form,
        )
        .build(k);
        let model_input = escape_input(
            base_input(
                &s.m3.subagent_model,
                loc(s, "可选：模型 ID", "Optional: model ID"),
                |s: &mut AppState| &mut s.m3.subagent_model,
                t,
            ),
            close_form,
        )
        .build(k);
        let tools_input = escape_input(
            base_input(
                &s.m3.subagent_tools,
                loc(
                    s,
                    "可选：逗号分隔的工具名，例如 Read, Grep, Bash",
                    "Optional comma-separated tools, e.g. Read, Grep, Bash",
                ),
                |s: &mut AppState| &mut s.m3.subagent_tools,
                t,
            ),
            close_form,
        )
        .build(k);
        let instructions_input = area_input(
            &s.m3.subagent_instructions,
            loc(s, "子代理指令...", "Subagent instructions..."),
            6,
            16,
            |s: &mut AppState| &mut s.m3.subagent_instructions,
            |_s: &mut AppState, _tx: &mut Tx| {},
            close_form,
            t,
            k,
        );
        let mut thought_row = row().items_center().gap(6.0).flex_wrap();
        for (value, zh, en, suffix) in [
            ("", "继承默认", "Inherit default", "inherit"),
            ("low", "低", "Low", "low"),
            ("medium", "中", "Medium", "medium"),
            ("high", "高", "High", "high"),
        ] {
            let active = s.m3.subagent_thought == value;
            let owned = value.to_string();
            thought_row = thought_row.child(pill_btn(
                &format!("settings-subagent-thought-{suffix}"),
                &loc(s, zh, en),
                active,
                active,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.m3.subagent_thought = owned.clone();
                    tx.instant();
                },
                t,
            ));
        }
        let mut perm_row = row().items_center().gap(6.0).flex_wrap();
        for (value, zh, en, suffix) in [
            ("", "继承默认", "Inherit default", "inherit"),
            ("default", "默认", "Default", "default"),
            (
                "acceptEdits",
                "自动接受编辑",
                "Accept edits",
                "accept-edits",
            ),
            ("plan", "计划模式", "Plan mode", "plan"),
            (
                "bypassPermissions",
                "绕过权限",
                "Bypass permissions",
                "bypass",
            ),
        ] {
            let active = s.m3.subagent_perm == value;
            let owned = value.to_string();
            perm_row = perm_row.child(pill_btn(
                &format!("settings-subagent-perm-{suffix}"),
                &loc(s, zh, en),
                active,
                active,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.m3.subagent_perm = owned.clone();
                    tx.instant();
                },
                t,
            ));
        }
        form = form
            .child(
                field_box(loc(s, "名称", "Name"), input_box(name_input, t), t)
                    .key("settings-subagent-name-field"),
            )
            .child(
                field_box(loc(s, "描述", "Description"), input_box(desc_input, t), t)
                    .key("settings-subagent-desc-field"),
            )
            .child(
                field_box(loc(s, "模型", "Model"), input_box(model_input, t), t)
                    .key("settings-subagent-model-field"),
            )
            .child(
                field_box(loc(s, "可用工具", "Tools"), input_box(tools_input, t), t)
                    .key("settings-subagent-tools-field"),
            )
            .child(
                field_box(loc(s, "思考深度", "Thought level"), thought_row, t)
                    .key("settings-subagent-thought-field"),
            )
            .child(
                field_box(loc(s, "权限模式", "Permission mode"), perm_row, t)
                    .key("settings-subagent-perm-field"),
            )
            .child(
                field_box(
                    loc(s, "指令", "Instructions"),
                    area_box(instructions_input, t),
                    t,
                )
                .key("settings-subagent-instructions-field"),
            );
        let cancel = cancel_button(
            "settings-subagent-cancel",
            &loc(s, "取消", "Cancel"),
            |s: &mut AppState, tx: &mut Tx| {
                s.m3.subagent_form_open = false;
                s.m3.subagent_edit_id = None;
                tx.instant();
            },
            t,
        );
        let save = save_button(
            "settings-subagent-save",
            &loc(s, "保存", "Save"),
            |s: &mut AppState, tx: &mut Tx| {
                let name = s.m3.subagent_name.text.trim().to_string();
                if name.is_empty() {
                    s.m3.status_notice =
                        Some(loc(s, "请填写子代理名称", "Subagent name is required"));
                    tx.instant();
                    return;
                }
                let description = s.m3.subagent_desc.text.trim().to_string();
                let model = s.m3.subagent_model.text.trim().to_string();
                let instructions = s.m3.subagent_instructions.text.clone();
                let mut params = json!({
                    "name": name,
                    "description": description,
                    "instructions": instructions
                });
                if !model.is_empty() {
                    params["model"] = json!(model);
                }
                let tools: Vec<String> =
                    s.m3.subagent_tools
                        .text
                        .split(|ch: char| ch == ',' || ch.is_whitespace())
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(str::to_string)
                        .collect();
                if !tools.is_empty() {
                    params["tools"] = json!(tools);
                }
                let thought = s.m3.subagent_thought.trim().to_string();
                if !thought.is_empty() {
                    params["thoughtLevel"] = json!(thought);
                }
                let permission = s.m3.subagent_perm.trim().to_string();
                if !permission.is_empty() {
                    params["permissionMode"] = json!(permission);
                }
                if let Some(id) = s.m3.subagent_edit_id.clone().filter(|id| !id.is_empty()) {
                    params["id"] = json!(id);
                }
                s.m3_rpc("subagents.save", params);
                s.m3.subagent_form_open = false;
                s.m3.subagent_edit_id = None;
                clear_edit(&mut s.m3.subagent_name);
                clear_edit(&mut s.m3.subagent_desc);
                clear_edit(&mut s.m3.subagent_model);
                clear_edit(&mut s.m3.subagent_instructions);
                clear_edit(&mut s.m3.subagent_tools);
                s.m3.subagent_thought.clear();
                s.m3.subagent_perm.clear();
                tx.instant();
            },
            t,
        );
        form = form.child(
            row()
                .key("settings-subagent-form-actions")
                .w_full()
                .justify_end()
                .items_center()
                .gap(8.0)
                .child(cancel)
                .child(save),
        );
        root = root.child(form);
    }
    root
}

// ── Plugins ──────────────────────────────────────────────────────────────────

fn plugin_installed_rows(s: &AppState) -> Vec<Value> {
    if let Some(value) = s.m3_get("plugins") {
        if let Some(array) = value.get("installed").and_then(Value::as_array) {
            return array.clone();
        }
        if let Some(array) = value.get("plugins").and_then(Value::as_array) {
            return array.clone();
        }
        if let Some(array) = value.as_array() {
            return array.clone();
        }
    }
    Vec::new()
}

pub fn plugin_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let keys = [
        "plugins",
        "plugins.list",
        "plugins.setEnabled",
        "plugins.uninstall",
        "plugins.update",
        "plugins.restoreBuiltin",
        "plugins.configure",
        "plugins.setTrust",
    ];
    let search = search_field!(
        s,
        plugin_search,
        "settings-plugin-search",
        loc(s, "搜索已安装插件...", "Search installed plugins..."),
        k,
        t
    );
    let update_all = pill_btn(
        "settings-plugin-update-all",
        &loc(s, "全部更新", "Update all"),
        false,
        false,
        false,
        |s: &mut AppState, tx: &mut Tx| {
            let mut params = workspace_params(s);
            params["all"] = Value::Bool(true);
            s.m3_rpc("plugins.update", params);
            tx.instant();
        },
        t,
    );
    let open_store = pill_btn(
        "settings-plugin-open-store",
        &loc(s, "打开插件市场", "Open Plugin Marketplace"),
        false,
        true,
        false,
        |s: &mut AppState, tx: &mut Tx| {
            s.open_main_view(crate::m3_state::MainView::PluginStore);
            tx.instant();
        },
        t,
    );
    let mut root = col()
        .key("settings-capabilities-plugin")
        .w_full()
        .gap(14.0)
        .child(section_header(
            &loc(s, "插件", "Plugins"),
            &loc(
                s,
                "管理已安装插件；在插件商店浏览与安装更多插件。",
                "Manage installed plugins; browse and install more in the Plugin Store.",
            ),
            t,
        ))
        .child(search)
        .child(
            row()
                .key("settings-plugin-actions")
                .w_full()
                .items_center()
                .justify_end()
                .gap(8.0)
                .flex_wrap()
                .child(update_all)
                .child(open_store),
        );
    let mut list_card = card(t).key("settings-plugin-list-card");
    if let Some(err) = error_any(s, &keys) {
        list_card = list_card.child(error_box(&err, t).key("settings-plugin-error"));
    }
    let installed = plugin_installed_rows(s);
    let query = s.m3.plugin_search.text.as_str();
    let filtered: Vec<&Value> = installed
        .iter()
        .filter(|item| {
            matches_query(
                query,
                &[
                    vstr(item, "id"),
                    vstr(item, "name"),
                    vstr(item, "description"),
                    vstr(item, "scope"),
                    vstr(item, "category"),
                    vstr(item, "marketplace"),
                ],
            )
        })
        .collect();
    if loading_any(s, &keys) && installed.is_empty() {
        list_card = list_card.child(
            loading_box(&loc(s, "正在加载插件...", "Loading plugins..."), t, k)
                .key("settings-plugin-loading"),
        );
    } else if installed.is_empty() {
        list_card = list_card.child(
            empty_box(
                &loc(s, "暂无已安装插件", "No installed plugins"),
                &loc(
                    s,
                    "前往插件商店安装插件。",
                    "Open the Plugin Store to install plugins.",
                ),
                t,
            )
            .key("settings-plugin-empty"),
        );
    } else if filtered.is_empty() {
        list_card = list_card.child(
            empty_box(&loc(s, "未找到匹配插件", "No matching plugins"), "", t)
                .key("settings-plugin-empty-filter"),
        );
    } else {
        for (index, item) in filtered.iter().enumerate() {
            let id = vstr(item, "id").to_string();
            let name = if vstr(item, "name").trim().is_empty() {
                id.clone()
            } else {
                vstr(item, "name").to_string()
            };
            let version = vstr(item, "version").to_string();
            let description = vstr(item, "description").to_string();
            let scope = vstr(item, "scope").to_string();
            let enabled = vbool(item, "enabled", true);
            let update_available = vbool(item, "updateAvailable", false);
            let builtin = vbool(item, "builtIn", false) || vbool(item, "restorable", false);
            let trust_state = item
                .pointer("/workspaceTrust/state")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let trust_pending = trust_state == "pending";
            let workspace_trusted = if let Some(value) = item
                .pointer("/workspaceTrust/trusted")
                .and_then(Value::as_bool)
            {
                value
            } else if matches!(
                trust_state,
                "pending" | "untrusted" | "rejected" | "changed"
            ) {
                false
            } else if matches!(trust_state, "trusted" | "accepted" | "trusted_persistent") {
                true
            } else if let Some(value) = item.get("trusted").and_then(Value::as_bool) {
                value
            } else {
                !item
                    .get("trustPending")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            };
            let mut desc = description;
            if !version.is_empty() {
                if !desc.is_empty() {
                    desc.push_str(" · ");
                }
                desc.push_str(&format!("v{version}"));
            }
            if !scope.is_empty() {
                if !desc.is_empty() {
                    desc.push_str(" · ");
                }
                desc.push_str(&scope);
            }
            let mut control = row()
                .key(format!("settings-plugin-control-{index}"))
                .items_center()
                .gap(6.0)
                .flex_wrap();
            if update_available {
                control = control.child(
                    badge(&loc(s, "可更新", "Update"), BadgeTone::Warning, t)
                        .key(format!("settings-plugin-update-badge-{index}")),
                );
            }
            if builtin {
                control = control.child(
                    badge(&loc(s, "内置", "Built-in"), BadgeTone::Neutral, t)
                        .key(format!("settings-plugin-builtin-badge-{index}")),
                );
            }
            if !workspace_trusted {
                let label = if trust_pending {
                    loc(s, "待信任", "Trust pending")
                } else {
                    loc(s, "未信任", "Untrusted")
                };
                control = control.child(
                    badge(&label, BadgeTone::Warning, t)
                        .key(format!("settings-plugin-untrusted-badge-{index}")),
                );
            }
            let id_toggle = id.clone();
            let scope_toggle = scope.clone();
            control = control.child(toggle_btn(
                &format!("settings-plugin-toggle-{index}"),
                enabled,
                move |s: &mut AppState, tx: &mut Tx| {
                    let mut params = workspace_params(s);
                    params["pluginId"] = json!(id_toggle.clone());
                    params["enabled"] = json!(!enabled);
                    if !scope_toggle.is_empty() {
                        params["scope"] = json!(scope_toggle.clone());
                    }
                    s.m3_rpc("plugins.setEnabled", params);
                    tx.instant();
                },
                t,
            ));
            let id_trust = id.clone();
            let plugin_workspace = {
                let from_plugin = vstr(item, "workspacePath").trim().to_string();
                if from_plugin.is_empty() {
                    active_workspace(s)
                } else {
                    Some(from_plugin)
                }
            };
            control = control.child(
                row()
                    .key(format!("settings-plugin-trust-row-{index}"))
                    .items_center()
                    .gap(4.0)
                    .child(
                        text(loc(s, "工作区信任", "Workspace trust"))
                            .font(ty.xs)
                            .color(t.foreground_subtle),
                    )
                    .child(toggle_btn(
                        &format!("settings-plugin-trust-{index}"),
                        workspace_trusted,
                        move |s: &mut AppState, tx: &mut Tx| {
                            let ws = plugin_workspace
                                .clone()
                                .or_else(|| active_workspace(s))
                                .unwrap_or_default();
                            if !ws.trim().is_empty() {
                                s.m3_rpc(
                                    "plugins.setTrust",
                                    json!({
                                        "pluginId": id_trust.clone(),
                                        "workspacePath": ws,
                                        "trusted": !workspace_trusted
                                    }),
                                );
                            }
                            tx.instant();
                        },
                        t,
                    )),
            );
            if !id.is_empty() {
                let id_configure = id.clone();
                let config_value = item
                    .get("userConfig")
                    .filter(|value| value.is_object())
                    .cloned()
                    .or_else(|| {
                        item.get("config")
                            .filter(|value| value.is_object())
                            .cloned()
                    })
                    .unwrap_or_else(|| json!({}));
                control = control.child(outline_btn(
                    &format!("settings-plugin-configure-{index}"),
                    loc(s, "配置", "Configure"),
                    Some(&icons::SLIDERS_HORIZONTAL),
                    true,
                    move |s: &mut AppState, tx: &mut Tx| {
                        let pretty = serde_json::to_string_pretty(&config_value)
                            .unwrap_or_else(|_| "{}".to_string());
                        s.m3.ps_config_plugin_id = Some(id_configure.clone());
                        set_edit(&mut s.m3.ps_config_json, pretty);
                        s.m3.data.remove("pluginConfigError");
                        tx.instant();
                    },
                    t,
                ));
            }
            if update_available {
                let id_update = id.clone();
                control = control.child(pill_btn(
                    &format!("settings-plugin-update-{index}"),
                    &loc(s, "更新", "Update"),
                    false,
                    false,
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        let mut params = workspace_params(s);
                        params["pluginId"] = json!(id_update.clone());
                        s.m3_rpc("plugins.update", params);
                        tx.instant();
                    },
                    t,
                ));
            }
            if builtin {
                let id_restore = id.clone();
                control = control.child(pill_btn(
                    &format!("settings-plugin-restore-{index}"),
                    &loc(s, "恢复", "Restore"),
                    false,
                    false,
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.m3_rpc(
                            "plugins.restoreBuiltin",
                            json!({ "pluginId": id_restore.clone() }),
                        );
                        tx.instant();
                    },
                    t,
                ));
            } else {
                let id_delete = id.clone();
                let scope_delete = scope.clone();
                control = control.child(confirm_action_button(
                    s,
                    &format!("settings-plugin-uninstall-{index}"),
                    &format!("plugin:{id}"),
                    "卸载",
                    "Uninstall",
                    "确认卸载",
                    "Confirm",
                    move |s: &mut AppState, tx: &mut Tx| {
                        let mut params = workspace_params(s);
                        params["pluginId"] = json!(id_delete.clone());
                        if !scope_delete.is_empty() {
                            params["scope"] = json!(scope_delete.clone());
                        }
                        s.m3_rpc("plugins.uninstall", params);
                        tx.instant();
                    },
                    t,
                ));
            }
            let row_key = if id.is_empty() {
                format!("settings-plugin-row-{index}")
            } else {
                format!("settings-plugin-row-{id}")
            };
            list_card = list_card.child(setting_row(&name, &desc, control, t).key(row_key));
        }
    }
    root = root.child(list_card);

    if let Some(config_id) = s.m3.ps_config_plugin_id.clone() {
        let plugin_name = installed
            .iter()
            .find(|item| vstr(item, "id") == config_id.as_str())
            .map(|item| {
                let name = vstr(item, "name").trim();
                if name.is_empty() {
                    config_id.clone()
                } else {
                    name.to_string()
                }
            })
            .unwrap_or_else(|| config_id.clone());
        let plugin_scope = installed
            .iter()
            .find(|item| vstr(item, "id") == config_id.as_str())
            .map(|item| vstr(item, "scope").to_string())
            .unwrap_or_default();
        let mut drawer = card(t).key("settings-plugin-config-drawer");
        drawer = drawer.child(
            row()
                .key("settings-plugin-config-header")
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text(format!("{} {}", loc(s, "配置", "Configure"), plugin_name))
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(icon_btn(
                    "settings-plugin-config-close",
                    &icons::X,
                    &loc(s, "关闭", "Close"),
                    |s: &mut AppState, tx: &mut Tx| {
                        s.m3.ps_config_plugin_id = None;
                        clear_edit(&mut s.m3.ps_config_json);
                        s.m3.data.remove("pluginConfigError");
                        tx.instant();
                    },
                    t,
                )),
        );
        if let Some(err) = s.m3.data.get("pluginConfigError").and_then(Value::as_str) {
            drawer = drawer.child(error_box(err, t).key("settings-plugin-config-error"));
        }
        let editor = area_input(
            &s.m3.ps_config_json,
            "{\n  \"key\": \"value\"\n}".to_string(),
            6,
            16,
            |s: &mut AppState| &mut s.m3.ps_config_json,
            |_s: &mut AppState, _tx: &mut Tx| {},
            |s: &mut AppState, tx: &mut Tx| {
                s.m3.ps_config_plugin_id = None;
                clear_edit(&mut s.m3.ps_config_json);
                s.m3.data.remove("pluginConfigError");
                tx.instant();
            },
            t,
            k,
        )
        .key("settings-plugin-config-json");
        drawer = drawer.child(
            field_box(
                loc(s, "userConfig JSON", "userConfig JSON"),
                area_box(editor, t),
                t,
            )
            .key("settings-plugin-config-json-field"),
        );
        let reset_id = config_id.clone();
        let reset_scope = plugin_scope.clone();
        let reset = outline_btn(
            "settings-plugin-config-reset",
            loc(s, "恢复默认配置", "Reset configuration"),
            None,
            true,
            move |s: &mut AppState, tx: &mut Tx| {
                let mut params = workspace_params(s);
                params["pluginId"] = json!(reset_id.clone());
                params["reset"] = json!(true);
                if !reset_scope.is_empty() {
                    params["scope"] = json!(reset_scope.clone());
                }
                s.m3_rpc("plugins.configure", params);
                clear_edit(&mut s.m3.ps_config_json);
                s.m3.data.remove("pluginConfigError");
                tx.instant();
            },
            t,
        );
        let save_id = config_id.clone();
        let save_scope = plugin_scope.clone();
        let save = save_button(
            "settings-plugin-config-save",
            &loc(s, "保存", "Save"),
            move |s: &mut AppState, tx: &mut Tx| {
                let raw = s.m3.ps_config_json.text.trim().to_string();
                let parsed = if raw.is_empty() {
                    Ok(json!({}))
                } else {
                    serde_json::from_str::<Value>(&raw)
                };
                let config = match parsed {
                    Ok(value) if value.is_object() => value,
                    Ok(_) => {
                        s.m3.data.insert(
                            "pluginConfigError".to_string(),
                            json!(loc(
                                s,
                                "配置必须是 JSON 对象",
                                "Configuration must be a JSON object"
                            )),
                        );
                        tx.instant();
                        return;
                    }
                    Err(err) => {
                        s.m3.data.insert(
                            "pluginConfigError".to_string(),
                            json!(format!("{}: {err}", loc(s, "无效的 JSON", "Invalid JSON"))),
                        );
                        tx.instant();
                        return;
                    }
                };
                s.m3.data.remove("pluginConfigError");
                let mut params = workspace_params(s);
                params["pluginId"] = json!(save_id.clone());
                params["config"] = config;
                if !save_scope.is_empty() {
                    params["scope"] = json!(save_scope.clone());
                }
                s.m3_rpc("plugins.configure", params);
                s.m3.ps_config_plugin_id = None;
                clear_edit(&mut s.m3.ps_config_json);
                tx.instant();
            },
            t,
        );
        drawer = drawer.child(
            row()
                .key("settings-plugin-config-actions")
                .w_full()
                .items_center()
                .justify_end()
                .gap(8.0)
                .child(reset)
                .child(save),
        );
        root = root.child(drawer);
    }
    root
}

// ── MCP ──────────────────────────────────────────────────────────────────────

fn mcp_reset_form(s: &mut AppState, _tx: &mut Tx) {
    clear_edit(&mut s.m3.mcp_name);
    clear_edit(&mut s.m3.mcp_command);
    clear_edit(&mut s.m3.mcp_args);
    clear_edit(&mut s.m3.mcp_url);
    clear_edit(&mut s.m3.mcp_env_text);
    clear_edit(&mut s.m3.mcp_headers_text);
    s.m3.mcp_transport = "stdio".to_string();
    s.m3.mcp_form_open = true;
}

fn mcp_oauth_status_label(s: &AppState, status: &str) -> String {
    let lower = status.trim().to_ascii_lowercase();
    match lower.as_str() {
        "" => loc(s, "未授权", "Not authorized"),
        "authorized" | "authorised" | "connected" | "ready" => loc(s, "已授权", "Authorized"),
        "pending" | "waiting" | "authorizing" | "connecting" => {
            loc(s, "等待授权", "Authorization pending")
        }
        "failed" | "error" => loc(s, "授权失败", "Authorization failed"),
        "untrusted" => loc(s, "未信任", "Untrusted"),
        "not_authorized" | "unauthorized" => loc(s, "未授权", "Not authorized"),
        _ => status.to_string(),
    }
}

fn mcp_oauth_button(
    s: &AppState,
    t: &ZCodeTokens,
    key: &str,
    index: usize,
    server_name: &str,
    auth_url: Option<String>,
    oauth_status: &str,
) -> El {
    let ty = t.typography();
    let status_label = mcp_oauth_status_label(s, oauth_status);
    let action = if auth_url.is_none() && oauth_status.trim().is_empty() {
        "start"
    } else {
        "status"
    };
    let action_label = if action == "start" {
        loc(s, "启动 OAuth", "Start OAuth")
    } else {
        loc(s, "检查授权状态", "Check OAuth status")
    };
    let action_key = if auth_url.is_some() {
        format!("{key}-status")
    } else {
        key.to_string()
    };
    let name_owned = server_name.to_string();
    let action_owned = action.to_string();
    let action_btn = outline_btn(
        &action_key,
        action_label,
        Some(if action == "start" {
            &icons::EXTERNAL_LINK
        } else {
            &icons::REFRESH_CW
        }),
        true,
        move |s: &mut AppState, tx: &mut Tx| {
            s.m3.data.insert(
                "mcpOAuthPendingServer".to_string(),
                json!(name_owned.clone()),
            );
            let mut params = json!({
                "action": action_owned.clone(),
                "serverName": name_owned.clone()
            });
            if let Some(ws) = active_workspace(s) {
                params["workspacePath"] = json!(ws);
            }
            s.m3_rpc("mcp.oauth", params);
            tx.instant();
        },
        t,
    );
    let mut buttons = row().items_center().gap(6.0).flex_wrap();
    if let Some(url) = auth_url {
        let url_owned = url;
        buttons = buttons.child(outline_btn(
            &format!("{key}-open"),
            loc(s, "打开授权", "Open authorization"),
            Some(&icons::EXTERNAL_LINK),
            true,
            move |_s: &mut AppState, tx: &mut Tx| {
                let _ = tx.open_url(&url_owned);
                tx.instant();
            },
            t,
        ));
    }
    buttons = buttons.child(action_btn);
    col()
        .key(format!("settings-mcp-oauth-box-{}", index))
        .items_end()
        .gap(2.0)
        .child(
            text(status_label)
                .key(format!("settings-mcp-oauth-status-{}", index))
                .font(ty.xs)
                .color(t.foreground_subtle),
        )
        .child(buttons)
}

fn mcp_local_server_row(s: &AppState, t: &ZCodeTokens, index: usize, server: &Value) -> El {
    let ty = t.typography();
    let name = if vstr(server, "name").trim().is_empty() {
        vstr(server, "id").to_string()
    } else {
        vstr(server, "name").to_string()
    };
    let scope = vstr(server, "scope").to_string();
    let transport = vstr(server, "transport").to_string();
    let command = vstr(server, "command").to_string();
    let args = vstr_vec(server, "args");
    let url = vstr(server, "url").to_string();
    let status = vstr(server, "status").to_string();
    let enabled = vbool(server, "enabled", true);
    let trust_relevant = scope == "workspace"
        || scope == "project"
        || server.get("workspaceTrust").is_some_and(Value::is_object)
        || status == "untrusted";
    let trusted = server
        .pointer("/workspaceTrust/trusted")
        .and_then(Value::as_bool)
        .or_else(|| server.get("trusted").and_then(Value::as_bool))
        .unwrap_or(!trust_relevant);
    let has_secrets = vbool(server, "hasSecrets", false);
    let env_keys = vstr_vec(server, "envKeys");
    let header_keys = vstr_vec(server, "headerKeys");
    let mut auth_url = mcp_auth_url(server);
    let mut oauth_status = mcp_oauth_status(server);
    if let Some(result) = mcp_oauth_pending_result(s, &name) {
        if let Some(url) = value_auth_url(result) {
            auth_url = Some(url);
        }
        if let Some(raw) = result.get("status").and_then(Value::as_str) {
            let normalized = normalize_oauth_status(raw);
            if !normalized.is_empty() {
                oauth_status = normalized;
            }
        }
    }
    let summary = if !command.is_empty() {
        let mut text = format!("{transport} · {command}");
        for arg in &args {
            text.push(' ');
            text.push_str(arg);
        }
        text
    } else if !url.is_empty() && scope != "workspace" && scope != "project" {
        format!("{transport} · {url}")
    } else if transport.is_empty() {
        loc(s, "MCP 服务器", "MCP server")
    } else {
        transport.clone()
    };
    let mut left = col()
        .key(format!("settings-mcp-info-{index}"))
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(6.0)
                .flex_wrap()
                .child(
                    text(name.clone())
                        .key(format!("settings-mcp-name-{index}"))
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .truncate()
                        .min_w(0.0),
                )
                .child(
                    badge(
                        &if transport.is_empty() {
                            "mcp".to_string()
                        } else {
                            transport.clone()
                        },
                        BadgeTone::Neutral,
                        t,
                    )
                    .key(format!("settings-mcp-transport-badge-{index}")),
                ),
        )
        .child(
            text(summary.clone())
                .key(format!("settings-mcp-summary-{index}"))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .wrap(),
        );
    if !env_keys.is_empty() || !header_keys.is_empty() {
        let mut parts = Vec::new();
        if !env_keys.is_empty() {
            parts.push(format!(
                "{}: {}",
                loc(s, "环境变量键", "Env keys"),
                env_keys.join(", ")
            ));
        }
        if !header_keys.is_empty() {
            parts.push(format!(
                "{}: {}",
                loc(s, "请求头键", "Header keys"),
                header_keys.join(", ")
            ));
        }
        left = left.child(
            text(parts.join(" · "))
                .key(format!("settings-mcp-secret-keys-{index}"))
                .font(ty.xs)
                .color(t.foreground_subtlest),
        );
    }
    let mut meta = row()
        .key(format!("settings-mcp-meta-{index}"))
        .items_center()
        .gap(4.0)
        .flex_wrap();
    let mut has_meta = false;
    if !enabled {
        has_meta = true;
        meta = meta.child(
            badge(&loc(s, "已停用", "Disabled"), BadgeTone::Neutral, t)
                .key(format!("settings-mcp-disabled-badge-{index}")),
        );
    }
    if !status.is_empty() {
        has_meta = true;
        let tone = mcp_status_tone(&status);
        meta =
            meta.child(badge(&status, tone, t).key(format!("settings-mcp-status-badge-{index}")));
    }
    if has_secrets {
        has_meta = true;
        meta = meta.child(
            badge(&loc(s, "含密钥", "Has secrets"), BadgeTone::Neutral, t)
                .key(format!("settings-mcp-secrets-badge-{index}")),
        );
    }
    if !scope.is_empty() {
        has_meta = true;
        meta = meta.child(
            badge(&scope, BadgeTone::Accent, t).key(format!("settings-mcp-scope-badge-{index}")),
        );
    }
    if has_meta {
        left = left.child(meta);
    }

    let name_trust = name.clone();
    let workspace_path = {
        let explicit = vstr(server, "workspacePath").trim().to_string();
        if explicit.is_empty() {
            active_workspace(s)
        } else {
            Some(explicit)
        }
    };
    let mut controls = row()
        .key(format!("settings-mcp-control-{index}"))
        .items_center()
        .justify_end()
        .gap(6.0)
        .flex_wrap();
    if trust_relevant {
        controls = controls.child(
            row()
                .key(format!("settings-mcp-trust-row-{index}"))
                .items_center()
                .gap(4.0)
                .child(
                    text(loc(s, "工作区信任", "Workspace trust"))
                        .font(ty.xs)
                        .color(t.foreground_subtle),
                )
                .child(toggle_btn(
                    &format!("settings-mcp-trust-{index}"),
                    trusted,
                    move |s: &mut AppState, tx: &mut Tx| {
                        let ws = workspace_path
                            .clone()
                            .or_else(|| active_workspace(s))
                            .unwrap_or_default();
                        if !ws.trim().is_empty() {
                            s.m3_rpc(
                                "mcp.setTrust",
                                json!({
                                    "workspacePath": ws,
                                    "serverName": name_trust.clone(),
                                    "trusted": !trusted
                                }),
                            );
                        }
                        tx.instant();
                    },
                    t,
                )),
        );
    }
    if transport != "stdio" || auth_url.is_some() || !oauth_status.is_empty() {
        controls = controls.child(mcp_oauth_button(
            s,
            t,
            &format!("settings-mcp-oauth-{index}"),
            index,
            &name,
            auth_url,
            &oauth_status,
        ));
    }
    if scope.is_empty() || scope == "user" {
        let name_delete = name.clone();
        controls = controls.child(confirm_action_button(
            s,
            &format!("settings-mcp-delete-{index}"),
            &format!("mcp:{name}"),
            "删除",
            "Delete",
            "确认删除",
            "Confirm",
            move |s: &mut AppState, tx: &mut Tx| {
                s.m3_rpc(
                    "mcp.delete",
                    json!({ "name": name_delete.clone(), "scope": "user" }),
                );
                tx.instant();
            },
            t,
        ));
    }
    let row_key = if name.is_empty() {
        format!("settings-mcp-row-{index}")
    } else {
        format!("settings-mcp-row-{index}-{name}")
    };
    col()
        .key(row_key)
        .w_full()
        .padding(10.0)
        .radius(10.0)
        .fill(t.card)
        .border(1.0, t.border)
        .child(
            row()
                .w_full()
                .items_start()
                .justify_between()
                .gap(10.0)
                .flex_wrap()
                .child(left)
                .child(controls),
        )
}

fn mcp_plugin_group_row(
    s: &AppState,
    t: &ZCodeTokens,
    group_index: usize,
    plugin_name: &str,
    servers: &[Value],
) -> El {
    let ty = t.typography();
    let mut group = col()
        .key(format!("settings-mcp-plugin-group-{group_index}"))
        .w_full()
        .gap(6.0);
    group = group.child(
        row()
            .key(format!("settings-mcp-plugin-header-{group_index}"))
            .w_full()
            .items_center()
            .gap(8.0)
            .child(
                text(plugin_name.to_string())
                    .font(ty.sm_medium)
                    .color(t.foreground_subtle)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                text(format!("{}", servers.len()))
                    .key(format!("settings-mcp-plugin-count-{group_index}"))
                    .font(ty.xs)
                    .color(t.foreground_subtlest),
            ),
    );
    for (row_index, server) in servers.iter().enumerate() {
        let (_, display_name) = mcp_plugin_group(server);
        let name = if display_name.trim().is_empty() {
            vstr(server, "name").to_string()
        } else {
            display_name
        };
        let status = vstr(server, "status").to_string();
        let error = server
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let auth_url = mcp_auth_url(server);
        let oauth_status = mcp_oauth_status(server);
        let normalized_status = status.trim().to_ascii_lowercase();
        let status_failed = !error.trim().is_empty()
            || matches!(
                normalized_status.as_str(),
                "error" | "failed" | "fail" | "untrusted"
            );
        let desc = if status_failed {
            loc(
                s,
                "连接异常，请检查配置。",
                "Connection error. Check the configuration.",
            )
        } else if matches!(
            normalized_status.as_str(),
            "connected" | "ready" | "authorized" | "authorised"
        ) {
            loc(
                s,
                "该插件 MCP 服务器已连接并可用。",
                "This plugin MCP server is connected and ready.",
            )
        } else {
            loc(s, "当前未连接。", "Not connected.")
        };
        let info = col()
            .key(format!(
                "settings-mcp-plugin-info-{group_index}-{row_index}"
            ))
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(
                text(name.clone())
                    .key(format!(
                        "settings-mcp-plugin-name-{group_index}-{row_index}"
                    ))
                    .font(ty.sm_medium)
                    .color(t.foreground)
                    .truncate()
                    .min_w(0.0),
            )
            .child(
                text(desc)
                    .key(format!(
                        "settings-mcp-plugin-desc-{group_index}-{row_index}"
                    ))
                    .font(ty.xs)
                    .color(t.foreground_subtle)
                    .truncate()
                    .min_w(0.0),
            );
        let dot_color = mcp_status_dot_color(&status, &error, t);
        let icon_tile = mcp_plugin_icon_tile(plugin_name, &name, server, t);
        let icon_with_dot = el()
            .key(format!(
                "settings-mcp-plugin-icon-{group_index}-{row_index}"
            ))
            .size(28.0, 28.0)
            .shrink_by(0.0)
            .child(icon_tile)
            .child(
                el().key(format!(
                    "settings-mcp-plugin-status-dot-{group_index}-{row_index}"
                ))
                .pin(None, None, Some(-2.0), Some(-2.0))
                .size(8.0, 8.0)
                .radius(4.0)
                .fill(dot_color)
                .border(1.5, t.background),
            );
        let main = row()
            .key(format!(
                "settings-mcp-plugin-main-{group_index}-{row_index}"
            ))
            .grow(1.0)
            .min_w(0.0)
            .items_center()
            .gap(8.0)
            .child(icon_with_dot)
            .child(info);
        let mut controls = row().items_center().gap(6.0).flex_wrap();
        if !status.is_empty() {
            let tone = if status_failed {
                BadgeTone::Danger
            } else {
                mcp_status_tone(&status)
            };
            controls = controls.child(badge(&status, tone, t).key(format!(
                "settings-mcp-plugin-status-{group_index}-{row_index}"
            )));
        }
        if !oauth_status.is_empty() || auth_url.is_some() {
            controls = controls.child(mcp_oauth_button(
                s,
                t,
                &format!("settings-mcp-plugin-oauth-{group_index}-{row_index}"),
                group_index * 100 + row_index,
                vstr(server, "name"),
                auth_url,
                &oauth_status,
            ));
        }
        group = group.child(
            row()
                .key(format!("settings-mcp-plugin-row-{group_index}-{row_index}"))
                .w_full()
                .items_center()
                .justify_between()
                .gap(8.0)
                .flex_wrap()
                .padding(8.0)
                .radius(8.0)
                .fill(t.background)
                .border(1.0, t.border)
                .child(main)
                .child(controls),
        );
    }
    group
}

fn mcp_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let keys = [
        "mcp",
        "mcp.list",
        "mcp.save",
        "mcp.delete",
        "mcp.setTrust",
        "mcp.oauth",
    ];
    let query = mcp_search_query(s);
    let all_servers: Vec<Value> = field_arr(s.m3_get("mcp"), "servers")
        .iter()
        .cloned()
        .collect();
    let mut local_servers: Vec<Value> = all_servers
        .iter()
        .filter(|server| !mcp_is_plugin(server))
        .cloned()
        .collect();
    let mut plugin_servers: Vec<Value> = all_servers
        .iter()
        .filter(|server| mcp_is_plugin(server))
        .cloned()
        .collect();
    if !query.is_empty() {
        local_servers.retain(|server| {
            matches_query(
                &query,
                &[
                    vstr(server, "name"),
                    vstr(server, "id"),
                    vstr(server, "url"),
                    vstr(server, "command"),
                ],
            )
        });
        plugin_servers.retain(|server| {
            let (plugin_name, display_name) = mcp_plugin_group(server);
            matches_query(
                &query,
                &[
                    vstr(server, "name"),
                    vstr(server, "id"),
                    vstr(server, "pluginName"),
                    plugin_name.as_str(),
                    display_name.as_str(),
                ],
            )
        });
    }
    let total_visible = local_servers.len() + plugin_servers.len();
    let mut root = col().key("settings-capabilities-mcp").w_full().gap(12.0);
    let scope_trigger = row()
        .key("settings-mcp-scope-trigger")
        .h(28.0)
        .px(10.0)
        .items_center()
        .gap(5.0)
        .radius(9999.0)
        .fill(Color::TRANSPARENT)
        .border(1.0, t.border)
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(loc(s, "本机 · 用户", "This device · User"))
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.mcp_scope_popover_open = !s.mcp_scope_popover_open;
            tx.instant();
        })
        .child(icons::icon_el(&icons::MONITOR, 14.0, t.foreground_subtle))
        .child(
            text(loc(s, "本机 · 用户", "This device · User"))
                .font(ty.sm_medium)
                .color(t.foreground),
        )
        .child(icons::icon_el(
            &icons::CHEVRON_DOWN,
            12.0,
            t.foreground_subtle,
        ));
    let top_bar = row()
        .key("settings-mcp-topbar")
        .w_full()
        .items_center()
        .justify_between()
        .gap(12.0)
        .flex_wrap()
        .child(
            row()
                .key("settings-mcp-scope-title")
                .items_center()
                .gap(8.0)
                .child(scope_trigger)
                .child(
                    row()
                        .key("settings-mcp-separator")
                        .w(1.0)
                        .h(16.0)
                        .fill(t.border),
                )
                .child(
                    text(format!("MCP {total_visible}"))
                        .key("settings-mcp-count")
                        .font(ty.base_medium)
                        .color(t.foreground),
                ),
        )
        .child(mcp_search_box(s, t));
    root = root
        .child(
            section_header(&loc(s, "MCP 服务器", "MCP Servers"), "", t).key("settings-mcp-heading"),
        )
        .child(top_bar);
    if s.mcp_scope_popover_open {
        root = root.child(
            col()
                .key("settings-mcp-scope-popover")
                .w_full()
                .min_w(0.0)
                .gap(4.0)
                .padding(12.0)
                .radius(10.0)
                .fill(t.popover)
                .border(1.0, t.popover_border)
                .shadow(6.0, 20.0, Color::BLACK.alpha(0.25))
                .child(
                    text(loc(
                        s,
                        "当前范围：本机用户",
                        "Current scope: local user",
                    ))
                    .key("settings-mcp-scope-popover-title")
                    .font(ty.sm_medium)
                    .color(t.foreground),
                )
                .child(
                    text(loc(
                        s,
                        "仅管理这台设备当前用户的 MCP 服务器。远程设备作用域需要官方桌面宿主支持。",
                        "Manages MCP servers for the current user on this device only. Remote device scopes require the official desktop host.",
                    ))
                    .key("settings-mcp-scope-popover-desc")
                    .font(ty.xs)
                    .color(t.foreground_subtle)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
                ),
        );
    }

    let more_open =
        s.m3.data
            .get("mcpMoreOpen")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let installed_header = row()
        .key("settings-mcp-installed-header")
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .flex_wrap()
        .child(
            text(format!(
                "{} {}",
                loc(s, "已安装", "Installed"),
                local_servers.len()
            ))
            .key("settings-mcp-installed-count")
            .font(ty.base_medium)
            .color(t.foreground),
        )
        .child(
            row()
                .key("settings-mcp-installed-actions")
                .items_center()
                .gap(4.0)
                .flex_wrap()
                .child(icon_btn(
                    "settings-mcp-more",
                    &icons::ELLIPSIS,
                    &loc(s, "更多", "More"),
                    |s: &mut AppState, tx: &mut Tx| {
                        let current =
                            s.m3.data
                                .get("mcpMoreOpen")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                        s.m3.data.insert("mcpMoreOpen".to_string(), json!(!current));
                        tx.instant();
                    },
                    t,
                ))
                .child(icon_btn(
                    "mcp-settings-refresh",
                    &icons::REFRESH_CW,
                    &loc(s, "刷新", "Refresh"),
                    |s: &mut AppState, tx: &mut Tx| {
                        s.m3_rpc("mcp.list", workspace_params(s));
                        tx.instant();
                    },
                    t,
                ))
                .child(pill_btn(
                    "settings-mcp-add",
                    &loc(s, "+ 新建", "+ New"),
                    false,
                    true,
                    false,
                    mcp_reset_form,
                    t,
                )),
        );
    root = root.child(installed_header);
    if more_open {
        root = root.child(
            row()
                .key("settings-mcp-more-menu")
                .w_full()
                .items_center()
                .gap(8.0)
                .padding(6.0)
                .radius(8.0)
                .fill(t.background)
                .border(1.0, t.border)
                .child(outline_btn(
                    "settings-mcp-import-menu",
                    loc(s, "导入", "Import"),
                    Some(&icons::DOWNLOAD),
                    true,
                    |s: &mut AppState, tx: &mut Tx| open_import_modal(s, tx, "mcp"),
                    t,
                )),
        );
    }
    if let Some(err) = error_any(s, &keys) {
        root = root.child(error_box(&err, t).key("settings-mcp-error"));
    }
    if loading_any(s, &keys) && all_servers.is_empty() {
        root = root.child(
            loading_box(
                &loc(s, "正在加载 MCP 服务器...", "Loading MCP servers..."),
                t,
                k,
            )
            .key("settings-mcp-loading"),
        );
    } else {
        if local_servers.is_empty() && query.is_empty() {
            root = root.child(
                col()
                    .key("settings-mcp-empty")
                    .w_full()
                    .items_center()
                    .gap(10.0)
                    .padding(24.0)
                    .radius(12.0)
                    .fill(t.card)
                    .border(1.0, t.border)
                    .child(
                        text(loc(
                            s,
                            "暂无已安装的 MCP 服务器",
                            "No installed MCP servers",
                        ))
                        .font(ty.base_medium)
                        .color(t.foreground),
                    )
                    .child(
                        text(loc(
                            s,
                            "添加 MCP 服务器以扩展工具能力，或从外部 Agent 导入现有配置。",
                            "Add an MCP server to extend tools, or import existing configuration from external agents.",
                        ))
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .wrap(),
                    )
                    .child(
                        row()
                            .items_center()
                            .justify_center()
                            .gap(8.0)
                            .flex_wrap()
                            .child(pill_btn(
                                "settings-mcp-empty-new",
                                &loc(s, "+ 新建 MCP 服务器", "+ New MCP server"),
                                false,
                                true,
                                false,
                                mcp_reset_form,
                                t,
                            ))
                            .child(outline_btn(
                                "settings-mcp-empty-import",
                                loc(s, "导入", "Import"),
                                Some(&icons::DOWNLOAD),
                                true,
                                |s: &mut AppState, tx: &mut Tx| {
                                    open_import_modal(s, tx, "mcp")
                                },
                                t,
                            )),
                    ),
            );
        } else if local_servers.is_empty() && plugin_servers.is_empty() {
            root = root.child(
                row()
                    .key("settings-mcp-search-empty")
                    .w_full()
                    .padding(20.0)
                    .items_center()
                    .justify_center()
                    .child(
                        text(loc(s, "未找到匹配的 MCP 服务器", "No matching MCP servers"))
                            .font(ty.sm)
                            .color(t.foreground_subtle),
                    ),
            );
        } else if !local_servers.is_empty() {
            let mut local_list = col().key("settings-mcp-local-list").w_full().gap(8.0);
            for (index, server) in local_servers.iter().enumerate() {
                local_list = local_list.child(mcp_local_server_row(s, t, index, server));
            }
            root = root.child(local_list);
        }
        if !plugin_servers.is_empty() {
            let mut groups: Vec<(String, Vec<Value>)> = Vec::new();
            for server in &plugin_servers {
                let (group, _) = mcp_plugin_group(server);
                if let Some((_, servers)) = groups
                    .iter_mut()
                    .find(|(existing, _)| existing.eq_ignore_ascii_case(group.as_str()))
                {
                    servers.push(server.clone());
                } else {
                    groups.push((group, vec![server.clone()]));
                }
            }
            groups.sort_by(|left, right| {
                left.0
                    .to_ascii_lowercase()
                    .cmp(&right.0.to_ascii_lowercase())
            });
            for (group_index, (plugin_name, servers)) in groups.iter().enumerate() {
                root = root.child(mcp_plugin_group_row(
                    s,
                    t,
                    group_index,
                    plugin_name,
                    servers,
                ));
            }
        }
    }

    if s.m3.mcp_form_open {
        let mut form = card(t).key("settings-mcp-form");
        form = form.child(
            text(loc(s, "添加 MCP 服务器", "Add MCP server"))
                .font(ty.base_medium)
                .color(t.foreground)
                .key("settings-mcp-form-title"),
        );
        let close_form = |s: &mut AppState, tx: &mut Tx| {
            s.m3.mcp_form_open = false;
            tx.instant();
        };
        let name_input = escape_input(
            base_input(
                &s.m3.mcp_name,
                loc(s, "服务器名称", "Server name"),
                |s: &mut AppState| &mut s.m3.mcp_name,
                t,
            ),
            close_form,
        )
        .build(k);
        form = form.child(
            field_box(loc(s, "名称", "Name"), input_box(name_input, t), t)
                .key("settings-mcp-name-field"),
        );
        let transport = s.m3.mcp_transport.clone();
        let mut transport_row = row().items_center().gap(6.0).flex_wrap();
        for (value, label) in [("stdio", "stdio"), ("http", "HTTP"), ("sse", "SSE")] {
            let active = transport == value;
            let val_owned = value.to_string();
            transport_row = transport_row.child(pill_btn(
                &format!("settings-mcp-transport-{value}"),
                label,
                active,
                active,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.m3.mcp_transport = val_owned.clone();
                    tx.instant();
                },
                t,
            ));
        }
        form = form.child(
            field_box(loc(s, "传输方式", "Transport"), transport_row, t)
                .key("settings-mcp-transport-field"),
        );
        if transport == "stdio" {
            let command_input = escape_input(
                base_input(
                    &s.m3.mcp_command,
                    loc(s, "命令，例如 npx", "Command, e.g. npx"),
                    |s: &mut AppState| &mut s.m3.mcp_command,
                    t,
                ),
                close_form,
            )
            .build(k);
            let args_input = escape_input(
                base_input(
                    &s.m3.mcp_args,
                    loc(s, "参数（空格分隔）", "Arguments (space-separated)"),
                    |s: &mut AppState| &mut s.m3.mcp_args,
                    t,
                ),
                close_form,
            )
            .build(k);
            form = form
                .child(
                    field_box(loc(s, "命令", "Command"), input_box(command_input, t), t)
                        .key("settings-mcp-command-field"),
                )
                .child(
                    field_box(loc(s, "参数", "Arguments"), input_box(args_input, t), t)
                        .key("settings-mcp-args-field"),
                );
        } else {
            let url_input = escape_input(
                base_input(
                    &s.m3.mcp_url,
                    "https://example.com/mcp".to_string(),
                    |s: &mut AppState| &mut s.m3.mcp_url,
                    t,
                ),
                close_form,
            )
            .build(k);
            form = form.child(
                field_box(loc(s, "URL", "URL"), input_box(url_input, t), t)
                    .key("settings-mcp-url-field"),
            );
        }
        if transport == "stdio" {
            let env_input = area_input(
                &s.m3.mcp_env_text,
                "KEY=VALUE".to_string(),
                3,
                8,
                |s: &mut AppState| &mut s.m3.mcp_env_text,
                |_s: &mut AppState, _tx: &mut Tx| {},
                close_form,
                t,
                k,
            )
            .key("settings-mcp-env-input");
            form = form.child(
                field_box(
                    loc(
                        s,
                        "环境变量（只写，保存后立即清除）",
                        "Environment variables (write-only, cleared on save)",
                    ),
                    area_box(env_input, t),
                    t,
                )
                .key("settings-mcp-env-field"),
            );
        } else {
            let headers_input = area_input(
                &s.m3.mcp_headers_text,
                "Authorization: Bearer token\nX-Custom-Header: value".to_string(),
                3,
                8,
                |s: &mut AppState| &mut s.m3.mcp_headers_text,
                |_s: &mut AppState, _tx: &mut Tx| {},
                close_form,
                t,
                k,
            )
            .key("settings-mcp-headers-input");
            form = form.child(
                field_box(
                    loc(
                        s,
                        "请求头（只写，Key: Value）",
                        "Headers (write-only, Key: Value)",
                    ),
                    area_box(headers_input, t),
                    t,
                )
                .key("settings-mcp-headers-field"),
            );
        }
        let cancel = cancel_button(
            "settings-mcp-cancel",
            &loc(s, "取消", "Cancel"),
            |s: &mut AppState, tx: &mut Tx| {
                s.m3.mcp_form_open = false;
                clear_edit(&mut s.m3.mcp_env_text);
                clear_edit(&mut s.m3.mcp_headers_text);
                tx.instant();
            },
            t,
        );
        let save = save_button(
            "settings-mcp-save",
            &loc(s, "保存", "Save"),
            |s: &mut AppState, tx: &mut Tx| {
                let name = s.m3.mcp_name.text.trim().to_string();
                if name.is_empty() {
                    s.m3.status_notice =
                        Some(loc(s, "请填写服务器名称", "Server name is required"));
                    tx.instant();
                    return;
                }
                let transport = s.m3.mcp_transport.clone();
                let mut params = json!({
                    "name": name,
                    "transport": transport,
                    "enabled": true,
                    "scope": "user"
                });
                if transport == "stdio" {
                    let command = s.m3.mcp_command.text.trim().to_string();
                    if !command.is_empty() {
                        params["command"] = json!(command);
                    }
                    let args: Vec<String> =
                        s.m3.mcp_args
                            .text
                            .split_whitespace()
                            .map(str::to_string)
                            .collect();
                    if !args.is_empty() {
                        params["args"] = json!(args);
                    }
                } else {
                    let url = s.m3.mcp_url.text.trim().to_string();
                    if !url.is_empty() {
                        params["url"] = json!(url);
                    }
                }
                let mut env = serde_json::Map::new();
                for line in s.m3.mcp_env_text.text.lines() {
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    if let Some((key, value)) = line.split_once('=') {
                        let key = key.trim();
                        if !key.is_empty() {
                            env.insert(key.to_string(), Value::String(value.trim().to_string()));
                        }
                    }
                }
                if !env.is_empty() {
                    params["env"] = Value::Object(env);
                }
                let mut headers = serde_json::Map::new();
                for line in s.m3.mcp_headers_text.text.lines() {
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    if let Some((key, value)) = line.split_once(':') {
                        let key = key.trim();
                        if !key.is_empty() {
                            headers
                                .insert(key.to_string(), Value::String(value.trim().to_string()));
                        }
                    }
                }
                if !headers.is_empty() {
                    params["headers"] = Value::Object(headers);
                }
                s.m3_rpc("mcp.save", params);
                s.m3.mcp_form_open = false;
                clear_edit(&mut s.m3.mcp_name);
                clear_edit(&mut s.m3.mcp_command);
                clear_edit(&mut s.m3.mcp_args);
                clear_edit(&mut s.m3.mcp_url);
                clear_edit(&mut s.m3.mcp_env_text);
                clear_edit(&mut s.m3.mcp_headers_text);
                tx.instant();
            },
            t,
        );
        form = form.child(
            row()
                .key("settings-mcp-form-actions")
                .w_full()
                .justify_end()
                .items_center()
                .gap(8.0)
                .flex_wrap()
                .child(cancel)
                .child(save),
        );
        root = root.child(form);
    }
    if let Some(modal) = import_modal_view(s, t, k) {
        root = root.child(modal);
    }
    root
}

// ── Skills ───────────────────────────────────────────────────────────────────

fn skill_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let keys = [
        "skills",
        "skills.list",
        "skills.setEnabled",
        "skills.delete",
        "skills.setCommon",
    ];
    let search = search_field!(
        s,
        skill_search,
        "settings-skill-search",
        loc(s, "搜索技能...", "Search skills..."),
        k,
        t
    );
    let mut list_card = card(t).key("settings-skill-list-card");
    if let Some(err) = error_any(s, &keys) {
        list_card = list_card.child(error_box(&err, t).key("settings-skill-error"));
    }
    let skills = field_arr(s.m3_get("skills"), "skills");
    let query = s.m3.skill_search.text.as_str();
    let filtered: Vec<&Value> = skills
        .iter()
        .filter(|item| {
            matches_query(
                query,
                &[
                    vstr(item, "id"),
                    vstr(item, "name"),
                    vstr(item, "description"),
                    vstr(item, "source"),
                    vstr(item, "scope"),
                    vstr(item, "pluginName"),
                ],
            )
        })
        .collect();
    if loading_any(s, &keys) && skills.is_empty() {
        list_card = list_card.child(
            loading_box(&loc(s, "正在加载技能...", "Loading skills..."), t, k)
                .key("settings-skill-loading"),
        );
    } else if skills.is_empty() {
        list_card = list_card.child(
            empty_box(
                &loc(s, "暂无技能", "No skills"),
                &loc(
                    s,
                    "工作区、用户或插件提供的技能会显示在这里。",
                    "Skills from workspaces, users, or plugins will appear here.",
                ),
                t,
            )
            .key("settings-skill-empty"),
        );
    } else if filtered.is_empty() {
        list_card = list_card.child(
            empty_box(&loc(s, "未找到匹配技能", "No matching skills"), "", t)
                .key("settings-skill-empty-filter"),
        );
    } else {
        for (index, item) in filtered.iter().enumerate() {
            let id = vstr(item, "id").to_string();
            let name = if vstr(item, "name").trim().is_empty() {
                id.clone()
            } else {
                vstr(item, "name").to_string()
            };
            let description = vstr(item, "description").to_string();
            let source = vstr(item, "source").to_string();
            let scope = vstr(item, "scope").to_string();
            let plugin_name = vstr(item, "pluginName").to_string();
            let path = vstr(item, "path").to_string();
            let enabled = vbool(item, "enabled", true);
            let is_common = vbool(item, "isCommon", false);
            let is_plugin = scope == "plugin"
                || source == "plugin"
                || !plugin_name.is_empty()
                || id.starts_with("skill:plugin:");
            let mut desc_parts: Vec<String> = Vec::new();
            if !description.is_empty() {
                desc_parts.push(description);
            }
            if !plugin_name.is_empty() {
                desc_parts.push(format!("{}: {plugin_name}", loc(s, "插件", "Plugin")));
            }
            if !path.is_empty() {
                desc_parts.push(path);
            }
            let desc = desc_parts.join(" · ");
            let mut control = row()
                .key(format!("settings-skill-control-{index}"))
                .items_center()
                .gap(6.0)
                .flex_wrap();
            if !source.is_empty() {
                control = control.child(
                    badge(&source, BadgeTone::Accent, t)
                        .key(format!("settings-skill-source-badge-{index}")),
                );
            }
            if !scope.is_empty() && !scope.eq_ignore_ascii_case(&source) {
                control = control.child(
                    badge(&scope, BadgeTone::Neutral, t)
                        .key(format!("settings-skill-scope-badge-{index}")),
                );
            }
            if is_common {
                control = control.child(
                    badge(&loc(s, "通用", "Common"), BadgeTone::Success, t)
                        .key(format!("settings-skill-common-badge-{index}")),
                );
            }
            if is_plugin {
                control = control.child(
                    badge(
                        &loc(s, "由插件管理", "Managed by plugin"),
                        BadgeTone::Neutral,
                        t,
                    )
                    .key(format!("settings-skill-plugin-badge-{index}")),
                );
            } else {
                if !id.is_empty() {
                    let id_common = id.clone();
                    let label = if is_common {
                        loc(s, "从通用目录移除", "Remove from common")
                    } else {
                        loc(s, "复制到通用目录", "Copy to common")
                    };
                    control = control.child(outline_btn(
                        &format!("settings-skill-common-{index}"),
                        label,
                        Some(&icons::FOLDER_OPEN),
                        true,
                        move |s: &mut AppState, tx: &mut Tx| {
                            let mut params = workspace_params(s);
                            params["id"] = json!(id_common.clone());
                            params["common"] = json!(!is_common);
                            s.m3_rpc("skills.setCommon", params);
                            tx.instant();
                        },
                        t,
                    ));
                }
                let id_toggle = id.clone();
                control = control.child(toggle_btn(
                    &format!("settings-skill-toggle-{index}"),
                    enabled,
                    move |s: &mut AppState, tx: &mut Tx| {
                        let mut params = workspace_params(s);
                        params["id"] = json!(id_toggle.clone());
                        params["enabled"] = json!(!enabled);
                        s.m3_rpc("skills.setEnabled", params);
                        tx.instant();
                    },
                    t,
                ));
                let id_delete = id.clone();
                control = control.child(confirm_action_button(
                    s,
                    &format!("settings-skill-delete-{index}"),
                    &format!("skill:{id}"),
                    "删除",
                    "Delete",
                    "确认删除",
                    "Confirm",
                    move |s: &mut AppState, tx: &mut Tx| {
                        let mut params = workspace_params(s);
                        params["id"] = json!(id_delete.clone());
                        s.m3_rpc("skills.delete", params);
                        tx.instant();
                    },
                    t,
                ));
            }
            let row_key = if id.is_empty() {
                format!("settings-skill-row-{index}")
            } else {
                format!("settings-skill-row-{id}")
            };
            list_card = list_card.child(setting_row(&name, &desc, control, t).key(row_key));
        }
    }
    let mut root = col()
        .key("settings-capabilities-skill")
        .w_full()
        .gap(14.0)
        .child(section_header(
            &loc(s, "技能", "Skills"),
            &loc(
                s,
                "技能由工作区、用户目录与插件提供，可按需启用或删除。",
                "Skills come from workspaces, user directories, and plugins; enable or remove them as needed.",
            ),
            t,
        ))
        .child(search)
        .child(
            row()
                .key("settings-skill-actions")
                .w_full()
                .items_center()
                .justify_end()
                .gap(8.0)
                .flex_wrap()
                .child(outline_btn(
                    "settings-skill-import",
                    loc(s, "导入", "Import"),
                    Some(&icons::DOWNLOAD),
                    true,
                    |s: &mut AppState, tx: &mut Tx| open_import_modal(s, tx, "skill"),
                    t,
                )),
        )
        .child(list_card);
    if let Some(modal) = import_modal_view(s, t, k) {
        root = root.child(modal);
    }
    root
}

// ── Commands ─────────────────────────────────────────────────────────────────

fn command_rows(s: &AppState) -> Vec<Value> {
    if let Some(value) = s.m3_get("commands") {
        if let Some(arr) = value.as_array() {
            return arr.clone();
        }
        if let Some(arr) = value.get("commands").and_then(Value::as_array) {
            return arr.clone();
        }
    }
    s.mention_commands
        .iter()
        .map(|command| {
            json!({
                "name": command.name,
                "description": command.description,
                "argumentHint": command.input_hint,
                "source": command.source,
                "enabled": true
            })
        })
        .collect()
}

fn commands_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let keys = [
        "commands",
        "commands.list",
        "commands.save",
        "commands.delete",
        "commands.setEnabled",
    ];
    let search = search_field!(
        s,
        command_search,
        "settings-command-search",
        loc(s, "搜索命令...", "Search commands..."),
        k,
        t
    );
    let add_label = loc(s, "添加命令", "Add command");
    let add = save_button(
        "settings-command-add",
        &add_label,
        |s: &mut AppState, tx: &mut Tx| {
            clear_edit(&mut s.m3.cmd_name);
            clear_edit(&mut s.m3.cmd_desc);
            clear_edit(&mut s.m3.cmd_hint);
            clear_edit(&mut s.m3.cmd_body);
            s.m3.cmd_edit_mode = false;
            s.m3.cmd_form_open = true;
            tx.instant();
        },
        t,
    );
    let mut list_card = card(t).key("settings-command-list-card");
    if let Some(err) = error_any(s, &keys) {
        list_card = list_card.child(error_box(&err, t).key("settings-command-error"));
    }
    let rows = command_rows(s);
    let query = s.m3.command_search.text.as_str();
    let filtered: Vec<Value> = rows
        .into_iter()
        .filter(|item| {
            matches_query(
                query,
                &[
                    vstr(item, "name"),
                    vstr(item, "description"),
                    vstr(item, "argumentHint"),
                    vstr(item, "inputHint"),
                    vstr(item, "body"),
                    vstr(item, "source"),
                ],
            )
        })
        .collect();
    if loading_any(s, &keys) && filtered.is_empty() {
        list_card = list_card.child(
            loading_box(&loc(s, "正在加载命令...", "Loading commands..."), t, k)
                .key("settings-command-loading"),
        );
    } else if filtered.is_empty() {
        let empty_title = if query.trim().is_empty() {
            loc(s, "暂无命令", "No commands")
        } else {
            loc(s, "未找到匹配命令", "No matching commands")
        };
        list_card = list_card.child(empty_box(&empty_title, "", t).key("settings-command-empty"));
    } else {
        for (index, item) in filtered.iter().enumerate() {
            let name = vstr(item, "name").to_string();
            let display_name = if name.starts_with('/') {
                name.clone()
            } else {
                format!("/{name}")
            };
            let description = vstr(item, "description").to_string();
            let mut hint = vstr(item, "argumentHint").to_string();
            if hint.is_empty() {
                hint = vstr(item, "inputHint").to_string();
            }
            let source = vstr(item, "source").to_string();
            let body_text = vstr(item, "body").to_string();
            let enabled = vbool(item, "enabled", true);
            let is_builtin =
                source.eq_ignore_ascii_case("builtin") || source.eq_ignore_ascii_case("built-in");
            let mut desc_parts: Vec<String> = Vec::new();
            if !description.is_empty() {
                desc_parts.push(description);
            }
            if !hint.is_empty() {
                desc_parts.push(hint.clone());
            }
            let desc = desc_parts.join(" · ");
            let mut control = row()
                .key(format!("settings-command-control-{index}"))
                .items_center()
                .gap(6.0)
                .flex_wrap();
            if is_builtin {
                control = control.child(
                    badge(&loc(s, "内置", "Built-in"), BadgeTone::Neutral, t)
                        .key(format!("settings-command-builtin-badge-{index}")),
                );
            } else {
                if !source.is_empty() {
                    control = control.child(
                        badge(&source, BadgeTone::Neutral, t)
                            .key(format!("settings-command-source-badge-{index}")),
                    );
                }
                if !enabled {
                    control = control.child(
                        badge(&loc(s, "已禁用", "Disabled"), BadgeTone::Warning, t)
                            .key(format!("settings-command-disabled-badge-{index}")),
                    );
                }
                let name_toggle = name.clone();
                control = control.child(toggle_btn(
                    &format!("settings-command-toggle-{index}"),
                    enabled,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.m3_rpc(
                            "commands.setEnabled",
                            json!({ "name": name_toggle.clone(), "enabled": !enabled }),
                        );
                        tx.instant();
                    },
                    t,
                ));
                let name_edit = name.clone();
                let desc_edit = vstr(item, "description").to_string();
                let hint_edit = hint.clone();
                let body_edit = body_text.clone();
                control = control.child(pill_btn(
                    &format!("settings-command-edit-{index}"),
                    &loc(s, "编辑", "Edit"),
                    false,
                    false,
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        set_edit(&mut s.m3.cmd_name, name_edit.clone());
                        set_edit(&mut s.m3.cmd_desc, desc_edit.clone());
                        set_edit(&mut s.m3.cmd_hint, hint_edit.clone());
                        set_edit(&mut s.m3.cmd_body, body_edit.clone());
                        s.m3.cmd_edit_mode = true;
                        s.m3.cmd_form_open = true;
                        tx.instant();
                    },
                    t,
                ));
                let name_delete = name.clone();
                control = control.child(confirm_action_button(
                    s,
                    &format!("settings-command-delete-{index}"),
                    &format!("command:{name}"),
                    "删除",
                    "Delete",
                    "确认删除",
                    "Confirm",
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.m3_rpc("commands.delete", json!({ "name": name_delete.clone() }));
                        tx.instant();
                    },
                    t,
                ));
            }
            let row_key = if name.is_empty() {
                format!("settings-command-row-{index}")
            } else {
                format!("settings-command-row-{name}")
            };
            let mut row_el = setting_row(&display_name, &desc, control, t);
            if !is_builtin && !enabled {
                row_el = row_el.opacity(0.65);
            }
            list_card = list_card.child(row_el.key(row_key));
        }
    }
    let mut root = col()
        .key("settings-capabilities-commands")
        .w_full()
        .gap(14.0)
        .child(section_header(
            &loc(s, "命令", "Commands"),
            &loc(
                s,
                "自定义斜杠命令；可在新会话中通过 /名称 调用。",
                "Custom slash commands; invoke them with /name in a new session.",
            ),
            t,
        ))
        .child(search)
        .child(
            row()
                .key("settings-command-add-row")
                .w_full()
                .items_center()
                .justify_end()
                .gap(8.0)
                .flex_wrap()
                .child(outline_btn(
                    "settings-command-import",
                    loc(s, "导入", "Import"),
                    Some(&icons::DOWNLOAD),
                    true,
                    |s: &mut AppState, tx: &mut Tx| open_import_modal(s, tx, "command"),
                    t,
                ))
                .child(add),
        )
        .child(list_card);

    if s.m3.cmd_form_open {
        let title = if s.m3.cmd_edit_mode {
            loc(s, "编辑命令", "Edit command")
        } else {
            loc(s, "添加命令", "Add command")
        };
        let mut form = card(t).key("settings-command-form");
        form = form.child(
            text(title)
                .font(ty.base_medium)
                .color(t.foreground)
                .key("settings-command-form-title"),
        );
        let close_form = |s: &mut AppState, tx: &mut Tx| {
            s.m3.cmd_form_open = false;
            tx.instant();
        };
        let name_input = escape_input(
            base_input(
                &s.m3.cmd_name,
                loc(s, "命令名称（不含 /）", "Command name (without /)"),
                |s: &mut AppState| &mut s.m3.cmd_name,
                t,
            ),
            close_form,
        )
        .build(k);
        let desc_input = escape_input(
            base_input(
                &s.m3.cmd_desc,
                loc(s, "命令描述", "Command description"),
                |s: &mut AppState| &mut s.m3.cmd_desc,
                t,
            ),
            close_form,
        )
        .build(k);
        let hint_input = escape_input(
            base_input(
                &s.m3.cmd_hint,
                loc(s, "参数提示，例如 <file>", "Argument hint, e.g. <file>"),
                |s: &mut AppState| &mut s.m3.cmd_hint,
                t,
            ),
            close_form,
        )
        .build(k);
        let body_input = area_input(
            &s.m3.cmd_body,
            loc(s, "命令提示词正文...", "Command prompt body..."),
            8,
            20,
            |s: &mut AppState| &mut s.m3.cmd_body,
            |_s: &mut AppState, _tx: &mut Tx| {},
            close_form,
            t,
            k,
        );
        form = form
            .child(
                field_box(loc(s, "名称", "Name"), input_box(name_input, t), t)
                    .key("settings-command-name-field"),
            )
            .child(
                field_box(loc(s, "描述", "Description"), input_box(desc_input, t), t)
                    .key("settings-command-desc-field"),
            )
            .child(
                field_box(
                    loc(s, "参数提示", "Argument hint"),
                    input_box(hint_input, t),
                    t,
                )
                .key("settings-command-hint-field"),
            )
            .child(
                field_box(loc(s, "正文", "Body"), area_box(body_input, t), t)
                    .key("settings-command-body-field"),
            );
        let cancel = cancel_button(
            "settings-command-cancel",
            &loc(s, "取消", "Cancel"),
            |s: &mut AppState, tx: &mut Tx| {
                s.m3.cmd_form_open = false;
                tx.instant();
            },
            t,
        );
        let save = save_button(
            "settings-command-save",
            &loc(s, "保存", "Save"),
            |s: &mut AppState, tx: &mut Tx| {
                let name =
                    s.m3.cmd_name
                        .text
                        .trim()
                        .trim_start_matches('/')
                        .to_string();
                let body = s.m3.cmd_body.text.clone();
                if name.is_empty() || body.trim().is_empty() {
                    s.m3.status_notice = Some(loc(
                        s,
                        "命令名称与正文不能为空",
                        "Command name and body are required",
                    ));
                    tx.instant();
                    return;
                }
                let desc = s.m3.cmd_desc.text.trim().to_string();
                let hint = s.m3.cmd_hint.text.trim().to_string();
                let mut params = json!({
                    "name": name,
                    "body": body,
                    "isUpdate": s.m3.cmd_edit_mode
                });
                if !desc.is_empty() {
                    params["description"] = json!(desc);
                }
                if !hint.is_empty() {
                    params["argumentHint"] = json!(hint);
                }
                s.m3_rpc("commands.save", params);
                s.m3.cmd_form_open = false;
                s.m3.cmd_edit_mode = false;
                clear_edit(&mut s.m3.cmd_name);
                clear_edit(&mut s.m3.cmd_desc);
                clear_edit(&mut s.m3.cmd_hint);
                clear_edit(&mut s.m3.cmd_body);
                tx.instant();
            },
            t,
        );
        form = form.child(
            row()
                .key("settings-command-form-actions")
                .w_full()
                .justify_end()
                .items_center()
                .gap(8.0)
                .child(cancel)
                .child(save),
        );
        root = root.child(form);
    }
    if let Some(modal) = import_modal_view(s, t, k) {
        root = root.child(modal);
    }
    root
}

// ── Hooks ────────────────────────────────────────────────────────────────────

const HOOK_EVENTS: [&str; 7] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PostToolUse",
    "PostToolUseFailure",
    "Stop",
];

fn hook_event_value(s: &AppState) -> String {
    let event = s.m3.hook_event.text.trim();
    if event.is_empty() {
        "PreToolUse".to_string()
    } else {
        event.to_string()
    }
}

fn hook_event_picker(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let current = hook_event_value(s);
    let open =
        s.m3.data
            .get("hookEventMenuOpen")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let trigger = row()
        .key("settings-hook-event-trigger")
        .h(34.0)
        .w(240.0)
        .items_center()
        .justify_between()
        .px(10.0)
        .gap(8.0)
        .radius(8.0)
        .fill(t.input)
        .border(1.0, if open { t.border_focus } else { t.input_border })
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(format!("{}: {}", loc(s, "事件", "Event"), current))
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            let was_open =
                s.m3.data
                    .get("hookEventMenuOpen")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            s.m3.data
                .insert("hookEventMenuOpen".to_string(), json!(!was_open));
            tx.instant();
        })
        .child(
            text(current.clone())
                .font(ty.sm)
                .color(t.foreground)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(icons::icon_el(
            if open {
                &icons::CHEVRON_UP
            } else {
                &icons::CHEVRON_DOWN
            },
            14.0,
            t.foreground_subtle,
        ));
    let mut control = col().items_start().gap(4.0).child(trigger);
    if open {
        let mut menu = col()
            .key("settings-hook-event-menu")
            .w(240.0)
            .padding(4.0)
            .gap(2.0)
            .radius(8.0)
            .fill(t.popover)
            .border(1.0, t.popover_border);
        for event in HOOK_EVENTS {
            let selected = event == current;
            let mut option = row()
                .key(format!("settings-hook-event-option-{event}"))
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
                .label(event.to_string())
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.m3.hook_event.replace_text(event.to_string());
                    s.m3.data
                        .insert("hookEventMenuOpen".to_string(), json!(false));
                    tx.instant();
                })
                .child(text(event.to_string()).font(ty.sm).color(t.foreground));
            if selected {
                option = option.child(
                    icons::icon_el(&icons::CHECK, 12.0, t.foreground)
                        .key("settings-hook-event-check"),
                );
            }
            menu = menu.child(option);
        }
        control = control.child(menu);
    }
    control
}

fn hook_is_trusted(hook: &Value) -> bool {
    if let Some(trust_state) = hook.pointer("/workspaceHook/trustState") {
        if let Some(value) = trust_state.as_bool() {
            return value;
        }
        if let Some(value) = trust_state.as_str() {
            let lower = value.to_ascii_lowercase();
            return matches!(
                lower.as_str(),
                "trusted" | "accepted" | "trusted_persistent"
            );
        }
        if let Some(value) = trust_state.get("trusted").and_then(Value::as_bool) {
            return value;
        }
    }
    vbool(hook, "trusted", false)
}

fn hook_is_workspace(hook: &Value) -> bool {
    let scope = vstr(hook, "scope");
    hook.get("workspaceHook").is_some_and(Value::is_object)
        || scope == "workspace"
        || scope == "project"
}

fn hook_reset_form(s: &mut AppState) {
    s.m3.data.remove("hookEditingId");
    s.m3.data.remove("hookEventMenuOpen");
    s.m3.hook_form_open = true;
    s.m3.hook_event.replace_text("PreToolUse".to_string());
    s.m3.hook_type = "command".to_string();
    clear_edit(&mut s.m3.hook_matcher);
    clear_edit(&mut s.m3.hook_command);
    clear_edit(&mut s.m3.hook_args);
    clear_edit(&mut s.m3.hook_shell);
    clear_edit(&mut s.m3.hook_timeout);
    set_edit(&mut s.m3.hook_timeout, "60".to_string());
    clear_edit(&mut s.m3.hook_status_msg);
    s.m3.hook_async = false;
}

fn hooks_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let keys = ["hooks", "hooks.list", "hooks.save", "hooks.setTrust"];
    let mut list_card = card(t).key("settings-hooks-list-card");
    list_card = list_card.child(
        row()
            .key("settings-hooks-header")
            .w_full()
            .items_center()
            .justify_between()
            .gap(12.0)
            .flex_wrap()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(loc(s, "Hooks", "Hooks"))
                            .font(ty.base_medium)
                            .color(t.foreground),
                    )
                    .child(
                        text(loc(
                            s,
                            "在工作流事件触发时执行命令；信任状态按工作区保存。",
                            "Run commands on workflow events; trust state is stored per workspace.",
                        ))
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .wrap(),
                    ),
            )
            .child(
                row()
                    .key("settings-hooks-actions")
                    .items_center()
                    .gap(8.0)
                    .flex_wrap()
                    .child(outline_btn(
                        "settings-hook-import",
                        loc(s, "导入", "Import"),
                        Some(&icons::DOWNLOAD),
                        true,
                        |s: &mut AppState, tx: &mut Tx| open_import_modal(s, tx, "hook"),
                        t,
                    ))
                    .child(save_button(
                        "settings-hook-add",
                        &loc(s, "添加 Hook", "Add hook"),
                        |s: &mut AppState, tx: &mut Tx| {
                            hook_reset_form(s);
                            tx.instant();
                        },
                        t,
                    )),
            ),
    );
    if let Some(err) = error_any(s, &keys) {
        list_card = list_card.child(error_box(&err, t).key("settings-hooks-error"));
    }
    let hooks = field_arr(s.m3_get("hooks"), "hooks");
    let pending_trust_count = hooks
        .iter()
        .filter(|hook| hook_is_workspace(hook) && !hook_is_trusted(hook))
        .count();
    if pending_trust_count > 0 {
        list_card = list_card.child(
            row()
                .key("settings-hooks-trust-review")
                .w_full()
                .items_center()
                .gap(8.0)
                .px(10.0)
                .py(8.0)
                .radius(10.0)
                .fill(t.warning_surface)
                .border(1.0, t.warning)
                .child(icons::icon_el(
                    &icons::TRIANGLE_ALERT,
                    14.0,
                    t.warning,
                ))
                .child(
                    text(if is_zh(s) {
                        format!(
                            "工作区 Hooks 来自项目配置，请审核并信任后才能运行（待信任 {pending_trust_count} 项）。"
                        )
                    } else {
                        format!(
                            "Workspace hooks come from project configuration and must be reviewed and trusted before running ({pending_trust_count} pending)."
                        )
                    })
                    .font(ty.sm)
                    .color(t.warning_surface_foreground)
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap(),
                ),
        );
    }
    if loading_any(s, &keys) && hooks.is_empty() {
        list_card = list_card.child(
            loading_box(&loc(s, "正在加载 Hooks...", "Loading hooks..."), t, k)
                .key("settings-hooks-loading"),
        );
    } else if hooks.is_empty() {
        list_card = list_card.child(
            empty_box(
                &loc(s, "暂无 Hooks", "No hooks"),
                &loc(
                    s,
                    "添加 Hook 后会在对应事件触发时执行。",
                    "Hooks run when their matching events fire.",
                ),
                t,
            )
            .key("settings-hooks-empty"),
        );
    } else {
        for (index, hook) in hooks.iter().enumerate() {
            let id = vstr(hook, "id").to_string();
            let event = vstr(hook, "event").to_string();
            let matcher = vstr(hook, "matcher").to_string();
            let command = vstr(hook, "command").to_string();
            let hook_type = {
                let value = vstr(hook, "type");
                if value.is_empty() {
                    "command".to_string()
                } else {
                    value.to_string()
                }
            };
            let args = vstr_vec(hook, "args");
            let shell = match hook.get("shell") {
                Some(Value::String(value)) => value.clone(),
                Some(Value::Bool(true)) => "true".to_string(),
                _ => String::new(),
            };
            let timeout = hook
                .get("timeout")
                .and_then(Value::as_u64)
                .map(|value| value.to_string())
                .unwrap_or_else(|| "60".to_string());
            let async_command = vbool(hook, "async", false);
            let status_message = vstr(hook, "statusMessage").to_string();
            let scope = vstr(hook, "scope").to_string();
            let enabled = vbool(hook, "enabled", true);
            let trusted = hook_is_trusted(hook);
            let mut desc_parts: Vec<String> = Vec::new();
            let mut command_line = command.clone();
            if !args.is_empty() {
                command_line.push(' ');
                command_line.push_str(&args.join(" "));
            }
            if !command_line.trim().is_empty() {
                desc_parts.push(command_line);
            }
            if !matcher.is_empty() {
                desc_parts.push(matcher.clone());
            }
            if !status_message.is_empty() {
                desc_parts.push(status_message.clone());
            }
            let desc = desc_parts.join(" · ");
            let title = if event.is_empty() {
                loc(s, "Hook", "Hook")
            } else {
                event.clone()
            };
            let mut control = row()
                .key(format!("settings-hook-control-{index}"))
                .items_center()
                .gap(6.0)
                .flex_wrap();
            if !enabled {
                control = control.child(
                    badge(&loc(s, "已停用", "Disabled"), BadgeTone::Neutral, t)
                        .key(format!("settings-hook-disabled-badge-{index}")),
                );
            }
            if !scope.is_empty() {
                control = control.child(
                    badge(&scope, BadgeTone::Accent, t)
                        .key(format!("settings-hook-scope-badge-{index}")),
                );
            }
            if hook_type == "process" {
                control = control.child(
                    badge(&loc(s, "进程", "Process"), BadgeTone::Neutral, t)
                        .key(format!("settings-hook-type-badge-{index}")),
                );
            } else if !shell.is_empty() {
                control = control.child(
                    badge(&format!("shell: {shell}"), BadgeTone::Neutral, t)
                        .key(format!("settings-hook-shell-badge-{index}")),
                );
            }
            if async_command {
                control = control.child(
                    badge(&loc(s, "后台", "Async"), BadgeTone::Neutral, t)
                        .key(format!("settings-hook-async-badge-{index}")),
                );
            }
            let script_unavailable = hook
                .pointer("/workspaceHook/scriptUnavailable")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let script_unbound = hook
                .pointer("/workspaceHook/scriptUnbound")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if script_unavailable {
                control = control.child(
                    badge(
                        &loc(s, "脚本不可用", "Script unavailable"),
                        BadgeTone::Danger,
                        t,
                    )
                    .key(format!("settings-hook-script-unavailable-badge-{index}")),
                );
            } else if script_unbound {
                control = control.child(
                    badge(
                        &loc(s, "脚本未绑定", "Script unbound"),
                        BadgeTone::Warning,
                        t,
                    )
                    .key(format!("settings-hook-script-unbound-badge-{index}")),
                );
            }
            if hook_is_workspace(hook) {
                if trusted {
                    control = control.child(
                        badge(&loc(s, "已信任", "Trusted"), BadgeTone::Success, t)
                            .key(format!("settings-hook-trusted-badge-{index}")),
                    );
                } else {
                    let id_trust = id.clone();
                    let hook_workspace = {
                        let explicit = vstr(hook, "workspacePath").trim().to_string();
                        if explicit.is_empty() {
                            active_workspace(s)
                        } else {
                            Some(explicit)
                        }
                    };
                    let can_trust = !script_unavailable
                        && hook_workspace
                            .as_deref()
                            .is_some_and(|ws| !ws.trim().is_empty());
                    control = control.child(outline_btn(
                        &format!("settings-hook-trust-{index}"),
                        loc(s, "信任 Hook", "Trust hook"),
                        Some(&icons::CHECK),
                        can_trust,
                        move |s: &mut AppState, tx: &mut Tx| {
                            let ws = hook_workspace
                                .clone()
                                .or_else(|| active_workspace(s))
                                .unwrap_or_default();
                            if !ws.trim().is_empty() {
                                let mut params = json!({
                                    "workspacePath": ws,
                                    "trusted": true
                                });
                                if !id_trust.is_empty() {
                                    params["hookId"] = json!(id_trust.clone());
                                }
                                s.m3_rpc("hooks.setTrust", params);
                            }
                            tx.instant();
                        },
                        t,
                    ));
                }
            }
            let edit_id = id.clone();
            let edit_event = if event.is_empty() {
                "PreToolUse".to_string()
            } else {
                event.clone()
            };
            let edit_matcher = matcher.clone();
            let edit_command = command.clone();
            let edit_type = hook_type.clone();
            let edit_args = args.join("\n");
            let edit_shell = shell.clone();
            let edit_timeout = timeout.clone();
            let edit_async = async_command;
            let edit_status = status_message.clone();
            control = control.child(pill_btn(
                &format!("settings-hook-edit-{index}"),
                &loc(s, "编辑", "Edit"),
                false,
                false,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.m3.data.remove("hookEventMenuOpen");
                    s.m3.hook_form_open = true;
                    if !edit_id.is_empty() {
                        s.m3.data
                            .insert("hookEditingId".to_string(), json!(edit_id.clone()));
                    } else {
                        s.m3.data.remove("hookEditingId");
                    }
                    s.m3.hook_event.replace_text(edit_event.clone());
                    s.m3.hook_type = if edit_type == "process" {
                        "process".to_string()
                    } else {
                        "command".to_string()
                    };
                    set_edit(&mut s.m3.hook_matcher, edit_matcher.clone());
                    set_edit(&mut s.m3.hook_command, edit_command.clone());
                    set_edit(&mut s.m3.hook_args, edit_args.clone());
                    set_edit(&mut s.m3.hook_shell, edit_shell.clone());
                    set_edit(&mut s.m3.hook_timeout, edit_timeout.clone());
                    set_edit(&mut s.m3.hook_status_msg, edit_status.clone());
                    s.m3.hook_async = edit_async;
                    tx.instant();
                },
                t,
            ));
            let id_delete = id.clone();
            control = control.child(icon_btn(
                &format!("settings-hook-delete-{index}"),
                &icons::TRASH_2,
                &loc(s, "删除", "Delete"),
                move |s: &mut AppState, tx: &mut Tx| {
                    let current = s
                        .m3_get("hooks")
                        .and_then(|value| value.get("hooks"))
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let remaining: Vec<Value> = current
                        .into_iter()
                        .filter(|item| vstr(item, "id") != id_delete.as_str())
                        .collect();
                    s.m3_rpc("hooks.save", json!({ "hooks": remaining }));
                    tx.instant();
                },
                t,
            ));
            let row_key = if id.is_empty() {
                format!("settings-hook-row-{index}")
            } else {
                format!("settings-hook-row-{id}")
            };
            list_card = list_card.child(setting_row(&title, &desc, control, t).key(row_key));
        }
    }

    let mut root = col()
        .key("settings-capabilities-hooks")
        .w_full()
        .gap(14.0)
        .child(section_header(
            &loc(s, "钩子", "Hooks"),
            &loc(
                s,
                "在工作流事件触发时执行命令；信任状态按工作区保存。",
                "Run commands on workflow events; trust state is stored per workspace.",
            ),
            t,
        ))
        .child(list_card);

    if s.m3.hook_form_open {
        let editing_id =
            s.m3.data
                .get("hookEditingId")
                .and_then(Value::as_str)
                .map(str::to_string);
        let mut form = card(t).key("settings-hook-form");
        form = form.child(
            text(if editing_id.is_some() {
                loc(s, "编辑 Hook", "Edit hook")
            } else {
                loc(s, "添加 Hook", "Add hook")
            })
            .font(ty.base_medium)
            .color(t.foreground)
            .key("settings-hook-form-title"),
        );
        let close_form = |s: &mut AppState, tx: &mut Tx| {
            s.m3.hook_form_open = false;
            s.m3.data.remove("hookEventMenuOpen");
            s.m3.data.remove("hookEditingId");
            tx.instant();
        };
        let current_type = if s.m3.hook_type == "process" {
            "process"
        } else {
            "command"
        };
        let mut type_row = row().items_center().gap(6.0).flex_wrap();
        for (value, zh, en) in [
            ("command", "Shell 命令", "Shell command"),
            ("process", "进程", "Process"),
        ] {
            let active = current_type == value;
            let owned = value.to_string();
            type_row = type_row.child(pill_btn(
                &format!("settings-hook-type-{value}"),
                &loc(s, zh, en),
                active,
                active,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.m3.hook_type = owned.clone();
                    tx.instant();
                },
                t,
            ));
        }
        let matcher_input = escape_input(
            base_input(
                &s.m3.hook_matcher,
                loc(s, "可选：匹配器", "Optional: matcher"),
                |s: &mut AppState| &mut s.m3.hook_matcher,
                t,
            ),
            close_form,
        )
        .build(k);
        let command_input = area_input(
            &s.m3.hook_command,
            loc(s, "要执行的命令...", "Command to run..."),
            3,
            8,
            |s: &mut AppState| &mut s.m3.hook_command,
            |_s: &mut AppState, _tx: &mut Tx| {},
            close_form,
            t,
            k,
        );
        form = form
            .child(
                field_box(loc(s, "事件", "Event"), hook_event_picker(s, t), t)
                    .key("settings-hook-event-field"),
            )
            .child(field_box(loc(s, "类型", "Type"), type_row, t).key("settings-hook-type-field"))
            .child(
                field_box(loc(s, "匹配器", "Matcher"), input_box(matcher_input, t), t)
                    .key("settings-hook-matcher-field"),
            )
            .child(
                field_box(loc(s, "命令", "Command"), area_box(command_input, t), t)
                    .key("settings-hook-command-field"),
            );
        if current_type == "process" {
            let args_input = area_input(
                &s.m3.hook_args,
                loc(s, "每行一个参数...", "One argument per line..."),
                3,
                8,
                |s: &mut AppState| &mut s.m3.hook_args,
                |_s: &mut AppState, _tx: &mut Tx| {},
                close_form,
                t,
                k,
            )
            .key("settings-hook-args-input");
            form = form.child(
                field_box(loc(s, "参数", "Arguments"), area_box(args_input, t), t)
                    .key("settings-hook-args-field"),
            );
        } else {
            let shell_input = escape_input(
                base_input(
                    &s.m3.hook_shell,
                    loc(
                        s,
                        "可选：shell，例如 /bin/bash",
                        "Optional shell, e.g. /bin/bash",
                    ),
                    |s: &mut AppState| &mut s.m3.hook_shell,
                    t,
                ),
                close_form,
            )
            .build(k);
            form = form.child(
                field_box(loc(s, "Shell", "Shell"), input_box(shell_input, t), t)
                    .key("settings-hook-shell-field"),
            );
            form = form.child(
                row()
                    .key("settings-hook-async-field")
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(8.0)
                    .child(
                        text(loc(s, "后台运行", "Run in background"))
                            .font(ty.sm_medium)
                            .color(t.foreground_subtle),
                    )
                    .child(toggle_btn(
                        "settings-hook-async",
                        s.m3.hook_async,
                        |s: &mut AppState, tx: &mut Tx| {
                            s.m3.hook_async = !s.m3.hook_async;
                            tx.instant();
                        },
                        t,
                    )),
            );
        }
        let timeout_input = escape_input(
            base_input(
                &s.m3.hook_timeout,
                "60".to_string(),
                |s: &mut AppState| &mut s.m3.hook_timeout,
                t,
            ),
            close_form,
        )
        .build(k);
        let status_input = escape_input(
            base_input(
                &s.m3.hook_status_msg,
                loc(s, "可选：状态消息", "Optional status message"),
                |s: &mut AppState| &mut s.m3.hook_status_msg,
                t,
            ),
            close_form,
        )
        .build(k);
        form = form
            .child(
                field_box(
                    loc(s, "超时时间（秒）", "Timeout (seconds)"),
                    input_box(timeout_input, t),
                    t,
                )
                .key("settings-hook-timeout-field"),
            )
            .child(
                field_box(
                    loc(s, "状态消息", "Status message"),
                    input_box(status_input, t),
                    t,
                )
                .key("settings-hook-status-field"),
            );
        let cancel = cancel_button(
            "settings-hook-cancel",
            &loc(s, "取消", "Cancel"),
            |s: &mut AppState, tx: &mut Tx| {
                s.m3.hook_form_open = false;
                s.m3.data.remove("hookEventMenuOpen");
                s.m3.data.remove("hookEditingId");
                tx.instant();
            },
            t,
        );
        let save = save_button(
            "settings-hook-save",
            &loc(s, "保存", "Save"),
            |s: &mut AppState, tx: &mut Tx| {
                let mut event = hook_event_value(s);
                if !HOOK_EVENTS.contains(&event.as_str()) {
                    event = "PreToolUse".to_string();
                }
                let command = s.m3.hook_command.text.trim().to_string();
                if command.is_empty() {
                    s.m3.status_notice = Some(loc(s, "命令不能为空", "Command is required"));
                    tx.instant();
                    return;
                }
                let matcher = s.m3.hook_matcher.text.trim().to_string();
                let hook_type = if s.m3.hook_type == "process" {
                    "process"
                } else {
                    "command"
                };
                let timeout =
                    s.m3.hook_timeout
                        .text
                        .trim()
                        .parse::<u64>()
                        .ok()
                        .filter(|value| *value > 0)
                        .unwrap_or(60);
                let status_message = s.m3.hook_status_msg.text.trim().to_string();
                let edit_id =
                    s.m3.data
                        .get("hookEditingId")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                let mut current = s
                    .m3_get("hooks")
                    .and_then(|value| value.get("hooks"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let existing_index = edit_id.as_ref().and_then(|id| {
                    current
                        .iter()
                        .position(|hook| vstr(hook, "id") == id.as_str())
                });
                let mut hook_value = existing_index
                    .and_then(|index| current.get(index).cloned())
                    .unwrap_or_else(|| {
                        json!({
                            "id": format!("hook-{}", crate::state::now_ms()),
                            "scope": "user",
                            "enabled": true,
                            "trusted": false
                        })
                    });
                if let Some(object) = hook_value.as_object_mut() {
                    object.insert("event".to_string(), json!(event));
                    object.insert("type".to_string(), json!(hook_type));
                    object.insert("command".to_string(), json!(command));
                    object.insert("timeout".to_string(), json!(timeout));
                    if matcher.is_empty() {
                        object.remove("matcher");
                    } else {
                        object.insert("matcher".to_string(), json!(matcher));
                    }
                    if status_message.is_empty() {
                        object.remove("statusMessage");
                    } else {
                        object.insert("statusMessage".to_string(), json!(status_message));
                    }
                    if hook_type == "process" {
                        object.remove("shell");
                        object.remove("async");
                        let args: Vec<String> =
                            s.m3.hook_args
                                .text
                                .lines()
                                .map(str::trim)
                                .filter(|line| !line.is_empty())
                                .map(str::to_string)
                                .collect();
                        if args.is_empty() {
                            object.remove("args");
                        } else {
                            object.insert("args".to_string(), json!(args));
                        }
                    } else {
                        object.remove("args");
                        let shell = s.m3.hook_shell.text.trim().to_string();
                        let was_true = object.get("shell").and_then(Value::as_bool) == Some(true);
                        if shell.is_empty() {
                            if was_true {
                                object.insert("shell".to_string(), json!(true));
                            } else {
                                object.remove("shell");
                            }
                        } else {
                            object.insert("shell".to_string(), json!(shell));
                        }
                        object.insert("async".to_string(), json!(s.m3.hook_async));
                    }
                }
                if let Some(index) = existing_index {
                    current[index] = hook_value;
                } else {
                    current.push(hook_value);
                }
                s.m3_rpc("hooks.save", json!({ "hooks": current }));
                s.m3.hook_form_open = false;
                s.m3.data.remove("hookEventMenuOpen");
                s.m3.data.remove("hookEditingId");
                clear_edit(&mut s.m3.hook_event);
                clear_edit(&mut s.m3.hook_matcher);
                clear_edit(&mut s.m3.hook_command);
                clear_edit(&mut s.m3.hook_args);
                clear_edit(&mut s.m3.hook_shell);
                clear_edit(&mut s.m3.hook_timeout);
                clear_edit(&mut s.m3.hook_status_msg);
                s.m3.hook_async = false;
                tx.instant();
            },
            t,
        );
        form = form.child(
            row()
                .key("settings-hook-form-actions")
                .w_full()
                .justify_end()
                .items_center()
                .gap(8.0)
                .flex_wrap()
                .child(cancel)
                .child(save),
        );
        root = root.child(form);
    }
    if let Some(modal) = import_modal_view(s, t, k) {
        root = root.child(modal);
    }
    root
}
