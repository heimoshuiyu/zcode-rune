//! ZCode Phase 1 conversation timeline: welcome empty state, message rows
//! (user bubble, assistant Markdown, thinking, tool calls, errors), the demo
//! replay/rate bar, and the permission confirmation dock.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::f32::consts::PI;

use rune::{
    Align, Color, Cursor, Curve, Cx, Easing, El, Icon, Key, KeyEvent, LoopSpec, ScrollFade,
    ScrollSpec, Spring, SpringPair, TextStyle, Transition, Tx, col, el, row, spacer, text,
};
use rune_kit::{
    Kit, Markdown, MarkdownStyle, RollingText, ScrollBar, TextArea, TextAreaMetrics, TextInput,
};
use serde_json::Value;

use crate::bridge::BridgeMode;
use crate::i18n::Locale;
use crate::icons;
use crate::markdown_ext::{CodeComment, preprocess_markdown};
use crate::protocol::{
    ConversationRow, DemoConfigureParams, PERMISSION_FULL_ACCESS_OPTION_ID, PermissionOption,
    PermissionRequestPayload, UserInputOption, UserInputQuestion, UserInputRequest, WorkflowRun,
};
use crate::state::{AppState, LocalPromptEcho};
use crate::theme::ZCodeTokens;

const VIRTUAL_ROW_THRESHOLD: usize = 80;

// 说明：时间线外层不再挂 Rune 的 `.growth(GrowthSpec)`。
// 原因：`rune-core` 521264d3 的 `pace::V_MAX` 硬限速为 960 pt/s（约 450 tok/s 上限），
// 在高速流式模型下会导致可见高度与自动滚底严重滞后于已渲染完毕的正文（实测 1,000 tok/s
// 4,488 字在 1.92 s 全部收完，但 3.48 s 仍未滚到表格底部）。移除外层限速后保留
// `.whole_rows()`、`ScrollSpec::stick_bottom()` 与 Markdown `reveal_graphemes` 字形淡入。

fn locale_text(s: &AppState, en: &str, zh: &str) -> String {
    if matches!(s.locale, Locale::EnUs) {
        en.to_string()
    } else {
        zh.to_string()
    }
}

fn session_has_workflow_rows(s: &AppState, sid: &str) -> bool {
    s.rows(sid)
        .iter()
        .any(|row| row_workflow_meta(row).is_some())
}

fn session_uses_virtual_rows(s: &AppState, sid: &str) -> bool {
    visible_rows(s, sid).len() >= VIRTUAL_ROW_THRESHOLD && !session_has_workflow_rows(s, sid)
}

fn find_row_key(s: &AppState, sid: &str, row_id: i64) -> String {
    if session_uses_virtual_rows(s, sid) {
        format!("tl-vrow-{sid}-{row_id}")
    } else if let Some(lid) = s.matched_local_id_for_row(sid, row_id) {
        format!("u-{lid}")
    } else {
        format!("tl-row-{sid}-{row_id}")
    }
}

fn reveal_find_row(tx: &mut Tx, s: &AppState, sid: &str, row_id: i64) {
    tx.release_stick_bottom("timeline-scroll");
    tx.scroll_center_in_instant("timeline-scroll", find_row_key(s, sid, row_id));
}

const Z_LOGO_MONO_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 436 360" fill="none"><path d="M416.94 21L165.546 340H19L55.5693 293.581L138.137 190.103L138.141 190.098L233.312 68.0605L233.313 68.0615L270.394 21H416.94ZM282.514 293.771H390.497L354.052 339.998H207.856L220.612 323.807C235.554 304.84 258.368 293.771 282.514 293.771ZM227.134 21L220.756 29.0889C201.752 53.1885 172.752 67.252 142.061 67.252H43.9502L80.3965 21H227.134Z" stroke="currentColor" stroke-width="11" stroke-linejoin="round" fill="none"/></svg>"#;
static Z_LOGO_DARK: Icon = Icon::svg("zcode-z-dark", Z_LOGO_MONO_SVG);
static Z_LOGO_LIGHT: Icon = Icon::svg("zcode-z-light", Z_LOGO_MONO_SVG);
static TL_WRAP_ICON: Icon = Icon::svg(
    "tl-wrap-text",
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M3 12h15a3 3 0 1 1 0 6h-4"/><path d="m16 16-2 2 2 2"/><path d="M3 18h7"/></svg>"#,
);

thread_local! {
    static CODE_WRAP_OVERRIDES: RefCell<BTreeMap<String, bool>> = RefCell::new(BTreeMap::new());
}

/// Timeline view: welcome empty state when there is no active session or no
/// visible rows; otherwise the scrollable conversation (max-width 1152).
/// Whether the conversation pane is currently showing the empty draft welcome state.
pub fn is_draft_welcome(s: &AppState) -> bool {
    if s.has_pending_draft_send() {
        return false;
    }
    let sid = s.active_session_id.as_deref();
    let visible_count = sid.map(|id| visible_rows(s, id).len()).unwrap_or(0);
    let local_prompt_count = sid.map(|id| s.local_prompts_for(id).len()).unwrap_or(0);
    let loading_session = sid.is_some_and(|id| is_conversation_loading(s, id));
    (sid.is_none() || (visible_count == 0 && local_prompt_count == 0)) && !loading_session
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: &ZCodeTokens, k: &Kit) -> El {
    let demo = matches!(s.connection.mode, Some(BridgeMode::Demo))
        || s.connection
            .info
            .as_ref()
            .is_some_and(|info| info.is_demo());
    let sid = s.active_session_id.as_deref();
    let visible_count = sid.map(|id| visible_rows(s, id).len()).unwrap_or(0);
    let local_prompt_count = sid.map(|id| s.local_prompts_for(id).len()).unwrap_or(0);
    let loading_session = sid.is_some_and(|id| is_conversation_loading(s, id));
    let pending_draft = s.has_pending_draft_send();
    let draft_welcome = !pending_draft
        && (sid.is_none() || (visible_count == 0 && local_prompt_count == 0))
        && !loading_session;

    // 草稿欢迎态不撑满整列也不裁剪顶部，交由 conversation-panel 与输入区一起整体垂直居中，
    // 让 400px 水印在圆角卡片内自然铺开；有会话时保持 grow(1) + 硬裁剪避免滚入输入区。
    let mut root = col().key("timeline-root").w_full().min_h(0.0);
    if !draft_welcome {
        root = root.grow(1.0).clip_soft(0.0);
    } else {
        root = root.shrink_by(0.0);
    }
    // Keep the demo replay/rate bar only when a session is actually open;
    // the welcome/new-task state stays clean like the Live shell.
    let show_demo_bar = demo && (s.in_conversation_view() || visible_count > 0);
    if show_demo_bar {
        root = root.child(demo_bar(s, t));
    }
    let show_welcome =
        !pending_draft && (sid.is_none() || (visible_count == 0 && local_prompt_count == 0));
    if show_welcome {
        if loading_session {
            root = root.child(loading_view(s, t, k));
        } else {
            root = root.child(welcome_view(s, t, k));
        }
    } else {
        let list = if let Some(sid) = sid {
            active_rows(s, cx, sid, visible_count, t, k)
        } else {
            pending_draft_list(s, t)
        };
        // 时间线始终挂载为贴底视口；是否跟随由 Rune 的 Pinned 模式与用户滚动决定，
        // 不再随 streaming 标志在 default/stick_bottom 间切换（切换不会重新吸附）。
        let scroll = col()
            .key("timeline-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .clip_soft(0.0)
            .scroll(ScrollSpec::stick_bottom())
            .scroll_fade(
                ScrollFade::strength(16.0)
                    .linear()
                    .full_at(0.01)
                    .below_sticky()
                    .with_end(ScrollFade::strength(0.0)),
            )
            .on_at_bottom(|s: &mut AppState, at: bool| {
                s.timeline_at_bottom = at;
                if at {
                    s.timeline_far_from_bottom = false;
                }
            })
            .on_far_from_bottom(240.0, |s: &mut AppState, far: bool| {
                s.timeline_far_from_bottom = far;
            })
            .child(list)
            .scroll_bar(k);
        root = root.child(scroll);
        if !s.timeline_at_bottom
            && let Some(sid) = sid
        {
            root = root.child(back_to_bottom_lane(s, sid, t, k));
        }
    }
    if let Some(dock) = permission_dock(s, t) {
        root = root.child(dock);
    } else if let Some(dock) = user_input_dock(s, t, k) {
        root = root.child(dock);
    }
    if s.find_open {
        root = root.child(find_bar_host(s, t, k));
    }
    root
}

// ── Helpers ─────────────────────────────────────────────────────────────────

fn glyph(content: impl Into<String>, style: TextStyle, color: Color) -> El {
    let owned: String = content.into();
    text(owned).font(style).color(color)
}

fn selectable_text(content: impl Into<String>, style: TextStyle, color: Color) -> El {
    let owned: String = content.into();
    text(owned)
        .font(style)
        .color(color)
        .wrap()
        .wrap_anywhere()
        .selectable(true)
}

fn row_streaming(row: &ConversationRow) -> bool {
    if matches!(
        row.state.as_deref(),
        Some("complete" | "completed" | "failed" | "interrupted")
    ) {
        return false;
    }
    matches!(row.state.as_deref(), Some("streaming"))
        || matches!(row.status.as_deref(), Some("inputStreaming" | "running"))
}

fn compact_marker_payload(row: &ConversationRow) -> Option<&serde_json::Map<String, Value>> {
    if row.kind != "timelineMarker" {
        return None;
    }
    let marker = row.extra.get("marker")?.as_object()?;
    if marker.get("type").and_then(Value::as_str) == Some("compact") {
        Some(marker)
    } else {
        None
    }
}

fn is_visible_row(row: &ConversationRow) -> bool {
    match row.kind.as_str() {
        "turnHeader" | "turnFooter" | "hookInvocation" => false,
        "timelineMarker" => compact_marker_payload(row).is_some(),
        "userInput" => !row.text_str().trim().is_empty(),
        "assistantText" => {
            !row.text_str().is_empty()
                || row_streaming(row)
                || matches!(row.state.as_deref(), Some("failed" | "interrupted"))
        }
        "reasoning" => {
            !row.text_str().trim().is_empty()
                || row_streaming(row)
                || matches!(row.state.as_deref(), Some("streaming"))
        }
        "toolCall" | "error" | "subagent" | "unreadable" => true,
        "artifact" => row
            .display_name
            .as_deref()
            .is_some_and(|name| !name.trim().is_empty()),
        _ => true,
    }
}

#[derive(Clone, Debug)]
struct WorkflowLaunchRef {
    run_id: String,
    name: String,
    description: Option<String>,
    path: Option<String>,
}

fn map_str(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(raw) = obj.get(*key).and_then(Value::as_str) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn extra_str(extra: &BTreeMap<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(raw) = extra.get(*key).and_then(Value::as_str) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn fallback_workflow_name(row: &ConversationRow) -> String {
    let raw = row.text_str().trim();
    if raw.is_empty() {
        String::new()
    } else {
        raw.chars().take(80).collect()
    }
}

/// Extract workflow launch metadata from a row: the nested `workflowLaunch`
/// object/string, a top-level `runId`/`workflowRunId` association, or an
/// explicit `kind == "workflowLaunch"` row.
fn row_workflow_meta(row: &ConversationRow) -> Option<WorkflowLaunchRef> {
    let fallback_name = fallback_workflow_name(row);
    if let Some(launch) = row.extra.get("workflowLaunch") {
        if let Some(obj) = launch.as_object() {
            let run_id = map_str(obj, &["runId", "workflowRunId", "id"]).unwrap_or_default();
            let name = map_str(obj, &["name", "title"]).unwrap_or_else(|| fallback_name.clone());
            let description = map_str(obj, &["description", "summary"]);
            let path = map_str(obj, &["path", "file"]);
            return Some(WorkflowLaunchRef {
                run_id,
                name,
                description,
                path,
            });
        }
        if let Some(raw) = launch.as_str() {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return Some(WorkflowLaunchRef {
                    run_id: trimmed.to_string(),
                    name: fallback_name,
                    description: None,
                    path: None,
                });
            }
        }
    }
    if let Some(workflow) = row.extra.get("workflow").and_then(Value::as_object) {
        let run_id = map_str(workflow, &["runId", "workflowRunId", "id"]).unwrap_or_default();
        if !run_id.is_empty() {
            let name = map_str(workflow, &["name", "title"])
                .or_else(|| extra_str(&row.extra, &["workflowName", "name", "title"]))
                .unwrap_or_else(|| fallback_name.clone());
            let description = map_str(workflow, &["description", "summary"])
                .or_else(|| extra_str(&row.extra, &["description", "summary"]));
            let path =
                map_str(workflow, &["path", "file"]).or_else(|| extra_str(&row.extra, &["path"]));
            return Some(WorkflowLaunchRef {
                run_id,
                name,
                description,
                path,
            });
        }
    }
    if let Some(run_id) = extra_str(&row.extra, &["runId", "workflowRunId"]) {
        let name = extra_str(&row.extra, &["workflowName", "name", "title"])
            .unwrap_or_else(|| fallback_name.clone());
        let description = extra_str(&row.extra, &["description", "summary"]);
        let path = extra_str(&row.extra, &["path"]);
        return Some(WorkflowLaunchRef {
            run_id,
            name,
            description,
            path,
        });
    }
    if row.kind == "workflowLaunch" {
        let run_id = extra_str(&row.extra, &["id"]).unwrap_or_default();
        let name = extra_str(&row.extra, &["workflowName", "name", "title"])
            .unwrap_or_else(|| fallback_name.clone());
        let description = extra_str(&row.extra, &["description", "summary"]);
        let path = extra_str(&row.extra, &["path", "file"]);
        return Some(WorkflowLaunchRef {
            run_id,
            name,
            description,
            path,
        });
    }
    None
}

fn visible_rows<'a>(s: &'a AppState, sid: &str) -> Vec<&'a ConversationRow> {
    let rows = s.rows(sid);
    let mut visible_run_ids: Vec<String> = Vec::new();
    for row in rows {
        if is_visible_row(row) {
            if let Some(meta) = row_workflow_meta(row) {
                if !meta.run_id.is_empty() && !visible_run_ids.contains(&meta.run_id) {
                    visible_run_ids.push(meta.run_id);
                }
            }
        }
    }
    let mut out = Vec::new();
    for row in rows {
        if is_visible_row(row) {
            out.push(row);
            continue;
        }
        // A turnHeader carrying workflowLaunch normally only supplies metadata;
        // show it as a workflow-only row when no other visible row carries the run.
        if row.is_turn_header() {
            if let Some(meta) = row_workflow_meta(row) {
                let need = meta.run_id.is_empty() || !visible_run_ids.contains(&meta.run_id);
                if need {
                    out.push(row);
                }
            }
        }
    }
    out
}

fn nth_visible_row<'a>(s: &'a AppState, sid: &str, index: usize) -> Option<&'a ConversationRow> {
    s.rows(sid).iter().filter(|r| is_visible_row(r)).nth(index)
}

// ── Active conversation ─────────────────────────────────────────────────────

fn load_older_button(s: &AppState, sid: &str, loading: bool, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let label = if loading {
        locale_text(s, "Loading earlier messages…", "正在加载更早消息…")
    } else {
        locale_text(s, "Load earlier messages", "加载更早消息")
    };
    let mut row_el = row()
        .key("timeline-load-older")
        .role("button")
        .label(label.clone())
        .help(label.clone())
        .shrink()
        .h(28.0)
        .px(10.0)
        .items_center()
        .justify_center()
        .gap(6.0)
        .radius(t.radius_md)
        .fill(Color::TRANSPARENT)
        .child(if loading {
            rune_kit::Loader::new()
                .size(14.0)
                .color(t.foreground_subtle)
                .period(1.0)
                .essential(true)
                .build(k)
        } else {
            icons::icon_el(&icons::CHEVRON_UP, 14.0, t.foreground_subtle)
        })
        .child(glyph(label, ty.sm_medium, t.foreground_subtle));
    if !loading {
        let sid_click = sid.to_string();
        row_el = row_el
            .cursor(Cursor::Pointer)
            .hover_fill(t.hover)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.request_load_older(&sid_click);
                tx.instant();
            });
    }
    row()
        .key("timeline-load-older-lane")
        .w_full()
        .shrink()
        .items_center()
        .justify_center()
        .py(2.0)
        .child(row_el)
}

fn timeline_list(t: &ZCodeTokens) -> El {
    col()
        .key("timeline-list")
        .w_full()
        .max_w(t.content_max_width)
        .self_center()
        .px(t.conversation_inset)
        .pt(24.0)
        .pb(24.0)
        .gap(t.row_gap)
        .selectable(true)
        .selection_group(true)
        .on_selection_change(|_s: &mut AppState, change, tx: &mut Tx| {
            if !change.dragging() && change.selection().is_some_and(|sel| !sel.text().is_empty()) {
                tx.release_stick_bottom("timeline-scroll");
            }
        })
}

/// 草稿首条消息在 `sessions.create` 确认前就使用与会话完全相同的 scroll/list/row 结构，
/// 这样会话提升时无需重建或重新挂载节点，飞行动画和布局 spring 可以继续运行。
fn pending_draft_list(s: &AppState, t: &ZCodeTokens) -> El {
    let mut list = timeline_list(t).whole_rows();
    for echo in s.draft_local_prompts() {
        list = list.child(pending_user_row(echo, t));
    }
    list
}

fn active_rows(
    s: &AppState,
    cx: &mut Cx<AppState>,
    sid: &str,
    visible_count: usize,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let mut list = timeline_list(t);
    let session_error = session_error_text(s, sid);
    let local_prompts = s.local_prompts_for(sid);
    // Workflow rows need the view context (`Cx`) to call `workflow::view_run`
    // with interactive node handlers; render them through the direct path even
    // in very long sessions (their counts are small in practice). Long
    // sessions keep the virtual stack mounted while optimistic prompt echoes
    // ride in a sibling growth tail, so sending never flips virtualization off
    // and re-mounts every existing row.
    let has_workflow_rows = session_has_workflow_rows(s, sid);
    let has_more = s.snapshot(sid).is_some_and(|snap| snap.rows.has_more);
    if has_more {
        list = list.child(load_older_button(s, sid, s.loading_older, t, k));
    }

    if visible_count >= VIRTUAL_ROW_THRESHOLD && !has_workflow_rows {
        let sid_key = sid.to_string();
        let sid_build = sid.to_string();
        let tokens = *t;
        let kit = k.clone();
        let stack = col()
            .key("timeline-virtual")
            .w_full()
            .gap(t.row_gap)
            .whole_rows()
            .virtual_rows(
                visible_count,
                96.0,
                move |st: &AppState, i: usize| {
                    let rid = nth_visible_row(st, &sid_key, i)
                        .map(|r| r.row_id)
                        .unwrap_or(-1);
                    Cow::Owned(format!("tl-vrow-{}-{}", sid_key, rid))
                },
                move |st: &AppState, i: usize| match nth_visible_row(st, &sid_build, i) {
                    Some(row) => row_view_static(st, &sid_build, row, &tokens, &kit),
                    None => el().key(format!("tl-missing-{i}")).w_full().h(0.0),
                },
            );
        list = list.child(stack);
        if !local_prompts.is_empty() {
            let mut tail = col()
                .key("timeline-virtual-tail")
                .w_full()
                .gap(t.row_gap)
                .whole_rows();
            for echo in &local_prompts {
                tail = tail.child(pending_user_row(*echo, t));
            }
            list = list.child(tail);
        }
    } else {
        list = list.whole_rows();
        let mut rendered_workflows: Vec<String> = Vec::new();
        for row in visible_rows(s, sid) {
            let workflow = row_workflow_meta(row).filter(|meta| {
                let key = if meta.run_id.is_empty() {
                    format!("row-{}", row.row_id)
                } else {
                    meta.run_id.clone()
                };
                if rendered_workflows.iter().any(|seen| seen == &key) {
                    false
                } else {
                    rendered_workflows.push(key);
                    true
                }
            });
            list = list.child(row_view(s, &mut *cx, sid, row, t, k, workflow.as_ref()));
        }
        for echo in &local_prompts {
            list = list.child(pending_user_row(*echo, t));
        }
    }

    if let Some(message) = session_error {
        list = list.child(error_line(message, "session", t));
    }
    list
}

fn row_view(
    s: &AppState,
    cx: &mut Cx<AppState>,
    sid: &str,
    row: &ConversationRow,
    t: &ZCodeTokens,
    k: &Kit,
    workflow: Option<&WorkflowLaunchRef>,
) -> El {
    build_row(s, Some(cx), sid, row, t, k, workflow)
}

fn row_view_static(s: &AppState, sid: &str, row: &ConversationRow, t: &ZCodeTokens, k: &Kit) -> El {
    build_row(s, None, sid, row, t, k, None)
}

fn build_row(
    s: &AppState,
    mut cx: Option<&mut Cx<AppState>>,
    sid: &str,
    row: &ConversationRow,
    t: &ZCodeTokens,
    k: &Kit,
    workflow: Option<&WorkflowLaunchRef>,
) -> El {
    let workflow_el = workflow
        .and_then(|meta| workflow_section(s, cx.as_deref_mut(), sid, row.row_id, meta, t, k));
    let base: Option<El> = match row.kind.as_str() {
        "turnHeader" | "turnFooter" => None,
        "timelineMarker" => Some(timeline_marker_row(s, sid, row, t)),
        "workflowLaunch" => {
            if !row.text_str().trim().is_empty() {
                Some(user_row(s, sid, row, t))
            } else if workflow_el.is_some() {
                None
            } else {
                Some(fallback_row(s, sid, row, t))
            }
        }
        "userInput" => Some(user_row(s, sid, row, t)),
        "assistantText" => Some(assistant_row(s, sid, row, t, k)),
        "reasoning" => Some(reasoning_row(s, sid, row, t, k)),
        "toolCall" => Some(tool_row(s, sid, row, t, k)),
        "error" => {
            let message = value_message_opt(row.error.as_ref())
                .or_else(|| {
                    let txt = row.text_str().trim();
                    (!txt.is_empty()).then(|| txt.to_string())
                })
                .unwrap_or_else(|| {
                    if matches!(s.locale, Locale::EnUs) {
                        "Request failed".to_string()
                    } else {
                        "请求失败".to_string()
                    }
                });
            Some(error_line(
                message,
                &format!("row-{}-{}", sid, row.row_id),
                t,
            ))
        }
        _ => Some(fallback_row(s, sid, row, t)),
    };
    match (base, workflow_el) {
        (Some(base), Some(wf)) => col()
            .key(format!("tl-row-group-{}-{}", sid, row.row_id))
            .w_full()
            .gap(12.0)
            .child(base)
            .child(wf),
        (Some(base), None) => base,
        (None, Some(wf)) => wf,
        (None, None) => el()
            .key(format!("tl-row-empty-{}-{}", sid, row.row_id))
            .w_full(),
    }
}

fn timeline_marker_row(s: &AppState, sid: &str, row: &ConversationRow, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let Some(marker) = compact_marker_payload(row) else {
        return el()
            .key(format!("tl-marker-{}-{}", sid, row.row_id))
            .w_full();
    };
    let before = marker.get("tokensBefore").and_then(json_u64);
    let after = marker.get("tokensAfter").and_then(json_u64);
    let label = match (before, after) {
        (Some(before), Some(after)) => format!("{before} → {after}"),
        (Some(before), None) => format!("{before} → …"),
        (None, Some(after)) => format!("… → {after}"),
        (None, None) => match s.locale {
            Locale::EnUs => "Context compacted".to_string(),
            Locale::ZhCn => "上下文已压缩".to_string(),
        },
    };
    rune::row()
        .key(format!("tl-marker-{}-{}", sid, row.row_id))
        .w_full()
        .items_center()
        .gap(8.0)
        .role("separator")
        .label(label.clone())
        .child(el().h(1.0).grow(1.0).shrink().min_w(0.0).fill(t.border))
        .child(glyph(label, ty.sm, t.foreground_subtlest))
        .child(el().h(1.0).grow(1.0).shrink().min_w(0.0).fill(t.border))
}

// ── Dynamic workflow embedding ──────────────────────────────────────────────

fn workflow_section(
    s: &AppState,
    cx: Option<&mut Cx<AppState>>,
    sid: &str,
    row_id: i64,
    meta: &WorkflowLaunchRef,
    t: &ZCodeTokens,
    k: &Kit,
) -> Option<El> {
    let run = if meta.run_id.is_empty() {
        None
    } else {
        s.workflow_by_id(&meta.run_id)
    };
    if let Some(run) = run {
        if let Some(cx_ref) = cx {
            return Some(super::workflow::view_run(s, cx_ref, t, k, run));
        }
    }
    Some(workflow_placeholder_card(s, sid, row_id, meta, run, t))
}

fn workflow_placeholder_card(
    s: &AppState,
    sid: &str,
    row_id: i64,
    meta: &WorkflowLaunchRef,
    run: Option<&WorkflowRun>,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let en = matches!(s.locale, Locale::EnUs);
    let fallback_title = if en {
        "Dynamic workflow".to_string()
    } else {
        "动态工作流".to_string()
    };
    let title = if !meta.name.trim().is_empty() {
        meta.name.clone()
    } else if let Some(run) = run {
        if !run.title.trim().is_empty() {
            run.title.clone()
        } else {
            fallback_title
        }
    } else {
        fallback_title
    };
    let run_id = if !meta.run_id.is_empty() {
        meta.run_id.clone()
    } else {
        run.map(|r| r.id.clone()).unwrap_or_default()
    };
    let action_label = if run.is_some() {
        if en {
            "Open workflow".to_string()
        } else {
            "查看工作流".to_string()
        }
    } else if run_id.is_empty() {
        if en {
            "Load workflows".to_string()
        } else {
            "加载工作流".to_string()
        }
    } else if en {
        "View workflow".to_string()
    } else {
        "查看工作流".to_string()
    };

    let subtitle = if let Some(run) = run {
        let status = if run.status.is_empty() {
            "pending"
        } else {
            run.status.as_str()
        };
        let mut parts: Vec<String> = Vec::new();
        if !run_id.is_empty() {
            parts.push(run_id.clone());
        }
        parts.push(format!("{}/{}", run.completed_nodes(), run.nodes.len()));
        parts.push(status.to_string());
        parts.join(" · ")
    } else {
        let mut parts: Vec<String> = Vec::new();
        if let Some(desc) = meta
            .description
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            parts.push(desc.to_string());
        }
        if let Some(path) = meta
            .path
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            parts.push(path.to_string());
        }
        if !run_id.is_empty() {
            parts.push(run_id.clone());
        }
        parts.join(" · ")
    };

    let mut card = col()
        .key(format!("tl-workflow-pending-{sid}-{row_id}"))
        .w_full()
        .fill(t.card)
        .border(1.0, t.border)
        .radius(t.radius_xl)
        .px(12.0)
        .py(10.0)
        .gap(6.0)
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("{title} · {action_label}"));
    if let Some(run) = run {
        let run_id_click = run.id.clone();
        card = card.on_press(move |s: &mut AppState| {
            let _ = s.select_workflow(&run_id_click);
        });
    } else {
        let session_id = sid.to_string();
        let workspace = s.session_workspace(sid);
        let run_id_click = run_id.clone();
        card = card.on_press(move |s: &mut AppState| {
            if !run_id_click.is_empty() {
                let _ = s.request_workflow_get_run(
                    &run_id_click,
                    Some(session_id.clone()),
                    workspace.clone(),
                );
            } else {
                let _ = s.request_workflow_list_runs(Some(session_id.clone()), workspace.clone());
            }
        });
    }

    let top = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(icons::icon_el(&icons::TARGET, t.icon_size_default, t.foreground_subtle).shrink())
        .child(
            glyph(title, ty.base_medium, t.foreground)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            row()
                .key(format!("tl-workflow-pending-action-{sid}-{row_id}"))
                .h(24.0)
                .shrink()
                .px(8.0)
                .radius(t.radius_sm)
                .center_y()
                .fill(t.surface)
                .border(1.0, t.border)
                .child(glyph(action_label, ty.sm_medium, t.foreground_subtle)),
        );
    card = card.child(top);
    if !subtitle.is_empty() {
        card = card.child(
            glyph(subtitle, ty.sm, t.foreground_subtle)
                .w_full()
                .truncate(),
        );
    }
    card
}

fn find_row_highlight(s: &AppState, row: &ConversationRow) -> Option<bool> {
    if !s.find_open {
        return None;
    }
    let query = s.find_query.text.trim();
    if query.is_empty() || !matches!(row.kind.as_str(), "userInput" | "assistantText") {
        return None;
    }
    let hay = row.text_str().to_lowercase();
    if hay.contains(&query.to_lowercase()) {
        Some(s.find_scroll_row == Some(row.row_id))
    } else {
        None
    }
}

fn apply_find_highlight(mut el: El, s: &AppState, row: &ConversationRow, t: &ZCodeTokens) -> El {
    if let Some(active) = find_row_highlight(s, row) {
        el = el
            .fill(t.brand.alpha(if active { 0.12 } else { 0.055 }))
            .radius(t.radius_md);
    }
    el
}

fn turn_action_button(
    key: String,
    label: String,
    icon: &'static Icon,
    color: Color,
    enabled: bool,
    t: &ZCodeTokens,
) -> El {
    let mut button = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .help(label)
        .size(24.0, 24.0)
        .center()
        .radius(6.0)
        .fill(Color::TRANSPARENT)
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.10, Easing::EASE_OUT),
        )
        .press_motion(
            Curve::tween(0.06, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .child(icons::icon_el(icon, 14.0, color));
    if enabled {
        button = button
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .hover_fill(t.hover)
            .press_fill(t.selected);
    } else {
        button = button.opacity(0.45);
    }
    button
}

fn turn_copy_button(s: &AppState, copy_key: String, text: String, t: &ZCodeTokens) -> El {
    let label = s.tr("chat.message.copy");
    let enabled = !text.is_empty();
    let copied = s.is_copied(&copy_key);
    let glyph_el = if copied {
        icons::icon_el(&icons::CHECK, 14.0, t.success)
            .key("tick")
            .transition(
                Transition::asymmetric(
                    Transition::scale(0.7)
                        .combined(Transition::opacity())
                        .allow_small_scale(),
                    Transition::none(),
                )
                .springs(SpringPair::new(Spring::new(0.15, 0.0), Spring::NONE)),
            )
    } else {
        icons::icon_el(&icons::COPY, 14.0, t.foreground_subtle)
            .key("copy-glyph")
            .transition(Transition::none())
    };
    let mut button = row()
        .key(copy_key.clone())
        .role("button")
        .label(label.clone())
        .help(label)
        .size(24.0, 24.0)
        .center()
        .radius(6.0)
        .fill(Color::TRANSPARENT)
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.10, Easing::EASE_OUT),
        )
        .press_motion(
            Curve::tween(0.06, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .child(glyph_el);
    if enabled {
        let key_copy = copy_key.clone();
        let text_copy = text.clone();
        button = button
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .hover_fill(t.hover)
            .press_fill(t.selected)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                tx.copy(text_copy.clone());
                s.mark_copied(key_copy.clone());
                tx.wake_after(std::time::Duration::from_secs(2));
            });
    } else {
        button = button.opacity(0.45);
    }
    button
}

fn row_files_reverted(row: &ConversationRow) -> bool {
    row.extra
        .get("fileChanges")
        .and_then(|changes| changes.get("state"))
        .and_then(Value::as_str)
        == Some("reverted")
}

fn rewind_action_button(
    s: &AppState,
    sid: &str,
    row: &ConversationRow,
    t: &ZCodeTokens,
) -> Option<El> {
    if !row.can_rewind_files() || row_files_reverted(row) {
        return None;
    }
    let entity_id = row.entity_id()?.to_string();
    let label = locale_text(s, "Undo", "撤销");
    let button = turn_action_button(
        format!("tl-rewind-{sid}-{}", row.row_id),
        label,
        &icons::UNDO_2,
        t.foreground_subtle,
        true,
        t,
    );
    let sid_owned = sid.to_string();
    let row_id = row.row_id;
    Some(button.on_press(move |s: &mut AppState, tx: &mut Tx| {
        s.request_rewind_files(&sid_owned, row_id, &entity_id);
        tx.instant();
    }))
}

fn relative_time_label(created_at: i64, locale: Locale) -> Option<String> {
    if created_at <= 0 {
        return None;
    }
    let diff = (crate::state::now_ms() - created_at).max(0) / 1000;
    let en = matches!(locale, Locale::EnUs);
    Some(if diff < 60 {
        if en {
            "just now".to_string()
        } else {
            "刚刚".to_string()
        }
    } else if diff < 3600 {
        let mins = diff / 60;
        if en {
            format!("{mins}m ago")
        } else {
            format!("{mins} 分钟前")
        }
    } else if diff < 86400 {
        let hours = diff / 3600;
        if en {
            format!("{hours}h ago")
        } else {
            format!("{hours} 小时前")
        }
    } else {
        let days = diff / 86400;
        if en {
            format!("{days}d ago")
        } else {
            format!("{days} 天前")
        }
    })
}

fn turn_assistant_rows(
    s: &AppState,
    sid: &str,
    row_id: i64,
) -> Option<(Vec<ConversationRow>, bool)> {
    let rows = s.rows(sid);
    let index = rows.iter().position(|row| row.row_id == row_id)?;
    let mut start = index;
    while start > 0 && rows[start - 1].kind != "userInput" {
        start -= 1;
    }
    while start > 0 && rows[start - 1].kind == "userInput" {
        start -= 1;
    }
    let mut end = index + 1;
    while end < rows.len() && rows[end].kind != "userInput" {
        end += 1;
    }
    let mut assistant_texts: Vec<ConversationRow> = rows[start..end]
        .iter()
        .filter(|row| row.kind == "assistantText")
        .cloned()
        .collect();
    let is_last = assistant_texts
        .last()
        .is_some_and(|row| row.row_id == row_id);
    if !is_last {
        assistant_texts.clear();
    }
    Some((assistant_texts, is_last))
}

fn is_last_completed_assistant_row(s: &AppState, sid: &str, row: &ConversationRow) -> bool {
    if row.kind != "assistantText" || !row.is_complete() || row.is_failed() {
        return false;
    }
    turn_assistant_rows(s, sid, row.row_id).is_some_and(|(_, is_last)| is_last)
}

fn assistant_copy_text(s: &AppState, sid: &str, row_id: i64) -> String {
    let Some((rows, _)) = turn_assistant_rows(s, sid, row_id) else {
        return String::new();
    };
    let parts: Vec<&str> = rows
        .iter()
        .map(|row| row.text_str().trim())
        .filter(|text| !text.is_empty())
        .collect();
    parts.join("\n\n")
}

fn assistant_turn_actions(s: &AppState, sid: &str, row: &ConversationRow, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let copy_text = assistant_copy_text(s, sid, row.row_id);
    let copy_key = format!("tl-copy-assistant-{sid}-{}", row.row_id);
    let mut actions = rune::row()
        .key(format!("tl-assistant-actions-{sid}-{}", row.row_id))
        .items_center()
        .gap(2.0)
        .group_opacity(0.0, 1.0)
        .child(turn_copy_button(s, copy_key, copy_text, t));
    if row.can_fork() {
        if let Some(entity_id) = row.entity_id() {
            let label = locale_text(s, "Fork", "分叉");
            let fork_btn = turn_action_button(
                format!("tl-fork-{sid}-{}", row.row_id),
                label,
                &icons::GIT_BRANCH,
                t.foreground_subtle,
                true,
                t,
            );
            let sid_owned = sid.to_string();
            let row_id = row.row_id;
            let entity_owned = entity_id.to_string();
            actions = actions.child(fork_btn.on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.request_fork_row(&sid_owned, row_id, &entity_owned);
                tx.instant();
            }));
        }
    }
    let mut undo_added = false;
    if let Some(undo) = rewind_action_button(s, sid, row, t) {
        actions = actions.child(undo);
        undo_added = true;
    }
    if !undo_added {
        if let Some(header) = s
            .rows(sid)
            .iter()
            .find(|candidate| candidate.kind == "turnHeader" && candidate.turn_id == row.turn_id)
        {
            if let Some(undo) = rewind_action_button(s, sid, header, t) {
                actions = actions.child(undo);
            }
        }
    }
    if let Some(label) = relative_time_label(row.created_at, s.locale) {
        actions = actions.child(rune::row().pl(4.0).child(glyph(
            label,
            ty.sm,
            t.foreground_subtle,
        )));
    }
    actions
}

fn user_row(s: &AppState, sid: &str, row: &ConversationRow, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let matched_lid = s.matched_local_id_for_row(sid, row.row_id);
    let bubble_key = if matched_lid.is_some() {
        "bubble".to_string()
    } else {
        format!("tl-user-bubble-{}-{}", sid, row.row_id)
    };
    let bubble = col()
        .key(bubble_key)
        .max_w(t.user_bubble_max_width)
        .shrink()
        .min_w(0.0)
        .fill(t.user_message_bubble)
        .corners([
            t.user_bubble_radius,
            t.user_bubble_top_right_radius,
            t.user_bubble_radius,
            t.user_bubble_radius,
        ])
        .px(t.user_bubble_padding_x)
        .py(t.user_bubble_padding_y)
        .child(
            text(row.text_str().to_string())
                .font(ty.base)
                .color(t.foreground)
                .wrap()
                .wrap_anywhere()
                .selectable(true),
        );
    let row_key = if let Some(lid) = matched_lid {
        format!("u-{lid}")
    } else {
        format!("tl-row-{}-{}", sid, row.row_id)
    };
    let mut actions = rune::row()
        .key(format!("tl-user-actions-{sid}-{}", row.row_id))
        .items_center()
        .gap(2.0)
        .group_opacity(0.0, 1.0)
        .child(turn_copy_button(
            s,
            format!("tl-copy-user-{sid}-{}", row.row_id),
            row.text_str().to_string(),
            t,
        ));
    if row.can_edit() {
        if let Some(entity_id) = row.entity_id() {
            let label = s.tr("chat.message.edit");
            let edit_btn = turn_action_button(
                format!("tl-edit-user-{sid}-{}", row.row_id),
                label,
                &icons::PENCIL,
                t.foreground_subtle,
                true,
                t,
            );
            let sid_owned = sid.to_string();
            let row_id = row.row_id;
            let entity_owned = entity_id.to_string();
            let text_owned = row.text_str().to_string();
            actions = actions.child(edit_btn.on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.start_editing_row(&sid_owned, row_id, entity_owned.clone(), text_owned.clone());
                tx.focus("composer-input", false);
            }));
        }
    }
    let mut row_el = col()
        .key(row_key)
        .w_full()
        .items_end()
        .hover_group()
        .gap(2.0)
        .child(bubble)
        .child(actions);
    row_el = apply_find_highlight(row_el, s, row, t);
    if matched_lid.is_some() {
        row_el = row_el
            .joined_row_face("bubble")
            .fold_glide(Spring::new(0.36, 0.0))
            .fold_feather(12.0);
    } else {
        row_el = row_el.arrives_whole();
    }
    row_el
}

/// Optimistic user bubble shown from the instant the composer submits until the
/// server's matching `userInput` row reconciles with it by reusing the same keys.
fn pending_user_row(echo: &LocalPromptEcho, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let mut bubble = col()
        .key("bubble")
        .max_w(t.user_bubble_max_width)
        .shrink()
        .min_w(0.0)
        .fill(t.user_message_bubble)
        .corners([
            t.user_bubble_radius,
            t.user_bubble_top_right_radius,
            t.user_bubble_radius,
            t.user_bubble_radius,
        ])
        .px(t.user_bubble_padding_x)
        .py(t.user_bubble_padding_y)
        .gap(4.0);
    if !echo.text.trim().is_empty() {
        bubble = bubble.child(
            text(echo.text.clone())
                .font(ty.base)
                .color(t.foreground)
                .wrap()
                .wrap_anywhere()
                .selectable(true),
        );
    }
    for name in &echo.attachment_names {
        bubble = bubble.child(
            text(name.clone())
                .font(ty.caption)
                .color(t.foreground_subtle)
                .truncate(),
        );
    }
    col()
        .key(format!("u-{}", echo.local_id))
        .w_full()
        .items_end()
        .hover_group()
        .gap(2.0)
        .joined_row_face("bubble")
        .fold_glide(Spring::new(0.36, 0.0))
        .fold_feather(12.0)
        .child(bubble)
        .child(
            el().key(format!("tl-pending-actions-{}", echo.local_id))
                .h(24.0),
        )
}

fn shimmer_text(s: &AppState, words: &str, font: TextStyle, weak: Color, strong: Color) -> El {
    if s.settings.reduced_motion {
        return text(words.to_owned()).font(font).color(strong);
    }
    let width = rune::text::measure(words, &[], font, None).0.max(1.0);
    let band_width = (width * 0.45).clamp(24.0, 120.0);
    let soft = band_width * 0.35;
    let period = 1.8_f64;
    let x0 = -band_width;
    let x1 = width;
    let a = x0 / band_width;
    let c = x1 / band_width;
    let spec = |from: f32, to: f32| {
        LoopSpec::slide(period, [from, 0.0], [to, 0.0])
            .easing(Easing::LINEAR)
            .fps(30.0)
    };
    let copy = el()
        .absolute(0.0, 0.0)
        .w(band_width)
        .h_full()
        .transition(Transition::none())
        .instant_changes()
        .looping(spec(-a, -c))
        .child(
            text(words.to_owned())
                .font(font)
                .color(strong)
                .absolute(0.0, 0.0),
        );
    let mask = el()
        .key("sheen")
        .absolute(0.0, 0.0)
        .w(band_width)
        .h_full()
        .clip_fade_x(soft)
        .transition(Transition::none())
        .instant_changes()
        .looping(spec(a, c))
        .child(copy);
    row()
        .child(text(words.to_owned()).font(font).color(weak))
        .child(mask)
}

fn active_session_running(s: &AppState, sid: &str) -> bool {
    if s.is_session_streaming(sid) {
        return true;
    }
    if s.pending_send
        .as_ref()
        .and_then(|pending| pending.session_id.as_deref())
        == Some(sid)
    {
        return true;
    }
    let Some(session) = s.session_by_id(sid) else {
        return false;
    };
    match session.phase.as_deref() {
        Some(phase) => matches!(phase, "prewarming" | "running"),
        None => matches!(
            session.status.as_deref(),
            Some("running" | "streaming" | "busy" | "in_progress" | "working")
        ),
    }
}

fn back_to_bottom_lane(s: &AppState, sid: &str, t: &ZCodeTokens, k: &Kit) -> El {
    let label = match s.locale {
        Locale::EnUs => "Back to bottom",
        Locale::ZhCn => "回到最新",
    };
    let mut button = row()
        .key("timeline-back-to-bottom")
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .size(32.0, 32.0)
        .center()
        .radius(t.radius_full)
        .fill(t.input)
        .border(0.5, t.input_border)
        .shadow(
            2.0,
            8.0,
            Color::BLACK.alpha(if t.mode.is_dark() { 0.30 } else { 0.10 }),
        )
        .shadow(
            1.0,
            2.0,
            Color::BLACK.alpha(if t.mode.is_dark() { 0.20 } else { 0.05 }),
        )
        .hover_fill(t.hover)
        .hover_border(t.input_border_hover)
        .press_fill(t.selected)
        .press_scale(0.96)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            tx.animated();
            tx.scroll_to_bottom("timeline-scroll");
            s.timeline_at_bottom = true;
            s.timeline_far_from_bottom = false;
        });
    if active_session_running(s, sid) {
        button = button.child(
            rune_kit::Loader::new()
                .size(32.0)
                .color(t.foreground_subtle)
                .period(1.0)
                .essential(true)
                .build(k)
                .absolute(0.0, 0.0)
                .a11y_hidden(),
        );
    }
    button = button.child(icons::icon_el(&icons::ARROW_DOWN, 16.0, t.foreground));
    let button = k.apply_interaction_motion(k.focus_ring(button, 1.5, -1.5));
    row()
        .key("timeline-back-to-bottom-lane")
        .pin(Some(0.0), None, Some(0.0), Some(12.0))
        .w_full()
        .justify_center()
        .items_center()
        .transition(Transition::offset(0.0, 4.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.15, Easing::ENTER),
            Curve::tween(0.11, Easing::EXIT),
        )
        .child(button)
}

fn terminal_invocation(row: &ConversationRow) -> Option<(String, Option<String>)> {
    let value = tool_input_value(row)?;
    match value {
        Value::Object(map) => {
            let command = map
                .get("command")
                .or_else(|| map.get("cmd"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())?
                .to_string();
            let cwd = ["cwd", "workdir", "workingDirectory", "working_directory"]
                .iter()
                .find_map(|key| {
                    map.get(*key)
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(ToOwned::to_owned)
                });
            Some((command, cwd))
        }
        Value::String(raw) => {
            let trimmed = raw.trim();
            (!trimmed.is_empty()).then(|| (trimmed.to_string(), None))
        }
        _ => None,
    }
}

fn assistant_markdown_style(t: &ZCodeTokens, k: &Kit) -> MarkdownStyle {
    MarkdownStyle::from_kit(k)
        .text(t.foreground)
        .muted(t.foreground_subtle)
        .body_font(TextStyle::new(14.0, 400.0).lh(24.5))
        .heading_font(1, TextStyle::new(18.0, 600.0).lh(27.0))
        .heading_font(2, TextStyle::new(16.0, 600.0).lh(24.0))
        .heading_font(3, TextStyle::new(14.0, 600.0).lh(21.0))
        .heading_font(4, TextStyle::new(14.0, 600.0).lh(21.0))
        .heading_font(5, TextStyle::new(14.0, 500.0).lh(21.0))
        .heading_font(6, TextStyle::new(14.0, 400.0).lh(21.0))
        .code_block(t.card, t.border)
        .code_block_radius(12.0)
        .code_scroll_bar(rune_kit::ScrollBarStyle::from_kit(k))
        .text_width((t.content_max_width - 2.0 * t.conversation_inset).max(0.0))
}

fn row_wrap_overrides(sid: &str, row_id: i64) -> BTreeMap<usize, bool> {
    let prefix = format!("{sid}:{row_id}:");
    CODE_WRAP_OVERRIDES.with(|map| {
        map.borrow()
            .iter()
            .filter_map(|(key, wrapped)| {
                key.strip_prefix(&prefix)
                    .and_then(|index| index.parse::<usize>().ok())
                    .map(|index| (index, *wrapped))
            })
            .collect()
    })
}

#[allow(clippy::too_many_arguments)]
fn code_frame_view(
    card: El,
    c: &rune_kit::CodeFrame<'_>,
    sid: &str,
    row_id: i64,
    copied_indices: &[usize],
    wrap_default: bool,
    wrap_label: &str,
    copy_label: &str,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let lang = c
        .language
        .map(str::trim)
        .filter(|lang| !lang.is_empty())
        .unwrap_or("text")
        .to_ascii_lowercase();
    let copied = copied_indices.contains(&c.index);
    let copy_key = format!("tl-code-{}-{}-{}", sid, row_id, c.index);
    let copy_source = c.source.to_string();
    let copy_label_owned = copy_label.to_string();
    let copy_glyph = if copied {
        icons::icon_el(&icons::CHECK, 16.0, t.foreground_subtle)
            .key("tick")
            .transition(
                Transition::asymmetric(
                    Transition::scale(0.7)
                        .combined(Transition::opacity())
                        .allow_small_scale(),
                    Transition::none(),
                )
                .springs(SpringPair::new(Spring::new(0.15, 0.0), Spring::NONE)),
            )
    } else {
        icons::icon_el(&icons::COPY, 16.0, t.foreground_subtle)
            .key("copy-glyph")
            .transition(Transition::none())
    };
    let copy_btn = row()
        .key(format!("tl-code-copy-{}-{}-{}", sid, row_id, c.index))
        .role("button")
        .label(copy_label_owned.clone())
        .help(copy_label_owned)
        .size(24.0, 24.0)
        .center()
        .radius(6.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.10, Easing::EASE_OUT),
        )
        .press_motion(
            Curve::tween(0.06, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.copy(copy_source.clone());
            s.mark_copied(copy_key.clone());
            tx.wake_after(std::time::Duration::from_secs(2));
        })
        .child(copy_glyph);

    let scope_key = format!("{sid}:{row_id}:{}", c.index);
    let wrapped_now = c.wrapped;
    let wrap_label_owned = wrap_label.to_string();
    let wrap_btn = row()
        .key(format!("tl-code-wrap-{}-{}-{}", sid, row_id, c.index))
        .role("button")
        .label(wrap_label_owned.clone())
        .help(wrap_label_owned)
        .size(24.0, 24.0)
        .center()
        .radius(6.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .fill(if wrapped_now {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(if wrapped_now { t.selected } else { t.hover })
        .press_fill(t.selected)
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.10, Easing::EASE_OUT),
        )
        .press_motion(
            Curve::tween(0.06, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            let next = !wrapped_now;
            let key = scope_key.clone();
            CODE_WRAP_OVERRIDES.with(|map| {
                let mut map = map.borrow_mut();
                if next == wrap_default {
                    map.remove(&key);
                } else {
                    map.insert(key, next);
                }
            });
            tx.animated();
        })
        .child(icons::icon_el(
            &TL_WRAP_ICON,
            14.0,
            if wrapped_now {
                t.foreground
            } else {
                t.foreground_subtle
            },
        ));

    let header = row()
        .key(format!("tl-code-head-{}-{}-{}", sid, row_id, c.index))
        .w_full()
        .items_center()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .child(icons::icon_el(&icons::FILE_CODE, 16.0, t.foreground_subtle))
        .child(
            text(lang)
                .font(ty.mono)
                .color(t.foreground_subtle)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            row()
                .items_center()
                .gap(2.0)
                .shrink()
                .child(wrap_btn)
                .child(copy_btn),
        );
    let plain_card = card
        .radius(0.0)
        .clip_rounded(0.0)
        .border(0.0, Color::TRANSPARENT)
        .fill(Color::TRANSPARENT);
    col()
        .key(format!("tl-code-{}-{}-{}", sid, row_id, c.index))
        .w_full()
        .radius(12.0)
        .fill(t.card)
        .border(1.0, t.border)
        .clip_rounded(12.0)
        .child(header)
        .child(plain_card)
}

fn assistant_row(s: &AppState, sid: &str, row: &ConversationRow, t: &ZCodeTokens, k: &Kit) -> El {
    let src = row.text_str();
    let streaming = row.is_streaming() && row_streaming(row);
    let row_id = row.row_id;
    let failed = matches!(row.state.as_deref(), Some("failed" | "interrupted")) || row.is_failed();
    // GFM footnotes become superscript markers + a bottom footnote section, and
    // top-level `::code-comment{...}` directives are extracted into typed cards
    // while Markdown code fences/inline code keep their literal source untouched.
    let projection = preprocess_markdown(src);
    let mut view_col = col()
        .key(format!("tl-row-{}-{}", sid, row_id))
        .w_full()
        .gap(8.0)
        .hover_group();
    if !projection.visible_text.is_empty() || streaming {
        let has_fences =
            projection.visible_text.contains("```") || projection.visible_text.contains("~~~");
        let copied_indices: Vec<usize> = if has_fences {
            (0..64)
                .filter(|index| s.is_copied(&format!("tl-code-{sid}-{row_id}-{index}")))
                .collect()
        } else {
            Vec::new()
        };
        let wrap_overrides = row_wrap_overrides(sid, row_id);
        let frame_key = (copied_indices.clone(), wrap_overrides.clone());
        let wrap_map = wrap_overrides;
        let wrap_label = s.tr("codeViewer.wrapLines");
        let copy_label = s.tr("chat.message.copy");
        let sid_frame = sid.to_string();
        let tokens = *t;
        let mut md = Markdown::new(projection.visible_text.clone())
            .key(format!("tl-md-{}-{}", sid, row_id))
            .style(assistant_markdown_style(t, k))
            .selectable(true)
            .streaming_motion(!s.settings.reduced_motion)
            .windowed(true)
            .scroll_wide(true)
            .wrap_anywhere(true)
            .wrap_code(false)
            .code_wrap(move |index, _| wrap_map.get(&index).copied().unwrap_or(false))
            .code_frame_key(frame_key)
            .code_frame(move |card, c| {
                code_frame_view(
                    card,
                    c,
                    &sid_frame,
                    row_id,
                    &copied_indices,
                    false,
                    &wrap_label,
                    &copy_label,
                    &tokens,
                )
            });
        if streaming {
            md = md.streaming(true).reveal_graphemes(0.18);
        } else {
            md = md.streaming(false);
        }
        view_col = view_col.child(md.build(k));
    }
    if !projection.code_comments.is_empty() {
        view_col = view_col.child(code_comments_section(
            s,
            sid,
            row_id,
            &projection.code_comments,
            t,
        ));
    }
    if failed {
        let message = value_message_opt(row.error.as_ref()).unwrap_or_else(|| {
            if matches!(row.state.as_deref(), Some("interrupted")) {
                if matches!(s.locale, Locale::EnUs) {
                    "Response interrupted".to_string()
                } else {
                    "回复已中断".to_string()
                }
            } else if matches!(s.locale, Locale::EnUs) {
                "Response failed".to_string()
            } else {
                "回复失败".to_string()
            }
        });
        view_col = view_col.child(error_line(
            message,
            &format!("assistant-{}-{}", sid, row_id),
            t,
        ));
    }
    if is_last_completed_assistant_row(s, sid, row) {
        view_col = view_col.child(assistant_turn_actions(s, sid, row, t));
    }
    view_col = apply_find_highlight(view_col, s, row, t);
    if streaming {
        view_col = view_col.streaming(true).adaptive_stream(0.0);
    } else {
        view_col = view_col.arrives_whole();
    }
    view_col
}

fn comment_display_title(comment: &CodeComment) -> String {
    let mut title = comment.title.trim().to_string();
    if let Some(priority) = comment.priority {
        let prefix = format!("[P{priority}]");
        if let Some(rest) = title.strip_prefix(&prefix) {
            title = rest.trim_start().to_string();
        }
    }
    title
}

fn comment_location(comment: &CodeComment) -> String {
    match (comment.start_line, comment.end_line) {
        (Some(start), Some(end)) if end != start => format!("{}:{start}–{end}", comment.file),
        (Some(start), _) => format!("{}:{start}", comment.file),
        _ => comment.file.clone(),
    }
}

/// ZCode assistant code-comment cards: a bordered card section under the
/// Markdown body; each comment row shows its priority chip, title, file:line
/// location and body, and opens the file preview at the first commented line.
fn code_comments_section(
    s: &AppState,
    sid: &str,
    row_id: i64,
    comments: &[CodeComment],
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let en = matches!(s.locale, Locale::EnUs);
    let header_label = if en {
        if comments.len() == 1 {
            "1 comment".to_string()
        } else {
            format!("{} comments", comments.len())
        }
    } else {
        format!("{} 条评论", comments.len())
    };
    let header = row()
        .key(format!("tl-code-comments-header-{sid}-{row_id}"))
        .w_full()
        .h(36.0)
        .shrink()
        .px(12.0)
        .items_center()
        .gap(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
        .child(icons::icon_el(&icons::MESSAGE_SQUARE_TEXT, 14.0, t.foreground_subtle).shrink())
        .child(glyph(header_label, ty.base_medium, t.foreground).truncate());
    let mut section = col()
        .key(format!("tl-code-comments-{sid}-{row_id}"))
        .w_full()
        .fill(t.card)
        .border(1.0, t.border)
        .radius(t.radius_xl)
        .clip_rounded(t.radius_xl)
        .child(header);
    let count = comments.len();
    for (index, comment) in comments.iter().enumerate() {
        let title = comment_display_title(comment);
        let location = comment_location(comment);
        let body = comment.body.trim().to_string();
        let file_click = comment.file.clone();
        let line_click = comment.start_line.map(|line| line as usize);
        let a11y_label = format!("{title} · {location}");
        let mut comment_row = col()
            .key(format!("tl-code-comment-{sid}-{row_id}-{index}"))
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(6.0)
            .fill(Color::TRANSPARENT)
            .hover_fill(t.hover)
            .cursor(Cursor::Pointer)
            .role("button")
            .label(a11y_label)
            .on_press(move |s: &mut AppState| {
                let _ = s.open_preview_file(&file_click);
                s.set_preview_highlight_line(line_click);
                s.open_side_pane();
            });
        if index + 1 < count {
            comment_row = comment_row.border_sides([0.0, 0.0, 1.0, 0.0], t.border);
        }
        let mut top = row().w_full().items_center().gap(8.0);
        if let Some(priority) = comment.priority {
            let (badge_fill, badge_border, badge_color) = if priority == 0 {
                (
                    t.destructive.alpha(0.10),
                    t.destructive.alpha(0.40),
                    t.destructive,
                )
            } else {
                (t.background, t.border, t.foreground_subtle)
            };
            top = top.child(
                row()
                    .key(format!("tl-code-comment-priority-{sid}-{row_id}-{index}"))
                    .shrink()
                    .px(6.0)
                    .py(1.0)
                    .radius(t.radius_sm)
                    .fill(badge_fill)
                    .border(1.0, badge_border)
                    .center_y()
                    .child(glyph(format!("P{priority}"), ty.xs_medium, badge_color)),
            );
        }
        top = top
            .child(
                glyph(title, ty.base_medium, t.foreground)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(icons::icon_el(&icons::ARROW_UP_RIGHT, 14.0, t.foreground_subtlest).shrink());
        comment_row = comment_row
            .child(top)
            .child(
                glyph(location, ty.sm, t.foreground_subtle)
                    .w_full()
                    .truncate(),
            )
            .child(selectable_text(body, ty.base, t.foreground_subtle));
        section = section.child(comment_row);
    }
    section
}

fn streaming_snippet(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let count = trimmed.chars().count();
    let slice: String = if count > max_chars * 2 {
        trimmed.chars().skip(count - max_chars * 2).collect()
    } else {
        trimmed.to_string()
    };
    let single = slice.split_whitespace().collect::<Vec<_>>().join(" ");
    let single_count = single.chars().count();
    if single_count > max_chars {
        let tail: String = single.chars().skip(single_count - max_chars).collect();
        format!("…{tail}")
    } else {
        single
    }
}

fn reasoning_row(s: &AppState, sid: &str, row: &ConversationRow, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let row_id = row.row_id;
    let streaming = row_streaming(row);
    let expanded = s.is_thinking_expanded(sid, row_id);
    let closing = s.is_thinking_closing(sid, row_id);
    let mounted = s.is_thinking_mounted(sid, row_id);
    let settled_open = s.is_thinking_settled_open(sid, row_id);
    let streaming_open = settled_open && streaming && !closing;
    let sid_click = sid.to_string();
    let head_key = format!("tl-thinking-head-{}-{}", sid, row_id);
    let head_key_press = head_key.clone();
    let state_label = s.tr(if streaming {
        "chat.reasoning.thinking"
    } else {
        "chat.reasoning.thought"
    });
    let mut status_label_el = if streaming {
        shimmer_text(s, &state_label, ty.base, t.foreground_subtle, t.foreground)
            .key("thinking-status-live")
    } else {
        glyph(state_label.clone(), ty.base, t.foreground_subtle)
            .key("thinking-status-settled")
            .group_color(t.foreground)
    };
    status_label_el = status_label_el
        .transition(Transition::opacity())
        .transition_motion(
            Curve::tween(0.14, Easing::EASE_OUT),
            Curve::tween(0.09, Easing::EASE_IN),
        );

    let mut head = rune::row()
        .key(head_key)
        .max_w_full()
        .self_start()
        .items_center()
        .gap(8.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(state_label.clone())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            let opened = s.toggle_thinking(&sid_click, row_id);
            tx.animated();
            tx.wake_after(std::time::Duration::from_millis(if opened {
                200
            } else {
                400
            }));
            if !s.timeline_at_bottom {
                tx.keep_on_screen(head_key_press.clone());
            }
        })
        .child(
            icons::icon_el(&icons::BRAIN, t.icon_size_default, t.foreground_subtle)
                .group_color(t.foreground),
        )
        .child(status_label_el);

    if streaming {
        let snippet = streaming_snippet(row.text_str(), 96);
        if !snippet.is_empty() {
            head = head.child(
                glyph(snippet, ty.base, t.foreground_subtlest)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate_fade(),
            );
        }
    } else {
        let duration_el = match row.duration_ms {
            Some(ms) if ms > 0 => {
                let secs = ((ms as f64) / 1000.0).round().max(1.0) as i64;
                let secs_text = secs.to_string();
                // 英文单复数：i18n 模板固定为 "{seconds} seconds"，1 秒时单独输出单数。
                let duration_text = if secs == 1 && matches!(s.locale, Locale::EnUs) {
                    "1 second".to_string()
                } else {
                    s.trf(
                        "chat.reasoning.durationSeconds",
                        &[("seconds", secs_text.as_str())],
                    )
                };
                RollingText::new(
                    format!("tl-thinking-duration-{sid}-{row_id}-{}", s.locale.tag()),
                    duration_text,
                )
                .font(ty.base)
                .color(t.foreground_subtlest)
                .duration(0.36)
                .reduced_motion(s.settings.reduced_motion)
                .build(k)
            }
            _ => glyph(
                s.tr("chat.reasoning.durationFewSeconds"),
                ty.base,
                t.foreground_subtlest,
            ),
        };
        head = head.child(duration_el);
    }

    let mut chevron = icons::icon_el(
        &icons::CHEVRON_RIGHT,
        t.icon_size_default,
        t.foreground_subtlest,
    )
    .shrink()
    .icon_rotation(if expanded { PI / 2.0 } else { 0.0 })
    .motion(Spring::new(0.15, 0.0));
    if !expanded {
        chevron = chevron.group_opacity(0.0, 1.0);
    }
    head = head.child(chevron);

    let mut wrap = col()
        .key(format!("tl-thinking-{}-{}", sid, row_id))
        .w_full()
        .clip_soft(0.0)
        .transition(Transition::offset(0.0, 4.0).combined(Transition::opacity()));
    if streaming_open {
        wrap = wrap.streaming(true).adaptive_stream(0.0);
    } else {
        wrap = wrap.fold_glide(Spring::new(0.20, 0.0)).fold_feather(24.0);
    }
    wrap = wrap.child(head);
    if mounted {
        let mut thought_text =
            selectable_text(row.text_str().to_string(), ty.base, t.foreground_subtlest);
        if streaming {
            thought_text = thought_text.reveal_graphemes(0.18);
        }
        let body = col()
            .key(format!("tl-thinking-body-{}-{}", sid, row_id))
            .w_full()
            .gap(8.0)
            .child(thought_text);
        let scroller = col()
            .key(format!("tl-thinking-scroll-{}-{}", sid, row_id))
            .w_full()
            .pl(t.thinking_padding_left)
            .border_sides([0.0, 0.0, 0.0, 1.0], t.border)
            .max_h(t.thinking_max_height)
            .scroll(ScrollSpec::stick_bottom())
            .scroll_fade(ScrollFade::strength(24.0))
            .child(body);
        let mut content = col()
            .key(format!("tl-thinking-content-{}-{}", sid, row_id))
            .w_full()
            .pt(12.0)
            .pl(8.0)
            .child(scroller);
        // 关闭后保留内容直到折叠动画结束（由 state 的 closing 期限与 poll 卸载），
        // 期间把外层内容槽压到 0 高，让外层行的 fold_glide 平滑收拢并裁掉溢出。
        if closing && !expanded {
            content = content.h(0.0);
        }
        wrap = wrap.child(content);
    }
    wrap
}

fn tool_kind(tool_name: &str) -> &'static str {
    let lower = tool_name.to_ascii_lowercase();
    if lower.contains("read")
        || lower.contains("view")
        || lower.contains("cat")
        || lower == "ls"
        || lower.contains("list_dir")
    {
        "read"
    } else if lower.contains("grep")
        || lower.contains("search")
        || lower.contains("glob")
        || lower.contains("find")
    {
        "search"
    } else if lower.contains("write")
        || lower.contains("edit")
        || lower.contains("patch")
        || lower.contains("replace")
    {
        "edit"
    } else if lower.contains("bash")
        || lower.contains("shell")
        || lower.contains("terminal")
        || lower.contains("exec")
        || lower.contains("command")
        || lower.contains("run")
    {
        "terminal"
    } else {
        "other"
    }
}

fn tool_kind_label(kind: &str, tool_name: &str, s: &AppState) -> String {
    match kind {
        "read" => s.tr("chat.toolCall.kind.read"),
        "search" => s.tr("chat.toolCall.kind.search"),
        "edit" => s.tr("chat.toolCall.kind.edit"),
        "terminal" => s.tr("chat.toolCall.kind.terminal"),
        _ => tool_name.to_string(),
    }
}

fn tool_icon(tool_name: &str) -> &'static Icon {
    match tool_kind(tool_name) {
        "read" => &icons::FILE_TEXT,
        "search" => &icons::SEARCH,
        "edit" => &icons::PENCIL,
        "terminal" => &icons::SQUARE_TERMINAL,
        _ => {
            if tool_name.to_ascii_lowercase().contains("image") {
                &icons::IMAGE
            } else {
                &icons::WRENCH
            }
        }
    }
}

fn tool_status(row: &ConversationRow) -> (&'static str, bool) {
    match row.status.as_deref() {
        Some("pendingApproval" | "pending") => ("chat.toolCall.status.pending", false),
        Some("inputStreaming" | "running") => ("chat.toolCall.status.running", true),
        Some("success" | "completed") => ("chat.toolCall.status.completed", false),
        Some("error" | "failed") => ("chat.toolCall.status.failed", false),
        Some("denied") => ("chat.toolCall.status.denied", false),
        Some("cancelled" | "stopped") => ("chat.toolCall.status.stopped", false),
        _ => {
            if row.is_streaming() {
                ("chat.toolCall.status.running", true)
            } else {
                ("chat.toolCall.status.pending", false)
            }
        }
    }
}

fn single_line(raw: &str) -> String {
    let line = raw
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let count = line.chars().count();
    if count > 240 {
        let mut out: String = line.chars().take(239).collect();
        out.push('…');
        out
    } else {
        line.to_string()
    }
}

fn tool_input_value(row: &ConversationRow) -> Option<Value> {
    if let Some(value) = &row.input {
        if !value.is_null() {
            return Some(value.clone());
        }
    }
    if let Some(raw) = row.input_text.as_deref() {
        if let Ok(value) = serde_json::from_str::<Value>(raw) {
            if !value.is_null() {
                return Some(value);
            }
        }
    }
    None
}

fn tool_input_field(row: &ConversationRow, keys: &[&str]) -> Option<String> {
    match tool_input_value(row)? {
        Value::Object(map) => {
            for key in keys {
                if let Some(val) = map.get(*key).and_then(Value::as_str) {
                    let line = single_line(val);
                    if !line.is_empty() {
                        return Some(line);
                    }
                }
            }
            None
        }
        Value::String(raw) => {
            let line = single_line(&raw);
            (!line.is_empty()).then_some(line)
        }
        _ => None,
    }
}

fn tool_detail(row: &ConversationRow, kind: &str) -> String {
    let keys: &[&str] = match kind {
        "terminal" => &["command", "cmd"],
        "search" => &["pattern", "query", "path"],
        "read" | "edit" => &["path", "filePath", "file_path", "file", "target", "pattern"],
        _ => &[
            "command",
            "path",
            "pattern",
            "query",
            "url",
            "filePath",
            "file_path",
            "prompt",
            "description",
            "name",
        ],
    };
    if let Some(found) = tool_input_field(row, keys) {
        return found;
    }
    if let Some(raw) = row.input_text.as_deref() {
        let line = single_line(raw);
        if !line.is_empty() {
            return line;
        }
    }
    String::new()
}

fn tool_input_text(row: &ConversationRow) -> Option<String> {
    if let Some(raw) = row.input_text.as_deref() {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(value) = &row.input {
        if !value.is_null() {
            if let Ok(pretty) = serde_json::to_string_pretty(value) {
                if !pretty.trim().is_empty() {
                    return Some(pretty);
                }
            }
        }
    }
    None
}

fn tool_display_obj<'a>(row: &'a ConversationRow) -> Option<&'a Value> {
    row.output
        .as_ref()
        .and_then(|out| out.get("display"))
        .or(row.display.as_ref())
}

fn tool_diff_stat(row: &ConversationRow) -> Option<(i64, i64)> {
    let display = tool_display_obj(row)?;
    if display.get("kind").and_then(Value::as_str) == Some("file_diff") {
        let add = display
            .get("additions")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let del = display
            .get("deletions")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        Some((add, del))
    } else {
        None
    }
}

fn tool_error_text(row: &ConversationRow) -> Option<String> {
    let err = row.error.as_ref()?;
    if let Some(raw) = err.as_str() {
        let trimmed = raw.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_string());
    }
    let code = err
        .get("code")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let message = err
        .get("message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty());
    match (code, message) {
        (Some(c), Some(m)) => Some(format!("{c}: {m}")),
        (None, Some(m)) => Some(m.to_string()),
        (Some(c), None) => Some(c.to_string()),
        (None, None) => value_message_opt(Some(err)),
    }
}

fn json_u64(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_i64().and_then(|n| u64::try_from(n).ok()))
        .or_else(|| {
            value
                .as_f64()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .map(|v| v.round() as u64)
        })
}

/// Externalized output metadata carried in a toolCall row's `output`:
/// `output.truncated.{ref,totalBytes}` (v4 head+tail truncation) or a direct
/// `output.{ref,totalBytes}` placeholder.
fn tool_externalized_output_bytes(row: &ConversationRow) -> Option<u64> {
    let output = row.output.as_ref()?.as_object()?;
    if let Some(truncated) = output.get("truncated").and_then(Value::as_object) {
        if let Some(total) = truncated.get("totalBytes").and_then(json_u64) {
            return Some(total);
        }
    }
    if let Some(total) = output.get("totalBytes").and_then(json_u64) {
        let has_ref = output
            .get("ref")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.trim().is_empty());
        if has_ref || output.get("text").is_none() {
            return Some(total);
        }
    }
    None
}

fn format_externalized_size(total_bytes: u64) -> String {
    let kb = total_bytes as f64 / 1024.0;
    let rounded = (kb * 10.0).round() / 10.0;
    if rounded.fract().abs() < f64::EPSILON {
        format!("{rounded:.0} KB")
    } else {
        format!("{rounded:.1} KB")
    }
}

fn externalized_output_block(
    s: &AppState,
    sid: &str,
    row_id: i64,
    total_bytes: u64,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let size = format_externalized_size(total_bytes);
    let label = match s.locale {
        Locale::EnUs => format!("Output stored externally ({size})"),
        Locale::ZhCn => format!("输出已外置 ({size})"),
    };
    row()
        .key(format!("tl-tool-external-{}-{}", sid, row_id))
        .w_full()
        .items_center()
        .gap(8.0)
        .px(10.0)
        .py(8.0)
        .radius(t.radius_lg)
        .fill(t.background)
        .child(icons::icon_el(
            &icons::FILE_TEXT,
            14.0,
            t.foreground_subtlest,
        ))
        .child(glyph(label, ty.sm, t.foreground_subtle))
}

fn mono_block(content: String, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    col()
        .w_full()
        .fill(t.background)
        .radius(t.radius_lg)
        .px(10.0)
        .py(8.0)
        .child(
            text(content)
                .font(ty.mono_sm)
                .color(t.foreground_subtle)
                .wrap()
                .wrap_anywhere()
                .selectable(true),
        )
}

fn tool_detail_card(
    row: &ConversationRow,
    kind: &str,
    s: &AppState,
    t: &ZCodeTokens,
    sid: &str,
) -> El {
    let ty = t.typography();
    let row_id = row.row_id;
    let mut blocks: Vec<El> = Vec::new();
    let display = tool_display_obj(row);
    let display_kind = display
        .and_then(|d| d.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("");

    if kind == "terminal" {
        if let Some((command, cwd)) = terminal_invocation(row) {
            let mut panel = col()
                .key(format!("tl-tool-terminal-{}-{}", sid, row_id))
                .w_full()
                .fill(t.background)
                .border(1.0, t.border)
                .radius(12.0)
                .px(12.0)
                .py(10.0)
                .gap(6.0)
                .child(selectable_text(command, ty.base, t.foreground));
            if let Some(cwd) = cwd {
                panel = panel.child(
                    text(cwd)
                        .font(ty.mono_sm)
                        .color(t.foreground_subtle)
                        .wrap()
                        .wrap_anywhere()
                        .selectable(true),
                );
            }
            blocks.push(panel);
        }
    }

    if display_kind == "file_diff" {
        if let Some(d) = display {
            let path = d
                .get("path")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .or_else(|| tool_input_field(row, &["path", "filePath", "file_path", "file"]))
                .unwrap_or_else(|| "diff".to_string());
            let add = d.get("additions").and_then(Value::as_i64).unwrap_or(0);
            let del = d.get("deletions").and_then(Value::as_i64).unwrap_or(0);
            let header = rune::row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(icons::icon_el(&icons::FILE_TEXT, 14.0, t.foreground_subtle))
                .child(glyph(path, ty.sm_medium, t.foreground).truncate().grow(1.0))
                .child(glyph(format!("+{add}"), ty.sm_medium, t.success))
                .child(glyph(format!("-{del}"), ty.sm_medium, t.destructive));
            blocks.push(header);
            if let Some(patch) = d
                .get("patch")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|p| !p.is_empty())
            {
                blocks.push(mono_block(patch.to_string(), t));
            }
        }
    }

    let output_text = row
        .tool_output_text()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(ToOwned::to_owned);
    if let Some(total_bytes) = tool_externalized_output_bytes(row) {
        blocks.push(glyph(
            s.tr("chat.toolCall.result"),
            ty.xs_medium,
            t.foreground_subtlest,
        ));
        blocks.push(externalized_output_block(s, sid, row_id, total_bytes, t));
    } else if let Some(out) = output_text {
        blocks.push(glyph(
            s.tr("chat.toolCall.result"),
            ty.xs_medium,
            t.foreground_subtlest,
        ));
        if display_kind == "bash_output" || kind == "terminal" {
            blocks.push(mono_block(out, t));
        } else {
            blocks.push(selectable_text(out, ty.base, t.foreground_subtle));
        }
    }

    if let Some(err) = tool_error_text(row) {
        blocks.push(
            col()
                .w_full()
                .fill(t.destructive.alpha(0.10))
                .radius(t.radius_lg)
                .px(12.0)
                .py(8.0)
                .child(
                    text(err)
                        .font(ty.base)
                        .color(t.destructive)
                        .wrap()
                        .wrap_anywhere()
                        .selectable(true),
                ),
        );
    }

    if blocks.is_empty() {
        if let Some(input_text) = tool_input_text(row) {
            blocks.push(mono_block(input_text, t));
        } else if row_streaming(row) {
            blocks.push(glyph(
                s.tr("chat.toolCall.execute.running"),
                ty.base,
                t.foreground_subtlest,
            ));
        } else {
            blocks.push(glyph(
                s.tr("chat.toolCall.execute.noOutput"),
                ty.base,
                t.foreground_subtlest,
            ));
        }
    }

    let mut card = col()
        .key(format!("tl-tool-card-{}-{}", sid, row_id))
        .w_full()
        .fill(t.card)
        .border(1.0, t.border)
        .radius(12.0)
        .px(12.0)
        .py(10.0)
        .gap(8.0);
    for block in blocks {
        card = card.child(block);
    }
    card
}

fn tool_row(s: &AppState, sid: &str, row: &ConversationRow, t: &ZCodeTokens, _k: &Kit) -> El {
    let ty = t.typography();
    let row_id = row.row_id;
    let expanded = s.is_tool_expanded(sid, row_id);
    let closing = s.is_tool_closing(sid, row_id);
    let mounted = s.is_tool_mounted(sid, row_id);
    let tool_name = row.tool_name.as_deref().unwrap_or("tool");
    let kind = tool_kind(tool_name);
    let kind_label = tool_kind_label(kind, tool_name, s);
    let detail = tool_detail(row, kind);
    let (status_key, running) = tool_status(row);
    let status_label = s.tr(status_key);
    let icon = tool_icon(tool_name);
    let diff_stat = tool_diff_stat(row);
    let sid_click = sid.to_string();

    let a11y_label = {
        let mut parts = vec![kind_label.clone()];
        if !detail.is_empty() {
            parts.push(detail.clone());
        }
        parts.push(status_label.clone());
        parts.join(" ")
    };

    let head_key = format!("tl-tool-head-{}-{}", sid, row_id);
    let head_key_press = head_key.clone();
    let mut head = rune::row()
        .key(head_key)
        .max_w_full()
        .self_start()
        .items_center()
        .gap(8.0)
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(a11y_label)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            let opened = s.toggle_tool(&sid_click, row_id);
            tx.animated();
            if !opened {
                tx.wake_after(std::time::Duration::from_millis(400));
            }
            if !s.timeline_at_bottom {
                tx.keep_on_screen(head_key_press.clone());
            }
        })
        .child(
            icons::icon_el(icon, t.icon_size_default, t.foreground_subtle)
                .group_color(t.foreground),
        )
        .child(if running {
            shimmer_text(s, &kind_label, ty.base, t.foreground_subtle, t.foreground)
        } else {
            glyph(kind_label.clone(), ty.base, t.foreground_subtle).group_color(t.foreground)
        });

    if !detail.is_empty() {
        head = head.child(
            glyph(detail, ty.base, t.foreground_subtle)
                .truncate()
                .group_color(t.foreground),
        );
    }
    if let Some((add, del)) = diff_stat {
        head = head.child(glyph(format!("+{add}"), ty.sm_medium, t.success));
        head = head.child(glyph(format!("-{del}"), ty.sm_medium, t.destructive));
    }
    head = head.child(glyph(status_label, ty.base, t.foreground_subtle));
    if running {
        let bar = el()
            .key(format!("tl-tool-progress-{}-{}", sid, row_id))
            .w(64.0)
            .h(4.0)
            .shrink()
            .radius(2.0)
            .fill(t.surface_hover)
            .clip_rounded(2.0)
            .child(
                el().h_full()
                    .w_frac(1.0 / 3.0)
                    .radius(2.0)
                    .fill(t.brand)
                    .looping(LoopSpec::slide(1.2, [-1.0, 0.0], [3.0, 0.0]).fps(30.0)),
            );
        head = head.child(bar);
    }

    let mut chevron = icons::icon_el(
        &icons::CHEVRON_RIGHT,
        t.icon_size_default,
        t.foreground_subtlest,
    )
    .shrink()
    .icon_rotation(if expanded { PI / 2.0 } else { 0.0 })
    .motion(Spring::new(0.15, 0.0));
    if !expanded {
        chevron = chevron.group_opacity(0.0, 1.0);
    }
    head = head.child(chevron);

    let collapsed = !expanded && !closing;
    let mut wrap = col()
        .key(format!("tl-tool-{}-{}", sid, row_id))
        .w_full()
        .clip_soft(0.0)
        .transition(Transition::offset(0.0, 4.0).combined(Transition::opacity()));
    if collapsed {
        wrap = wrap.fold_glide(Spring::new(0.32, 0.0)).fold_feather(10.0);
    } else {
        wrap = wrap.fold_glide(Spring::new(0.20, 0.0)).fold_feather(24.0);
    }
    wrap = wrap.child(head);
    if mounted {
        let card = tool_detail_card(row, kind, s, t, sid);
        let mut content = col()
            .key(format!("tl-tool-content-{}-{}", sid, row_id))
            .w_full()
            .pt(t.tool_detail_padding_top)
            .child(card);
        if closing && !expanded {
            content = content.h(0.0);
        }
        wrap = wrap.child(content);
    }
    wrap
}

fn fallback_row(s: &AppState, sid: &str, row: &ConversationRow, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let message = if !row.text_str().trim().is_empty() {
        row.text_str().to_string()
    } else if let Some(summary) = row
        .summary_text
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        summary.to_string()
    } else if let Some(name) = row
        .display_name
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        name.to_string()
    } else if row.kind == "unreadable" {
        if matches!(s.locale, Locale::EnUs) {
            "Unsupported message".to_string()
        } else {
            "暂不支持的消息".to_string()
        }
    } else if row.kind == "artifact" {
        if matches!(s.locale, Locale::EnUs) {
            "Artifact".to_string()
        } else {
            "产物".to_string()
        }
    } else if row.kind == "subagent" {
        if matches!(s.locale, Locale::EnUs) {
            "Subagent".to_string()
        } else {
            "子代理".to_string()
        }
    } else {
        row.kind.clone()
    };
    rune::row()
        .key(format!("tl-row-{}-{}", sid, row.row_id))
        .w_full()
        .child(selectable_text(message, ty.base, t.foreground_subtle))
}

fn error_line(message: String, key_suffix: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .key(format!("tl-error-{key_suffix}"))
        .w_full()
        .items_start()
        .gap(8.0)
        .child(icons::icon_el(
            &icons::TRIANGLE_ALERT,
            t.icon_size_default,
            t.destructive,
        ))
        .child(
            text(message)
                .font(ty.base)
                .color(t.destructive)
                .wrap()
                .wrap_anywhere()
                .selectable(true)
                .grow(1.0)
                .min_w(0.0),
        )
}

fn value_message_opt(value: Option<&Value>) -> Option<String> {
    let value = value?;
    if let Some(raw) = value.as_str() {
        let trimmed = raw.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_string());
    }
    let obj = value.as_object()?;
    for key in ["message", "underlyingErrorMessage", "code"] {
        if let Some(raw) = obj.get(key).and_then(Value::as_str) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn session_error_text(s: &AppState, sid: &str) -> Option<String> {
    if let Some(snap) = s.snapshot(sid) {
        if let Some(message) = value_message_opt(snap.control.last_error.as_ref()) {
            return Some(message);
        }
    }
    if let Some(conv) = s.conversation(sid) {
        if let Some(message) = value_message_opt(
            conv.status
                .as_ref()
                .and_then(|status| status.last_error.as_ref()),
        ) {
            return Some(message);
        }
    }
    if let Some(session) = s.session_by_id(sid) {
        if let Some(err) = &session.last_error {
            let trimmed = err.message.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
            if let Some(code) = err.code.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                return Some(code.to_string());
            }
        }
    }
    None
}

// ── Conversation find bar (Ctrl/Cmd+F) ──────────────────────────────────────

fn find_nav_button(
    key: &str,
    icon: &'static Icon,
    label: String,
    enabled: bool,
    next: bool,
    t: &ZCodeTokens,
) -> El {
    let mut button = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .help(label)
        .size(24.0, 24.0)
        .center()
        .radius(t.radius_sm)
        .fill(Color::TRANSPARENT)
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.10, Easing::EASE_OUT),
        )
        .press_motion(
            Curve::tween(0.06, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .child(icons::icon_el(
            icon,
            14.0,
            if enabled {
                t.foreground_subtle
            } else {
                t.foreground_subtlest
            },
        ));
    if enabled {
        button = button
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .hover_fill(t.hover)
            .press_fill(t.selected)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                let Some(sid) = s.active_session_id.clone() else {
                    return;
                };
                s.step_find(next);
                if let Some(row_id) = s.find_scroll_row {
                    reveal_find_row(tx, s, &sid, row_id);
                }
                tx.instant();
            });
    } else {
        button = button.opacity(0.4);
    }
    button
}

fn find_bar_host(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let sid = s.active_session_id.as_deref();
    let total = sid.map(|id| s.find_matches_for(id).len()).unwrap_or(0);
    let active = if total == 0 {
        0
    } else {
        s.find_active_index.min(total - 1) + 1
    };
    let counter = format!("{active}/{total}");
    let prev_label = locale_text(s, "Previous result", "上一个结果");
    let next_label = locale_text(s, "Next result", "下一个结果");
    let close_label = s.tr("common.close");
    let input = TextInput::new(&s.find_query)
        .plain()
        .width(None)
        .autofocus()
        .height(32.0)
        .placeholder(s.tr("quickPick.find.placeholder.conversation"))
        .text_style(ty.base)
        .on_edit(|s: &mut AppState| &mut s.find_query)
        .on_change(|s: &mut AppState, tx: &mut Tx| {
            let sid = s.active_session_id.clone();
            let first = sid
                .as_deref()
                .and_then(|sid| s.find_matches_for(sid).first().copied());
            s.find_active_index = 0;
            s.find_scroll_row = first;
            if let (Some(sid), Some(row_id)) = (sid.as_deref(), first) {
                reveal_find_row(tx, s, sid, row_id);
            }
            tx.instant();
        })
        .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                s.close_find();
                tx.instant();
                tx.focus("composer-input", false);
                return true;
            }
            if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
                return false;
            }
            let next = match ev.key {
                Key::Enter => !ev.mods.shift,
                Key::Down => true,
                Key::Up => false,
                _ => return false,
            };
            let Some(sid) = s.active_session_id.clone() else {
                return false;
            };
            if s.find_matches_for(&sid).is_empty() {
                return false;
            }
            s.step_find(next);
            if let Some(row_id) = s.find_scroll_row {
                reveal_find_row(tx, s, &sid, row_id);
            }
            tx.instant();
            true
        })
        .build(k)
        .key("timeline-find-input");
    let prev = find_nav_button(
        "timeline-find-prev",
        &icons::CHEVRON_UP,
        prev_label,
        total > 0,
        false,
        t,
    );
    let next = find_nav_button(
        "timeline-find-next",
        &icons::CHEVRON_DOWN,
        next_label,
        total > 0,
        true,
        t,
    );
    let close = row()
        .key("timeline-find-close")
        .role("button")
        .label(close_label.clone())
        .help(close_label)
        .size(24.0, 24.0)
        .center()
        .radius(t.radius_sm)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .fill(Color::TRANSPARENT)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.10, Easing::EASE_OUT),
        )
        .press_motion(
            Curve::tween(0.06, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.close_find();
            tx.instant();
            tx.focus("composer-input", false);
        })
        .child(icons::icon_el(&icons::X, 14.0, t.foreground_subtle));
    let bar = row()
        .key("timeline-find-bar")
        .w(360.0)
        .h(36.0)
        .items_center()
        .gap(6.0)
        .pl(10.0)
        .pr(6.0)
        .radius(t.radius_2xl)
        .fill(t.popover)
        .border(1.0, t.popover_border)
        .shadow(2.0, 8.0, Color::BLACK.alpha(0.12))
        .child(icons::icon_el(&icons::SEARCH, 14.0, t.foreground))
        .child(
            row()
                .key("timeline-find-input-slot")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_center()
                .child(input),
        )
        .child(
            row()
                .key("timeline-find-count")
                .w(32.0)
                .justify_center()
                .child(glyph(counter, ty.xs_medium, t.foreground_subtle)),
        )
        .child(el().w(1.0).h(16.0).shrink().fill(t.border))
        .child(prev)
        .child(next)
        .child(el().w(1.0).h(16.0).shrink().fill(t.border))
        .child(close);
    col()
        .key("timeline-find-host")
        .pin(Some(0.0), Some(12.0), Some(0.0), None)
        .w_full()
        .items_center()
        .child(bar)
}

// ── Welcome / loading states ────────────────────────────────────────────────

fn is_conversation_loading(s: &AppState, sid: &str) -> bool {
    s.active_session_id.as_deref() == Some(sid)
        && s.snapshot(sid).is_none()
        && s.last_error.is_none()
        && s.connection.last_error.is_none()
        && s.connection.fatal_error.is_none()
        && session_error_text(s, sid).is_none()
}

fn loading_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let label = match s.locale {
        Locale::EnUs => "Loading conversation…",
        Locale::ZhCn => "正在加载会话…",
    };
    col()
        .key("session-loading")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .justify_center()
        .gap(10.0)
        .px(t.conversation_inset)
        .child(
            rune_kit::Loader::new()
                .size(20.0)
                .color(t.foreground_subtlest)
                .period(1.0)
                .essential(true)
                .build(k),
        )
        .child(
            text(label.to_string())
                .font(ty.caption)
                .color(t.foreground_subtle),
        )
}

fn greeting_key(hour: u32, mode: &str) -> &'static str {
    if mode.eq_ignore_ascii_case("office") {
        return "chat.empty.greeting.office";
    }
    match hour {
        5..=8 => "chat.empty.greeting.morningEarly",
        9..=11 => "chat.empty.greeting.morning",
        12..=13 => "chat.empty.greeting.noon",
        14..=17 => "chat.empty.greeting.afternoon",
        18..=22 => "chat.empty.greeting.evening",
        _ => "chat.empty.greeting.lateNight",
    }
}

fn is_demo_bridge(s: &AppState) -> bool {
    matches!(s.connection.mode, Some(BridgeMode::Demo))
        || s.connection
            .info
            .as_ref()
            .is_some_and(|info| info.is_demo() || info.capabilities.demo)
}

fn welcome_action_button(
    key: &str,
    label: &str,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    row()
        .key(key.to_string())
        .shrink_by(0.0)
        .h(28.0)
        .px(10.0)
        .items_center()
        .justify_center()
        .radius(t.radius_lg)
        .fill(Color::TRANSPARENT)
        .border(1.0, t.border)
        .hover_fill(t.hover)
        .hover_border(t.border_hover)
        .press_fill(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.to_string())
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            on_press(s, tx);
            tx.instant();
        })
        .child(
            text(label.to_string())
                .font(ty.sm_medium)
                .color(t.foreground)
                .nowrap(),
        )
}

fn welcome_no_model_banner(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let upgrade_label = if matches!(s.locale, Locale::EnUs) {
        "Upgrade"
    } else {
        "升级"
    };
    let configure_label = if matches!(s.locale, Locale::EnUs) {
        "Configure"
    } else {
        "配置"
    };
    row()
        .key("welcome-no-model-banner")
        .w_full()
        .max_w(t.draft_max_width)
        .items_center()
        .gap(8.0)
        .flex_wrap()
        .px(12.0)
        .py(10.0)
        .radius(12.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .child(icons::icon_el(&icons::INFO, 16.0, t.foreground_subtle))
        .child(
            text(s.tr("chat.error.noAvailableModel"))
                .key("welcome-no-model-text")
                .font(ty.sm)
                .color(t.foreground)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap(),
        )
        .child(welcome_action_button(
            "welcome-no-model-upgrade",
            upgrade_label,
            move |_s: &mut AppState, tx: &mut Tx| {
                let _ = tx.open_url("https://zcode.z.ai/coding-plan");
            },
            t,
        ))
        .child(welcome_action_button(
            "welcome-no-model-configure",
            configure_label,
            |s: &mut AppState, _tx: &mut Tx| {
                s.open_settings_section(crate::m3_state::SettingsSection::ModelProvider);
            },
            t,
        ))
        .child(
            el().key("welcome-no-model-dismiss")
                .size(24.0, 24.0)
                .shrink_by(0.0)
                .center()
                .radius(t.radius_md)
                .fill(Color::TRANSPARENT)
                .hover_fill(t.hover)
                .press_fill(t.selected)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("button")
                .label(match s.locale {
                    Locale::EnUs => "Dismiss",
                    Locale::ZhCn => "关闭",
                })
                .transition(Transition::none())
                .on_press(|s: &mut AppState, tx: &mut Tx| {
                    s.welcome_no_model_dismissed = true;
                    tx.instant();
                })
                .child(icons::icon_el(&icons::X, 13.0, t.foreground_subtle).a11y_hidden()),
        )
}

/// Welcome empty state: centered max-w 768 column with the giant faint Z
/// watermark behind a 30px time-of-day greeting and an optional no-model banner.
pub fn welcome_view(s: &AppState, t: &ZCodeTokens, _k: &Kit) -> El {
    let hour = rune::LocalTime::at(crate::state::now_ms()).hour;
    let greeting = text(s.tr(greeting_key(hour, s.settings.mode.as_str())))
        .key("welcome-greeting-text")
        .w_full()
        .min_w(0.0)
        .font(TextStyle::new(30.0, 500.0).lh(36.0))
        .color(t.foreground)
        .wrap()
        .align(Align::Center)
        .transition(Transition::opacity());

    // 修复原因：水印描边偏粗且两段式渐隐转折生硬；改为稍细描边 + 多段平滑纵向渐隐，
    // 贴近 ZCode.app 4.2.1 的柔和过渡，同时保持暗 0.055 / 浅 0.08 的低存在感。
    let logo_fade = [
        (0.0_f32, 1.0_f32),
        (0.30_f32, 0.82_f32),
        (0.55_f32, 0.53_f32),
        (0.78_f32, 0.22_f32),
        (1.0_f32, 0.0_f32),
    ];
    let logo = if t.mode.is_dark() {
        icons::icon_el(&Z_LOGO_DARK, 400.0, t.foreground)
            .opacity(0.055)
            .mask_linear(PI, &logo_fade)
            .transition(Transition::opacity())
    } else {
        icons::icon_el(&Z_LOGO_LIGHT, 400.0, t.foreground)
            .opacity(0.08)
            .mask_linear(PI, &logo_fade)
            .transition(Transition::opacity())
    };

    let hero = col()
        .key("welcome-hero")
        .w_full()
        .min_w(0.0)
        .h(120.0)
        .items_center()
        .justify_center()
        .child(
            row()
                .key("welcome-logo")
                .pin(Some(0.0), Some(-155.0), Some(0.0), None)
                .w_full()
                .min_w(0.0)
                .justify_center()
                .clip_x()
                .inert()
                .a11y_hidden()
                .child(logo),
        )
        .child(
            row()
                .key("welcome-greeting")
                .w_full()
                .min_w(0.0)
                .h_full()
                .items_center()
                .justify_center()
                .child(greeting),
        );

    let show_no_model_banner = s.active_session_id.is_none()
        && !is_demo_bridge(s)
        && !s.welcome_no_model_dismissed
        && s.models.providers.is_empty();
    let mut card = col()
        .key("welcome-card")
        .w_full()
        .min_w(0.0)
        .max_w(t.draft_max_width)
        .items_center()
        .gap(16.0)
        .child(hero);
    if show_no_model_banner {
        card = card.child(welcome_no_model_banner(s, t));
    }

    col()
        .key("timeline-welcome")
        .w_full()
        .shrink_by(0.0)
        .items_center()
        .justify_center()
        .px(t.conversation_inset)
        .pb(16.0)
        .transition(
            Transition::asymmetric(
                Transition::offset(0.0, 6.0).combined(Transition::opacity()),
                Transition::offset(0.0, -10.0).combined(Transition::opacity()),
            )
            .springs(SpringPair::new(
                Spring::new(0.24, 0.0),
                Spring::new(0.14, 0.0),
            )),
        )
        .child(card)
}

// ── Demo replay / rate bar ──────────────────────────────────────────────────

fn demo_bar(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let cfg = s.demo_config.as_ref();
    let rate = cfg.map(|c| c.rate).unwrap_or(50.0);
    let active_session = s.active_session_id.as_deref();
    let rows_count = active_session.map(|sid| s.rows(sid).len()).unwrap_or(0);
    let rss_mib = s.perf_stats.rss_bytes / (1024 * 1024);
    let demo_session = active_session.and_then(|sid| {
        s.demo_state
            .as_ref()
            .and_then(|state| state.sessions.iter().find(|ds| ds.session_id == sid))
    });
    let paused = cfg.map(|c| c.paused).unwrap_or(false) || demo_session.is_some_and(|ds| ds.paused);
    let streaming = demo_session.is_some_and(|ds| ds.streaming);
    let has_mega = s
        .sessions
        .iter()
        .any(|session| session.session_id == "sess_rune_mega");
    let can_replay = has_mega || active_session.is_some();

    let dot_color = if paused {
        t.warning
    } else if streaming {
        t.success
    } else {
        t.foreground_subtlest
    };
    let mut left = row()
        .key("demo-left")
        .items_center()
        .gap(8.0)
        .child(el().size(6.0, 6.0).radius(3.0).fill(dot_color))
        .child(glyph("Demo", ty.sm_medium, t.foreground));

    let mut replay = el()
        .key("demo-replay")
        .h(24.0)
        .shrink()
        .px(8.0)
        .radius(t.radius_sm)
        .center_y()
        .role("button")
        .label("Replay")
        .fill(t.card)
        .border(1.0, t.border)
        .child(glyph("Replay", ty.sm_medium, t.foreground));
    if can_replay {
        replay = replay.cursor(Cursor::Pointer).hover_fill(t.hover).on_press(
            |s: &mut AppState, tx: &mut Tx| {
                let prev = s.active_session_id.clone();
                let has_mega = s
                    .sessions
                    .iter()
                    .any(|session| session.session_id == "sess_rune_mega");
                let sid = if has_mega {
                    if s.active_session_id.as_deref() != Some("sess_rune_mega") {
                        let _ = s.select_session_and_subscribe("sess_rune_mega");
                    }
                    Some("sess_rune_mega".to_string())
                } else {
                    s.active_session_id.clone()
                };
                if let Some(sid) = sid {
                    let _ = s.request_demo_replay(&sid, true);
                }
                if s.active_session_id != prev {
                    tx.settle();
                } else {
                    tx.instant();
                }
            },
        );
    } else {
        replay = replay.opacity(0.45);
    }
    left = left.child(replay);

    let pause_label = if paused { "Resume" } else { "Pause" };
    let next_paused = !paused;
    let pause_button = el()
        .key("demo-pause")
        .h(24.0)
        .shrink()
        .px(8.0)
        .radius(t.radius_sm)
        .center_y()
        .role("button")
        .label(pause_label)
        .fill(Color::TRANSPARENT)
        .border(1.0, t.border)
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .child(glyph(pause_label, ty.sm_medium, t.foreground_subtle))
        .on_press(move |s: &mut AppState| {
            let _ = s.request_demo_configure(DemoConfigureParams {
                rate: None,
                chunk_chars: None,
                paused: Some(next_paused),
                auto_approve_ms: None,
            });
        });
    left = left.child(pause_button);
    left = left.child(glyph("Rate", ty.sm, t.foreground_subtlest));

    for chip in [10_u32, 50, 200] {
        let active = (rate - chip as f64).abs() < 0.5;
        let chip_button = el()
            .key(format!("demo-rate-{chip}"))
            .h(24.0)
            .shrink()
            .px(8.0)
            .radius(t.radius_sm)
            .center_y()
            .role("button")
            .label(format!("{chip} chunks/s"))
            .fill(if active { t.brand } else { Color::TRANSPARENT })
            .border(1.0, if active { t.brand } else { t.border })
            .hover_fill(if active { t.brand } else { t.hover })
            .cursor(Cursor::Pointer)
            .child(glyph(
                format!("{chip}/s"),
                ty.sm_medium,
                if active {
                    t.foreground_inverse
                } else {
                    t.foreground_subtle
                },
            ))
            .on_press(move |s: &mut AppState| {
                let _ = s.request_demo_configure(DemoConfigureParams {
                    rate: Some(chip as f64),
                    chunk_chars: None,
                    paused: None,
                    auto_approve_ms: None,
                });
            });
        left = left.child(chip_button);
    }

    // In the narrow side-pane layout drop the secondary row counter so the
    // streaming chunk count and RSS readout stay inside the bar (never clipped
    // against the pane edge); the whole bar is also hard-clipped as a guard.
    let compact = s.settings.side_pane_open;
    let mut right = row()
        .key("demo-right")
        .items_center()
        .gap(10.0)
        .shrink()
        .min_w(0.0);
    if let Some(ds) = demo_session {
        right = right.child(
            glyph(
                format!("{}/{} chunks", ds.chunks_emitted, ds.total_chunks),
                ty.mono_sm,
                t.foreground_subtle,
            )
            .truncate(),
        );
    }
    if !compact {
        right =
            right.child(glyph(format!("rows {rows_count}"), ty.sm, t.foreground_subtle).truncate());
    }
    // 修复原因：macOS 无 /proc/self/statm，rss_bytes 为 0 时不要渲染误导性的 "RSS 0 MiB"。
    if rss_mib > 0 {
        right =
            right.child(glyph(format!("RSS {rss_mib} MiB"), ty.sm, t.foreground_subtle).truncate());
    }

    col()
        .key("demo-bar")
        .w_full()
        .h(34.0)
        .px(t.conversation_inset)
        .items_center()
        .gap(8.0)
        .fill(t.surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
        .clip_soft(0.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(left)
                .child(spacer())
                .child(right),
        )
}

// ── Permission confirmation dock ────────────────────────────────────────────

fn permission_detail_text(payload: &PermissionRequestPayload) -> Option<String> {
    let detail = &payload.detail;
    if detail.is_null() {
        return None;
    }
    if let Some(raw) = detail.as_str() {
        let trimmed = raw.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_string());
    }
    if let Some(obj) = detail.as_object() {
        if let Some(cmd) = obj.get("command").and_then(Value::as_str) {
            let trimmed = cmd.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        for key in [
            "path",
            "filePath",
            "file_path",
            "pattern",
            "url",
            "query",
            "description",
        ] {
            if let Some(raw) = obj.get(key).and_then(Value::as_str) {
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
        return serde_json::to_string_pretty(detail).ok();
    }
    Some(detail.to_string())
}

/// 把 wire/ZCode 的多种 kind 形态（allow_once / allowOnce / deny / reject_always）归一为显示语义。
/// 不使用正则，仅按包含关系判断 allow/approve、reject/deny 与 always。
fn permission_option_display_kind(kind: &str) -> Option<&'static str> {
    let normalized = kind.trim().to_ascii_lowercase();
    let allow = normalized.contains("allow") || normalized.contains("approve");
    let reject = normalized.contains("reject") || normalized.contains("deny");
    let always = normalized.contains("always");
    if allow && always {
        Some("allowAlways")
    } else if allow {
        Some("allowOnce")
    } else if reject && always {
        Some("rejectAlways")
    } else if reject {
        Some("rejectOnce")
    } else {
        None
    }
}

fn permission_option_label(option: &PermissionOption, s: &AppState) -> String {
    // 修复原因：Full access 切换项由官方 fullAccessOption/modeSwitch 补齐，文案对齐官方 allowAndSwitch。
    if option.option_id == PERMISSION_FULL_ACCESS_OPTION_ID {
        return match s.locale {
            Locale::ZhCn => "允许，并切换为完全访问".to_string(),
            Locale::EnUs => "Allow and switch to Full access".to_string(),
        };
    }
    // 修复原因：ZCode/demo 下发的 payload label 是英文（Allow once / Always allow / Deny），
    // 中文模式直出会中英混杂；已知 kind 按语义本地化，未知 kind 仍回退 payload label。
    if matches!(s.locale, Locale::ZhCn) {
        match permission_option_display_kind(&option.kind) {
            Some("allowOnce") => return "仅允许这一次".to_string(),
            Some("allowAlways") => return "始终允许".to_string(),
            Some("rejectOnce") => return "拒绝".to_string(),
            Some("rejectAlways") => return "始终拒绝".to_string(),
            _ => {}
        }
    }
    if !option.label.trim().is_empty() {
        return option.label.clone();
    }
    match permission_option_display_kind(&option.kind) {
        Some("allowOnce") => s.tr("chat.permission.approve"),
        Some("allowAlways") => s.tr("chat.permission.approveAlways"),
        Some("rejectOnce") => s.tr("chat.permission.deny"),
        Some("rejectAlways") => s.tr("chat.permission.denyAlways"),
        _ => option.option_id.clone(),
    }
}

fn permission_option_desc_key(option: &PermissionOption) -> Option<&'static str> {
    match permission_option_display_kind(&option.kind)? {
        "allowOnce" => Some("chat.permission.allowOnce.description"),
        "allowAlways" => Some("chat.permission.allowAlways.description.command"),
        "rejectOnce" => Some("chat.permission.denyOnce.description"),
        "rejectAlways" => Some("chat.permission.denyAlways.description.command"),
        _ => None,
    }
}

fn default_permission_option_id(payload: &PermissionRequestPayload) -> Option<String> {
    let options = payload.effective_options();
    options
        .iter()
        .find(|option| permission_option_display_kind(&option.kind) == Some("allowOnce"))
        .or_else(|| {
            options
                .iter()
                .find(|option| permission_option_display_kind(&option.kind) == Some("allowAlways"))
        })
        .or_else(|| {
            options
                .iter()
                .find(|option| option.option_id != PERMISSION_FULL_ACCESS_OPTION_ID)
        })
        .map(|option| option.option_id.clone())
}

fn active_permission_payload(s: &AppState) -> Option<PermissionRequestPayload> {
    if let Some(payload) = s.permissions.active_permission() {
        return Some(payload);
    }
    let sid = s.active_session_id.as_deref()?;
    let conv = s.conversation(sid)?;
    conv.pending_permissions
        .iter()
        .find_map(|pending| pending.permission_payload())
}

fn sync_permissions_from_active(s: &mut AppState) {
    if !s.permissions.pending.is_empty() {
        return;
    }
    let Some(sid) = s.active_session_id.clone() else {
        return;
    };
    let pending = s
        .conversations
        .get(&sid)
        .map(|conv| conv.pending_permissions.clone())
        .unwrap_or_default();
    if !pending.is_empty() {
        s.permissions.replace(pending);
    }
}

fn permission_option_row(
    index: usize,
    option: &PermissionOption,
    s: &AppState,
    t: &ZCodeTokens,
    selected_id: Option<&str>,
) -> El {
    let ty = t.typography();
    let selected = selected_id == Some(option.option_id.as_str());
    let label = permission_option_label(option, s);
    // 修复原因：中文 allowOnce 主文案与副标题同为“仅允许这一次”，去重后只展示一行。
    let subtitle = permission_option_desc_key(option)
        .map(|key| s.tr(key))
        .filter(|desc| !desc.trim().is_empty() && desc.trim() != label.trim());
    let id_press = option.option_id.clone();
    let mut option_row = row()
        .key(format!("permission-option-{}", option.option_id))
        .w_full()
        .items_center()
        .gap(12.0)
        .radius(t.radius_xl)
        .px(12.0)
        .py(8.0)
        .motion(Spring::new(0.20, 0.0))
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("radio")
        .checked(selected)
        .label(label.clone())
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.10, Easing::EASE_OUT),
        )
        .press_motion(
            Curve::tween(0.06, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            sync_permissions_from_active(s);
            let _ = s.permissions.select_option(&id_press);
            tx.animated();
        })
        .child(
            el().key(format!("permission-option-key-{}", option.option_id))
                .w(20.0)
                .shrink()
                .child(glyph(
                    format!("{}.", index + 1),
                    ty.base_medium,
                    if selected {
                        t.foreground
                    } else {
                        t.foreground_subtlest
                    },
                )),
        );
    let mut texts = col()
        .key(format!("permission-option-text-{}", option.option_id))
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(label)
                .font(ty.base_medium)
                .color(t.foreground)
                .wrap()
                .selectable(true),
        );
    if let Some(desc) = subtitle {
        texts = texts.child(
            text(desc)
                .font(TextStyle::new(t.text_base, 400.0).lh(16.0))
                .color(t.foreground_subtle)
                .wrap(),
        );
    }
    option_row = option_row.child(texts);
    option_row
}

// ── AskUser / userInput dock ────────────────────────────────────────────────

fn normalized_user_input_questions(req: &UserInputRequest) -> Vec<UserInputQuestion> {
    if req.questions.is_empty() {
        vec![UserInputQuestion {
            header: None,
            question: req.prompt.clone(),
            multi_select: false,
            options: req.options.clone(),
        }]
    } else {
        req.questions.clone()
    }
}

fn user_input_nav_button(
    key: &str,
    icon: &'static Icon,
    label: String,
    target: Option<usize>,
    t: &ZCodeTokens,
) -> El {
    let mut button = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .help(label)
        .size(24.0, 24.0)
        .center()
        .radius(t.radius_sm)
        .fill(Color::TRANSPARENT)
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.10, Easing::EASE_OUT),
        )
        .press_motion(
            Curve::tween(0.06, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .child(icons::icon_el(
            icon,
            14.0,
            if target.is_some() {
                t.foreground_subtle
            } else {
                t.foreground_subtlest
            },
        ));
    if let Some(target) = target {
        button = button
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .hover_fill(t.hover)
            .press_fill(t.selected)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.set_user_input_question(target);
                tx.instant();
            });
    } else {
        button = button.opacity(0.4);
    }
    button
}

fn user_input_option_row(
    q_idx: usize,
    q_total: usize,
    option: &UserInputOption,
    index: usize,
    selected: bool,
    multi: bool,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let marker = if multi {
        let mut box_el = row()
            .size(16.0, 16.0)
            .shrink()
            .center()
            .radius(4.0)
            .border(1.0, if selected { t.brand } else { t.border })
            .fill(if selected {
                t.brand
            } else {
                Color::TRANSPARENT
            });
        if selected {
            box_el = box_el.child(icons::icon_el(&icons::CHECK, 12.0, t.foreground_inverse));
        }
        box_el
    } else {
        row().w(18.0).shrink().child(glyph(
            format!("{}.", index + 1),
            ty.base_medium,
            if selected {
                t.foreground
            } else {
                t.foreground_subtlest
            },
        ))
    };
    let value = option.option_id.clone();
    let label = option.label.clone();
    let mut text_col = col()
        .key("user-input-option-text")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(label.clone())
                .font(ty.base_medium)
                .color(t.foreground)
                .wrap()
                .wrap_anywhere(),
        );
    if let Some(description) = option
        .description
        .as_deref()
        .map(str::trim)
        .filter(|description| !description.is_empty())
    {
        text_col = text_col.child(
            text(description.to_string())
                .font(ty.base)
                .color(t.foreground_subtle)
                .wrap()
                .wrap_anywhere(),
        );
    }
    let mut option_row = row()
        .key(format!("user-input-option-{q_idx}-{}", option.option_id))
        .w_full()
        .items_center()
        .gap(12.0)
        .radius(t.radius_xl)
        .px(12.0)
        .py(8.0)
        .motion(Spring::new(0.16, 0.0))
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role(if multi { "checkbox" } else { "option" })
        .label(label.clone())
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.10, Easing::EASE_OUT),
        )
        .press_motion(
            Curve::tween(0.06, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.toggle_user_input_option(q_idx, &value, multi);
            if !multi {
                s.user_input_custom.text.clear();
                s.user_input_custom.set_caret(0);
                s.user_input_custom_drafts.remove(&q_idx);
            }
            tx.instant();
            if !multi {
                if q_idx + 1 < q_total {
                    s.set_user_input_question(q_idx + 1);
                    tx.instant();
                } else {
                    s.submit_user_input(true);
                    tx.animated();
                    tx.focus_when_shown("composer-input", false);
                }
            }
        })
        .child(marker)
        .child(text_col);
    if multi {
        option_row = option_row.checked(selected);
    }
    option_row
}

fn user_input_dock(s: &AppState, t: &ZCodeTokens, k: &Kit) -> Option<El> {
    if s.has_active_permission() {
        return None;
    }
    let req = s.active_user_input()?;
    let ty = t.typography();
    let questions = normalized_user_input_questions(&req);
    let total_q = questions.len();
    let q_idx = s.user_input_question_idx.min(total_q.saturating_sub(1));
    let current = &questions[q_idx];
    let selected = s
        .user_input_answers
        .get(&q_idx)
        .cloned()
        .unwrap_or_default();
    let selected_value = |value: &str| selected.iter().any(|item| item == value);

    let mut question_block = col()
        .key("user-input-question-block")
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0);
    if let Some(header) = current
        .header
        .as_deref()
        .map(str::trim)
        .filter(|header| !header.is_empty())
    {
        question_block = question_block.child(
            row()
                .key("user-input-header-badge")
                .max_w_full()
                .self_start()
                .h(20.0)
                .shrink()
                .px(6.0)
                .radius(t.radius_sm)
                .border(1.0, t.border)
                .center_y()
                .child(glyph(header.to_string(), ty.xs_medium, t.foreground_subtle).truncate()),
        );
    }
    question_block = question_block.child(
        text(current.question.clone())
            .font(TextStyle::new(t.text_base, 500.0).lh(20.0))
            .color(t.foreground)
            .wrap()
            .wrap_anywhere()
            .selectable(true)
            .w_full(),
    );
    let mut header_row = row()
        .key("user-input-header")
        .w_full()
        .items_start()
        .gap(8.0)
        .child(question_block);
    if total_q > 1 {
        let prev_label = locale_text(s, "Previous question", "上一题");
        let next_label = locale_text(s, "Next question", "下一题");
        let prev = user_input_nav_button(
            "user-input-prev",
            &icons::CHEVRON_LEFT,
            prev_label,
            (q_idx > 0).then_some(q_idx - 1),
            t,
        );
        let next = user_input_nav_button(
            "user-input-next",
            &icons::CHEVRON_RIGHT,
            next_label,
            (q_idx + 1 < total_q).then_some(q_idx + 1),
            t,
        );
        header_row = header_row.child(
            row()
                .key("user-input-stepper")
                .shrink()
                .items_center()
                .gap(4.0)
                .child(prev)
                .child(row().w(44.0).justify_center().child(glyph(
                    format!("{} / {}", q_idx + 1, total_q),
                    ty.sm_medium,
                    t.foreground_subtle,
                )))
                .child(next),
        );
    }

    let multi = current.multi_select;
    let mut options_col = col()
        .key("user-input-options")
        .w_full()
        .gap(4.0)
        .role(if multi { "group" } else { "listbox" });
    for (index, option) in current.options.iter().enumerate() {
        options_col = options_col.child(user_input_option_row(
            q_idx,
            total_q,
            option,
            index,
            selected_value(&option.option_id),
            multi,
            t,
        ));
    }

    if req.free_text_allowed {
        let placeholder = locale_text(s, "Type your answer...", "输入你的回答...");
        let mut editor_kit = k.clone();
        editor_kit.metrics.text_area = Some(TextAreaMetrics {
            style: TextStyle::new(t.text_base, 400.0).lh(20.0),
            padding: 0.0,
        });
        let custom_key = format!("user-input-custom-input-{q_idx}");
        let custom_text = s.user_input_custom.text.clone();
        let custom_active = !custom_text.trim().is_empty();
        let custom_marker = if multi {
            let mut box_el = row()
                .size(16.0, 16.0)
                .shrink()
                .center()
                .radius(4.0)
                .border(1.0, if custom_active { t.brand } else { t.border })
                .fill(if custom_active {
                    t.brand
                } else {
                    Color::TRANSPARENT
                });
            if custom_active {
                box_el = box_el.child(icons::icon_el(&icons::CHECK, 12.0, t.foreground_inverse));
            }
            box_el
        } else {
            row().w(18.0).shrink().child(glyph(
                format!("{}.", current.options.len() + 1),
                ty.base_medium,
                if custom_active {
                    t.foreground
                } else {
                    t.foreground_subtlest
                },
            ))
        };
        let custom_key_focus = custom_key.clone();
        let custom_input = TextArea::new(&s.user_input_custom)
            .plain()
            .width(None)
            .auto_grow(1, 5)
            .animate_edit_layout()
            .return_inserts_newline(false)
            .label(placeholder.clone())
            .placeholder(placeholder)
            .on_edit(|s: &mut AppState| &mut s.user_input_custom)
            .on_change(move |s: &mut AppState, _tx: &mut Tx| {
                if !multi && !s.user_input_custom.text.trim().is_empty() {
                    s.user_input_answers.remove(&q_idx);
                }
                s.user_input_custom_drafts
                    .insert(s.user_input_question_idx, s.user_input_custom.text.clone());
            })
            .on_submit(move |s: &mut AppState, tx: &mut Tx| {
                if q_idx + 1 < total_q {
                    s.set_user_input_question(q_idx + 1);
                    tx.instant();
                } else {
                    s.submit_user_input(true);
                    tx.animated();
                    tx.focus_when_shown("composer-input", false);
                }
            })
            .build(&editor_kit)
            .key(custom_key.clone());
        let custom_row = row()
            .key(format!("user-input-custom-{q_idx}"))
            .w_full()
            .items_start()
            .gap(12.0)
            .radius(t.radius_xl)
            .px(12.0)
            .py(8.0)
            .fill(if custom_active {
                t.selected
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(t.hover)
            .cursor(Cursor::Text)
            .on_press(move |_s: &mut AppState, tx: &mut Tx| {
                tx.focus(custom_key_focus.clone(), false);
            })
            .child(custom_marker)
            .child(custom_input);
        options_col = options_col.child(custom_row);
    }

    let body = col()
        .key("user-input-body")
        .w_full()
        .padding(t.permission_padding)
        .gap(10.0)
        .child(header_row)
        .child(options_col);

    let hint = locale_text(
        s,
        "Use Tab / arrow keys to select, Enter or Space to choose",
        "使用 Tab / 上下键选择，回车或空格选中",
    );
    let hint_row = row()
        .key("user-input-hint")
        .items_center()
        .gap(6.0)
        .grow(1.0)
        .min_w(0.0)
        .child(icons::icon_el(&icons::INFO, 16.0, t.foreground).shrink())
        .child(glyph(hint, ty.base, t.foreground_subtle).wrap().min_w(0.0));
    let dismiss_label = locale_text(s, "Dismiss", "忽略");
    let dismiss = row()
        .key("user-input-dismiss")
        .role("button")
        .label(dismiss_label.clone())
        .help(dismiss_label.clone())
        .h(t.button_height_lg)
        .shrink()
        .px(14.0)
        .items_center()
        .justify_center()
        .radius(t.radius_lg)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .fill(Color::TRANSPARENT)
        .border(1.0, t.border)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.10, Easing::EASE_OUT),
        )
        .press_motion(
            Curve::tween(0.06, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.submit_user_input(false);
            tx.animated();
            tx.focus_when_shown("composer-input", false);
        })
        .child(glyph(dismiss_label, ty.base_medium, t.foreground));
    let last_question = q_idx + 1 >= total_q;
    let primary_label = if last_question {
        locale_text(s, "Submit", "提交")
    } else {
        locale_text(s, "Continue", "继续")
    };
    let primary = row()
        .key("user-input-primary")
        .role("button")
        .label(primary_label.clone())
        .help(primary_label.clone())
        .h(t.button_height_lg)
        .shrink()
        .px(14.0)
        .items_center()
        .justify_center()
        .radius(t.radius_lg)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .fill(t.brand)
        .hover_fill(t.brand.alpha(0.85))
        .press_fill(t.brand.alpha(0.75))
        .hover_motion(
            Curve::tween(0.12, Easing::EASE_OUT),
            Curve::tween(0.10, Easing::EASE_OUT),
        )
        .press_motion(
            Curve::tween(0.06, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if q_idx + 1 < total_q {
                s.set_user_input_question(q_idx + 1);
                tx.instant();
            } else {
                s.submit_user_input(true);
                tx.animated();
                tx.focus_when_shown("composer-input", false);
            }
        })
        .child(glyph(primary_label, ty.base_medium, t.foreground_inverse));
    let footer = row()
        .key("user-input-footer")
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .px(4.0)
        .child(hint_row)
        .child(row().shrink().gap(6.0).child(dismiss).child(primary));
    let card = col()
        .key("user-input-card")
        .w_full()
        .fill(t.popover)
        .border(1.0, t.border)
        .radius(t.radius_2xl)
        .shadow(1.0, 2.0, Color::BLACK.alpha(0.08))
        .child(body.child(footer));
    let dock = col()
        .key("user-input-dock")
        .w_full()
        .px(t.conversation_inset)
        .pt(4.0)
        .pb(16.0)
        .transition(
            Transition::asymmetric(
                Transition::offset(0.0, 6.0).combined(Transition::opacity()),
                Transition::opacity(),
            )
            .springs(SpringPair::new(
                Spring::new(0.40, 0.0),
                Spring::new(0.15, 0.0),
            )),
        )
        .child(
            col()
                .w_full()
                .max_w(t.content_max_width)
                .self_center()
                .child(card),
        );
    Some(dock)
}

fn permission_dock(s: &AppState, t: &ZCodeTokens) -> Option<El> {
    let payload = active_permission_payload(s)?;
    let ty = t.typography();
    let snapshot_pending = s
        .active_session_id
        .as_deref()
        .and_then(|sid| s.conversation(sid))
        .map(|conv| {
            conv.pending_permissions
                .iter()
                .filter(|pending| pending.permission_payload().is_some())
                .count()
        })
        .unwrap_or(0);
    let pending_count = s.permissions.pending_count().max(snapshot_pending);
    let effective_options = payload.effective_options();
    let selected_option_id = s
        .permissions
        .selected_option_id
        .clone()
        .filter(|id| {
            effective_options
                .iter()
                .any(|option| &option.option_id == id)
        })
        .or_else(|| default_permission_option_id(&payload));
    let title_style = TextStyle::new(t.text_base, 500.0).lh(t.text_base * 1.25);

    let mut header = row()
        .key("permission-header")
        .w_full()
        .items_center()
        .gap(8.0)
        .child(glyph(
            s.tr("chat.permission.title"),
            title_style,
            t.foreground_subtle,
        ));
    if !payload.tool_name.trim().is_empty() {
        header = header.child(
            row()
                .key("permission-tool")
                .h(20.0)
                .shrink()
                .px(6.0)
                .radius(t.radius_sm)
                .border(1.0, t.border)
                .center_y()
                .child(glyph(
                    payload.tool_name.clone(),
                    ty.xs_medium,
                    t.foreground_subtlest,
                )),
        );
    }
    header = header.child(spacer());
    let mut badge_text = s.tr("chat.permission.awaitingApproval");
    if pending_count > 1 {
        badge_text = format!("{badge_text} · {pending_count}");
    }
    header = header.child(
        row()
            .key("permission-badge")
            .h(t.permission_wait_badge_height)
            .shrink()
            .px(8.0)
            .radius(t.radius_full)
            .fill(t.interaction_confirmation_surface)
            .center_y()
            .child(glyph(
                badge_text,
                ty.sm_medium,
                t.interaction_confirmation_foreground,
            )),
    );

    let mut body = col()
        .key("permission-body")
        .w_full()
        .padding(t.permission_padding)
        .gap(t.permission_gap)
        .child(header);

    let summary = payload.summary.trim();
    if !summary.is_empty() {
        body = body.child(selectable_text(summary.to_string(), ty.base, t.foreground));
    }
    if let Some(detail) = permission_detail_text(&payload) {
        if detail.trim() != summary {
            body = body.child(
                col()
                    .key("permission-detail")
                    .w_full()
                    .fill(t.card)
                    .border(1.0, t.border)
                    .radius(t.radius_xl)
                    .px(12.0)
                    .py(8.0)
                    .child(
                        text(detail)
                            .font(ty.mono_sm)
                            .color(t.foreground_subtle)
                            .wrap()
                            .wrap_anywhere()
                            .selectable(true),
                    ),
            );
        }
    }

    let mut options = col()
        .key("permission-options")
        .w_full()
        .gap(4.0)
        .role("radiogroup");
    for (index, option) in effective_options.iter().enumerate() {
        options = options.child(permission_option_row(
            index,
            option,
            s,
            t,
            selected_option_id.as_deref(),
        ));
    }
    body = body.child(options);

    let hint_row = row()
        .key("permission-hint")
        .items_center()
        .gap(6.0)
        .grow(1.0)
        .min_w(0.0)
        .child(icons::icon_el(&icons::INFO, 16.0, t.foreground).shrink())
        .child(
            glyph(
                s.tr("chat.permission.keyboardHint"),
                ty.base,
                t.foreground_subtle,
            )
            .wrap()
            .min_w(0.0),
        );
    let confirm_label = s.tr("common.confirm");
    let submitting = s.permissions.submitting;
    let mut confirm = el()
        .key("permission-confirm")
        .h(t.button_height_lg)
        .shrink()
        .px(10.0)
        .radius(t.radius_lg)
        .center_y()
        .role("button")
        .label(confirm_label.clone())
        .fill(t.brand)
        .child(glyph(confirm_label, ty.base_medium, t.foreground_inverse));
    if let (Some(id), false) = (selected_option_id.clone(), submitting) {
        confirm = confirm
            .cursor(Cursor::Pointer)
            .hover_fill(t.brand.alpha(0.8))
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                sync_permissions_from_active(s);
                let chosen = s
                    .permissions
                    .selected_option_id
                    .clone()
                    .or_else(|| Some(id.clone()));
                let _ = s.reply_permission_selected(chosen.as_deref());
                tx.animated();
                tx.focus_when_shown("composer-input", false);
            });
    } else {
        confirm = confirm.opacity(if submitting { 0.6 } else { 0.5 });
    }

    let footer = row()
        .key("permission-footer")
        .w_full()
        .items_center()
        .justify_between()
        .gap(8.0)
        .px(4.0)
        .child(hint_row)
        .child(confirm);
    body = body.child(footer);

    let card = col()
        .key("permission-card")
        .w_full()
        .fill(t.popover)
        .border(1.0, t.border)
        .radius(t.permission_radius)
        .shadow(1.0, 2.0, Color::BLACK.alpha(0.08))
        .child(body);
    let dock = col()
        .key("permission-dock")
        .w_full()
        .px(t.conversation_inset)
        .pt(4.0)
        .pb(16.0)
        .transition(
            Transition::asymmetric(
                Transition::offset(0.0, 6.0).combined(Transition::opacity()),
                Transition::opacity(),
            )
            .springs(SpringPair::new(
                Spring::new(0.40, 0.0),
                Spring::new(0.15, 0.0),
            )),
        )
        .child(
            col()
                .w_full()
                .max_w(t.content_max_width)
                .self_center()
                .child(card),
        );
    Some(dock)
}
