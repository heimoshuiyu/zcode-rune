//! 1:1 ZCode 4.2.1 Usage Stats panel (App usage + Coding Plan multi-source).

use std::collections::HashMap;

use rune::{Color, Cursor, El, Shape, Tx, col, el, row, text};
use rune_kit::{Kit, LineChart, Loader};
use serde_json::{Value, json};

use super::{is_zh, loc, pill_btn};
use crate::icons;
use crate::m3_state::SettingsSection;
use crate::state::{AppState, now_ms};
use crate::theme::ZCodeTokens;

// ── JSON helpers ────────────────────────────────────────────────────────────

fn field_str<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn field_bool(value: &Value, key: &str, fallback: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(fallback)
}

fn value_num(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_i64().map(|n| n as f64))
        .or_else(|| value.as_u64().map(|n| n as f64))
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

fn num_field(value: &Value, key: &str) -> Option<f64> {
    value.get(key).and_then(value_num)
}

fn num_or(value: &Value, key: &str, fallback: f64) -> f64 {
    num_field(value, key).unwrap_or(fallback)
}

fn field_u64(value: &Value, key: &str) -> u64 {
    num_or(value, key, 0.0).max(0.0) as u64
}

fn field_arr<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn field_any_str<'a>(value: &'a Value, keys: &[&str]) -> &'a str {
    for key in keys {
        let text = field_str(value, key);
        if !text.trim().is_empty() {
            return text;
        }
    }
    ""
}

fn field_time_ms(value: &Value, key: &str) -> Option<i64> {
    value
        .get(key)
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_u64().map(|n| n.min(i64::MAX as u64) as i64))
                .or_else(|| v.as_f64().map(|n| n as i64))
                .or_else(|| {
                    v.as_str().and_then(|text| {
                        let trimmed = text.trim();
                        trimmed
                            .parse::<i64>()
                            .ok()
                            .or_else(|| parse_date_days(trimmed).map(|days| days * 86_400_000))
                    })
                })
        })
        .filter(|ms| *ms > 0)
}

fn m3_error_any(s: &AppState, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| s.m3_error(key).map(str::to_string))
}

fn values_f32(value: &Value, key: &str) -> Vec<f32> {
    field_arr(value, key)
        .iter()
        .map(|item| value_num(item).unwrap_or(0.0).max(0.0) as f32)
        .collect()
}

fn chart_palette(t: &ZCodeTokens) -> [Color; 6] {
    [
        t.brand,
        t.icon_blue,
        t.icon_purple,
        t.warning,
        t.success,
        t.destructive,
    ]
}

// ── Formatting helpers ──────────────────────────────────────────────────────

fn trim_decimal(text: String) -> String {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

fn fmt_compact(value: f64, zh: bool) -> String {
    if !value.is_finite() {
        return "--".to_string();
    }
    let negative = value < 0.0;
    let v = value.abs();
    let body = if zh {
        if v >= 100_000_000.0 {
            format!("{} 亿", trim_decimal(format!("{:.1}", v / 100_000_000.0)))
        } else if v >= 10_000.0 {
            format!("{} 万", trim_decimal(format!("{:.1}", v / 10_000.0)))
        } else if v >= 100.0 || (v.fract()).abs() < 0.05 {
            format!("{:.0}", v)
        } else {
            trim_decimal(format!("{:.1}", v))
        }
    } else if v >= 1_000_000_000.0 {
        format!("{}B", trim_decimal(format!("{:.1}", v / 1_000_000_000.0)))
    } else if v >= 1_000_000.0 {
        format!("{}M", trim_decimal(format!("{:.1}", v / 1_000_000.0)))
    } else if v >= 1_000.0 {
        format!("{}K", trim_decimal(format!("{:.1}", v / 1_000.0)))
    } else if v >= 100.0 || (v.fract()).abs() < 0.05 {
        format!("{:.0}", v)
    } else {
        trim_decimal(format!("{:.1}", v))
    };
    if negative { format!("-{}", body) } else { body }
}

fn fmt_chart_value(value: f64, zh: bool) -> String {
    if !value.is_finite() {
        return "--".to_string();
    }
    if value.abs() >= 1_000.0 {
        fmt_compact(value, zh)
    } else if (value.fract()).abs() < 0.05 {
        format!("{:.0}", value)
    } else {
        format!("{:.1}", value)
    }
}

fn fmt_share_percent(share: f64) -> String {
    if !share.is_finite() || share <= 0.0 {
        return "0%".to_string();
    }
    let pct = share * 100.0;
    if pct >= 10.0 {
        format!("{:.0}%", pct)
    } else {
        format!("{:.1}%", pct)
    }
}

fn fmt_quota_percent(value: f64) -> String {
    if !value.is_finite() {
        return "--".to_string();
    }
    if value >= 10.0 {
        format!("{:.0}%", value)
    } else {
        format!("{:.1}%", value)
    }
}

fn fmt_duration_ms(s: &AppState, ms: f64) -> String {
    if !ms.is_finite() || ms <= 0.0 {
        return loc(s, "0 分钟", "0m");
    }
    let total_seconds = (ms / 1000.0).round() as u64;
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        if minutes > 0 {
            if is_zh(s) {
                format!("{} 小时 {} 分钟", hours, minutes)
            } else {
                format!("{}h {}m", hours, minutes)
            }
        } else if is_zh(s) {
            format!("{} 小时", hours)
        } else {
            format!("{}h", hours)
        }
    } else if minutes > 0 {
        if seconds > 0 && minutes < 10 {
            if is_zh(s) {
                format!("{} 分 {} 秒", minutes, seconds)
            } else {
                format!("{}m {}s", minutes, seconds)
            }
        } else if is_zh(s) {
            format!("{} 分钟", minutes)
        } else {
            format!("{}m", minutes)
        }
    } else if is_zh(s) {
        format!("{} 秒", seconds)
    } else {
        format!("{}s", seconds)
    }
}

fn fmt_countdown(s: &AppState, remaining_ms: i64) -> String {
    if remaining_ms <= 0 {
        return loc(s, "即将到期", "Expiring");
    }
    let secs = (remaining_ms + 999) / 1000;
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let minutes = (secs % 3600) / 60;
    let seconds = secs % 60;
    let zh = is_zh(s);
    if days >= 1 {
        if hours > 0 {
            if zh {
                format!("{} 天 {} 小时", days, hours)
            } else {
                format!("{}d {}h", days, hours)
            }
        } else if zh {
            format!("{} 天", days)
        } else {
            format!("{}d", days)
        }
    } else if hours >= 1 {
        if minutes > 0 {
            if zh {
                format!("{} 小时 {} 分", hours, minutes)
            } else {
                format!("{}h {}m", hours, minutes)
            }
        } else if zh {
            format!("{} 小时", hours)
        } else {
            format!("{}h", hours)
        }
    } else if minutes >= 1 {
        if zh {
            format!("{} 分 {} 秒", minutes, seconds)
        } else {
            format!("{}m {}s", minutes, seconds)
        }
    } else if zh {
        format!("{} 秒", seconds)
    } else {
        format!("{}s", seconds)
    }
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m as i64 - 3 } else { m as i64 + 9 };
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

fn parse_date_days(text: &str) -> Option<i64> {
    let mut parts = text.trim().split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

fn format_date_days(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{:04}-{:02}-{:02}", y, m, d)
}

fn weekday_from_days(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

fn month_short(m: u32, zh: bool) -> String {
    if zh {
        format!("{}月", m)
    } else {
        [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ]
        .get((m as usize).saturating_sub(1))
        .copied()
        .unwrap_or("")
        .to_string()
    }
}

fn fmt_day_short(date: &str, zh: bool) -> String {
    if let Some(days) = parse_date_days(date) {
        let (_, m, d) = civil_from_days(days);
        if zh {
            format!("{}月{}日", m, d)
        } else {
            format!("{} {}", month_short(m, false), d)
        }
    } else {
        date.to_string()
    }
}

fn fmt_day_axis_short(date: &str) -> String {
    if let Some(days) = parse_date_days(date) {
        let (_, m, d) = civil_from_days(days);
        format!("{:02}/{:02}", m, d)
    } else {
        date.to_string()
    }
}

fn fmt_day_full(date: &str, zh: bool) -> String {
    if let Some(days) = parse_date_days(date) {
        let (y, m, d) = civil_from_days(days);
        if zh {
            format!("{}年{}月{}日", y, m, d)
        } else {
            format!("{} {}, {}", month_short(m, false), d, y)
        }
    } else {
        date.to_string()
    }
}

fn fmt_ms_datetime(ms: i64, zh: bool) -> String {
    let total_min = ms.div_euclid(60_000);
    let days = total_min.div_euclid(1440);
    let mins = total_min.rem_euclid(1440);
    let (_, m, d) = civil_from_days(days);
    let h = mins / 60;
    let mi = mins % 60;
    if zh {
        format!("{:02}-{:02} {:02}:{:02}", m, d, h, mi)
    } else {
        format!("{} {} {:02}:{:02}", month_short(m, false), d, h, mi)
    }
}

fn fmt_chart_ms(ms: i64, granularity: &str, zh: bool) -> String {
    if granularity.starts_with("hour") {
        fmt_ms_datetime(ms, zh)
    } else {
        let days = ms.div_euclid(86_400_000);
        let (_, m, d) = civil_from_days(days);
        if zh {
            format!("{}月{}日", m, d)
        } else {
            format!("{} {}", month_short(m, false), d)
        }
    }
}

fn x_axis_label(value: &Value, granularity: &str, zh: bool) -> String {
    if let Some(text) = value.as_str() {
        let trimmed = text.trim();
        if granularity.starts_with("hour") || trimmed.contains('T') {
            if let Some((_, rest)) = trimmed.split_once('T') {
                let hm: String = rest.chars().take(5).collect();
                if hm.len() >= 4 {
                    return hm;
                }
            }
            if trimmed.contains(':') {
                let mut parts = trimmed.split(':');
                let h = parts.next().unwrap_or("0");
                let m = parts.next().unwrap_or("00");
                let h_num = h.parse::<u32>().unwrap_or(0);
                let m_str: String = m.chars().take(2).collect();
                return format!("{:02}:{}", h_num, m_str);
            }
        }
        if let Some(days) = parse_date_days(trimmed) {
            let (_, m, d) = civil_from_days(days);
            return if zh {
                format!("{}月{}日", m, d)
            } else {
                format!("{} {}", month_short(m, false), d)
            };
        }
        if let Ok(ms) = trimmed.parse::<i64>() {
            return fmt_chart_ms(ms, granularity, zh);
        }
        return trimmed.to_string();
    }
    if let Some(ms) = value_num(value) {
        return fmt_chart_ms(ms as i64, granularity, zh);
    }
    String::new()
}

fn show_x_label(index: usize, total: usize) -> bool {
    if total <= 14 {
        return true;
    }
    let step = if total > 45 { 7 } else { 5 };
    index == 0 || index + 1 == total || index % step == 0
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    if text.len() >= prefix.len()
        && text.is_char_boundary(prefix.len())
        && text[..prefix.len()].eq_ignore_ascii_case(prefix)
    {
        Some(text[prefix.len()..].trim_start())
    } else {
        None
    }
}

fn strip_suffix_ci<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    if text.len() >= suffix.len() {
        let start = text.len() - suffix.len();
        if text.is_char_boundary(start) && text[start..].eq_ignore_ascii_case(suffix) {
            return Some(text[..start].trim_end());
        }
    }
    None
}

// ── Shared UI pieces ────────────────────────────────────────────────────────

fn active_range(s: &AppState) -> String {
    match s.m3.usage_range.as_str() {
        "30d" => "30d".to_string(),
        _ => "7d".to_string(),
    }
}

fn send_app_usage(s: &mut AppState, range: &str) {
    s.m3_rpc("usage.get", json!({"range": range}));
}

fn send_coding_plan(s: &mut AppState, range: &str, provider_id: &str) {
    let mut params = json!({"range": range});
    if !provider_id.trim().is_empty() {
        params["preferredProviderId"] = Value::String(provider_id.to_string());
    }
    s.m3_rpc("usage.codingPlan", params);
}

fn send_reset(s: &mut AppState, action: &str, provider_id: &str) {
    let mut params = json!({"action": action});
    if !provider_id.trim().is_empty() {
        params["preferredProviderId"] = Value::String(provider_id.to_string());
    }
    s.m3_rpc("usage.reset", params);
}

fn top_tab_pill(
    key: &str,
    label: &str,
    active: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    row()
        .key(key.to_string())
        .h(28.0)
        .px(12.0)
        .gap(4.0)
        .items_center()
        .justify_center()
        .radius(14.0)
        .fill(if active { t.selected } else { t.surface })
        .border(1.0, if active { t.border_hover } else { t.border })
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.to_string())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            on_press(s, tx);
            tx.instant();
        })
        .child(text(label.to_string()).font(ty.sm_medium).color(if active {
            t.foreground
        } else {
            t.foreground_subtle
        }))
}

fn segmented_pill(
    key: &str,
    label: &str,
    active: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    row()
        .key(key.to_string())
        .h(24.0)
        .px(9.0)
        .items_center()
        .justify_center()
        .radius(12.0)
        .fill(if active {
            t.background
        } else {
            Color::TRANSPARENT
        })
        .hover(if active { t.background } else { t.hover })
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.to_string())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            on_press(s, tx);
            tx.instant();
        })
        .child(text(label.to_string()).font(ty.sm_medium).color(if active {
            t.foreground
        } else {
            t.foreground_subtle
        }))
}

fn segmented_group(key: &str, pills: Vec<El>, t: &ZCodeTokens) -> El {
    let mut group = row()
        .key(key.to_string())
        .h(30.0)
        .items_center()
        .gap(2.0)
        .px(3.0)
        .radius(15.0)
        .fill(t.surface_hover)
        .border(1.0, t.border);
    for pill in pills {
        group = group.child(pill);
    }
    group
}

fn kpi_strip(prefix: &str, items: &[(String, String)], t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let mut strip = row()
        .key(format!("{}-strip", prefix))
        .w_full()
        .items_center()
        .radius(12.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .clip_rounded(12.0);
    for (idx, (label, value)) in items.iter().enumerate() {
        if idx > 0 {
            strip = strip.child(
                el().key(format!("{}-divider-{}", prefix, idx))
                    .w(1.0)
                    .h(36.0)
                    .fill(t.border),
            );
        }
        strip = strip.child(
            col()
                .key(format!("{}-cell-{}", prefix, idx))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_center()
                .justify_center()
                .gap(2.0)
                .px(10.0)
                .py(10.0)
                .child(
                    text(value.to_string())
                        .key(format!("{}-value-{}", prefix, idx))
                        .font(ty.lg)
                        .color(t.foreground)
                        .align(rune::Align::Center)
                        .truncate()
                        .w_full(),
                )
                .child(
                    text(label.to_string())
                        .key(format!("{}-label-{}", prefix, idx))
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .align(rune::Align::Center)
                        .truncate()
                        .w_full(),
                ),
        );
    }
    strip
}

fn usage_empty_inner(_s: &AppState, key: &str, title: &str, desc: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    col()
        .key(key.to_string())
        .w_full()
        .items_center()
        .py(26.0)
        .px(16.0)
        .gap(4.0)
        .child(
            text(title.to_string())
                .key(format!("{}-title", key))
                .font(ty.base_medium)
                .color(t.foreground),
        )
        .child(
            text(desc.to_string())
                .key(format!("{}-desc", key))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .max_w(420.0)
                .wrap(),
        )
}

fn usage_empty_card(
    s: &AppState,
    _tokens: &ZCodeTokens,
    key: &str,
    title: &str,
    desc: &str,
    t: &ZCodeTokens,
) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .radius(12.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .border_dash(4.0, 4.0)
        .child(usage_empty_inner(
            s,
            &format!("{}-body", key),
            title,
            desc,
            t,
        ))
}

fn usage_loading_card(
    _s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    key: &str,
    title: &str,
    desc: &str,
) -> El {
    let ty = t.typography();
    col()
        .key(key.to_string())
        .w_full()
        .items_center()
        .justify_center()
        .py(34.0)
        .px(16.0)
        .gap(8.0)
        .radius(12.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .border_dash(4.0, 4.0)
        .child(
            Loader::new()
                .size(20.0)
                .color(t.foreground_subtle)
                .period(1.0)
                .essential(true)
                .build(k),
        )
        .child(
            text(title.to_string())
                .key(format!("{}-title", key))
                .font(ty.base_medium)
                .color(t.foreground),
        )
        .child(
            text(desc.to_string())
                .key(format!("{}-desc", key))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .max_w(420.0)
                .wrap(),
        )
}

fn is_credential_error(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    lower.contains("token expired")
        || lower.contains("expired token")
        || lower.contains("incorrect token")
        || lower.contains("invalid api key")
        || lower.contains("api key invalid")
        || lower.contains("unauthorized")
        || lower.contains("forbidden")
        || lower.contains("401")
        || lower.contains("403")
        || raw.contains("认证")
        || raw.contains("鉴权")
        || raw.contains("授权")
        || raw.contains("密钥")
        || raw.contains("无效")
        || raw.contains("过期")
}

fn is_team_business_error(raw: &str) -> bool {
    raw.contains("企业主账号")
        || raw.contains("团队套餐")
        || raw.contains("无法创建API Key")
        || raw.contains("授权记录")
}

fn usage_error_notice(
    s: &AppState,
    t: &ZCodeTokens,
    key: &str,
    raw_error: &str,
    retry: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let ty = t.typography();
    let raw = raw_error.trim();
    let team_business = is_team_business_error(raw);
    let credential = !team_business && is_credential_error(raw);
    let message = if team_business {
        raw.to_string()
    } else if credential {
        loc(
            s,
            "无法读取用量统计。请重新连接编程套餐账号，或确认该账号已开通编程套餐。",
            "Unable to load usage stats. Reconnect the Coding Plan account or confirm that the account has an active plan.",
        )
    } else {
        loc(
            s,
            "无法读取用量统计。请稍后重试，或检查网络和供应商配置。",
            "Unable to load usage stats. Try again later or check the network and provider configuration.",
        )
    };
    let (fill, border, ink) = if team_business || credential {
        (t.warning_surface, t.warning, t.foreground)
    } else {
        (
            t.destructive_surface,
            t.destructive,
            t.destructive_surface_foreground,
        )
    };
    let retry_key = format!("{}-retry", key);
    let mut banner = row()
        .key(format!("{}-banner", key))
        .w_full()
        .items_center()
        .gap(8.0)
        .px(12.0)
        .py(10.0)
        .radius(10.0)
        .fill(fill)
        .border(1.0, border)
        .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, border).key(format!("{}-icon", key)))
        .child(
            text(message)
                .key(format!("{}-message", key))
                .font(ty.sm)
                .color(ink)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap(),
        )
        .child(pill_btn(
            &retry_key,
            &loc(s, "重试", "Retry"),
            false,
            false,
            false,
            move |s, tx| {
                tx.instant();
                retry(s, tx);
            },
            t,
        ));
    if credential {
        banner = banner.child(pill_btn(
            &format!("{}-check-account", key),
            &loc(s, "检查账号", "Check account"),
            false,
            false,
            false,
            |s, tx| {
                s.open_settings_section(SettingsSection::ModelProvider);
                tx.instant();
            },
            t,
        ));
    }
    banner
}

// ── Header / tabs ───────────────────────────────────────────────────────────

fn usage_sources(s: &AppState) -> Vec<Value> {
    let mut sources: Vec<Value> = s
        .m3_get("usage")
        .map(|root| field_arr(root, "sources").to_vec())
        .unwrap_or_default();
    sources.sort_by_key(|source| {
        if field_str(source, "kind") == "team" {
            1
        } else {
            0
        }
    });
    sources
}

fn resolve_active_tab(raw: &str, sources: &[Value]) -> String {
    if raw == "app" || raw.is_empty() {
        return "app".to_string();
    }
    if raw == "codingPlan" {
        if let Some(source) = sources.first() {
            let id = field_str(source, "id");
            if !id.is_empty() {
                return format!("codingPlan:{}", id);
            }
        }
        return "app".to_string();
    }
    if let Some(id) = raw.strip_prefix("codingPlan:") {
        if !id.is_empty() && sources.iter().any(|source| field_str(source, "id") == id) {
            return format!("codingPlan:{}", id);
        }
        if let Some(source) = sources.first() {
            let first_id = field_str(source, "id");
            if !first_id.is_empty() {
                return format!("codingPlan:{}", first_id);
            }
        }
    }
    "app".to_string()
}

fn source_tab_label(s: &AppState, source: &Value, personal_count: usize) -> String {
    let kind = field_str(source, "kind");
    let raw_label = {
        let label = field_str(source, "label");
        if label.trim().is_empty() {
            field_str(source, "name")
        } else {
            label
        }
    };
    let original = if raw_label.trim().is_empty() {
        loc(s, "编程套餐", "Coding Plan")
    } else {
        raw_label.trim().to_string()
    };
    if kind == "team" {
        strip_prefix_ci(&original, "BigModel - ")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(original.as_str())
            .to_string()
    } else if personal_count > 1 {
        strip_suffix_ci(&original, " - Coding Plan")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(original.as_str())
            .to_string()
    } else {
        loc(s, "个人套餐", "Individual Plan")
    }
}

fn usage_header_row(s: &AppState, t: &ZCodeTokens, sources: &[Value], active_tab: &str) -> El {
    let ty = t.typography();
    let personal_count = sources
        .iter()
        .filter(|source| field_str(source, "kind") != "team")
        .count();
    let mut tabs = row().key("usage-tabs").items_center().gap(6.0).flex_wrap();
    let app_label = loc(s, "应用用量", "App usage");
    tabs = tabs.child(top_tab_pill(
        "usage-tab-app",
        &app_label,
        active_tab == "app",
        |s, tx| {
            s.m3.usage_tab = "app".to_string();
            s.m3.usage_reset_confirm = false;
            let range = active_range(s);
            send_app_usage(s, &range);
            tx.instant();
        },
        t,
    ));
    for (index, source) in sources.iter().enumerate() {
        let id = field_str(source, "id").to_string();
        if id.is_empty() {
            continue;
        }
        let tab_id = format!("codingPlan:{}", id);
        let label = source_tab_label(s, source, personal_count);
        let active = active_tab == tab_id.as_str();
        let tab_key = format!("usage-tab-source-{}", index);
        let click_id = tab_id.clone();
        tabs = tabs.child(top_tab_pill(
            &tab_key,
            &label,
            active,
            move |s, tx| {
                s.m3.usage_tab = click_id.clone();
                s.m3.usage_reset_confirm = false;
                let range = active_range(s);
                let provider_id = click_id
                    .strip_prefix("codingPlan:")
                    .unwrap_or("")
                    .to_string();
                send_coding_plan(s, &range, &provider_id);
                send_reset(s, "status", &provider_id);
                tx.instant();
            },
            t,
        ));
    }
    row()
        .key("usage-header")
        .w_full()
        .items_center()
        .gap(14.0)
        .flex_wrap()
        .child(
            text(loc(s, "使用统计", "Usage stats"))
                .key("usage-title")
                .font(ty.xl)
                .color(t.foreground),
        )
        .child(tabs)
}

pub fn view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let sources = usage_sources(s);
    let active_tab = resolve_active_tab(&s.m3.usage_tab, &sources);
    let mut root = col().key("m3-section-usage").w_full().gap(16.0);
    root = root.child(usage_header_row(s, t, &sources, &active_tab));
    if active_tab == "app" {
        let usage = s.m3_get("usage");
        if usage.is_some_and(|value| !field_bool(value, "available", true)) {
            root = root.child(
                col()
                    .key("usage-host-only")
                    .w_full()
                    .child(super::host_only_box(s, "使用统计", "Usage stats", t)),
            );
        } else {
            root = root.child(app_usage_panel(s, t, k, usage));
        }
    } else {
        let provider_id = active_tab.strip_prefix("codingPlan:").unwrap_or("");
        root = root.child(coding_plan_panel(s, t, k, provider_id));
    }
    root
}

// ── App Usage panel ─────────────────────────────────────────────────────────

#[derive(Default)]
struct AppSummary {
    total_tokens: Option<f64>,
    peak_tokens: Option<f64>,
    longest_session_ms: Option<f64>,
    current_streak: Option<f64>,
    longest_streak: Option<f64>,
}

fn read_app_summary(app: Option<&Value>) -> AppSummary {
    let Some(app) = app else {
        return AppSummary::default();
    };
    let summary = app.get("summary");
    let source = summary.unwrap_or(app);
    let total_tokens = num_field(source, "totalTokens").or_else(|| {
        let input = num_field(app, "totalInputTokens");
        let output = num_field(app, "totalOutputTokens");
        if input.is_some() || output.is_some() {
            Some(input.unwrap_or(0.0) + output.unwrap_or(0.0))
        } else {
            None
        }
    });
    let peak_tokens = num_field(source, "peakDayTokens").or_else(|| {
        let daily = field_arr(app, "daily");
        if daily.is_empty() {
            None
        } else {
            daily
                .iter()
                .filter_map(|day| num_field(day, "tokens"))
                .reduce(f64::max)
        }
    });
    AppSummary {
        total_tokens,
        peak_tokens,
        longest_session_ms: num_field(source, "longestSessionMs"),
        current_streak: num_field(source, "currentStreakDays"),
        longest_streak: num_field(source, "longestStreakDays"),
    }
}

fn app_kpi_strip(s: &AppState, t: &ZCodeTokens, summary: &AppSummary) -> El {
    let zh = is_zh(s);
    let dash = "--".to_string();
    let items = vec![
        (
            loc(s, "累计 Token 数", "Total tokens"),
            summary
                .total_tokens
                .map(|v| fmt_compact(v, zh))
                .unwrap_or_else(|| dash.clone()),
        ),
        (
            loc(s, "峰值 Token 数", "Peak tokens"),
            summary
                .peak_tokens
                .map(|v| fmt_compact(v, zh))
                .unwrap_or_else(|| dash.clone()),
        ),
        (
            loc(s, "最长聊天时长", "Longest session"),
            summary
                .longest_session_ms
                .map(|v| fmt_duration_ms(s, v))
                .unwrap_or_else(|| dash.clone()),
        ),
        (
            loc(s, "当前连续天数", "Current streak"),
            summary
                .current_streak
                .map(|v| format!("{} {}", fmt_compact(v, zh), loc(s, "天", "d")))
                .unwrap_or_else(|| dash.clone()),
        ),
        (
            loc(s, "最长连续天数", "Longest streak"),
            summary
                .longest_streak
                .map(|v| format!("{} {}", fmt_compact(v, zh), loc(s, "天", "d")))
                .unwrap_or_else(|| dash.clone()),
        ),
    ];
    kpi_strip("usage-app-kpi", &items, t)
}

fn range_tabs(
    s: &AppState,
    t: &ZCodeTokens,
    key_prefix: &str,
    coding_plan: bool,
    provider_id: &str,
) -> El {
    let current = active_range(s);
    let label_7 = if coding_plan {
        loc(s, "近 7 日", "7 days")
    } else {
        loc(s, "近 7 日", "Last 7 days")
    };
    let label_30 = if coding_plan {
        loc(s, "近 30 日", "30 days")
    } else {
        loc(s, "近 30 日", "Last 30 days")
    };
    let provider_7 = provider_id.to_string();
    let provider_30 = provider_id.to_string();
    let pill_7 = segmented_pill(
        &format!("{}-7d", key_prefix),
        &label_7,
        current == "7d",
        move |s, tx| {
            s.m3.usage_range = "7d".to_string();
            s.m3.usage_reset_confirm = false;
            if coding_plan {
                send_coding_plan(s, "7d", &provider_7);
            } else {
                send_app_usage(s, "7d");
            }
            tx.instant();
        },
        t,
    );
    let pill_30 = segmented_pill(
        &format!("{}-30d", key_prefix),
        &label_30,
        current == "30d",
        move |s, tx| {
            s.m3.usage_range = "30d".to_string();
            s.m3.usage_reset_confirm = false;
            if coding_plan {
                send_coding_plan(s, "30d", &provider_30);
            } else {
                send_app_usage(s, "30d");
            }
            tx.instant();
        },
        t,
    );
    segmented_group(&format!("{}-group", key_prefix), vec![pill_7, pill_30], t)
}

fn app_usage_panel(s: &AppState, t: &ZCodeTokens, k: &Kit, usage: Option<&Value>) -> El {
    let ty = t.typography();
    let app = usage.and_then(|root| root.get("app"));
    let summary = read_app_summary(app);
    let loading = s.m3_is_loading("usage") || s.m3_is_loading("usage.get");
    let err = m3_error_any(s, &["usage", "usage.get"]);
    let mut panel = col().key("usage-app-panel").w_full().gap(16.0);
    panel = panel.child(app_kpi_strip(s, t, &summary));

    let loaded = usage.is_some();
    if loaded {
        if let Some(heatmap) = app.and_then(|value| value.get("heatmap")) {
            if !field_arr(heatmap, "weeks").is_empty() {
                if let Some(card) = heatmap_card(s, t, "usage-heatmap", Some(heatmap), false) {
                    panel = panel.child(card);
                }
            }
        }
    }

    let mut range_row = row()
        .key("usage-app-range-row")
        .w_full()
        .items_center()
        .justify_between()
        .gap(12.0)
        .flex_wrap()
        .child(
            text(loc(s, "时间范围", "Time range"))
                .key("usage-app-range-title")
                .font(ty.base_medium)
                .color(t.foreground),
        )
        .child(range_tabs(s, t, "usage-app-range", false, ""));
    if loading && usage.is_some() {
        range_row = range_row.child(
            Loader::new()
                .size(14.0)
                .color(t.foreground_subtle)
                .period(1.0)
                .essential(true)
                .build(k)
                .key("usage-app-refreshing"),
        );
    }
    panel = panel.child(range_row);

    if let Some(err_msg) = err.clone() {
        panel = panel.child(usage_error_notice(
            s,
            t,
            "usage-app-error",
            &err_msg,
            |s, tx| {
                tx.instant();
                let range = active_range(s);
                send_app_usage(s, &range);
            },
        ));
    }

    if loading && usage.is_none() {
        panel = panel.child(usage_loading_card(
            s,
            t,
            k,
            "usage-app-loading",
            &loc(s, "正在统计中", "Computing usage"),
            &loc(
                s,
                "正在读取本地应用会话历史，可能需要一点时间。",
                "Reading local app session history, so it can take a moment.",
            ),
        ));
        return panel;
    }
    let Some(app) = app else {
        panel = panel.child(usage_empty_card(
            s,
            t,
            "usage-app-empty",
            &loc(s, "还没有可展示的数据", "No usage data yet"),
            &loc(
                s,
                "当前区间暂无可展示的用量数据。",
                "The selected range has no usage data yet.",
            ),
            t,
        ));
        return panel;
    };
    panel = panel.child(app_trend_card(s, t, k, app));
    panel = panel.child(app_donut_card(s, t, app));
    panel = panel.child(app_footer_row(s, t, k, app, loading));
    panel
}

fn app_footer_row(s: &AppState, t: &ZCodeTokens, k: &Kit, app: &Value, loading: bool) -> El {
    let ty = t.typography();
    let mut footer = row()
        .key("usage-app-footer")
        .w_full()
        .items_center()
        .justify_end()
        .gap(10.0)
        .flex_wrap();
    if let Some(ms) = field_time_ms(app, "generatedAt") {
        let zh = is_zh(s);
        let time = fmt_ms_datetime(ms, zh);
        let label = if zh {
            format!("最近刷新时间：{}", time)
        } else {
            format!("Last refreshed: {}", time)
        };
        footer = footer.child(
            text(label)
                .key("usage-last-refreshed")
                .font(ty.xs)
                .color(t.foreground_subtle),
        );
    }
    if loading {
        footer = footer.child(
            Loader::new()
                .size(14.0)
                .color(t.foreground_subtle)
                .period(1.0)
                .essential(true)
                .build(k)
                .key("usage-footer-loading"),
        );
    }
    footer = footer.child(pill_btn(
        "usage-refresh",
        &loc(s, "刷新", "Refresh"),
        false,
        false,
        false,
        |s, tx| {
            tx.instant();
            let range = active_range(s);
            send_app_usage(s, &range);
        },
        t,
    ));
    footer
}

// ── Heatmap ─────────────────────────────────────────────────────────────────

#[derive(Clone, Default)]
struct HeatCell {
    date: String,
    level: u8,
    tokens: f64,
    turns: f64,
    tools: f64,
}

#[derive(Clone, Default)]
struct HeatWeek {
    days: Vec<HeatCell>,
}

fn normalized_heatmap_weeks(heatmap: Option<&Value>) -> Vec<HeatWeek> {
    let Some(heatmap) = heatmap else {
        return Vec::new();
    };
    let mut map: HashMap<i64, HeatCell> = HashMap::new();
    let mut max_day: Option<i64> = None;
    for week in field_arr(heatmap, "weeks") {
        for cell in field_arr(week, "days") {
            if cell.is_null() {
                continue;
            }
            let date = field_str(cell, "date");
            if let Some(day) = parse_date_days(date) {
                max_day = Some(max_day.map_or(day, |current| current.max(day)));
                let level = num_or(cell, "level", 0.0).clamp(0.0, 4.0).round() as u8;
                map.insert(
                    day,
                    HeatCell {
                        date: format_date_days(day),
                        level,
                        tokens: num_or(cell, "totalTokens", 0.0),
                        turns: num_or(cell, "turnCount", 0.0),
                        tools: num_or(cell, "toolCallCount", 0.0),
                    },
                );
            }
        }
    }
    if map.is_empty() {
        let mut fallback = Vec::new();
        for week in field_arr(heatmap, "weeks") {
            let days = field_arr(week, "days");
            let mut cells = Vec::with_capacity(7);
            for index in 0..7 {
                let cell = days.get(index).filter(|value| !value.is_null());
                if let Some(cell) = cell {
                    let level = num_or(cell, "level", 0.0).clamp(0.0, 4.0).round() as u8;
                    cells.push(HeatCell {
                        date: field_str(cell, "date").to_string(),
                        level,
                        tokens: num_or(cell, "totalTokens", 0.0),
                        turns: num_or(cell, "turnCount", 0.0),
                        tools: num_or(cell, "toolCallCount", 0.0),
                    });
                } else {
                    cells.push(HeatCell::default());
                }
            }
            fallback.push(HeatWeek { days: cells });
        }
        return fallback;
    }
    let max_day = max_day.unwrap_or(0);
    let end_week_start = max_day - weekday_from_days(max_day);
    let start = end_week_start - 51 * 7;
    let mut weeks = Vec::with_capacity(52);
    for week_index in 0..52i64 {
        let mut days = Vec::with_capacity(7);
        for day_index in 0..7i64 {
            let day = start + week_index * 7 + day_index;
            let mut cell = map.get(&day).cloned().unwrap_or_default();
            cell.date = format_date_days(day);
            days.push(cell);
        }
        weeks.push(HeatWeek { days });
    }
    weeks
}

fn heatmap_month_labels(weeks: &[HeatWeek], zh: bool) -> Vec<String> {
    let mut labels = vec![String::new(); weeks.len()];
    let mut last_month: Option<(i64, u32)> = None;
    let mut month_indices: Vec<usize> = Vec::new();
    for (week_index, week) in weeks.iter().enumerate() {
        let chosen = week
            .days
            .iter()
            .map(|cell| cell.date.as_str())
            .find(|date| date.ends_with("-01"))
            .or_else(|| {
                week.days
                    .iter()
                    .map(|cell| cell.date.as_str())
                    .find(|date| !date.is_empty())
            })
            .unwrap_or("");
        if let Some(days) = parse_date_days(chosen) {
            let (year, month, _) = civil_from_days(days);
            if last_month != Some((year, month)) {
                last_month = Some((year, month));
                labels[week_index] = month_short(month, zh);
                month_indices.push(week_index);
            }
        }
    }
    if month_indices.len() > 12 {
        let drop_count = month_indices.len() - 12;
        for index in month_indices.into_iter().take(drop_count) {
            labels[index].clear();
        }
    }
    labels
}

fn heat_tooltip(s: &AppState, cell: &HeatCell, mode: &str, tools_metric: bool) -> String {
    let zh = is_zh(s);
    let date = fmt_day_full(&cell.date, zh);
    let tokens = fmt_compact(cell.tokens, zh);
    let count = fmt_compact(if tools_metric { cell.tools } else { cell.turns }, zh);
    let unit = if tools_metric {
        loc(s, "次工具", "tools")
    } else {
        loc(s, "轮消息", "messages")
    };
    let prefix = match mode {
        "weekly" => {
            if zh {
                format!("{} 当周", date)
            } else {
                format!("{} week", date)
            }
        }
        "cumulative" => {
            if zh {
                format!("截至 {} 当周累计", date)
            } else {
                format!("Through {} week cumulative", date)
            }
        }
        _ => date,
    };
    format!("{} · {} tokens · {} {}", prefix, tokens, count, unit)
}

fn heatmap_color(level: u8, has_usage: bool, t: &ZCodeTokens) -> Color {
    if !has_usage && level == 0 {
        return t.surface_hover;
    }
    match level {
        1 => t.brand.alpha(0.22),
        2 => t.brand.alpha(0.42),
        3 => t.brand.alpha(0.68),
        4 => t.brand,
        _ => t.surface_hover,
    }
}

fn heatmap_card(
    s: &AppState,
    t: &ZCodeTokens,
    prefix: &str,
    heatmap: Option<&Value>,
    tools_metric: bool,
) -> Option<El> {
    let ty = t.typography();
    let zh = is_zh(s);
    let weeks = normalized_heatmap_weeks(heatmap);
    if weeks.is_empty() {
        return None;
    }
    let weeks: Vec<HeatWeek> = weeks.into_iter().take(52).collect();
    let mode = match s.m3.usage_heatmap_mode.as_str() {
        "weekly" => "weekly",
        "cumulative" => "cumulative",
        _ => "daily",
    };
    let mut head = row()
        .key(format!("{}-header", prefix))
        .w_full()
        .items_center()
        .gap(10.0)
        .flex_wrap()
        .child(
            text(loc(s, "Token 活动", "Token activity"))
                .key(format!("{}-title", prefix))
                .font(ty.base_medium)
                .color(t.foreground)
                .grow(1.0),
        );
    for (value, zh_label, en_label) in [
        ("daily", "每日", "Daily"),
        ("weekly", "每周", "Weekly"),
        ("cumulative", "累计", "Cumulative"),
    ] {
        let label = loc(s, zh_label, en_label);
        let selected = mode == value;
        head = head.child(segmented_pill(
            &format!("{}-mode-{}", prefix, value),
            &label,
            selected,
            move |s, tx| {
                s.m3.usage_heatmap_mode = value.to_string();
                tx.instant();
            },
            t,
        ));
    }
    let month_labels = heatmap_month_labels(&weeks, zh);
    let mut month_row = row()
        .key(format!("{}-months", prefix))
        .w_full()
        .items_center()
        .gap(2.0)
        .child(
            el().key(format!("{}-months-spacer", prefix))
                .w(26.0)
                .h(13.5),
        );
    let total_weeks = weeks.len().max(1) as f32;
    let mut month_overlay = col()
        .key(format!("{}-months-cells", prefix))
        .grow(1.0)
        .min_w(0.0)
        .h(13.5);
    for (week_index, label) in month_labels.iter().enumerate() {
        if label.is_empty() {
            continue;
        }
        // Month labels take their natural width (never clipped/truncated); the
        // label is anchored over its week column. The trailing labels pin to the
        // right edge so long labels such as 10月/11月/12月 cannot overflow.
        let label_row = if week_index + 2 >= weeks.len() {
            row().key(format!("{}-month-{}", prefix, week_index)).pin(
                None,
                Some(0.0),
                Some(0.0),
                None,
            )
        } else {
            row()
                .key(format!("{}-month-{}", prefix, week_index))
                .absolute_frac(week_index as f32 / total_weeks, 0.0)
        };
        month_overlay = month_overlay.child(
            label_row.child(
                text(label.clone())
                    .font(ty.xs_2)
                    .color(t.foreground_subtlest)
                    .nowrap(),
            ),
        );
    }
    month_row = month_row.child(month_overlay);

    let week_tokens: Vec<f64> = weeks
        .iter()
        .map(|week| week.days.iter().map(|cell| cell.tokens).sum())
        .collect();
    let week_counts: Vec<f64> = weeks
        .iter()
        .map(|week| {
            week.days
                .iter()
                .map(|cell| if tools_metric { cell.tools } else { cell.turns })
                .sum()
        })
        .collect();
    let week_dates: Vec<String> = weeks
        .iter()
        .map(|week| {
            week.days
                .iter()
                .rev()
                .find(|cell| !cell.date.is_empty())
                .map(|cell| cell.date.clone())
                .unwrap_or_default()
        })
        .collect();
    let mut values = vec![0.0f64; weeks.len()];
    let mut counts = vec![0.0f64; weeks.len()];
    if mode == "daily" {
        for (wi, _week) in weeks.iter().enumerate() {
            values[wi] = week_tokens[wi];
            counts[wi] = week_counts[wi];
        }
    } else if mode == "weekly" {
        values = week_tokens.clone();
        counts = week_counts.clone();
    } else {
        let mut running_tokens = 0.0;
        let mut running_counts = 0.0;
        for wi in 0..weeks.len() {
            running_tokens += week_tokens[wi];
            running_counts += week_counts[wi];
            values[wi] = running_tokens;
            counts[wi] = running_counts;
        }
    }
    let max_value = values.iter().copied().fold(0.0f64, f64::max);

    let mut weekday_col = col().key(format!("{}-weekdays", prefix)).w(26.0).gap(3.0);
    let weekday_labels = if zh {
        ["", "一", "", "三", "", "五", ""]
    } else {
        ["", "Mon", "", "Wed", "", "Fri", ""]
    };
    for (index, label) in weekday_labels.iter().enumerate() {
        weekday_col = weekday_col.child(
            row()
                .key(format!("{}-weekday-{}", prefix, index))
                .h(9.0)
                .items_center()
                .child(
                    text(label.to_string())
                        .font(ty.xs_2)
                        .color(t.foreground_subtlest),
                ),
        );
    }
    let mut grid = row()
        .key(format!("{}-grid", prefix))
        .grow(1.0)
        .min_w(0.0)
        .items_start()
        .gap(2.0);
    for (wi, week) in weeks.iter().enumerate() {
        let mut week_col = col()
            .key(format!("{}-week-{}", prefix, wi))
            .grow(1.0)
            .min_w(0.0)
            .gap(3.0);
        let level = if max_value <= 0.0 || values[wi] <= 0.0 {
            0
        } else {
            (((values[wi] / max_value) * 4.0).ceil() as u8).clamp(1, 4)
        };
        let filled_rows = if max_value <= 0.0 || values[wi] <= 0.0 {
            0
        } else {
            (((values[wi] / max_value) * 7.0).ceil() as usize).clamp(1, 7)
        };
        for day_index in 0..7 {
            let cell = week.days.get(day_index).cloned().unwrap_or_default();
            let (cell_level, has_usage, tooltip) = if mode == "daily" {
                let has = cell.tokens > 0.0;
                (
                    cell.level.clamp(0, 4),
                    has,
                    heat_tooltip(s, &cell, "daily", tools_metric),
                )
            } else {
                let lit = filled_rows > 0 && day_index >= 7 - filled_rows;
                let mut summary_cell = cell.clone();
                summary_cell.date = week_dates.get(wi).cloned().unwrap_or_default();
                summary_cell.tokens = values[wi];
                if tools_metric {
                    summary_cell.tools = counts[wi];
                } else {
                    summary_cell.turns = counts[wi];
                }
                (
                    if lit { level } else { 0 },
                    lit && values[wi] > 0.0,
                    heat_tooltip(s, &summary_cell, mode, tools_metric),
                )
            };
            let fill = heatmap_color(cell_level, has_usage, t);
            week_col = week_col.child(
                el().key(format!("{}-cell-{}-{}", prefix, wi, day_index))
                    .w_full()
                    .h(9.0)
                    .radius(2.0)
                    .fill(fill)
                    .border(
                        1.0,
                        if has_usage {
                            t.border
                        } else {
                            Color::TRANSPARENT
                        },
                    )
                    .label(tooltip.clone())
                    .help(tooltip),
            );
        }
        grid = grid.child(week_col);
    }
    let grid_row = row()
        .key(format!("{}-grid-row", prefix))
        .w_full()
        .items_start()
        .gap(2.0)
        .child(weekday_col)
        .child(grid);
    Some(
        col()
            .key(format!("{}-card", prefix))
            .w_full()
            .radius(12.0)
            .fill(t.surface)
            .border(1.0, t.border)
            .padding(12.0)
            .gap(8.0)
            .child(head)
            .child(month_row)
            .child(grid_row),
    )
}

// ── App Usage charts ────────────────────────────────────────────────────────

struct ModelTotal {
    key: String,
    label: String,
    tokens: f64,
}

fn app_model_totals(s: &AppState, app: &Value) -> Vec<ModelTotal> {
    let models = field_arr(app, "models");
    let legacy = field_arr(app, "byModel");
    let list: &[Value] = if !models.is_empty() { models } else { legacy };
    let mut out = Vec::new();
    for entry in list {
        let raw_id = field_any_str(entry, &["modelId", "model", "name"]).trim();
        let key = if raw_id.is_empty() {
            "__unknown__".to_string()
        } else {
            raw_id.to_string()
        };
        let label = if raw_id.is_empty() {
            loc(s, "未知模型", "Unknown model")
        } else {
            raw_id.to_string()
        };
        let tokens = num_field(entry, "totalTokens")
            .or_else(|| num_field(entry, "tokens"))
            .unwrap_or(0.0)
            .max(0.0);
        out.push(ModelTotal { key, label, tokens });
    }
    out
}

fn app_trend_card(s: &AppState, t: &ZCodeTokens, k: &Kit, app: &Value) -> El {
    let ty = t.typography();
    let zh = is_zh(s);
    let palette = chart_palette(t);
    let card = col()
        .key("usage-trend-card")
        .w_full()
        .radius(12.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .padding(16.0)
        .gap(10.0)
        .child(
            text(loc(s, "每日 Token 趋势图", "Daily token trend chart"))
                .key("usage-trend-title")
                .font(ty.base_medium)
                .color(t.foreground),
        );
    let models: Vec<ModelTotal> = app_model_totals(s, app)
        .into_iter()
        .filter(|model| model.tokens > 0.0)
        .take(6)
        .collect();
    let daily = field_arr(app, "dailyModelUsage");
    if models.is_empty() || daily.is_empty() {
        return card.child(usage_empty_inner(
            s,
            "usage-trend-empty",
            &loc(s, "还没有可展示的数据", "No usage data yet"),
            &loc(
                s,
                "当前区间暂无可展示的用量数据。",
                "The selected range has no usage data yet.",
            ),
            t,
        ));
    }
    let mut days: Vec<(String, &Value)> = daily
        .iter()
        .filter_map(|day| {
            let date = field_str(day, "date");
            if date.is_empty() {
                None
            } else {
                Some((date.to_string(), day))
            }
        })
        .collect();
    days.sort_by(|left, right| left.0.cmp(&right.0));
    if days.is_empty() {
        return card.child(usage_empty_inner(
            s,
            "usage-trend-empty",
            &loc(s, "还没有可展示的数据", "No usage data yet"),
            &loc(
                s,
                "当前区间暂无可展示的用量数据。",
                "The selected range has no usage data yet.",
            ),
            t,
        ));
    }
    let labels: Vec<String> = if days.len() > 14 {
        // 30-day ranges have narrow per-band slots; keep axis labels compact so
        // the LineChart x-axis strip stays inside the plot bounds.
        days.iter()
            .map(|(date, _)| fmt_day_axis_short(date))
            .collect()
    } else {
        days.iter()
            .map(|(date, _)| fmt_day_short(date, zh))
            .collect()
    };
    let mut series: Vec<(String, String, Color, Vec<f32>)> = Vec::new();
    let mut max_value = 0.0f32;
    for (index, model) in models.iter().enumerate() {
        let mut values = Vec::with_capacity(days.len());
        for (_, day) in &days {
            let mut sum = 0.0f64;
            for entry in field_arr(*day, "models") {
                let raw_id = field_any_str(entry, &["modelId", "model", "name"]).trim();
                let key = if raw_id.is_empty() {
                    "__unknown__"
                } else {
                    raw_id
                };
                if key == model.key {
                    sum += num_field(entry, "totalTokens")
                        .or_else(|| num_field(entry, "tokens"))
                        .unwrap_or(0.0)
                        .max(0.0);
                }
            }
            let value = sum as f32;
            if value > max_value {
                max_value = value;
            }
            values.push(value);
        }
        series.push((
            model.key.clone(),
            model.label.clone(),
            palette[index % palette.len()],
            values,
        ));
    }
    if max_value <= 0.0 {
        return card.child(usage_empty_inner(
            s,
            "usage-trend-empty",
            &loc(s, "还没有可展示的数据", "No usage data yet"),
            &loc(
                s,
                "当前区间暂无可展示的用量数据。",
                "The selected range has no usage data yet.",
            ),
            t,
        ));
    }
    let mut chart = LineChart::new("usage-trend-chart")
        .label(loc(s, "每日 Token 趋势图", "Daily token trend chart"))
        .labels(labels)
        .height(230.0)
        .format(move |value| fmt_chart_value(value as f64, zh));
    for (_key, label, color, values) in series {
        chart = chart.series_colored(label, values, color);
    }
    // 图例行与 Y 轴刻度之间保留 14pt 垂直间距，避免“30 万”等刻度标签贴住图例。
    let chart_el = chart.build(k).gap(14.0);
    card.child(
        col()
            .key("usage-trend-chart-wrap")
            .w_full()
            .min_w(0.0)
            .gap(14.0)
            .clip_x()
            .child(chart_el),
    )
}

fn circle_points(cx: f32, cy: f32, radius: f32, steps: usize) -> Vec<[f32; 2]> {
    let steps = steps.max(12);
    (0..steps)
        .map(|index| {
            let angle = index as f32 / steps as f32 * std::f32::consts::TAU;
            [cx + radius * angle.cos(), cy + radius * angle.sin()]
        })
        .collect()
}

fn sector_points(cx: f32, cy: f32, radius: f32, start: f32, end: f32) -> Vec<[f32; 2]> {
    let sweep = end - start;
    let steps = ((sweep.abs() / std::f32::consts::TAU) * 72.0)
        .ceil()
        .max(2.0) as usize;
    let mut points = Vec::with_capacity(steps + 2);
    points.push([cx, cy]);
    for index in 0..=steps {
        let t = index as f32 / steps as f32;
        let angle = start + sweep * t;
        points.push([cx + radius * angle.cos(), cy + radius * angle.sin()]);
    }
    points
}

fn donut_shape(slices: &[(f64, Color)], track: Color, hole: Color) -> Shape {
    let cx = 88.0f32;
    let cy = 88.0f32;
    let outer = 78.0f32;
    let inner = 48.0f32;
    let mut shape = Shape::new();
    if slices.is_empty() {
        return shape;
    }
    let start_angle = -std::f32::consts::FRAC_PI_2;
    shape = shape.fill(circle_points(cx, cy, outer, 72), track);
    let total: f64 = slices.iter().map(|(value, _)| (*value).max(0.0)).sum();
    if total <= 0.0 {
        return shape;
    }
    let multiple = slices.len() > 1;
    let mut angle = start_angle;
    for (value, color) in slices {
        let fraction = ((*value).max(0.0) / total) as f32;
        if fraction <= 0.0 {
            continue;
        }
        let sweep = fraction * std::f32::consts::TAU;
        let gap = if multiple && fraction < 0.999 {
            0.02f32.min(sweep * 0.2)
        } else {
            0.0
        };
        let start = angle + gap;
        let end = angle + sweep - gap;
        if end > start {
            shape = shape.fill(sector_points(cx, cy, outer, start, end), *color);
        }
        angle += sweep;
    }
    shape.fill(circle_points(cx, cy, inner, 72), hole)
}

fn app_donut_card(s: &AppState, t: &ZCodeTokens, app: &Value) -> El {
    let ty = t.typography();
    let zh = is_zh(s);
    let palette = chart_palette(t);
    let card = col()
        .key("usage-donut-card")
        .w_full()
        .radius(12.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .padding(16.0)
        .gap(12.0)
        .child(
            text(loc(s, "模型用量", "Model usage"))
                .key("usage-donut-title")
                .font(ty.base_medium)
                .color(t.foreground),
        );
    let positive: Vec<ModelTotal> = app_model_totals(s, app)
        .into_iter()
        .filter(|model| model.tokens > 0.0)
        .collect();
    let total: f64 = positive.iter().map(|model| model.tokens).sum();
    if total <= 0.0 {
        return card.child(usage_empty_inner(
            s,
            "usage-donut-empty",
            &loc(s, "还没有可展示的数据", "No usage data yet"),
            &loc(
                s,
                "当前区间暂无可展示的用量数据。",
                "The selected range has no usage data yet.",
            ),
            t,
        ));
    }
    let mut slices: Vec<(String, f64, Color)> = Vec::new();
    if positive.len() > 6 {
        for (index, model) in positive.iter().take(5).enumerate() {
            slices.push((
                model.label.clone(),
                model.tokens,
                palette[index % palette.len()],
            ));
        }
        let other: f64 = positive.iter().skip(5).map(|model| model.tokens).sum();
        slices.push((
            loc(s, "其他模型", "Other models"),
            other,
            palette[5 % palette.len()],
        ));
    } else {
        for (index, model) in positive.iter().enumerate() {
            slices.push((
                model.label.clone(),
                model.tokens,
                palette[index % palette.len()],
            ));
        }
    }
    let shape_slices: Vec<(f64, Color)> = slices
        .iter()
        .map(|(_, tokens, color)| (*tokens, *color))
        .collect();
    let shape = donut_shape(&shape_slices, t.surface_hover, t.surface);
    let total_label = fmt_compact(total, zh);
    // 内孔直径约 96pt；较长总量（如 123.4 万）缩小一档字号并限制在 84pt 内，避免溢出内孔。
    let total_font = if total_label.chars().count() > 8 {
        ty.xs_medium
    } else {
        ty.sm_medium
    };
    let donut = col()
        .key("usage-donut-chart")
        .size(176.0, 176.0)
        .child(el().key("usage-donut-ring").size(176.0, 176.0).shape(shape))
        .child(
            col()
                .key("usage-donut-center")
                .absolute(0.0, 0.0)
                .size(176.0, 176.0)
                .items_center()
                .justify_center()
                .gap(0.0)
                .child(
                    text(total_label)
                        .key("usage-donut-total")
                        .font(total_font)
                        .color(t.foreground)
                        .align(rune::Align::Center)
                        .max_w(84.0)
                        .nowrap(),
                )
                .child(
                    text("tokens")
                        .key("usage-donut-unit")
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .align(rune::Align::Center),
                ),
        );
    let mut legend = col()
        .key("usage-donut-legend")
        .grow(1.0)
        .shrink()
        .min_w(220.0)
        .gap(0.0);
    for (index, (label, tokens, color)) in slices.iter().enumerate() {
        let share = *tokens / total;
        legend = legend.child(
            col()
                .key(format!("usage-donut-legend-item-{}", index))
                .w_full()
                .py(6.0)
                .gap(2.0)
                .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(8.0)
                        .child(el().size(10.0, 10.0).radius(2.0).fill(*color))
                        .child(
                            text(label.to_string())
                                .font(ty.mono_sm)
                                .color(t.foreground)
                                .truncate()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0),
                        )
                        .child(
                            text(fmt_share_percent(share))
                                .font(ty.mono_sm)
                                .color(t.foreground_subtle),
                        ),
                )
                .child(
                    text(format!(
                        "{} {}",
                        fmt_compact(*tokens, zh),
                        loc(s, "tokens", "tokens")
                    ))
                    .font(ty.sm)
                    .color(t.foreground_subtle)
                    .truncate()
                    .pl(18.0)
                    .w_full(),
                ),
        );
    }
    card.child(
        row()
            .key("usage-donut-content")
            .w_full()
            .items_center()
            .gap(20.0)
            .flex_wrap()
            .child(donut)
            .child(legend),
    )
}

// ── Coding Plan panel ───────────────────────────────────────────────────────

fn coding_plan_panel(s: &AppState, t: &ZCodeTokens, k: &Kit, provider_id: &str) -> El {
    let data = s.m3_get("usageCodingPlan");
    let loading = s.m3_is_loading("usageCodingPlan") || s.m3_is_loading("usage.codingPlan");
    let err = m3_error_any(s, &["usageCodingPlan", "usage.codingPlan"]).or_else(|| {
        data.and_then(|snapshot| {
            let message = field_str(snapshot, "error");
            if message.trim().is_empty() {
                None
            } else {
                Some(message.to_string())
            }
        })
    });
    let available = data
        .map(|snapshot| field_bool(snapshot, "available", true))
        .unwrap_or(true);
    let mut panel = col().key("usage-coding-plan-panel").w_full().gap(16.0);
    if let Some(err_msg) = err.clone() {
        let retry_pid = provider_id.to_string();
        panel = panel.child(usage_error_notice(
            s,
            t,
            "usage-cp-error",
            &err_msg,
            move |s, tx| {
                tx.instant();
                let range = active_range(s);
                send_coding_plan(s, &range, &retry_pid);
                send_reset(s, "status", &retry_pid);
            },
        ));
    }
    if loading && data.is_none() {
        panel = panel.child(usage_loading_card(
            s,
            t,
            k,
            "usage-cp-loading",
            &loc(s, "正在统计中", "Computing usage"),
            &loc(
                s,
                "正在读取当前供应商 monitor 接口，可能需要一点时间。",
                "Reading the selected provider monitor API, so it can take a moment.",
            ),
        ));
        return panel;
    }
    let Some(snapshot) = data else {
        panel = panel.child(usage_empty_card(
            s,
            t,
            "usage-cp-empty",
            &loc(s, "还没有可展示的数据", "No usage data yet"),
            &loc(
                s,
                "当前区间暂无可展示的用量数据。",
                "The selected range has no usage data yet.",
            ),
            t,
        ));
        return panel;
    };
    if !available {
        panel = panel.child(usage_empty_card(
            s,
            t,
            "usage-cp-unavailable",
            &loc(
                s,
                "当前连接方式未使用编程套餐",
                "Current connection is not using Coding Plan",
            ),
            &loc(
                s,
                "将当前工作区模型连接方式切换为个人套餐或团队套餐后，即可在这里查看对应额度和用量。",
                "Switch the workspace model connection to an Individual Plan or Team Plan to view its quota and usage here.",
            ),
            t,
        ));
        return panel;
    }
    if s.m3.usage_reset_confirm {
        panel = panel.child(reset_confirm_card(s, t, provider_id));
    }
    let quota_items: Vec<&Value> = snapshot
        .get("quota")
        .map(|quota| field_arr(quota, "items"))
        .unwrap_or(&[])
        .iter()
        .take(4)
        .collect();
    if !quota_items.is_empty() {
        panel = panel.child(quota_section(s, t, k, snapshot, &quota_items, provider_id));
    }
    if let Some(activity) = snapshot.get("activity") {
        panel = panel.child(cp_activity_section(s, t, activity));
    }
    panel = panel.child(cp_trends_section(s, t, k, snapshot, provider_id));
    panel
}

fn reset_confirm_card(s: &AppState, t: &ZCodeTokens, provider_id: &str) -> El {
    let ty = t.typography();
    let pid = provider_id.to_string();
    col()
        .key("usage-reset-dialog")
        .w_full()
        .radius(12.0)
        .fill(t.surface)
        .border(1.0, t.warning)
        .padding(16.0)
        .gap(10.0)
        .child(
            text(loc(s, "重置额度？", "Reset your quota?"))
                .key("usage-reset-dialog-title")
                .font(ty.base_medium)
                .color(t.foreground),
        )
        .child(
            text(loc(
                s,
                "会用掉 1 次重置机会，重置后无法撤销。",
                "This uses 1 reset opportunity and can't be undone.",
            ))
            .key("usage-reset-dialog-desc")
            .font(ty.sm)
            .color(t.foreground_subtle)
            .wrap()
            .w_full()
            .min_w(0.0),
        )
        .child(
            row()
                .key("usage-reset-dialog-actions")
                .w_full()
                .items_center()
                .justify_end()
                .gap(8.0)
                .child(pill_btn(
                    "usage-reset-cancel",
                    &loc(s, "取消", "Cancel"),
                    false,
                    false,
                    false,
                    |s, tx| {
                        s.m3.usage_reset_confirm = false;
                        tx.instant();
                    },
                    t,
                ))
                .child(pill_btn(
                    "usage-reset-confirm",
                    &loc(s, "重置", "Reset"),
                    false,
                    true,
                    false,
                    move |s, tx| {
                        s.m3.usage_reset_confirm = false;
                        send_reset(s, "use", &pid);
                        tx.instant();
                    },
                    t,
                )),
        )
}

fn quota_section(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    snapshot: &Value,
    items: &[&Value],
    provider_id: &str,
) -> El {
    let ty = t.typography();
    let zh = is_zh(s);
    let pid = provider_id.to_string();
    let reset_data = s.m3_get("usageReset");
    let reset_loading = s.m3_is_loading("usageReset") || s.m3_is_loading("usage.reset");
    let reset_err = m3_error_any(s, &["usageReset", "usage.reset"]);
    let remaining = reset_data
        .map(|value| field_u64(value, "remainingOpportunities"))
        .unwrap_or(0);
    let unread = reset_data
        .map(|value| field_u64(value, "unreadCount"))
        .unwrap_or(0);
    let can_request = reset_data
        .map(|value| field_bool(value, "canRequest", false))
        .unwrap_or(false);
    let eligible = reset_data
        .map(|value| field_bool(value, "eligible", true))
        .unwrap_or(true);
    let reset_available = reset_data
        .map(|value| field_bool(value, "available", true))
        .unwrap_or(true);
    let cooldown = reset_data.and_then(|value| field_time_ms(value, "cooldownUntil"));

    let mut left = row()
        .key("usage-quota-title-row")
        .items_center()
        .gap(8.0)
        .flex_wrap()
        .child(
            text(loc(s, "剩余额度", "Quota remaining"))
                .key("usage-quota-title")
                .font(ty.lg)
                .color(t.foreground),
        );
    if reset_loading {
        left = left.child(
            Loader::new()
                .size(14.0)
                .color(t.foreground_subtle)
                .period(1.0)
                .essential(true)
                .build(k)
                .key("usage-reset-loading"),
        );
    }
    if reset_data.is_none() && !reset_loading {
        let status_pid = pid.clone();
        left = left.child(pill_btn(
            "usage-reset-status",
            &loc(s, "检查重置机会", "Check reset opportunities"),
            false,
            false,
            false,
            move |s, tx| {
                tx.instant();
                send_reset(s, "status", &status_pid);
            },
            t,
        ));
    } else if reset_data.is_some() {
        if unread > 0 {
            let mark_pid = pid.clone();
            let label = format!(
                "{} {}",
                loc(s, "未读", "Unread"),
                fmt_compact(unread as f64, zh)
            );
            left = left.child(pill_btn(
                "usage-reset-mark-read",
                &label,
                true,
                false,
                false,
                move |s, tx| {
                    tx.instant();
                    send_reset(s, "markRead", &mark_pid);
                },
                t,
            ));
        }
        if remaining > 0 && reset_available {
            let label = if remaining > 1 {
                loc(
                    s,
                    &format!("获得{}次重置额度", remaining),
                    &format!("Get {} reset quotas", remaining),
                )
            } else {
                loc(s, "1 次重置额度", "1 reset available")
            };
            left = left.child(pill_btn(
                "usage-reset-opportunity",
                &label,
                true,
                false,
                false,
                |s, tx| {
                    s.m3.usage_reset_confirm = true;
                    tx.instant();
                },
                t,
            ));
        } else if can_request && eligible && reset_available {
            let request_pid = pid.clone();
            left = left.child(pill_btn(
                "usage-reset-request",
                &loc(s, "获取重置机会", "Request reset opportunity"),
                false,
                true,
                false,
                move |s, tx| {
                    tx.instant();
                    send_reset(s, "request", &request_pid);
                },
                t,
            ));
        }
        if let Some(until) = cooldown {
            let now = now_ms();
            if until > now {
                let text_value = if zh {
                    format!("冷却中：{}", fmt_countdown(s, until - now))
                } else {
                    format!("Cooldown: {}", fmt_countdown(s, until - now))
                };
                left = left.child(
                    text(text_value)
                        .key("usage-reset-cooldown")
                        .font(ty.xs)
                        .color(t.foreground_subtle),
                );
            }
        }
        if remaining == 0 && !can_request && unread == 0 {
            let status_pid = pid.clone();
            left = left.child(pill_btn(
                "usage-reset-status",
                &loc(s, "检查重置机会", "Check reset opportunities"),
                false,
                false,
                false,
                move |s, tx| {
                    tx.instant();
                    send_reset(s, "status", &status_pid);
                },
                t,
            ));
        }
    }

    let mut right = row()
        .key("usage-quota-meta-row")
        .items_center()
        .gap(8.0)
        .flex_wrap();
    if let Some(ms) = field_time_ms(snapshot, "generatedAt") {
        let time = fmt_ms_datetime(ms, zh);
        let label = if zh {
            format!("最近刷新时间：{}", time)
        } else {
            format!("Last refreshed: {}", time)
        };
        right = right.child(
            text(label)
                .key("usage-cp-last-refreshed")
                .font(ty.xs)
                .color(t.foreground_subtle),
        );
    }
    if reset_loading {
        right = right.child(
            Loader::new()
                .size(14.0)
                .color(t.foreground_subtle)
                .period(1.0)
                .essential(true)
                .build(k)
                .key("usage-quota-loading"),
        );
    }
    let refresh_pid = pid.clone();
    right = right.child(pill_btn(
        "usage-cp-refresh",
        &loc(s, "刷新", "Refresh"),
        false,
        false,
        false,
        move |s, tx| {
            tx.instant();
            let range = active_range(s);
            send_coding_plan(s, &range, &refresh_pid);
            send_reset(s, "status", &refresh_pid);
        },
        t,
    ));
    let header = row()
        .key("usage-quota-header")
        .w_full()
        .items_center()
        .justify_between()
        .gap(12.0)
        .flex_wrap()
        .child(left)
        .child(right);

    let mut section = col()
        .key("usage-quota-section")
        .w_full()
        .gap(12.0)
        .child(header);
    if let Some(err_msg) = reset_err {
        let retry_pid = pid.clone();
        section = section.child(
            row()
                .key("usage-reset-error")
                .w_full()
                .items_center()
                .gap(8.0)
                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 13.0, t.warning))
                .child(
                    text(err_msg)
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .wrap(),
                )
                .child(pill_btn(
                    "usage-reset-retry",
                    &loc(s, "重试", "Retry"),
                    false,
                    false,
                    false,
                    move |s, tx| {
                        tx.instant();
                        send_reset(s, "status", &retry_pid);
                    },
                    t,
                )),
        );
    } else if let Some(reset) = reset_data {
        let message = field_str(reset, "message");
        if !message.trim().is_empty() && message != "Reset status loaded" {
            let localized = if zh {
                match message.trim() {
                    "Reset opportunity used" => "已使用本次重置机会",
                    "Reset opportunity granted" => "已获得重置机会",
                    "Reset opportunity unavailable" => "暂不可申请重置机会",
                    "No reset opportunities available" => "暂无可用重置机会",
                    other => other,
                }
            } else {
                message
            };
            section = section.child(
                row()
                    .key("usage-reset-message-row")
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(
                        text(localized.to_string())
                            .key("usage-reset-message")
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .wrap()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    ),
            );
        }
    }
    let mut cards = row()
        .key("usage-quota-cards")
        .w_full()
        .items_stretch()
        .gap(12.0)
        .flex_wrap();
    for (index, item) in items.iter().enumerate() {
        cards = cards.child(quota_card(s, t, item, index));
    }
    section.child(cards)
}

fn quota_is_five(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.contains("five")
        || lower.contains("5h")
        || lower.contains("5_hour")
        || lower.contains("5-hour")
}

fn quota_label(s: &AppState, item: &Value, index: usize) -> String {
    let id = field_str(item, "id");
    let kind = field_str(item, "kind");
    let probe = format!("{} {}", id, kind);
    if quota_is_five(&probe) {
        loc(s, "5 小时剩余", "5-hour remaining")
    } else if probe.to_ascii_lowercase().contains("week") {
        loc(s, "每周剩余", "Weekly remaining")
    } else if probe.to_ascii_lowercase().contains("mcp") {
        loc(s, "ZCode MCP", "ZCode MCP")
    } else if probe.to_ascii_lowercase().contains("tool")
        || probe.to_ascii_lowercase().contains("time")
    {
        loc(s, "工具调用", "Tool calls")
    } else {
        let raw = field_str(item, "label");
        if raw.trim().is_empty() {
            format!("{} {}", loc(s, "额度", "Quota"), index + 1)
        } else {
            raw.trim().to_string()
        }
    }
}

fn quota_color(item: &Value, index: usize, t: &ZCodeTokens) -> Color {
    let palette = chart_palette(t);
    let id = field_str(item, "id");
    let kind = field_str(item, "kind");
    let probe = format!("{} {}", id, kind).to_ascii_lowercase();
    if quota_is_five(&probe) {
        palette[0]
    } else if probe.contains("week") {
        palette[1]
    } else if probe.contains("mcp") {
        palette[4]
    } else if probe.contains("tool") || probe.contains("time") {
        palette[2]
    } else {
        palette[index % palette.len()]
    }
}

fn quota_card(s: &AppState, t: &ZCodeTokens, item: &Value, index: usize) -> El {
    let ty = t.typography();
    let zh = is_zh(s);
    let label = quota_label(s, item, index);
    let color = quota_color(item, index, t);
    let remaining = num_field(item, "remainingPct")
        .unwrap_or_else(|| 100.0 - num_or(item, "usedPct", 0.0))
        .clamp(0.0, 100.0);
    let reset_at = field_time_ms(item, "resetAt");
    let used_text = field_str(item, "usedText").trim();
    let limit_text = field_str(item, "limitText").trim();
    let id_raw = field_str(item, "id");
    let card_key = if id_raw.trim().is_empty() {
        format!("usage-quota-card-{}", index)
    } else {
        format!("usage-quota-card-{}", id_raw.trim())
    };
    let probe = format!("{} {}", id_raw, field_str(item, "kind")).to_ascii_lowercase();
    let mut head = row()
        .key(format!("{}-head", card_key))
        .w_full()
        .items_center()
        .gap(4.0)
        .child(
            text(label)
                .key(format!("{}-label", card_key))
                .font(ty.base_medium)
                .color(t.foreground)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    if probe.contains("mcp") {
        head = head.child(
            icons::icon_el(&icons::INFO, 13.0, t.foreground_subtle)
                .key(format!("{}-info", card_key))
                .label(loc(
                    s,
                    "ZCode 预置插件 MCP 每日合计额度",
                    "Daily aggregate quota for ZCode built-in plugin MCPs",
                ))
                .help(loc(
                    s,
                    "ZCode 预置插件 MCP 每日合计额度",
                    "Daily aggregate quota for ZCode built-in plugin MCPs",
                )),
        );
    }
    let reset_label = if let Some(ms) = reset_at {
        let now = now_ms();
        if ms > now {
            if zh {
                format!("{} 后重置", fmt_countdown(s, ms - now))
            } else {
                format!("Resets in {}", fmt_countdown(s, ms - now))
            }
        } else {
            fmt_ms_datetime(ms, zh)
        }
    } else {
        String::new()
    };
    let mut value_row = row()
        .key(format!("{}-value-row", card_key))
        .w_full()
        .items_center()
        .gap(6.0)
        .flex_wrap()
        .child(
            text(fmt_quota_percent(remaining))
                .key(format!("{}-percent", card_key))
                .font(ty.xl)
                .color(t.foreground),
        );
    if !reset_label.is_empty() {
        value_row = value_row.child(
            text(reset_label)
                .key(format!("{}-reset", card_key))
                .font(ty.xs)
                .color(t.foreground_subtle)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    }
    let ratio = (remaining / 100.0).clamp(0.0, 1.0) as f32;
    let bar = row()
        .key(format!("{}-bar", card_key))
        .w_full()
        .h(8.0)
        .radius(4.0)
        .fill(t.background)
        .clip_rounded(4.0)
        .child(
            el().key(format!("{}-bar-fill", card_key))
                .h(8.0)
                .w_frac(ratio)
                .radius(4.0)
                .fill(color),
        );
    let mut card = col()
        .key(card_key.clone())
        .grow(1.0)
        .shrink()
        .min_w(190.0)
        .radius(12.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .padding(14.0)
        .gap(8.0)
        .child(head)
        .child(value_row)
        .child(bar);
    if !used_text.is_empty() || !limit_text.is_empty() {
        let detail = match (used_text.is_empty(), limit_text.is_empty()) {
            (false, false) => format!("{} · {}", used_text, limit_text),
            (false, true) => used_text.to_string(),
            _ => limit_text.to_string(),
        };
        card = card.child(
            text(detail)
                .key(format!("{}-detail", card_key))
                .font(ty.xs)
                .color(t.foreground_subtle)
                .wrap()
                .min_w(0.0)
                .w_full(),
        );
    }
    card
}

fn cp_activity_section(s: &AppState, t: &ZCodeTokens, activity: &Value) -> El {
    let ty = t.typography();
    let zh = is_zh(s);
    let summary = activity.get("summary");
    let dash = "--".to_string();
    let total_tokens = summary
        .and_then(|value| num_field(value, "totalTokens"))
        .map(|value| fmt_compact(value, zh))
        .unwrap_or_else(|| dash.clone());
    let peak_tokens = summary
        .and_then(|value| {
            num_field(value, "peakDailyTokens").or_else(|| num_field(value, "peakDayTokens"))
        })
        .map(|value| fmt_compact(value, zh))
        .unwrap_or_else(|| dash.clone());
    let duration = summary
        .and_then(|value| {
            num_field(value, "totalUsageDurationMs")
                .or_else(|| num_field(value, "longestSessionMs"))
        })
        .map(|value| fmt_duration_ms(s, value))
        .unwrap_or_else(|| dash.clone());
    let current_streak = summary
        .and_then(|value| num_field(value, "currentStreakDays"))
        .map(|value| format!("{} {}", fmt_compact(value, zh), loc(s, "天", "d")))
        .unwrap_or_else(|| dash.clone());
    let longest_streak = summary
        .and_then(|value| num_field(value, "longestStreakDays"))
        .map(|value| format!("{} {}", fmt_compact(value, zh), loc(s, "天", "d")))
        .unwrap_or_else(|| dash.clone());
    let items = vec![
        (loc(s, "累计 Token 数", "Total tokens"), total_tokens),
        (loc(s, "峰值 Token 数", "Peak tokens"), peak_tokens),
        (loc(s, "累计使用时长", "Total usage duration"), duration),
        (loc(s, "当前连续天数", "Current streak"), current_streak),
        (loc(s, "最长连续天数", "Longest streak"), longest_streak),
    ];
    let mut section = col()
        .key("usage-cp-activity")
        .w_full()
        .gap(12.0)
        .child(
            text(loc(s, "活跃度", "Activity"))
                .key("usage-cp-activity-title")
                .font(ty.lg)
                .color(t.foreground),
        )
        .child(kpi_strip("usage-cp-kpi", &items, t));
    if let Some(heatmap) = activity.get("heatmap") {
        if !field_arr(heatmap, "weeks").is_empty() {
            if let Some(card) = heatmap_card(s, t, "usage-cp-heatmap", Some(heatmap), true) {
                section = section.child(card);
            }
        }
    }
    section
}

fn cp_trends_section(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    snapshot: &Value,
    provider_id: &str,
) -> El {
    let ty = t.typography();
    let mut section = col().key("usage-cp-trends").w_full().gap(16.0).child(
        row()
            .key("usage-cp-trends-header")
            .w_full()
            .items_center()
            .justify_between()
            .gap(12.0)
            .flex_wrap()
            .child(
                text(loc(s, "用量趋势", "Usage trends"))
                    .key("usage-cp-trends-title")
                    .font(ty.lg)
                    .color(t.foreground),
            )
            .child(range_tabs(s, t, "usage-cp-range", true, provider_id)),
    );
    if let Some(credits) = snapshot.get("credits") {
        if credits.is_object() {
            section = section.child(cp_credits_cards(s, t, credits));
        }
    }
    section = section.child(cp_detail_card(s, t, snapshot));
    section.child(cp_health_section(s, t, k, snapshot))
}

fn cp_credits_cards(s: &AppState, t: &ZCodeTokens, credits: &Value) -> El {
    let ty = t.typography();
    let zh = is_zh(s);
    let dash = "--".to_string();
    let items = [
        (
            "remaining",
            loc(s, "剩余积分", "Credits remaining"),
            "usage-cp-credits-remaining",
        ),
        (
            "total",
            loc(s, "积分总数", "Credits total"),
            "usage-cp-credits-total",
        ),
        (
            "used",
            loc(s, "已用积分", "Credits used"),
            "usage-cp-credits-used",
        ),
    ];
    let mut row_el = row()
        .key("usage-cp-credits")
        .w_full()
        .items_start()
        .gap(12.0)
        .flex_wrap();
    for (field, label, key) in items {
        let value = num_field(credits, field)
            .map(|value| fmt_compact(value, zh))
            .unwrap_or_else(|| dash.clone());
        row_el = row_el.child(
            col()
                .key(key.to_string())
                .grow(1.0)
                .shrink()
                .min_w(160.0)
                .radius(12.0)
                .fill(t.surface)
                .border(1.0, t.border)
                .padding(14.0)
                .gap(4.0)
                .child(
                    text(value)
                        .key(format!("{}-value", key))
                        .font(ty.lg)
                        .color(t.foreground)
                        .truncate()
                        .w_full(),
                )
                .child(
                    text(label)
                        .key(format!("{}-label", key))
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .truncate()
                        .w_full(),
                ),
        );
    }
    row_el
}

struct UsageSeries {
    name: String,
    values: Vec<f32>,
    color: Color,
    total: f64,
}

fn cp_detail_card(s: &AppState, t: &ZCodeTokens, snapshot: &Value) -> El {
    let ty = t.typography();
    let zh = is_zh(s);
    let palette = chart_palette(t);
    let group_tool = s.m3.usage_cp_group == "tool";
    let metric_usage = s.m3.usage_cp_metric == "usage";
    let usage_block = if group_tool {
        snapshot.get("toolUsage")
    } else {
        snapshot.get("modelUsage")
    };
    let x_values = usage_block
        .map(|block| field_arr(block, "xTime").to_vec())
        .unwrap_or_default();
    let granularity = usage_block
        .map(|block| field_str(block, "granularity"))
        .unwrap_or("");
    let items: Vec<Value> = usage_block
        .map(|block| {
            if group_tool {
                field_arr(block, "toolDataList").to_vec()
            } else {
                field_arr(block, "modelDataList").to_vec()
            }
        })
        .unwrap_or_default();
    let unit = if group_tool && metric_usage {
        String::new()
    } else if metric_usage {
        loc(s, "tokens", "tokens")
    } else {
        loc(s, "积分", "credits")
    };
    let mut series: Vec<UsageSeries> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let name = if group_tool {
            field_any_str(item, &["toolName", "tool", "name"])
        } else {
            field_any_str(item, &["modelName", "modelId", "model", "name"])
        }
        .trim()
        .to_string();
        let name = if name.is_empty() {
            format!("{} {}", loc(s, "未知", "Unknown"), index + 1)
        } else {
            name
        };
        let values = if group_tool {
            if metric_usage {
                values_f32(item, "usageCount")
            } else {
                values_f32(item, "creditsUsage")
            }
        } else if metric_usage {
            let direct = values_f32(item, "tokensUsage");
            if direct.is_empty() {
                let cached = values_f32(item, "cachedInputTokensUsage");
                let uncached = values_f32(item, "uncachedInputTokensUsage");
                let output = values_f32(item, "outputTokensUsage");
                sum_breakdown(&cached, &uncached, &output, x_values.len())
            } else {
                direct
            }
        } else {
            let direct = values_f32(item, "creditsUsage");
            if direct.is_empty() {
                let cached = values_f32(item, "cachedInputCreditsUsage");
                let uncached = values_f32(item, "uncachedInputCreditsUsage");
                let output = values_f32(item, "outputCreditsUsage");
                sum_breakdown(&cached, &uncached, &output, x_values.len())
            } else {
                direct
            }
        };
        let total: f64 = values.iter().map(|value| *value as f64).sum();
        if total > 0.0 {
            series.push(UsageSeries {
                name,
                values,
                color: palette[index % palette.len()],
                total,
            });
        }
        if series.len() >= 6 {
            break;
        }
    }
    let controls = row()
        .key("usage-cp-detail-controls")
        .w_full()
        .items_center()
        .gap(8.0)
        .flex_wrap()
        .child(segmented_group(
            "usage-cp-metric-group",
            vec![
                segmented_pill(
                    "usage-cp-metric-credits",
                    &loc(s, "积分消耗", "Credits"),
                    !metric_usage,
                    |s, tx| {
                        s.m3.usage_cp_metric = "credits".to_string();
                        tx.instant();
                    },
                    t,
                ),
                segmented_pill(
                    "usage-cp-metric-usage",
                    &loc(s, "用量消耗", "Usage"),
                    metric_usage,
                    |s, tx| {
                        s.m3.usage_cp_metric = "usage".to_string();
                        tx.instant();
                    },
                    t,
                ),
            ],
            t,
        ))
        .child(
            el().key("usage-cp-controls-divider")
                .w(1.0)
                .h(16.0)
                .fill(t.border),
        )
        .child(segmented_group(
            "usage-cp-group-group",
            vec![
                segmented_pill(
                    "usage-cp-group-model",
                    &loc(s, "模型", "Models"),
                    !group_tool,
                    |s, tx| {
                        s.m3.usage_cp_group = "model".to_string();
                        tx.instant();
                    },
                    t,
                ),
                segmented_pill(
                    "usage-cp-group-tool",
                    &loc(s, "工具", "Tools"),
                    group_tool,
                    |s, tx| {
                        s.m3.usage_cp_group = "tool".to_string();
                        tx.instant();
                    },
                    t,
                ),
            ],
            t,
        ));
    let mut card = col()
        .key("usage-cp-detail-card")
        .w_full()
        .radius(12.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .padding(16.0)
        .gap(12.0)
        .child(controls);
    if !series.is_empty() {
        let mut legend = row()
            .key("usage-cp-legend")
            .w_full()
            .items_center()
            .gap(12.0)
            .flex_wrap();
        for (index, item) in series.iter().enumerate() {
            let item_key = format!("usage-cp-legend-item-{}", index);
            let value_text = if unit.is_empty() {
                format!("{}: {}", item.name, fmt_compact(item.total, zh))
            } else {
                format!("{}: {} {}", item.name, fmt_compact(item.total, zh), unit)
            };
            legend = legend.child(
                row()
                    .key(item_key)
                    .items_center()
                    .gap(5.0)
                    .child(el().size(10.0, 10.0).radius(2.0).fill(item.color))
                    .child(
                        text(value_text)
                            .font(ty.sm)
                            .color(t.foreground_subtle)
                            .truncate()
                            .max_w(240.0),
                    ),
            );
        }
        card = card.child(legend);
    }
    let max_total = (0..x_values.len())
        .map(|point| {
            series
                .iter()
                .map(|item| {
                    let value = item.values.get(point).copied().unwrap_or(0.0);
                    if value.is_finite() {
                        value.max(0.0) as f64
                    } else {
                        0.0
                    }
                })
                .sum::<f64>()
        })
        .fold(0.0f64, f64::max);
    if x_values.is_empty() || series.is_empty() || max_total <= 0.0 {
        return card.child(usage_empty_inner(
            s,
            "usage-cp-detail-empty",
            &loc(s, "还没有可展示的数据", "No usage data yet"),
            &loc(
                s,
                "当前区间暂无可展示的用量数据。",
                "The selected range has no usage data yet.",
            ),
            t,
        ));
    }
    let count = x_values.len();
    let plot_h = 140.0f32;
    let mut bars = row()
        .key("usage-cp-bars")
        .w_full()
        .h(170.0)
        .items_end()
        .gap(2.0)
        .clip_rounded(0.0);
    for point in 0..count {
        let date_label = x_axis_label(&x_values[point], granularity, zh);
        let point_values: Vec<f64> = series
            .iter()
            .map(|item| {
                let value = item.values.get(point).copied().unwrap_or(0.0);
                if value.is_finite() {
                    value.max(0.0) as f64
                } else {
                    0.0
                }
            })
            .collect();
        let total: f64 = point_values.iter().sum();
        let mut heights: Vec<f32> = vec![0.0; series.len()];
        let mut used = 0.0f32;
        for (series_index, value) in point_values.iter().enumerate() {
            if *value <= 0.0 {
                continue;
            }
            let raw = ((*value / max_total).clamp(0.0, 1.0) * plot_h as f64).min(plot_h as f64);
            let mut height = ((raw * 100.0).floor() / 100.0) as f32;
            if height < 1.0 && used + 1.0 <= plot_h {
                height = 1.0;
            }
            let height = height.min((plot_h - used).max(0.0));
            if height <= 0.0 {
                continue;
            }
            heights[series_index] = height;
            used += height;
        }
        let mut column = col()
            .key(format!("usage-cp-bar-col-{}", point))
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .justify_end()
            .gap(0.0);
        for (series_index, item) in series.iter().enumerate() {
            let height = heights[series_index];
            if height <= 0.0 {
                continue;
            }
            column = column.child(
                el().key(format!("usage-cp-bar-{}-{}", point, series_index))
                    .w_full()
                    .h(height)
                    .fill(item.color),
            );
        }
        column = column.label(format!("{} · {}", date_label, fmt_compact(total, zh)));
        bars = bars.child(column);
    }
    let mut labels_row = row()
        .key("usage-cp-xlabels")
        .w_full()
        .items_center()
        .gap(2.0);
    for point in 0..count {
        let label = if show_x_label(point, count) {
            x_axis_label(&x_values[point], granularity, zh)
        } else {
            String::new()
        };
        labels_row = labels_row.child(
            col()
                .key(format!("usage-cp-xlabel-col-{}", point))
                .grow(1.0)
                .min_w(0.0)
                .items_center()
                .clip_x()
                .child(
                    text(label)
                        .font(ty.xs_2)
                        .color(t.foreground_subtle)
                        .truncate(),
                ),
        );
    }
    card.child(
        col()
            .key("usage-cp-detail-chart")
            .w_full()
            .mt(8.0)
            .gap(4.0)
            .child(bars)
            .child(labels_row),
    )
}

fn sum_breakdown(cached: &[f32], uncached: &[f32], output: &[f32], len: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(len);
    for index in 0..len {
        let value = cached.get(index).copied().unwrap_or(0.0)
            + uncached.get(index).copied().unwrap_or(0.0)
            + output.get(index).copied().unwrap_or(0.0);
        out.push(value);
    }
    out
}

fn cp_health_section(s: &AppState, t: &ZCodeTokens, k: &Kit, snapshot: &Value) -> El {
    let ty = t.typography();
    let zh = is_zh(s);
    let palette = chart_palette(t);
    let header = row()
        .key("usage-cp-health-header")
        .w_full()
        .items_center()
        .justify_between()
        .gap(12.0)
        .flex_wrap()
        .child(
            text(loc(s, "系统健康度", "System health"))
                .key("usage-cp-health-title")
                .font(ty.lg)
                .color(t.foreground),
        )
        .child(
            text(loc(s, "近 7 日", "Last 7 days"))
                .key("usage-cp-health-range")
                .font(ty.sm)
                .color(t.foreground_subtle),
        );
    let health = snapshot.get("health");
    let x_values: Vec<Value> = health
        .map(|value| field_arr(value, "xTime").to_vec())
        .unwrap_or_default();
    let pro = health
        .map(|value| values_f32(value, "proMaxDecodeSpeed"))
        .unwrap_or_default();
    let lite = health
        .map(|value| values_f32(value, "liteDecodeSpeed"))
        .unwrap_or_default();
    let max_value = pro
        .iter()
        .chain(lite.iter())
        .copied()
        .filter(|value| value.is_finite())
        .fold(0.0f32, f32::max);
    let mut card = col()
        .key("usage-cp-health-card")
        .w_full()
        .radius(12.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .padding(16.0)
        .gap(10.0);
    if x_values.is_empty() || max_value <= 0.0 {
        card = card.child(usage_empty_inner(
            s,
            "usage-cp-health-empty",
            &loc(s, "还没有可展示的数据", "No usage data yet"),
            &loc(
                s,
                "当前区间暂无可展示的用量数据。",
                "The selected range has no usage data yet.",
            ),
            t,
        ));
    } else {
        let labels: Vec<String> = x_values
            .iter()
            .map(|value| x_axis_label(value, "day", zh))
            .collect();
        let pro_name = loc(
            s,
            "Max&Pro 高峰期平均 Decode 速度",
            "Max&Pro peak average decode speed",
        );
        let lite_name = loc(
            s,
            "Lite 高峰期平均 Decode 速度",
            "Lite peak average decode speed",
        );
        let mut chart = LineChart::new("usage-cp-health-chart")
            .label(loc(s, "系统健康度", "System health"))
            .labels(labels)
            .height(230.0)
            .format(move |value| fmt_chart_value(value as f64, zh));
        chart = chart.series_colored(pro_name, pro, palette[0]);
        chart = chart.series_colored(lite_name, lite, palette[1]);
        card = card.child(
            text("tokens/s")
                .key("usage-cp-health-unit")
                .font(ty.xs)
                .color(t.foreground_subtle),
        );
        card = card.child(chart.build(k));
    }
    col()
        .key("usage-cp-health")
        .w_full()
        .gap(12.0)
        .child(header)
        .child(card)
}
