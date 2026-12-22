//! 1:1 ZCode WebRemoteControlDialog (Bot Channel) and BotsDialog bodies.
//!
//! `web_remote_control_view` renders the two-column Mobile remote control
//! dialog body (scan/login card + Bot Channel provider cards); the outer modal
//! header/footer come from `settings::modal_frame`. `bots_dialog_view` renders
//! the BotsDialog body: storage-corruption alert, 256 px bot list, provider
//! grid, BotSummaryCard, ProviderSettingsCard (Telegram/Feishu/Lark/Weixin QR,
//! bind code countdown, delivery retry), reply granularity, project access,
//! bound groups and destructive delete/recovery confirmations.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use rune::{
    Color, Cursor, El, Icon, Key, KeyEvent, Pixels, ScrollSpec, SurfaceFit, TextStyle, Tx, col, el,
    row, text,
};
use rune_kit::{Kit, Loader, ScrollBar, TextInput};
use serde_json::{Map, Value, json};

use crate::icons;
use crate::state::AppState;
use crate::theme::ZCodeTokens;

const BIND_CODE_TTL_MS: u64 = 30_000;
const TELEGRAM_BOTFATHER_URL: &str = "https://t.me/BotFather";

// ── Lucide icons not present in the shared icon table ───────────────────────

const ICON_QR_CODE: Icon = Icon {
    name: "lucide:qr-code",
    view: 24.0,
    body: concat!(
        "<g fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
        "<rect width=\"5\" height=\"5\" x=\"3\" y=\"3\" rx=\"1\"/>",
        "<rect width=\"5\" height=\"5\" x=\"16\" y=\"3\" rx=\"1\"/>",
        "<rect width=\"5\" height=\"5\" x=\"3\" y=\"16\" rx=\"1\"/>",
        "<path d=\"M21 16h-3a2 2 0 0 0-2 2v3\"/>",
        "<path d=\"M21 21v.01\"/>",
        "<path d=\"M12 7v3a2 2 0 0 1-2 2H7\"/>",
        "<path d=\"M3 12h.01\"/>",
        "<path d=\"M12 3h.01\"/>",
        "<path d=\"M12 16v.01\"/>",
        "<path d=\"M16 12h1\"/>",
        "<path d=\"M21 12v.01\"/>",
        "<path d=\"M12 21v-1\"/>",
        "</g>"
    ),
};

const ICON_UNLINK: Icon = Icon {
    name: "lucide:unlink",
    view: 24.0,
    body: concat!(
        "<g fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
        "<path d=\"m18.84 12.25 1.72-1.71h-.02a5.004 5.004 0 0 0-.12-7.07 5.006 5.006 0 0 0-6.95 0l-1.72 1.71\"/>",
        "<path d=\"m5.17 11.75-1.71 1.71a5.004 5.004 0 0 0 .12 7.07 5.006 5.006 0 0 0 6.95 0l1.71-1.71\"/>",
        "<line x1=\"8\" x2=\"8\" y1=\"2\" y2=\"5\"/>",
        "<line x1=\"2\" x2=\"5\" y1=\"8\" y2=\"8\"/>",
        "<line x1=\"16\" x2=\"16\" y1=\"19\" y2=\"22\"/>",
        "<line x1=\"19\" x2=\"22\" y1=\"16\" y2=\"16\"/>",
        "</g>"
    ),
};

const ICON_KEY_ROUND: Icon = Icon {
    name: "lucide:key-round",
    view: 24.0,
    body: concat!(
        "<g fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
        "<path d=\"M2.586 17.414A2 2 0 0 0 2 18.828V21a1 1 0 0 0 1 1h3a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h1a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h.172a2 2 0 0 0 1.414-.586l.814-.814a6.5 6.5 0 1 0-4-4z\"/>",
        "<circle cx=\"16.5\" cy=\"7.5\" r=\".5\" fill=\"currentColor\"/>",
        "</g>"
    ),
};

const ICON_CLOCK_3: Icon = Icon {
    name: "lucide:clock-3",
    view: 24.0,
    body: concat!(
        "<g fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
        "<circle cx=\"12\" cy=\"12\" r=\"10\"/>",
        "<polyline points=\"12 6 12 12 16.5 12\"/>",
        "</g>"
    ),
};

const ICON_SEND: Icon = Icon {
    name: "lucide:send",
    view: 24.0,
    body: concat!(
        "<g fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
        "<path d=\"M14.536 21.686a.5.5 0 0 0 .937-.024l6.5-19a.496.496 0 0 0-.635-.635l-19 6.5a.5.5 0 0 0-.024.937l7.93 3.18a2 2 0 0 1 1.112 1.11z\"/>",
        "<path d=\"m21.854 2.147-10.94 10.939\"/>",
        "</g>"
    ),
};

const ICON_MESSAGE_CIRCLE: Icon = Icon {
    name: "lucide:message-circle",
    view: 24.0,
    body: concat!(
        "<g fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
        "<path d=\"M7.9 20A9 9 0 1 0 4 16.1L2 22Z\"/>",
        "</g>"
    ),
};

const ICON_MONITOR_SMARTPHONE: Icon = Icon {
    name: "lucide:monitor-smartphone",
    view: 24.0,
    body: concat!(
        "<g fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
        "<path d=\"M18 8V6a2 2 0 0 0-2-2H4a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h8\"/>",
        "<path d=\"M10 19v-3.96 3.15\"/>",
        "<path d=\"M7 19h5\"/>",
        "<rect width=\"6\" height=\"10\" x=\"16\" y=\"12\" rx=\"2\"/>",
        "</g>"
    ),
};

const ICON_WEBHOOK: Icon = Icon {
    name: "lucide:webhook",
    view: 24.0,
    body: concat!(
        "<g fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
        "<path d=\"M18 16.98h-5.99c-1.1 0-1.95.94-2.48 1.9A4 4 0 0 1 2 17c.01-.7.2-1.4.57-2\"/>",
        "<path d=\"m6 17 3.13-5.78c.53-.97.1-2.18-.5-3.1a4 4 0 1 1 6.89-4.06\"/>",
        "<path d=\"m12 6 3.13 5.73C15.66 12.7 16.9 13 18 13a4 4 0 0 1 0 8\"/>",
        "</g>"
    ),
};

thread_local! {
    // Ephemeral open-select state for the reply granularity and project access
    // dropdowns (purely view-local; keyed by role + bot id so switching bots
    // or reopening the dialog resets it).
    static OPEN_SELECT: RefCell<Option<String>> = RefCell::new(None);
}

// ── Locale / text helpers ───────────────────────────────────────────────────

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

fn is_narrow() -> bool {
    rune::memo::window_width().is_some_and(|width| width < 768.0)
}

fn replace_token(template: &str, name: &str, value: &str) -> String {
    template.replace(&format!("{{{name}}}"), value)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn select_open(key: &str) -> bool {
    OPEN_SELECT.with(|cell| cell.borrow().as_deref() == Some(key))
}

fn toggle_select(key: &str) {
    OPEN_SELECT.with(|cell| {
        let mut current = cell.borrow_mut();
        if current.as_deref() == Some(key) {
            *current = None;
        } else {
            *current = Some(key.to_string());
        }
    });
}

fn close_select() {
    OPEN_SELECT.with(|cell| *cell.borrow_mut() = None);
}

fn base_relaxed(t: &ZCodeTokens) -> TextStyle {
    TextStyle {
        line_height: 24.0,
        ..t.typography().base
    }
}

fn mono_base(t: &ZCodeTokens) -> TextStyle {
    TextStyle {
        size: t.text_base,
        line_height: 20.0,
        ..t.typography().mono
    }
}

fn lg_medium(t: &ZCodeTokens) -> TextStyle {
    TextStyle {
        weight: 500.0,
        ..t.typography().lg
    }
}

// ── JSON / bots data helpers ────────────────────────────────────────────────

fn field_str<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn field_bool(value: &Value, key: &str, fallback: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(fallback)
}

fn field_arr<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn bots_root(value: &Value) -> &Value {
    value
        .get("result")
        .filter(|inner| inner.get("bots").is_some())
        .unwrap_or(value)
}

fn bots_array(value: &Value) -> &[Value] {
    let root = bots_root(value);
    if let Some(arr) = root.get("bots").and_then(Value::as_array) {
        return arr;
    }
    if let Some(arr) = root
        .get("config")
        .and_then(|config| config.get("bots"))
        .and_then(Value::as_array)
    {
        return arr;
    }
    if let Some(arr) = root.as_array() {
        return arr;
    }
    &[]
}

fn runtime_array(value: &Value) -> &[Value] {
    let root = bots_root(value);
    if let Some(arr) = root.get("runtime").and_then(Value::as_array) {
        return arr;
    }
    if let Some(arr) = root.get("botRuntime").and_then(Value::as_array) {
        return arr;
    }
    if let Some(arr) = root
        .get("status")
        .and_then(|status| status.get("botRuntime"))
        .and_then(Value::as_array)
    {
        return arr;
    }
    &[]
}

fn runtime_for<'a>(value: &'a Value, bot_id: &str) -> Option<&'a Value> {
    runtime_array(value)
        .iter()
        .find(|entry| field_str(entry, "botId") == bot_id)
}

fn bot_states_array(value: &Value) -> &[Value] {
    field_arr(bots_root(value), "botStates")
}

fn storage_issues(value: &Value) -> &[Value] {
    field_arr(bots_root(value), "storageIssues")
}

fn issue_filename(issue: &Value) -> String {
    if issue.is_object() {
        let filename = field_str(issue, "filename").trim();
        if !filename.is_empty() {
            return filename.to_string();
        }
        let kind = field_str(issue, "kind").trim();
        if !kind.is_empty() {
            return kind.to_string();
        }
        return String::new();
    }
    if let Some(text) = issue.as_str() {
        let trimmed = text.trim();
        if let Some((_, rest)) = trimmed.split_once(':') {
            return rest.to_string();
        }
        return trimmed.to_string();
    }
    String::new()
}

fn issue_kind(issue: &Value) -> String {
    if issue.is_object() {
        return field_str(issue, "kind").trim().to_string();
    }
    if let Some(text) = issue.as_str() {
        if let Some((kind, _)) = text.trim().split_once(':') {
            return kind.trim().to_string();
        }
    }
    String::new()
}

fn bot_has_secret(bot: &Value) -> bool {
    field_bool(bot, "hasSecret", false)
        || !field_str(bot, "credentialRef").is_empty()
        || !field_str(bot, "webhookSecretRef").is_empty()
}

fn is_feishu_like(provider: &str) -> bool {
    matches!(provider, "feishu" | "lark")
}

fn cached_bot(s: &AppState, bot_id: &str) -> Option<Value> {
    let data = s.m3_get("bots")?;
    bots_array(data)
        .iter()
        .find(|bot| field_str(bot, "id") == bot_id)
        .cloned()
}

fn bot_allowed_workspaces(bot: &Value) -> Vec<String> {
    bot.get("allowedWorkspaces")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn all_workspaces_allowed(allowed: &[String]) -> bool {
    allowed.is_empty() || allowed.iter().any(|item| item == "*")
}

fn normalize_workspaces(items: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "*" {
            return vec!["*".to_string()];
        }
        if !out.iter().any(|existing| existing == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    if out.is_empty() {
        vec!["*".to_string()]
    } else {
        out
    }
}

struct WorkspaceRefRow {
    id: String,
    label: String,
    path: String,
    paths: Vec<String>,
}

impl WorkspaceRefRow {
    /// Canonical matching: allowedWorkspaces may store either the project
    /// selection id (`proj_*`) or a workspace path (legacy until the next save).
    fn matches(&self, entry: &str) -> bool {
        let entry = entry.trim();
        if entry.is_empty() {
            return false;
        }
        if entry == self.id {
            return true;
        }
        self.paths
            .iter()
            .any(|path| same_workspace_path(entry, path))
    }
}

fn trimmed_workspace_path(path: &str) -> &str {
    let trimmed = path.trim();
    if trimmed.len() > 1 {
        trimmed.trim_end_matches('/')
    } else {
        trimmed
    }
}

fn same_workspace_path(left: &str, right: &str) -> bool {
    !left.trim().is_empty()
        && !right.trim().is_empty()
        && trimmed_workspace_path(left) == trimmed_workspace_path(right)
}

fn workspace_refs_for(data: &Value) -> Vec<WorkspaceRefRow> {
    field_arr(bots_root(data), "workspaceRefs")
        .iter()
        .filter_map(|item| {
            let id = field_str(item, "id").trim();
            if id.is_empty() {
                return None;
            }
            let label = field_str(item, "label").trim();
            let workspace_path = field_str(item, "workspacePath").trim();
            let fallback_path = field_str(item, "path").trim();
            let workspace_identity = field_str(item, "workspaceIdentity").trim();
            let mut paths: Vec<String> = Vec::new();
            let primary_path = if !workspace_path.is_empty() {
                workspace_path
            } else {
                fallback_path
            };
            if !primary_path.is_empty() {
                paths.push(primary_path.to_string());
            }
            if !workspace_identity.is_empty()
                && !paths.iter().any(|existing| existing == workspace_identity)
            {
                paths.push(workspace_identity.to_string());
            }
            for root in field_arr(item, "rootPaths") {
                if let Some(root_path) = root.as_str().map(str::trim).filter(|p| !p.is_empty()) {
                    if !paths.iter().any(|existing| existing == root_path) {
                        paths.push(root_path.to_string());
                    }
                }
            }
            let path = if !primary_path.is_empty() {
                primary_path.to_string()
            } else {
                paths.first().cloned().unwrap_or_default()
            };
            Some(WorkspaceRefRow {
                id: id.to_string(),
                label: if label.is_empty() {
                    id.to_string()
                } else {
                    label.to_string()
                },
                path,
                paths,
            })
        })
        .collect()
}

/// Resolve stored allowedWorkspaces entries to deduplicated canonical
/// workspaceRefs ids (matching id, workspacePath, or rootPaths). Unknown
/// entries are preserved untouched so no access is silently lost.
fn canonical_allowed_ids(allowed_raw: &[String], refs: &[WorkspaceRefRow]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for entry in allowed_raw {
        let trimmed = entry.trim();
        if trimmed.is_empty() || trimmed == "*" {
            continue;
        }
        let resolved = refs
            .iter()
            .find(|item| item.matches(trimmed))
            .map(|item| item.id.clone())
            .unwrap_or_else(|| trimmed.to_string());
        if !ids.iter().any(|existing| existing == &resolved) {
            ids.push(resolved);
        }
    }
    ids
}

fn safe_bot_payload(bot: &Value, overrides: &Value) -> Value {
    let mut obj = Map::new();
    for key in [
        "id",
        "name",
        "provider",
        "enabled",
        "allowedWorkspaces",
        "allowedCommands",
        "currentOptions",
        "replyMode",
        "feishuAppId",
        "providerUserId",
        "displayName",
        "webhookUrl",
        "webhookAuthHeaderName",
    ] {
        if let Some(value) = bot.get(key) {
            obj.insert(key.to_string(), value.clone());
        }
    }
    if let Some(extra) = overrides.as_object() {
        for (key, value) in extra {
            obj.insert(key.clone(), value.clone());
        }
    }
    Value::Object(obj)
}

fn apply_bot_patch(arr: &mut [Value], bot_id: &str, overrides: &Value) {
    for bot in arr.iter_mut() {
        if field_str(bot, "id") != bot_id {
            continue;
        }
        if let (Some(obj), Some(patch)) = (bot.as_object_mut(), overrides.as_object()) {
            for (key, value) in patch {
                obj.insert(key.clone(), value.clone());
            }
        }
        break;
    }
}

fn optimistic_patch_bot(s: &mut AppState, bot_id: &str, overrides: &Value) {
    let Some(data) = s.m3.data.get_mut("bots") else {
        return;
    };
    let Some(obj) = data.as_object_mut() else {
        return;
    };
    if obj.get("bots").is_some_and(Value::is_array) {
        if let Some(arr) = obj.get_mut("bots").and_then(Value::as_array_mut) {
            apply_bot_patch(arr, bot_id, overrides);
        }
        return;
    }
    if let Some(arr) = obj
        .get_mut("config")
        .and_then(|config| config.get_mut("bots"))
        .and_then(Value::as_array_mut)
    {
        apply_bot_patch(arr, bot_id, overrides);
    }
}

fn patch_bot(s: &mut AppState, bot_id: &str, overrides: Value) {
    let Some(bot) = cached_bot(s, bot_id) else {
        return;
    };
    let payload = safe_bot_payload(&bot, &overrides);
    optimistic_patch_bot(s, bot_id, &overrides);
    s.m3_rpc(
        "bots.mutate",
        json!({
            "action": "save",
            "id": bot_id,
            "payload": payload,
        }),
    );
    close_select();
}

fn optimistic_group_enabled(s: &mut AppState, bot_id: &str, chat_id: &str, enabled: bool) {
    let Some(data) = s.m3.data.get_mut("bots") else {
        return;
    };
    let Some(states) = data.get_mut("botStates").and_then(Value::as_array_mut) else {
        return;
    };
    for state in states.iter_mut() {
        if field_str(state, "botId") != bot_id {
            continue;
        }
        let Some(group) = state.get_mut("group").and_then(Value::as_object_mut) else {
            continue;
        };
        if group.get("chatId").and_then(Value::as_str) != Some(chat_id) {
            continue;
        }
        group.insert("enabled".to_string(), Value::Bool(enabled));
    }
}

fn commit_rename(s: &mut AppState) {
    if !s.m3.bots_rename_active {
        return;
    }
    let next = s.m3.bots_rename_edit.text.trim().to_string();
    s.m3.bots_rename_active = false;
    s.m3.bots_rename_edit.clear();
    let Some(bot_id) = s.m3.bots_selected_id.clone() else {
        return;
    };
    let Some(bot) = cached_bot(s, &bot_id) else {
        return;
    };
    let current = field_str(&bot, "name").trim().to_string();
    if next == current {
        return;
    }
    patch_bot(s, &bot_id, json!({ "name": next }));
}

fn save_telegram_token(s: &mut AppState, bot_id: &str) {
    let token = s.m3.bots_token_edit.text.trim().to_string();
    if token.is_empty() {
        return;
    }
    let Some(bot) = cached_bot(s, bot_id) else {
        return;
    };
    let payload = safe_bot_payload(&bot, &json!({ "credentialValue": token }));
    s.m3_rpc(
        "bots.mutate",
        json!({
            "action": "save",
            "id": bot_id,
            "payload": payload,
        }),
    );
}

fn remove_secret(s: &mut AppState, bot_id: &str) {
    if s.m3
        .bots_qr
        .as_ref()
        .is_some_and(|qr| qr.bot_id.as_str() == bot_id)
    {
        s.m3.bots_qr = None;
    }
    if s.m3
        .bots_bind_code
        .as_ref()
        .is_some_and(|bind| bind.bot_id.as_str() == bot_id)
    {
        s.m3.bots_bind_code = None;
    }
    s.m3.bots_token_edit.clear();
    s.m3_rpc(
        "bots.mutate",
        json!({ "action": "removeSecret", "id": bot_id }),
    );
}

fn unbind_bot(s: &mut AppState, bot_id: &str) {
    if s.m3
        .bots_bind_code
        .as_ref()
        .is_some_and(|bind| bind.bot_id.as_str() == bot_id)
    {
        s.m3.bots_bind_code = None;
    }
    s.m3_rpc("bots.mutate", json!({ "action": "unbind", "id": bot_id }));
}

fn delete_bot(s: &mut AppState, bot_id: &str) {
    s.m3.bots_confirm_delete = None;
    s.m3_rpc("bots.mutate", json!({ "action": "delete", "id": bot_id }));
}

fn begin_add_bot(s: &mut AppState) {
    s.m3.bots_creating = true;
    s.m3.bots_selected_id = None;
    s.m3.bots_rename_active = false;
    s.m3.bots_rename_edit.clear();
    s.m3.bots_qr = None;
    s.m3.bots_bind_code = None;
    s.m3.bots_token_edit.clear();
    s.m3.status_notice = None;
    close_select();
}

fn select_bot(s: &mut AppState, bot_id: &str) {
    let previous = s.m3.bots_selected_id.clone();
    s.m3.bots_creating = false;
    s.m3.bots_selected_id = Some(bot_id.to_string());
    s.m3.bots_rename_active = false;
    s.m3.bots_rename_edit.clear();
    s.m3.bots_token_edit.clear();
    if previous.as_deref() != Some(bot_id) {
        s.m3.bots_qr = None;
    }
    s.m3.status_notice = None;
    close_select();
}

fn toggle_workspace(s: &mut AppState, bot_id: &str, workspace_id: &str, checked: bool) {
    let Some(bot) = cached_bot(s, bot_id) else {
        return;
    };
    let refs = s.m3_get("bots").map(workspace_refs_for).unwrap_or_default();
    let allowed_raw = bot_allowed_workspaces(&bot);
    let all_allowed = all_workspaces_allowed(&allowed_raw);
    let mut current: Vec<String> = if all_allowed {
        refs.iter().map(|item| item.id.clone()).collect()
    } else {
        canonical_allowed_ids(&allowed_raw, &refs)
    };
    if checked {
        if !current.iter().any(|item| item == workspace_id) {
            current.push(workspace_id.to_string());
        }
    } else {
        current.retain(|item| item != workspace_id);
    }
    let normalized = normalize_workspaces(current);
    patch_bot(s, bot_id, json!({ "allowedWorkspaces": normalized }));
}

fn set_workspace_mode(s: &mut AppState, bot_id: &str, mode: &str) {
    let refs = s.m3_get("bots").map(workspace_refs_for).unwrap_or_default();
    let next = if mode == "all" {
        vec!["*".to_string()]
    } else if let Some(first) = refs.first() {
        vec![first.id.clone()]
    } else {
        vec!["*".to_string()]
    };
    patch_bot(s, bot_id, json!({ "allowedWorkspaces": next }));
}

fn set_group_enabled(s: &mut AppState, bot_id: &str, chat_id: &str, enabled: bool) {
    if s.m3.bots_saving_groups.contains(chat_id) {
        return;
    }
    optimistic_group_enabled(s, bot_id, chat_id, enabled);
    s.m3_rpc(
        "bots.mutate",
        json!({
            "action": "setGroupEnabled",
            "id": bot_id,
            "payload": {
                "botId": bot_id,
                "chatId": chat_id,
                "enabled": enabled,
            },
        }),
    );
}

fn retry_private_delivery(s: &mut AppState, bot_id: &str, delivery_id: &str) {
    if s.m3.bots_retrying_delivery.contains(delivery_id) {
        return;
    }
    s.m3_rpc(
        "bots.mutate",
        json!({
            "action": "retryPrivateDelivery",
            "id": bot_id,
            "payload": {
                "botId": bot_id,
                "deliveryId": delivery_id,
            },
        }),
    );
}

fn recover_storage(s: &mut AppState, issues: &Value) {
    s.m3.bots_confirm_recover = false;
    s.m3_rpc(
        "bots.mutate",
        json!({
            "action": "recoverStorage",
            "issues": issues.clone(),
            "payload": { "issues": issues.clone() },
        }),
    );
}

fn copy_bind_command(s: &mut AppState, tx: &mut Tx, code: &str, expired: bool) {
    if expired {
        return;
    }
    tx.copy(format!("/bind {code}"));
    s.m3.status_notice = Some(l(
        s,
        "绑定命令已复制，请打开机器人私聊，粘贴并发送。",
        "Bind command copied. Open the private bot chat, then paste and send it.",
    ));
    tx.instant();
}

// ── Localization tables ─────────────────────────────────────────────────────

fn channel_label(s: &AppState, provider: &str) -> String {
    match provider {
        "weixin" => l(s, "微信", "Weixin"),
        "feishu" => l(s, "飞书", "Feishu"),
        "lark" => "Lark".to_string(),
        "telegram" => "Telegram".to_string(),
        "dingding" => l(s, "钉钉", "DingTalk"),
        "discord" => "Discord".to_string(),
        "wecom" => l(s, "企业微信", "WeCom"),
        "webhook" => "Webhook".to_string(),
        other => other.to_string(),
    }
}

fn region_tag(s: &AppState, provider: &str) -> Option<String> {
    match provider {
        "feishu" => Some(l(s, "中国", "CN")),
        "lark" => Some(l(s, "全球", "Global")),
        _ => None,
    }
}

fn provider_description(s: &AppState, provider: &str) -> String {
    match provider {
        "weixin" => l(
            s,
            "扫码登录，首条消息激活。",
            "Scan to log in; first message activates.",
        ),
        "feishu" | "lark" => l(
            s,
            "扫码创建应用，再消息绑定。",
            "Scan to create an app, then bind by message.",
        ),
        "telegram" => l(
            s,
            "创建机器人，再消息绑定。",
            "Create a bot, then bind by message.",
        ),
        "dingding" => l(
            s,
            "钉钉机器人集成规划中。",
            "DingTalk bot integration is planned.",
        ),
        "discord" => l(
            s,
            "Discord 机器人集成规划中。",
            "Discord bot integration is planned.",
        ),
        "wecom" => l(
            s,
            "企业微信机器人集成规划中。",
            "WeCom bot integration is planned.",
        ),
        "webhook" => l(
            s,
            "从你的系统接收入站回调，并可配置出站回复。",
            "Receive callbacks from your own system and optionally push replies back.",
        ),
        _ => String::new(),
    }
}

fn bot_token_description(s: &AppState, provider: &str) -> String {
    match provider {
        "feishu" | "lark" => l(s, "扫码获取应用凭据。", "Scan to get app credentials."),
        "telegram" => l(s, "保存 BotFather token。", "Save the BotFather token."),
        "webhook" => l(
            s,
            "用于连接这个 Webhook 机器人。",
            "Used to connect this webhook bot.",
        ),
        "weixin" => l(
            s,
            "扫码后自动保存凭据。",
            "Credentials are saved after scan.",
        ),
        _ => String::new(),
    }
}

fn runtime_message(s: &AppState, message_id: &str) -> Option<String> {
    let trimmed = message_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    let key = if trimmed.starts_with("bots.runtime.") || trimmed.starts_with("bots.") {
        trimmed.to_string()
    } else {
        format!("bots.runtime.{trimmed}")
    };
    let (zh, en) = match key.as_str() {
        "bots.runtime.botDisabled" => ("机器人已停用。", "Bot is disabled."),
        "bots.runtime.boundConnectionInterrupted" => ("连接中断", "Disconnected"),
        "bots.runtime.boundConnectionInterruptedDescription" => (
            "机器人已绑定，但当前长连接中断。",
            "The bot is bound, but its persistent connection is interrupted.",
        ),
        "bots.runtime.cannotConnectFeishu" => ("无法连接飞书", "Unable to connect to Feishu"),
        "bots.runtime.cannotConnectLark" => ("无法连接 Lark", "Unable to connect to Lark"),
        "bots.runtime.connectionBlocksBinding" => (
            "机器人当前无法接收消息，因此暂时不能完成绑定。",
            "The bot cannot receive messages, so binding is temporarily unavailable.",
        ),
        "bots.runtime.connectionFailed" => ("机器人连接失败", "Bot connection failed"),
        "bots.runtime.credentialsSavedConnectionFailedDescription" => (
            "应用凭据已保存，但长连接失败。",
            "App credentials are saved, but the persistent connection failed.",
        ),
        "bots.runtime.deliveryFailed" => ("机器人回复发送失败", "Bot reply delivery failed"),
        "bots.runtime.deliveryFailedDescription" => (
            "消息未能送达，请提供以下错误详情以便排查。下一次发送成功后，此提示会自动清除。",
            "The message could not be delivered. Share the details below for troubleshooting. This notice clears after the next successful send.",
        ),
        "bots.runtime.errorCode" => ("错误码", "Error code"),
        "bots.runtime.errorDetail" => ("详情", "Details"),
        "bots.runtime.feishuConnectionFailed" => ("飞书连接失败", "Feishu connection failed"),
        "bots.runtime.feishuConnectionInterrupted" => {
            ("飞书连接已中断", "Feishu connection interrupted")
        }
        "bots.runtime.feishuConnectionRecoverySuggestion" => (
            "长连接数可能已达上限或飞书服务繁忙。请稍后重试；若持续失败，可绑定新的机器人。",
            "The long-connection limit may have been reached, or Feishu may be busy. Try again later; if the problem persists, bind a new bot.",
        ),
        "bots.runtime.feishuWebSocketConnecting" => {
            ("飞书 WebSocket 连接中。", "Feishu WebSocket is connecting.")
        }
        "bots.runtime.feishuWebSocketRunning" => {
            ("飞书 WebSocket 运行中。", "Feishu WebSocket is running.")
        }
        "bots.runtime.feishuWebSocketStarting" => {
            ("飞书 WebSocket 启动中。", "Feishu WebSocket is starting.")
        }
        "bots.runtime.feishuWebSocketStopped" => {
            ("飞书 WebSocket 已停止。", "Feishu WebSocket is stopped.")
        }
        "bots.runtime.larkConnectionFailed" => ("Lark 连接失败", "Lark connection failed"),
        "bots.runtime.larkConnectionInterrupted" => {
            ("Lark 连接已中断", "Lark connection interrupted")
        }
        "bots.runtime.larkConnectionRecoverySuggestion" => (
            "长连接数可能已达上限或 Lark 服务繁忙。请稍后重试；若持续失败，可绑定新的机器人。",
            "The long-connection limit may have been reached, or Lark may be busy. Try again later; if the problem persists, bind a new bot.",
        ),
        "bots.runtime.telegramLongPollingHandledElsewhere" => (
            "Telegram 长轮询由另一个 ZCode 窗口处理。",
            "Telegram long polling is handled by another ZCode window.",
        ),
        "bots.runtime.telegramLongPollingRunning" => (
            "Telegram 长轮询运行中。",
            "Telegram long polling is running.",
        ),
        "bots.runtime.telegramLongPollingStarting" => (
            "Telegram 长轮询启动中。",
            "Telegram long polling is starting.",
        ),
        "bots.runtime.telegramLongPollingStopped" => (
            "Telegram 长轮询已停止。",
            "Telegram long polling is stopped.",
        ),
        "bots.runtime.telegramPollingFailedRetrying" => (
            "Telegram 轮询失败，正在重试。",
            "Telegram polling failed; retrying.",
        ),
        "bots.runtime.telegramTokenMissing" => (
            "Telegram 机器人凭据缺失。",
            "Telegram bot credential is missing.",
        ),
        "bots.runtime.unknownError" => ("未知连接错误", "Unknown connection error"),
        "bots.runtime.weixinLongPollingRunning" => {
            ("微信长轮询运行中。", "Weixin long polling is running.")
        }
        "bots.runtime.weixinLongPollingStarting" => {
            ("微信长轮询启动中。", "Weixin long polling is starting.")
        }
        "bots.runtime.weixinLongPollingStopped" => {
            ("微信长轮询已停止。", "Weixin long polling is stopped.")
        }
        _ => return None,
    };
    Some(l(s, zh, en))
}

fn runtime_text(s: &AppState, runtime: Option<&Value>, enabled: bool) -> String {
    if let Some(rt) = runtime {
        let message_id = field_str(rt, "messageId").trim();
        if !message_id.is_empty() {
            if let Some(text) = runtime_message(s, message_id) {
                return text;
            }
        }
        let message = field_str(rt, "message").trim();
        if !message.is_empty() {
            return message.to_string();
        }
        let status = field_str(rt, "status").trim();
        if !status.is_empty() {
            return status.to_string();
        }
    }
    if enabled {
        "enabled".to_string()
    } else {
        "disabled".to_string()
    }
}

fn runtime_dot_color(runtime: Option<&Value>, enabled: bool, t: &ZCodeTokens) -> Color {
    let status = runtime.map(|rt| field_str(rt, "status")).unwrap_or("");
    if status == "error" {
        t.destructive
    } else if status == "polling" || status == "connected" {
        t.success
    } else if enabled {
        t.foreground_subtle
    } else {
        t.border
    }
}

#[derive(Clone, Copy)]
struct ReplyOption {
    id: &'static str,
    zh_label: &'static str,
    en_label: &'static str,
    zh_desc: &'static str,
    en_desc: &'static str,
}

const REPLY_GRANULARITIES: [ReplyOption; 4] = [
    ReplyOption {
        id: "assistant_changes",
        zh_label: "标准回复",
        en_label: "Standard reply",
        zh_desc: "回复助手正文和文件变更，隐藏工具调用过程。",
        en_desc: "Send assistant text and file changes, without tool-call progress.",
    },
    ReplyOption {
        id: "assistant_toolcalls_changes",
        zh_label: "完整回复",
        en_label: "Full reply",
        zh_desc: "回复助手正文、工具调用进度和文件变更。",
        en_desc: "Send assistant text, tool-call progress, and file changes.",
    },
    ReplyOption {
        id: "summary_changes",
        zh_label: "摘要回复",
        en_label: "Summary reply",
        zh_desc: "仅回复最终结果和文件变更摘要，适合低打扰通知。",
        en_desc: "Send only the final result and change summary for quieter notifications.",
    },
    ReplyOption {
        id: "streaming_card",
        zh_label: "流式卡片",
        en_label: "Streaming card",
        zh_desc: "飞书/Lark 仅支持基于 Card JSON 2.0 的流式卡片，工具调用只显示折叠摘要。",
        en_desc: "Feishu/Lark only support Card JSON 2.0 streaming cards, with tool calls shown only as collapsed summaries.",
    },
];

fn reply_options(provider: &str) -> Vec<ReplyOption> {
    if is_feishu_like(provider) {
        vec![REPLY_GRANULARITIES[3]]
    } else {
        vec![
            REPLY_GRANULARITIES[0],
            REPLY_GRANULARITIES[1],
            REPLY_GRANULARITIES[2],
        ]
    }
}

fn effective_reply_option(provider: &str, reply_mode: &str) -> ReplyOption {
    let options = reply_options(provider);
    options
        .iter()
        .find(|option| option.id == reply_mode)
        .copied()
        .unwrap_or(options[0])
}

fn extract_error_code(message: &str) -> Option<String> {
    // Equivalent to /\b\d{7,}\b/u without a regex: first run of 7+ ASCII digits
    // not adjacent to an ASCII alphanumeric or underscore.
    let bytes = message.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if !bytes[index].is_ascii_digit() {
            index += 1;
            continue;
        }
        let start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        let end = index;
        let len = end - start;
        let left_ok =
            start == 0 || !(bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_');
        let right_ok =
            end == bytes.len() || !(bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_');
        if len >= 7 && left_ok && right_ok {
            return Some(message[start..end].to_string());
        }
    }
    None
}

fn bot_state_weixin_activated(data: &Value, bot_id: &str) -> bool {
    for state in bot_states_array(data) {
        if field_str(state, "botId") != bot_id {
            continue;
        }
        if let Some(value) = state.get("weixinActivatedAt") {
            if value.as_u64().is_some_and(|n| n > 0)
                || value.as_f64().is_some_and(|n| n > 0.0)
                || value.as_str().is_some_and(|text| !text.trim().is_empty())
                || value.as_bool() == Some(true)
            {
                return true;
            }
        }
    }
    false
}

fn display_bot_name(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn qr_meta_message(error: &Option<String>, status: &str) -> Option<String> {
    let message = error.as_deref()?.trim();
    if message.is_empty()
        || message == status
        || matches!(
            message,
            "pending" | "scanned" | "expired" | "error" | "access_denied" | "success"
        )
    {
        return None;
    }
    Some(message.to_string())
}

// ── Presentational primitives ───────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnKind {
    Primary,
    Outline,
    Ghost,
    Destructive,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnSize {
    Lg,
    Default,
    Sm,
}

fn btn(
    key: &str,
    label: &str,
    icon: Option<&'static Icon>,
    kind: BtnKind,
    size: BtnSize,
    full_width: bool,
    disabled: bool,
    loading: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let (h, px, radius, icon_size) = match size {
        BtnSize::Lg => (t.button_height_lg, 10.0, t.radius_lg, 16.0),
        BtnSize::Default => (t.button_height_default, 8.0, t.radius_md, 14.0),
        BtnSize::Sm => (t.button_height_sm, 8.0, t.radius_md, 12.0),
    };
    let (fill, text_color, hover_fill, border_color) = match kind {
        BtnKind::Primary => (
            t.primary,
            t.primary_foreground,
            t.primary.alpha(0.8),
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
        BtnKind::Destructive => (
            t.destructive,
            t.destructive_foreground,
            t.destructive.alpha(0.9),
            Color::TRANSPARENT,
        ),
    };
    let label = label.to_string();
    let mut button = row()
        .key(key.to_string())
        .h(h)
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
        .transition(rune::Transition::none());
    if full_width {
        button = button.w_full();
    }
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

fn switch_btn(
    key: &str,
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
        .transition(rune::Transition::none());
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

fn group_card(key: &str, t: &ZCodeTokens) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .min_w(0.0)
        .radius(12.0)
        .border(1.0, t.border)
        .fill(t.card)
        .clip_rounded(12.0)
}

fn detail_panel(key: &str, content: El, t: &ZCodeTokens) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .min_w(0.0)
        .radius(8.0)
        .fill(t.background)
        .padding(12.0)
        .child(content)
}

fn setting_row(
    key: &str,
    first: bool,
    label: &str,
    description: &str,
    control: El,
    detail: Option<El>,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let mut left = col()
        .key(format!("{key}-text"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(4.0)
        .child(
            text(label.to_string())
                .font(ty.base_medium)
                .color(t.foreground)
                .wrap()
                .w_full()
                .min_w(0.0),
        );
    if !description.trim().is_empty() {
        left = left.child(
            text(description.to_string())
                .font(base_relaxed(t))
                .color(t.foreground_subtle)
                .wrap()
                .w_full()
                .min_w(0.0),
        );
    }
    let mut cell = col()
        .key(key.to_string())
        .w_full()
        .min_w(0.0)
        .px(16.0)
        .py(12.0)
        .gap(12.0);
    if !first {
        cell = cell.border_sides([0.5, 0.0, 0.0, 0.0], t.border);
    }
    let control_slot = el()
        .key(format!("{key}-control"))
        .items_center()
        .justify_end()
        .child(control);
    let main = if is_narrow() {
        col()
            .key(format!("{key}-main"))
            .w_full()
            .min_w(0.0)
            .items_stretch()
            .gap(12.0)
            .child(left)
            .child(control_slot.w_full().min_w(0.0))
    } else {
        row()
            .key(format!("{key}-main"))
            .w_full()
            .min_w(0.0)
            .items_center()
            .gap(16.0)
            .child(left)
            .child(control_slot.w(192.0).shrink_by(0.0))
    };
    cell = cell.child(main);
    if let Some(detail) = detail {
        cell = cell.child(detail);
    }
    cell
}

fn region_pill(label: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .h(20.0)
        .px(8.0)
        .items_center()
        .justify_center()
        .shrink_by(0.0)
        .radius(9999.0)
        .border(1.0, t.border)
        .child(
            text(label.to_string())
                .font(ty.xs_medium)
                .color(t.foreground_subtle)
                .nowrap(),
        )
}

fn channel_icon_pixels(provider: &str) -> Option<Pixels> {
    let (key, bytes): (&'static str, &'static [u8]) = match provider {
        "weixin" => (
            "weixin",
            include_bytes!("../../assets/channel-icons/icon-weixin@2x.png"),
        ),
        "feishu" | "lark" => (
            "feishu",
            include_bytes!("../../assets/channel-icons/icon-feishu@2x.png"),
        ),
        "telegram" => (
            "telegram",
            include_bytes!("../../assets/channel-icons/icon-telegram@2x.png"),
        ),
        "dingding" => (
            "dingding",
            include_bytes!("../../assets/channel-icons/icon-dingding@2x.png"),
        ),
        "discord" => (
            "discord",
            include_bytes!("../../assets/channel-icons/icon-discord@2x.png"),
        ),
        "wecom" => (
            "wecom",
            include_bytes!("../../assets/channel-icons/icon-wecom@2x.png"),
        ),
        _ => return None,
    };
    thread_local! {
        static CACHE: RefCell<std::collections::HashMap<&'static str, Option<Pixels>>> =
            RefCell::new(std::collections::HashMap::new());
    }
    CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if let Some(hit) = cache.get(key) {
            return hit.clone();
        }
        let limits = rune::image::ImageLimits::new()
            .with_max_alloc(4 * 1024 * 1024)
            .with_max_pixels(1024 * 1024);
        let decoded = rune::image::raster_rgba_contain(bytes, 128, 128, limits)
            .ok()
            .map(|(w, h, rgba)| Pixels::from_rgba(w, h, rgba));
        cache.insert(key, decoded.clone());
        decoded
    })
}

fn provider_icon(provider: &str, size: f32, color: Color) -> El {
    if let Some(pixels) = channel_icon_pixels(provider) {
        return el()
            .size(size, size)
            .shrink_by(0.0)
            .pixels_fit(&pixels, SurfaceFit::Fit)
            .a11y_hidden();
    }
    let icon: &'static Icon = match provider {
        "telegram" => &ICON_SEND,
        "weixin" => &ICON_MESSAGE_CIRCLE,
        "feishu" | "lark" => &icons::MESSAGE_SQUARE_TEXT,
        "webhook" => &ICON_WEBHOOK,
        _ => &icons::BOT,
    };
    rune::icon(icon, size)
        .color(color)
        .shrink_by(0.0)
        .a11y_hidden()
}

fn qr_image_frame(key: &str, data: &str, alt: &str, t: &ZCodeTokens) -> El {
    let qr = crate::ui::qr::view(&format!("{key}-canvas"), data, 144.0, t);
    el().key(key.to_string())
        .size(160.0, 160.0)
        .shrink_by(0.0)
        .items_center()
        .justify_center()
        .radius(8.0)
        .border(1.0, t.border)
        .fill(t.surface)
        .padding(8.0)
        .role("img")
        .label(alt.to_string())
        .child(qr)
}

fn text_input_shell(key: &str, input: El, disabled: bool, t: &ZCodeTokens) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .min_w(0.0)
        .h(40.0)
        .items_center()
        .px(10.0)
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

fn confirm_overlay(
    key_prefix: &str,
    title: &str,
    description: &str,
    confirm_label: &str,
    cancel_label: &str,
    on_cancel: impl Fn(&mut AppState, &mut Tx) + 'static,
    on_confirm: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let cancel = Rc::new(on_cancel);
    let cancel_scrim = cancel.clone();
    let cancel_escape = cancel.clone();
    // Extend the scrim above the body slot so it also dims the modal header;
    // the outer dialog card's rounded clip keeps the bounds clean.
    let scrim = el()
        .key(format!("{key_prefix}-scrim"))
        .pin(Some(0.0), Some(-120.0), Some(0.0), Some(0.0))
        .fill(Color::BLACK.alpha(0.45))
        .transition(rune::Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            cancel_scrim(s, tx);
            tx.instant();
        });
    let cancel_btn_closure = cancel.clone();
    let cancel_btn = btn(
        &format!("{key_prefix}-cancel"),
        cancel_label,
        None,
        BtnKind::Outline,
        BtnSize::Default,
        false,
        false,
        false,
        move |s: &mut AppState, tx: &mut Tx| cancel_btn_closure(s, tx),
        t,
        k,
    );
    let confirm_btn = btn(
        &format!("{key_prefix}-confirm"),
        confirm_label,
        None,
        BtnKind::Destructive,
        BtnSize::Default,
        false,
        false,
        false,
        move |s: &mut AppState, tx: &mut Tx| on_confirm(s, tx),
        t,
        k,
    );
    let card = col()
        .key(format!("{key_prefix}-card"))
        .w(420.0)
        .max_w_frac(0.9)
        .gap(12.0)
        .radius(16.0)
        .border(1.0, t.popover_border)
        .fill(t.popover)
        .shadow(8.0, 28.0, Color::BLACK.alpha(0.30))
        .padding(20.0)
        .role("alertdialog")
        .label(title.to_string())
        .child(
            text(title.to_string())
                .key(format!("{key_prefix}-title"))
                .font(lg_medium(t))
                .color(t.foreground)
                .wrap()
                .w_full()
                .min_w(0.0),
        )
        .child(
            text(description.to_string())
                .key(format!("{key_prefix}-description"))
                .font(ty.base)
                .color(t.foreground_subtle)
                .wrap()
                .w_full()
                .min_w(0.0),
        )
        .child(
            row()
                .key(format!("{key_prefix}-actions"))
                .w_full()
                .min_w(0.0)
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(8.0)
                .child(cancel_btn)
                .child(confirm_btn),
        );
    let host = el()
        .key(format!("{key_prefix}-host"))
        .pin(Some(0.0), Some(-120.0), Some(0.0), Some(0.0))
        .items_center()
        .justify_center()
        .padding(16.0)
        .child(card);
    col()
        .key(format!("{key_prefix}-layer"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .w_full()
        .h_full()
        .transition(rune::Transition::none())
        .on_escape(move |s: &mut AppState, tx: &mut Tx| {
            cancel_escape(s, tx);
            tx.instant();
        })
        .child(scrim)
        .child(host)
}

// ── WebRemoteControlDialog (Bot Channel + scan/login card) ──────────────────

const REMOTE_BOT_ENTRIES: [&str; 4] = ["weixin", "feishu", "lark", "telegram"];

fn remote_bot_description(s: &AppState, provider: &str) -> String {
    match provider {
        "weixin" => l(
            s,
            "从微信会话打开这个工作区。",
            "Open this workspace from Weixin chat.",
        ),
        "feishu" => l(
            s,
            "从飞书打开这个工作区。",
            "Open this workspace from Feishu.",
        ),
        "lark" => l(
            s,
            "从 Lark 打开这个工作区。",
            "Open this workspace from Lark.",
        ),
        "telegram" => l(
            s,
            "从 Telegram 打开这个工作区。",
            "Open this workspace from Telegram.",
        ),
        _ => String::new(),
    }
}

fn remote_bot_title(s: &AppState, provider: &str) -> String {
    match provider {
        "weixin" => l(s, "微信", "Weixin"),
        "feishu" => l(s, "飞书", "Feishu"),
        "lark" => "Lark".to_string(),
        "telegram" => "Telegram".to_string(),
        _ => channel_label(s, provider),
    }
}

fn remote_scan_card(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let card = col()
        .key("web-remote-control-scan-card")
        .min_w(0.0)
        .min_h(360.0)
        .radius(12.0)
        .border(1.0, t.border)
        .fill(t.card)
        .padding(16.0);
    if !s.auth.authenticated {
        let login_label = l(s, "登录", "Sign in");
        let login = btn(
            "web-remote-control-login",
            &login_label,
            None,
            BtnKind::Primary,
            BtnSize::Default,
            false,
            false,
            false,
            |s: &mut AppState, tx: &mut Tx| {
                let _ = s.request_auth_start_oauth(None);
                tx.instant();
            },
            t,
            k,
        );
        return card.child(
            col()
                .key("web-remote-control-auth-required")
                .w_full()
                .grow(1.0)
                .items_center()
                .justify_center()
                .gap(16.0)
                .px(16.0)
                .py(24.0)
                .child(
                    rune::icon(&ICON_MONITOR_SMARTPHONE, 32.0)
                        .color(t.foreground_subtle)
                        .a11y_hidden(),
                )
                .child(
                    col()
                        .key("web-remote-control-auth-copy")
                        .w_full()
                        .max_w(420.0)
                        .min_w(0.0)
                        .items_center()
                        .gap(8.0)
                        .child(
                            text(l(s, "需要先登录", "Sign in required"))
                                .font(lg_medium(t))
                                .color(t.foreground)
                                .align(rune::Align::Center),
                        )
                        .child(
                            text(l(
                                s,
                                "登录后即可使用手机远程控制。手机和电脑需登录同一账号。",
                                "Sign in to control this computer from your phone. Use the same account on both devices.",
                            ))
                            .font(base_relaxed(t))
                            .color(t.foreground_subtle)
                            .wrap()
                            .w_full()
                            .max_w(420.0)
                            .min_w(0.0)
                            .align(rune::Align::Center),
                        ),
                )
                .child(login),
        );
    }

    // Rune is a standalone shell with no Electron relay process, so there is
    // no real remote-control session or QR to start here. Keep the panel
    // honest rather than showing dead Stop / Copy placeholders.
    card.child(
        col()
            .key("web-remote-control-unavailable")
            .w_full()
            .grow(1.0)
            .min_h(280.0)
            .items_center()
            .justify_center()
            .gap(12.0)
            .px(16.0)
            .py(24.0)
            .child(
                rune::icon(&ICON_MONITOR_SMARTPHONE, 32.0)
                    .color(t.foreground_subtle)
                    .a11y_hidden(),
            )
            .child(
                text(l(s, "移动端远程控制不可用", "Mobile remote control unavailable"))
                    .font(ty.base_medium)
                    .color(t.foreground)
                    .wrap()
                    .w_full()
                    .min_w(0.0)
                    .align(rune::Align::Center),
            )
            .child(
                text(l(
                    s,
                    "独立模式未连接 Electron relay，因此暂时无法通过手机远程控制此工作区。你可以使用右侧的 Bot Channel 连接聊天机器人。",
                    "Standalone mode has no Electron relay, so remote control from your phone is unavailable. Use Bot Channel on the right to connect a chat bot instead.",
                ))
                .font(base_relaxed(t))
                .color(t.foreground_subtle)
                .wrap()
                .w_full()
                .max_w(340.0)
                .min_w(0.0)
                .align(rune::Align::Center),
            ),
    )
}

fn remote_bot_channel(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let mut cards = col()
        .key("web-remote-control-bot-entries")
        .w_full()
        .min_h(0.0)
        .grow(1.0)
        .gap(12.0);
    for provider in REMOTE_BOT_ENTRIES {
        let title = remote_bot_title(s, provider);
        let description = remote_bot_description(s, provider);
        let configure = l(s, "去 Bot Channels 配置", "Configure in bot channels");
        let mut title_row = row()
            .key(format!("web-remote-control-bot-title-row-{provider}"))
            .items_center()
            .gap(6.0)
            .child(
                text(title.clone())
                    .font(ty.base_medium)
                    .color(t.foreground)
                    .truncate(),
            );
        if let Some(tag) = region_tag(s, provider) {
            title_row = title_row.child(region_pill(&tag, t));
        }
        let entry = row()
            .key(format!("web-remote-control-bot-entry-{provider}"))
            .w_full()
            .min_w(0.0)
            .items_start()
            .gap(12.0)
            .radius(8.0)
            .border(1.0, Color::TRANSPARENT)
            .fill(t.surface)
            .px(12.0)
            .py(12.0)
            .role("button")
            .label(title)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .hover_fill(t.surface_hover)
            .transition(rune::Transition::none())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.open_bots_dialog(Some(provider));
                tx.instant();
            })
            .child(provider_icon(provider, 48.0, t.foreground))
            .child(
                col()
                    .key(format!("web-remote-control-bot-copy-{provider}"))
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(title_row)
                    .child(
                        text(description)
                            .font(base_relaxed(t))
                            .color(t.foreground_subtle)
                            .wrap()
                            .w_full()
                            .min_w(0.0),
                    )
                    .child(
                        text(configure)
                            .font(ty.base_medium)
                            .color(t.primary)
                            .nowrap(),
                    ),
            );
        cards = cards.child(entry);
    }
    let manage = btn(
        "web-remote-control-open-bots",
        &l(s, "机器人管理", "Manage bots"),
        Some(&icons::BOT),
        BtnKind::Outline,
        BtnSize::Lg,
        true,
        false,
        false,
        |s: &mut AppState, tx: &mut Tx| {
            s.open_bots_dialog(None);
            tx.instant();
        },
        t,
        k,
    );
    col()
        .key("web-remote-control-bot-channel")
        .min_w(0.0)
        .min_h(360.0)
        .radius(12.0)
        .border(1.0, t.border)
        .fill(t.card)
        .padding(16.0)
        .child(
            row()
                .key("web-remote-control-bot-channel-heading")
                .w_full()
                .items_start()
                .gap(8.0)
                .mb(16.0)
                .child(
                    el().key("web-remote-control-bot-channel-icon")
                        .mt(2.0)
                        .shrink_by(0.0)
                        .child(
                            rune::icon(&icons::BOT, 16.0)
                                .color(t.foreground_subtle)
                                .a11y_hidden(),
                        ),
                )
                .child(
                    col()
                        .key("web-remote-control-bot-channel-copy")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(
                            text(l(s, "使用 Bot Channel", "Use a bot channel"))
                                .font(ty.base_medium)
                                .color(t.foreground),
                        )
                        .child(
                            text(l(
                                s,
                                "连接聊天 Bot，适合更长时间的移动端访问。",
                                "Connect a chat bot for longer-running mobile access.",
                            ))
                            .font(base_relaxed(t))
                            .color(t.foreground_subtle)
                            .wrap()
                            .w_full()
                            .min_w(0.0),
                        ),
                ),
        )
        .child(cards)
        .child(
            col()
                .key("web-remote-control-manage-wrap")
                .w_full()
                .mt(12.0)
                .child(manage),
        )
}

/// Mobile remote control dialog body (wrapped by `settings::modal_frame`).
pub fn web_remote_control_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let narrow = is_narrow();
    let scan_card = remote_scan_card(s, t, k);
    let channel = remote_bot_channel(s, t, k);
    let main_grid = if narrow {
        col()
            .key("web-remote-control-main-grid")
            .w_full()
            .min_w(0.0)
            .gap(16.0)
            .child(scan_card.w_full())
            .child(channel.w_full().min_w(0.0))
    } else {
        row()
            .key("web-remote-control-main-grid")
            .w_full()
            .min_w(0.0)
            .items_stretch()
            .gap(16.0)
            .child(scan_card.grow(1.45).min_w(0.0))
            .child(channel.grow(1.0).min_w(300.0))
    };
    col()
        .key("web-remote-control-view")
        .w_full()
        .max_w(896.0)
        .h_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .key("web-remote-control-scroll-content")
                .w_full()
                .padding(if narrow { 16.0 } else { 20.0 })
                .child(main_grid),
        )
        .scroll_bar(k)
}

// ── BotsDialog pieces ───────────────────────────────────────────────────────

fn storage_alert_row(s: &AppState, issues: &[Value], t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let files = issues
        .iter()
        .map(issue_filename)
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let desc_template = l(
        s,
        "{files} 已损坏。可先备份并重建，再继续添加机器人。",
        "{files} is damaged. Back it up and rebuild it to continue adding bots.",
    );
    let desc = replace_token(&desc_template, "files", &files);
    let recovering = s.m3.bots_recovering;
    let label = l(s, "备份并恢复", "Back up and restore");
    let button = btn(
        "bot-storage-recover",
        &label,
        None,
        BtnKind::Outline,
        BtnSize::Default,
        false,
        recovering,
        recovering,
        |s: &mut AppState, tx: &mut Tx| {
            if !s.m3.bots_recovering {
                s.m3.bots_confirm_recover = true;
                tx.instant();
            }
        },
        t,
        k,
    );
    row()
        .key("bots-storage-alert")
        .w_full()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .gap(12.0)
        .radius(8.0)
        .border(1.0, t.border)
        .fill(t.warning_surface)
        .padding(12.0)
        .role("alert")
        .child(
            col()
                .key("bots-storage-alert-copy")
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(
                    text(l(s, "机器人数据需要恢复", "Bot data needs recovery"))
                        .font(ty.base_medium)
                        .color(t.warning_surface_foreground),
                )
                .child(
                    text(desc)
                        .font(ty.base)
                        .color(t.warning_surface_foreground)
                        .wrap()
                        .w_full()
                        .min_w(0.0),
                ),
        )
        .child(button)
}

fn error_banner(key: &str, message: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .key(key.to_string())
        .w_full()
        .min_w(0.0)
        .items_start()
        .gap(8.0)
        .radius(8.0)
        .border(1.0, t.destructive)
        .fill(t.destructive_surface)
        .px(12.0)
        .py(8.0)
        .child(
            el().key(format!("{key}-icon"))
                .shrink_by(0.0)
                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.destructive)),
        )
        .child(
            text(message.to_string())
                .font(ty.base)
                .color(t.destructive_surface_foreground)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

fn provider_grid_card(
    s: &AppState,
    provider: &'static str,
    implemented: bool,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let creating_this = s.m3.bots_creating_provider.as_deref() == Some(provider);
    let busy = s.m3.bots_creating_provider.is_some() || s.m3.bots_recovering;
    let disabled = !implemented || busy;
    let mut card = row()
        .key(format!("bots-provider-card-{provider}"))
        .w_full()
        .min_w(0.0)
        .items_start()
        .gap(12.0)
        .radius(8.0)
        .border(
            1.0,
            if creating_this {
                t.input_border_focused
            } else {
                t.card_border
            },
        )
        .fill(if creating_this {
            t.surface_hover
        } else {
            t.card
        })
        .px(12.0)
        .py(16.0)
        .role("button")
        .label(channel_label(s, provider))
        .disabled(disabled)
        .cursor(if disabled {
            Cursor::NotAllowed
        } else {
            Cursor::Pointer
        })
        .opacity(if disabled && !creating_this { 0.6 } else { 1.0 })
        .focusable(!disabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .transition(rune::Transition::none());
    if !disabled {
        card = card.hover_fill(t.surface_hover);
    }
    if creating_this {
        card = card.child(
            row()
                .key(format!("bots-provider-card-spinner-{provider}"))
                .size(40.0, 40.0)
                .shrink_by(0.0)
                .items_center()
                .justify_center()
                .child(
                    Loader::new()
                        .size(24.0)
                        .color(t.foreground_subtle)
                        .period(1.0)
                        .essential(true)
                        .build(k),
                ),
        );
    } else {
        card = card.child(
            provider_icon(provider, 40.0, t.foreground)
                .key(format!("bots-provider-card-icon-{provider}")),
        );
    }
    let mut title_row = row()
        .key(format!("bots-provider-card-title-{provider}"))
        .min_w(0.0)
        .items_center()
        .gap(6.0)
        .child(
            text(channel_label(s, provider))
                .font(lg_medium(t))
                .color(t.foreground)
                .truncate(),
        );
    if let Some(tag) = region_tag(s, provider) {
        title_row = title_row.child(region_pill(&tag, t));
    }
    let description = if implemented {
        provider_description(s, provider)
    } else {
        l(s, "即将支持", "Coming soon")
    };
    card = card.child(
        col()
            .key(format!("bots-provider-card-copy-{provider}"))
            .grow(1.0)
            .min_w(0.0)
            .gap(4.0)
            .child(title_row)
            .child(
                text(description)
                    .font(ty.base)
                    .color(t.foreground_subtle)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            ),
    );
    if implemented {
        card = card.on_press(move |s: &mut AppState, tx: &mut Tx| {
            if s.m3.bots_creating_provider.is_some() || s.m3.bots_recovering {
                return;
            }
            s.bots_start_create(provider);
            tx.instant();
        });
    }
    card
}

fn new_bot_grid(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let entries: [(&'static str, bool); 7] = [
        ("weixin", true),
        ("feishu", true),
        ("lark", true),
        ("telegram", true),
        ("dingding", false),
        ("discord", false),
        ("wecom", false),
    ];
    let mut grid = el()
        .key("bots-provider-grid")
        .w_full()
        .min_w(0.0)
        .equal_columns(if is_narrow() { 1 } else { 2 })
        .gap(12.0);
    for (provider, implemented) in entries {
        grid = grid.child(provider_grid_card(s, provider, implemented, t, k));
    }
    col()
        .key("bots-new-bot")
        .w_full()
        .max_w(768.0)
        .self_center()
        .min_w(0.0)
        .gap(24.0)
        .transition(rune::Transition::none())
        .instant_entrances()
        .child(
            col().key("bots-new-bot-heading")
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .child(
                    text(l(s, "新建机器人", "New bot"))
                        .font(lg_medium(t))
                        .color(t.foreground),
                )
                .child(
                    text(l(
                        s,
                        "选择这个机器人接收消息的渠道。选择渠道后，再配置凭据、绑定、允许的 workspace 和默认上下文。",
                        "Choose where this bot will receive messages. After selecting a channel, configure credentials, binding, allowed workspaces, and defaults.",
                    ))
                    .font(base_relaxed(t))
                    .color(t.foreground_subtle)
                    .wrap()
                    .max_w(672.0)
                    .w_full()
                    .min_w(0.0),
                ),
        )
        .child(grid)
}

fn empty_detail(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let add = btn(
        "bots-empty-add",
        &l(s, "新建机器人", "New bot"),
        Some(&icons::PLUS),
        BtnKind::Outline,
        BtnSize::Lg,
        false,
        false,
        false,
        |s: &mut AppState, tx: &mut Tx| {
            begin_add_bot(s);
            tx.instant();
        },
        t,
        k,
    );
    col()
        .key("bots-empty-detail")
        .w_full()
        .min_h(420.0)
        .items_center()
        .justify_center()
        .gap(12.0)
        .child(
            rune::icon(&icons::BOT, 32.0)
                .color(t.foreground_subtle)
                .a11y_hidden(),
        )
        .child(
            text(l(s, "还没有配置机器人。", "No bots configured."))
                .font(ty.base)
                .color(t.foreground_subtle),
        )
        .child(add)
}

fn bot_list_item(
    s: &AppState,
    bot: &Value,
    runtime: Option<&Value>,
    selected: bool,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let bot_id = field_str(bot, "id").to_string();
    let provider = field_str(bot, "provider").to_string();
    let enabled = field_bool(bot, "enabled", true);
    let fallback = l(s, "新机器人", "New bot");
    let name = display_bot_name(field_str(bot, "name"), &fallback);
    let mut channel_row = row()
        .key(format!("bots-item-channel-{bot_id}"))
        .items_center()
        .flex_wrap()
        .gap(6.0)
        .child(
            text(channel_label(s, &provider))
                .font(ty.base)
                .color(t.foreground_subtle)
                .nowrap(),
        );
    if let Some(tag) = region_tag(s, &provider) {
        channel_row = channel_row.child(region_pill(&tag, t));
    }
    let select_id = bot_id.clone();
    row()
        .key(format!("bots-item-{bot_id}"))
        .w_full()
        .min_w(0.0)
        .items_center()
        .gap(8.0)
        .radius(12.0)
        .fill(if selected {
            t.surface_hover
        } else {
            Color::TRANSPARENT
        })
        .px(10.0)
        .py(12.0)
        .pr(16.0)
        .role("button")
        .label(name.clone())
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .hover_fill(t.surface_hover)
        .transition(rune::Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            select_bot(s, &select_id);
            tx.instant();
        })
        .child(provider_icon(&provider, 40.0, t.foreground_subtle))
        .child(
            col()
                .key(format!("bots-item-copy-{bot_id}"))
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
                )
                .child(channel_row),
        )
        .child(
            el().key(format!("bots-item-dot-{bot_id}"))
                .size(8.0, 8.0)
                .radius(4.0)
                .shrink_by(0.0)
                .fill(runtime_dot_color(runtime, enabled, t)),
        )
}

fn summary_card(
    s: &AppState,
    bot: &Value,
    runtime: Option<&Value>,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let bot_id = field_str(bot, "id").to_string();
    let provider = field_str(bot, "provider").to_string();
    let name_raw = field_str(bot, "name").to_string();
    let enabled = field_bool(bot, "enabled", true);
    let fallback = l(s, "新机器人", "New bot");
    let display_name = display_bot_name(&name_raw, &fallback);
    let runtime_status = runtime.map(|rt| field_str(rt, "status")).unwrap_or("");
    let has_runtime_error = runtime_status == "error";
    let is_bound = !field_str(bot, "providerUserId").trim().is_empty();
    let renaming =
        s.m3.bots_rename_active && s.m3.bots_selected_id.as_deref() == Some(bot_id.as_str());

    let name_control = if renaming {
        let input = TextInput::new(&s.m3.bots_rename_edit)
            .plain()
            .width(None)
            .autofocus()
            .select_all_on_focus(true)
            .placeholder(fallback.clone())
            .label(l(s, "机器人名称", "Bot name"))
            .text_style(lg_medium(t))
            .on_edit(|s: &mut AppState| &mut s.m3.bots_rename_edit)
            .on_submit(|s: &mut AppState, tx: &mut Tx| {
                commit_rename(s);
                tx.instant();
            })
            .on_blur(|s: &mut AppState, tx: &mut Tx| {
                commit_rename(s);
                tx.instant();
            })
            .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
                if ev.key == Key::Escape {
                    s.m3.bots_rename_active = false;
                    s.m3.bots_rename_edit.clear();
                    tx.instant();
                    true
                } else {
                    false
                }
            })
            .build(k)
            .key("bots-rename-input");
        row()
            .key("bots-rename-wrap")
            .w_full()
            .min_w(0.0)
            .max_w(448.0)
            .shrink()
            .items_center()
            .child(input)
    } else {
        let start_id = bot_id.clone();
        let start_name = name_raw.clone();
        let start_id_key = bot_id.clone();
        let start_name_key = name_raw.clone();
        row()
            .key("bots-name-button")
            .max_w(448.0)
            .min_w(0.0)
            .shrink()
            .px(4.0)
            .radius(4.0)
            .items_center()
            .role("button")
            .label(display_name.clone())
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(1.0, 0.0, t.input_border_focused)
            .hover_fill(t.hover)
            .transition(rune::Transition::none())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.m3.bots_rename_active = true;
                s.m3.bots_selected_id = Some(start_id.clone());
                s.m3.bots_creating = false;
                s.m3.bots_rename_edit.replace_text(start_name.clone());
                tx.instant();
            })
            .on_key(
                move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| -> bool {
                    if matches!(ev.key, Key::Enter) {
                        s.m3.bots_rename_active = true;
                        s.m3.bots_selected_id = Some(start_id_key.clone());
                        s.m3.bots_creating = false;
                        s.m3.bots_rename_edit.replace_text(start_name_key.clone());
                        tx.instant();
                        true
                    } else {
                        false
                    }
                },
            )
            .child(
                text(display_name.clone())
                    .font(lg_medium(t))
                    .color(t.foreground)
                    .truncate()
                    .max_w(448.0),
            )
    };

    let status_text = if has_runtime_error {
        match provider.as_str() {
            "feishu" => l(s, "飞书连接失败", "Feishu connection failed"),
            "lark" => l(s, "Lark 连接失败", "Lark connection failed"),
            _ => l(s, "机器人连接失败", "Bot connection failed"),
        }
    } else if is_bound {
        runtime_text(s, runtime, enabled)
    } else {
        l(s, "未绑定", "Not bound")
    };

    let mut identity = row().key("bots-identity").items_center().gap(8.0).child(
        if is_bound || has_runtime_error {
            el().key("bots-identity-dot")
                .size(6.0, 6.0)
                .radius(3.0)
                .fill(runtime_dot_color(runtime, enabled, t))
        } else {
            el().key("bots-identity-clock").shrink_by(0.0).child(
                rune::icon(&ICON_CLOCK_3, 12.0)
                    .color(t.foreground_subtle)
                    .a11y_hidden(),
            )
        },
    );
    identity = identity.child(
        text(status_text)
            .font(ty.base)
            .color(t.foreground_subtle)
            .wrap()
            .grow(1.0)
            .min_w(0.0),
    );

    let toggle_id = bot_id.clone();
    let toggle = switch_btn(
        "bots-enabled-switch",
        enabled,
        false,
        move |s: &mut AppState, tx: &mut Tx| {
            patch_bot(s, &toggle_id, json!({ "enabled": !enabled }));
            tx.instant();
        },
        t,
    );

    row()
        .key(format!("bots-summary-{bot_id}"))
        .w_full()
        .min_w(0.0)
        .items_center()
        .gap(12.0)
        .px(8.0)
        .pb(8.0)
        .child(provider_icon(&provider, 48.0, t.foreground_subtle))
        .child(
            col()
                .key("bots-summary-main")
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(name_control)
                .child(identity),
        )
        .child(toggle)
}

fn delivery_panel(
    s: &AppState,
    bot_id: &str,
    delivery_error: &str,
    retry_id: &str,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let mut alert = col()
        .key("bots-delivery-alert")
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .role("alert")
        .child(
            text(l(s, "机器人回复发送失败", "Bot reply delivery failed"))
                .font(ty.base_medium)
                .color(t.destructive),
        )
        .child(
            text(l(
                s,
                "消息未能送达，请提供以下错误详情以便排查。下一次发送成功后，此提示会自动清除。",
                "The message could not be delivered. Share the details below for troubleshooting. This notice clears after the next successful send.",
            ))
            .font(ty.base)
            .color(t.foreground_subtle)
            .wrap()
            .w_full()
            .min_w(0.0),
        )
        .child(
            text(delivery_error.to_string())
                .font(ty.base)
                .color(t.foreground_subtle)
                .wrap_anywhere()
                .w_full()
                .min_w(0.0),
        );
    if !retry_id.trim().is_empty() {
        let sending = s.m3.bots_retrying_delivery.contains(retry_id);
        let retry_label = if sending {
            l(s, "加载中...", "Loading...")
        } else {
            l(s, "重新发送回复", "Resend reply")
        };
        let retry_bot = bot_id.to_string();
        let retry_delivery = retry_id.to_string();
        let retry_btn = btn(
            "bots-delivery-retry",
            &retry_label,
            None,
            BtnKind::Outline,
            BtnSize::Sm,
            false,
            sending,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                retry_private_delivery(s, &retry_bot, &retry_delivery);
                tx.instant();
            },
            t,
            k,
        );
        alert = alert.child(
            col().key("bots-delivery-retry-wrap")
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .child(
                    text(l(
                        s,
                        "将以文本重新发送完整回复，可能重复已收到的内容。",
                        "Resends the full reply as text. Content already received may be duplicated.",
                    ))
                    .font(ty.base)
                    .color(t.foreground_subtle)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
                )
                .child(retry_btn),
        );
    }
    detail_panel("bots-delivery-panel", alert, t)
}

fn feishu_qr_panel(
    s: &AppState,
    qr: &crate::m3_state::BotQrState,
    provider: &str,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let is_lark = provider == "lark" || qr.provider == "lark" || qr.domain == "lark";
    let hint = if is_lark {
        l(
            s,
            "用 Lark 扫码并确认创建应用。",
            "Scan with Lark and confirm app creation.",
        )
    } else {
        l(
            s,
            "用飞书扫码并确认创建应用。",
            "Scan with Feishu and confirm app creation.",
        )
    };
    let mut right = col()
        .key("bots-feishu-qr-copy")
        .min_w(if is_narrow() { 0.0 } else { 208.0 })
        .grow(1.0)
        .gap(12.0)
        .child(
            text(hint)
                .font(ty.base)
                .color(t.foreground_subtle)
                .wrap()
                .w_full()
                .min_w(0.0),
        );
    if !qr.user_code.trim().is_empty() {
        right = right.child(
            row()
                .key("bots-feishu-user-code")
                .w_full()
                .min_w(0.0)
                .radius(6.0)
                .fill(t.surface)
                .px(8.0)
                .py(4.0)
                .child(
                    text(qr.user_code.clone())
                        .font(mono_base(t))
                        .color(t.foreground)
                        .wrap_anywhere(),
                ),
        );
    }
    if qr.status == "pending" {
        right = right.child(
            row()
                .key("bots-feishu-qr-loading")
                .items_center()
                .gap(4.0)
                .child(
                    Loader::new()
                        .size(12.0)
                        .color(t.foreground_subtle)
                        .period(1.0)
                        .essential(true)
                        .build(k),
                )
                .child(
                    text(l(s, "加载中...", "Loading..."))
                        .font(ty.base)
                        .color(t.foreground_subtle),
                ),
        );
    } else {
        let status_text =
            qr_meta_message(&qr.error, &qr.status).or_else(|| match qr.status.as_str() {
                "access_denied" => Some(l(s, "注册已被拒绝。", "Registration was denied.")),
                "expired" => Some(l(
                    s,
                    "二维码已过期，请重新开始。",
                    "The QR code expired. Start again.",
                )),
                "error" => Some(l(s, "注册失败。", "Registration failed.")),
                _ => None,
            });
        if let Some(status_text) = status_text {
            right = right.child(
                text(status_text)
                    .key("bots-feishu-qr-status")
                    .font(ty.base)
                    .color(t.foreground_subtle)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            );
        }
    }
    let mut row_el = row()
        .key("bots-feishu-qr-row")
        .w_full()
        .min_w(0.0)
        .flex_wrap()
        .items_start()
        .justify_center()
        .gap(16.0);
    if !qr.qr_url.trim().is_empty() {
        row_el = row_el.child(qr_image_frame(
            "bots-feishu-qr-image",
            &qr.qr_url,
            &l(s, "飞书应用注册二维码", "Feishu app registration QR code"),
            t,
        ));
    }
    row_el = row_el.child(right);
    detail_panel("bots-feishu-qr-panel", row_el, t)
}

fn weixin_qr_panel(s: &AppState, qr: &crate::m3_state::BotQrState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let mut right = col()
        .key("bots-weixin-qr-copy")
        .min_w(if is_narrow() { 0.0 } else { 208.0 })
        .grow(1.0)
        .gap(12.0)
        .child(
            text(l(
                s,
                "用微信扫码并确认登录。",
                "Scan with Weixin and confirm login.",
            ))
            .font(ty.base)
            .color(t.foreground_subtle)
            .wrap()
            .w_full()
            .min_w(0.0),
        );
    let busy = matches!(qr.status.as_str(), "pending" | "scanned");
    if busy {
        let label = if qr.status == "scanned" {
            l(
                s,
                "已扫码，等待手机确认",
                "Scanned, waiting for confirmation",
            )
        } else {
            l(s, "等待扫码", "Waiting for scan")
        };
        right = right.child(
            row()
                .key("bots-weixin-qr-loading")
                .items_center()
                .gap(4.0)
                .child(
                    Loader::new()
                        .size(12.0)
                        .color(t.foreground_subtle)
                        .period(1.0)
                        .essential(true)
                        .build(k),
                )
                .child(text(label).font(ty.base).color(t.foreground_subtle)),
        );
    } else {
        let status_text =
            qr_meta_message(&qr.error, &qr.status).or_else(|| match qr.status.as_str() {
                "expired" => Some(l(
                    s,
                    "二维码已过期，请重新开始。",
                    "The QR code expired. Start again.",
                )),
                "error" => Some(l(s, "登录失败。", "Login failed.")),
                "success" => Some(l(s, "登录成功", "Login succeeded")),
                _ => None,
            });
        if let Some(status_text) = status_text {
            right = right.child(
                text(status_text)
                    .key("bots-weixin-qr-status")
                    .font(ty.base)
                    .color(t.foreground_subtle)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            );
        }
    }
    let mut row_el = row()
        .key("bots-weixin-qr-row")
        .w_full()
        .min_w(0.0)
        .flex_wrap()
        .items_start()
        .justify_center()
        .gap(16.0);
    if !qr.qr_url.trim().is_empty() {
        row_el = row_el.child(qr_image_frame(
            "bots-weixin-qr-image",
            &qr.qr_url,
            &l(s, "微信登录二维码", "Weixin login QR code"),
            t,
        ));
    }
    row_el = row_el.child(right);
    detail_panel("bots-weixin-qr-panel", row_el, t)
}

fn bind_code_panel(
    s: &AppState,
    bot_id: &str,
    bind: &crate::m3_state::BotBindCode,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let now = now_ms();
    let remaining = bind.expires_at_ms.saturating_sub(now);
    let expired = remaining == 0;
    let seconds = remaining.saturating_add(999) / 1000;
    let progress = (remaining.min(BIND_CODE_TTL_MS) as f32 / BIND_CODE_TTL_MS as f32 * 100.0)
        .clamp(0.0, 100.0);
    let code = bind.code.clone();
    let command = format!("/bind {code}");
    let refresh_id = bot_id.to_string();
    let refresh = btn(
        "bots-bind-refresh",
        &l(s, "刷新绑定码", "Refresh code"),
        Some(&ICON_QR_CODE),
        BtnKind::Ghost,
        BtnSize::Sm,
        false,
        false,
        false,
        move |s: &mut AppState, tx: &mut Tx| {
            s.bots_create_bind_code(&refresh_id);
            tx.instant();
        },
        t,
        k,
    );
    let copy_code = code.clone();
    let copy = btn(
        "bots-bind-copy",
        &l(s, "复制绑定命令", "Copy bind command"),
        Some(&icons::COPY),
        BtnKind::Ghost,
        BtnSize::Sm,
        false,
        expired,
        false,
        move |s: &mut AppState, tx: &mut Tx| {
            copy_bind_command(s, tx, &copy_code, expired);
            tx.instant();
        },
        t,
        k,
    );
    let header = row()
        .key("bots-bind-header")
        .w_full()
        .min_w(0.0)
        .items_center()
        .justify_between()
        .gap(8.0)
        .child(
            col()
                .key("bots-bind-heading")
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(
                    text(l(s, "绑定命令", "Bind command"))
                        .font(ty.base_medium)
                        .color(t.foreground),
                )
                .child(
                    text(l(
                        s,
                        "复制下面的绑定命令，并发送给机器人私聊。",
                        "Copy the bind command below, then send it to the bot in a private chat.",
                    ))
                    .font(base_relaxed(t))
                    .color(t.foreground_subtle)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
                ),
        )
        .child(refresh);
    let command_box = row()
        .key("bots-bind-command-box")
        .w_full()
        .min_w(0.0)
        .items_center()
        .gap(8.0)
        .mt(12.0)
        .radius(6.0)
        .fill(t.surface)
        .px(8.0)
        .py(6.0)
        .child(
            text(command)
                .key(format!("bots-bind-command-{code}"))
                .font(mono_base(t))
                .color(if expired {
                    t.foreground_subtle
                } else {
                    t.foreground
                })
                .wrap_anywhere()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(copy);
    let steps = [
        "复制绑定命令",
        "打开机器人私聊",
        "粘贴并发送，完成当前工作区绑定",
    ];
    let steps_en = [
        "Copy the bind command",
        "Open the private chat with the bot",
        "Paste and send it to bind the current workspace",
    ];
    let mut steps_col = col()
        .key("bots-bind-steps")
        .w_full()
        .gap(4.0)
        .mt(8.0)
        .pl(16.0);
    for (index, (zh, en)) in steps.iter().zip(steps_en.iter()).enumerate() {
        steps_col = steps_col.child(
            row()
                .key(format!("bots-bind-step-{}", index + 1))
                .w_full()
                .min_w(0.0)
                .items_start()
                .gap(4.0)
                .child(
                    text(format!("{}.", index + 1))
                        .font(ty.base)
                        .color(t.foreground_subtle)
                        .shrink_by(0.0),
                )
                .child(
                    text(l(s, *zh, *en))
                        .font(ty.base)
                        .color(t.foreground_subtle)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    }
    let countdown_text = if expired {
        l(
            s,
            "绑定码已过期，请重新生成。",
            "Bind code expired. Generate a new code.",
        )
    } else {
        replace_token(
            &l(s, "绑定码将在 {time} 后失效", "Bind code expires in {time}"),
            "time",
            &format!("{seconds}s"),
        )
    };
    let countdown = row()
        .key("bots-bind-countdown")
        .w_full()
        .items_center()
        .gap(8.0)
        .mt(8.0)
        .child(
            rune::icon(&ICON_CLOCK_3, 12.0)
                .color(t.foreground_subtle)
                .a11y_hidden(),
        )
        .child(
            text(countdown_text)
                .font(ty.base)
                .color(t.foreground_subtle),
        );
    let progress_color = if expired {
        t.border
    } else if progress <= 10.0 {
        t.destructive
    } else if remaining <= 10_000 {
        t.warning
    } else {
        t.primary
    };
    let progress_track = row()
        .key("bots-bind-progress-track")
        .w_full()
        .h(4.0)
        .mt(8.0)
        .radius(2.0)
        .fill(t.surface)
        .clip_rounded(2.0)
        .child(
            el().key(format!("bots-bind-progress-{code}"))
                .h_full()
                .w_frac(progress / 100.0)
                .radius(2.0)
                .fill(progress_color),
        );
    detail_panel(
        "bots-bind-panel",
        col()
            .key("bots-bind-panel-inner")
            .w_full()
            .min_w(0.0)
            .child(header)
            .child(command_box)
            .child(steps_col)
            .child(countdown)
            .child(progress_track),
        t,
    )
}

fn provider_settings_card(
    s: &AppState,
    data: &Value,
    bot: &Value,
    runtime: Option<&Value>,
    t: &ZCodeTokens,
    k: &Kit,
) -> Option<El> {
    let ty = t.typography();
    let provider = field_str(bot, "provider").to_string();
    if provider == "webhook" {
        return None;
    }
    let bot_id = field_str(bot, "id").to_string();
    let enabled = field_bool(bot, "enabled", true);
    let has_secret = bot_has_secret(bot);
    let feishu_like = is_feishu_like(&provider);
    let is_weixin = provider == "weixin";
    let is_connected = if is_weixin {
        has_secret
    } else {
        !field_str(bot, "providerUserId").trim().is_empty()
    };
    let runtime_status = runtime.map(|rt| field_str(rt, "status")).unwrap_or("");
    let has_runtime_error = runtime_status == "error";
    let weixin_activated = !is_weixin || bot_state_weixin_activated(data, &bot_id);
    let active_qr =
        s.m3.bots_qr
            .as_ref()
            .filter(|qr| qr.bot_id == bot_id && qr.status != "starting");
    let qr_starting =
        s.m3.bots_qr
            .as_ref()
            .is_some_and(|qr| qr.bot_id == bot_id && qr.status == "starting");
    let bind_code =
        s.m3.bots_bind_code
            .as_ref()
            .filter(|bind| bind.bot_id == bot_id && !bind.code.trim().is_empty());
    let show_bind_code = bind_code.is_some();

    let description = if feishu_like && has_runtime_error {
        if is_connected {
            l(
                s,
                "机器人已绑定，但当前长连接中断。",
                "The bot is bound, but its persistent connection is interrupted.",
            )
        } else {
            l(
                s,
                "应用凭据已保存，但长连接失败。",
                "App credentials are saved, but the persistent connection failed.",
            )
        }
    } else {
        bot_token_description(s, &provider)
    };

    let control = if is_connected {
        let button_id = bot_id.clone();
        row()
            .key("bots-provider-connected")
            .w_full()
            .min_w(0.0)
            .items_center()
            .justify_end()
            .gap(12.0)
            .child(
                row()
                    .key("bots-connected-state")
                    .items_center()
                    .gap(6.0)
                    .child(
                        el().key("bots-connected-dot")
                            .size(8.0, 8.0)
                            .radius(4.0)
                            .shrink_by(0.0)
                            .fill(if has_runtime_error {
                                t.destructive
                            } else {
                                t.success
                            }),
                    )
                    .child(
                        text(if has_runtime_error {
                            l(s, "连接中断", "Disconnected")
                        } else {
                            l(s, "已连通", "Connected")
                        })
                        .font(ty.base)
                        .color(t.foreground_subtle)
                        .nowrap(),
                    ),
            )
            .child(btn(
                "bots-unbind-btn",
                &l(s, "解绑", "Unbind"),
                Some(&ICON_UNLINK),
                BtnKind::Outline,
                BtnSize::Lg,
                false,
                false,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    if is_weixin {
                        remove_secret(s, &button_id);
                    } else {
                        unbind_bot(s, &button_id);
                    }
                    tx.instant();
                },
                t,
                k,
            ))
    } else if provider == "telegram" && !has_secret {
        btn(
            "bots-open-botfather",
            &l(s, "打开 BotFather", "Open BotFather"),
            Some(&icons::EXTERNAL_LINK),
            BtnKind::Outline,
            BtnSize::Lg,
            false,
            false,
            false,
            |_s: &mut AppState, tx: &mut Tx| {
                let _ = tx.open_url(TELEGRAM_BOTFATHER_URL);
            },
            t,
            k,
        )
    } else if (feishu_like && !has_secret) || (is_weixin && !has_secret) {
        let scan_id = bot_id.clone();
        let scan_provider = provider.clone();
        let label = l(s, "扫码", "Scan QR code");
        btn(
            "bots-scan-qr",
            &label,
            Some(&ICON_QR_CODE),
            BtnKind::Outline,
            BtnSize::Lg,
            false,
            qr_starting,
            qr_starting,
            move |s: &mut AppState, tx: &mut Tx| {
                s.bots_begin_qr(&scan_id, &scan_provider);
                tx.instant();
            },
            t,
            k,
        )
    } else {
        let mut actions = row()
            .key("bots-provider-actions")
            .w_full()
            .min_w(0.0)
            .items_center()
            .justify_end()
            .gap(8.0)
            .flex_wrap();
        if !show_bind_code && !has_runtime_error {
            let bind_id = bot_id.clone();
            actions = actions.child(btn(
                "bots-bind-btn",
                &l(s, "绑定", "Bind"),
                None,
                BtnKind::Outline,
                BtnSize::Lg,
                false,
                false,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.bots_create_bind_code(&bind_id);
                    tx.instant();
                },
                t,
                k,
            ));
        }
        let remove_id = bot_id.clone();
        actions = actions.child(btn(
            "bots-remove-secret-btn",
            &l(s, "移除密钥", "Remove secret"),
            None,
            BtnKind::Outline,
            BtnSize::Lg,
            false,
            false,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                remove_secret(s, &remove_id);
                tx.instant();
            },
            t,
            k,
        ));
        actions
    };

    // Detail priority chain: feishu runtime error > bind code > QR registration.
    let normal_detail = if feishu_like && has_runtime_error {
        let message = runtime.map(|rt| field_str(rt, "message")).unwrap_or("");
        let error_code = extract_error_code(message);
        let is_lark = provider == "lark";
        let title = if is_connected {
            if is_lark {
                l(s, "Lark 连接已中断", "Lark connection interrupted")
            } else {
                l(s, "飞书连接已中断", "Feishu connection interrupted")
            }
        } else if is_lark {
            l(s, "无法连接 Lark", "Unable to connect to Lark")
        } else {
            l(s, "无法连接飞书", "Unable to connect to Feishu")
        };
        let explanation = if is_connected {
            if is_lark {
                l(
                    s,
                    "长连接数可能已达上限或 Lark 服务繁忙。请稍后重试；若持续失败，可绑定新的机器人。",
                    "The long-connection limit may have been reached, or Lark may be busy. Try again later; if the problem persists, bind a new bot.",
                )
            } else {
                l(
                    s,
                    "长连接数可能已达上限或飞书服务繁忙。请稍后重试；若持续失败，可绑定新的机器人。",
                    "The long-connection limit may have been reached, or Feishu may be busy. Try again later; if the problem persists, bind a new bot.",
                )
            }
        } else {
            l(
                s,
                "机器人当前无法接收消息，因此暂时不能完成绑定。",
                "The bot cannot receive messages, so binding is temporarily unavailable.",
            )
        };
        let mut body = col()
            .key("bots-runtime-error-body")
            .grow(1.0)
            .min_w(0.0)
            .gap(0.0)
            .child(
                text(title)
                    .key("bots-runtime-error-title")
                    .font(ty.base_medium)
                    .color(t.foreground),
            )
            .child(
                text(explanation)
                    .key("bots-runtime-error-text")
                    .font(ty.base)
                    .color(t.foreground_subtle)
                    .wrap()
                    .w_full()
                    .min_w(0.0)
                    .mt(4.0),
            );
        let mut dl = col()
            .key("bots-runtime-error-dl")
            .w_full()
            .min_w(0.0)
            .gap(4.0)
            .mt(12.0);
        if let Some(code) = error_code {
            dl = dl.child(
                row()
                    .key("bots-runtime-error-code-row")
                    .w_full()
                    .min_w(0.0)
                    .items_start()
                    .gap(12.0)
                    .child(
                        text(l(s, "错误码", "Error code"))
                            .font(ty.base)
                            .color(t.foreground_subtle)
                            .shrink_by(0.0),
                    )
                    .child(
                        text(code)
                            .font(ty.mono)
                            .color(t.foreground)
                            .wrap_anywhere()
                            .grow(1.0)
                            .min_w(0.0),
                    ),
            );
        }
        let msg = if message.trim().is_empty() {
            l(s, "未知连接错误", "Unknown connection error")
        } else {
            message.to_string()
        };
        dl = dl.child(
            row()
                .key("bots-runtime-error-detail-row")
                .w_full()
                .min_w(0.0)
                .items_start()
                .gap(12.0)
                .child(
                    text(l(s, "详情", "Details"))
                        .font(ty.base)
                        .color(t.foreground_subtle)
                        .shrink_by(0.0),
                )
                .child(
                    text(msg)
                        .font(ty.base)
                        .color(t.foreground)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
        body = body.child(dl);
        Some(detail_panel(
            "bots-runtime-error-panel",
            row()
                .key("bots-runtime-error-row")
                .w_full()
                .min_w(0.0)
                .items_start()
                .gap(8.0)
                .child(
                    el().key("bots-runtime-error-icon")
                        .mt(2.0)
                        .shrink_by(0.0)
                        .child(icons::icon_el(&icons::CIRCLE_ALERT, 16.0, t.destructive)),
                )
                .child(body),
            t,
        ))
    } else if let Some(bind) = bind_code {
        Some(bind_code_panel(s, &bot_id, bind, t, k))
    } else if let Some(qr) = active_qr {
        if feishu_like {
            Some(feishu_qr_panel(s, qr, &provider, t, k))
        } else if is_weixin {
            Some(weixin_qr_panel(s, qr, t, k))
        } else {
            None
        }
    } else if is_weixin && is_connected && !weixin_activated {
        Some(detail_panel(
            "bots-weixin-activation-panel",
            text(l(
                s,
                "请在微信里向 Bot 发送任意消息；首次消息会收到欢迎和帮助。",
                "Send any message to the bot in Weixin; the first message will receive a welcome and command guide.",
            ))
            .font(base_relaxed(t))
            .color(t.foreground_subtle)
            .wrap()
            .w_full()
            .min_w(0.0),
            t,
        ))
    } else {
        None
    };

    let mut panels: Vec<El> = Vec::new();
    if enabled {
        if let Some(rt) = runtime {
            let delivery_error = field_str(rt, "deliveryError");
            if !delivery_error.trim().is_empty() {
                let retry_id = field_str(rt, "deliveryRetryId");
                panels.push(delivery_panel(s, &bot_id, delivery_error, retry_id, t, k));
            }
        }
    }
    if let Some(detail) = normal_detail {
        panels.push(detail);
    }
    if feishu_like {
        let app_id = field_str(bot, "feishuAppId").trim();
        if !app_id.is_empty() {
            panels.push(detail_panel(
                "bots-feishu-appid-panel",
                row()
                    .key("bots-feishu-appid-row")
                    .w_full()
                    .min_w(0.0)
                    .items_center()
                    .gap(8.0)
                    .child(
                        text(l(s, "飞书 App ID", "Feishu App ID"))
                            .font(ty.base)
                            .color(t.foreground_subtle)
                            .shrink_by(0.0),
                    )
                    .child(
                        text(app_id.to_string())
                            .font(ty.mono)
                            .color(t.foreground)
                            .truncate()
                            .grow(1.0)
                            .min_w(0.0),
                    ),
                t,
            ));
        }
    }
    let detail = if panels.is_empty() {
        None
    } else {
        let mut stack = col()
            .key("bots-provider-detail-stack")
            .w_full()
            .min_w(0.0)
            .gap(12.0);
        for panel in panels {
            stack = stack.child(panel);
        }
        Some(stack)
    };

    // Telegram BotFather QR + token input panel lives in the detail slot.
    let telegram_panel = if provider == "telegram" && !has_secret {
        let token_empty = s.m3.bots_token_edit.text.trim().is_empty();
        let saving = s.m3_is_loading("bots.mutate");
        let input = TextInput::new(&s.m3.bots_token_edit)
            .plain()
            .secure()
            .disabled(saving)
            .width(None)
            .placeholder(l(s, "关联机器人", "Link bot"))
            .label(l(s, "关联机器人", "Link bot"))
            .text_style(ty.base)
            .on_edit(|s: &mut AppState| &mut s.m3.bots_token_edit)
            .build(k)
            .key("bots-telegram-token-input");
        let save_id = bot_id.clone();
        let save = btn(
            "bots-telegram-save",
            &l(s, "保存", "Save"),
            Some(&ICON_KEY_ROUND),
            BtnKind::Outline,
            BtnSize::Lg,
            false,
            token_empty || saving,
            saving,
            move |s: &mut AppState, tx: &mut Tx| {
                save_telegram_token(s, &save_id);
                tx.instant();
            },
            t,
            k,
        );
        Some(detail_panel(
            "bots-telegram-botfather-panel",
            row()
                .key("bots-telegram-botfather-row")
                .w_full()
                .min_w(0.0)
                .flex_wrap()
                .items_start()
                .justify_center()
                .gap(16.0)
                .child(qr_image_frame(
                    "bots-telegram-botfather-qr",
                    TELEGRAM_BOTFATHER_URL,
                    &l(s, "Telegram BotFather 二维码", "Telegram BotFather QR code"),
                    t,
                ))
                .child(
                    col()
                        .key("bots-telegram-botfather-copy")
                        .min_w(if is_narrow() { 0.0 } else { 208.0 })
                        .grow(1.0)
                        .gap(12.0)
                        .child(
                            text(l(
                                s,
                                "扫码打开 BotFather，创建机器人并粘贴 token。",
                                "Scan to open BotFather, create a bot, and paste the token.",
                            ))
                            .font(ty.base)
                            .color(t.foreground_subtle)
                            .wrap()
                            .w_full()
                            .min_w(0.0),
                        )
                        .child(
                            row()
                                .key("bots-telegram-handle")
                                .w_full()
                                .min_w(0.0)
                                .radius(6.0)
                                .fill(t.surface)
                                .px(8.0)
                                .py(4.0)
                                .child(text("@BotFather").font(mono_base(t)).color(t.foreground)),
                        )
                        .child(
                            row()
                                .key("bots-telegram-token-row")
                                .w_full()
                                .min_w(0.0)
                                .items_center()
                                .gap(8.0)
                                .child(
                                    text_input_shell("bots-telegram-token-field", input, saving, t)
                                        .grow(1.0)
                                        .min_w(0.0),
                                )
                                .child(save),
                        ),
                ),
            t,
        ))
    } else {
        None
    };

    let detail = match (telegram_panel, detail) {
        (None, None) => None,
        (None, Some(detail)) => Some(detail),
        (Some(telegram), None) => Some(telegram),
        (Some(telegram), Some(detail)) => Some(
            col()
                .key("bots-provider-detail-all")
                .w_full()
                .min_w(0.0)
                .gap(12.0)
                .child(detail)
                .child(telegram),
        ),
    };

    Some(group_card("bots-provider-card", t).child(setting_row(
        "bots-provider-row",
        true,
        &l(s, "关联机器人", "Link bot"),
        &description,
        control,
        detail,
        t,
    )))
}

fn select_trigger(
    key: &str,
    label: &str,
    open: bool,
    disabled: bool,
    on_toggle: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let trigger = row()
        .key(key.to_string())
        .w_full()
        .h(32.0)
        .px(10.0)
        .gap(6.0)
        .items_center()
        .justify_between()
        .shrink_by(0.0)
        .radius(8.0)
        .border(1.0, t.input_border)
        .fill(if open {
            t.input.alpha(0.5)
        } else {
            Color::TRANSPARENT
        })
        .role("combobox")
        .label(label.to_string())
        .disabled(disabled)
        .cursor(if disabled {
            Cursor::NotAllowed
        } else {
            Cursor::Pointer
        })
        .opacity(if disabled { 0.5 } else { 1.0 })
        .focusable(!disabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .transition(rune::Transition::none())
        .child(
            text(label.to_string())
                .font(ty.base)
                .color(t.foreground)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            rune::icon(&icons::CHEVRON_DOWN, 14.0)
                .color(t.foreground_subtle)
                .a11y_hidden(),
        );
    if disabled {
        trigger
    } else {
        trigger
            .hover_fill(t.input.alpha(0.5))
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                on_toggle(s, tx);
                tx.instant();
            })
    }
}

fn select_menu(
    key: &str,
    options: Vec<(String, String, bool)>,
    on_choose: impl Fn(&mut AppState, String, &mut Tx) + Clone + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let mut menu = col()
        .key(key.to_string())
        .w_full()
        .min_w(0.0)
        .gap(2.0)
        .radius(8.0)
        .border(1.0, t.popover_border)
        .fill(t.popover)
        .padding(4.0)
        .shadow(4.0, 12.0, Color::BLACK.alpha(0.20))
        .on_escape(|_s: &mut AppState, tx: &mut Tx| {
            close_select();
            tx.instant();
        });
    for (value, label, selected) in options {
        let choose_value = value.clone();
        let choose = on_choose.clone();
        menu = menu.child(
            row()
                .key(format!("{key}-option-{value}"))
                .w_full()
                .min_w(0.0)
                .h(28.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .radius(6.0)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("option")
                .checked(selected)
                .label(label.clone())
                .hover_fill(t.hover)
                .transition(rune::Transition::none())
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    choose(s, choose_value.clone(), tx);
                    close_select();
                    tx.instant();
                })
                .child(
                    el().key(format!("{key}-option-check-{value}"))
                        .w(14.0)
                        .shrink_by(0.0)
                        .items_center()
                        .child(if selected {
                            icons::icon_el(&icons::CHECK, 14.0, t.foreground).key("check")
                        } else {
                            el().key(format!("{key}-option-blank-{value}"))
                                .size(14.0, 14.0)
                        }),
                )
                .child(
                    text(label)
                        .font(if selected { ty.base_medium } else { ty.base })
                        .color(t.foreground)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    }
    menu
}

fn reply_workspace_card(s: &AppState, data: &Value, bot: &Value, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let bot_id = field_str(bot, "id").to_string();
    let provider = field_str(bot, "provider").to_string();
    let reply_mode = field_str(bot, "replyMode");
    let selected_reply = effective_reply_option(&provider, reply_mode);
    let reply_menu_key = format!("reply:{bot_id}");
    let reply_open = select_open(&reply_menu_key);
    let trigger_label = l(s, selected_reply.zh_label, selected_reply.en_label);
    let toggle_key = reply_menu_key.clone();
    let trigger = select_trigger(
        "bots-reply-trigger",
        &trigger_label,
        reply_open,
        false,
        move |_s: &mut AppState, _tx: &mut Tx| {
            toggle_select(&toggle_key);
        },
        t,
    );
    let mut reply_control = col()
        .key("bots-reply-select")
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(trigger);
    if reply_open {
        let options: Vec<(String, String, bool)> = reply_options(&provider)
            .iter()
            .map(|option| {
                (
                    option.id.to_string(),
                    l(s, option.zh_label, option.en_label),
                    option.id == selected_reply.id,
                )
            })
            .collect();
        let patch_id = bot_id.clone();
        reply_control = reply_control.child(select_menu(
            "bots-reply-menu",
            options,
            move |s: &mut AppState, value: String, tx: &mut Tx| {
                patch_bot(s, &patch_id, json!({ "replyMode": value }));
                tx.instant();
            },
            t,
        ));
    }

    let allowed_raw = bot_allowed_workspaces(bot);
    let all_allowed = all_workspaces_allowed(&allowed_raw);
    let refs = workspace_refs_for(data);
    let canonical_allowed = canonical_allowed_ids(&allowed_raw, &refs);
    let allowed_count = if all_allowed {
        refs.len()
    } else {
        refs.iter()
            .filter(|item| canonical_allowed.iter().any(|id| id == &item.id))
            .count()
    };
    let workspace_desc = if all_allowed {
        l(
            s,
            "这个机器人可以使用所有已配置的项目。",
            "This bot can use any configured project.",
        )
    } else {
        replace_token(
            &l(
                s,
                "这个机器人可以使用 {count} 个指定项目。",
                "This bot can use {count} selected projects.",
            ),
            "count",
            &allowed_count.to_string(),
        )
    };
    let workspace_menu_key = format!("workspace:{bot_id}");
    let workspace_open = select_open(&workspace_menu_key);
    let select_disabled = refs.is_empty();
    let mode_label = if all_allowed {
        l(s, "所有项目", "All projects")
    } else {
        l(s, "指定项目", "Selected projects")
    };
    let toggle_workspace_key = workspace_menu_key.clone();
    let trigger = select_trigger(
        "bots-project-access-trigger",
        &mode_label,
        workspace_open,
        select_disabled,
        move |_s: &mut AppState, _tx: &mut Tx| {
            toggle_select(&toggle_workspace_key);
        },
        t,
    );
    let mut workspace_control = col()
        .key("bots-workspace-select-wrap")
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(trigger);
    if workspace_open && !select_disabled {
        let options = vec![
            (
                "all".to_string(),
                l(s, "所有项目", "All projects"),
                all_allowed,
            ),
            (
                "selected".to_string(),
                l(s, "指定项目", "Selected projects"),
                !all_allowed,
            ),
        ];
        let patch_id = bot_id.clone();
        workspace_control = workspace_control.child(select_menu(
            "bots-workspace-menu",
            options,
            move |s: &mut AppState, value: String, tx: &mut Tx| {
                set_workspace_mode(s, &patch_id, &value);
                tx.instant();
            },
            t,
        ));
    }
    let workspace_detail = if all_allowed {
        None
    } else {
        let mut rows = col()
            .key("bots-workspace-list")
            .w_full()
            .min_w(0.0)
            .gap(4.0);
        for item in &refs {
            let checked = allowed_raw.iter().any(|entry| item.matches(entry))
                || canonical_allowed.iter().any(|id| id == &item.id);
            let toggle_bot = bot_id.clone();
            let toggle_workspace_id = item.id.clone();
            let mut checkbox = el()
                .key(format!("bots-workspace-check-{}", item.id))
                .size(16.0, 16.0)
                .shrink_by(0.0)
                .items_center()
                .justify_center()
                .radius(4.0)
                .border(1.0, if checked { t.primary } else { t.input_border })
                .fill(if checked { t.primary } else { t.input });
            checkbox = checkbox.child(if checked {
                icons::icon_el(&icons::CHECK, 14.0, t.primary_foreground).key("check")
            } else {
                el().key("blank").size(14.0, 14.0)
            });
            rows = rows.child(
                row()
                    .key(format!("bots-workspace-row-{}", item.id))
                    .w_full()
                    .min_w(0.0)
                    .items_center()
                    .gap(12.0)
                    .radius(6.0)
                    .px(8.0)
                    .py(8.0)
                    .role("checkbox")
                    .checked(checked)
                    .label(item.label.clone())
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .focus_ring(2.0, 1.0, t.border_focus)
                    .hover_fill(t.surface_hover)
                    .transition(rune::Transition::none())
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        toggle_workspace(s, &toggle_bot, &toggle_workspace_id, !checked);
                        tx.instant();
                    })
                    .child(
                        row()
                            .key(format!("bots-workspace-box-{}", item.id))
                            .size(24.0, 24.0)
                            .shrink_by(0.0)
                            .items_center()
                            .justify_center()
                            .child(checkbox),
                    )
                    .child(
                        col()
                            .key(format!("bots-workspace-copy-{}", item.id))
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(item.label.clone())
                                    .font(ty.base_medium)
                                    .color(t.foreground)
                                    .truncate()
                                    .w_full()
                                    .min_w(0.0),
                            )
                            .child(
                                text(item.path.clone())
                                    .font(mono_base(t))
                                    .color(t.foreground_subtlest)
                                    .truncate()
                                    .w_full()
                                    .min_w(0.0),
                            ),
                    ),
            );
        }
        Some(
            col()
                .key("bots-workspace-detail")
                .w_full()
                .min_w(0.0)
                .radius(8.0)
                .fill(t.background)
                .padding(4.0)
                .child(
                    col()
                        .key("bots-workspace-scroll")
                        .w_full()
                        .min_w(0.0)
                        .max_h(288.0)
                        .min_h(0.0)
                        .scroll(ScrollSpec::default())
                        .child(rows)
                        .scroll_bar(k),
                ),
        )
    };

    group_card("bots-settings-group", t)
        .child(setting_row(
            "bots-reply-row",
            true,
            &l(s, "机器人回复颗粒度", "Bot reply granularity"),
            &l(s, selected_reply.zh_desc, selected_reply.en_desc),
            reply_control,
            None,
            t,
        ))
        .child(setting_row(
            "bots-workspace-row",
            false,
            &l(s, "项目访问范围", "Project access"),
            &workspace_desc,
            workspace_control,
            workspace_detail,
            t,
        ))
}

struct BoundGroupRow {
    chat_id: String,
    name: String,
    enabled: bool,
    topic_count: usize,
}

fn bound_groups_for(data: &Value, bot: &Value) -> Vec<BoundGroupRow> {
    let bot_id = field_str(bot, "id");
    let owner_id = field_str(bot, "providerUserId").trim();
    if bot_id.is_empty() || owner_id.is_empty() {
        return Vec::new();
    }
    let states = bot_states_array(data);
    let mut rows = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for state in states {
        if field_str(state, "botId") != bot_id {
            continue;
        }
        let Some(group) = state.get("group").filter(|value| value.is_object()) else {
            continue;
        };
        if field_str(group, "ownerId") != owner_id {
            continue;
        }
        if !field_str(group, "threadId").trim().is_empty() {
            continue;
        }
        let chat_id = field_str(group, "chatId").trim();
        if chat_id.is_empty() || seen.iter().any(|id| id == chat_id) {
            continue;
        }
        let name = {
            let name = field_str(group, "name").trim();
            if name.is_empty() {
                chat_id.to_string()
            } else {
                name.to_string()
            }
        };
        let enabled = field_bool(group, "enabled", false);
        let mut threads: Vec<String> = Vec::new();
        for other in states {
            if field_str(other, "botId") != bot_id {
                continue;
            }
            let Some(other_group) = other.get("group").filter(|value| value.is_object()) else {
                continue;
            };
            if field_str(other_group, "ownerId") != owner_id
                || field_str(other_group, "chatId") != chat_id
            {
                continue;
            }
            let thread_id = field_str(other_group, "threadId").trim();
            if !thread_id.is_empty() && !threads.iter().any(|item| item == thread_id) {
                threads.push(thread_id.to_string());
            }
        }
        seen.push(chat_id.to_string());
        rows.push(BoundGroupRow {
            chat_id: chat_id.to_string(),
            name,
            enabled,
            topic_count: threads.len(),
        });
    }
    rows
}

fn bound_groups_card(s: &AppState, data: &Value, bot: &Value, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let bot_id = field_str(bot, "id").to_string();
    let bot_enabled = field_bool(bot, "enabled", true);
    let rows = bound_groups_for(data, bot);
    let title = l(s, "已绑定群聊", "Bound groups");
    let card = group_card("bots-groups-card", t)
        .role("region")
        .label(title.clone())
        .child(
            row()
                .key("bots-groups-header")
                .w_full()
                .px(16.0)
                .py(12.0)
                .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
                .child(text(title).font(ty.base_medium).color(t.foreground)),
        );
    let mut content = card;
    let mut body = if rows.is_empty() {
        col()
            .key("bots-groups-body")
            .w_full()
            .padding(16.0)
            .gap(0.0)
            .child(
                text(l(
                    s,
                    "暂无绑定群聊。在群中 @机器人发送 /enable 后，这里会显示。",
                    "No bound groups. Mention the bot with /enable in a group to add it here.",
                ))
                .font(base_relaxed(t))
                .color(t.foreground_subtle)
                .wrap()
                .w_full()
                .min_w(0.0),
            )
    } else {
        let mut list = col().key("bot-bound-groups").w_full().min_w(0.0);
        let any_saving = !s.m3.bots_saving_groups.is_empty();
        for (index, row_data) in rows.iter().enumerate() {
            let disabled = !bot_enabled || any_saving;
            let toggle_bot = bot_id.clone();
            let toggle_chat = row_data.chat_id.clone();
            let current_enabled = row_data.enabled;
            let count_template = if row_data.topic_count == 1 {
                l(s, "{count} 个话题", "{count} topic")
            } else {
                l(s, "{count} 个话题", "{count} topics")
            };
            let count_label =
                replace_token(&count_template, "count", &row_data.topic_count.to_string());
            let toggle = switch_btn(
                &format!("bots-group-switch-{}", row_data.chat_id),
                row_data.enabled,
                disabled,
                move |s: &mut AppState, tx: &mut Tx| {
                    set_group_enabled(s, &toggle_bot, &toggle_chat, !current_enabled);
                    tx.instant();
                },
                t,
            );
            let mut row_el = row()
                .key(format!("bots-group-row-{}", row_data.chat_id))
                .w_full()
                .min_w(0.0)
                .items_center()
                .gap(12.0)
                .px(16.0)
                .py(12.0)
                .child(
                    text(row_data.name.clone())
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0)
                        .help(row_data.name.clone()),
                )
                .child(
                    text(count_label)
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .nowrap(),
                )
                .child(toggle);
            if index > 0 {
                row_el = row_el.border_sides([0.5, 0.0, 0.0, 0.0], t.border);
            }
            list = list.child(row_el);
        }
        list
    };
    if !bot_enabled {
        body = body.child(
            row()
                .key("bots-groups-bot-off")
                .w_full()
                .min_w(0.0)
                .px(16.0)
                .py(12.0)
                .border_sides([0.5, 0.0, 0.0, 0.0], t.border)
                .child(
                    text(l(
                        s,
                        "机器人已关闭。开启机器人后可修改群开关。",
                        "The bot is off. Enable it to change group switches.",
                    ))
                    .font(base_relaxed(t))
                    .color(t.foreground_subtle)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
                ),
        );
    }
    if let Some(error) = s.m3_error("bots").filter(|msg| !msg.trim().is_empty()) {
        let _ = error;
        let message = if rows.is_empty() {
            l(
                s,
                "读取群聊失败，请刷新重试。",
                "Could not load groups. Refresh to retry.",
            )
        } else {
            l(
                s,
                "群开关未确认保存，请刷新后重试。",
                "The group change could not be confirmed. Refresh and retry.",
            )
        };
        let refresh = btn(
            "bots-groups-refresh",
            &l(s, "刷新", "Refresh"),
            None,
            BtnKind::Ghost,
            BtnSize::Sm,
            false,
            false,
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.m3_rpc("bots.list", json!({}));
                tx.instant();
            },
            t,
            k,
        );
        body = body.child(
            row()
                .key("bots-groups-error")
                .w_full()
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                .px(16.0)
                .py(12.0)
                .border_sides([0.5, 0.0, 0.0, 0.0], t.border)
                .role("alert")
                .child(
                    text(message)
                        .font(ty.sm)
                        .color(t.destructive)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(refresh),
        );
    }
    content = content.child(body);
    content
}

fn danger_card(s: &AppState, bot: &Value, t: &ZCodeTokens, k: &Kit) -> El {
    let bot_id = field_str(bot, "id").to_string();
    let fallback = l(s, "新机器人", "New bot");
    let display_name = display_bot_name(field_str(bot, "name"), &fallback);
    let label = l(s, "删除机器人", "Delete bot");
    let delete = btn(
        "bots-delete-btn",
        &label,
        Some(&icons::TRASH_2),
        BtnKind::Destructive,
        BtnSize::Lg,
        false,
        false,
        false,
        move |s: &mut AppState, tx: &mut Tx| {
            s.m3.bots_confirm_delete = Some((bot_id.clone(), display_name.clone()));
            tx.instant();
        },
        t,
        k,
    );
    group_card("bots-danger-card", t).child(setting_row(
        "bots-danger-row",
        true,
        &label,
        &l(s, "移除这个机器人。", "Remove this bot."),
        delete,
        None,
        t,
    ))
}

fn detail_stack(s: &AppState, data: &Value, bot: &Value, t: &ZCodeTokens, k: &Kit) -> El {
    let bot_id = field_str(bot, "id");
    let provider = field_str(bot, "provider").to_string();
    let runtime = runtime_for(data, bot_id);
    let mut stack = col()
        .key(format!("bots-detail-stack-{bot_id}"))
        .w_full()
        .min_w(0.0)
        .gap(16.0)
        .transition(rune::Transition::none())
        .instant_entrances()
        .child(summary_card(s, bot, runtime, t, k));
    if let Some(card) = provider_settings_card(s, data, bot, runtime, t, k) {
        stack = stack.child(card);
    }
    stack = stack.child(reply_workspace_card(s, data, bot, t, k));
    if is_feishu_like(&provider) {
        stack = stack.child(bound_groups_card(s, data, bot, t, k));
    }
    stack = stack.child(danger_card(s, bot, t, k));
    stack
}

fn storage_recovery_description(s: &AppState, issues: &[Value]) -> String {
    let mut kinds: Vec<String> = Vec::new();
    for issue in issues {
        let kind = issue_kind(issue);
        if !kind.is_empty() && !kinds.iter().any(|existing| existing == &kind) {
            kinds.push(kind);
        }
    }
    let mut parts: Vec<String> = Vec::new();
    for kind in kinds {
        match kind.as_str() {
            "config" => parts.push(l(
                s,
                "配置文件已损坏。恢复后需要重新添加已有机器人。",
                "The config file is damaged. Existing bots must be added again after recovery.",
            )),
            "state" => parts.push(l(
                s,
                "状态文件已损坏。机器人配置保留，但当前会话关联、群授权和消息游标会重置，需要重新建立会话或群授权。",
                "The state file is damaged. Bot configuration is kept, but current task associations, group authorizations and message cursors are reset. Start new sessions or authorize groups again.",
            )),
            _ => {}
        }
    }
    parts.push(l(
        s,
        "损坏文件会先备份到原文件同一目录。备份失败时不会重建。密钥和任务历史保留。",
        "Damaged files are backed up in their original directory first. Failed backups stop recovery. Credentials and task history are kept.",
    ));
    parts.join("\n\n")
}

/// BotsDialog body (wrapped by `settings::modal_frame`).
pub fn bots_dialog_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let Some(data) = s.m3_get("bots") else {
        let mut loading = col()
            .key("bots-dialog-body")
            .w_full()
            .h_full()
            .grow(1.0)
            .min_h(0.0)
            .padding(16.0)
            .gap(12.0)
            .transition(rune::Transition::none())
            .instant_entrances();
        if let Some(error) = s.m3_error("bots.list").filter(|msg| !msg.trim().is_empty()) {
            let template = l(s, "加载机器人失败：{error}", "Failed to load bots: {error}");
            loading = loading.child(error_banner(
                "bots-error-banner",
                &replace_token(&template, "error", error),
                t,
            ));
        }
        loading = loading.child(
            col()
                .key("bots-loading")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .items_center()
                .justify_center()
                .gap(12.0)
                .transition(rune::Transition::none())
                .instant_entrances()
                .child(
                    Loader::new()
                        .size(20.0)
                        .color(t.foreground_subtle)
                        .period(1.0)
                        .essential(true)
                        .build(k),
                )
                .child(
                    text(l(s, "加载中...", "Loading..."))
                        .font(t.typography().base)
                        .color(t.foreground_subtle),
                ),
        );
        return loading;
    };
    let root = bots_root(data);
    let bots = bots_array(data);
    let issues = storage_issues(data);
    let creating = s.m3.bots_creating;
    let narrow = is_narrow();
    let selected_id: Option<String> = if creating {
        None
    } else {
        s.m3.bots_selected_id
            .clone()
            .filter(|id| bots.iter().any(|bot| field_str(bot, "id") == id))
            .or_else(|| bots.first().map(|bot| field_str(bot, "id").to_string()))
    };
    let selected_bot: Option<&Value> = selected_id
        .as_deref()
        .and_then(|id| bots.iter().find(|bot| field_str(bot, "id") == id));

    let mut inner = col()
        .key("bots-dialog-inner")
        .w_full()
        .h_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(if narrow { 12.0 } else { 16.0 })
        .gap(12.0)
        .transition(rune::Transition::none())
        .instant_entrances();

    if !issues.is_empty() {
        inner = inner.child(storage_alert_row(s, issues, t, k));
    }
    if let Some(error) = s
        .m3_error("bots.mutate")
        .filter(|msg| !msg.trim().is_empty())
    {
        let template = l(s, "保存机器人失败：{error}", "Failed to save bot: {error}");
        inner = inner.child(error_banner(
            "bots-error-banner",
            &replace_token(&template, "error", error),
            t,
        ));
    } else if let Some(error) = s.m3_error("bots.list").filter(|msg| !msg.trim().is_empty()) {
        let template = l(s, "加载机器人失败：{error}", "Failed to load bots: {error}");
        inner = inner.child(error_banner(
            "bots-error-banner",
            &replace_token(&template, "error", error),
            t,
        ));
    }

    // Left aside: New bot button + scrollable bot list.
    let add = btn(
        "bots-add-button",
        &l(s, "新建机器人", "New bot"),
        Some(&icons::PLUS),
        BtnKind::Outline,
        BtnSize::Lg,
        true,
        false,
        false,
        |s: &mut AppState, tx: &mut Tx| {
            begin_add_bot(s);
            tx.instant();
        },
        t,
        k,
    );
    let mut list_col = col()
        .key("bots-list")
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .transition(rune::Transition::none())
        .instant_entrances();
    if bots.is_empty() {
        list_col = list_col.child(
            col()
                .key("bots-list-empty")
                .w_full()
                .min_w(0.0)
                .padding(16.0)
                .transition(rune::Transition::none())
                .child(
                    text(if creating {
                        l(
                            s,
                            "在右侧选择一个渠道来创建机器人。",
                            "Choose a channel on the right to create a bot.",
                        )
                    } else {
                        l(s, "还没有配置机器人。", "No bots configured.")
                    })
                    .font(base_relaxed(t))
                    .color(t.foreground_subtle)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
                ),
        );
    } else {
        for bot in bots {
            let bot_id = field_str(bot, "id");
            let selected = selected_id.as_deref() == Some(bot_id);
            let runtime = runtime_for(data, bot_id);
            list_col = list_col.child(bot_list_item(s, bot, runtime, selected, t));
        }
    }
    let list_scroll = col()
        .key("bots-list-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .transition(rune::Transition::none())
        .scroll(ScrollSpec::default())
        .child(list_col)
        .scroll_bar(k);
    let aside_base = col()
        .key("bots-aside")
        .shrink_by(0.0)
        .min_w(0.0)
        .gap(if narrow { 8.0 } else { 12.0 })
        .transition(rune::Transition::none())
        .instant_entrances()
        .child(add)
        .child(list_scroll);
    let aside = if narrow {
        aside_base.w_full().h(160.0).max_h(160.0)
    } else {
        aside_base.w(256.0).h_full().min_h(0.0)
    };

    // Right detail card.
    let detail_content = if creating {
        col()
            .key("bots-detail-creating")
            .w_full()
            .min_w(0.0)
            .transition(rune::Transition::none())
            .instant_entrances()
            .child(new_bot_grid(s, t, k))
    } else if let Some(bot) = selected_bot {
        detail_stack(s, data, bot, t, k)
    } else {
        col()
            .key("bots-detail-empty-root")
            .w_full()
            .min_w(0.0)
            .transition(rune::Transition::none())
            .instant_entrances()
            .child(empty_detail(s, t, k))
    };
    let detail_section = col()
        .key("bots-detail-section")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .transition(rune::Transition::none())
        .instant_entrances();
    let detail_section = if narrow {
        detail_section.w_full()
    } else {
        detail_section.h_full()
    };
    let detail_section = detail_section
        .radius(12.0)
        .border(1.0, t.border)
        .fill(t.background)
        .clip_rounded(12.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .key("bots-detail-inner")
                .w_full()
                .min_w(0.0)
                .padding(if narrow { 12.0 } else { 16.0 })
                .transition(rune::Transition::none())
                .child(detail_content),
        )
        .scroll_bar(k);

    let two_col = if narrow {
        col()
            .key("bots-two-col")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(12.0)
            .transition(rune::Transition::none())
            .instant_entrances()
            .child(aside)
            .child(detail_section)
    } else {
        row()
            .key("bots-two-col")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .h_full()
            .items_stretch()
            .gap(12.0)
            .transition(rune::Transition::none())
            .instant_entrances()
            .child(aside)
            .child(detail_section)
    };
    inner = inner.child(two_col);

    let mut root_el = col()
        .key("bots-dialog-body")
        .w_full()
        .max_w(896.0)
        .h_full()
        .grow(1.0)
        .min_h(0.0)
        .transition(rune::Transition::none())
        .instant_entrances()
        .child(inner);

    if let Some((delete_id, delete_name)) = s.m3.bots_confirm_delete.clone() {
        let title_template = l(s, "删除机器人“{name}”？", "Delete bot \"{name}\"?");
        let title = replace_token(&title_template, "name", &delete_name);
        let description = l(
            s,
            "删除后会移除这个机器人的配置、凭据和绑定状态，无法撤销。",
            "This removes the bot configuration, credentials, and binding state. This cannot be undone.",
        );
        let confirm_label = l(s, "删除机器人", "Delete bot");
        let cancel_label = l(s, "取消", "Cancel");
        let id_for_delete = delete_id.clone();
        root_el = root_el.child(confirm_overlay(
            "bots-confirm-delete",
            &title,
            &description,
            &confirm_label,
            &cancel_label,
            |s: &mut AppState, _tx: &mut Tx| {
                s.m3.bots_confirm_delete = None;
            },
            move |s: &mut AppState, _tx: &mut Tx| {
                delete_bot(s, &id_for_delete);
            },
            t,
            k,
        ));
    }
    if s.m3.bots_confirm_recover {
        let title = l(s, "备份并恢复机器人数据？", "Back up and restore Bot data?");
        let description = storage_recovery_description(s, issues);
        let confirm_label = l(s, "确认恢复", "Confirm recovery");
        let cancel_label = l(s, "取消", "Cancel");
        let issues_value = Value::Array(
            root.get("storageIssues")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        );
        root_el = root_el.child(confirm_overlay(
            "bots-confirm-recover",
            &title,
            &description,
            &confirm_label,
            &cancel_label,
            |s: &mut AppState, _tx: &mut Tx| {
                s.m3.bots_confirm_recover = false;
            },
            move |s: &mut AppState, _tx: &mut Tx| {
                recover_storage(s, &issues_value);
            },
            t,
            k,
        ));
    }
    root_el
}
