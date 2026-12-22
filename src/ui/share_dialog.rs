//! 1:1 Conversation Share dialog: scope selection, preflight, disclosure,
//! live progress, success dock, and share import.

use std::collections::HashMap;

use rune::{
    Color, Cursor, El, Icon, Key, KeyEvent, ScrollFade, ScrollSpec, Tx, col, el, row, text,
};
use rune_kit::{Kit, Loader, ScrollBar, TextInput};
use serde_json::{Value, json};

use crate::icons;
use crate::m3_state::SettingsSection;
use crate::state::AppState;
use crate::theme::ZCodeTokens;
use crate::ui::settings::{BadgeTone, badge, is_zh, loc, pill_btn, toggle_btn};

fn field_str<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn field_bool(value: &Value, key: &str, fallback: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(fallback)
}

fn field_u64(value: &Value, key: &str) -> u64 {
    value
        .get(key)
        .and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_i64().map(|n| n.max(0) as u64))
                .or_else(|| v.as_f64().map(|n| n.max(0.0) as u64))
        })
        .unwrap_or(0)
}

fn field_arr<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn m3_error_any(s: &AppState, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| s.m3_error(key).map(str::to_string))
}

fn loading_any(s: &AppState, keys: &[&str]) -> bool {
    keys.iter().any(|key| s.m3_is_loading(key))
}

/// 修复原因：demo/live 的 preflight issue 只带英文 message 和 snake_case code，中文界面直出英文且暴露原始 code；
/// 按已知 code（兼容 snake_case / camelCase）映射为中文提示，未知 code 仍回退 payload message。
fn share_issue_zh_message(code: &str) -> Option<&'static str> {
    let normalized: String = code
        .trim()
        .chars()
        .filter(|ch| *ch != '_' && *ch != '-' && *ch != ' ')
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    match normalized.as_str() {
        "inlinetoolimageskipped" | "inlinetoolimageomitted" => {
            Some("有 1 张或以上内联工具图片未包含在分享中。")
        }
        "inlinetoolimage" => Some("所选对话包含暂不支持的内联工具图片，请取消对应轮次后重试。"),
        "inputattachment" => Some("部分用户输入附件当前无法完成分享，请确认附件仍存在后重试。"),
        "inputattachmentunavailable" => Some("部分用户输入附件已不存在或无法读取。"),
        "runningturn" => Some("所选对话仍在运行，请取消选择运行中的轮次，等待完成后再分享。"),
        "streamingrow" => Some("所选对话仍在生成中，请等待本轮输出完成后再分享。"),
        "activetoolcall" => Some("所选对话仍有工具调用未完成，请等待工具结束后再分享。"),
        "activesubagent" => Some("所选对话包含仍在运行的子任务，请等待子任务结束后再分享。"),
        "unsupportedtimeline" => {
            Some("所选对话包含暂不支持的分支或恢复记录，请取消对应轮次后重试。")
        }
        "unsafeurl" => Some("所选内容包含本地或内联文件地址，请移除后再分享。"),
        "missingproductturn" => Some("所选对话结构不完整，请重新选择轮次后重试。"),
        "invalidselection" => Some("所选轮次已发生变化，请返回选择并重新勾选。"),
        "artifacttypenotallowed" => Some("部分预览文件类型暂不支持分享，将被跳过。"),
        "artifactextensionmissing" => Some("部分预览文件缺少有效扩展名，请检查文件后重试。"),
        "artifactoutsideworkspace" => {
            Some("部分预览文件不在当前工作区内，请重新生成或移动文件后重试。")
        }
        "artifactchanged" => Some("部分预览文件在分享前发生变化，请重新生成文件后重试。"),
        "contentunavailable" => Some("部分工作流内容只能分享摘要，请查看分享页中的不可用说明。"),
        "toolpresentationunavailable" => Some("部分工具结果将以简化形式展示。"),
        "toolpresentationlimit" => Some("部分工具结果内容过多，将以简化形式展示。"),
        "artifactreadfailed" => Some("部分预览文件无法读取，请确认文件仍存在且可访问。"),
        "artifactsizelimit" => Some("部分文件超过单文件大小上限，请取消对应轮次或改用更小的文件。"),
        "artifactmanifest" => Some("预览文件清单不完整，请重新生成文件并刷新分享面板。"),
        "payloadlimit" | "payloadsizelimit" => {
            Some("所选对话或文件超过分享限制，请减少选择后重试。")
        }
        "noshareablecontent" => Some("当前选择没有可分享内容，请重新选择需要分享的轮次。"),
        "staleconversation" => Some("会话在准备分享期间发生变化，请返回选择后重试。"),
        "artifactprotocolnotready" => Some("预览文件服务尚未就绪，请稍后重试。"),
        "invalidconversation" => Some("所选对话结构不完整，请取消问题轮次后重试。"),
        "rowslimit" => Some("所选行数超过上限，请减少选择的轮次。"),
        "artifactcountlimit" => Some("所选产物数量超过上限，请减少选择的轮次。"),
        "artifacttotalsizelimit" => Some("产物总大小超过上限，请减少产物或取消对应轮次。"),
        "uploadincomplete" => Some("部分文件未上传完成，请重试。"),
        "unsupportedcontent" => {
            Some("部分内容的格式与分享服务不兼容，请更新 ZCode 或取消对应轮次后分享。")
        }
        "artifacttyperejected" => Some("部分预览文件类型暂不支持分享，请取消对应轮次后重试。"),
        "artifactformatmismatch" => Some("部分预览文件扩展名与实际格式不符，请重新导出后重试。"),
        "artifactdimensionsexceeded" => Some("部分图片尺寸过大，请缩小后重试。"),
        "artifactcorrupted" => Some("部分预览文件已损坏或格式不完整，请重新导出后重试。"),
        "artifactencodinginvalid" => Some("部分预览文件不是 UTF-8 编码，请转换编码后重试。"),
        "artifactuploadrejected" => Some("部分文件无法上传，请取消对应轮次后重试。"),
        "artifactuploadmissing" => Some("部分文件未上传完成，请重试。"),
        "contentblockslimit" => Some("所选内容块数量超过上限，请减少所选轮次。"),
        "preparationstale" => Some("本次分享的状态已变化，请重新生成链接。"),
        "conversationsafetyrejected" | "artifactsafetyrejected" => {
            Some("内容未通过安全检查，请调整所选内容后再分享。")
        }
        "disclosurerequired" => Some("请先检查并确认分享内容，再生成链接。"),
        "invalidserviceresponse" => Some("分享服务返回了无法识别的响应，请稍后重试。"),
        _ => None,
    }
}

fn workspace_target(s: &AppState) -> (String, Option<String>) {
    if let Some(session) = s.active_session() {
        if !session.workspace_path.trim().is_empty() {
            return (
                session.workspace_path.clone(),
                session.workspace_identity.clone(),
            );
        }
    }
    if let Some(project) = s.active_project() {
        if let Some(root) = project
            .primary_root
            .clone()
            .filter(|value| !value.trim().is_empty())
        {
            return (root, None);
        }
        if let Some(root) = project.roots.first().map(|entry| entry.root_path.clone()) {
            if !root.trim().is_empty() {
                return (root, None);
            }
        }
    }
    if let Some(session) = s.sessions.first() {
        if !session.workspace_path.trim().is_empty() {
            return (
                session.workspace_path.clone(),
                session.workspace_identity.clone(),
            );
        }
    }
    (String::new(), None)
}

#[derive(Clone)]
struct ShareTurn {
    key: String,
    user: String,
    assistant: String,
    running: bool,
}

fn truncate_preview(source: &str, max_chars: usize) -> String {
    // 轮次列表只展示单行紧凑摘要：去掉 Markdown 行首前缀与换行，折叠空白后再按字符数截断。
    let compact: String = source
        .lines()
        .map(|line| {
            line.trim()
                .trim_start_matches(&['#', '>', '-', '*', '+', '`'][..])
                .trim()
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let compact = compact.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.is_empty() {
        return String::new();
    }
    let mut out: String = compact.chars().take(max_chars).collect();
    if compact.chars().count() > max_chars {
        out.push('…');
    }
    out
}

fn session_turns(s: &AppState, session_id: &str) -> Vec<ShareTurn> {
    let rows = s.rows(session_id);
    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, ShareTurn> = HashMap::new();
    for row in rows {
        let key = row
            .product_turn_id
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(row.turn_id.as_str())
            .trim();
        if key.is_empty() {
            continue;
        }
        if !map.contains_key(key) {
            order.push(key.to_string());
            map.insert(
                key.to_string(),
                ShareTurn {
                    key: key.to_string(),
                    user: String::new(),
                    assistant: String::new(),
                    running: false,
                },
            );
        }
        let Some(entry) = map.get_mut(key) else {
            continue;
        };
        if row.kind == "turnHeader" {
            let running = row
                .state
                .as_deref()
                .is_some_and(|state| state == "running" || state == "streaming")
                || row
                    .status
                    .as_deref()
                    .is_some_and(|status| status == "running" || status == "streaming");
            if running {
                entry.running = true;
            }
        } else if row.kind == "userInput" {
            let mut preview = row.text_str().trim().to_string();
            if preview.is_empty() {
                if let Some(input) = row.input_text.as_deref() {
                    preview = input.trim().to_string();
                }
            }
            if !preview.is_empty() && entry.user.is_empty() {
                entry.user = truncate_preview(&preview, 80);
            }
        } else if row.kind == "assistantText" {
            let preview = row.text_str().trim();
            if !preview.is_empty() && entry.assistant.is_empty() {
                entry.assistant = truncate_preview(preview, 80);
            }
        }
        if row
            .state
            .as_deref()
            .is_some_and(|state| state == "running" || state == "streaming")
            || row
                .status
                .as_deref()
                .is_some_and(|status| status == "running" || status == "streaming")
        {
            entry.running = true;
        }
    }
    order
        .into_iter()
        .filter_map(|key| map.remove(&key))
        .collect()
}

fn clear_flow_state(s: &mut AppState) {
    s.m3.share_disclosed = false;
    s.m3.data.remove("sharePreflight");
    s.m3.data.remove("sharePublished");
    s.m3.share_progress_pct = None;
    s.m3.share_progress_stage.clear();
}

fn selected_turn_ids(s: &AppState, turns: &[ShareTurn]) -> Vec<String> {
    turns
        .iter()
        .filter(|turn| !turn.running && s.m3.share_selected_turns.contains(&turn.key))
        .map(|turn| turn.key.clone())
        .collect()
}

fn send_preflight(s: &mut AppState) {
    if s.m3_is_loading("sharePreflight") || s.m3_is_loading("shares.preflight") {
        return;
    }
    let Some(session) = s.active_session() else {
        return;
    };
    let session_id = session.session_id.clone();
    let workspace_path = session.workspace_path.clone();
    let workspace_identity = session.workspace_identity.clone();
    let turns = session_turns(s, &session_id);
    let mut params = json!({
        "sessionId": session_id,
        "workspacePath": workspace_path,
    });
    if let Some(identity) = workspace_identity.filter(|value| !value.trim().is_empty()) {
        params["workspaceIdentity"] = Value::String(identity);
    }
    if s.m3.share_mode == "select" {
        let ids = selected_turn_ids(s, &turns);
        params["turnIds"] = json!(ids);
    }
    s.m3_rpc("shares.preflight", params);
}

fn preflight_ok(s: &AppState) -> bool {
    s.m3_get("sharePreflight")
        .is_some_and(|value| field_bool(value, "ok", true))
}

fn preflight_requirements(s: &AppState) -> (bool, bool) {
    let Some(preflight) = s.m3_get("sharePreflight") else {
        return (false, false);
    };
    let requires = field_bool(preflight, "requiresDisclosure", false);
    let has_errors = field_arr(preflight, "issues")
        .iter()
        .any(|issue| field_str(issue, "severity") == "error");
    (requires, has_errors)
}

fn send_publish(s: &mut AppState) {
    if s.m3_is_loading("sharePublished") || s.m3_is_loading("shares.publish") {
        return;
    }
    if !preflight_ok(s) {
        return;
    }
    let (requires_disclosure, has_errors) = preflight_requirements(s);
    if requires_disclosure && !s.m3.share_disclosed {
        return;
    }
    if has_errors {
        return;
    }
    let Some(session) = s.active_session() else {
        return;
    };
    let session_id = session.session_id.clone();
    let workspace_path = if session.workspace_path.trim().is_empty() {
        workspace_target(s).0
    } else {
        session.workspace_path.clone()
    };
    if workspace_path.trim().is_empty() {
        return;
    }
    let workspace_identity = session.workspace_identity.clone();
    let turns = session_turns(s, &session_id);
    let mut params = json!({
        "sessionId": session_id,
        "workspacePath": workspace_path,
        "visibility": s.m3.share_visibility.clone(),
        "expiresInDays": s.m3.share_expires_days.max(1),
        "importable": s.m3.share_importable,
    });
    if let Some(identity) = workspace_identity.filter(|value| !value.trim().is_empty()) {
        params["workspaceIdentity"] = Value::String(identity);
    }
    if s.m3.share_mode == "select" {
        let ids = selected_turn_ids(s, &turns);
        if ids.is_empty() {
            return;
        }
        params["turnIds"] = json!(ids);
    }
    s.m3.data.remove("sharePublished");
    s.m3.share_progress_pct = Some(20);
    s.m3.share_progress_stage = "collecting".to_string();
    s.m3_rpc("shares.publish", params);
}

fn send_preview(s: &mut AppState) {
    if s.m3_is_loading("sharePreview") || s.m3_is_loading("shares.getPreview") {
        return;
    }
    let url = s.m3.share_import_url.text.trim().to_string();
    if url.is_empty() {
        return;
    }
    s.m3_rpc("shares.getPreview", json!({"urlOrCode": url}));
}

fn send_import(s: &mut AppState) {
    if s.m3_is_loading("shareImport") || s.m3_is_loading("shares.import") {
        return;
    }
    let url = s.m3.share_import_url.text.trim().to_string();
    if url.is_empty() {
        return;
    }
    let (workspace_path, _identity) = workspace_target(s);
    if workspace_path.trim().is_empty() {
        return;
    }
    s.m3.data.remove("shareImport");
    s.m3.share_progress_pct = Some(20);
    s.m3.share_progress_stage = "downloading".to_string();
    s.m3_rpc(
        "shares.import",
        json!({"urlOrCode": url, "workspacePath": workspace_path}),
    );
}

fn send_capabilities(s: &mut AppState) {
    s.m3_rpc("shares.capabilities", json!({}));
}

fn loader_el(t: &ZCodeTokens, k: &Kit, size: f32) -> El {
    Loader::new()
        .size(size)
        .color(t.foreground_subtle)
        .period(1.0)
        .essential(true)
        .build(k)
}

fn action_btn(
    key: &str,
    glyph: Option<&'static Icon>,
    label: &str,
    primary: bool,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let ink = if !enabled {
        t.foreground_subtlest
    } else if primary {
        t.primary_foreground
    } else {
        t.foreground
    };
    let fill = if primary {
        if enabled { t.brand } else { t.surface_hover }
    } else {
        Color::TRANSPARENT
    };
    let border = if primary {
        Color::TRANSPARENT
    } else {
        t.border
    };
    let mut button = row()
        .key(key.to_string())
        .h(32.0)
        .px(12.0)
        .gap(6.0)
        .items_center()
        .justify_center()
        .radius(8.0)
        .fill(fill)
        .border(1.0, border)
        .hover(if enabled && !primary {
            t.hover
        } else {
            Color::TRANSPARENT
        })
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
        .label(label.to_string())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
                tx.instant();
            }
        });
    if let Some(glyph) = glyph {
        button = button.child(icons::icon_el(glyph, 14.0, ink));
    }
    button = button.child(text(label.to_string()).font(ty.sm_medium).color(ink));
    if !enabled {
        button = button.opacity(0.65);
    }
    button
}

fn checkbox_box(checked: bool, key: &str, t: &ZCodeTokens) -> El {
    let mut box_el = row()
        .key(key.to_string())
        .size(16.0, 16.0)
        .shrink_by(0.0)
        .center()
        .radius(4.0)
        .border(1.0, if checked { t.brand } else { t.border_hover })
        .fill(if checked { t.brand } else { Color::TRANSPARENT });
    if checked {
        box_el = box_el.child(icons::icon_el(&icons::CHECK, 11.0, t.primary_foreground));
    }
    box_el
}

fn stage_label(s: &AppState, stage: &str, fallback_zh: &str, fallback_en: &str) -> String {
    match stage {
        "collecting" => loc(s, "整理内容", "Prepare content"),
        "uploading" => loc(s, "上传产物", "Upload artifacts"),
        "checking" => loc(s, "发布确认", "Confirm publication"),
        "complete" | "done" => loc(s, "完成", "Complete"),
        "downloading" => loc(s, "正在下载分享文件", "Downloading shared files"),
        "installing" => loc(s, "正在安装分享文件", "Installing shared files"),
        "committing" => loc(s, "正在创建分享会话", "Creating the shared conversation"),
        "" => loc(s, fallback_zh, fallback_en),
        other => other.to_string(),
    }
}

fn progress_card(key: &str, pct: Option<u8>, stage_text: &str, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let value = pct.unwrap_or(0).min(100);
    let ratio = (value as f32 / 100.0).clamp(0.0, 1.0);
    let mut header = row()
        .key(format!("{}-header", key))
        .w_full()
        .items_center()
        .gap(8.0)
        .child(
            text(stage_text.to_string())
                .key(format!("{}-stage", key))
                .font(ty.base_medium)
                .color(t.foreground)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    if pct.is_some() {
        header = header.child(
            text(format!("{}%", value))
                .key(format!("{}-pct", key))
                .font(ty.sm_medium)
                .color(t.foreground_subtle),
        );
    } else {
        header = header.child(loader_el(t, k, 14.0).key(format!("{}-spinner", key)));
    }
    let bar = row()
        .key(format!("{}-bar", key))
        .w_full()
        .h(8.0)
        .radius(4.0)
        .fill(t.surface_hover)
        .clip_rounded(4.0)
        .child(
            el().key(format!("{}-fill", key))
                .h(8.0)
                .w_frac(ratio)
                .radius(4.0)
                .fill(t.brand),
        );
    col()
        .key(key.to_string())
        .w_full()
        .radius(12.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .padding(14.0)
        .gap(8.0)
        .child(header)
        .child(bar)
}

fn share_tabs(s: &AppState, t: &ZCodeTokens) -> El {
    let mut tabs = row()
        .key("share-dialog-tabs")
        .w_full()
        .items_center()
        .gap(6.0)
        .px(16.0)
        .pt(12.0)
        .pb(10.0)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border);
    tabs = tabs.child(pill_btn(
        "share-tab-publish",
        &loc(s, "分享会话", "Share conversation"),
        !s.m3.share_import_open,
        false,
        false,
        |s, tx| {
            s.m3.share_import_open = false;
            tx.instant();
        },
        t,
    ));
    tabs = tabs.child(pill_btn(
        "share-tab-import",
        &loc(s, "导入分享", "Import share"),
        s.m3.share_import_open,
        false,
        false,
        |s, tx| {
            s.m3.share_import_open = true;
            tx.instant();
        },
        t,
    ));
    tabs
}

fn share_publish_footer_visible(s: &AppState) -> bool {
    if s.m3.share_import_open || s.active_session().is_none() {
        return false;
    }
    s.m3_get("sharePublished")
        .filter(|value| field_bool(value, "ok", true) && !field_str(value, "url").trim().is_empty())
        .is_none()
}

fn share_publish_footer(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let workspace_path = s
        .active_session()
        .map(|session| {
            if session.workspace_path.trim().is_empty() {
                workspace_target(s).0
            } else {
                session.workspace_path.clone()
            }
        })
        .unwrap_or_default();
    let mode_select = s.m3.share_mode == "select";
    let selected_count = s
        .active_session()
        .map(|session| {
            let turns = session_turns(s, &session.session_id);
            turns
                .iter()
                .filter(|turn| !turn.running && s.m3.share_selected_turns.contains(&turn.key))
                .count()
        })
        .unwrap_or(0);
    let preflight = s.m3_get("sharePreflight");
    let preflight_requires = preflight
        .map(|value| field_bool(value, "requiresDisclosure", false))
        .unwrap_or(false);
    let preflight_errors = preflight
        .map(|value| {
            field_arr(value, "issues")
                .iter()
                .any(|issue| field_str(issue, "severity") == "error")
        })
        .unwrap_or(false);
    let preflight_loading = loading_any(s, &["sharePreflight", "shares.preflight"]);
    let publishing = loading_any(s, &["sharePublished", "shares.publish"]);
    let publish_err = m3_error_any(s, &["sharePublished", "shares.publish"]).or_else(|| {
        s.m3_get("sharePublished").and_then(|value| {
            if field_bool(value, "ok", true) {
                None
            } else {
                let message = field_str(value, "message");
                let error = field_str(value, "error");
                if !message.trim().is_empty() {
                    Some(message.to_string())
                } else if !error.trim().is_empty() {
                    Some(error.to_string())
                } else {
                    Some(loc(
                        s,
                        "分享发布失败，请重试。",
                        "Share publication failed. Try again.",
                    ))
                }
            }
        })
    });
    let mut footer = row()
        .key("share-publish-actions")
        .w_full()
        .items_center()
        .justify_between()
        .gap(10.0)
        .flex_wrap();
    let preflight_ready = preflight_ok(s);
    let hint = if !preflight_ready && !preflight_loading {
        loc(s, "请先运行预检。", "Run Preflight first.")
    } else if preflight_errors {
        loc(
            s,
            "请先处理预检中的错误。",
            "Resolve the preflight errors first.",
        )
    } else if preflight_requires && !s.m3.share_disclosed {
        loc(
            s,
            "请先勾选确认无敏感信息。",
            "Confirm there is no sensitive information first.",
        )
    } else if mode_select && selected_count == 0 {
        loc(
            s,
            "请选择至少一轮对话。",
            "Select at least one turn to share.",
        )
    } else {
        loc(
            s,
            "检查并确认后生成分享链接。",
            "Review and confirm, then create a share link.",
        )
    };
    let hint_color = if !preflight_ready
        || preflight_errors
        || (preflight_requires && !s.m3.share_disclosed)
        || (mode_select && selected_count == 0)
    {
        t.warning
    } else {
        t.foreground_subtle
    };
    footer = footer.child(
        text(hint)
            .key("share-publish-hint")
            .font(ty.xs)
            .color(hint_color)
            .wrap()
            .grow(1.0)
            .shrink()
            .min_w(160.0),
    );
    let can_publish = !publishing
        && !preflight_loading
        && preflight_ready
        && !preflight_errors
        && (!preflight_requires || s.m3.share_disclosed)
        && (!mode_select || selected_count > 0)
        && !workspace_path.trim().is_empty();
    let publish_label = if publish_err.is_some() {
        loc(s, "重试生成链接", "Retry generation")
    } else if publishing {
        loc(s, "生成中…", "Generating…")
    } else {
        loc(s, "生成分享链接", "Create share link")
    };
    footer = footer.child(action_btn(
        "share-publish",
        Some(&icons::SHARE_2),
        &publish_label,
        true,
        can_publish,
        |s, tx| {
            tx.instant();
            send_publish(s);
        },
        t,
    ));
    col()
        .key("share-publish-footer")
        .w_full()
        .shrink_by(0.0)
        .px(16.0)
        .py(12.0)
        .border_sides([0.5, 0.0, 0.0, 0.0], t.border)
        .child(footer)
}

pub fn view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let panel = if s.m3.share_import_open {
        share_import_panel(s, t, k)
    } else {
        share_publish_panel(s, t, k)
    };
    let mut root = col()
        .key("share-dialog")
        .w_full()
        .h_full()
        .min_h(0.0)
        .gap(0.0)
        .child(share_tabs(s, t))
        .child(
            col()
                .key("share-dialog-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .scroll_fade(ScrollFade::strength(20.0).end_only())
                .child(
                    col()
                        .key("share-dialog-content")
                        .w_full()
                        .px(16.0)
                        .py(14.0)
                        .gap(14.0)
                        .child(panel),
                )
                .scroll_bar(k),
        );
    if share_publish_footer_visible(s) {
        root = root.child(share_publish_footer(s, t)).on_layout_tx(
            |s: &mut AppState, _rect: [f32; 4], tx: &mut Tx| {
                let Some(session) = s.active_session() else {
                    return;
                };
                let session_id = session.session_id.clone();
                if s.m3_is_loading("sharePreflight")
                    || s.m3_is_loading("shares.preflight")
                    || s.m3_get("sharePreflight").is_some()
                    || s.m3_error("sharePreflight").is_some()
                    || s.m3_error("shares.preflight").is_some()
                {
                    return;
                }
                if s.m3.share_mode == "select" {
                    let turns = session_turns(s, &session_id);
                    if selected_turn_ids(s, &turns).is_empty() {
                        return;
                    }
                }
                send_preflight(s);
                tx.instant();
            },
        );
    }
    root
}

fn notice_row(s: &AppState, t: &ZCodeTokens, key: &str) -> Option<El> {
    let notice = s.m3.status_notice.as_deref()?.trim();
    if notice.is_empty() {
        return None;
    }
    let ty = t.typography();
    Some(
        row()
            .key(key.to_string())
            .w_full()
            .items_center()
            .gap(8.0)
            .px(10.0)
            .py(7.0)
            .radius(8.0)
            .fill(t.success_surface)
            .border(1.0, t.success)
            .child(
                text(notice.to_string())
                    .font(ty.sm)
                    .color(t.success_surface_foreground)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .wrap(),
            ),
    )
}

fn caps_warning(s: &AppState, t: &ZCodeTokens) -> Option<El> {
    let caps = s.m3_get("shareCaps")?;
    let available = field_bool(caps, "available", true);
    let authenticated = field_bool(caps, "authenticated", true);
    if available && authenticated {
        return None;
    }
    let ty = t.typography();
    let message = if !available {
        let reason = field_str(caps, "reason");
        if reason.trim().is_empty() {
            loc(s, "分享服务当前不可用。", "Sharing service is unavailable.")
        } else {
            loc(
                s,
                &format!("分享服务当前不可用：{}", reason),
                &format!("Sharing service is unavailable: {}", reason),
            )
        }
    } else {
        loc(
            s,
            "需要登录 ZCode 账号后分享。",
            "Sign in to ZCode to share conversations.",
        )
    };
    Some(
        row()
            .key("share-caps-warning")
            .w_full()
            .items_center()
            .gap(8.0)
            .px(10.0)
            .py(8.0)
            .radius(10.0)
            .fill(t.warning_surface)
            .border(1.0, t.warning)
            .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.warning))
            .child(
                text(message)
                    .font(ty.sm)
                    .color(t.warning_surface_foreground)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .wrap(),
            )
            .child(pill_btn(
                "share-caps-recheck",
                &loc(s, "重新检查", "Recheck"),
                false,
                false,
                false,
                |s, tx| {
                    tx.instant();
                    send_capabilities(s);
                },
                t,
            )),
    )
}

fn share_publish_panel(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let mut root = col().key("share-publish-panel").w_full().gap(14.0);
    if let Some(notice) = notice_row(s, t, "share-notice") {
        root = root.child(notice);
    }
    if let Some(caps) = caps_warning(s, t) {
        root = root.child(caps);
    }
    let Some(session) = s.active_session() else {
        root = root.child(
            super::settings::empty_box(
                &loc(s, "没有活动会话", "No active session"),
                &loc(
                    s,
                    "打开一个会话后再分享。",
                    "Open a conversation before sharing it.",
                ),
                t,
            )
            .key("share-no-session"),
        );
        return root;
    };
    let session_id = session.session_id.clone();
    let session_title = if session.title.trim().is_empty() {
        session_id.clone()
    } else {
        session.title.clone()
    };
    let workspace_path = session.workspace_path.clone();
    let turns = session_turns(s, &session_id);
    let selected_count = turns
        .iter()
        .filter(|turn| !turn.running && s.m3.share_selected_turns.contains(&turn.key))
        .count();
    let mode_select = s.m3.share_mode == "select";
    let preflight = s.m3_get("sharePreflight");
    let preflight_requires = preflight
        .map(|value| field_bool(value, "requiresDisclosure", false))
        .unwrap_or(false);
    let preflight_loading = loading_any(s, &["sharePreflight", "shares.preflight"]);
    let preflight_err = m3_error_any(s, &["sharePreflight", "shares.preflight"]);
    let publishing = loading_any(s, &["sharePublished", "shares.publish"]);
    let publish_err = m3_error_any(s, &["sharePublished", "shares.publish"]).or_else(|| {
        s.m3_get("sharePublished").and_then(|value| {
            if field_bool(value, "ok", true) {
                None
            } else {
                let message = field_str(value, "message");
                let error = field_str(value, "error");
                if !message.trim().is_empty() {
                    Some(message.to_string())
                } else if !error.trim().is_empty() {
                    Some(error.to_string())
                } else {
                    Some(loc(
                        s,
                        "分享发布失败，请重试。",
                        "Share publication failed. Try again.",
                    ))
                }
            }
        })
    });
    let published = s.m3_get("sharePublished").filter(|value| {
        field_bool(value, "ok", true) && !field_str(value, "url").trim().is_empty()
    });
    let progress_pct = s.m3.share_progress_pct;
    let progress_stage = s.m3.share_progress_stage.clone();
    let show_progress = published.is_none()
        && publish_err.is_none()
        && (publishing || progress_pct.is_some() || !progress_stage.trim().is_empty());

    // Active conversation summary.
    root = root.child(
        col()
            .key("share-session-card")
            .w_full()
            .radius(12.0)
            .fill(t.surface)
            .border(1.0, t.border)
            .padding(12.0)
            .gap(2.0)
            .child(
                text(loc(s, "当前会话", "Active conversation"))
                    .font(ty.xs)
                    .color(t.foreground_subtle),
            )
            .child(
                text(session_title.clone())
                    .font(ty.base_medium)
                    .color(t.foreground)
                    .truncate()
                    .w_full(),
            )
            .child(
                text(workspace_path.clone())
                    .font(ty.xs)
                    .color(t.foreground_subtle)
                    .truncate()
                    .w_full(),
            ),
    );

    // Success dock.
    if let Some(result) = published {
        let share = result.get("share");
        let url = {
            let direct = field_str(result, "url");
            if !direct.trim().is_empty() {
                direct.trim().to_string()
            } else {
                share
                    .map(|item| field_str(item, "url").trim().to_string())
                    .unwrap_or_default()
            }
        };
        let title_text = share
            .map(|item| field_str(item, "title"))
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(session_title.as_str())
            .to_string();
        let copy_url = url.clone();
        let open_url = url.clone();
        let mut dock = col()
            .key("share-success-dock")
            .w_full()
            .radius(12.0)
            .fill(t.surface)
            .border(1.0, t.success)
            .padding(14.0)
            .gap(10.0)
            .child(
                row()
                    .key("share-success-header")
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(
                        badge(
                            &loc(s, "分享已创建", "Share created"),
                            BadgeTone::Success,
                            t,
                        )
                        .key("share-success-status"),
                    )
                    .child(el().grow(1.0))
                    .child(super::settings::icon_btn(
                        "share-success-dismiss",
                        &icons::X,
                        &loc(s, "关闭分享结果", "Close share result"),
                        |s, tx| {
                            s.m3.data.remove("sharePublished");
                            s.m3.share_progress_pct = None;
                            s.m3.share_progress_stage.clear();
                            tx.instant();
                        },
                        t,
                    )),
            )
            .child(
                text(title_text)
                    .key("share-result-title")
                    .font(ty.base_medium)
                    .color(t.foreground)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            );
        if !url.is_empty() {
            dock = dock.child(
                row()
                    .key("share-result-url-row")
                    .w_full()
                    .items_center()
                    .px(10.0)
                    .py(8.0)
                    .radius(8.0)
                    .fill(t.input)
                    .border(1.0, t.input_border)
                    .child(
                        text(url.clone())
                            .key("share-result-url")
                            .font(ty.mono_sm)
                            .color(t.foreground)
                            .truncate()
                            .w_full(),
                    ),
            );
        }
        dock = dock.child(
            row()
                .key("share-success-actions")
                .w_full()
                .items_center()
                .gap(8.0)
                .flex_wrap()
                .child(action_btn(
                    "share-copy-link",
                    Some(&icons::COPY),
                    &loc(s, "复制链接", "Copy link"),
                    false,
                    !url.is_empty(),
                    move |s, tx| {
                        tx.copy(copy_url.clone());
                        let notice = loc(s, "已复制分享链接", "Share link copied");
                        s.m3.status_notice = Some(notice);
                        tx.instant();
                    },
                    t,
                ))
                .child(action_btn(
                    "share-open-browser",
                    Some(&icons::EXTERNAL_LINK),
                    &loc(s, "浏览器打开", "Open in browser"),
                    false,
                    !url.is_empty(),
                    move |_s, tx| {
                        let _ = tx.open_url(&open_url);
                        tx.instant();
                    },
                    t,
                ))
                .child(action_btn(
                    "share-manage-shares",
                    Some(&icons::SHARE_2),
                    &loc(s, "管理分享", "Manage shares"),
                    true,
                    true,
                    |s, tx| {
                        s.close_ecosystem_modal();
                        s.open_settings_section(SettingsSection::Shares);
                        tx.instant();
                    },
                    t,
                )),
        );
        root = root.child(dock);
        return root;
    }

    // Mode + visibility + expiry + importable.
    let options = col()
        .key("share-options-card")
        .w_full()
        .radius(12.0)
        .fill(t.background)
        .border(1.0, t.border)
        .padding(14.0)
        .gap(14.0)
        .child(
            col()
                .key("share-mode-block")
                .w_full()
                .gap(6.0)
                .child(
                    text(loc(s, "分享范围", "Share range"))
                        .font(ty.base_medium)
                        .color(t.foreground),
                )
                .child(
                    row()
                        .key("share-mode-pills")
                        .w_full()
                        .items_center()
                        .gap(6.0)
                        .flex_wrap()
                        .child(pill_btn(
                            "share-mode-all",
                            &loc(s, "整段对话", "Entire conversation"),
                            !mode_select,
                            false,
                            false,
                            |s, tx| {
                                s.m3.share_mode = "all".to_string();
                                clear_flow_state(s);
                                tx.instant();
                            },
                            t,
                        ))
                        .child(pill_btn(
                            "share-mode-select",
                            &loc(s, "选择轮次", "Select turns"),
                            mode_select,
                            false,
                            false,
                            |s, tx| {
                                s.m3.share_mode = "select".to_string();
                                clear_flow_state(s);
                                tx.instant();
                            },
                            t,
                        )),
                ),
        )
        .child(
            col()
                .key("share-visibility-block")
                .w_full()
                .gap(6.0)
                .child(
                    text(loc(s, "可见范围", "Access"))
                        .font(ty.base_medium)
                        .color(t.foreground),
                )
                .child(
                    row()
                        .key("share-visibility-pills")
                        .w_full()
                        .items_center()
                        .gap(6.0)
                        .flex_wrap()
                        .child(pill_btn(
                            "share-visibility-link",
                            &loc(s, "链接可见", "Link visible"),
                            s.m3.share_visibility == "link",
                            false,
                            false,
                            |s, tx| {
                                s.m3.share_visibility = "link".to_string();
                                clear_flow_state(s);
                                tx.instant();
                            },
                            t,
                        ))
                        .child(pill_btn(
                            "share-visibility-private",
                            &loc(s, "仅自己", "Only me"),
                            s.m3.share_visibility == "private",
                            false,
                            false,
                            |s, tx| {
                                s.m3.share_visibility = "private".to_string();
                                clear_flow_state(s);
                                tx.instant();
                            },
                            t,
                        )),
                ),
        )
        .child(
            col()
                .key("share-expiry-block")
                .w_full()
                .gap(6.0)
                .child(
                    text(loc(s, "有效期", "Expires after"))
                        .font(ty.base_medium)
                        .color(t.foreground),
                )
                .child({
                    let mut pills = row()
                        .key("share-expiry-pills")
                        .w_full()
                        .items_center()
                        .gap(6.0)
                        .flex_wrap();
                    for days in [1u32, 7, 30] {
                        let label = if days == 1 {
                            loc(s, "1 天", "1 day")
                        } else {
                            loc(s, &format!("{} 天", days), &format!("{} days", days))
                        };
                        pills = pills.child(pill_btn(
                            &format!("share-expires-{}", days),
                            &label,
                            s.m3.share_expires_days == days,
                            false,
                            false,
                            move |s, tx| {
                                s.m3.share_expires_days = days;
                                s.m3.data.remove("sharePublished");
                                s.m3.share_progress_pct = None;
                                s.m3.share_progress_stage.clear();
                                tx.instant();
                            },
                            t,
                        ));
                    }
                    pills
                }),
        )
        .child(
            row()
                .key("share-importable-row")
                .w_full()
                .items_center()
                .gap(12.0)
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(loc(s, "允许导入", "Allow import"))
                                .font(ty.base_medium)
                                .color(t.foreground),
                        )
                        .child(
                            text(loc(
                                s,
                                "获得链接的人可以将分享内容导入到自己的工作区。",
                                "Anyone with the link can import this share into their workspace.",
                            ))
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .wrap()
                            .w_full()
                            .min_w(0.0),
                        ),
                )
                .child(toggle_btn(
                    "share-importable-toggle",
                    s.m3.share_importable,
                    |s, tx| {
                        s.m3.share_importable = !s.m3.share_importable;
                        clear_flow_state(s);
                        tx.instant();
                    },
                    t,
                )),
        );
    root = root.child(options);

    // Per-turn picker.
    if mode_select {
        let selectable: Vec<String> = turns
            .iter()
            .filter(|turn| !turn.running)
            .map(|turn| turn.key.clone())
            .collect();
        let all_selected = !selectable.is_empty()
            && selectable
                .iter()
                .all(|key| s.m3.share_selected_turns.contains(key));
        let mut picker = col()
            .key("share-turn-picker")
            .w_full()
            .radius(12.0)
            .fill(t.surface)
            .border(1.0, t.border)
            .padding(12.0)
            .gap(8.0)
            .child(
                row()
                    .key("share-turn-picker-header")
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .flex_wrap()
                    .child(
                        text(loc(s, "选择要分享的轮次", "Select turns to share"))
                            .font(ty.base_medium)
                            .color(t.foreground)
                            .grow(1.0),
                    )
                    .child(
                        text(loc(
                            s,
                            &format!("已选 {} / {} 轮", selected_count, turns.len()),
                            &format!("{} / {} selected", selected_count, turns.len()),
                        ))
                        .font(ty.xs)
                        .color(t.foreground_subtle),
                    )
                    .child(pill_btn(
                        "share-select-all",
                        &if all_selected {
                            loc(s, "取消全选", "Clear")
                        } else {
                            loc(s, "全选", "Select all")
                        },
                        all_selected,
                        false,
                        false,
                        move |s, tx| {
                            let keys = selectable.clone();
                            if s.m3
                                .share_selected_turns
                                .iter()
                                .filter(|key| keys.contains(key))
                                .count()
                                == keys.len()
                                && !keys.is_empty()
                            {
                                for key in &keys {
                                    s.m3.share_selected_turns.remove(key);
                                }
                            } else {
                                for key in keys {
                                    s.m3.share_selected_turns.insert(key);
                                }
                            }
                            clear_flow_state(s);
                            tx.instant();
                        },
                        t,
                    )),
            );
        if turns.is_empty() {
            picker = picker.child(
                text(loc(
                    s,
                    "当前没有已完成、可分享的对话轮次。",
                    "There are no completed turns to share yet.",
                ))
                .font(ty.sm)
                .color(t.foreground_subtle),
            );
        } else {
            let mut list = col().key("share-turn-list").w_full().gap(6.0);
            for (index, turn) in turns.iter().enumerate() {
                let selected = s.m3.share_selected_turns.contains(&turn.key);
                let running = turn.running;
                let key = turn.key.clone();
                let user_preview = if turn.user.trim().is_empty() {
                    loc(s, "用户消息", "User message")
                } else {
                    turn.user.clone()
                };
                let assistant_preview = if turn.assistant.trim().is_empty() {
                    loc(s, "助手回复", "Assistant reply")
                } else {
                    turn.assistant.clone()
                };
                let mut item_row = row()
                    .key(format!("share-turn-{}", index))
                    .w_full()
                    .min_w(0.0)
                    .max_h(60.0)
                    .items_center()
                    .gap(8.0)
                    .px(8.0)
                    .py(7.0)
                    .radius(8.0)
                    .fill(if selected {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover(t.hover)
                    .cursor(if running {
                        Cursor::Default
                    } else {
                        Cursor::Pointer
                    })
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        if running {
                            return;
                        }
                        if s.m3.share_selected_turns.contains(&key) {
                            s.m3.share_selected_turns.remove(&key);
                        } else {
                            s.m3.share_selected_turns.insert(key.clone());
                        }
                        clear_flow_state(s);
                        tx.instant();
                    })
                    .child(checkbox_box(
                        selected,
                        &format!("share-turn-check-{}", index),
                        t,
                    ))
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(user_preview)
                                    .font(ty.sm_medium)
                                    .color(if running {
                                        t.foreground_subtlest
                                    } else {
                                        t.foreground
                                    })
                                    .truncate_fade()
                                    .w_full()
                                    .min_w(0.0),
                            )
                            .child(
                                text(assistant_preview)
                                    .font(ty.xs)
                                    .color(t.foreground_subtle)
                                    .truncate_fade()
                                    .w_full()
                                    .min_w(0.0),
                            ),
                    );
                if running {
                    item_row = item_row.child(badge(
                        &loc(s, "进行中", "In progress"),
                        BadgeTone::Warning,
                        t,
                    ));
                }
                list = list.child(item_row);
            }
            picker = picker.child(list);
        }
        root = root.child(picker);
    }

    // Preflight card.
    let mut preflight_card = col()
        .key("share-preflight-card")
        .w_full()
        .radius(12.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .padding(14.0)
        .gap(10.0)
        .child(
            row()
                .key("share-preflight-header")
                .w_full()
                .items_center()
                .gap(8.0)
                .flex_wrap()
                .child(
                    text(loc(s, "预检分享内容", "Preflight share content"))
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .grow(1.0),
                )
                .child({
                    if preflight_loading {
                        loader_el(t, k, 14.0).key("share-preflight-loading")
                    } else {
                        action_btn(
                            "share-preflight",
                            Some(&icons::CHECK),
                            &loc(s, "预检", "Preflight"),
                            false,
                            !publishing,
                            |s, tx| {
                                tx.instant();
                                send_preflight(s);
                            },
                            t,
                        )
                    }
                }),
        );
    if let Some(err_msg) = preflight_err {
        preflight_card = preflight_card.child(
            row()
                .key("share-preflight-error")
                .w_full()
                .items_start()
                .gap(8.0)
                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.warning))
                .child(
                    text(err_msg)
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    } else if let Some(value) = preflight {
        let ok = field_bool(value, "ok", true);
        let issues = field_arr(value, "issues");
        let turn_count = field_u64(value, "turnCount");
        if !ok {
            let message = {
                let msg = field_str(value, "message");
                let error = field_str(value, "error");
                if !msg.trim().is_empty() {
                    msg.to_string()
                } else if !error.trim().is_empty() {
                    error.to_string()
                } else {
                    loc(s, "预检失败，请重试。", "Preflight failed. Try again.")
                }
            };
            preflight_card = preflight_card.child(
                row()
                    .key("share-preflight-failed")
                    .w_full()
                    .items_start()
                    .gap(8.0)
                    .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.destructive))
                    .child(
                        text(message)
                            .font(ty.sm)
                            .color(t.destructive_surface_foreground)
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .wrap(),
                    ),
            );
        } else {
            if turn_count > 0 {
                preflight_card = preflight_card.child(
                    text(loc(
                        s,
                        &format!("将分享 {} 轮对话。", turn_count),
                        &format!("{} turn(s) will be shared.", turn_count),
                    ))
                    .key("share-preflight-count")
                    .font(ty.xs)
                    .color(t.foreground_subtle),
                );
            }
            if issues.is_empty() && !preflight_requires {
                preflight_card = preflight_card.child(
                    row()
                        .key("share-preflight-ready")
                        .w_full()
                        .items_center()
                        .gap(8.0)
                        .child(badge(&loc(s, "检查通过", "Ready"), BadgeTone::Success, t))
                        .child(
                            text(loc(
                                s,
                                "分享内容已通过检查。",
                                "Share content passed the preflight check.",
                            ))
                            .font(ty.sm)
                            .color(t.foreground_subtle),
                        ),
                );
            }
            if !issues.is_empty() {
                let mut list = col().key("share-preflight-issues").w_full().gap(6.0);
                for (index, issue) in issues.iter().enumerate() {
                    let severity = field_str(issue, "severity");
                    let is_error = severity == "error";
                    let raw_message = field_str(issue, "message");
                    let code = field_str(issue, "code");
                    let localized = if is_zh(s) {
                        share_issue_zh_message(code).map(str::to_string)
                    } else {
                        None
                    };
                    let message = localized.clone().unwrap_or_else(|| raw_message.to_string());
                    let color = if is_error { t.destructive } else { t.warning };
                    let fill = if is_error {
                        t.destructive_surface
                    } else {
                        t.warning_surface
                    };
                    let text_color = if is_error {
                        t.destructive_surface_foreground
                    } else {
                        t.warning_surface_foreground
                    };
                    let mut issue_row = row()
                        .key(format!("share-preflight-issue-{}", index))
                        .w_full()
                        .items_start()
                        .gap(8.0)
                        .px(9.0)
                        .py(7.0)
                        .radius(8.0)
                        .fill(fill)
                        .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, color))
                        .child(
                            col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
                                text(if message.trim().is_empty() {
                                    code.to_string()
                                } else {
                                    message.to_string()
                                })
                                .font(ty.sm)
                                .color(text_color)
                                .wrap()
                                .w_full()
                                .min_w(0.0),
                            ),
                        );
                    // 中文已本地化时不再显示原始 snake_case code 徽标；未知 code 保留以利诊断。
                    if localized.is_none() && !code.trim().is_empty() && !message.trim().is_empty()
                    {
                        issue_row = issue_row.child(
                            text(code.to_string())
                                .font(ty.xs_2)
                                .color(t.foreground_subtle)
                                .truncate()
                                .max_w(160.0),
                        );
                    }
                    list = list.child(issue_row);
                }
                preflight_card = preflight_card.child(list);
            }
            if preflight_requires {
                let disclosed = s.m3.share_disclosed;
                preflight_card = preflight_card.child(
                    col()
                        .key("share-disclosure")
                        .w_full()
                        .gap(4.0)
                        .child(
                            row()
                                .key("share-disclosure-row")
                                .w_full()
                                .items_start()
                                .gap(8.0)
                                .cursor(Cursor::Pointer)
                                .focusable(true)
                                .focus_ring(2.0, 1.0, t.border_focus)
                                .role("checkbox")
                                .checked(disclosed)
                                .label(loc(
                                    s,
                                    "已检查，确认无敏感信息",
                                    "I've checked: no sensitive info.",
                                ))
                                .on_press(|s: &mut AppState, tx: &mut Tx| {
                                    s.m3.share_disclosed = !s.m3.share_disclosed;
                                    tx.instant();
                                })
                                .child(checkbox_box(
                                    disclosed,
                                    "share-disclosure-checkbox",
                                    t,
                                ))
                                .child(
                                    text(loc(
                                        s,
                                        "已检查，确认无敏感信息",
                                        "I've checked: no sensitive info.",
                                    ))
                                    .font(ty.sm_medium)
                                    .color(if disclosed {
                                        t.foreground
                                    } else {
                                        t.warning
                                    })
                                    .wrap()
                                    .grow(1.0)
                                    .shrink()
                                    .min_w(0.0),
                                ),
                        )
                        .child(
                            text(loc(
                                s,
                                "系统不会自动检查或脱敏，请逐项确认。",
                                "The system does not scan or redact this content automatically. Review each item before sharing.",
                            ))
                            .key("share-disclosure-description")
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .wrap()
                            .w_full()
                            .pl(24.0)
                            .min_w(0.0),
                        ),
                );
            }
        }
    } else if !preflight_loading {
        preflight_card = preflight_card.child(
            text(loc(
                s,
                "发布前请先预检分享内容。",
                "Run Preflight before publishing to review what will be shared.",
            ))
            .key("share-preflight-hint")
            .font(ty.xs)
            .color(t.foreground_subtle),
        );
    }
    root = root.child(preflight_card);

    if show_progress {
        let stage_text = stage_label(s, &progress_stage, "正在发布分享…", "Publishing share…");
        root = root.child(progress_card(
            "share-progress",
            progress_pct,
            &stage_text,
            t,
            k,
        ));
    }

    if let Some(message) = publish_err.as_deref() {
        root = root.child(
            row()
                .key("share-publish-error")
                .w_full()
                .items_center()
                .gap(8.0)
                .px(10.0)
                .py(8.0)
                .radius(10.0)
                .fill(t.destructive_surface)
                .border(1.0, t.destructive)
                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.destructive))
                .child(
                    text(message.to_string())
                        .font(ty.sm)
                        .color(t.destructive_surface_foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    }

    root
}

fn import_text_input(s: &AppState, key: &str, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let placeholder = loc(s, "粘贴分享链接或分享码", "Paste a share link or code");
    let input = TextInput::new(&s.m3.share_import_url)
        .plain()
        .width(None)
        .placeholder(placeholder)
        .text_style(ty.sm)
        .on_edit(|s: &mut AppState| &mut s.m3.share_import_url)
        .on_change(|s: &mut AppState, tx: &mut Tx| {
            s.m3.data.remove("sharePreview");
            s.m3.data.remove("shareImport");
            tx.instant();
        })
        .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                if s.m3.share_import_url.text.is_empty() {
                    s.close_ecosystem_modal();
                    tx.instant();
                    tx.focus_when_shown("composer-input", false);
                } else {
                    s.m3.share_import_url.clear();
                    tx.instant();
                }
                return true;
            }
            false
        })
        .build(k)
        .key(format!("{}-field", key));
    row()
        .key(format!("{}-shell", key))
        .w_full()
        .h(34.0)
        .items_center()
        .px(10.0)
        .radius(8.0)
        .border(1.0, t.input_border)
        .fill(t.input)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .clip_x()
        .child(
            row()
                .key(format!("{}-slot", key))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_center()
                .clip_x()
                .child(input),
        )
}

fn share_import_panel(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let mut root = col().key("share-import-panel").w_full().gap(14.0);
    if let Some(notice) = notice_row(s, t, "share-import-notice") {
        root = root.child(notice);
    }
    if let Some(caps) = caps_warning(s, t) {
        root = root.child(caps);
    }
    let url_empty = s.m3.share_import_url.text.trim().is_empty();
    let preview_loading = loading_any(s, &["sharePreview", "shares.getPreview"]);
    let import_loading = loading_any(s, &["shareImport", "shares.import"]);
    let preview_err = m3_error_any(s, &["sharePreview", "shares.getPreview"]);
    let import_err = m3_error_any(s, &["shareImport", "shares.import"]);
    let (workspace_path, _identity) = workspace_target(s);
    let has_workspace = !workspace_path.trim().is_empty();
    let progress_pct = s.m3.share_progress_pct;
    let progress_stage = s.m3.share_progress_stage.clone();

    let mut form = col()
        .key("share-import-card")
        .w_full()
        .radius(12.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .padding(14.0)
        .gap(10.0)
        .child(
            text(loc(s, "导入分享", "Import share"))
                .font(ty.base_medium)
                .color(t.foreground),
        )
        .child(
            col()
                .key("share-import-url-block")
                .w_full()
                .gap(4.0)
                .child(
                    text(loc(s, "分享链接或分享码", "Share link or code"))
                        .font(ty.xs_medium)
                        .color(t.foreground_subtle),
                )
                .child(import_text_input(s, "share-import-url", t, k)),
        );
    if has_workspace {
        form = form.child(
            text(loc(
                s,
                &format!("导入到：{}", workspace_path),
                &format!("Import into: {}", workspace_path),
            ))
            .key("share-import-workspace")
            .font(ty.xs)
            .color(t.foreground_subtle)
            .truncate()
            .w_full(),
        );
    } else {
        form = form.child(
            text(loc(
                s,
                "当前没有可用工作区，无法导入分享。",
                "No workspace is available for importing this share.",
            ))
            .key("share-import-no-workspace")
            .font(ty.xs)
            .color(t.warning)
            .wrap()
            .w_full()
            .min_w(0.0),
        );
    }
    let import_label = if import_loading {
        loc(s, "导入中…", "Importing…")
    } else {
        loc(s, "导入分享", "Import share")
    };
    let mut actions = row()
        .key("share-import-actions")
        .w_full()
        .items_center()
        .gap(8.0)
        .flex_wrap()
        .child(action_btn(
            "share-import-preview",
            Some(&icons::EYE),
            &loc(s, "预览", "Preview"),
            false,
            !url_empty && !preview_loading && !import_loading,
            |s, tx| {
                tx.instant();
                send_preview(s);
            },
            t,
        ))
        .child(action_btn(
            "share-import-submit",
            Some(&icons::ARROW_DOWN_TO_LINE),
            &import_label,
            true,
            !url_empty && has_workspace && !import_loading && !preview_loading,
            |s, tx| {
                tx.instant();
                send_import(s);
            },
            t,
        ));
    if preview_loading || import_loading {
        actions = actions.child(loader_el(t, k, 14.0));
    }
    form = form.child(actions);
    root = root.child(form);

    if let Some(message) = preview_err {
        root = root.child(
            row()
                .key("share-preview-error")
                .w_full()
                .items_start()
                .gap(8.0)
                .px(10.0)
                .py(8.0)
                .radius(10.0)
                .fill(t.destructive_surface)
                .border(1.0, t.destructive)
                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.destructive))
                .child(
                    text(message)
                        .font(ty.sm)
                        .color(t.destructive_surface_foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    } else if let Some(preview_data) = s.m3_get("sharePreview") {
        let ok = field_bool(preview_data, "ok", true);
        if ok {
            if let Some(preview) = preview_data.get("preview") {
                let title = field_str(preview, "title");
                let author = field_str(preview, "author");
                let importable = field_bool(preview, "importable", false);
                let turn_count = field_u64(preview, "turnCount");
                let mut card = col()
                    .key("share-preview-card")
                    .w_full()
                    .radius(12.0)
                    .fill(t.surface)
                    .border(1.0, t.border)
                    .padding(14.0)
                    .gap(6.0)
                    .child(
                        row()
                            .w_full()
                            .items_center()
                            .gap(8.0)
                            .flex_wrap()
                            .child(
                                text(if title.trim().is_empty() {
                                    loc(s, "分享预览", "Share preview")
                                } else {
                                    title.to_string()
                                })
                                .font(ty.base_medium)
                                .color(t.foreground)
                                .truncate()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0),
                            )
                            .child(if importable {
                                badge(&loc(s, "可导入", "Importable"), BadgeTone::Success, t)
                            } else {
                                badge(&loc(s, "不可导入", "Not importable"), BadgeTone::Neutral, t)
                            }),
                    );
                let mut meta: Vec<String> = Vec::new();
                if turn_count > 0 {
                    meta.push(loc(
                        s,
                        &format!("{} 轮对话", turn_count),
                        &format!("{} turns", turn_count),
                    ));
                }
                if !author.trim().is_empty() {
                    meta.push(author.trim().to_string());
                }
                if !meta.is_empty() {
                    card = card.child(
                        text(meta.join(" · "))
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .truncate()
                            .w_full(),
                    );
                }
                root = root.child(card);
            }
        } else {
            let message = {
                let msg = field_str(preview_data, "message");
                let error = field_str(preview_data, "error");
                if !msg.trim().is_empty() {
                    msg.to_string()
                } else if !error.trim().is_empty() {
                    error.to_string()
                } else {
                    loc(s, "无法读取分享预览。", "Unable to read the share preview.")
                }
            };
            root = root.child(
                row()
                    .key("share-preview-failed")
                    .w_full()
                    .items_start()
                    .gap(8.0)
                    .px(10.0)
                    .py(8.0)
                    .radius(10.0)
                    .fill(t.destructive_surface)
                    .border(1.0, t.destructive)
                    .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.destructive))
                    .child(
                        text(message)
                            .font(ty.sm)
                            .color(t.destructive_surface_foreground)
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .wrap(),
                    ),
            );
        }
    }

    let import_data = s.m3_get("shareImport");
    let import_failed = import_data
        .map(|value| !field_bool(value, "ok", true))
        .unwrap_or(false);
    let import_success = import_data
        .filter(|value| field_bool(value, "ok", true))
        .is_some();
    let import_err_final = import_err.clone().or_else(|| {
        import_data.and_then(|value| {
            if field_bool(value, "ok", true) {
                None
            } else {
                let message = field_str(value, "message");
                let error = field_str(value, "error");
                if !message.trim().is_empty() {
                    Some(message.to_string())
                } else if !error.trim().is_empty() {
                    Some(error.to_string())
                } else {
                    Some(loc(
                        s,
                        "导入分享失败，请重试。",
                        "Share import failed. Try again.",
                    ))
                }
            }
        })
    });
    let show_progress = !import_success
        && !import_failed
        && import_err.is_none()
        && (import_loading
            || matches!(
                progress_stage.as_str(),
                "downloading"
                    | "installing"
                    | "committing"
                    | "uploading"
                    | "checking"
                    | "collecting"
            )
            || (import_loading && progress_pct.is_some()));
    if show_progress {
        let stage_text = stage_label(s, &progress_stage, "正在导入分享…", "Importing share…");
        root = root.child(progress_card(
            "share-import-progress",
            progress_pct,
            &stage_text,
            t,
            k,
        ));
    }
    if let Some(message) = import_err_final {
        root = root.child(
            row()
                .key("share-import-error")
                .w_full()
                .items_center()
                .gap(8.0)
                .px(10.0)
                .py(8.0)
                .radius(10.0)
                .fill(t.destructive_surface)
                .border(1.0, t.destructive)
                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.destructive))
                .child(
                    text(message)
                        .font(ty.sm)
                        .color(t.destructive_surface_foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    } else if let Some(result) = import_data.filter(|value| field_bool(value, "ok", true)) {
        let session_id = field_str(result, "sessionId");
        let mut card = col()
            .key("share-import-success")
            .w_full()
            .radius(12.0)
            .fill(t.surface)
            .border(1.0, t.success)
            .padding(14.0)
            .gap(6.0)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(badge(
                        &loc(s, "导入成功", "Imported"),
                        BadgeTone::Success,
                        t,
                    ))
                    .child(
                        text(loc(
                            s,
                            "分享内容已导入到当前工作区。",
                            "The shared conversation has been imported into this workspace.",
                        ))
                        .font(ty.sm)
                        .color(t.foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .wrap(),
                    ),
            );
        if !session_id.trim().is_empty() {
            card = card.child(
                text(loc(
                    s,
                    &format!("会话 ID：{}", session_id),
                    &format!("Session ID: {}", session_id),
                ))
                .font(ty.xs)
                .color(t.foreground_subtle)
                .truncate()
                .w_full(),
            );
        }
        root = root.child(card);
    }
    root
}
