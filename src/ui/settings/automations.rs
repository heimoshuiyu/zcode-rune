//! Automations / Off-Peak / Saved Workflows 1:1 page (ZCode 4.2.1).

use super::*;
use crate::icons;
use crate::m3_state::MainView;
use crate::theme::ZCodeTokens;

use rune::{
    Color, Cursor, El, Key, KeyEvent, TextEdit, TextStyle, Transition, Tx, col, el, row, text,
};
use rune_kit::{Kit, Loader, TextArea, TextAreaMetrics, TextInput};
use serde_json::{Value, json};

const CREATE_LIMIT: usize = 20;
const CREATE_SENTINEL: &str = "__new__";

// ── JSON / time helpers ─────────────────────────────────────────────────────

fn vstr<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn vbool(value: &Value, key: &str, fallback: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(fallback)
}

fn vint(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_u64().map(|n| n as i64))
            .or_else(|| v.as_f64().map(|n| n as i64))
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
    })
}

fn arr<'a>(value: Option<&'a Value>, key: &str) -> &'a [Value] {
    value
        .and_then(|v| v.get(key))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn opt_arr<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn scalar_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn basename(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return path.to_string();
    }
    trimmed
        .rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or(trimmed)
        .to_string()
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

fn format_datetime(ms: i64) -> String {
    if ms <= 0 {
        return "-".to_string();
    }
    let total_seconds = ms / 1000;
    let days = total_seconds.div_euclid(86_400);
    let secs = total_seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs / 3600;
    let minute = (secs % 3600) / 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

fn format_duration_ms(ms: i64) -> String {
    if ms < 0 {
        return "-".to_string();
    }
    let total = ms / 1000;
    if total < 60 {
        format!("{total}s")
    } else {
        format!("{}m {}s", total / 60, total % 60)
    }
}

fn format_duration_between(start: i64, end: i64) -> String {
    if start <= 0 || end <= start {
        return "-".to_string();
    }
    format_duration_ms(end - start)
}

fn relative_time_text(s: &AppState, target_ms: i64, now_ms: i64) -> String {
    if target_ms <= 0 {
        return "-".to_string();
    }
    let diff = target_ms - now_ms;
    let zh = is_zh(s);
    if diff.abs() < 60_000 {
        return if zh {
            "刚刚".to_string()
        } else {
            "just now".to_string()
        };
    }
    let future = diff > 0;
    let total_minutes = (diff.abs() / 60_000).max(1);
    let amount = if total_minutes < 60 {
        let m = total_minutes;
        if zh {
            format!("{m} 分钟")
        } else {
            format!("{m}m")
        }
    } else if total_minutes < 60 * 24 {
        let h = total_minutes / 60;
        if zh {
            format!("{h} 小时")
        } else {
            format!("{h}h")
        }
    } else {
        let d = total_minutes / (60 * 24);
        if zh {
            format!("{d} 天")
        } else {
            format!("{d}d")
        }
    };
    if future {
        if zh {
            format!("{amount}后")
        } else {
            format!("in {amount}")
        }
    } else if zh {
        format!("{amount}前")
    } else {
        format!("{amount} ago")
    }
}

// ── Local UI helpers ────────────────────────────────────────────────────────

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

fn text_input(
    edit: &TextEdit,
    placeholder: &str,
    key: &str,
    on_edit: impl for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + 'static,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    TextInput::new(edit)
        .plain()
        .width(None)
        .height(32.0)
        .placeholder(placeholder.to_string())
        .text_style(ty.base)
        .on_edit(on_edit)
        .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant())
        .build(k)
        .key(key.to_string())
}

fn text_area(
    edit: &TextEdit,
    placeholder: &str,
    key: &str,
    min_rows: usize,
    max_rows: usize,
    on_edit: impl for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + 'static,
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
        .placeholder(placeholder.to_string())
        .on_edit(on_edit)
        .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant())
        .on_key_preview(|_s: &mut AppState, ev: &KeyEvent, _tx: &mut Tx| ev.key == Key::Escape)
        .build(&editor_kit)
        .key(key.to_string())
}

fn chip(label: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .h(22.0)
        .px(7.0)
        .items_center()
        .justify_center()
        .radius(6.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .child(
            text(label.to_string())
                .font(ty.xs_medium)
                .color(t.foreground_subtle),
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

fn white_icon_btn(
    key: &str,
    icon: &'static rune::Icon,
    label: &str,
    enabled: bool,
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
        .opacity(if enabled { 1.0 } else { 0.45 })
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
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

fn white_text_btn(
    key: &str,
    label: &str,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    row()
        .key(key.to_string())
        .h(30.0)
        .px(10.0)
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
        .opacity(if enabled { 1.0 } else { 0.45 })
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
            tx.instant();
        })
        .child(
            text(label.to_string())
                .font(ty.sm_medium)
                .color(t.primary_foreground),
        )
}

fn white_chevron_btn(
    key: &str,
    label: &str,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    el().key(key.to_string())
        .size(30.0, 30.0)
        .shrink_by(0.0)
        .center()
        .radius(8.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.to_string())
        .fill(t.brand)
        .hover(t.brand.alpha(0.88))
        .press(t.selected)
        .opacity(if enabled { 1.0 } else { 0.45 })
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
            tx.instant();
        })
        .child(
            rune::icon(&icons::CHEVRON_DOWN, 14.0)
                .color(t.primary_foreground)
                .a11y_hidden(),
        )
}

fn pill_tab(
    key: &str,
    label: &str,
    selected: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    row()
        .key(key.to_string())
        .h(30.0)
        .px(12.0)
        .items_center()
        .justify_center()
        .radius(999.0)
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
        .label(label.to_string())
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            on_press(s, tx);
            tx.instant();
        })
        .child(
            text(label.to_string())
                .font(ty.sm_medium)
                .color(if selected {
                    t.foreground
                } else {
                    t.foreground_subtle
                }),
        )
}

fn title_tab(
    key: &str,
    label: &str,
    selected: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    text(label.to_string())
        .key(key.to_string())
        .font(ty.settings_title)
        .color(if selected {
            t.foreground
        } else {
            t.foreground_subtle
        })
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("tab")
        .a11y_selected(selected)
        .label(label.to_string())
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            on_press(s, tx);
            tx.instant();
        })
}

fn info_banner(key: &str, message: &str, tone: BadgeTone, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let (fill, border, ink) = match tone {
        BadgeTone::Danger => (
            t.destructive_surface,
            t.destructive,
            t.destructive_surface_foreground,
        ),
        BadgeTone::Warning => (t.warning_surface, t.warning, t.warning_surface_foreground),
        BadgeTone::Success => (t.success_surface, t.success, t.success_surface_foreground),
        _ => (t.surface, t.border, t.foreground_subtle),
    };
    row()
        .key(key.to_string())
        .w_full()
        .items_center()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .radius(10.0)
        .fill(fill)
        .border(1.0, border)
        .child(icons::icon_el(&icons::INFO, 14.0, ink))
        .child(
            text(message.to_string())
                .font(ty.sm)
                .color(ink)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap(),
        )
}

fn bordered_hint(key: &str, message: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .key(key.to_string())
        .w_full()
        .items_center()
        .justify_center()
        .px(12.0)
        .py(14.0)
        .radius(10.0)
        .fill(t.background)
        .border(1.0, t.border)
        .child(
            text(message.to_string())
                .font(ty.sm)
                .color(t.foreground_subtle)
                .wrap(),
        )
}

fn status_tone(key: &str) -> BadgeTone {
    match key {
        "active" => BadgeTone::Success,
        "paused" => BadgeTone::Neutral,
        "completed" => BadgeTone::Neutral,
        "failed" => BadgeTone::Danger,
        _ => BadgeTone::Neutral,
    }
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

fn keep_awake_row(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let checked = s.official_bool("keepAwakeWhileRunning", false);
    row()
        .key("automations-keep-awake-row")
        .w_full()
        .min_h(44.0)
        .items_center()
        .gap(8.0)
        .px(12.0)
        .py(10.0)
        .radius(10.0)
        .fill(t.surface)
        .child(icons::icon_el(&icons::INFO, 14.0, t.foreground_subtle))
        .child(
            text(loc(
                s,
                "ZCode 运行会话时保持电脑唤醒。",
                "Keep your computer awake while ZCode is running a chat.",
            ))
            .font(ty.sm)
            .color(t.foreground_subtle)
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .wrap(),
        )
        .child(toggle_btn(
            "automations-keep-awake-toggle",
            checked,
            move |s: &mut AppState, _tx: &mut Tx| {
                let next = !s.official_bool("keepAwakeWhileRunning", false);
                patch_official(s, "keepAwakeWhileRunning", json!(next));
            },
            t,
        ))
}

fn local_workspace_options(s: &AppState) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for project in &s.projects {
        if project.deleted {
            continue;
        }
        let Some(root) = project.primary_root.as_deref().map(str::trim) else {
            continue;
        };
        if root.is_empty() {
            continue;
        }
        if !out.iter().any(|(_, path)| path == root) {
            out.push((project.name.clone(), root.to_string()));
        }
    }
    if let Some(session) = s.active_session() {
        let path = session.workspace_path.trim();
        if !path.is_empty() && !out.iter().any(|(_, existing)| existing == path) {
            out.push((basename(path), path.to_string()));
        }
    }
    out
}

fn default_workspace(s: &AppState) -> Option<String> {
    local_workspace_options(s)
        .into_iter()
        .next()
        .map(|(_, path)| path)
}

fn workspace_label(s: &AppState, path: &str) -> String {
    local_workspace_options(s)
        .into_iter()
        .find(|(_, candidate)| candidate == path)
        .map(|(label, _)| label)
        .unwrap_or_else(|| {
            if path.trim().is_empty() {
                loc(s, "无可用项目", "No available project")
            } else {
                basename(path)
            }
        })
}

// ── Schedule rule helpers ───────────────────────────────────────────────────

fn normalize_rule_unit(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().as_str() {
        "hour" | "hourly" | "hours" => "hour",
        "week" | "weekly" | "weeks" => "week",
        "month" | "monthly" | "months" | "year" | "yearly" => "month",
        _ => "day",
    }
}

fn wire_rule_unit(unit: &str) -> &'static str {
    match unit {
        "hour" => "hourly",
        "week" => "weekly",
        "month" => "monthly",
        _ => "daily",
    }
}

fn rule_unit_label(s: &AppState, unit: &str) -> String {
    match unit {
        "hour" => loc(s, "每小时", "Every hour"),
        "week" => loc(s, "每周", "Every week"),
        "month" => loc(s, "每月", "Every month"),
        _ => loc(s, "每天", "Every day"),
    }
}

fn rule_days(rule: &Value) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for key in ["daysOfWeek", "weekdays", "days"] {
        if let Some(value) = rule.get(key) {
            if let Some(items) = value.as_array() {
                for item in items {
                    let day = item
                        .as_u64()
                        .map(|n| n as u8)
                        .or_else(|| item.as_str().and_then(|s| s.trim().parse::<u8>().ok()));
                    if let Some(day) = day {
                        if day <= 6 && !out.contains(&day) {
                            out.push(day);
                        }
                    }
                }
                if !out.is_empty() {
                    break;
                }
            } else if let Some(raw) = value.as_str() {
                for part in raw.split(',') {
                    if let Ok(day) = part.trim().parse::<u8>() {
                        if day <= 6 && !out.contains(&day) {
                            out.push(day);
                        }
                    }
                }
                if !out.is_empty() {
                    break;
                }
            }
        }
    }
    out.sort_by_key(|day| if *day == 0 { 7 } else { *day });
    out
}

fn weekday_label(s: &AppState, day: u8) -> String {
    match day {
        0 => loc(s, "日", "Sun"),
        1 => loc(s, "一", "Mon"),
        2 => loc(s, "二", "Tue"),
        3 => loc(s, "三", "Wed"),
        4 => loc(s, "四", "Thu"),
        5 => loc(s, "五", "Fri"),
        _ => loc(s, "六", "Sat"),
    }
}

fn rule_days_joined(s: &AppState, days: &[u8]) -> String {
    let ordered = [1u8, 2, 3, 4, 5, 6, 0];
    let parts: Vec<String> = ordered
        .iter()
        .filter(|day| days.contains(day))
        .map(|day| weekday_label(s, *day))
        .collect();
    if is_zh(s) {
        parts.join("、")
    } else {
        parts.join(", ")
    }
}

fn describe_rule(s: &AppState, rule: &Value) -> String {
    let unit = normalize_rule_unit(vstr(rule, "unit"));
    let interval = rule
        .get("interval")
        .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|n| n as u64)))
        .unwrap_or(1)
        .max(1);
    let hour = vint(rule, "hour").unwrap_or(9).clamp(0, 23);
    let minute = vint(rule, "minute").unwrap_or(0).clamp(0, 59);
    let time = format!("{hour:02}:{minute:02}");
    match unit {
        "hour" => {
            if interval <= 1 {
                if is_zh(s) {
                    format!("每小时的第 {minute} 分")
                } else {
                    format!("Every hour at :{minute:02}")
                }
            } else if is_zh(s) {
                format!("每 {interval} 小时的第 {minute} 分")
            } else {
                format!("Every {interval} hours at :{minute:02}")
            }
        }
        "week" => {
            let days = rule_days(rule);
            let days = if days.is_empty() { vec![1] } else { days };
            let is_workdays = days == vec![1, 2, 3, 4, 5];
            if interval <= 1 && is_workdays {
                if is_zh(s) {
                    format!("每工作日 {time}")
                } else {
                    format!("Every weekday at {time}")
                }
            } else {
                let names = rule_days_joined(s, &days);
                if is_zh(s) {
                    format!("每 {interval} 周的周{names}，{time}")
                } else {
                    format!("Every {interval} weeks on {names} at {time}")
                }
            }
        }
        "month" => {
            let day = vint(rule, "dayOfMonth")
                .or_else(|| {
                    rule.get("monthDays")
                        .and_then(Value::as_array)
                        .and_then(|items| items.first())
                        .and_then(|v| v.as_i64())
                })
                .unwrap_or(1)
                .clamp(1, 31);
            if interval <= 1 {
                if is_zh(s) {
                    format!("每月 {day} 号 {time}")
                } else {
                    format!("Monthly on day {day} at {time}")
                }
            } else if is_zh(s) {
                format!("每 {interval} 个月的 {day} 日，{time}")
            } else {
                format!("Every {interval} months on day {day} at {time}")
            }
        }
        _ => {
            if interval <= 1 {
                if is_zh(s) {
                    format!("每天 {time}")
                } else {
                    format!("Daily at {time}")
                }
            } else if is_zh(s) {
                format!("每 {interval} 天 {time}")
            } else {
                format!("Every {interval} days at {time}")
            }
        }
    }
}

fn describe_cron(s: &AppState, cron: &str) -> String {
    let trimmed = cron.trim();
    let fields: Vec<&str> = trimmed.split_whitespace().collect();
    if fields.len() != 5 {
        return trimmed.to_string();
    }
    let minute = fields[0].parse::<u32>().unwrap_or(0);
    let hour = fields[1].parse::<u32>().unwrap_or(9);
    let dom = fields[2];
    let dow = fields[4];
    let time = format!("{:02}:{:02}", hour.min(23), minute.min(59));
    if dow == "1-5" {
        return if is_zh(s) {
            format!("每工作日 {time}")
        } else {
            format!("Every weekday at {time}")
        };
    }
    if !dow.contains('*') {
        let mut days = Vec::new();
        for part in dow.split(',') {
            if let Ok(day) = part.trim().parse::<u8>() {
                if day <= 6 {
                    days.push(day);
                }
            }
        }
        if !days.is_empty() {
            let names = rule_days_joined(s, &days);
            return if is_zh(s) {
                format!("每周{names} {time}")
            } else {
                format!("Weekly on {names} at {time}")
            };
        }
    }
    if !dom.contains('*') && dom != "?" {
        if let Ok(day) = dom.parse::<u32>() {
            return if is_zh(s) {
                format!("每月 {day} 号 {time}")
            } else {
                format!("Monthly on day {day} at {time}")
            };
        }
    }
    if fields[1].contains('/') {
        let interval = fields[1]
            .split('/')
            .nth(1)
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(1);
        return if interval <= 1 {
            if is_zh(s) {
                format!("每小时的第 {minute} 分")
            } else {
                format!("Every hour at :{minute:02}")
            }
        } else if is_zh(s) {
            format!("每 {interval} 小时的第 {minute} 分")
        } else {
            format!("Every {interval} hours at :{minute:02}")
        };
    }
    if is_zh(s) {
        format!("每天 {time}")
    } else {
        format!("Daily at {time}")
    }
}

fn automation_schedule_summary(s: &AppState, automation: &Value) -> String {
    if let Some(rule) = automation.get("scheduleRule").filter(|v| v.is_object()) {
        let unit = vstr(rule, "unit").trim();
        if !unit.is_empty() {
            return describe_rule(s, rule);
        }
    }
    let cron = {
        let raw = vstr(automation, "cronExpr").trim();
        if raw.is_empty() {
            vstr(automation, "scheduleText").trim().to_string()
        } else {
            raw.to_string()
        }
    };
    if cron.is_empty() {
        loc(s, "未设置计划", "No schedule")
    } else if cron.contains('*') || cron.split_whitespace().count() == 5 {
        describe_cron(s, &cron)
    } else {
        cron
    }
}

fn cron_from_rule_values(
    unit: &str,
    interval: u32,
    hour: u32,
    minute: u32,
    days: &[u8],
    day_of_month: u32,
) -> String {
    match unit {
        "hour" => {
            if interval <= 1 {
                format!("{minute} * * * *")
            } else {
                format!("{minute} */{interval} * * *")
            }
        }
        "week" => {
            let days = if days.is_empty() {
                vec![1u8]
            } else {
                days.to_vec()
            };
            if days == vec![1, 2, 3, 4, 5] && interval <= 1 {
                format!("{minute} {hour} * * 1-5")
            } else if interval <= 1 {
                let joined: Vec<String> = days.iter().map(|d| d.to_string()).collect();
                format!("{minute} {hour} * * {}", joined.join(","))
            } else {
                format!("{minute} {hour} * * 1")
            }
        }
        "month" => {
            format!("{minute} {hour} {day_of_month} * *")
        }
        _ => {
            if interval <= 1 {
                format!("{minute} {hour} * * *")
            } else {
                format!("{minute} {hour} */{interval} * *")
            }
        }
    }
}

fn current_rule_preview(s: &AppState) -> String {
    let unit = normalize_rule_unit(&s.m3.auto_edit_unit);
    let interval =
        s.m3.auto_edit_interval
            .text
            .trim()
            .parse::<u32>()
            .unwrap_or(1)
            .clamp(1, 200);
    let hour =
        s.m3.auto_edit_hour
            .text
            .trim()
            .parse::<u32>()
            .unwrap_or(9)
            .min(23);
    let minute =
        s.m3.auto_edit_minute
            .text
            .trim()
            .parse::<u32>()
            .unwrap_or(0)
            .min(59);
    let mut days: Vec<u8> = s.m3.auto_edit_days.iter().copied().collect();
    days.sort_by_key(|d| if *d == 0 { 7 } else { *d });
    let rule = json!({
        "unit": unit,
        "interval": interval,
        "hour": hour,
        "minute": minute,
        "daysOfWeek": days,
        "dayOfMonth": 1,
    });
    describe_rule(s, &rule)
}

fn parse_bounded_u32(text: &str, min: u32, max: u32) -> Result<u32, ()> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(());
    }
    match trimmed.parse::<u32>() {
        Ok(value) if value >= min && value <= max => Ok(value),
        _ => Err(()),
    }
}

fn edit_rule_from_automation(s: &mut AppState, automation: &Value) {
    let rule = automation
        .get("scheduleRule")
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or_else(|| json!({ "unit": "day", "interval": 1, "hour": 9, "minute": 0 }));
    let unit = normalize_rule_unit(vstr(&rule, "unit"));
    let interval = vint(&rule, "interval").unwrap_or(1).clamp(1, 200);
    let hour = vint(&rule, "hour").unwrap_or(9).clamp(0, 23);
    let minute = vint(&rule, "minute").unwrap_or(0).clamp(0, 59);
    let mut days = rule_days(&rule);
    if days.is_empty() {
        days = vec![1, 2, 3, 4, 5];
    }
    s.m3.auto_edit_unit = unit.to_string();
    s.m3.auto_edit_interval.replace_text(interval.to_string());
    s.m3.auto_edit_hour.replace_text(format!("{hour:02}"));
    s.m3.auto_edit_minute.replace_text(format!("{minute:02}"));
    s.m3.auto_edit_days.clear();
    for day in days {
        s.m3.auto_edit_days.insert(day);
    }
    let recurring = rule
        .get("recurring")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| vbool(automation, "recurring", true));
    s.m3.auto_edit_recurring = recurring;
    let max_runs = vint(&rule, "maxRuns")
        .or_else(|| vint(automation, "maxRuns"))
        .filter(|n| *n > 0);
    s.m3.auto_edit_max_runs
        .replace_text(max_runs.map(|n| n.to_string()).unwrap_or_default());
    let workspace = vstr(automation, "workspacePath").trim();
    s.m3.auto_edit_workspace = if workspace.is_empty() {
        default_workspace(s)
    } else {
        Some(workspace.to_string())
    };
}

// ── Templates ───────────────────────────────────────────────────────────────

struct AutoTemplate {
    id: &'static str,
    zh_title: &'static str,
    en_title: &'static str,
    zh_desc: &'static str,
    en_desc: &'static str,
    zh_prompt: &'static str,
    en_prompt: &'static str,
    unit: &'static str,
    hour: &'static str,
    minute: &'static str,
    days: &'static [u8],
    zh_summary: &'static str,
    en_summary: &'static str,
}

const AUTO_TEMPLATES: &[AutoTemplate] = &[
    AutoTemplate {
        id: "morning-briefing",
        zh_title: "晨会动态",
        en_title: "Morning briefing",
        zh_desc: "汇总最近的代码变更、待办事项与风险，生成今日晨会摘要。",
        en_desc: "Summarize recent code changes, follow-ups, and risks for today's standup.",
        zh_prompt: "汇总当前项目最近的代码变更、待办事项和潜在风险，输出简明的晨会摘要。",
        en_prompt: "Summarize recent code changes, follow-ups, and potential risks for this project as a concise standup briefing.",
        unit: "week",
        hour: "09",
        minute: "00",
        days: &[1, 2, 3, 4, 5],
        zh_summary: "每工作日 09:00",
        en_summary: "Every weekday at 09:00",
    },
    AutoTemplate {
        id: "risk-scan",
        zh_title: "风险扫描",
        en_title: "Risk scan",
        zh_desc: "扫描高风险的代码改动与潜在缺陷，给出修复建议。",
        en_desc: "Scan high-risk changes and likely bugs, with suggested fixes.",
        zh_prompt: "检查当前项目最近的高风险改动，识别潜在缺陷和回归风险，并给出具体修复建议。",
        en_prompt: "Review recent high-risk changes in this project, identify likely bugs or regressions, and suggest concrete fixes.",
        unit: "day",
        hour: "10",
        minute: "00",
        days: &[],
        zh_summary: "每天 10:00",
        en_summary: "Daily at 10:00",
    },
    AutoTemplate {
        id: "release-notes",
        zh_title: "发布简报",
        en_title: "Release notes",
        zh_desc: "整理本次发布内容、验证结果与注意事项。",
        en_desc: "Draft release notes with changes, validation results, and caveats.",
        zh_prompt: "根据最近合并的改动整理一份发布简报，包含主要变更、验证结果和上线注意事项。",
        en_prompt: "Draft release notes from recently merged changes, including highlights, validation results, and rollout notes.",
        unit: "week",
        hour: "16",
        minute: "00",
        days: &[5],
        zh_summary: "每周五 16:00",
        en_summary: "Every week on Fri at 16:00",
    },
    AutoTemplate {
        id: "docs-sync",
        zh_title: "文档同步检查",
        en_title: "Docs sync check",
        zh_desc: "检查文档与代码是否保持一致，列出需要更新的内容。",
        en_desc: "Check that docs still match the code and list what needs updating.",
        zh_prompt: "检查当前项目的文档与代码实现是否一致，列出过期或缺失的文档内容并给出更新建议。",
        en_prompt: "Check whether this project's docs match the implementation, list stale or missing sections, and suggest updates.",
        unit: "week",
        hour: "15",
        minute: "00",
        days: &[3],
        zh_summary: "每周三 15:00",
        en_summary: "Every week on Wed at 15:00",
    },
];

fn open_automation_create(s: &mut AppState, template: Option<&AutoTemplate>) {
    s.m3.auto_editing_id = Some(CREATE_SENTINEL.to_string());
    s.m3.auto_runs_open_id = None;
    s.m3.auto_create_menu_open = false;
    s.m3.confirm_delete_key = None;
    s.m3.data.remove("autoUiFormError");
    s.m3.data.remove("autoUiNotice");
    s.m3.data.remove("autoUiEditTab");
    match template {
        Some(tpl) => {
            s.m3.auto_title
                .replace_text(if is_zh(s) { tpl.zh_title } else { tpl.en_title }.to_string());
            s.m3.auto_prompt.replace_text(
                if is_zh(s) {
                    tpl.zh_prompt
                } else {
                    tpl.en_prompt
                }
                .to_string(),
            );
            s.m3.auto_edit_unit = tpl.unit.to_string();
            s.m3.auto_edit_interval.replace_text("1".to_string());
            s.m3.auto_edit_hour.replace_text(tpl.hour.to_string());
            s.m3.auto_edit_minute.replace_text(tpl.minute.to_string());
            s.m3.auto_edit_days.clear();
            for day in tpl.days {
                s.m3.auto_edit_days.insert(*day);
            }
        }
        None => {
            s.m3.auto_title.replace_text(String::new());
            s.m3.auto_prompt.replace_text(String::new());
            s.m3.auto_edit_unit = "day".to_string();
            s.m3.auto_edit_interval.replace_text("1".to_string());
            s.m3.auto_edit_hour.replace_text("09".to_string());
            s.m3.auto_edit_minute.replace_text("00".to_string());
            s.m3.auto_edit_days.clear();
            for day in [1u8, 2, 3, 4, 5] {
                s.m3.auto_edit_days.insert(day);
            }
        }
    }
    s.m3.auto_edit_recurring = true;
    s.m3.auto_edit_max_runs.replace_text(String::new());
    s.m3.auto_edit_workspace = default_workspace(s);
}

fn open_automation_edit(s: &mut AppState, automation: &Value) {
    let id = vstr(automation, "id").to_string();
    s.m3.auto_editing_id = Some(id);
    s.m3.auto_runs_open_id = None;
    s.m3.auto_create_menu_open = false;
    s.m3.confirm_delete_key = None;
    s.m3.data.remove("autoUiFormError");
    s.m3.data.remove("autoUiNotice");
    s.m3.data.remove("autoUiEditTab");
    s.m3.auto_title
        .replace_text(vstr(automation, "title").to_string());
    s.m3.auto_prompt
        .replace_text(vstr(automation, "prompt").to_string());
    edit_rule_from_automation(s, automation);
}

fn normalize_offpeak_permission_mode(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().as_str() {
        "guarded" => "guarded",
        "plan" => "plan",
        "yolo" => "yolo",
        _ => "build",
    }
}

fn offpeak_permission_label(s: &AppState, mode: &str) -> String {
    match normalize_offpeak_permission_mode(mode) {
        "guarded" => loc(s, "自主模式", "Autonomous mode"),
        "plan" => loc(s, "计划模式", "Plan mode"),
        "yolo" => loc(s, "完全访问", "Full access"),
        _ => loc(s, "变更前确认", "Ask before changes"),
    }
}

fn normalize_offpeak_reasoning(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().as_str() {
        "low" => "low",
        "high" => "high",
        "max" => "max",
        _ => "medium",
    }
}

fn offpeak_reasoning_label(s: &AppState, level: &str) -> String {
    match normalize_offpeak_reasoning(level) {
        "low" => loc(s, "低", "Low"),
        "high" => loc(s, "高", "High"),
        "max" => loc(s, "最高", "Max"),
        _ => loc(s, "中", "Medium"),
    }
}

fn offpeak_default_model_id(s: &AppState) -> String {
    if let Some(selection) = s.models.active_selection.as_ref() {
        let model_id = selection.model_id.trim();
        if !model_id.is_empty() {
            return model_id.to_string();
        }
    }
    for provider in &s.models.providers {
        if let Some(model) = provider
            .models
            .iter()
            .find(|model| !model.model_id.trim().is_empty())
        {
            return model.model_id.trim().to_string();
        }
    }
    String::new()
}

fn offpeak_default_reasoning(s: &AppState) -> String {
    s.models
        .active_selection
        .as_ref()
        .and_then(|selection| selection.reasoning_level())
        .map(normalize_offpeak_reasoning)
        .unwrap_or("medium")
        .to_string()
}

fn offpeak_selected_model(s: &AppState) -> Option<(String, String)> {
    let stored_provider =
        s.m3.data
            .get("offpeakProviderId")
            .and_then(Value::as_str)
            .unwrap_or("");
    let active_provider = s
        .models
        .active_selection
        .as_ref()
        .map(|selection| selection.provider_id.as_str())
        .unwrap_or("");
    let model_id = s.m3.offpeak_model_id.trim();
    if model_id.is_empty() {
        if let Some(selection) = s.models.active_selection.as_ref() {
            let active_model = selection.model_id.trim();
            if !active_model.is_empty()
                && s.models
                    .find_model(&selection.provider_id, active_model)
                    .is_some()
            {
                return Some((selection.provider_id.clone(), active_model.to_string()));
            }
        }
        for provider in &s.models.providers {
            if let Some(model) = provider
                .models
                .iter()
                .find(|model| !model.model_id.trim().is_empty())
            {
                return Some((
                    provider.provider_id.clone(),
                    model.model_id.trim().to_string(),
                ));
            }
        }
        return None;
    }
    for preferred in [stored_provider, active_provider] {
        if !preferred.is_empty() && s.models.find_model(preferred, model_id).is_some() {
            return Some((preferred.to_string(), model_id.to_string()));
        }
    }
    for provider in &s.models.providers {
        if provider
            .models
            .iter()
            .any(|model| model.model_id.trim() == model_id)
        {
            return Some((provider.provider_id.clone(), model_id.to_string()));
        }
    }
    if !stored_provider.is_empty() {
        return Some((stored_provider.to_string(), model_id.to_string()));
    }
    None
}

fn open_offpeak_create(s: &mut AppState) {
    s.m3.offpeak_form_open = true;
    s.m3.offpeak_tab = "tasks".to_string();
    s.m3.data.remove("autoOffpeakEditingId");
    s.m3.data.remove("autoUiFormError");
    s.m3.data.remove("offpeakOpenSelect");
    s.m3.data.remove("offpeakProviderId");
    s.m3.confirm_delete_key = None;
    s.m3.offpeak_title.replace_text(String::new());
    s.m3.offpeak_prompt.replace_text(String::new());
    s.m3.offpeak_workspace = default_workspace(s);
    s.m3.offpeak_permission_mode = "build".to_string();
    s.m3.offpeak_model_id = offpeak_default_model_id(s);
    s.m3.offpeak_reasoning = offpeak_default_reasoning(s);
    if let Some((provider_id, _)) = offpeak_selected_model(s) {
        s.m3.data
            .insert("offpeakProviderId".to_string(), json!(provider_id));
    }
}

fn open_offpeak_edit(s: &mut AppState, task: &Value) {
    s.m3.offpeak_form_open = true;
    s.m3.offpeak_tab = "tasks".to_string();
    s.m3.data
        .insert("autoOffpeakEditingId".to_string(), json!(vstr(task, "id")));
    s.m3.data.remove("autoUiFormError");
    s.m3.data.remove("offpeakOpenSelect");
    s.m3.data.remove("offpeakProviderId");
    s.m3.confirm_delete_key = None;
    s.m3.offpeak_title
        .replace_text(vstr(task, "title").to_string());
    s.m3.offpeak_prompt
        .replace_text(vstr(task, "prompt").to_string());
    let workspace = vstr(task, "workspacePath").trim();
    s.m3.offpeak_workspace = if workspace.is_empty() {
        default_workspace(s)
    } else {
        Some(workspace.to_string())
    };
    s.m3.offpeak_permission_mode =
        normalize_offpeak_permission_mode(vstr(task, "permissionMode")).to_string();
    let selection = task.get("modelSelection").filter(|value| value.is_object());
    let provider_id = selection
        .and_then(|value| value.get("providerId"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let model_id = selection
        .and_then(|value| value.get("modelId"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let reasoning = selection
        .and_then(|value| value.get("options"))
        .and_then(|value| value.get("reasoningLevel"))
        .and_then(Value::as_str)
        .unwrap_or("");
    s.m3.offpeak_model_id = if model_id.is_empty() {
        offpeak_default_model_id(s)
    } else {
        model_id
    };
    s.m3.offpeak_reasoning = normalize_offpeak_reasoning(reasoning).to_string();
    if !provider_id.is_empty() {
        s.m3.data
            .insert("offpeakProviderId".to_string(), json!(provider_id));
    } else if let Some((resolved_provider, _)) = offpeak_selected_model(s) {
        s.m3.data
            .insert("offpeakProviderId".to_string(), json!(resolved_provider));
    }
}

// ── Page shell ──────────────────────────────────────────────────────────────

pub fn view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let data = s.m3_get("automations");
    let dynamic_workflow = data
        .map(|value| vbool(value, "dynamicWorkflowEnabled", true))
        .unwrap_or(true);
    let mut page_tab = if s.m3.auto_page_tab.as_str() == "workflow" && dynamic_workflow {
        "workflow"
    } else {
        "automations"
    };
    if !dynamic_workflow {
        page_tab = "automations";
    }

    let mut root = col().key("automations-page-view").w_full().gap(16.0);

    let mut tabs = row()
        .key("automations-page-title-tabs")
        .items_center()
        .gap(24.0)
        .role("tablist")
        .label(loc(s, "自动化页面", "Automations page"))
        .child(title_tab(
            "automations-title-tab-automation",
            &loc(s, "自动化", "Automations"),
            page_tab == "automations",
            |s: &mut AppState, tx: &mut Tx| {
                s.m3.auto_page_tab = "automations".to_string();
                s.m3.auto_editing_id = None;
                s.m3.auto_runs_open_id = None;
                s.m3.offpeak_form_open = false;
                s.m3.auto_create_menu_open = false;
                s.m3.confirm_delete_key = None;
                s.m3.wf_launch_id = None;
                s.m3.wf_meta_editing = false;
                s.m3.data.remove("autoUiNotice");
                s.m3.data.remove("wfUiLaunchError");
                tx.instant();
            },
            t,
        ));
    if dynamic_workflow {
        tabs = tabs.child(title_tab(
            "automations-title-tab-workflow",
            &loc(s, "工作流", "Workflows"),
            page_tab == "workflow",
            |s: &mut AppState, tx: &mut Tx| {
                s.m3.auto_page_tab = "workflow".to_string();
                s.m3.auto_editing_id = None;
                s.m3.auto_runs_open_id = None;
                s.m3.offpeak_form_open = false;
                s.m3.auto_create_menu_open = false;
                s.m3.confirm_delete_key = None;
                s.m3.wf_selected_id = None;
                s.m3.wf_launch_id = None;
                s.m3.wf_meta_editing = false;
                s.m3.data.remove("wfUiMoveId");
                s.m3.data.remove("wfUiLaunchError");
                tx.instant();
            },
            t,
        ));
    }
    root = root.child(tabs);

    let subtitle = if page_tab == "workflow" {
        loc(
            s,
            "保存在已打开项目里的工作流，填好参数就能再跑一次。",
            "Workflows saved in your open projects. Fill in the arguments and run them again.",
        )
    } else {
        loc(
            s,
            "创建定时任务，或排队在闲时算力空闲时后台执行。",
            "Schedule recurring tasks or queue background work that runs during idle time.",
        )
    };
    root = root.child(
        text(subtitle)
            .key("automations-page-subtitle")
            .font(ty.sm)
            .color(t.foreground_subtle)
            .w_full()
            .min_w(0.0)
            .wrap(),
    );

    let body = if page_tab == "workflow" {
        workflows_section(s, t, k, data)
    } else {
        automations_section(s, t, k, data)
    };
    root.child(body)
}

// ── Automations list / edit ─────────────────────────────────────────────────

fn automation_status_key(automation: &Value) -> &'static str {
    let status = vstr(automation, "status").to_lowercase();
    let dispatch = vstr(automation, "dispatchStatus").to_lowercase();
    let last_error = vstr(automation, "lastError");
    if status == "failed" || dispatch.contains("fail") || !last_error.trim().is_empty() {
        return "failed";
    }
    if status == "completed" {
        return "completed";
    }
    if !vbool(automation, "enabled", true) || status == "paused" {
        return "paused";
    }
    "active"
}

fn automation_filter_matches(automation: &Value, filter: &str) -> bool {
    if filter == "all" {
        return true;
    }
    let key = automation_status_key(automation);
    match filter {
        "failed" => key == "failed",
        "completed" => key == "completed",
        "inProgress" => key == "active" || key == "paused",
        _ => true,
    }
}

fn offpeak_filter_matches(task: &Value, filter: &str) -> bool {
    if filter == "all" {
        return true;
    }
    let status = vstr(task, "status").to_lowercase();
    match filter {
        "completed" => status == "completed",
        "failed" => status == "failed" || status == "cancelled",
        "inProgress" => status == "queued" || status == "paused" || status == "running",
        _ => true,
    }
}

fn offpeak_status_key(task: &Value) -> &'static str {
    match vstr(task, "status").to_lowercase().as_str() {
        "queued" | "scheduled" | "pending" => "queued",
        "paused" => "paused",
        "running" | "active" => "running",
        "completed" | "succeeded" => "completed",
        "failed" => "failed",
        "cancelled" | "canceled" => "cancelled",
        _ => "queued",
    }
}

fn offpeak_status_label(s: &AppState, status: &str) -> String {
    match status {
        "queued" => loc(s, "等待闲时算力", "Waiting for idle compute"),
        "paused" => loc(s, "已暂停", "Paused"),
        "running" => loc(s, "运行中", "Running"),
        "completed" => loc(s, "已完成", "Succeeded"),
        "failed" => loc(s, "失败", "Failed"),
        "cancelled" => loc(s, "已取消", "Cancelled"),
        _ => status.to_string(),
    }
}

fn offpeak_status_tone(status: &str) -> BadgeTone {
    match status {
        "queued" | "paused" => BadgeTone::Warning,
        "running" => BadgeTone::Success,
        "completed" => BadgeTone::Success,
        "failed" => BadgeTone::Danger,
        _ => BadgeTone::Neutral,
    }
}

struct GateInfo {
    enabled: bool,
    eligible: bool,
    quota_remaining: Option<i64>,
    message: String,
}

fn offpeak_gate(data: Option<&Value>) -> GateInfo {
    let gate = data
        .and_then(|v| v.get("offPeakGate"))
        .filter(|v| v.is_object());
    let enabled = gate.map(|g| vbool(g, "enabled", true)).unwrap_or(true);
    let eligible = gate.map(|g| vbool(g, "eligible", true)).unwrap_or(true);
    let quota_remaining = gate.and_then(|g| vint(g, "quotaRemaining"));
    let message = gate
        .map(|g| vstr(g, "message").trim().to_string())
        .unwrap_or_default();
    GateInfo {
        enabled,
        eligible,
        quota_remaining,
        message,
    }
}

fn gate_message_text(s: &AppState, raw: &str) -> String {
    let code = raw.trim();
    match code {
        "off_peak_disabled" => loc(
            s,
            "闲时任务当前未开启。",
            "Idle-time tasks are currently not enabled.",
        ),
        "coding_plan_required" => loc(s, "仅限 coding plan 用户使用", "Coding plan users only"),
        "availability_unavailable" => loc(
            s,
            "暂时无法确认创建资格，请刷新后重试。",
            "Could not verify availability. Refresh and try again.",
        ),
        "quota_unavailable" => loc(
            s,
            "闲时任务额度已用完，请稍后再试。",
            "Free tier limit reached. Try again later.",
        ),
        _ => code.to_string(),
    }
}

fn gate_block_message(s: &AppState, gate: &GateInfo) -> Option<String> {
    if !gate.enabled {
        let message = gate.message.trim();
        return Some(if message.is_empty() {
            loc(s, "仅限 coding plan 用户使用", "Coding plan users only")
        } else {
            gate_message_text(s, message)
        });
    }
    if !gate.eligible {
        let message = gate.message.trim();
        return Some(if message.is_empty() {
            loc(s, "仅限 coding plan 用户使用", "Coding plan users only")
        } else {
            gate_message_text(s, message)
        });
    }
    if gate.quota_remaining.is_some_and(|n| n <= 0) {
        let message = gate.message.trim();
        return Some(if message.is_empty() {
            loc(
                s,
                "闲时任务额度已用完，请稍后再试。",
                "Free tier limit reached. Try again later.",
            )
        } else {
            gate_message_text(s, message)
        });
    }
    None
}

fn notice_banner(s: &AppState, t: &ZCodeTokens) -> Option<El> {
    let message =
        s.m3.data
            .get("autoUiNotice")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())?
            .to_string();
    let ty = t.typography();
    Some(
        row()
            .key("automations-notice")
            .w_full()
            .items_center()
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .radius(10.0)
            .fill(t.surface)
            .border(1.0, t.border)
            .child(icons::icon_el(&icons::INFO, 14.0, t.foreground_subtle))
            .child(
                text(message)
                    .font(ty.sm)
                    .color(t.foreground_subtle)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .wrap(),
            )
            .child(
                el().key("automations-notice-dismiss")
                    .size(20.0, 20.0)
                    .shrink_by(0.0)
                    .center()
                    .radius(4.0)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .role("button")
                    .label(loc(s, "关闭提示", "Dismiss"))
                    .hover_fill(t.hover)
                    .transition(Transition::none())
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        s.m3.data.remove("autoUiNotice");
                        tx.instant();
                    })
                    .child(
                        rune::icon(&icons::X, 11.0)
                            .color(t.foreground_subtle)
                            .a11y_hidden(),
                    ),
            ),
    )
}

fn set_notice(s: &mut AppState, message: &str) {
    s.m3.data.insert("autoUiNotice".to_string(), json!(message));
}

fn automations_section(s: &AppState, t: &ZCodeTokens, k: &Kit, data: Option<&Value>) -> El {
    let ty = t.typography();
    let loading = s.m3_is_loading("automations.list") || s.m3_is_loading("automations");
    let error = s
        .m3_error("automations")
        .map(str::to_string)
        .or_else(|| s.m3_error("automations.list").map(str::to_string));
    let mut root = col().key("automations-section").w_full().gap(14.0);

    if let Some(value) = data {
        if !vbool(value, "available", true) {
            return root.child(host_only_box(s, "自动化", "Automations", t));
        }
    }

    if let Some(error) = error.clone() {
        root = root.child(error_box(&error, t).key("automations-error"));
    }
    if let Some(notice) = notice_banner(s, t) {
        root = root.child(notice);
    }

    if data.is_none() {
        if loading {
            return root.child(
                loading_box(&loc(s, "正在加载自动化…", "Loading automations…"), t, k)
                    .key("automations-loading"),
            );
        }
        let mut empty = col()
            .key("automations-unloaded")
            .w_full()
            .items_center()
            .gap(10.0);
        empty = empty.child(
            text(loc(s, "暂无自动化", "No automations yet"))
                .font(ty.base_medium)
                .color(t.foreground),
        );
        empty = empty.child(pill_btn(
            "automations-reload",
            &loc(s, "刷新", "Refresh"),
            false,
            true,
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.m3_rpc("automations.list", json!({}));
                tx.instant();
            },
            t,
        ));
        return root.child(empty);
    }

    let data = data.unwrap();
    let automations = arr(Some(data), "automations");
    let off_peak = arr(Some(data), "offPeak");
    let gate = offpeak_gate(Some(data));

    let editing_id = s.m3.auto_editing_id.clone();
    if let Some(editing) = editing_id {
        let is_create = editing == CREATE_SENTINEL;
        let existing = if is_create {
            None
        } else {
            automations
                .iter()
                .find(|item| vstr(item, "id") == editing.as_str())
        };
        root = root.child(automation_edit_view(
            s,
            t,
            k,
            if is_create {
                None
            } else {
                Some(editing.as_str())
            },
            existing,
        ));
        return root;
    }

    let inner_tab = if s.m3.auto_inner_tab.as_str() == "idle" {
        "idle"
    } else {
        "scheduled"
    };
    if inner_tab == "idle" && s.m3.offpeak_form_open {
        root = root.child(offpeak_edit_view(s, t, k, data, off_peak));
        return root;
    }

    // Inner tabs + actions.
    let mut tab_row = row()
        .key("automations-inner-tabs")
        .w_full()
        .items_center()
        .gap(8.0)
        .flex_wrap()
        .child(pill_tab(
            "automations-tab-scheduled",
            &loc(s, "定时任务", "Scheduled tasks"),
            inner_tab == "scheduled",
            |s: &mut AppState, _tx: &mut Tx| {
                s.m3.auto_inner_tab = "scheduled".to_string();
                s.m3.auto_status_filter = "all".to_string();
                s.m3.auto_create_menu_open = false;
                s.m3.offpeak_form_open = false;
                s.m3.confirm_delete_key = None;
            },
            t,
        ))
        .child(pill_tab(
            "automations-tab-idle",
            &loc(s, "闲时任务", "Idle-time task"),
            inner_tab == "idle",
            |s: &mut AppState, _tx: &mut Tx| {
                s.m3.auto_inner_tab = "idle".to_string();
                s.m3.auto_status_filter = "all".to_string();
                s.m3.auto_create_menu_open = false;
                s.m3.offpeak_form_open = false;
                s.m3.confirm_delete_key = None;
            },
            t,
        ))
        .child(el().grow(1.0));

    let refresh_btn: El = if loading {
        row()
            .key("automations-refresh-loading")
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
            "automations-refresh",
            &icons::REFRESH_CW,
            &loc(s, "刷新", "Refresh"),
            |s: &mut AppState, tx: &mut Tx| {
                s.m3_rpc("automations.list", json!({}));
                tx.instant();
            },
            t,
        )
    };
    tab_row = tab_row.child(refresh_btn);

    if inner_tab == "scheduled" {
        let count = automations.len();
        let limit_reached = count >= CREATE_LIMIT;
        let menu_open = s.m3.auto_create_menu_open;
        let create_main = white_icon_btn(
            "automations-create-scheduled",
            &icons::PLUS,
            &loc(s, "创建定时任务", "Create scheduled task"),
            true,
            move |s: &mut AppState, _tx: &mut Tx| {
                if s.m3_get("automations")
                    .map(|v| arr(Some(v), "automations").len() >= CREATE_LIMIT)
                    .unwrap_or(false)
                {
                    set_notice(
                        s,
                        &if is_zh(s) {
                            format!(
                                "最多可保留 {CREATE_LIMIT} 个定时任务（包含已暂停、已完成和失败任务），请先删除一个任务后再创建。"
                            )
                        } else {
                            format!(
                                "You can keep up to {CREATE_LIMIT} scheduled tasks, including paused, completed, and failed tasks. Delete one before creating another."
                            )
                        },
                    );
                    s.m3.auto_create_menu_open = false;
                    return;
                }
                open_automation_create(s, None);
            },
            t,
        );
        let create_chevron = white_chevron_btn(
            "automations-create-menu-toggle",
            &loc(s, "创建", "Create"),
            true,
            |s: &mut AppState, _tx: &mut Tx| {
                s.m3.auto_create_menu_open = !s.m3.auto_create_menu_open;
            },
            t,
        );
        tab_row = tab_row.child(
            row()
                .items_center()
                .gap(2.0)
                .child(create_main)
                .child(create_chevron),
        );
        let _ = (limit_reached, menu_open);
    } else {
        let blocked = gate_block_message(s, &gate);
        let create_offpeak = white_icon_btn(
            "offpeak-create-button",
            &icons::PLUS,
            &loc(s, "创建闲时任务", "Create idle-time task"),
            blocked.is_none(),
            move |s: &mut AppState, _tx: &mut Tx| {
                let gate = offpeak_gate(s.m3_get("automations"));
                if let Some(message) = gate_block_message(s, &gate) {
                    set_notice(s, &message);
                    return;
                }
                open_offpeak_create(s);
            },
            t,
        );
        tab_row = tab_row.child(create_offpeak);
    }
    root = root.child(tab_row);

    if inner_tab == "scheduled" && s.m3.auto_create_menu_open {
        let via_chat = loc(
            s,
            "每个工作日 9 点，汇总当前项目的代码变更和待跟进事项。",
            "Every weekday at 9 AM, summarize code changes and follow-ups for this project.",
        );
        root = root.child(
            col()
                .key("automations-create-menu")
                .w_full()
                .max_w(260.0)
                .padding(6.0)
                .gap(2.0)
                .radius(10.0)
                .fill(t.popover)
                .border(1.0, t.popover_border)
                .child(
                    row()
                        .key("automations-create-via-chat")
                        .w_full()
                        .h(32.0)
                        .px(8.0)
                        .items_center()
                        .radius(6.0)
                        .hover(t.hover)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .role("button")
                        .label(loc(s, "去会话中创建", "Create in chat"))
                        .transition(Transition::none())
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            if s.m3_get("automations")
                                .map(|v| arr(Some(v), "automations").len() >= CREATE_LIMIT)
                                .unwrap_or(false)
                            {
                                set_notice(
                                    s,
                                    &if is_zh(s) {
                                        format!("最多可保留 {CREATE_LIMIT} 个定时任务（包含已暂停、已完成和失败任务），请先删除一个任务后再创建。")
                                    } else {
                                        format!("You can keep up to {CREATE_LIMIT} scheduled tasks, including paused, completed, and failed tasks. Delete one before creating another.")
                                    },
                                );
                                s.m3.auto_create_menu_open = false;
                                return;
                            }
                            open_automation_create(s, None);
                            s.m3.auto_prompt.replace_text(via_chat.clone());
                            s.m3.auto_create_menu_open = false;
                            tx.instant();
                        })
                        .child(
                            text(loc(s, "去会话中创建", "Create in chat"))
                                .font(ty.sm)
                                .color(t.foreground),
                        ),
                ),
        );
    }

    root = root.child(keep_awake_row(s, t));

    if inner_tab == "scheduled" {
        root = root.child(status_filter_row(
            s,
            t,
            &automations,
            |item, filter| automation_filter_matches(item, filter),
            |item| automation_status_key(item),
        ));
        let filter = s.m3.auto_status_filter.as_str();
        let filtered: Vec<&Value> = automations
            .iter()
            .filter(|item| automation_filter_matches(item, filter))
            .collect();

        if automations.is_empty() {
            root = root.child(empty_scheduled_card(s, t));
        } else {
            root = root.child(
                row()
                    .key("automations-created-header")
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(
                        text(loc(s, "已创建任务", "Task created"))
                            .font(ty.sm_medium)
                            .color(t.foreground_subtle)
                            .grow(1.0),
                    )
                    .child(chip(&format!("{}", automations.len()), t)),
            );
            if filtered.is_empty() {
                root = root.child(bordered_hint(
                    "automations-filter-empty",
                    &loc(s, "没有符合条件的任务", "No tasks match this filter"),
                    t,
                ));
            } else {
                let mut grid = row().key("automations-list").w_full().gap(16.0).flex_wrap();
                for item in filtered {
                    grid = grid.child(automation_card(s, t, k, item));
                }
                root = root.child(grid);
            }
        }
        root = root.child(scheduled_templates_section(s, t));
    } else {
        root = root.child(offpeak_gate_card(s, t, &gate));
        root = root.child(status_filter_row(
            s,
            t,
            &off_peak,
            |item, filter| offpeak_filter_matches(item, filter),
            |item| offpeak_status_key(item),
        ));
        let filter = s.m3.auto_status_filter.as_str();
        let mut filtered: Vec<&Value> = off_peak
            .iter()
            .filter(|item| offpeak_filter_matches(item, filter))
            .collect();
        filtered.sort_by_key(|item| {
            -vint(item, "createdAt")
                .or_else(|| vint(item, "created_at"))
                .unwrap_or(0)
        });
        if off_peak.is_empty() {
            root = root.child(bordered_hint(
                "offpeak-list-empty",
                &loc(
                    s,
                    "还没有闲时任务。创建一个，让它在算力空闲时免费执行。",
                    "No idle-time tasks yet. Create one to run it during off-peak hours at no extra cost.",
                ),
                t,
            ));
        } else if filtered.is_empty() {
            root = root.child(bordered_hint(
                "offpeak-filter-empty",
                &loc(s, "没有符合条件的任务", "No tasks match this filter"),
                t,
            ));
        } else {
            let mut grid = row().key("offpeak-list").w_full().gap(16.0).flex_wrap();
            for task in filtered {
                grid = grid.child(offpeak_card(s, t, k, task));
            }
            root = root.child(grid);
        }
    }

    root
}

fn status_filter_row(
    s: &AppState,
    t: &ZCodeTokens,
    _items: &[Value],
    _matches: impl Fn(&Value, &str) -> bool,
    _status: impl Fn(&Value) -> &'static str,
) -> El {
    let current = s.m3.auto_status_filter.as_str();
    let mut row_el = row()
        .key("automations-status-filters")
        .w_full()
        .items_center()
        .gap(8.0)
        .flex_wrap();
    for (value, zh, en) in [
        ("all", "全部", "All"),
        ("inProgress", "进行中", "In progress"),
        ("completed", "已完成", "Completed"),
        ("failed", "失败", "Failed"),
    ] {
        let label = loc(s, zh, en);
        let value_owned = value.to_string();
        row_el = row_el.child(pill_tab(
            &format!("automations-status-filter-{}", value),
            &label,
            current == value,
            move |s: &mut AppState, _tx: &mut Tx| {
                s.m3.auto_status_filter = value_owned.clone();
            },
            t,
        ));
    }
    row_el
}

fn empty_scheduled_card(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let create_main = white_text_btn(
        "automations-empty-create",
        &loc(s, "创建定时任务", "Create scheduled task"),
        true,
        |s: &mut AppState, _tx: &mut Tx| {
            open_automation_create(s, None);
        },
        t,
    );
    let create_chevron = white_chevron_btn(
        "automations-empty-create-toggle",
        &loc(s, "创建", "Create"),
        true,
        |s: &mut AppState, _tx: &mut Tx| {
            s.m3.auto_create_menu_open = !s.m3.auto_create_menu_open;
        },
        t,
    );
    // 4.2.1 空态：仅保留居中的「创建定时任务 ▾」纯文字主按钮与箭头。
    col()
        .key("automations-empty-state")
        .w_full()
        .min_h(226.0)
        .items_center()
        .justify_center()
        .gap(10.0)
        .padding(24.0)
        .radius(16.0)
        .fill(t.background)
        .border(1.0, t.border)
        .child(
            text(loc(s, "还没有定时任务", "No scheduled tasks yet."))
                .font(ty.base_medium)
                .color(t.foreground),
        )
        .child(
            text(loc(
                s,
                "创建一个任务，按周期自动运行你的指令。",
                "Create a task to run a prompt on a recurring schedule.",
            ))
            .font(ty.sm)
            .color(t.foreground_subtle)
            .wrap(),
        )
        .child(
            row()
                .key("automations-empty-actions")
                .items_center()
                .justify_center()
                .gap(2.0)
                .child(create_main)
                .child(create_chevron),
        )
}

fn scheduled_templates_section(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let root = col().key("automations-templates").w_full().gap(10.0).child(
        text(loc(s, "定时任务模板", "Scheduled task template"))
            .font(ty.base_medium)
            .color(t.foreground_subtle),
    );
    let mut grid = col().key("automations-templates-grid").w_full().gap(16.0);
    for (row_idx, chunk) in AUTO_TEMPLATES.chunks(2).enumerate() {
        let mut pair = row()
            .key(format!("automations-templates-row-{row_idx}"))
            .w_full()
            .gap(16.0)
            .flex_wrap();
        for template in chunk {
            let title = if is_zh(s) {
                template.zh_title
            } else {
                template.en_title
            };
            let desc = if is_zh(s) {
                template.zh_desc
            } else {
                template.en_desc
            };
            let summary = if is_zh(s) {
                template.zh_summary
            } else {
                template.en_summary
            };
            let template_id = template.id.to_string();
            pair = pair.child(
                col()
                    .key(format!("automations-template-{}", template.id))
                    .grow(1.0)
                    .shrink()
                    .min_w(260.0)
                    .min_h(114.0)
                    .gap(8.0)
                    .padding(12.0)
                    .radius(12.0)
                    .fill(t.background)
                    .border(1.0, t.border)
                    .hover(t.hover)
                    .press(t.selected)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .focus_ring(2.0, 1.0, t.border_focus)
                    .role("button")
                    .label(title.to_string())
                    .transition(Transition::none())
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        if let Some(tpl) = AUTO_TEMPLATES.iter().find(|item| item.id == template_id)
                        {
                            open_automation_create(s, Some(tpl));
                        }
                        tx.instant();
                    })
                    .child(
                        row()
                            .w_full()
                            .items_center()
                            .gap(8.0)
                            .child(icons::icon_el(
                                match template.id {
                                    "morning-briefing" => &icons::TARGET,
                                    "risk-scan" => &icons::ACTIVITY,
                                    "release-notes" => &icons::FILE_TEXT,
                                    _ => &icons::LIST,
                                },
                                16.0,
                                t.foreground_subtle,
                            ))
                            .child(
                                text(title)
                                    .font(ty.base_medium)
                                    .color(t.foreground)
                                    .grow(1.0)
                                    .shrink()
                                    .min_w(0.0)
                                    .truncate(),
                            ),
                    )
                    .child(
                        text(desc)
                            .font(ty.base)
                            .color(t.foreground_subtle)
                            .w_full()
                            .min_w(0.0)
                            .wrap()
                            .max_lines(2),
                    )
                    .child(
                        text(summary)
                            .font(ty.base)
                            .color(t.foreground_subtle)
                            .truncate(),
                    ),
            );
        }
        grid = grid.child(pair);
    }
    root.child(grid)
}

fn automation_card(s: &AppState, t: &ZCodeTokens, _k: &Kit, automation: &Value) -> El {
    let ty = t.typography();
    let id = vstr(automation, "id").to_string();
    let title = {
        let raw = vstr(automation, "title").trim();
        if raw.is_empty() {
            id.clone()
        } else {
            raw.to_string()
        }
    };
    let prompt = vstr(automation, "prompt").trim().to_string();
    let status = automation_status_key(automation);
    let status_label = match status {
        "active" => loc(s, "运行中", "Active"),
        "paused" => loc(s, "已暂停", "Paused"),
        "completed" => loc(s, "已完成", "Completed"),
        _ => loc(s, "已失败", "Failure"),
    };
    let summary = automation_schedule_summary(s, automation);
    let now = crate::state::now_ms();
    let next_run = vint(automation, "nextRunAt").unwrap_or(0);
    let next_text = if status == "active" && next_run > now {
        Some(if is_zh(s) {
            format!("下次运行 {}", relative_time_text(s, next_run, now))
        } else {
            format!("Next run {}", relative_time_text(s, next_run, now))
        })
    } else {
        None
    };
    let run_count = vint(automation, "runCount").unwrap_or(0);
    let workspace = vstr(automation, "workspacePath").trim().to_string();
    let last_error = vstr(automation, "lastError").trim().to_string();

    let edit_auto = automation.clone();
    let mut main_click = col()
        .key(format!("automations-card-main-{}", id))
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(title.clone())
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            open_automation_edit(s, &edit_auto);
            tx.instant();
        })
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text(title.clone())
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                )
                .child(badge(&status_label, status_tone(status), t)),
        );
    if !prompt.is_empty() {
        main_click = main_click.child(
            text(prompt.clone())
                .font(ty.sm)
                .color(t.foreground_subtle)
                .w_full()
                .min_w(0.0)
                .wrap(),
        );
    }
    let mut meta_parts: Vec<String> = Vec::new();
    if !summary.is_empty() {
        meta_parts.push(summary);
    }
    if let Some(next_text) = next_text {
        meta_parts.push(next_text);
    }
    if !workspace.is_empty() {
        meta_parts.push(workspace_label(s, &workspace));
    }
    if !meta_parts.is_empty() {
        main_click = main_click.child(
            text(meta_parts.join(" · "))
                .font(ty.xs)
                .color(t.foreground_subtle)
                .truncate(),
        );
    }
    if !last_error.is_empty() {
        main_click = main_click
            .child(error_box(&last_error, t).key(format!("automations-card-error-{}", id)));
    }

    let id_run = id.clone();
    let run_btn = small_btn(
        &format!("automations-card-run-{}", id),
        &loc(s, "立即运行", "Run now"),
        true,
        false,
        move |s: &mut AppState, _tx: &mut Tx| {
            s.m3_rpc(
                "automations.mutate",
                json!({"action": "runNow", "id": id_run.clone()}),
            );
            set_notice(s, &loc(s, "已触发，即将运行", "Triggered — starting soon"));
        },
        t,
    );
    let enabled = vbool(automation, "enabled", true);
    let id_toggle = id.clone();
    let toggle_label = if enabled {
        loc(s, "暂停", "Pause")
    } else {
        loc(s, "继续", "Continue")
    };
    let mut actions = row()
        .key(format!("automations-card-actions-{}", id))
        .w_full()
        .items_center()
        .gap(6.0)
        .flex_wrap()
        .child(run_btn);
    if status != "completed" && status != "failed" {
        actions = actions.child(small_btn(
            &format!("automations-card-toggle-{}", id),
            &toggle_label,
            true,
            false,
            move |s: &mut AppState, _tx: &mut Tx| {
                s.m3_rpc(
                    "automations.mutate",
                    json!({
                        "action": "toggle",
                        "id": id_toggle.clone(),
                        "payload": {"enabled": !enabled},
                    }),
                );
            },
            t,
        ));
    }
    let tag = format!("autoDelete:{}", id);
    let confirming = s.m3.confirm_delete_key.as_deref() == Some(tag.as_str());
    let id_delete = id.clone();
    let tag_click = tag.clone();
    let delete_label = if confirming {
        loc(s, "确认删除", "Confirm delete")
    } else {
        loc(s, "删除", "Delete")
    };
    actions = actions.child(small_btn(
        &format!("automations-card-delete-{}", id),
        &delete_label,
        true,
        true,
        move |s: &mut AppState, _tx: &mut Tx| {
            if s.m3.confirm_delete_key.as_deref() == Some(tag_click.as_str()) {
                s.m3.confirm_delete_key = None;
                s.m3_rpc(
                    "automations.mutate",
                    json!({"action": "delete", "id": id_delete.clone()}),
                );
                if s.m3.auto_editing_id.as_deref() == Some(id_delete.as_str()) {
                    s.m3.auto_editing_id = None;
                    s.m3.auto_runs_open_id = None;
                }
            } else {
                s.m3.confirm_delete_key = Some(tag_click.clone());
            }
        },
        t,
    ));
    actions = actions.child(el().grow(1.0)).child(chip(
        &if is_zh(s) {
            format!("已运行 {} 次", run_count)
        } else {
            format!("Ran {} times", run_count)
        },
        t,
    ));

    col()
        .key(format!("automations-card-{}", id))
        .grow(1.0)
        .min_w(300.0)
        .gap(8.0)
        .padding(12.0)
        .radius(12.0)
        .fill(t.background)
        .border(1.0, t.border)
        .opacity(if status == "completed" { 0.6 } else { 1.0 })
        .child(main_click)
        .child(actions)
}

fn automation_edit_view(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    editing_id: Option<&str>,
    existing: Option<&Value>,
) -> El {
    let ty = t.typography();
    let is_create = editing_id.is_none();
    let id = editing_id.unwrap_or("").to_string();
    let show_history = !is_create && s.m3.auto_runs_open_id.as_deref() == Some(id.as_str());
    let title = if is_create {
        loc(s, "新建定时任务", "New scheduled task")
    } else {
        loc(s, "编辑定时任务", "Edit scheduled task")
    };
    let subtitle = if is_create {
        loc(
            s,
            "配置任务的执行时间、指令和运行方式。",
            "Configure when this task runs, what it does, and how it works.",
        )
    } else {
        loc(
            s,
            "调整此任务的执行时间、指令和运行方式。",
            "Adjust when this task runs, what it does, and how it works.",
        )
    };
    let mut root = col().key("automation-edit-view").w_full().gap(14.0);

    let back = icon_btn(
        "automation-edit-back",
        &icons::ARROW_LEFT,
        &loc(s, "返回", "Back"),
        |s: &mut AppState, tx: &mut Tx| {
            s.m3.auto_editing_id = None;
            s.m3.auto_runs_open_id = None;
            s.m3.auto_create_menu_open = false;
            s.m3.confirm_delete_key = None;
            s.m3.data.remove("autoUiFormError");
            s.m3.data.remove("autoUiEditTab");
            tx.instant();
        },
        t,
    );
    let mut header_row = row()
        .key("automation-edit-header")
        .w_full()
        .items_center()
        .gap(10.0)
        .flex_wrap()
        .child(back)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(text(title).font(ty.lg).color(t.foreground))
                .child(
                    text(subtitle)
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .w_full()
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    if !is_create {
        let history_label = loc(s, "历史", "History");
        let settings_label = loc(s, "设置", "Settings");
        let id_history = id.clone();
        header_row = header_row.child(
            row()
                .items_center()
                .gap(6.0)
                .child(pill_tab(
                    "automation-edit-tab-settings",
                    &settings_label,
                    !show_history,
                    |s: &mut AppState, _tx: &mut Tx| {
                        s.m3.auto_runs_open_id = None;
                        s.m3.data
                            .insert("autoUiEditTab".to_string(), json!("settings"));
                    },
                    t,
                ))
                .child(pill_tab(
                    "automation-edit-tab-history",
                    &history_label,
                    show_history,
                    move |s: &mut AppState, _tx: &mut Tx| {
                        let target_id =
                            s.m3.auto_editing_id
                                .clone()
                                .unwrap_or_else(|| id_history.clone());
                        s.m3.auto_runs_open_id = Some(target_id.clone());
                        s.m3.data
                            .insert("autoUiEditTab".to_string(), json!("history"));
                        s.m3_rpc(
                            "automations.runs",
                            json!({"action": "list", "automationId": target_id}),
                        );
                    },
                    t,
                )),
        );
    }
    root = root.child(header_row);

    if show_history {
        return root.child(automation_runs_panel(s, t, k, &id));
    }

    let save_label = if is_create {
        loc(s, "创建定时任务", "Create scheduled task")
    } else {
        loc(s, "保存", "Save")
    };
    let id_save = id.clone();
    let save_btn = white_icon_btn(
        "automation-edit-save",
        &icons::CHECK,
        &save_label,
        true,
        move |s: &mut AppState, _tx: &mut Tx| {
            let title = s.m3.auto_title.text.trim().to_string();
            if title.is_empty() {
                s.m3.data.insert(
                    "autoUiFormError".to_string(),
                    json!(loc(s, "请填写任务标题。", "Task title is required.")),
                );
                return;
            }
            let prompt = s.m3.auto_prompt.text.trim().to_string();
            if prompt.is_empty() {
                s.m3.data.insert(
                    "autoUiFormError".to_string(),
                    json!(loc(s, "请填写任务指令。", "Instructions are required.")),
                );
                return;
            }
            let unit = normalize_rule_unit(&s.m3.auto_edit_unit).to_string();
            let interval = match parse_bounded_u32(&s.m3.auto_edit_interval.text, 1, 200) {
                Ok(value) => value,
                Err(()) => {
                    s.m3.data.insert(
                        "autoUiFormError".to_string(),
                        json!(loc(
                            s,
                            "间隔必须是 1 到 200 的整数。",
                            "Interval must be an integer between 1 and 200.",
                        )),
                    );
                    return;
                }
            };
            let hour = match parse_bounded_u32(&s.m3.auto_edit_hour.text, 0, 23) {
                Ok(value) => value,
                Err(()) => {
                    s.m3.data.insert(
                        "autoUiFormError".to_string(),
                        json!(loc(
                            s,
                            "小时必须是 0 到 23 的整数。",
                            "Hour must be an integer between 0 and 23."
                        )),
                    );
                    return;
                }
            };
            let minute = match parse_bounded_u32(&s.m3.auto_edit_minute.text, 0, 59) {
                Ok(value) => value,
                Err(()) => {
                    s.m3.data.insert(
                        "autoUiFormError".to_string(),
                        json!(loc(
                            s,
                            "分钟必须是 0 到 59 的整数。",
                            "Minute must be an integer between 0 and 59."
                        )),
                    );
                    return;
                }
            };
            let days: Vec<u8> = {
                let mut values: Vec<u8> = s.m3.auto_edit_days.iter().copied().collect();
                values.sort_by_key(|d| if *d == 0 { 7 } else { *d });
                values
            };
            let max_runs = if s.m3.auto_edit_max_runs.text.trim().is_empty() {
                None
            } else {
                match s.m3.auto_edit_max_runs.text.trim().parse::<u32>() {
                    Ok(value) if value > 0 => Some(value),
                    _ => {
                        s.m3.data.insert(
                            "autoUiFormError".to_string(),
                            json!(loc(
                                s,
                                "最大运行次数必须是正整数。",
                                "Max runs must be a positive integer.",
                            )),
                        );
                        return;
                    }
                }
            };
            let workspace =
                s.m3.auto_edit_workspace
                    .clone()
                    .filter(|path| !path.trim().is_empty())
                    .or_else(|| default_workspace(s));
            let Some(workspace) = workspace else {
                s.m3.data.insert(
                    "autoUiFormError".to_string(),
                    json!(loc(
                        s,
                        "请先打开一个可用项目，再创建定时任务。",
                        "Open an available project before creating a scheduled task.",
                    )),
                );
                return;
            };
            let existing_rule = if id_save.is_empty() {
                None
            } else {
                s.m3_get("automations").and_then(|data| {
                    arr(Some(data), "automations")
                        .iter()
                        .find(|item| vstr(item, "id") == id_save.as_str())
                        .and_then(|item| item.get("scheduleRule"))
                        .filter(|value| value.is_object())
                        .cloned()
                })
            };
            let day_of_month = existing_rule
                .as_ref()
                .and_then(|rule| vint(rule, "dayOfMonth"))
                .unwrap_or(1)
                .clamp(1, 31) as u32;
            let month = existing_rule
                .as_ref()
                .and_then(|rule| vint(rule, "month"))
                .unwrap_or(1)
                .clamp(1, 12) as u32;
            let recurring = s.m3.auto_edit_recurring;
            let wire_unit = wire_rule_unit(&unit);
            let cron = cron_from_rule_values(&unit, interval, hour, minute, &days, day_of_month);
            let mut rule_map = serde_json::Map::new();
            rule_map.insert("unit".to_string(), json!(wire_unit));
            rule_map.insert("interval".to_string(), json!(interval));
            rule_map.insert("hour".to_string(), json!(hour));
            rule_map.insert("minute".to_string(), json!(minute));
            rule_map.insert("daysOfWeek".to_string(), json!(days));
            rule_map.insert("dayOfMonth".to_string(), json!(day_of_month));
            rule_map.insert("month".to_string(), json!(month));
            rule_map.insert("recurring".to_string(), json!(recurring));
            if let Some(max_runs) = max_runs {
                rule_map.insert("maxRuns".to_string(), json!(max_runs));
            }
            if let Some(end_date) = existing_rule
                .as_ref()
                .and_then(|rule| rule.get("endDate"))
                .cloned()
            {
                rule_map.insert("endDate".to_string(), end_date);
            }
            let rule = Value::Object(rule_map);
            let mut payload = serde_json::Map::new();
            payload.insert("title".to_string(), json!(title));
            payload.insert("prompt".to_string(), json!(prompt));
            payload.insert("cronExpr".to_string(), json!(cron));
            payload.insert("scheduleRule".to_string(), rule);
            payload.insert("recurring".to_string(), json!(recurring));
            payload.insert("workspacePath".to_string(), json!(workspace));
            if let Some(max_runs) = max_runs {
                payload.insert("maxRuns".to_string(), json!(max_runs));
            }
            if !id_save.is_empty() {
                payload.insert("scheduleEditedByUser".to_string(), json!(true));
            }
            let payload = Value::Object(payload);
            s.m3.data.remove("autoUiFormError");
            s.m3.data.remove("autoUiNotice");
            if id_save.is_empty() {
                s.m3_rpc(
                    "automations.mutate",
                    json!({"action": "create", "payload": payload}),
                );
            } else {
                s.m3_rpc(
                    "automations.mutate",
                    json!({"action": "update", "id": id_save.clone(), "payload": payload}),
                );
            }
            s.m3.auto_editing_id = None;
            s.m3.auto_runs_open_id = None;
            s.m3.confirm_delete_key = None;
        },
        t,
    );
    let mut actions_row = row()
        .key("automation-edit-actions")
        .w_full()
        .items_center()
        .gap(8.0)
        .flex_wrap()
        .child(save_btn);
    if !is_create {
        let id_run = id.clone();
        actions_row = actions_row.child(small_btn(
            "automation-edit-run-now",
            &loc(s, "立即运行", "Run now"),
            true,
            false,
            move |s: &mut AppState, _tx: &mut Tx| {
                s.m3_rpc(
                    "automations.mutate",
                    json!({"action": "runNow", "id": id_run.clone()}),
                );
                set_notice(s, &loc(s, "已触发，即将运行", "Triggered — starting soon"));
            },
            t,
        ));
        if let Some(item) = existing {
            let enabled = vbool(item, "enabled", true);
            let id_toggle = id.clone();
            let label = if enabled {
                loc(s, "暂停", "Pause")
            } else {
                loc(s, "继续", "Continue")
            };
            actions_row = actions_row.child(small_btn(
                "automation-edit-toggle",
                &label,
                true,
                false,
                move |s: &mut AppState, _tx: &mut Tx| {
                    s.m3_rpc(
                        "automations.mutate",
                        json!({
                            "action": "toggle",
                            "id": id_toggle.clone(),
                            "payload": {"enabled": !enabled},
                        }),
                    );
                },
                t,
            ));
        }
        let tag = format!("autoEditDelete:{}", id);
        let confirming = s.m3.confirm_delete_key.as_deref() == Some(tag.as_str());
        let id_delete = id.clone();
        let tag_click = tag.clone();
        let label = if confirming {
            loc(s, "确认删除", "Confirm delete")
        } else {
            loc(s, "删除", "Delete")
        };
        actions_row = actions_row.child(small_btn(
            "automation-edit-delete",
            &label,
            true,
            true,
            move |s: &mut AppState, _tx: &mut Tx| {
                if s.m3.confirm_delete_key.as_deref() == Some(tag_click.as_str()) {
                    s.m3.confirm_delete_key = None;
                    s.m3_rpc(
                        "automations.mutate",
                        json!({"action": "delete", "id": id_delete.clone()}),
                    );
                    s.m3.auto_editing_id = None;
                    s.m3.auto_runs_open_id = None;
                } else {
                    s.m3.confirm_delete_key = Some(tag_click.clone());
                }
            },
            t,
        ));
    }
    root = root.child(actions_row);

    if let Some(message) =
        s.m3.data
            .get("autoUiFormError")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
    {
        root = root.child(error_box(message, t).key("automation-edit-error"));
    }
    if let Some(error) = s.m3_error("automations") {
        root = root.child(error_box(error, t).key("automation-edit-rpc-error"));
    }

    if !is_create {
        if let Some(item) = existing {
            let status = automation_status_key(item);
            let label = match status {
                "active" => loc(s, "运行中", "Active"),
                "paused" => loc(s, "已暂停", "Paused"),
                "completed" => loc(s, "已完成", "Completed"),
                _ => loc(s, "已失败", "Failure"),
            };
            root = root.child(field_box(
                "automation-edit-status-field",
                &loc(s, "状态", "Status"),
                "",
                row()
                    .items_center()
                    .gap(6.0)
                    .child(status_dot_color(status, t))
                    .child(text(label).font(ty.sm).color(t.foreground)),
                t,
            ));
        }
    }

    let title_input = text_input(
        &s.m3.auto_title,
        &loc(s, "未命名定时任务", "Untitled Automation"),
        "automation-title-input",
        |s: &mut AppState| &mut s.m3.auto_title,
        t,
        k,
    );
    root = root.child(field_box(
        "automation-title-field",
        &loc(s, "任务标题", "Task title"),
        "",
        input_box(title_input, t),
        t,
    ));

    // Schedule editor.
    let unit = normalize_rule_unit(&s.m3.auto_edit_unit).to_string();
    let mut schedule_card = col()
        .key("automation-schedule-card")
        .w_full()
        .gap(10.0)
        .padding(14.0)
        .radius(12.0)
        .fill(t.background)
        .border(1.0, t.border)
        .child(
            text(loc(s, "调度", "Schedule"))
                .font(ty.sm_medium)
                .color(t.foreground_subtle),
        );
    let mut unit_row = row()
        .key("automation-schedule-units")
        .w_full()
        .items_center()
        .gap(6.0)
        .flex_wrap();
    for option in ["hour", "day", "week", "month"] {
        let label = rule_unit_label(s, option);
        let unit_value = option.to_string();
        unit_row = unit_row.child(pill_tab(
            &format!("automation-edit-unit-{}", option),
            &label,
            unit == option,
            move |s: &mut AppState, _tx: &mut Tx| {
                s.m3.auto_edit_unit = unit_value.clone();
                if unit_value == "week" && s.m3.auto_edit_days.is_empty() {
                    for day in [1u8, 2, 3, 4, 5] {
                        s.m3.auto_edit_days.insert(day);
                    }
                }
            },
            t,
        ));
    }
    schedule_card = schedule_card.child(unit_row);

    let interval_input = text_input(
        &s.m3.auto_edit_interval,
        "1",
        "automation-edit-interval-input",
        |s: &mut AppState| &mut s.m3.auto_edit_interval,
        t,
        k,
    );
    let hour_input = text_input(
        &s.m3.auto_edit_hour,
        "09",
        "automation-edit-hour-input",
        |s: &mut AppState| &mut s.m3.auto_edit_hour,
        t,
        k,
    );
    let minute_input = text_input(
        &s.m3.auto_edit_minute,
        "00",
        "automation-edit-minute-input",
        |s: &mut AppState| &mut s.m3.auto_edit_minute,
        t,
        k,
    );
    let mut number_row = row()
        .key("automation-schedule-numbers")
        .w_full()
        .gap(10.0)
        .flex_wrap()
        .child(col().grow(1.0).min_w(120.0).child(field_box(
            "automation-edit-interval-field",
            &loc(s, "间隔", "Interval"),
            "",
            input_box(interval_input, t),
            t,
        )));
    if unit != "hour" {
        number_row = number_row.child(col().grow(1.0).min_w(100.0).child(field_box(
            "automation-edit-hour-field",
            &loc(s, "小时", "Hour"),
            "",
            input_box(hour_input, t),
            t,
        )));
    }
    number_row = number_row.child(col().grow(1.0).min_w(100.0).child(field_box(
        "automation-edit-minute-field",
        &loc(s, "分钟", "Minute"),
        "",
        input_box(minute_input, t),
        t,
    )));
    schedule_card = schedule_card.child(number_row);

    if unit == "week" {
        let mut days_row = row()
            .key("automation-edit-weekdays")
            .w_full()
            .items_center()
            .gap(6.0)
            .flex_wrap()
            .child(
                text(loc(s, "选择星期", "Choose weekdays"))
                    .font(ty.sm_medium)
                    .color(t.foreground_subtle),
            );
        for day in [1u8, 2, 3, 4, 5, 6, 0] {
            let active = s.m3.auto_edit_days.contains(&day);
            let label = weekday_label(s, day);
            let day_click = day;
            let can_deselect = s.m3.auto_edit_days.len() > 1 || !active;
            days_row = days_row.child(pill_tab(
                &format!("automation-edit-weekday-{}", day),
                &label,
                active,
                move |s: &mut AppState, _tx: &mut Tx| {
                    if s.m3.auto_edit_days.contains(&day_click) {
                        if can_deselect {
                            s.m3.auto_edit_days.remove(&day_click);
                        }
                    } else {
                        s.m3.auto_edit_days.insert(day_click);
                    }
                },
                t,
            ));
        }
        schedule_card = schedule_card.child(days_row);
    }

    let preview = current_rule_preview(s);
    schedule_card = schedule_card.child(
        row()
            .key("automation-edit-schedule-preview")
            .w_full()
            .items_center()
            .gap(6.0)
            .px(10.0)
            .py(6.0)
            .radius(8.0)
            .fill(t.surface)
            .child(
                text(format!("{}: {}", loc(s, "运行时间", "Runs"), preview))
                    .font(ty.xs)
                    .color(t.foreground_subtle)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .truncate(),
            ),
    );

    let recurring_toggle = toggle_btn(
        "automation-edit-recurring-toggle",
        s.m3.auto_edit_recurring,
        |s: &mut AppState, _tx: &mut Tx| {
            s.m3.auto_edit_recurring = !s.m3.auto_edit_recurring;
        },
        t,
    );
    let max_runs_input = text_input(
        &s.m3.auto_edit_max_runs,
        &loc(s, "例如：5", "e.g. 5"),
        "automation-edit-max-runs-input",
        |s: &mut AppState| &mut s.m3.auto_edit_max_runs,
        t,
        k,
    );
    schedule_card = schedule_card.child(
        row()
            .key("automation-edit-recurring-row")
            .w_full()
            .items_center()
            .gap(12.0)
            .flex_wrap()
            .child(
                row()
                    .items_center()
                    .gap(6.0)
                    .child(
                        text(loc(s, "无限重复", "Repeat indefinitely"))
                            .font(ty.sm)
                            .color(t.foreground),
                    )
                    .child(recurring_toggle),
            )
            .child(col().grow(1.0).min_w(160.0).child(field_box(
                "automation-edit-max-runs-field",
                &loc(s, "最大运行次数", "Max runs"),
                "",
                input_box(max_runs_input, t),
                t,
            ))),
    );

    // Workspace selector.
    let options = local_workspace_options(s);
    let selected_ws =
        s.m3.auto_edit_workspace
            .clone()
            .filter(|path| !path.trim().is_empty())
            .or_else(|| default_workspace(s));
    let selected_label = selected_ws
        .as_deref()
        .map(|path| workspace_label(s, path))
        .unwrap_or_else(|| loc(s, "无可用项目", "No available project"));
    let menu_open =
        s.m3.data
            .get("autoUiWorkspaceMenuOpen")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let mut ws_control = col()
        .key("automation-edit-workspace-control")
        .w_full()
        .gap(4.0)
        .child(
            row()
                .key("automation-edit-workspace-trigger")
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
                    if menu_open {
                        t.border_focus
                    } else {
                        t.input_border
                    },
                )
                .hover(t.hover)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("button")
                .label(selected_label.clone())
                .transition(Transition::none())
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    let was_open =
                        s.m3.data
                            .get("autoUiWorkspaceMenuOpen")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                    s.m3.data
                        .insert("autoUiWorkspaceMenuOpen".to_string(), json!(!was_open));
                    tx.instant();
                })
                .child(
                    text(selected_label)
                        .font(ty.sm)
                        .color(t.foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                )
                .child(icons::icon_el(
                    &icons::CHEVRON_DOWN,
                    14.0,
                    t.foreground_subtle,
                )),
        );
    if menu_open {
        let mut menu = col()
            .key("automation-edit-workspace-menu")
            .w_full()
            .padding(4.0)
            .gap(2.0)
            .radius(8.0)
            .fill(t.popover)
            .border(1.0, t.popover_border);
        if options.is_empty() {
            menu = menu.child(
                text(loc(s, "无可用项目", "No available project"))
                    .font(ty.xs)
                    .color(t.foreground_subtle)
                    .padding(8.0),
            );
        }
        for (label, path) in options {
            let path_click = path.clone();
            let label_click = label.clone();
            menu = menu.child(
                row()
                    .key(format!("automation-edit-workspace-option-{}", path))
                    .w_full()
                    .h(30.0)
                    .px(8.0)
                    .items_center()
                    .gap(6.0)
                    .radius(6.0)
                    .hover(t.hover)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .role("button")
                    .label(label.clone())
                    .transition(Transition::none())
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.m3.auto_edit_workspace = Some(path_click.clone());
                        s.m3.data
                            .insert("autoUiWorkspaceMenuOpen".to_string(), json!(false));
                        tx.instant();
                    })
                    .child(text(label_click).font(ty.sm).color(t.foreground)),
            );
        }
        ws_control = ws_control.child(menu);
    }
    schedule_card = schedule_card.child(field_box(
        "automation-edit-workspace-field",
        &loc(s, "项目", "Project"),
        "",
        ws_control,
        t,
    ));
    root = root.child(schedule_card);

    let prompt_input = text_area(
        &s.m3.auto_prompt,
        &loc(
            s,
            "例如：Review 最近 24 小时的提交，总结可能引入的 bug 和修复建议",
            "e.g. Review commits from the last 24 hours and summarize likely bugs and fixes",
        ),
        "automation-prompt-input",
        5,
        7,
        |s: &mut AppState| &mut s.m3.auto_prompt,
        t,
        k,
    );
    root = root.child(field_box(
        "automation-prompt-field",
        &loc(s, "指令", "Instructions"),
        "",
        area_box(prompt_input, t),
        t,
    ));

    root
}

fn status_dot_color(status: &str, t: &ZCodeTokens) -> El {
    let color = match status {
        "active" => t.success,
        "paused" => t.warning,
        "failed" => t.destructive,
        _ => t.foreground_subtlest,
    };
    el().size(8.0, 8.0).radius(4.0).fill(color)
}

fn automation_runs_panel(s: &AppState, t: &ZCodeTokens, k: &Kit, automation_id: &str) -> El {
    let ty = t.typography();
    let loading = s.m3_is_loading("automations.runs") || s.m3_is_loading("automationRuns");
    let error = s
        .m3_error("automationRuns")
        .map(str::to_string)
        .or_else(|| s.m3_error("automations.runs").map(str::to_string));
    let mut root = col()
        .key("automation-history-panel")
        .w_full()
        .gap(10.0)
        .child(
            text(loc(s, "运行历史", "Run history"))
                .font(ty.base_medium)
                .color(t.foreground),
        );
    if let Some(error) = error {
        root = root.child(error_box(&error, t).key("automation-runs-error"));
    }
    if loading {
        root = root.child(
            loading_box(&loc(s, "加载中...", "Loading..."), t, k).key("automation-runs-loading"),
        );
    }
    let value = s.m3_get("automationRuns");
    let runs = if let Some(value) = value {
        if let Some(items) = value.as_array() {
            items.as_slice()
        } else {
            opt_arr(value, "runs")
        }
    } else {
        &[]
    };
    if runs.is_empty() && !loading {
        return root.child(
            empty_box(&loc(s, "还没有运行记录。", "No runs yet."), "", t)
                .key("automation-runs-empty"),
        );
    }
    let mut table = col()
        .key("automation-runs-table")
        .w_full()
        .radius(8.0)
        .border(1.0, t.border)
        .clip_rounded(8.0);
    table = table.child(
        row()
            .key("automation-runs-header")
            .w_full()
            .h(30.0)
            .px(10.0)
            .items_center()
            .gap(8.0)
            .fill(t.surface)
            .child(
                text(loc(s, "触发时间", "Triggered"))
                    .font(ty.xs_medium)
                    .color(t.foreground_subtle)
                    .w(150.0),
            )
            .child(
                text(loc(s, "来源", "Source"))
                    .font(ty.xs_medium)
                    .color(t.foreground_subtle)
                    .w(80.0),
            )
            .child(
                text(loc(s, "状态", "Status"))
                    .font(ty.xs_medium)
                    .color(t.foreground_subtle)
                    .w(100.0),
            )
            .child(
                text(loc(s, "时长", "Duration"))
                    .font(ty.xs_medium)
                    .color(t.foreground_subtle)
                    .grow(1.0),
            ),
    );
    for (index, run) in runs.iter().enumerate() {
        let run_id = {
            let id = vstr(run, "id").trim();
            if id.is_empty() {
                vstr(run, "runId").trim().to_string()
            } else {
                id.to_string()
            }
        };
        let started = vint(run, "startedAt")
            .or_else(|| vint(run, "createdAt"))
            .or_else(|| vint(run, "scheduledAt"))
            .unwrap_or(0);
        let finished = vint(run, "finishedAt")
            .or_else(|| vint(run, "updatedAt"))
            .unwrap_or(started);
        let duration = vint(run, "durationMs").unwrap_or_else(|| {
            if finished > started {
                finished - started
            } else {
                -1
            }
        });
        let status = vstr(run, "status").trim().to_lowercase();
        let status = if status.is_empty() {
            match vstr(run, "outcome").trim().to_lowercase().as_str() {
                "succeeded" => "succeeded".to_string(),
                "failed" => "failed".to_string(),
                "stopped" => "stopped".to_string(),
                _ => "running".to_string(),
            }
        } else {
            status
        };
        let status_label = match status.as_str() {
            "succeeded" | "success" | "completed" => loc(s, "成功", "Succeeded"),
            "failed" | "error" => loc(s, "失败", "Failure"),
            "stopped" | "cancelled" => loc(s, "已停止", "Stopped"),
            "skipped" => loc(s, "已跳过", "Skipped"),
            _ => loc(s, "进行中", "In progress"),
        };
        let tone = match status.as_str() {
            "succeeded" | "success" | "completed" => BadgeTone::Success,
            "failed" | "error" => BadgeTone::Danger,
            "skipped" => BadgeTone::Warning,
            _ => BadgeTone::Neutral,
        };
        let trigger = match vstr(run, "trigger") {
            "manual" => loc(s, "手动", "Manual"),
            _ => loc(s, "定时", "Scheduled"),
        };
        let run_error = vstr(run, "error").trim().to_string();
        let session_id = vstr(run, "sessionId").trim().to_string();
        let id_delete = automation_id.to_string();
        let run_id_delete = run_id.clone();
        let mut row_el = row()
            .key(format!("automation-run-row-{}-{}", automation_id, index))
            .w_full()
            .min_h(44.0)
            .px(10.0)
            .py(6.0)
            .items_center()
            .gap(8.0)
            .hover(t.surface_hover)
            .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
            .child(
                text(format_datetime(started))
                    .font(ty.sm)
                    .color(t.foreground)
                    .w(150.0),
            )
            .child(text(trigger).font(ty.sm).color(t.foreground_subtle).w(80.0))
            .child(col().w(100.0).gap(2.0).child(badge(&status_label, tone, t)))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(format_duration_ms(duration))
                            .font(ty.sm)
                            .color(t.foreground_subtle),
                    )
                    .child(if !run_error.is_empty() {
                        text(run_error.clone())
                            .font(ty.xs)
                            .color(t.destructive)
                            .wrap()
                    } else {
                        text("").font(ty.xs)
                    }),
            );
        if !session_id.is_empty() {
            row_el = row_el.child(small_btn(
                &format!("automation-run-open-session-{}-{}", automation_id, index),
                &loc(s, "跳到会话", "Go to session"),
                true,
                false,
                move |s: &mut AppState, _tx: &mut Tx| {
                    let _ = s.select_session_and_subscribe(&session_id);
                    s.open_main_view(MainView::Workspace);
                },
                t,
            ));
        }
        if !run_id.is_empty() {
            row_el = row_el.child(small_btn(
                &format!("automation-run-delete-{}-{}", automation_id, index),
                &loc(s, "删除记录", "Delete run"),
                true,
                true,
                move |s: &mut AppState, _tx: &mut Tx| {
                    s.m3_rpc(
                        "automations.runs",
                        json!({
                            "action": "delete",
                            "automationId": id_delete.clone(),
                            "runId": run_id_delete.clone(),
                        }),
                    );
                },
                t,
            ));
        }
        table = table.child(row_el);
    }
    root.child(table)
}

fn offpeak_gate_card(s: &AppState, t: &ZCodeTokens, gate: &GateInfo) -> El {
    let ty = t.typography();
    let blocked = gate_block_message(s, gate);
    let eligible = blocked.is_none();
    let mut card = col()
        .key("offpeak-gate-card")
        .w_full()
        .gap(6.0)
        .padding(14.0)
        .radius(12.0)
        .fill(t.background)
        .border(1.0, t.border)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .flex_wrap()
                .child(
                    text(loc(s, "闲时任务资格", "Idle-time eligibility"))
                        .font(ty.sm_medium)
                        .color(t.foreground)
                        .grow(1.0),
                )
                .child(badge(
                    &if eligible {
                        loc(s, "可用", "Available")
                    } else {
                        loc(s, "不可用", "Unavailable")
                    },
                    if eligible {
                        BadgeTone::Success
                    } else {
                        BadgeTone::Warning
                    },
                    t,
                )),
        );
    if let Some(quota) = gate.quota_remaining {
        card = card.child(
            text(format!(
                "{}: {}",
                loc(s, "剩余额度", "Quota remaining"),
                quota.max(0)
            ))
            .font(ty.sm)
            .color(t.foreground_subtle),
        );
    }
    if let Some(message) = blocked {
        card = card.child(
            text(message)
                .font(ty.sm)
                .color(t.warning_surface_foreground)
                .w_full()
                .min_w(0.0)
                .wrap(),
        );
    } else {
        card = card.child(
            text(loc(
                s,
                "任务会在算力空闲时后台排队执行。",
                "Tasks queue in the background and run during idle compute.",
            ))
            .font(ty.xs)
            .color(t.foreground_subtle)
            .w_full()
            .min_w(0.0)
            .wrap(),
        );
    }
    card
}

fn offpeak_card(s: &AppState, t: &ZCodeTokens, _k: &Kit, task: &Value) -> El {
    let ty = t.typography();
    let id = vstr(task, "id").to_string();
    let title = {
        let raw = vstr(task, "title").trim();
        if raw.is_empty() {
            let prompt = vstr(task, "prompt").trim();
            if prompt.is_empty() {
                id.clone()
            } else {
                prompt.to_string()
            }
        } else {
            raw.to_string()
        }
    };
    let prompt = vstr(task, "prompt").trim().to_string();
    let status = offpeak_status_key(task);
    let status_label = offpeak_status_label(s, status);
    let queue_pos = vint(task, "queuePosition");
    let label = match (status, queue_pos) {
        ("queued", Some(pos)) => {
            if is_zh(s) {
                format!("排队第 {pos} 位")
            } else {
                format!("#{pos} in queue")
            }
        }
        ("paused", Some(pos)) => {
            if is_zh(s) {
                format!("#{pos} 已暂停")
            } else {
                format!("#{pos} Paused")
            }
        }
        _ => status_label,
    };
    let id_main = id.clone();
    let mut main = col()
        .key(format!("offpeak-card-main-{}", id))
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(title.clone())
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if let Some(current) = s.m3_get("automations").and_then(|data| {
                arr(Some(data), "offPeak")
                    .iter()
                    .find(|item| vstr(item, "id") == id_main.as_str())
                    .cloned()
            }) {
                open_offpeak_edit(s, &current);
            }
            tx.instant();
        })
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text(title.clone())
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                )
                .child(badge(&label, offpeak_status_tone(status), t)),
        );
    if !prompt.is_empty() {
        main = main.child(
            text(prompt)
                .font(ty.sm)
                .color(t.foreground_subtle)
                .w_full()
                .min_w(0.0)
                .wrap(),
        );
    }
    if let Some(created) = vint(task, "createdAt") {
        main = main.child(
            text(format_datetime(created))
                .font(ty.xs)
                .color(t.foreground_subtle),
        );
    }

    let mut actions = row()
        .key(format!("offpeak-card-actions-{}", id))
        .w_full()
        .items_center()
        .gap(6.0)
        .flex_wrap();
    if status == "queued" {
        let id_pause = id.clone();
        actions = actions.child(small_btn(
            &format!("offpeak-action-pause-{}", id),
            &loc(s, "暂停", "Pause"),
            true,
            false,
            move |s: &mut AppState, _tx: &mut Tx| {
                s.m3_rpc(
                    "automations.offPeak",
                    json!({"action": "pause", "id": id_pause.clone()}),
                );
            },
            t,
        ));
    } else if status == "paused" {
        let id_resume = id.clone();
        actions = actions.child(small_btn(
            &format!("offpeak-action-resume-{}", id),
            &loc(s, "继续", "Continue"),
            true,
            false,
            move |s: &mut AppState, _tx: &mut Tx| {
                s.m3_rpc(
                    "automations.offPeak",
                    json!({"action": "resume", "id": id_resume.clone()}),
                );
            },
            t,
        ));
    } else if status == "running" {
        let tag = format!("offpeakCancel:{}", id);
        let confirming = s.m3.confirm_delete_key.as_deref() == Some(tag.as_str());
        let id_cancel = id.clone();
        let tag_click = tag.clone();
        let label = if confirming {
            loc(s, "确认取消", "Confirm cancel")
        } else {
            loc(s, "取消任务", "Cancel task")
        };
        actions = actions.child(small_btn(
            &format!("offpeak-action-cancel-{}", id),
            &label,
            true,
            false,
            move |s: &mut AppState, _tx: &mut Tx| {
                if s.m3.confirm_delete_key.as_deref() == Some(tag_click.as_str()) {
                    s.m3.confirm_delete_key = None;
                    s.m3_rpc(
                        "automations.offPeak",
                        json!({"action": "cancel", "id": id_cancel.clone()}),
                    );
                } else {
                    s.m3.confirm_delete_key = Some(tag_click.clone());
                }
            },
            t,
        ));
    }
    let tag = format!("offpeakDelete:{}", id);
    let confirming = s.m3.confirm_delete_key.as_deref() == Some(tag.as_str());
    let id_delete = id.clone();
    let tag_click = tag.clone();
    let label = if confirming {
        loc(s, "确认删除", "Confirm delete")
    } else {
        loc(s, "删除", "Delete")
    };
    actions = actions.child(small_btn(
        &format!("offpeak-action-delete-{}", id),
        &label,
        true,
        true,
        move |s: &mut AppState, _tx: &mut Tx| {
            if s.m3.confirm_delete_key.as_deref() == Some(tag_click.as_str()) {
                s.m3.confirm_delete_key = None;
                s.m3_rpc(
                    "automations.offPeak",
                    json!({"action": "delete", "id": id_delete.clone()}),
                );
                if s.m3.offpeak_form_open
                    && s.m3
                        .data
                        .get("autoOffpeakEditingId")
                        .and_then(Value::as_str)
                        == Some(id_delete.as_str())
                {
                    s.m3.offpeak_form_open = false;
                    s.m3.data.remove("autoOffpeakEditingId");
                }
            } else {
                s.m3.confirm_delete_key = Some(tag_click.clone());
            }
        },
        t,
    ));
    actions = actions.child(el().grow(1.0));

    col()
        .key(format!("offpeak-card-{}", id))
        .grow(1.0)
        .min_w(300.0)
        .gap(8.0)
        .padding(12.0)
        .radius(12.0)
        .fill(t.background)
        .border(1.0, t.border)
        .opacity(if status == "completed" { 0.6 } else { 1.0 })
        .child(main)
        .child(actions)
}

fn offpeak_edit_view(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    data: &Value,
    off_peak: &[Value],
) -> El {
    let ty = t.typography();
    let editing_id =
        s.m3.data
            .get("autoOffpeakEditingId")
            .and_then(Value::as_str)
            .map(str::to_string);
    let editing_task = editing_id
        .as_deref()
        .and_then(|id| off_peak.iter().find(|item| vstr(item, "id") == id));
    let title = if editing_task.is_some() {
        loc(s, "编辑闲时任务", "Edit Idle-time task")
    } else {
        loc(s, "新建闲时任务", "New Idle-time task")
    };
    let subtitle = if editing_task.is_some() {
        loc(
            s,
            "调整任务指令及其在闲时的运行方式。",
            "Update the instructions and how this task runs during idle time.",
        )
    } else {
        loc(
            s,
            "配置任务指令及其在闲时的运行方式。",
            "Configure the instructions and how this task runs during idle time.",
        )
    };
    let back = icon_btn(
        "offpeak-edit-back",
        &icons::ARROW_LEFT,
        &loc(s, "返回", "Back"),
        |s: &mut AppState, tx: &mut Tx| {
            s.m3.offpeak_form_open = false;
            s.m3.offpeak_tab = "tasks".to_string();
            s.m3.data
                .insert("offpeakOpenSelect".to_string(), Value::Null);
            s.m3.data.remove("autoOffpeakEditingId");
            s.m3.data.remove("autoUiFormError");
            s.m3.confirm_delete_key = None;
            tx.instant();
        },
        t,
    );
    let mut root = col().key("offpeak-edit-view").w_full().gap(14.0).child(
        row().w_full().items_center().gap(10.0).child(back).child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(text(title).font(ty.lg).color(t.foreground))
                .child(
                    text(subtitle)
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .w_full()
                        .min_w(0.0)
                        .wrap(),
                ),
        ),
    );
    let offpeak_tab = if s.m3.offpeak_tab.as_str() == "history" {
        "history"
    } else {
        "tasks"
    };
    root = root.child(
        row()
            .key("offpeak-edit-tabs")
            .w_full()
            .items_center()
            .gap(8.0)
            .flex_wrap()
            .child(pill_tab(
                "offpeak-edit-tab-tasks",
                &loc(s, "任务", "Tasks"),
                offpeak_tab == "tasks",
                |s: &mut AppState, tx: &mut Tx| {
                    s.m3.offpeak_tab = "tasks".to_string();
                    s.m3.data
                        .insert("offpeakOpenSelect".to_string(), Value::Null);
                    tx.instant();
                },
                t,
            ))
            .child(pill_tab(
                "offpeak-edit-tab-history",
                &loc(s, "历史", "History"),
                offpeak_tab == "history",
                |s: &mut AppState, tx: &mut Tx| {
                    s.m3.offpeak_tab = "history".to_string();
                    s.m3.data
                        .insert("offpeakOpenSelect".to_string(), Value::Null);
                    s.m3_rpc("automations.offPeak", json!({"action": "history"}));
                    tx.instant();
                },
                t,
            )),
    );
    if offpeak_tab == "history" {
        return root.child(offpeak_history_panel(s, t, k));
    }
    let gate = offpeak_gate(Some(data));
    if let Some(message) = gate_block_message(s, &gate) {
        root = root.child(info_banner(
            "offpeak-edit-gate",
            &message,
            BadgeTone::Warning,
            t,
        ));
    }
    if let Some(error) =
        s.m3.data
            .get("autoUiFormError")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
    {
        root = root.child(error_box(error, t).key("offpeak-edit-error"));
    }
    let save_label = if editing_task.is_some() {
        loc(s, "保存", "Save")
    } else {
        loc(s, "创建闲时任务", "Create Idle-time task")
    };
    let id_save = editing_id.clone();
    let save_disabled = editing_id.is_none() && gate_block_message(s, &gate).is_some();
    let save_btn = white_icon_btn(
        "offpeak-edit-submit",
        &icons::CHECK,
        &save_label,
        !save_disabled,
        move |s: &mut AppState, _tx: &mut Tx| {
            if id_save.is_none() {
                let gate = offpeak_gate(s.m3_get("automations"));
                if let Some(message) = gate_block_message(s, &gate) {
                    set_notice(s, &message);
                    s.m3.data
                        .insert("autoUiFormError".to_string(), json!(message));
                    return;
                }
            }
            let title = s.m3.offpeak_title.text.trim().to_string();
            if title.is_empty() {
                s.m3.data.insert(
                    "autoUiFormError".to_string(),
                    json!(loc(s, "请填写任务标题。", "Task title is required.")),
                );
                return;
            }
            let prompt = s.m3.offpeak_prompt.text.trim().to_string();
            if prompt.is_empty() {
                s.m3.data.insert(
                    "autoUiFormError".to_string(),
                    json!(loc(s, "请填写任务指令。", "Instructions are required.")),
                );
                return;
            }
            let workspace =
                s.m3.offpeak_workspace
                    .clone()
                    .filter(|path| !path.trim().is_empty())
                    .or_else(|| default_workspace(s))
                    .unwrap_or_default()
                    .trim()
                    .to_string();
            if workspace.is_empty() {
                s.m3.data.insert(
                    "autoUiFormError".to_string(),
                    json!(loc(
                        s,
                        "请先打开一个可用项目，再创建闲时任务。",
                        "Open an available project before creating an idle-time task.",
                    )),
                );
                return;
            }
            s.m3.data.remove("autoUiFormError");
            let permission_mode =
                normalize_offpeak_permission_mode(&s.m3.offpeak_permission_mode).to_string();
            let mut payload = serde_json::Map::new();
            payload.insert("title".to_string(), json!(title));
            payload.insert("prompt".to_string(), json!(prompt));
            payload.insert("permissionMode".to_string(), json!(permission_mode));
            payload.insert("workspacePath".to_string(), json!(workspace));
            if let Some((provider_id, model_id)) = offpeak_selected_model(s) {
                let reasoning = normalize_offpeak_reasoning(&s.m3.offpeak_reasoning);
                let mut selection = serde_json::Map::new();
                selection.insert("providerId".to_string(), json!(provider_id));
                selection.insert("modelId".to_string(), json!(model_id));
                if !reasoning.is_empty() {
                    selection.insert("options".to_string(), json!({"reasoningLevel": reasoning}));
                }
                payload.insert("modelSelection".to_string(), Value::Object(selection));
            }
            let payload = Value::Object(payload);
            match id_save.as_deref() {
                Some(id) if !id.is_empty() => {
                    s.m3_rpc(
                        "automations.offPeak",
                        json!({"action": "update", "id": id, "payload": payload}),
                    );
                }
                _ => {
                    s.m3_rpc(
                        "automations.offPeak",
                        json!({"action": "create", "payload": payload}),
                    );
                }
            }
            s.m3.offpeak_form_open = false;
            s.m3.offpeak_tab = "tasks".to_string();
            s.m3.data
                .insert("offpeakOpenSelect".to_string(), Value::Null);
            s.m3.data.remove("autoOffpeakEditingId");
            s.m3.confirm_delete_key = None;
        },
        t,
    );
    root = root.child(
        row()
            .key("offpeak-edit-actions")
            .w_full()
            .items_center()
            .gap(8.0)
            .flex_wrap()
            .child(save_btn)
            .child(small_btn(
                "offpeak-edit-cancel",
                &loc(s, "取消", "Cancel"),
                true,
                false,
                |s: &mut AppState, _tx: &mut Tx| {
                    s.m3.offpeak_form_open = false;
                    s.m3.offpeak_tab = "tasks".to_string();
                    s.m3.data
                        .insert("offpeakOpenSelect".to_string(), Value::Null);
                    s.m3.data.remove("autoOffpeakEditingId");
                    s.m3.data.remove("autoUiFormError");
                    s.m3.confirm_delete_key = None;
                },
                t,
            )),
    );
    if let Some(task) = editing_task {
        let status = offpeak_status_key(task);
        root = root.child(field_box(
            "offpeak-edit-status-field",
            &loc(s, "状态", "Status"),
            "",
            badge(
                &offpeak_status_label(s, status),
                offpeak_status_tone(status),
                t,
            ),
            t,
        ));
    }
    let title_input = text_input(
        &s.m3.offpeak_title,
        &loc(s, "例如：夜间重构", "e.g. Nightly refactor"),
        "offpeak-title-input",
        |s: &mut AppState| &mut s.m3.offpeak_title,
        t,
        k,
    );
    root = root.child(field_box(
        "offpeak-title-field",
        &loc(s, "任务标题", "Task title"),
        "",
        input_box(title_input, t),
        t,
    ));
    let prompt_input = text_area(
        &s.m3.offpeak_prompt,
        &loc(
            s,
            "描述希望 ZCode 在后台完成的工作、预期结果和约束，例如整理本周代码改动并生成站会摘要…",
            "Describe a task ZCode can work on in the background, including the expected result and any constraints…",
        ),
        "offpeak-prompt-input",
        5,
        7,
        |s: &mut AppState| &mut s.m3.offpeak_prompt,
        t,
        k,
    );
    root = root.child(field_box(
        "offpeak-prompt-field",
        &loc(s, "任务指令", "Instructions"),
        &loc(
            s,
            "闲时执行时无人值守，需要确认的操作会暂停任务直到你响应。",
            "Idle-time runs are unattended. Actions that need confirmation will pause the task until you respond.",
        ),
        area_box(prompt_input, t),
        t,
    ));
    let workspace_options: Vec<(String, String, String)> = local_workspace_options(s)
        .into_iter()
        .map(|(label, path)| (path.clone(), label, path))
        .collect();
    let selected_workspace =
        s.m3.offpeak_workspace
            .clone()
            .filter(|path| !path.trim().is_empty())
            .or_else(|| default_workspace(s));
    let selected_workspace_value = selected_workspace.clone().unwrap_or_default();
    let selected_workspace_label = selected_workspace
        .as_deref()
        .map(|path| workspace_label(s, path))
        .unwrap_or_else(|| loc(s, "无可用项目", "No available project"));
    let workspace_field = offpeak_select_field(
        s,
        t,
        "offpeak-workspace",
        &loc(s, "项目", "Project"),
        &loc(s, "选择项目", "Select project"),
        &selected_workspace_value,
        &selected_workspace_label,
        workspace_options,
        false,
        |s: &mut AppState, value: String| {
            s.m3.offpeak_workspace = Some(value);
        },
    );
    let permission_mode =
        normalize_offpeak_permission_mode(&s.m3.offpeak_permission_mode).to_string();
    let permission_options = vec![
        (
            "guarded".to_string(),
            offpeak_permission_label(s, "guarded"),
            "guarded".to_string(),
        ),
        (
            "plan".to_string(),
            offpeak_permission_label(s, "plan"),
            "plan".to_string(),
        ),
        (
            "build".to_string(),
            offpeak_permission_label(s, "build"),
            "build".to_string(),
        ),
        (
            "yolo".to_string(),
            offpeak_permission_label(s, "yolo"),
            "yolo".to_string(),
        ),
    ];
    let permission_field = offpeak_select_field(
        s,
        t,
        "offpeak-permission",
        &loc(s, "权限模式", "Permission mode"),
        &loc(s, "选择权限模式", "Select permission mode"),
        &permission_mode,
        &offpeak_permission_label(s, &permission_mode),
        permission_options,
        false,
        |s: &mut AppState, value: String| {
            s.m3.offpeak_permission_mode = value;
        },
    );
    let mut model_options: Vec<(String, String, String)> = Vec::new();
    for provider in &s.models.providers {
        let provider_label = provider
            .provider_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| provider.provider_id.clone());
        for model in &provider.models {
            let model_id = model.model_id.trim();
            if model_id.is_empty() {
                continue;
            }
            model_options.push((
                model_id.to_string(),
                format!("{provider_label} / {model_id}"),
                format!("{}-{}", provider.provider_id, model_id),
            ));
        }
    }
    let stored_model_value = s.m3.offpeak_model_id.trim().to_string();
    let selected_model_value = if stored_model_value.is_empty() {
        offpeak_default_model_id(s)
    } else {
        stored_model_value
    };
    let selected_model_label = if selected_model_value.is_empty() {
        loc(s, "选择模型", "Select model")
    } else {
        selected_model_value.clone()
    };
    let model_disabled = s.models.providers.is_empty();
    let model_field = offpeak_select_field(
        s,
        t,
        "offpeak-model",
        &loc(s, "模型", "Model"),
        &loc(s, "选择模型", "Select model"),
        &selected_model_value,
        &selected_model_label,
        model_options,
        model_disabled,
        |s: &mut AppState, value: String| {
            if let Some(provider) = s.models.providers.iter().find(|provider| {
                provider
                    .models
                    .iter()
                    .any(|model| model.model_id == value.as_str())
            }) {
                let provider_id = provider.provider_id.clone();
                s.m3.data
                    .insert("offpeakProviderId".to_string(), json!(provider_id));
            }
            s.m3.offpeak_model_id = value;
        },
    );
    let reasoning_value = normalize_offpeak_reasoning(&s.m3.offpeak_reasoning).to_string();
    let reasoning_options: Vec<(String, String, String)> = ["low", "medium", "high", "max"]
        .into_iter()
        .map(|level| {
            (
                level.to_string(),
                offpeak_reasoning_label(s, level),
                level.to_string(),
            )
        })
        .collect();
    let reasoning_field = offpeak_select_field(
        s,
        t,
        "offpeak-reasoning",
        &loc(s, "推理档位", "Reasoning"),
        &loc(s, "选择推理档位", "Select reasoning"),
        &reasoning_value,
        &offpeak_reasoning_label(s, &reasoning_value),
        reasoning_options,
        false,
        |s: &mut AppState, value: String| {
            s.m3.offpeak_reasoning = value;
        },
    );
    root = root.child(
        col()
            .key("offpeak-run-config-card")
            .w_full()
            .gap(10.0)
            .padding(14.0)
            .radius(12.0)
            .fill(t.background)
            .border(1.0, t.border)
            .child(
                text(loc(s, "运行配置", "Run configuration"))
                    .font(ty.sm_medium)
                    .color(t.foreground_subtle),
            )
            .child(
                row()
                    .key("offpeak-run-config-row-project")
                    .w_full()
                    .items_start()
                    .gap(12.0)
                    .flex_wrap()
                    .child(
                        col()
                            .key("offpeak-workspace-col")
                            .grow(1.0)
                            .min_w(220.0)
                            .child(workspace_field),
                    )
                    .child(
                        col()
                            .key("offpeak-permission-col")
                            .grow(1.0)
                            .min_w(220.0)
                            .child(permission_field),
                    ),
            )
            .child(
                row()
                    .key("offpeak-run-config-row-model")
                    .w_full()
                    .items_start()
                    .gap(12.0)
                    .flex_wrap()
                    .child(
                        col()
                            .key("offpeak-model-col")
                            .grow(1.0)
                            .min_w(220.0)
                            .child(model_field),
                    )
                    .child(
                        col()
                            .key("offpeak-reasoning-col")
                            .grow(1.0)
                            .min_w(220.0)
                            .child(reasoning_field),
                    ),
            ),
    );
    root = root.child(keep_awake_row(s, t));
    root
}

fn offpeak_select_field(
    s: &AppState,
    t: &ZCodeTokens,
    key_prefix: &str,
    label: &str,
    placeholder: &str,
    selected_value: &str,
    selected_label: &str,
    options: Vec<(String, String, String)>,
    disabled: bool,
    on_select: impl Fn(&mut AppState, String) + 'static,
) -> El {
    let ty = t.typography();
    let open = s.m3.data.get("offpeakOpenSelect").and_then(Value::as_str) == Some(key_prefix);
    let trigger_key = format!("{key_prefix}-trigger");
    let menu_key = format!("{key_prefix}-menu");
    let key_prefix_owned = key_prefix.to_string();
    let open_click = key_prefix.to_string();
    let label_text = if selected_label.trim().is_empty() {
        placeholder.to_string()
    } else {
        selected_label.to_string()
    };
    let mut control = col()
        .key(format!("{key_prefix}-control"))
        .w_full()
        .gap(4.0)
        .child(
            row()
                .key(trigger_key)
                .w_full()
                .min_h(34.0)
                .px(10.0)
                .gap(8.0)
                .items_center()
                .justify_between()
                .radius(t.radius_md)
                .fill(if disabled { t.surface } else { t.input })
                .border(
                    1.0,
                    if open && !disabled {
                        t.border_focus
                    } else {
                        t.input_border
                    },
                )
                .hover(t.hover)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("button")
                .label(label_text.clone())
                .opacity(if disabled { 0.55 } else { 1.0 })
                .transition(Transition::none())
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    if disabled {
                        return;
                    }
                    let was_open = s.m3.data.get("offpeakOpenSelect").and_then(Value::as_str)
                        == Some(open_click.as_str());
                    if was_open {
                        s.m3.data
                            .insert("offpeakOpenSelect".to_string(), Value::Null);
                    } else {
                        s.m3.data
                            .insert("offpeakOpenSelect".to_string(), json!(open_click.clone()));
                    }
                    tx.instant();
                })
                .child(
                    text(label_text)
                        .font(ty.sm)
                        .color(t.foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                )
                .child(icons::icon_el(
                    &icons::CHEVRON_DOWN,
                    14.0,
                    t.foreground_subtle,
                )),
        );
    if open && !disabled {
        let mut menu = col()
            .key(menu_key)
            .w_full()
            .padding(4.0)
            .gap(2.0)
            .radius(8.0)
            .fill(t.popover)
            .border(1.0, t.popover_border);
        if options.is_empty() {
            menu = menu.child(
                text(loc(s, "无可选项", "No options"))
                    .font(ty.xs)
                    .color(t.foreground_subtle)
                    .padding(8.0),
            );
        }
        let on_select = std::rc::Rc::new(on_select);
        for (index, (value, option_label, suffix)) in options.into_iter().enumerate() {
            let value_click = value.clone();
            let on_select_click = std::rc::Rc::clone(&on_select);
            let option_suffix = if suffix.trim().is_empty() {
                index.to_string()
            } else {
                suffix
                    .chars()
                    .map(|ch| {
                        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                            ch
                        } else {
                            '_'
                        }
                    })
                    .collect::<String>()
            };
            let selected = !selected_value.is_empty() && value == selected_value;
            let mut option = row()
                .key(format!("{key_prefix_owned}-option-{option_suffix}"))
                .w_full()
                .min_h(30.0)
                .px(8.0)
                .py(4.0)
                .items_center()
                .gap(6.0)
                .radius(6.0)
                .hover(t.hover)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("button")
                .label(option_label.clone())
                .transition(Transition::none())
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    on_select_click(s, value_click.clone());
                    s.m3.data
                        .insert("offpeakOpenSelect".to_string(), Value::Null);
                    tx.instant();
                })
                .child(
                    text(option_label)
                        .font(ty.sm)
                        .color(if selected {
                            t.foreground
                        } else {
                            t.foreground_subtle
                        })
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                );
            if selected {
                option = option.child(icons::icon_el(&icons::CHECK, 13.0, t.foreground));
            }
            menu = menu.child(option);
        }
        control = control.child(menu);
    }
    field_box(&format!("{key_prefix}-field"), label, "", control, t)
}

fn offpeak_history_rows(value: Option<&Value>) -> &[Value] {
    let Some(value) = value else {
        return &[];
    };
    if let Some(items) = value.as_array() {
        return items.as_slice();
    }
    if let Some(items) = value.get("history").and_then(Value::as_array) {
        return items.as_slice();
    }
    if let Some(payload) = value.get("result") {
        if let Some(items) = payload.as_array() {
            return items.as_slice();
        }
        if let Some(items) = payload.get("history").and_then(Value::as_array) {
            return items.as_slice();
        }
        if let Some(items) = payload
            .get("payload")
            .and_then(|inner| inner.get("history"))
            .and_then(Value::as_array)
        {
            return items.as_slice();
        }
    }
    if let Some(items) = value
        .get("payload")
        .and_then(|inner| inner.get("history"))
        .and_then(Value::as_array)
    {
        return items.as_slice();
    }
    &[]
}

fn offpeak_history_status(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().as_str() {
        "completed" | "succeeded" | "success" => "succeeded",
        "failed" | "error" => "failed",
        "cancelled" | "canceled" | "skipped" => "skipped",
        _ => "running",
    }
}

fn offpeak_history_status_label(s: &AppState, status: &str) -> String {
    match status {
        "succeeded" => loc(s, "成功", "Succeeded"),
        "failed" => loc(s, "失败", "Failed"),
        "skipped" => loc(s, "已跳过", "Skipped"),
        _ => loc(s, "运行中", "Running"),
    }
}

fn offpeak_history_panel(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let loading = s.m3_is_loading("offPeakHistory") || s.m3_is_loading("automations.offPeak");
    let error = s
        .m3_error("offPeakHistory")
        .map(str::to_string)
        .or_else(|| s.m3_error("automations.offPeak").map(str::to_string));
    let mut root = col().key("offpeak-history-panel").w_full().gap(10.0);
    if let Some(error) = error {
        root = root.child(error_box(&error, t).key("offpeak-history-error"));
    }
    let rows: Vec<(usize, &Value)> = offpeak_history_rows(s.m3_get("offPeakHistory"))
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.get("historyDeletedAt").map_or(true, Value::is_null))
        .collect();
    if loading && rows.is_empty() {
        return root.child(
            loading_box(&loc(s, "加载中...", "Loading..."), t, k).key("offpeak-history-loading"),
        );
    }
    if rows.is_empty() {
        return root.child(
            empty_box(&loc(s, "还没有历史记录。", "No history yet."), "", t)
                .key("offpeak-history-empty"),
        );
    }
    let mut table = col()
        .key("offpeak-history-table")
        .w_full()
        .radius(8.0)
        .border(1.0, t.border)
        .clip_rounded(8.0);
    table = table.child(
        row()
            .key("offpeak-history-header")
            .w_full()
            .h(30.0)
            .px(10.0)
            .items_center()
            .gap(8.0)
            .fill(t.surface)
            .child(
                text(loc(s, "指令", "Instructions"))
                    .font(ty.xs_medium)
                    .color(t.foreground_subtle)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .child(
                text(loc(s, "触发时间", "Triggered"))
                    .font(ty.xs_medium)
                    .color(t.foreground_subtle)
                    .w(138.0)
                    .shrink_by(0.0)
                    .nowrap(),
            )
            .child(
                text(loc(s, "状态", "Status"))
                    .font(ty.xs_medium)
                    .color(t.foreground_subtle)
                    .w(88.0)
                    .shrink_by(0.0)
                    .nowrap(),
            )
            .child(
                text(loc(s, "时长", "Duration"))
                    .font(ty.xs_medium)
                    .color(t.foreground_subtle)
                    .w(72.0)
                    .shrink_by(0.0)
                    .nowrap(),
            ),
    );
    let now = crate::state::now_ms();
    for (index, entry) in rows {
        let raw_id = vstr(entry, "id").trim();
        let row_id = if raw_id.is_empty() {
            let task_id = vstr(entry, "taskId").trim();
            if task_id.is_empty() {
                format!("entry-{index}")
            } else {
                format!("{task_id}-{index}")
            }
        } else {
            raw_id.to_string()
        };
        let prompt = vstr(entry, "prompt").trim().to_string();
        let title = vstr(entry, "title").trim().to_string();
        let instructions = if !prompt.is_empty() {
            prompt
        } else if !title.is_empty() {
            title
        } else {
            row_id.clone()
        };
        let started = vint(entry, "startedAt")
            .or_else(|| vint(entry, "createdAt"))
            .unwrap_or(0);
        let status = offpeak_history_status(vstr(entry, "status"));
        let status_label = offpeak_history_status_label(s, status);
        let status_color = match status {
            "succeeded" => t.success,
            "failed" => t.destructive,
            "skipped" => t.foreground_subtle,
            _ => t.brand,
        };
        let ended = match status {
            "succeeded" | "failed" | "skipped" => vint(entry, "endedAt").unwrap_or(now),
            _ => now,
        };
        let duration_minutes = vint(entry, "durationMinutes")
            .filter(|minutes| *minutes > 0)
            .unwrap_or_else(|| {
                if started > 0 && ended > started {
                    ((((ended - started) as f64) / 60_000.0).round() as i64).max(1)
                } else {
                    1
                }
            })
            .max(1);
        let duration_label = if is_zh(s) {
            format!("{duration_minutes} 分钟")
        } else {
            format!("{duration_minutes} min")
        };
        table = table.child(
            row()
                .key(format!("offpeak-history-row-{row_id}"))
                .w_full()
                .min_h(40.0)
                .px(10.0)
                .py(6.0)
                .items_center()
                .gap(8.0)
                .hover(t.surface_hover)
                .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
                .child(
                    text(instructions)
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    text(format_datetime(started))
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .w(138.0)
                        .shrink_by(0.0)
                        .nowrap(),
                )
                .child(
                    row()
                        .w(88.0)
                        .shrink_by(0.0)
                        .items_center()
                        .gap(4.0)
                        .child(el().size(6.0, 6.0).radius(3.0).fill(status_color))
                        .child(text(status_label).font(ty.sm).color(status_color).nowrap()),
                )
                .child(
                    text(duration_label)
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .w(72.0)
                        .shrink_by(0.0)
                        .nowrap(),
                ),
        );
    }
    root.child(table)
}

// ── Saved Workflows ─────────────────────────────────────────────────────────

fn workflow_id(entry: &Value) -> String {
    let id = vstr(entry, "id").trim();
    if !id.is_empty() {
        return id.to_string();
    }
    let name = vstr(entry, "name").trim();
    let scope = workflow_scope(entry);
    format!("{}:{}", scope, name)
}

fn workflow_name(entry: &Value) -> String {
    let name = vstr(entry, "name").trim();
    if name.is_empty() {
        vstr(entry, "id").trim().to_string()
    } else {
        name.to_string()
    }
}

fn workflow_scope(entry: &Value) -> &'static str {
    if vstr(entry, "scope") == "global" || vstr(entry, "scope") == "user" {
        "global"
    } else {
        "project"
    }
}

fn workflow_workspace(entry: &Value) -> String {
    vstr(entry, "workspacePath").trim().to_string()
}

fn workflow_effective_workspace(s: &AppState, entry: &Value) -> String {
    let existing = workflow_workspace(entry);
    if !existing.is_empty() {
        existing
    } else if workflow_scope(entry) == "project" {
        default_workspace(s).unwrap_or_default()
    } else {
        String::new()
    }
}

fn workflow_args_vec(entry: &Value) -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = Vec::new();
    if let Some(args) = entry.get("args") {
        if let Some(items) = args.as_array() {
            for item in items {
                if let Some(name) = item.as_str() {
                    if !name.trim().is_empty() {
                        out.push((name.trim().to_string(), json!({})));
                    }
                } else if item.is_object() {
                    let name = vstr(item, "name").trim();
                    if !name.is_empty() {
                        out.push((name.to_string(), item.clone()));
                    }
                }
            }
        } else if let Some(map) = args.as_object() {
            for (name, decl) in map {
                if !name.trim().is_empty() {
                    out.push((name.clone(), decl.clone()));
                }
            }
        }
    }
    out
}

fn arg_decl_type(decl: &Value) -> String {
    let raw = vstr(decl, "type").trim().to_lowercase();
    match raw.as_str() {
        "number" | "boolean" | "json" | "string" => raw,
        _ => "string".to_string(),
    }
}

fn arg_default_value(decl: &Value) -> Option<Value> {
    decl.get("defaultValue")
        .or_else(|| decl.get("default"))
        .cloned()
}

fn arg_default_text(decl: &Value) -> String {
    let ty = arg_decl_type(decl);
    match arg_default_value(decl) {
        Some(value) => match ty.as_str() {
            "boolean" => value.as_bool().map(|b| b.to_string()).unwrap_or_default(),
            "string" => value
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| scalar_text(Some(&value))),
            "number" => scalar_text(Some(&value)),
            _ => match value {
                Value::String(s) => s,
                other => serde_json::to_string(&other).unwrap_or_default(),
            },
        },
        None => {
            if ty == "boolean" {
                "false".to_string()
            } else {
                String::new()
            }
        }
    }
}

fn workflow_params(action: &str, id: &str, name: &str, scope: &str, workspace: &str) -> Value {
    let mut payload = serde_json::Map::new();
    if !name.trim().is_empty() {
        payload.insert("name".to_string(), json!(name));
    }
    if !scope.trim().is_empty() {
        payload.insert("scope".to_string(), json!(scope));
    }
    let mut obj = serde_json::Map::new();
    obj.insert("action".to_string(), json!(action));
    if !id.trim().is_empty() {
        obj.insert("id".to_string(), json!(id));
    }
    if !workspace.trim().is_empty() {
        obj.insert("workspacePath".to_string(), json!(workspace));
    }
    if !payload.is_empty() {
        obj.insert("payload".to_string(), Value::Object(payload));
    }
    Value::Object(obj)
}

fn workflow_detail_obj(value: Option<&Value>) -> Option<&Value> {
    let value = value?;
    if let Some(workflow) = value.get("workflow").filter(|item| item.is_object()) {
        return Some(workflow);
    }
    if let Some(result) = value.get("result").filter(|item| item.is_object()) {
        if let Some(workflow) = result.get("workflow").filter(|item| item.is_object()) {
            return Some(workflow);
        }
        if result.get("name").is_some() || result.get("script").is_some() {
            return Some(result);
        }
    }
    if value.get("name").is_some()
        || value.get("script").is_some()
        || value.get("description").is_some()
    {
        Some(value)
    } else {
        None
    }
}

fn workflow_runs_vec(value: Option<&Value>) -> &[Value] {
    let Some(value) = value else {
        return &[];
    };
    if let Some(items) = value.as_array() {
        return items.as_slice();
    }
    for key in ["runs", "items"] {
        if let Some(items) = value.get(key).and_then(Value::as_array) {
            return items.as_slice();
        }
    }
    if let Some(result) = value.get("result") {
        if let Some(items) = result.as_array() {
            return items.as_slice();
        }
        if let Some(items) = result.get("runs").and_then(Value::as_array) {
            return items.as_slice();
        }
    }
    &[]
}

fn open_workflow_detail(s: &mut AppState, entry: &Value) {
    let id = workflow_id(entry);
    let name = workflow_name(entry);
    let scope = workflow_scope(entry).to_string();
    let workspace = workflow_effective_workspace(s, entry);
    s.m3.wf_selected_id = Some(id.clone());
    s.m3.wf_launch_id = None;
    s.m3.wf_meta_editing = false;
    s.m3.confirm_delete_key = None;
    s.m3.data.insert("wfUiScope".to_string(), json!(scope));
    s.m3.data
        .insert("wfUiWorkspace".to_string(), json!(workspace));
    s.m3.data.insert("wfUiName".to_string(), json!(name));
    s.m3.data.remove("wfUiMoveId");
    s.m3.data.remove("wfUiError");
    s.m3.data.remove("wfUiLaunchError");
    s.m3_rpc(
        "automations.workflow",
        workflow_params("get", &id, &name, &scope, &workspace),
    );
    s.m3_rpc(
        "automations.workflow",
        workflow_params("listRuns", &id, &name, &scope, &workspace),
    );
}

fn open_workflow_launch(s: &mut AppState, workflow: &Value) {
    let id = workflow_id(workflow);
    let args = workflow_args_vec(workflow);
    s.m3.wf_launch_id = Some(id);
    s.m3.data.remove("wfUiLaunchError");
    s.m3.wf_launch_args.clear();
    for (name, decl) in &args {
        let mut edit = TextEdit::new("");
        edit.replace_text(arg_default_text(decl));
        s.m3.wf_launch_args.insert(name.clone(), edit);
    }
    let scope = workflow_scope(workflow);
    let workspace = {
        let resolved = workflow_effective_workspace(s, workflow);
        if !resolved.is_empty() {
            resolved
        } else {
            default_workspace(s).unwrap_or_default()
        }
    };
    s.m3.data
        .insert("wfUiLaunchScope".to_string(), json!(scope));
    s.m3.data
        .insert("wfUiLaunchWorkspace".to_string(), json!(workspace));
}

fn launch_arg_edit<'a>(s: &'a mut AppState, name: &str) -> &'a mut TextEdit {
    s.m3.wf_launch_args
        .entry(name.to_string())
        .or_insert_with(|| TextEdit::new(""))
}

fn workflows_section(s: &AppState, t: &ZCodeTokens, k: &Kit, data: Option<&Value>) -> El {
    let ty = t.typography();
    let loading = s.m3_is_loading("automations.list") || s.m3_is_loading("automations");
    let error = s.m3_error("automations").map(str::to_string);
    let mut root = col().key("workflows-section").w_full().gap(14.0);

    if let Some(value) = data {
        if !vbool(value, "available", true) {
            return root.child(host_only_box(s, "工作流", "Saved Workflows", t));
        }
    }
    if let Some(error) = error {
        root = root.child(error_box(&error, t).key("workflows-error"));
    }
    if let Some(notice) = notice_banner(s, t) {
        root = root.child(notice);
    }
    if data.is_none() {
        if loading {
            return root.child(
                loading_box(&loc(s, "正在加载工作流…", "Loading workflows…"), t, k)
                    .key("workflows-loading"),
            );
        }
        return root.child(
            col()
                .key("workflows-unloaded")
                .w_full()
                .items_center()
                .gap(10.0)
                .child(
                    text(loc(s, "暂无工作流", "No saved workflows"))
                        .font(ty.base_medium)
                        .color(t.foreground),
                )
                .child(pill_btn(
                    "workflows-reload",
                    &loc(s, "刷新", "Refresh"),
                    false,
                    true,
                    false,
                    |s: &mut AppState, tx: &mut Tx| {
                        s.m3_rpc("automations.list", json!({}));
                        tx.instant();
                    },
                    t,
                )),
        );
    }

    let data = data.unwrap();
    let workflows = arr(Some(data), "workflows");

    if let Some(launch_id) = s.m3.wf_launch_id.clone() {
        let launch_entry = workflows
            .iter()
            .find(|item| workflow_id(item) == launch_id)
            .or_else(|| {
                workflow_detail_obj(s.m3_get("workflowDetail")).filter(|detail| {
                    vstr(detail, "name") == {
                        let name =
                            s.m3.data
                                .get("wfUiName")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                        name
                    }
                })
            });
        let launch_name = launch_entry
            .map(workflow_name)
            .or_else(|| {
                s.m3.data
                    .get("wfUiName")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| launch_id.clone());
        let launch_scope = launch_entry.map(workflow_scope).unwrap_or("project");
        let launch_workspace = launch_entry
            .map(workflow_workspace)
            .filter(|ws| !ws.trim().is_empty())
            .or_else(|| {
                s.m3.data
                    .get("wfUiLaunchWorkspace")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        let args = launch_entry.map(workflow_args_vec).unwrap_or_default();
        root = root.child(workflow_launch_dialog(
            s,
            t,
            k,
            &launch_id,
            &launch_name,
            launch_scope,
            &launch_workspace,
            &args,
        ));
    }

    if let Some(move_id) =
        s.m3.data
            .get("wfUiMoveId")
            .and_then(Value::as_str)
            .map(str::to_string)
    {
        let entry = workflows.iter().find(|item| workflow_id(item) == move_id);
        if let Some(entry) = entry {
            root = root.child(workflow_move_panel(s, t, entry));
        }
    }

    if let Some(selected_id) = s.m3.wf_selected_id.clone() {
        let entry = workflows
            .iter()
            .find(|item| workflow_id(item) == selected_id)
            .or_else(|| {
                workflows
                    .iter()
                    .find(|item| workflow_name(item) == selected_id)
            });
        root = root.child(workflow_detail_view(s, t, k, &selected_id, entry));
        return root;
    }

    let mut header = row()
        .key("workflows-hub-header")
        .w_full()
        .items_center()
        .gap(10.0)
        .flex_wrap()
        .child(
            text(loc(s, "已保存的工作流", "Saved workflows"))
                .font(ty.lg)
                .color(t.foreground),
        )
        .child(chip(&format!("{}", workflows.len()), t))
        .child(el().grow(1.0));
    header = header.child(if loading {
        row()
            .key("workflows-refresh-loading")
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
            "workflows-refresh",
            &icons::REFRESH_CW,
            &loc(s, "刷新", "Refresh"),
            |s: &mut AppState, tx: &mut Tx| {
                s.m3_rpc("automations.list", json!({}));
                tx.instant();
            },
            t,
        )
    });
    root = root.child(header);

    // Global group.
    let globals: Vec<&Value> = workflows
        .iter()
        .filter(|entry| workflow_scope(entry) == "global")
        .collect();
    let mut global_group = col()
        .key("workflows-global-group")
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .flex_wrap()
                .child(
                    text(loc(s, "全局", "Global"))
                        .font(ty.base_medium)
                        .color(t.foreground),
                )
                .child(chip(
                    &loc(s, "对所有项目可见", "Visible from every project"),
                    t,
                ))
                .child(chip(&format!("{}", globals.len()), t)),
        );
    let globals_empty = globals.is_empty();
    if globals_empty {
        global_group = global_group.child(
            text(loc(
                s,
                "还没有全局工作流。适合放不依赖某个项目的流程，例如深度调研。",
                "No global workflows yet. Good for flows that depend on no particular project, such as deep research.",
            ))
            .font(ty.sm)
            .color(t.foreground_subtlest)
            .wrap(),
        );
    } else {
        let mut grid = row()
            .key("workflows-global-list")
            .w_full()
            .gap(16.0)
            .flex_wrap();
        for entry in globals {
            grid = grid.child(workflow_card(s, t, entry));
        }
        global_group = global_group.child(grid);
    }
    root = root.child(global_group);

    // Project groups keyed by workspacePath.
    let locals = local_workspace_options(s);
    let mut project_paths: Vec<String> = Vec::new();
    for entry in workflows
        .iter()
        .filter(|entry| workflow_scope(entry) != "global")
    {
        let workspace = workflow_effective_workspace(s, entry);
        if !project_paths.contains(&workspace) {
            project_paths.push(workspace);
        }
    }
    for (_label, path) in &locals {
        if !project_paths.contains(path) {
            project_paths.push(path.clone());
        }
    }
    let mut any_project_cards = false;
    for path in project_paths {
        let entries: Vec<&Value> = workflows
            .iter()
            .filter(|entry| {
                workflow_scope(entry) != "global" && workflow_effective_workspace(s, entry) == path
            })
            .collect();
        if entries.is_empty() && !locals.iter().any(|(_, local)| local == &path) {
            continue;
        }
        if entries.is_empty() {
            continue;
        }
        any_project_cards = true;
        let label = workspace_label(s, &path);
        let mut group = col()
            .key(format!("workflows-project-group-{}", path))
            .w_full()
            .gap(10.0)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .flex_wrap()
                    .child(text(label).font(ty.base_medium).color(t.foreground))
                    .child(chip(&format!("{}", entries.len()), t)),
            );
        let mut grid = row()
            .key(format!("workflows-project-list-{}", path))
            .w_full()
            .gap(16.0)
            .flex_wrap();
        for entry in entries {
            grid = grid.child(workflow_card(s, t, entry));
        }
        group = group.child(grid);
        root = root.child(group);
    }

    if workflows.is_empty() || (!any_project_cards && globals_empty && locals.is_empty()) {
        let mut empty = col()
            .key("workflows-empty-state")
            .w_full()
            .min_h(200.0)
            .items_center()
            .justify_center()
            .gap(8.0)
            .padding(24.0)
            .radius(16.0)
            .fill(t.background)
            .border(1.0, t.border)
            .child(
                text(loc(
                    s,
                    "已打开的项目里还没有保存的工作流",
                    "No saved workflows in your open projects yet",
                ))
                .font(ty.base_medium)
                .color(t.foreground),
            )
            .child(
                text(loc(
                    s,
                    "在对话里让 ZCode 设计工作流，跑通之后再让它保存到项目里。未打开的项目不会出现在这里。",
                    "Design a workflow with ZCode in chat, then have it save the workflow to a project once it works. Projects that aren't open don't appear here.",
                ))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .wrap(),
            );
        if locals.is_empty() && workflows.is_empty() {
            empty = empty.child(
                text(loc(
                    s,
                    "打开一个项目以查看它的工作流。",
                    "Open a workspace to see its workflows.",
                ))
                .font(ty.xs)
                .color(t.foreground_subtle),
            );
        }
        root = root.child(empty);
    }

    root
}

fn workflow_card(s: &AppState, t: &ZCodeTokens, entry: &Value) -> El {
    let ty = t.typography();
    let id = workflow_id(entry);
    let name = workflow_name(entry);
    let description = vstr(entry, "description").trim().to_string();
    let scope = workflow_scope(entry);
    let args = workflow_args_vec(entry);
    let updated_at = vint(entry, "updatedAt").unwrap_or(0);
    let entry_click = entry.clone();
    let entry_run = entry.clone();
    let mut main = col()
        .key(format!("workflow-card-main-{}", id))
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(name.clone())
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            open_workflow_detail(s, &entry_click);
            tx.instant();
        })
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text(name.clone())
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                )
                .child(chip(
                    &if scope == "global" {
                        loc(s, "全局", "Global")
                    } else {
                        loc(s, "项目", "Project")
                    },
                    t,
                )),
        );
    if !description.is_empty() {
        main = main.child(
            text(description.clone())
                .font(ty.sm)
                .color(t.foreground_subtle)
                .w_full()
                .min_w(0.0)
                .wrap(),
        );
    }
    if updated_at > 0 {
        main = main.child(
            text(relative_time_text(s, updated_at, crate::state::now_ms()))
                .font(ty.xs)
                .color(t.foreground_subtlest)
                .truncate(),
        );
    }
    let mut args_row = row()
        .key(format!("workflow-card-args-{}", id))
        .w_full()
        .items_center()
        .gap(6.0)
        .flex_wrap();
    for (arg_name, _) in args.iter().take(3) {
        args_row = args_row.child(chip(arg_name, t));
    }
    if args.len() > 3 {
        args_row = args_row.child(chip(&format!("+{}", args.len() - 3), t));
    }
    if !args.is_empty() {
        main = main.child(args_row);
    }

    let run_btn = small_btn(
        &format!("workflow-card-run-{}", id),
        &loc(s, "运行", "Run"),
        true,
        false,
        move |s: &mut AppState, _tx: &mut Tx| {
            let args = workflow_args_vec(&entry_run);
            if args.is_empty() && workflow_scope(&entry_run) != "global" {
                launch_workflow_direct(s, &entry_run);
            } else {
                open_workflow_launch(s, &entry_run);
            }
        },
        t,
    );
    let mut actions = row()
        .key(format!("workflow-card-actions-{}", id))
        .w_full()
        .items_center()
        .gap(6.0)
        .flex_wrap()
        .child(run_btn);
    if scope == "global" {
        let id_move = id.clone();
        actions = actions.child(small_btn(
            &format!("workflow-card-move-{}", id),
            &loc(s, "移到项目…", "Move to project…"),
            true,
            false,
            move |s: &mut AppState, _tx: &mut Tx| {
                s.m3.data
                    .insert("wfUiMoveId".to_string(), json!(id_move.clone()));
                s.m3.data.remove("wfUiError");
            },
            t,
        ));
    }
    let tag = format!("wfDelete:{}", id);
    let confirming = s.m3.confirm_delete_key.as_deref() == Some(tag.as_str());
    let id_delete = id.clone();
    let entry_delete = entry.clone();
    let tag_click = tag.clone();
    let delete_label = if confirming {
        loc(s, "确认删除", "Confirm delete")
    } else {
        loc(s, "删除工作流", "Delete workflow")
    };
    actions = actions.child(small_btn(
        &format!("workflow-card-delete-{}", id),
        &delete_label,
        true,
        true,
        move |s: &mut AppState, _tx: &mut Tx| {
            if s.m3.confirm_delete_key.as_deref() == Some(tag_click.as_str()) {
                s.m3.confirm_delete_key = None;
                delete_workflow(s, &entry_delete);
                if s.m3.wf_selected_id.as_deref() == Some(id_delete.as_str()) {
                    s.m3.wf_selected_id = None;
                }
            } else {
                s.m3.confirm_delete_key = Some(tag_click.clone());
            }
        },
        t,
    ));
    actions = actions.child(el().grow(1.0));

    col()
        .key(format!("workflow-card-{}", id))
        .grow(1.0)
        .min_w(300.0)
        .min_h(132.0)
        .gap(8.0)
        .padding(12.0)
        .radius(12.0)
        .fill(t.background)
        .border(1.0, t.border)
        .child(main)
        .child(actions)
}

fn delete_workflow(s: &mut AppState, entry: &Value) {
    let id = workflow_id(entry);
    let name = workflow_name(entry);
    let scope = workflow_scope(entry);
    let workspace = workflow_effective_workspace(s, entry);
    s.m3_rpc(
        "automations.mutate",
        json!({
            "action": "deleteWorkflow",
            "id": id,
            "payload": {
                "name": name,
                "scope": scope,
                "workspacePath": workspace,
            }
        }),
    );
}

fn launch_workflow_direct(s: &mut AppState, entry: &Value) {
    let id = workflow_id(entry);
    let name = workflow_name(entry);
    let scope = workflow_scope(entry);
    let workspace = {
        let resolved = workflow_effective_workspace(s, entry);
        if !resolved.is_empty() {
            resolved
        } else {
            default_workspace(s).unwrap_or_default()
        }
    };
    let mut payload = serde_json::Map::new();
    payload.insert("name".to_string(), json!(name));
    payload.insert("scope".to_string(), json!(scope));
    let mut params = serde_json::Map::new();
    params.insert("action".to_string(), json!("launch"));
    params.insert("id".to_string(), json!(id));
    if !workspace.is_empty() {
        params.insert("workspacePath".to_string(), json!(workspace));
    }
    params.insert("payload".to_string(), Value::Object(payload));
    s.m3.data.remove("wfUiLaunchError");
    s.m3_rpc("automations.workflow", Value::Object(params));
}

fn workflow_launch_dialog(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    id: &str,
    name: &str,
    scope: &str,
    workspace: &str,
    args: &[(String, Value)],
) -> El {
    let ty = t.typography();
    let mut card = col()
        .key("workflow-launch-dialog")
        .w_full()
        .gap(12.0)
        .padding(16.0)
        .radius(12.0)
        .fill(t.popover)
        .border(1.0, t.popover_border)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text(if is_zh(s) {
                        format!("运行 {name}")
                    } else {
                        format!("Run {name}")
                    })
                    .font(ty.base_medium)
                    .color(t.foreground)
                    .grow(1.0),
                )
                .child(badge(
                    &if scope == "global" {
                        loc(s, "全局", "Global")
                    } else {
                        loc(s, "项目", "Project")
                    },
                    BadgeTone::Neutral,
                    t,
                )),
        );
    if scope == "global" {
        let options = local_workspace_options(s);
        let selected =
            s.m3.data
                .get("wfUiLaunchWorkspace")
                .and_then(Value::as_str)
                .unwrap_or(workspace)
                .to_string();
        let mut target_row = row()
            .key("workflow-launch-target")
            .w_full()
            .items_center()
            .gap(6.0)
            .flex_wrap()
            .child(
                text(loc(s, "运行于", "Run in"))
                    .font(ty.sm_medium)
                    .color(t.foreground_subtle),
            );
        if options.is_empty() {
            target_row = target_row.child(
                text(loc(
                    s,
                    "打开一个本地项目以运行",
                    "Open a local project to run this workflow",
                ))
                .font(ty.sm)
                .color(t.warning_surface_foreground),
            );
        } else {
            for (label, path) in options {
                let selected_here = selected == path;
                let path_click = path.clone();
                target_row = target_row.child(pill_tab(
                    &format!("workflow-launch-target-{}", path),
                    &label,
                    selected_here,
                    move |s: &mut AppState, _tx: &mut Tx| {
                        s.m3.data
                            .insert("wfUiLaunchWorkspace".to_string(), json!(path_click.clone()));
                    },
                    t,
                ));
            }
        }
        card = card.child(target_row);
    }
    if args.is_empty() {
        card = card.child(
            text(loc(
                s,
                "此工作流没有参数。",
                "This workflow has no arguments.",
            ))
            .font(ty.sm)
            .color(t.foreground_subtle),
        );
    } else {
        for (arg_name, decl) in args {
            let arg_type = arg_decl_type(decl);
            let required = vbool(decl, "required", false);
            let label = if required {
                format!("{arg_name} *")
            } else {
                arg_name.clone()
            };
            let description = vstr(decl, "description").trim().to_string();
            let edit_ref =
                s.m3.wf_launch_args
                    .get(arg_name)
                    .cloned()
                    .unwrap_or_else(|| TextEdit::new(&arg_default_text(decl)));
            let key_name = arg_name.clone();
            let input = text_input(
                &edit_ref,
                &format!("{} ({})", arg_name, arg_type),
                &format!("workflow-launch-arg-{}", arg_name),
                move |s: &mut AppState| launch_arg_edit(s, &key_name),
                t,
                k,
            );
            let hint = if description.is_empty() {
                format!("{}: {}", loc(s, "类型", "Type"), arg_type)
            } else {
                format!("{} · {}: {}", description, loc(s, "类型", "Type"), arg_type)
            };
            let mut field = field_box(
                &format!("workflow-launch-field-{}", arg_name),
                &label,
                &hint,
                input_box(input, t),
                t,
            );
            if let Some(default_text) = arg_default_value(decl).map(|_| arg_default_text(decl)) {
                if !default_text.is_empty() {
                    field = field.child(
                        text(format!("{}: {}", loc(s, "默认值", "Default"), default_text))
                            .font(ty.xs)
                            .color(t.foreground_subtle),
                    );
                }
            }
            card = card.child(field);
        }
    }
    card = card.child(
        row()
            .w_full()
            .items_center()
            .gap(8.0)
            .padding(10.0)
            .radius(8.0)
            .fill(t.surface)
            .child(icons::icon_el(&icons::INFO, 14.0, t.foreground_subtle))
            .child(
                text(if scope == "global" {
                    let target_label = {
                        let selected =
                            s.m3.data
                                .get("wfUiLaunchWorkspace")
                                .and_then(Value::as_str)
                                .unwrap_or(workspace);
                        workspace_label(s, selected)
                    };
                    if is_zh(s) {
                        format!("将立即在 {target_label} 的新会话中运行")
                    } else {
                        format!("Starts right away in a new session in {target_label}")
                    }
                } else {
                    let label = workspace_label(s, workspace);
                    if is_zh(s) {
                        format!("将立即在 {label} 的新会话中运行")
                    } else {
                        format!("Starts right away in a new session in {label}")
                    }
                })
                .font(ty.xs)
                .color(t.foreground_subtle)
                .grow(1.0)
                .wrap(),
            ),
    );
    if let Some(error) =
        s.m3.data
            .get("wfUiLaunchError")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
    {
        card = card.child(error_box(error, t).key("workflow-launch-error"));
    }
    let id_owned = id.to_string();
    let name_owned = name.to_string();
    let scope_owned = scope.to_string();
    let args_defs: Vec<(String, Value)> = args.to_vec();
    card = card.child(
        row()
            .w_full()
            .items_center()
            .gap(8.0)
            .flex_wrap()
            .child(white_icon_btn(
                "workflow-launch-submit",
                &icons::PLAY,
                &loc(s, "运行", "Run"),
                true,
                move |s: &mut AppState, _tx: &mut Tx| {
                    let mut args_map = serde_json::Map::new();
                    for (arg_name, decl) in &args_defs {
                        let raw =
                            s.m3.wf_launch_args
                                .get(arg_name)
                                .map(|edit| edit.text.clone())
                                .unwrap_or_default();
                        let arg_type = arg_decl_type(decl);
                        let required = vbool(decl, "required", false);
                        let has_default = arg_default_value(decl).is_some();
                        if raw.trim().is_empty() && arg_type != "boolean" {
                            if required && !has_default {
                                let message = if is_zh(s) {
                                    format!("参数 {arg_name} 为必填项")
                                } else {
                                    format!("Argument {arg_name} is required")
                                };
                                s.m3.data
                                    .insert("wfUiLaunchError".to_string(), json!(message));
                                return;
                            }
                            continue;
                        }
                        let parsed = match arg_type.as_str() {
                            "number" => raw
                                .trim()
                                .parse::<f64>()
                                .ok()
                                .filter(|n| n.is_finite())
                                .map(|n| json!(n)),
                            "boolean" => match raw.trim().to_lowercase().as_str() {
                                "true" => Some(json!(true)),
                                "false" => Some(json!(false)),
                                _ => None,
                            },
                            "json" => serde_json::from_str::<Value>(raw.trim()).ok(),
                            _ => Some(json!(raw.clone())),
                        };
                        match parsed {
                            Some(value) => {
                                args_map.insert(arg_name.clone(), value);
                            }
                            None => {
                                let message = if arg_type == "json" {
                                    if is_zh(s) {
                                        format!("参数 {arg_name} 不是合法的 JSON")
                                    } else {
                                        format!("Argument {arg_name} is not valid JSON")
                                    }
                                } else if is_zh(s) {
                                    format!("参数 {arg_name} 需要一个数字")
                                } else {
                                    format!("Argument {arg_name} must be a number")
                                };
                                s.m3.data
                                    .insert("wfUiLaunchError".to_string(), json!(message));
                                return;
                            }
                        }
                    }
                    let target_workspace = {
                        let stored =
                            s.m3.data
                                .get("wfUiLaunchWorkspace")
                                .and_then(Value::as_str)
                                .map(str::to_string);
                        stored
                            .filter(|path| !path.trim().is_empty())
                            .unwrap_or_else(|| default_workspace(s).unwrap_or_default())
                    };
                    if scope_owned == "global" && target_workspace.trim().is_empty() {
                        let message = loc(
                            s,
                            "打开一个本地项目以运行",
                            "Open a local project to run this workflow",
                        );
                        s.m3.data
                            .insert("wfUiLaunchError".to_string(), json!(message));
                        return;
                    }
                    let mut payload = serde_json::Map::new();
                    payload.insert("name".to_string(), json!(name_owned));
                    payload.insert("scope".to_string(), json!(scope_owned));
                    if !args_map.is_empty() {
                        payload.insert("args".to_string(), Value::Object(args_map));
                    }
                    let mut params = serde_json::Map::new();
                    params.insert("action".to_string(), json!("launch"));
                    params.insert("id".to_string(), json!(id_owned));
                    if !target_workspace.trim().is_empty() {
                        params.insert("workspacePath".to_string(), json!(target_workspace));
                    }
                    params.insert("payload".to_string(), Value::Object(payload));
                    s.m3.data.remove("wfUiLaunchError");
                    s.m3_rpc("automations.workflow", Value::Object(params));
                    s.m3.wf_launch_id = None;
                    s.m3.wf_launch_args.clear();
                },
                t,
            ))
            .child(small_btn(
                "workflow-launch-cancel",
                &loc(s, "取消", "Cancel"),
                true,
                false,
                |s: &mut AppState, _tx: &mut Tx| {
                    s.m3.wf_launch_id = None;
                    s.m3.wf_launch_args.clear();
                    s.m3.data.remove("wfUiLaunchError");
                },
                t,
            )),
    );
    card
}

fn workflow_move_panel(s: &AppState, t: &ZCodeTokens, entry: &Value) -> El {
    let ty = t.typography();
    let id = workflow_id(entry);
    let name = workflow_name(entry);
    let options = local_workspace_options(s);
    let mut panel = col()
        .key("workflow-move-dialog")
        .w_full()
        .gap(10.0)
        .padding(14.0)
        .radius(12.0)
        .fill(t.popover)
        .border(1.0, t.popover_border)
        .child(
            text(loc(s, "移到项目", "Move to project"))
                .font(ty.base_medium)
                .color(t.foreground),
        )
        .child(
            text(loc(s, "项目", "Project"))
                .font(ty.sm_medium)
                .color(t.foreground_subtle),
        );
    if options.is_empty() {
        panel = panel.child(
            text(loc(
                s,
                "打开一个本地项目以移动",
                "Open a local project to move this workflow",
            ))
            .font(ty.sm)
            .color(t.warning_surface_foreground),
        );
    } else {
        let mut list = row()
            .key("workflow-move-targets")
            .w_full()
            .items_center()
            .gap(6.0)
            .flex_wrap();
        for (label, path) in options {
            let id_click = id.clone();
            let name_click = name.clone();
            let workspace_click = path.clone();
            let label_click = label.clone();
            list = list.child(small_btn(
                &format!("workflow-move-target-{}", path),
                &label,
                true,
                false,
                move |s: &mut AppState, _tx: &mut Tx| {
                    let mut params = workflow_params(
                        "move",
                        &id_click,
                        &name_click,
                        "project",
                        &workspace_click,
                    );
                    if let Some(obj) = params.as_object_mut() {
                        if let Some(payload) = obj.get_mut("payload").and_then(Value::as_object_mut)
                        {
                            payload.insert(
                                "workspacePath".to_string(),
                                json!(workspace_click.clone()),
                            );
                        }
                    }
                    s.m3_rpc("automations.workflow", params);
                    s.m3.data.remove("wfUiMoveId");
                    s.m3.data.remove("wfUiError");
                    s.m3.wf_selected_id = None;
                    set_notice(
                        s,
                        &if is_zh(s) {
                            format!("已移到 {label_click}")
                        } else {
                            format!("Moved to {label_click}")
                        },
                    );
                },
                t,
            ));
        }
        panel = panel.child(list);
    }
    panel = panel.child(row().w_full().items_center().gap(8.0).child(small_btn(
        "workflow-move-cancel",
        &loc(s, "取消", "Cancel"),
        true,
        false,
        |s: &mut AppState, _tx: &mut Tx| {
            s.m3.data.remove("wfUiMoveId");
            s.m3.data.remove("wfUiError");
        },
        t,
    )));
    panel
}

fn workflow_detail_view(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    selected_id: &str,
    entry: Option<&Value>,
) -> El {
    let ty = t.typography();
    let entry_cloned = entry.cloned();
    let loading = s.m3_is_loading("automations.workflow") || s.m3_is_loading("workflowDetail");
    let error = s
        .m3_error("workflowDetail")
        .map(str::to_string)
        .or_else(|| s.m3_error("automations.workflow").map(str::to_string));
    let detail = workflow_detail_obj(s.m3_get("workflowDetail"));
    let fallback_name = entry_cloned
        .as_ref()
        .map(workflow_name)
        .or_else(|| {
            s.m3.data
                .get("wfUiName")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| selected_id.to_string());
    let fallback_scope = entry_cloned
        .as_ref()
        .map(workflow_scope)
        .or_else(|| {
            s.m3.data
                .get("wfUiScope")
                .and_then(Value::as_str)
                .map(|value| {
                    if value == "global" {
                        "global"
                    } else {
                        "project"
                    }
                })
        })
        .unwrap_or("project");
    let fallback_workspace = entry_cloned
        .as_ref()
        .map(|entry| workflow_effective_workspace(s, entry))
        .filter(|ws| !ws.trim().is_empty())
        .or_else(|| {
            s.m3.data
                .get("wfUiWorkspace")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();

    let workflow = detail
        .cloned()
        .unwrap_or_else(|| entry_cloned.clone().unwrap_or_else(|| json!({})));
    let name = {
        let value = vstr(&workflow, "name").trim();
        if value.is_empty() {
            fallback_name.clone()
        } else {
            value.to_string()
        }
    };
    let scope = match vstr(&workflow, "scope") {
        "global" | "user" => "global",
        "project" => "project",
        _ => fallback_scope,
    };
    let workspace = {
        let value = workflow_effective_workspace(s, &workflow);
        if value.is_empty() {
            fallback_workspace.clone()
        } else {
            value
        }
    };
    let description = vstr(&workflow, "description").trim().to_string();
    let when_to_use = vstr(&workflow, "whenToUse").trim().to_string();
    let script = vstr(&workflow, "script").to_string();
    let path = vstr(&workflow, "path").trim().to_string();
    let args = workflow_args_vec(&workflow);

    let mut root = col().key("workflow-detail-view").w_full().gap(14.0);

    let back = icon_btn(
        "workflow-detail-back",
        &icons::ARROW_LEFT,
        &loc(s, "返回", "Back"),
        |s: &mut AppState, tx: &mut Tx| {
            s.m3.wf_selected_id = None;
            s.m3.wf_launch_id = None;
            s.m3.wf_meta_editing = false;
            s.m3.data.remove("wfUiMoveId");
            s.m3.data.remove("wfUiError");
            s.m3.data.remove("wfUiLaunchError");
            s.m3.confirm_delete_key = None;
            tx.instant();
        },
        t,
    );
    let entry_for_buttons = entry_cloned.clone();
    let id_for_actions = selected_id.to_string();
    let name_for_actions = name.clone();
    let scope_for_actions = scope.to_string();
    let workspace_for_actions = workspace.clone();
    let mut header = row()
        .key("workflow-detail-header")
        .w_full()
        .items_center()
        .gap(10.0)
        .flex_wrap()
        .child(back)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    row()
                        .items_center()
                        .gap(8.0)
                        .flex_wrap()
                        .child(
                            text(name.clone())
                                .font(ty.lg)
                                .color(t.foreground)
                                .truncate(),
                        )
                        .child(badge(
                            &if scope == "global" {
                                loc(s, "全局", "Global")
                            } else {
                                loc(s, "项目", "Project")
                            },
                            BadgeTone::Neutral,
                            t,
                        )),
                )
                .child(if !description.is_empty() {
                    text(description.clone())
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .w_full()
                        .min_w(0.0)
                        .wrap()
                } else {
                    text("").font(ty.sm)
                }),
        );

    let workflow_for_run = entry_for_buttons.clone().unwrap_or_else(|| {
        json!({
            "id": id_for_actions,
            "name": name_for_actions,
            "scope": scope_for_actions,
            "workspacePath": workspace_for_actions,
            "args": args_declarations_json(&args),
        })
    });
    header = header.child(small_btn(
        "workflow-detail-run",
        &loc(s, "运行", "Run"),
        true,
        false,
        move |s: &mut AppState, _tx: &mut Tx| {
            let args = workflow_args_vec(&workflow_for_run);
            if args.is_empty() && workflow_scope(&workflow_for_run) != "global" {
                launch_workflow_direct(s, &workflow_for_run);
            } else {
                open_workflow_launch(s, &workflow_for_run);
            }
        },
        t,
    ));
    if scope == "global" {
        let move_id = id_for_actions.clone();
        header = header.child(small_btn(
            "workflow-detail-move",
            &loc(s, "移到项目…", "Move to project…"),
            true,
            false,
            move |s: &mut AppState, _tx: &mut Tx| {
                s.m3.data
                    .insert("wfUiMoveId".to_string(), json!(move_id.clone()));
                s.m3.data.remove("wfUiError");
            },
            t,
        ));
    }
    let tag = format!("wfDetailDelete:{}", id_for_actions);
    let confirming = s.m3.confirm_delete_key.as_deref() == Some(tag.as_str());
    let id_delete = id_for_actions.clone();
    let name_delete = name_for_actions.clone();
    let scope_delete = scope_for_actions.clone();
    let workspace_delete = workspace_for_actions.clone();
    let tag_click = tag.clone();
    let delete_label = if confirming {
        loc(s, "确认删除", "Confirm delete")
    } else {
        loc(s, "删除工作流", "Delete workflow")
    };
    header = header.child(small_btn(
        "workflow-detail-delete",
        &delete_label,
        true,
        true,
        move |s: &mut AppState, _tx: &mut Tx| {
            if s.m3.confirm_delete_key.as_deref() == Some(tag_click.as_str()) {
                s.m3.confirm_delete_key = None;
                s.m3_rpc(
                    "automations.mutate",
                    json!({
                        "action": "deleteWorkflow",
                        "id": id_delete.clone(),
                        "payload": {
                            "name": name_delete.clone(),
                            "scope": scope_delete.clone(),
                            "workspacePath": workspace_delete.clone(),
                        }
                    }),
                );
                s.m3.wf_selected_id = None;
                set_notice(
                    s,
                    &if is_zh(s) {
                        format!("已删除工作流「{name_delete}」")
                    } else {
                        format!("Deleted workflow \"{name_delete}\"")
                    },
                );
            } else {
                s.m3.confirm_delete_key = Some(tag_click.clone());
            }
        },
        t,
    ));
    root = root.child(header);

    if let Some(error) = error {
        root = root.child(error_box(&error, t).key("workflow-detail-error"));
    }
    if loading && detail.is_none() {
        root = root.child(
            loading_box(&loc(s, "加载中...", "Loading..."), t, k).key("workflow-detail-loading"),
        );
    }
    if detail.is_none() && !loading {
        if let Some(entry) = entry_cloned.as_ref() {
            let mut retry_entry = entry.clone();
            if let Some(obj) = retry_entry.as_object_mut() {
                obj.entry("id".to_string())
                    .or_insert_with(|| json!(selected_id));
                obj.entry("name".to_string()).or_insert_with(|| json!(name));
                obj.entry("scope".to_string())
                    .or_insert_with(|| json!(scope));
                obj.entry("workspacePath".to_string())
                    .or_insert_with(|| json!(workspace));
            }
            root = root.child(
                col()
                    .key("workflow-detail-unloaded")
                    .w_full()
                    .gap(10.0)
                    .items_start()
                    .child(info_banner(
                        "workflow-detail-unloaded-hint",
                        &loc(
                            s,
                            "无法读取这个工作流，请重试。",
                            "Could not read this workflow. Retry.",
                        ),
                        BadgeTone::Neutral,
                        t,
                    ))
                    .child(small_btn(
                        "workflow-detail-retry",
                        &loc(s, "重试", "Retry"),
                        true,
                        false,
                        move |s: &mut AppState, _tx: &mut Tx| {
                            open_workflow_detail(s, &retry_entry);
                        },
                        t,
                    )),
            );
        }
    }

    // Basic info form.
    let mut basics = col()
        .key("workflow-detail-basics")
        .w_full()
        .gap(10.0)
        .padding(14.0)
        .radius(12.0)
        .fill(t.background)
        .border(1.0, t.border)
        .child(
            row().w_full().items_center().gap(8.0).child(
                text(loc(s, "基本信息", "Basics"))
                    .font(ty.sm_medium)
                    .color(t.foreground)
                    .grow(1.0),
            ),
        );
    if s.m3.wf_meta_editing {
        let name_input = text_input(
            &s.m3.wf_meta_name,
            &loc(s, "工作流名称", "Workflow name"),
            "workflow-meta-name-input",
            |s: &mut AppState| &mut s.m3.wf_meta_name,
            t,
            k,
        );
        let desc_input = text_area(
            &s.m3.wf_meta_desc,
            &loc(s, "说明", "Description"),
            "workflow-meta-desc-input",
            2,
            4,
            |s: &mut AppState| &mut s.m3.wf_meta_desc,
            t,
            k,
        );
        basics = basics
            .child(field_box(
                "workflow-meta-name-field",
                &loc(s, "名称", "Name"),
                "",
                input_box(name_input, t),
                t,
            ))
            .child(field_box(
                "workflow-meta-desc-field",
                &loc(s, "说明", "Description"),
                "",
                area_box(desc_input, t),
                t,
            ));
        let id_save = selected_id.to_string();
        let name_save = name.clone();
        let scope_save = scope.to_string();
        let workspace_save = workspace.clone();
        let args_save = args.clone();
        let when_save = when_to_use.clone();
        basics = basics.child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .flex_wrap()
                .child(white_icon_btn(
                    "workflow-meta-save",
                    &icons::CHECK,
                    &loc(s, "保存元数据", "Save metadata"),
                    true,
                    move |s: &mut AppState, _tx: &mut Tx| {
                        let next_name = s.m3.wf_meta_name.text.trim().to_string();
                        let next_desc = s.m3.wf_meta_desc.text.trim().to_string();
                        if next_name.is_empty() {
                            s.m3.data.insert(
                                "wfUiError".to_string(),
                                json!(loc(s, "名称不能为空", "Name is required")),
                            );
                            return;
                        }
                        if next_desc.is_empty() {
                            s.m3.data.insert(
                                "wfUiError".to_string(),
                                json!(loc(s, "说明不能为空", "Description is required")),
                            );
                            return;
                        }
                        let mut params = workflow_params(
                            "updateMeta",
                            &id_save,
                            &next_name,
                            &scope_save,
                            &workspace_save,
                        );
                        if let Some(payload) = params
                            .as_object_mut()
                            .and_then(|obj| obj.get_mut("payload"))
                            .and_then(Value::as_object_mut)
                        {
                            payload.insert("name".to_string(), json!(next_name));
                            payload.insert("description".to_string(), json!(next_desc));
                            payload.insert("oldName".to_string(), json!(name_save));
                            let mut meta_map = serde_json::Map::new();
                            meta_map.insert("description".to_string(), json!(next_desc));
                            if !when_save.trim().is_empty() {
                                meta_map.insert("whenToUse".to_string(), json!(when_save.clone()));
                            }
                            if let Some(args_meta) = meta_args_json(&args_save) {
                                meta_map.insert("args".to_string(), args_meta);
                            }
                            payload.insert("meta".to_string(), Value::Object(meta_map));
                        }
                        s.m3.data.remove("wfUiError");
                        s.m3.wf_meta_editing = false;
                        s.m3_rpc("automations.workflow", params);
                        s.m3_rpc(
                            "automations.workflow",
                            workflow_params(
                                "get",
                                &id_save,
                                &next_name,
                                &scope_save,
                                &workspace_save,
                            ),
                        );
                        s.m3.data.insert(
                            "autoUiNotice".to_string(),
                            json!(loc(s, "已保存元数据", "Metadata saved")),
                        );
                    },
                    t,
                ))
                .child(small_btn(
                    "workflow-meta-cancel",
                    &loc(s, "放弃更改", "Discard changes"),
                    true,
                    false,
                    |s: &mut AppState, _tx: &mut Tx| {
                        s.m3.wf_meta_editing = false;
                        s.m3.data.remove("wfUiError");
                    },
                    t,
                )),
        );
    } else {
        basics = basics.child(field_box(
            "workflow-detail-description",
            &loc(s, "说明", "Description"),
            "",
            text(if description.is_empty() {
                loc(s, "暂无说明", "No description").to_string()
            } else {
                description.clone()
            })
            .font(ty.sm)
            .color(t.foreground)
            .wrap(),
            t,
        ));
        if !when_to_use.is_empty() {
            basics = basics.child(field_box(
                "workflow-detail-when-to-use",
                &loc(s, "使用时机", "When to use"),
                "",
                text(when_to_use)
                    .font(ty.sm)
                    .color(t.foreground_subtle)
                    .wrap(),
                t,
            ));
        }
        if !path.is_empty() {
            basics = basics.child(
                row()
                    .w_full()
                    .items_center()
                    .gap(6.0)
                    .flex_wrap()
                    .child(
                        text(path.clone())
                            .font(ty.mono_sm)
                            .color(t.foreground_subtle)
                            .truncate(),
                    )
                    .child(small_btn(
                        "workflow-detail-copy-path",
                        &loc(s, "复制路径", "Copy path"),
                        true,
                        false,
                        move |s: &mut AppState, tx: &mut Tx| {
                            tx.copy(path.clone());
                            s.m3.data.insert(
                                "autoUiNotice".to_string(),
                                json!(loc(s, "已复制路径", "Path copied")),
                            );
                        },
                        t,
                    )),
            );
        }
        let name_edit = name.clone();
        let desc_edit = description.clone();
        basics = basics.child(small_btn(
            "workflow-detail-meta-edit",
            &loc(s, "编辑元数据", "Edit metadata"),
            true,
            false,
            move |s: &mut AppState, _tx: &mut Tx| {
                s.m3.wf_meta_name.replace_text(name_edit.clone());
                s.m3.wf_meta_desc.replace_text(desc_edit.clone());
                s.m3.wf_meta_editing = true;
                s.m3.data.remove("wfUiError");
            },
            t,
        ));
    }
    if let Some(error) =
        s.m3.data
            .get("wfUiError")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
    {
        basics = basics.child(error_box(error, t).key("workflow-meta-error"));
    }
    root = root.child(basics);

    // Args table.
    let mut args_card = col()
        .key("workflow-detail-args")
        .w_full()
        .gap(8.0)
        .padding(14.0)
        .radius(12.0)
        .fill(t.background)
        .border(1.0, t.border)
        .child(
            text(loc(s, "参数", "Arguments"))
                .font(ty.sm_medium)
                .color(t.foreground),
        );
    if args.is_empty() {
        args_card = args_card.child(
            text(loc(
                s,
                "此工作流没有参数。",
                "This workflow has no arguments.",
            ))
            .font(ty.sm)
            .color(t.foreground_subtle),
        );
    } else {
        let mut table = col()
            .key("workflow-detail-args-table")
            .w_full()
            .radius(8.0)
            .border(1.0, t.border)
            .clip_rounded(8.0)
            .child(
                row()
                    .key("workflow-detail-args-header")
                    .w_full()
                    .px(10.0)
                    .py(6.0)
                    .gap(8.0)
                    .items_center()
                    .fill(t.surface)
                    .child(
                        text(loc(s, "名称", "Name"))
                            .font(ty.xs_medium)
                            .color(t.foreground_subtle)
                            .w(110.0),
                    )
                    .child(
                        text(loc(s, "类型", "Type"))
                            .font(ty.xs_medium)
                            .color(t.foreground_subtle)
                            .w(70.0),
                    )
                    .child(
                        text(loc(s, "必填", "Required"))
                            .font(ty.xs_medium)
                            .color(t.foreground_subtle)
                            .w(52.0),
                    )
                    .child(
                        text(loc(s, "默认值", "Default"))
                            .font(ty.xs_medium)
                            .color(t.foreground_subtle)
                            .w(100.0),
                    )
                    .child(
                        text(loc(s, "说明", "Description"))
                            .font(ty.xs_medium)
                            .color(t.foreground_subtle)
                            .grow(1.0),
                    ),
            );
        for (arg_name, decl) in &args {
            let arg_type = arg_decl_type(decl);
            let required = vbool(decl, "required", false);
            let default_text = arg_default_value(decl)
                .map(|_| arg_default_text(decl))
                .unwrap_or_default();
            let desc = vstr(decl, "description").trim().to_string();
            table = table.child(
                row()
                    .key(format!("workflow-detail-arg-{}", arg_name))
                    .w_full()
                    .px(10.0)
                    .py(6.0)
                    .gap(8.0)
                    .items_center()
                    .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
                    .child(
                        text(arg_name.clone())
                            .font(ty.mono_sm)
                            .color(t.foreground)
                            .w(110.0)
                            .truncate(),
                    )
                    .child(
                        text(arg_type)
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .w(70.0),
                    )
                    .child(
                        text(if required {
                            loc(s, "是", "Yes")
                        } else {
                            loc(s, "否", "No")
                        })
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .w(52.0),
                    )
                    .child(
                        text(default_text)
                            .font(ty.mono_sm)
                            .color(t.foreground_subtle)
                            .w(100.0)
                            .truncate(),
                    )
                    .child(
                        text(desc)
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .grow(1.0)
                            .wrap(),
                    ),
            );
        }
        args_card = args_card.child(table);
    }
    root = root.child(args_card);

    // Read-only script.
    let script_name = if name.is_empty() {
        format!("{selected_id}.dwf.ts")
    } else {
        format!("{name}.dwf.ts")
    };
    let script_for_copy = script.clone();
    let mut script_card = col()
        .key("workflow-detail-script")
        .w_full()
        .gap(8.0)
        .padding(14.0)
        .radius(12.0)
        .fill(t.background)
        .border(1.0, t.border)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .flex_wrap()
                .child(
                    text(loc(s, "脚本", "Script"))
                        .font(ty.sm_medium)
                        .color(t.foreground)
                        .grow(1.0),
                )
                .child(
                    text(loc(
                        s,
                        "脚本只读。要改脚本，在对话里让 ZCode 修订后另存一版。",
                        "The script is read-only. To change it, revise it with ZCode in chat and save a new version.",
                    ))
                    .font(ty.xs)
                    .color(t.foreground_subtle)
                    .wrap(),
                ),
        );
    let mut script_box = col()
        .key("workflow-detail-script-box")
        .w_full()
        .radius(8.0)
        .border(1.0, t.border)
        .fill(t.surface)
        .clip_rounded(8.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .px(10.0)
                .py(6.0)
                .fill(t.background)
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
                .child(
                    text(format!("{script_name} · TypeScript"))
                        .font(ty.mono_sm)
                        .color(t.foreground_subtle)
                        .grow(1.0)
                        .truncate(),
                )
                .child(small_btn(
                    "workflow-detail-script-copy",
                    &loc(s, "复制脚本", "Copy script"),
                    !script.is_empty(),
                    false,
                    move |_s: &mut AppState, tx: &mut Tx| {
                        tx.copy(script_for_copy.clone());
                    },
                    t,
                )),
        );
    if script.trim().is_empty() {
        script_box = script_box.child(
            text(loc(s, "暂无脚本内容。", "No script content."))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .padding(10.0),
        );
    } else {
        script_box = script_box.child(
            col().w_full().padding(10.0).child(
                text(script.clone())
                    .font(ty.mono_sm)
                    .color(t.foreground)
                    .w_full()
                    .min_w(0.0)
                    .wrap(),
            ),
        );
    }
    script_card = script_card.child(script_box);
    root = root.child(script_card);

    // Run history.
    let runs = workflow_runs_vec(s.m3_get("workflowRuns"));
    let runs_loading = s.m3_is_loading("workflowRuns") || s.m3_is_loading("automations.workflow");
    let runs_error = s
        .m3_error("workflowRuns")
        .map(str::to_string)
        .or_else(|| s.m3_error("automations.workflow").map(str::to_string));
    let mut history_card = col()
        .key("workflow-detail-history")
        .w_full()
        .gap(8.0)
        .padding(14.0)
        .radius(12.0)
        .fill(t.background)
        .border(1.0, t.border)
        .child(
            text(loc(s, "运行历史", "Run history"))
                .font(ty.sm_medium)
                .color(t.foreground),
        );
    if let Some(error) = runs_error {
        history_card = history_card.child(error_box(&error, t).key("workflow-runs-error"));
    }
    if runs.is_empty() && runs_loading {
        history_card = history_card.child(
            loading_box(&loc(s, "加载中...", "Loading..."), t, k).key("workflow-runs-loading"),
        );
    } else if runs.is_empty() {
        history_card = history_card.child(
            text(loc(s, "还没有运行记录。", "No runs yet."))
                .font(ty.sm)
                .color(t.foreground_subtle),
        );
    } else {
        let mut list = col()
            .key("workflow-runs-list")
            .w_full()
            .radius(8.0)
            .border(1.0, t.border)
            .clip_rounded(8.0);
        for (index, run) in runs.iter().enumerate() {
            let run_id = {
                let raw = vstr(run, "runId").trim();
                if raw.is_empty() {
                    vstr(run, "id").trim().to_string()
                } else {
                    raw.to_string()
                }
            };
            let status_raw = vstr(run, "status").trim().to_lowercase();
            let status = match status_raw.as_str() {
                "pending" | "running" => "running",
                "completed" => "completed",
                "errored" | "failed" => "errored",
                _ => "stopped",
            };
            let status_label = match status {
                "running" => loc(s, "运行中", "Running"),
                "completed" => loc(s, "已完成", "Completed"),
                "errored" => loc(s, "出错", "Errored"),
                _ => loc(s, "已停止", "Stopped"),
            };
            let tone = match status {
                "completed" => BadgeTone::Success,
                "errored" => BadgeTone::Danger,
                "running" => BadgeTone::Warning,
                _ => BadgeTone::Neutral,
            };
            let created = vint(run, "createdAt")
                .or_else(|| vint(run, "startedAt"))
                .unwrap_or(0);
            let updated = vint(run, "updatedAt")
                .or_else(|| vint(run, "finishedAt"))
                .unwrap_or(created);
            let duration = format_duration_between(created, updated);
            let tokens = vint(run, "spentTokens")
                .or_else(|| vint(run, "tokens"))
                .unwrap_or(0);
            let mut row_el = row()
                .key(format!(
                    "workflow-run-row-{}-{}",
                    if run_id.is_empty() {
                        index.to_string()
                    } else {
                        run_id.clone()
                    },
                    index
                ))
                .w_full()
                .px(10.0)
                .py(8.0)
                .gap(8.0)
                .items_center()
                .flex_wrap()
                .hover(t.surface_hover)
                .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
                .child(badge(&status_label, tone, t))
                .child(
                    text(format_datetime(created))
                        .font(ty.sm)
                        .color(t.foreground)
                        .truncate(),
                )
                .child(
                    text(format!("{duration} · {tokens} tokens"))
                        .font(ty.xs)
                        .color(t.foreground_subtle),
                );
            let error_text = vstr(run, "error").trim().to_string();
            if !error_text.is_empty() {
                row_el = row_el.child(text(error_text).font(ty.xs).color(t.destructive).wrap());
            }
            list = list.child(row_el);
        }
        history_card = history_card.child(list);
    }
    history_card = history_card.child(
        text(loc(
            s,
            "运行记录来自本项目的工作流日志，重启后仍然保留。",
            "Run records come from this project's workflow journal and survive restarts.",
        ))
        .font(ty.xs)
        .color(t.foreground_subtle)
        .wrap(),
    );
    root = root.child(history_card);
    root
}

fn args_declarations_json(args: &[(String, Value)]) -> Value {
    let mut map = serde_json::Map::new();
    for (name, decl) in args {
        map.insert(name.clone(), decl.clone());
    }
    Value::Object(map)
}

fn meta_args_json(args: &[(String, Value)]) -> Option<Value> {
    if args.is_empty() {
        return None;
    }
    let mut map = serde_json::Map::new();
    for (name, decl) in args {
        let mut item = serde_json::Map::new();
        item.insert("type".to_string(), json!(arg_decl_type(decl)));
        let description = vstr(decl, "description").trim();
        if !description.is_empty() {
            item.insert("description".to_string(), json!(description));
        }
        if vbool(decl, "required", false) {
            item.insert("required".to_string(), json!(true));
        }
        if let Some(default) = arg_default_value(decl) {
            item.insert("default".to_string(), default);
        }
        map.insert(name.clone(), Value::Object(item));
    }
    Some(Value::Object(map))
}
