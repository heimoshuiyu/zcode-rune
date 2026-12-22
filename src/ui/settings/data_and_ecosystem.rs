//! M3 Data & Stats settings sections and ecosystem modal views.
//!
//! Covers DataSync, Usage, Projects, Worktrees, Archives, Shares plus the
//! Automations/Workflows/Off-Peak, Plugin Store, Bots, and Share modals.

use std::collections::{HashMap, HashSet};

use rune::{Color, Cursor, El, Key, KeyEvent, TextEdit, Tx, col, el, row, text};
use rune_kit::{Kit, TextInput};
use serde_json::{Value, json};

use super::{
    BadgeTone, badge, card, empty_box, error_box, host_only_box, icon_btn, is_zh, loading_box, loc,
    pill_btn, progress_bar, section_header, setting_row, toggle_btn,
};
use crate::icons;
use crate::m3_state::{AutomationsTab, SettingsSection, StoreTab};
use crate::state::AppState;
use crate::theme::ZCodeTokens;

// ── JSON / loading helpers ──────────────────────────────────────────────────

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

#[allow(dead_code)]
fn field_f64(value: &Value, key: &str) -> f64 {
    value
        .get(key)
        .and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_i64().map(|n| n as f64))
                .or_else(|| v.as_u64().map(|n| n as f64))
        })
        .unwrap_or(0.0)
}

fn field_arr<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn m3_loading(s: &AppState, keys: &[&str]) -> bool {
    keys.iter().any(|key| s.m3_is_loading(key))
}

fn m3_error(s: &AppState, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| s.m3_error(key).map(str::to_string))
}

fn notice_row(s: &AppState, t: &ZCodeTokens, key: &str, notice: &str) -> Option<El> {
    if notice.trim().is_empty() {
        return None;
    }
    let ty = t.typography();
    Some(
        row()
            .key(key.to_string())
            .w_full()
            .items_center()
            .gap(8.0)
            .child(badge(&loc(s, "提示", "Notice"), BadgeTone::Success, t))
            .child(
                text(notice.to_string())
                    .font(ty.sm)
                    .color(t.foreground_subtle)
                    .wrap()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            ),
    )
}

fn status_notice_row(s: &AppState, t: &ZCodeTokens, key: &str) -> Option<El> {
    let notice = s.m3.status_notice.as_deref()?;
    notice_row(s, t, key, notice)
}

fn tone_for_status(status: &str) -> BadgeTone {
    let lower = status.to_ascii_lowercase();
    if lower.contains("error")
        || lower.contains("fail")
        || lower.contains("offline")
        || lower.contains("revoked")
        || lower.contains("stopped")
        || lower.contains("expired")
    {
        BadgeTone::Danger
    } else if lower.contains("pending")
        || lower.contains("wait")
        || lower.contains("warn")
        || lower.contains("blocked")
        || lower.contains("provision")
    {
        BadgeTone::Warning
    } else if lower.contains("active")
        || lower.contains("ok")
        || lower.contains("success")
        || lower.contains("online")
        || lower.contains("running")
        || lower.contains("connected")
        || lower.contains("synced")
        || lower.contains("ready")
    {
        BadgeTone::Success
    } else {
        BadgeTone::Neutral
    }
}

#[allow(dead_code)]
fn fmt_u64(value: u64) -> String {
    let raw = value.to_string();
    let mut out = String::new();
    for (idx, ch) in raw.chars().enumerate() {
        if idx > 0 && (raw.len() - idx) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[allow(dead_code)]
fn fmt_f64(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    if (value.fract()).abs() < 0.001 {
        fmt_u64(value.max(0.0).round() as u64)
    } else {
        format!("{:.2}", value)
    }
}

#[allow(dead_code)]
fn fmt_cost(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        return "$0.00".to_string();
    }
    if value >= 1.0 {
        format!("${:.2}", value)
    } else {
        format!("${:.4}", value)
    }
}

fn fmt_bytes(value: u64) -> String {
    if value >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", value as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if value >= 1024 * 1024 {
        format!("{:.1} MB", value as f64 / (1024.0 * 1024.0))
    } else if value >= 1024 {
        format!("{:.1} KB", value as f64 / 1024.0)
    } else {
        format!("{} B", value)
    }
}

fn dir_basename(path: &str) -> String {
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

fn m3_input(
    edit: &TextEdit,
    key: &str,
    placeholder: &str,
    secure: bool,
    t: &ZCodeTokens,
    k: &Kit,
    on_edit: impl for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + 'static,
    on_escape: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let ty = t.typography();
    let mut builder = TextInput::new(edit)
        .plain()
        .width(None)
        .placeholder(placeholder.to_string())
        .text_style(ty.sm)
        .on_edit(on_edit)
        .on_key_preview(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                on_escape(s, tx);
                return true;
            }
            false
        });
    if secure {
        builder = builder.secure();
    }
    let input = builder.build(k).key(key);
    row()
        .key(format!("{}-shell", key))
        .w_full()
        .h(32.0)
        .items_center()
        .px(10.0)
        .radius(8.0)
        .border(0.5, t.input_border)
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

fn m3_search_input(
    edit: &TextEdit,
    key: &str,
    placeholder: &str,
    t: &ZCodeTokens,
    k: &Kit,
    on_edit: impl for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + 'static,
    on_escape: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let input = m3_input(edit, key, placeholder, false, t, k, on_edit, on_escape);
    row()
        .key(format!("{}-search", key))
        .w_full()
        .items_center()
        .gap(6.0)
        .child(icons::icon_el(&icons::SEARCH, 14.0, t.foreground_subtle))
        .child(
            row()
                .key(format!("{}-search-slot", key))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(input),
        )
}

#[allow(dead_code)]
fn stat_col(label: &str, value: String, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(label.to_string())
                .font(ty.xs)
                .color(t.foreground_subtle)
                .truncate(),
        )
        .child(
            text(value)
                .font(ty.base_medium)
                .color(t.foreground)
                .nowrap(),
        )
}

// ── SettingsSection data views ──────────────────────────────────────────────

pub fn view(section: SettingsSection, s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    match section {
        SettingsSection::DataSync => data_sync_view(s, t, k),
        SettingsSection::Usage => super::usage::view(s, t, k),
        SettingsSection::Projects => projects_view(s, t, k),
        SettingsSection::Worktrees => worktrees_view(s, t, k),
        SettingsSection::Archives => archives_view(s, t, k),
        SettingsSection::Shares => shares_view(s, t, k),
        other => col()
            .key("m3-section-fallback")
            .w_full()
            .gap(12.0)
            .child(section_header(
                other.label(is_zh(s)),
                &loc(
                    s,
                    "此设置页暂未实现。",
                    "This settings section is not implemented here.",
                ),
                t,
            ))
            .child(empty_box(
                &loc(s, "暂无内容", "Nothing here yet"),
                &loc(
                    s,
                    "请选择其他设置分类。",
                    "Choose another settings section.",
                ),
                t,
            )),
    }
}

fn data_sync_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let title = loc(s, "数据同步", "Data Sync");
    let subtitle = loc(
        s,
        "查看同步设备、数据类型与开通状态。",
        "Review synced devices, data categories, and provisioning status.",
    );
    let keys = ["sync", "sync.status"];
    let data = s.m3_get("sync");
    let body = if m3_loading(s, &keys) && data.is_none() {
        loading_box(&loc(s, "正在加载同步状态…", "Loading sync status…"), t, k)
    } else if let Some(err) = m3_error(s, &keys) {
        error_box(&err, t)
    } else if let Some(value) = data {
        if !field_bool(value, "available", true) {
            host_only_box(s, "数据同步", "Data Sync", t)
        } else {
            let devices = field_arr(value, "devices");
            let categories = field_arr(value, "categories");
            let provisioning = field_arr(value, "provisioning");
            let mut root = col().key("m3-data-sync-body").w_full().gap(12.0);

            let mut dev_card = card(t).child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(
                        text(loc(s, "设备", "Devices"))
                            .font(ty.sm_medium)
                            .color(t.foreground)
                            .grow(1.0),
                    )
                    .child(icon_btn(
                        "m3-sync-refresh",
                        &icons::REFRESH_CW,
                        &loc(s, "刷新同步状态", "Refresh sync status"),
                        |s: &mut AppState, tx: &mut Tx| {
                            tx.instant();
                            s.m3_rpc("sync.status", json!({}));
                        },
                        t,
                    )),
            );
            if devices.is_empty() {
                dev_card = dev_card.child(
                    text(loc(s, "暂无同步设备", "No synced devices"))
                        .font(ty.sm)
                        .color(t.foreground_subtle),
                );
            }
            for device in devices {
                let id = field_str(device, "id");
                let name = field_str(device, "name");
                let status = field_str(device, "status");
                let last = field_time(device, "lastSyncAt");
                let mut line = row()
                    .key(format!("m3-sync-device-{}", id))
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .py(4.0)
                    .child(
                        text(if name.is_empty() { id } else { name }.to_string())
                            .font(ty.sm)
                            .color(t.foreground)
                            .truncate()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    );
                if !status.is_empty() {
                    line = line.child(badge(status, tone_for_status(status), t));
                }
                if !last.is_empty() {
                    line = line.child(
                        text(last.to_string())
                            .font(ty.xs)
                            .color(t.foreground_subtle),
                    );
                }
                dev_card = dev_card.child(line);
            }
            root = root.child(dev_card);

            let mut cat_card = card(t).child(
                text(loc(s, "同步数据分类", "Data categories"))
                    .font(ty.sm_medium)
                    .color(t.foreground),
            );
            if categories.is_empty() {
                cat_card = cat_card.child(
                    text(loc(s, "暂无同步分类", "No sync categories"))
                        .font(ty.sm)
                        .color(t.foreground_subtle),
                );
            }
            for category in categories {
                let id = field_str(category, "id");
                let name = field_str(category, "name");
                let count = field_u64(category, "count");
                let status = field_str(category, "status");
                let mut line = row()
                    .key(format!("m3-sync-category-{}", id))
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .py(4.0)
                    .child(
                        text(if name.is_empty() { id } else { name }.to_string())
                            .font(ty.sm)
                            .color(t.foreground)
                            .truncate()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    )
                    .child(
                        text(format!("{}", count))
                            .font(ty.mono_sm)
                            .color(t.foreground_subtle),
                    );
                if !status.is_empty() {
                    line = line.child(badge(status, tone_for_status(status), t));
                }
                cat_card = cat_card.child(line);
            }
            root = root.child(cat_card);

            let mut prov_card = card(t).child(
                text(loc(s, "服务开通状态", "Provisioning"))
                    .font(ty.sm_medium)
                    .color(t.foreground),
            );
            if provisioning.is_empty() {
                prov_card = prov_card.child(
                    text(loc(s, "暂无开通记录", "No provisioning records"))
                        .font(ty.sm)
                        .color(t.foreground_subtle),
                );
            }
            for item in provisioning {
                let provider = field_str(item, "providerId");
                let status = field_str(item, "status");
                let error = field_str(item, "error");
                let mut line = row()
                    .key(format!("m3-sync-provision-{}", provider))
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .py(4.0)
                    .child(
                        text(if provider.is_empty() {
                            loc(s, "未知服务", "Unknown provider")
                        } else {
                            provider.to_string()
                        })
                        .font(ty.sm)
                        .color(t.foreground)
                        .truncate()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                    );
                if !status.is_empty() {
                    line = line.child(badge(status, tone_for_status(status), t));
                }
                if !error.is_empty() {
                    line = line.child(
                        text(error.to_string())
                            .font(ty.xs)
                            .color(t.destructive)
                            .truncate()
                            .max_w(180.0),
                    );
                }
                prov_card = prov_card.child(line);
            }
            root = root.child(prov_card);
            root
        }
    } else {
        empty_box(
            &loc(s, "暂无同步数据", "No sync data yet"),
            &loc(
                s,
                "点击刷新获取当前同步状态。",
                "Refresh to load the current sync status.",
            ),
            t,
        )
    };
    col()
        .key("m3-section-data-sync")
        .w_full()
        .gap(14.0)
        .child(section_header(&title, &subtitle, t))
        .child(body)
}

#[allow(dead_code)]
fn usage_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let title = loc(s, "用量统计", "Usage");
    let subtitle = loc(
        s,
        "查看应用用量与 Coding Plan 配额。",
        "Review app usage and Coding Plan quota.",
    );
    let keys = ["usage", "usage.get"];
    let data = s.m3_get("usage");
    let mut root = col()
        .key("m3-section-usage")
        .w_full()
        .gap(14.0)
        .child(section_header(&title, &subtitle, t))
        .child(row().w_full().justify_end().child(icon_btn(
            "m3-usage-refresh",
            &icons::REFRESH_CW,
            &loc(s, "刷新用量", "Refresh usage"),
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.m3_rpc("usage.get", json!({"rangeDays": 30}));
            },
            t,
        )));
    if m3_loading(s, &keys) && data.is_none() {
        return root.child(loading_box(
            &loc(s, "正在加载用量…", "Loading usage…"),
            t,
            k,
        ));
    }
    if let Some(err) = m3_error(s, &keys) {
        root = root.child(error_box(&err, t));
    }
    let Some(value) = data else {
        return root.child(empty_box(
            &loc(s, "暂无用量数据", "No usage data yet"),
            &loc(s, "点击刷新加载用量统计。", "Refresh to load usage."),
            t,
        ));
    };
    if !field_bool(value, "available", true) {
        return root.child(host_only_box(s, "用量统计", "Usage", t));
    }

    let plan = value.get("codingPlan");
    let plan_available = plan.is_some_and(|p| field_bool(p, "available", true));
    let plan_card = if plan_available {
        let Some(p) = plan else {
            return root;
        };
        let plan_name = field_str(p, "planName");
        let status = field_str(p, "status");
        let total = field_f64(p, "creditsTotal");
        let remaining = field_f64(p, "creditsRemaining");
        let used_pct = if p.get("quotaUsedPct").is_some() {
            field_f64(p, "quotaUsedPct")
        } else if total > 0.0 {
            ((total - remaining) / total * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        let ratio = (used_pct / 100.0).clamp(0.0, 1.0) as f32;
        let reset_at = field_time(p, "resetAt");
        let tps = field_f64(p, "tps");
        let entitlements = field_arr(p, "entitlements");
        let mut c = card(t).child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text(loc(s, "Coding Plan", "Coding Plan"))
                        .font(ty.sm_medium)
                        .color(t.foreground)
                        .grow(1.0),
                )
                .child(if status.is_empty() {
                    el()
                } else {
                    badge(status, tone_for_status(status), t)
                }),
        );
        c = c.child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text(if plan_name.is_empty() {
                        loc(s, "当前套餐", "Current plan")
                    } else {
                        plan_name.to_string()
                    })
                    .font(ty.base_medium)
                    .color(t.foreground)
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
                )
                .child(
                    text(format!("{:.0}%", used_pct))
                        .font(ty.xs_medium)
                        .color(t.foreground_subtle),
                ),
        );
        c = c.child(progress_bar(ratio, t));
        let mut meta = row().w_full().items_center().gap(12.0).child(
            text(format!(
                "{}: {} / {}",
                loc(s, "剩余额度", "Credits remaining"),
                fmt_f64(remaining),
                fmt_f64(total)
            ))
            .font(ty.sm)
            .color(t.foreground_subtle),
        );
        if tps > 0.0 {
            meta = meta.child(
                text(format!("{:.1} TPS", tps))
                    .font(ty.mono_sm)
                    .color(t.foreground_subtle),
            );
        }
        if !reset_at.is_empty() {
            meta = meta.child(
                text(format!("{}: {}", loc(s, "重置", "Reset"), reset_at))
                    .font(ty.xs)
                    .color(t.foreground_subtle),
            );
        }
        c = c.child(meta);
        if !entitlements.is_empty() {
            let mut tags = row().w_full().items_center().gap(6.0).flex_wrap();
            for ent in entitlements {
                if let Some(label) = ent.as_str() {
                    if !label.trim().is_empty() {
                        tags = tags.child(badge(label, BadgeTone::Neutral, t));
                    }
                }
            }
            c = c.child(tags);
        }
        c
    } else {
        card(t).child(
            text(loc(
                s,
                "Coding Plan 当前不可用",
                "Coding Plan is unavailable",
            ))
            .font(ty.sm)
            .color(t.foreground_subtle),
        )
    };
    root = root.child(plan_card);

    let app = value.get("app");
    let total_requests = app.map(|a| field_u64(a, "totalRequests")).unwrap_or(0);
    let total_input = app.map(|a| field_u64(a, "totalInputTokens")).unwrap_or(0);
    let total_output = app.map(|a| field_u64(a, "totalOutputTokens")).unwrap_or(0);
    let total_cost = app.map(|a| field_f64(a, "totalCostUsd")).unwrap_or(0.0);
    let mut usage_card = card(t).child(
        text(loc(s, "应用用量", "App usage"))
            .font(ty.sm_medium)
            .color(t.foreground),
    );
    usage_card = usage_card.child(
        row()
            .w_full()
            .gap(12.0)
            .child(stat_col(
                &loc(s, "请求数", "Requests"),
                fmt_u64(total_requests),
                t,
            ))
            .child(stat_col(
                &loc(s, "输入 Tokens", "Input tokens"),
                fmt_u64(total_input),
                t,
            ))
            .child(stat_col(
                &loc(s, "输出 Tokens", "Output tokens"),
                fmt_u64(total_output),
                t,
            ))
            .child(stat_col(&loc(s, "费用", "Cost"), fmt_cost(total_cost), t)),
    );
    root = root.child(usage_card);

    let by_model = app.map(|a| field_arr(a, "byModel")).unwrap_or(&[]);
    let model_card = if by_model.is_empty() {
        card(t).child(
            text(loc(s, "暂无按模型统计", "No per-model usage yet"))
                .font(ty.sm)
                .color(t.foreground_subtle),
        )
    } else {
        let mut list = card(t)
            .child(
                text(loc(s, "按模型", "By model"))
                    .font(ty.sm_medium)
                    .color(t.foreground),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .px(4.0)
                    .child(
                        text(loc(s, "模型", "Model"))
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .grow(1.0),
                    )
                    .child(
                        text(loc(s, "请求", "Req"))
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .w(56.0),
                    )
                    .child(
                        text("Tokens".to_string())
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .w(76.0),
                    )
                    .child(
                        text(loc(s, "费用", "Cost"))
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .w(64.0),
                    ),
            );
        for (idx, model) in by_model.iter().enumerate() {
            let name = field_str(model, "model");
            list = list.child(
                row()
                    .key(format!("m3-usage-model-{}", idx))
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .py(2.0)
                    .px(4.0)
                    .child(
                        text(if name.is_empty() { "-" } else { name }.to_string())
                            .font(ty.sm)
                            .color(t.foreground)
                            .truncate()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    )
                    .child(
                        text(fmt_u64(field_u64(model, "requests")))
                            .font(ty.mono_sm)
                            .color(t.foreground_subtle)
                            .w(56.0),
                    )
                    .child(
                        text(fmt_u64(field_u64(model, "tokens")))
                            .font(ty.mono_sm)
                            .color(t.foreground_subtle)
                            .w(76.0),
                    )
                    .child(
                        text(fmt_cost(field_f64(model, "costUsd")))
                            .font(ty.mono_sm)
                            .color(t.foreground_subtle)
                            .w(64.0),
                    ),
            );
        }
        list
    };
    root = root.child(model_card);

    let daily = app.map(|a| field_arr(a, "daily")).unwrap_or(&[]);
    let requests_unit = loc(s, "请求", "requests");
    let daily_card = if daily.is_empty() {
        card(t).child(
            text(loc(s, "暂无每日趋势", "No daily activity"))
                .font(ty.sm)
                .color(t.foreground_subtle),
        )
    } else {
        let recent: Vec<&Value> = daily
            .iter()
            .rev()
            .take(30)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let max_value = recent
            .iter()
            .map(|day| field_u64(day, "tokens").max(field_u64(day, "requests")))
            .max()
            .unwrap_or(0)
            .max(1) as f64;
        let mut bars = row()
            .key("m3-usage-daily-bars")
            .w_full()
            .h(72.0)
            .items_end()
            .gap(2.0);
        for (idx, day) in recent.iter().enumerate() {
            let date = field_str(day, "date");
            let tokens = field_u64(day, "tokens");
            let requests = field_u64(day, "requests");
            let height = (((tokens.max(requests) as f64) / max_value) * 64.0).max(2.0) as f32;
            bars = bars.child(
                col()
                    .key(format!("m3-usage-bar-col-{}-{}", idx, date))
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .justify_end()
                    .child(
                        el().key(format!("m3-usage-bar-{}-{}", idx, date))
                            .w_full()
                            .h(height)
                            .radius(2.0)
                            .fill(t.brand)
                            .label(format!(
                                "{} · {} tokens · {} {}",
                                date, tokens, requests, requests_unit
                            )),
                    ),
            );
        }
        let first_date = field_str(recent[0], "date").to_string();
        let last_date = field_str(recent[recent.len() - 1], "date").to_string();
        card(t)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .child(
                        text(loc(s, "每日趋势", "Daily activity"))
                            .font(ty.sm_medium)
                            .color(t.foreground)
                            .grow(1.0),
                    )
                    .child(
                        text(loc(s, "最近 30 天", "Last 30 days"))
                            .font(ty.xs)
                            .color(t.foreground_subtle),
                    ),
            )
            .child(bars)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(text(first_date).font(ty.xs).color(t.foreground_subtle))
                    .child(text(last_date).font(ty.xs).color(t.foreground_subtle)),
            )
    };
    root.child(daily_card)
}

fn projects_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let title = loc(s, "项目管理", "Projects");
    let subtitle = loc(
        s,
        "管理已添加的项目、占用统计与清理操作。",
        "Manage projects, measure their storage, and clean up data.",
    );
    let query = s.m3.project_search.text.trim().to_ascii_lowercase();
    let mut root = col()
        .key("m3-section-projects")
        .w_full()
        .gap(14.0)
        .child(section_header(&title, &subtitle, t));
    let mut search_row = row().w_full().items_center().gap(8.0);
    search_row = search_row.child(row().grow(1.0).shrink().min_w(0.0).child(m3_search_input(
        &s.m3.project_search,
        "m3-projects-search",
        &loc(s, "搜索项目…", "Search projects…"),
        t,
        k,
        |s: &mut AppState| &mut s.m3.project_search,
        |s: &mut AppState, tx: &mut Tx| {
            if s.m3.project_search.text.is_empty() {
                s.settings_open = false;
                s.m3.settings_search.clear();
                tx.instant();
                tx.focus_when_shown("composer-input", false);
            } else {
                s.m3.project_search.clear();
                tx.instant();
            }
        },
    )));
    search_row = search_row.child(icon_btn(
        "m3-projects-refresh",
        &icons::REFRESH_CW,
        &loc(s, "刷新项目", "Refresh projects"),
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            let _ = s.request_projects_list(false);
        },
        t,
    ));
    root = root.child(search_row);

    let filtered: Vec<&crate::protocol::ProjectSummary> = s
        .projects
        .iter()
        .filter(|project| !project.deleted)
        .filter(|project| {
            if query.is_empty() {
                return true;
            }
            project.name.to_ascii_lowercase().contains(&query)
                || project
                    .primary_root
                    .as_deref()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .contains(&query)
                || project
                    .roots
                    .iter()
                    .any(|root| root.root_path.to_ascii_lowercase().contains(&query))
        })
        .collect();

    if filtered.is_empty() {
        root = root.child(empty_box(
            &loc(s, "暂无项目", "No projects"),
            &loc(
                s,
                "打开或添加项目后会显示在这里。",
                "Projects you open or add will appear here.",
            ),
            t,
        ));
    } else {
        let project_sizes = s.m3_get("projectSizes");
        let mut list = col().key("m3-projects-list").w_full().gap(10.0);
        for project in filtered {
            let id = project.id.clone();
            let name = project.name.clone();
            let root_text = project
                .primary_root
                .clone()
                .or_else(|| project.roots.first().map(|r| r.root_path.clone()))
                .unwrap_or_default();
            let session_count = project.session_count.max(0) as u64;
            let measured_size = project_sizes
                .and_then(|sizes| sizes.get(id.as_str()))
                .and_then(Value::as_u64);
            let mut head_row = row()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(
                    text(name)
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .truncate()
                        .shrink()
                        .min_w(0.0),
                )
                .child(badge(
                    &format!("{} sessions", session_count),
                    BadgeTone::Neutral,
                    t,
                ));
            if let Some(size) = measured_size {
                head_row = head_row.child(badge(&fmt_bytes(size), BadgeTone::Neutral, t));
            }
            let mut head_col = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(head_row);
            if !root_text.trim().is_empty() {
                head_col = head_col.child(
                    text(root_text)
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .truncate()
                        .w_full(),
                );
            }
            let measure_key = format!("m3-project-measure-{}", id);
            let remove_key = format!("m3-project-remove-{}", id);
            let purge_key = format!("m3-project-purge-{}", id);
            let measure_id = id.clone();
            let remove_id = id.clone();
            let purge_id = id.clone();
            let confirm_tag = format!("project-purge:{}", id);
            let confirming = s.m3.confirm_delete_key.as_deref() == Some(confirm_tag.as_str());
            let purge_label = if confirming {
                loc(s, "确认清除数据", "Confirm purge")
            } else {
                loc(s, "清除数据", "Purge data")
            };
            let row_el = row()
                .key(format!("m3-project-{}", id))
                .w_full()
                .items_center()
                .gap(8.0)
                .child(head_col)
                .child(pill_btn(
                    &measure_key,
                    &loc(s, "测量", "Measure"),
                    false,
                    false,
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        tx.instant();
                        s.m3_rpc(
                            "projects.manage",
                            json!({"action": "measure", "projectId": measure_id}),
                        );
                    },
                    t,
                ))
                .child(pill_btn(
                    &remove_key,
                    &loc(s, "移除", "Remove"),
                    false,
                    false,
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        tx.instant();
                        let _ = s.request_project_remove(&remove_id, false);
                        s.m3.confirm_delete_key = None;
                    },
                    t,
                ))
                .child(pill_btn(
                    &purge_key,
                    &purge_label,
                    confirming,
                    false,
                    true,
                    move |s: &mut AppState, tx: &mut Tx| {
                        tx.instant();
                        if s.m3.confirm_delete_key.as_deref() == Some(confirm_tag.as_str()) {
                            let _ = s.request_project_remove(&purge_id, true);
                            s.m3.confirm_delete_key = None;
                        } else {
                            s.m3.confirm_delete_key = Some(confirm_tag.clone());
                        }
                    },
                    t,
                ));
            list = list.child(card(t).child(row_el));
        }
        root = root.child(list);
    }
    root
}

fn worktrees_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let title = loc(s, "Worktrees", "Worktrees");
    let subtitle = loc(
        s,
        "管理由任务创建的 Git worktree 与磁盘占用。",
        "Manage task-created Git worktrees and their disk usage.",
    );
    let keys = [
        "worktrees",
        "worktrees.list",
        "worktrees.prune",
        "worktrees.remove",
    ];
    let data = s.m3_get("worktrees");
    let mut root = col()
        .key("m3-section-worktrees")
        .w_full()
        .gap(14.0)
        .child(section_header(&title, &subtitle, t));
    let mut actions = row().w_full().items_center().justify_end().gap(8.0);
    actions = actions.child(pill_btn(
        "m3-worktrees-refresh",
        &loc(s, "刷新", "Refresh"),
        false,
        false,
        false,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.m3_rpc("worktrees.list", json!({}));
        },
        t,
    ));
    actions = actions.child(pill_btn(
        "m3-worktrees-prune",
        &loc(s, "清理失效工作树", "Prune stale"),
        false,
        true,
        false,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.m3_rpc("worktrees.prune", json!({}));
        },
        t,
    ));
    root = root.child(actions);
    if let Some(err) = m3_error(s, &keys) {
        root = root.child(error_box(&err, t));
    }
    if m3_loading(s, &keys) && data.is_none() {
        return root.child(loading_box(
            &loc(s, "正在加载工作树…", "Loading worktrees…"),
            t,
            k,
        ));
    }
    let Some(value) = data else {
        return root.child(empty_box(
            &loc(s, "暂无工作树", "No worktrees"),
            &loc(
                s,
                "任务创建的工作树会显示在这里。",
                "Worktrees created by tasks will appear here.",
            ),
            t,
        ));
    };
    if !field_bool(value, "available", true) {
        return root.child(host_only_box(s, "工作树", "Worktrees", t));
    }
    let worktrees = field_arr(value, "worktrees");
    if worktrees.is_empty() {
        return root.child(empty_box(
            &loc(s, "暂无工作树", "No worktrees"),
            &loc(
                s,
                "任务创建的工作树会显示在这里。",
                "Worktrees created by tasks will appear here.",
            ),
            t,
        ));
    }
    let mut list = col().key("m3-worktrees-list").w_full().gap(10.0);
    for item in worktrees {
        let path = field_str(item, "path").to_string();
        let id = field_str(item, "id");
        let branch = field_str(item, "branch");
        let project_name = field_str(item, "projectName");
        let task_title = field_str(item, "taskTitle");
        let status = field_str(item, "status");
        let size = field_u64(item, "sizeBytes");
        let label = if !task_title.is_empty() {
            task_title.to_string()
        } else if !project_name.is_empty() {
            project_name.to_string()
        } else if !branch.is_empty() {
            branch.to_string()
        } else {
            dir_basename(&path)
        };
        let info = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(2.0)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(6.0)
                    .child(
                        text(label)
                            .font(ty.base_medium)
                            .color(t.foreground)
                            .truncate()
                            .shrink()
                            .min_w(0.0),
                    )
                    .child(
                        text(if branch.is_empty() {
                            loc(s, "无分支", "No branch")
                        } else {
                            branch.to_string()
                        })
                        .font(ty.xs)
                        .color(t.foreground_subtle),
                    ),
            )
            .child(
                text(path.clone())
                    .font(ty.xs)
                    .color(t.foreground_subtle)
                    .truncate()
                    .w_full(),
            );
        let mut meta = row().items_center().gap(6.0);
        if size > 0 {
            meta = meta.child(badge(&fmt_bytes(size), BadgeTone::Neutral, t));
        }
        if !status.is_empty() {
            meta = meta.child(badge(status, tone_for_status(status), t));
        }
        let remove_path = path.clone();
        let confirm_tag = format!("worktree:{}", path);
        let confirming = s.m3.confirm_delete_key.as_deref() == Some(confirm_tag.as_str());
        let remove_label = if confirming {
            loc(s, "确认移除", "Confirm remove")
        } else {
            loc(s, "移除", "Remove")
        };
        let row_el = row()
            .key(format!("m3-worktree-{}", id))
            .w_full()
            .items_center()
            .gap(8.0)
            .child(info)
            .child(meta)
            .child(pill_btn(
                &format!("m3-worktree-remove-{}", id),
                &remove_label,
                confirming,
                false,
                true,
                move |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    if s.m3.confirm_delete_key.as_deref() == Some(confirm_tag.as_str()) {
                        s.m3_rpc(
                            "worktrees.remove",
                            json!({"path": remove_path, "force": false}),
                        );
                        s.m3.confirm_delete_key = None;
                    } else {
                        s.m3.confirm_delete_key = Some(confirm_tag.clone());
                    }
                },
                t,
            ));
        list = list.child(card(t).child(row_el));
    }
    root.child(list)
}

#[derive(Clone)]
struct ArchiveTask {
    session_id: String,
    title: String,
    updated_at: i64,
    created_at: i64,
}

#[derive(Clone)]
struct ArchiveGroup {
    key: String,
    name: String,
    tasks: Vec<ArchiveTask>,
}

fn archive_menu_open(s: &AppState, menu: &str) -> bool {
    s.m3.data
        .get("archiveMenu")
        .and_then(Value::as_str)
        .is_some_and(|value| value == menu)
}

fn archive_sort(s: &AppState) -> &'static str {
    match s.m3.data.get("archiveSort").and_then(Value::as_str) {
        Some("created") => "created",
        _ => "updated",
    }
}

fn archive_project_filter(s: &AppState) -> String {
    s.m3.data
        .get("archiveProject")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or("all")
        .to_string()
}

fn archive_days(s: &AppState) -> u32 {
    let days = s.official_u64("taskAutoArchiveOlderThanDays", 30);
    if days == 0 {
        30
    } else {
        days.min(u32::MAX as u64) as u32
    }
}

fn archive_days_label(s: &AppState, days: u32) -> String {
    loc(
        s,
        &format!("{} 天后归档", days),
        &format!("Archive after {} days", days),
    )
}

fn archive_group_expanded(s: &AppState, key: &str) -> bool {
    s.m3.data
        .get("archiveExpanded")
        .and_then(Value::as_object)
        .and_then(|map| map.get(key))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn archive_toggle_group(s: &mut AppState, key: &str) {
    let mut map =
        s.m3.data
            .get("archiveExpanded")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
    let next = !map.get(key).and_then(Value::as_bool).unwrap_or(false);
    map.insert(key.to_string(), Value::Bool(next));
    s.m3.data
        .insert("archiveExpanded".to_string(), Value::Object(map));
}

fn archive_group_limit(s: &AppState, key: &str) -> usize {
    s.m3.data
        .get("archiveLimits")
        .and_then(Value::as_object)
        .and_then(|map| map.get(key))
        .and_then(Value::as_u64)
        .map(|value| value as usize)
        .unwrap_or(50)
        .max(1)
}

fn archive_show_more(s: &mut AppState, key: &str) {
    let next = archive_group_limit(s, key).saturating_add(50) as u64;
    let mut map =
        s.m3.data
            .get("archiveLimits")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
    map.insert(key.to_string(), json!(next));
    s.m3.data
        .insert("archiveLimits".to_string(), Value::Object(map));
}

fn archive_confirm_ids(s: &AppState) -> Option<Vec<String>> {
    let value = s.m3.data.get("archiveConfirm")?;
    let ids: Vec<String> = value
        .get("ids")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    if ids.is_empty() { None } else { Some(ids) }
}

fn archive_begin_confirm(s: &mut AppState, ids: Vec<String>) {
    if ids.is_empty() {
        return;
    }
    s.m3.data
        .insert("archiveConfirm".to_string(), json!({"ids": ids}));
}

fn archive_select_trigger(
    s: &AppState,
    key: &str,
    width: f32,
    label: String,
    aria_label: String,
    menu: &str,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let is_open = archive_menu_open(s, menu);
    let menu_id = menu.to_string();
    row()
        .key(key.to_string())
        .h(34.0)
        .w(width)
        .items_center()
        .justify_between()
        .px(10.0)
        .gap(8.0)
        .radius(8.0)
        .fill(t.input)
        .border(
            1.0,
            if is_open {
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
        .label(format!("{}: {}", aria_label, label))
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            let current =
                s.m3.data
                    .get("archiveMenu")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
            let next = if current == menu_id {
                String::new()
            } else {
                menu_id.clone()
            };
            s.m3.data
                .insert("archiveMenu".to_string(), Value::String(next));
            tx.instant();
        })
        .child(
            text(label)
                .font(ty.sm)
                .color(t.foreground)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(icons::icon_el(
            if is_open {
                &icons::CHEVRON_UP
            } else {
                &icons::CHEVRON_DOWN
            },
            14.0,
            t.foreground_subtle,
        ))
}

fn archive_menu_item(
    key: String,
    label: String,
    selected: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    row()
        .key(key)
        .w_full()
        .h(30.0)
        .items_center()
        .gap(6.0)
        .px(8.0)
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
        .label(label.clone())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            on_press(s, tx);
            s.m3.data
                .insert("archiveMenu".to_string(), Value::String(String::new()));
            tx.instant();
        })
        .child(
            text(label)
                .font(ty.sm)
                .color(t.foreground)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(if selected {
            icons::icon_el(&icons::CHECK, 13.0, t.brand)
        } else {
            el().size(13.0, 13.0)
        })
}

fn archives_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let auto_enabled = s.official_bool("taskAutoArchiveEnabled", false);
    let days = archive_days(s);
    let mut root =
        col().key("m3-section-archives").w_full().gap(18.0).child(
            section_header(&loc(s, "归档管理", "Archives"), "", t).key("m3-archives-header"),
        );

    // Auto-archive preferences: switch + retention dropdown (never disabled while off).
    let days_open = archive_menu_open(s, "days");
    let days_label = archive_days_label(s, days);
    let days_trigger = archive_select_trigger(
        s,
        "archive-auto-archive-days",
        190.0,
        days_label,
        loc(s, "归档保留时长", "Archive retention"),
        "days",
        t,
    );
    let mut days_control = col()
        .key("archive-days-control")
        .items_start()
        .gap(4.0)
        .child(days_trigger);
    if days_open {
        let mut menu = col()
            .key("archive-days-menu")
            .w(190.0)
            .padding(4.0)
            .gap(2.0)
            .radius(8.0)
            .fill(t.popover)
            .border(1.0, t.popover_border);
        for option in [3u32, 7, 14, 30] {
            let option_label = archive_days_label(s, option);
            let option_u64 = option as u64;
            menu = menu.child(archive_menu_item(
                format!("archive-days-option-{}", option),
                option_label,
                days == option,
                move |s: &mut AppState, tx: &mut Tx| {
                    if let Some(existing) = s.official_settings.as_object_mut() {
                        existing.insert(
                            "taskAutoArchiveOlderThanDays".to_string(),
                            json!(option_u64),
                        );
                    }
                    s.patch_shared_settings(json!({"taskAutoArchiveOlderThanDays": option_u64}));
                    tx.instant();
                },
                t,
            ));
        }
        days_control = days_control.child(menu);
    }
    let auto_toggle = toggle_btn(
        "archive-auto-archive-switch",
        auto_enabled,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            let next = !s.official_bool("taskAutoArchiveEnabled", false);
            if let Some(existing) = s.official_settings.as_object_mut() {
                existing.insert("taskAutoArchiveEnabled".to_string(), json!(next));
            }
            s.patch_shared_settings(json!({"taskAutoArchiveEnabled": next}));
        },
        t,
    );
    let pref_card = card(t)
        .key("archive-auto-settings")
        .child(setting_row(
            &loc(s, "自动归档旧会话", "Auto-archive old sessions"),
            &loc(
                s,
                "定时扫描，将最后活动时间超过保留期的会话自动归档；置顶和运行中的会话不受影响。",
                "Periodically archive sessions whose last activity is older than the retention window; pinned and running sessions are never affected.",
            ),
            auto_toggle,
            t,
        ))
        .child(el().key("archive-auto-divider").w_full().h(1.0).fill(t.border))
        .child(setting_row(
            &loc(s, "归档保留时长", "Archive retention"),
            &loc(
                s,
                "会话最后更新时间早于该时长后，才会进入自动归档候选。",
                "A session becomes eligible for auto-archive only after its last update is older than this window.",
            ),
            days_control,
            t,
        ));
    root = root.child(pref_card);

    let archived_all: Vec<&crate::protocol::SessionSummary> = s
        .sessions
        .iter()
        .filter(|session| session.archived)
        .collect();
    let total_archived = archived_all.len();
    let query = s.m3.project_search.text.trim().to_string();
    let query_lower = query.to_ascii_lowercase();
    let sort_value = archive_sort(s);
    let sort_created = sort_value == "created";
    let project_filter = archive_project_filter(s);
    let busy = m3_loading(s, &["sessions", "sessions.list"]);
    let list_error = m3_error(s, &["sessions", "sessions.list"]);

    // Project filter options: all + active projects + removed projects that still own
    // archived sessions + unclassified when archived tasks have no project.
    let mut referenced: HashSet<String> = HashSet::new();
    let mut has_unclassified = false;
    for session in &archived_all {
        match session.project_id.as_deref() {
            Some(id) if !id.trim().is_empty() => {
                referenced.insert(id.to_string());
            }
            _ => has_unclassified = true,
        }
    }
    let mut project_options: Vec<(String, String)> = Vec::new();
    project_options.push(("all".to_string(), loc(s, "所有项目", "All projects")));
    let mut seen_projects: HashSet<String> = HashSet::new();
    for project in &s.projects {
        if project.deleted && !referenced.contains(&project.id) {
            continue;
        }
        seen_projects.insert(project.id.clone());
        let base = if project.name.trim().is_empty() {
            project.id.clone()
        } else {
            project.name.clone()
        };
        let label = if project.deleted {
            format!("{} · {}", base, loc(s, "已移除", "Removed"))
        } else {
            base
        };
        project_options.push((project.id.clone(), label));
    }
    let mut referenced_ids: Vec<String> = referenced.iter().cloned().collect();
    referenced_ids.sort();
    for id in referenced_ids {
        if seen_projects.contains(&id) {
            continue;
        }
        project_options.push((
            id.clone(),
            format!("{} · {}", loc(s, "已移除项目", "Removed project"), id),
        ));
    }
    if has_unclassified {
        project_options.push(("unclassified".to_string(), loc(s, "未归类", "Unclassified")));
    }

    // Filter archived sessions and group by host + project (insertion order preserved).
    let mut groups: Vec<ArchiveGroup> = Vec::new();
    let mut group_index: HashMap<String, usize> = HashMap::new();
    for session in archived_all.iter().copied() {
        let title = if session.title.trim().is_empty() {
            session.session_id.clone()
        } else {
            session.title.clone()
        };
        if !query_lower.is_empty() && !title.to_ascii_lowercase().contains(&query_lower) {
            continue;
        }
        let project_key = session
            .project_id
            .clone()
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| "unclassified".to_string());
        if project_filter != "all" && project_filter != project_key {
            continue;
        }
        let group_key = format!("{}::{}", session.host_id, project_key);
        let project = session
            .project_id
            .as_deref()
            .and_then(|id| s.projects.iter().find(|project| project.id == id));
        let mut name = if project_key == "unclassified" {
            loc(s, "未归类", "Unclassified")
        } else if let Some(project) = project {
            if project.name.trim().is_empty() {
                project_key.clone()
            } else {
                project.name.clone()
            }
        } else {
            loc(s, "已移除项目", "Removed project")
        };
        if project.is_some_and(|project| project.deleted) {
            name = format!("{} · {}", name, loc(s, "已移除", "Removed"));
        }
        let idx = if let Some(&idx) = group_index.get(&group_key) {
            idx
        } else {
            let idx = groups.len();
            group_index.insert(group_key.clone(), idx);
            groups.push(ArchiveGroup {
                key: group_key,
                name,
                tasks: Vec::new(),
            });
            idx
        };
        groups[idx].tasks.push(ArchiveTask {
            session_id: session.session_id.clone(),
            title,
            updated_at: session.updated_at,
            created_at: session.created_at,
        });
    }
    for group in &mut groups {
        group.tasks.sort_by(|left, right| {
            let (left_time, right_time) = if sort_created {
                (left.created_at, right.created_at)
            } else {
                (left.updated_at, right.updated_at)
            };
            right_time
                .cmp(&left_time)
                .then_with(|| left.session_id.cmp(&right.session_id))
        });
    }

    let mut section = col().key("archive-management").w_full().gap(14.0);

    // Header: title + permanently delete all/filtered.
    let all_ids: Vec<String> = groups
        .iter()
        .flat_map(|group| group.tasks.iter().map(|task| task.session_id.clone()))
        .collect();
    let has_rows = !all_ids.is_empty();
    let filter_active = !query_lower.is_empty() || project_filter != "all";
    let delete_all_label = if filter_active {
        loc(s, "永久删除筛选结果", "Permanently delete filtered results")
    } else {
        loc(s, "全部永久删除", "Permanently delete all")
    };
    let delete_all_enabled = !busy && list_error.is_none() && has_rows;
    let delete_all_color = if delete_all_enabled {
        t.destructive
    } else {
        t.foreground_subtlest
    };
    let delete_all_btn = row()
        .key("archive-delete-all")
        .h(32.0)
        .px(10.0)
        .gap(6.0)
        .items_center()
        .justify_center()
        .radius(8.0)
        .fill(if delete_all_enabled {
            t.destructive_surface
        } else {
            Color::TRANSPARENT
        })
        .border(
            1.0,
            if delete_all_enabled {
                t.destructive
            } else {
                t.border
            },
        )
        .hover(if delete_all_enabled {
            t.destructive_surface
        } else {
            Color::TRANSPARENT
        })
        .cursor(if delete_all_enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .focusable(delete_all_enabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(delete_all_label.clone())
        .opacity(if delete_all_enabled { 1.0 } else { 0.6 })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if delete_all_enabled {
                archive_begin_confirm(s, all_ids.clone());
                tx.instant();
            }
        })
        .child(icons::icon_el(&icons::TRASH_2, 14.0, delete_all_color))
        .child(
            text(delete_all_label)
                .font(ty.sm_medium)
                .color(delete_all_color),
        );
    section = section.child(
        row()
            .key("archive-header")
            .w_full()
            .items_center()
            .gap(12.0)
            .flex_wrap()
            .child(
                text(loc(s, "已归档的会话", "Archived sessions"))
                    .key("archive-title")
                    .font(ty.xl)
                    .color(t.foreground)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .child(delete_all_btn),
    );

    // Filters: search + sort dropdown + project dropdown.
    let search_input = m3_search_input(
        &s.m3.project_search,
        "archive-search",
        &loc(s, "搜索已归档会话", "Search archived sessions"),
        t,
        k,
        |s: &mut AppState| &mut s.m3.project_search,
        |s: &mut AppState, tx: &mut Tx| {
            if s.m3.project_search.text.is_empty() {
                s.settings_open = false;
                tx.instant();
                tx.focus_when_shown("composer-input", false);
            } else {
                s.m3.project_search.clear();
                tx.instant();
            }
        },
    );
    let sort_open = archive_menu_open(s, "sort");
    let sort_label = if sort_created {
        loc(s, "创建时间", "Created time")
    } else {
        loc(s, "更新时间", "Updated time")
    };
    let sort_trigger = archive_select_trigger(
        s,
        "archive-sort",
        132.0,
        sort_label,
        loc(s, "排序方式", "Sort by"),
        "sort",
        t,
    );
    let mut sort_control = col()
        .key("archive-sort-control")
        .items_start()
        .gap(4.0)
        .child(sort_trigger);
    if sort_open {
        let mut menu = col()
            .key("archive-sort-menu")
            .w(132.0)
            .padding(4.0)
            .gap(2.0)
            .radius(8.0)
            .fill(t.popover)
            .border(1.0, t.popover_border);
        for (value, label) in [
            ("updated", loc(s, "更新时间", "Updated time")),
            ("created", loc(s, "创建时间", "Created time")),
        ] {
            menu = menu.child(archive_menu_item(
                format!("archive-sort-{}", value),
                label,
                sort_value == value,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.m3.data
                        .insert("archiveSort".to_string(), Value::String(value.to_string()));
                    tx.instant();
                },
                t,
            ));
        }
        sort_control = sort_control.child(menu);
    }
    let sort_group = row()
        .key("archive-sort-group")
        .items_center()
        .gap(6.0)
        .child(
            text(loc(s, "排序方式", "Sort by"))
                .key("archive-sort-label")
                .font(ty.xs)
                .color(t.foreground_subtle),
        )
        .child(sort_control);

    let project_open = archive_menu_open(s, "project");
    let project_label = project_options
        .iter()
        .find(|(value, _)| value == &project_filter)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| loc(s, "所有项目", "All projects"));
    let project_trigger = archive_select_trigger(
        s,
        "archive-project-filter",
        180.0,
        project_label,
        loc(s, "项目", "Project"),
        "project",
        t,
    );
    let mut project_control = col()
        .key("archive-project-control")
        .items_start()
        .gap(4.0)
        .child(project_trigger);
    if project_open {
        let mut menu = col()
            .key("archive-project-menu")
            .w(220.0)
            .padding(4.0)
            .gap(2.0)
            .radius(8.0)
            .fill(t.popover)
            .border(1.0, t.popover_border);
        for (value, label) in &project_options {
            let option_value = value.clone();
            let option_key = if option_value == "all" {
                "archive-project-all".to_string()
            } else {
                format!("archive-project-option-{}", option_value)
            };
            let selected = option_value == project_filter;
            menu = menu.child(archive_menu_item(
                option_key,
                label.clone(),
                selected,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.m3.data.insert(
                        "archiveProject".to_string(),
                        Value::String(option_value.clone()),
                    );
                    tx.instant();
                },
                t,
            ));
        }
        project_control = project_control.child(menu);
    }
    section = section.child(
        row()
            .key("archive-filters")
            .w_full()
            .items_start()
            .gap(8.0)
            .flex_wrap()
            .child(
                row()
                    .key("archive-search-slot")
                    .grow(1.0)
                    .shrink()
                    .min_w(220.0)
                    .items_center()
                    .child(search_input),
            )
            .child(sort_group)
            .child(project_control),
    );

    if let Some(_message) = list_error {
        section = section.child(
            row()
                .key("archive-error")
                .w_full()
                .items_center()
                .gap(8.0)
                .px(12.0)
                .py(8.0)
                .radius(10.0)
                .fill(t.destructive_surface)
                .border(1.0, t.destructive)
                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.destructive))
                .child(
                    text(loc(
                        s,
                        "无法读取归档会话",
                        "Could not load archived sessions",
                    ))
                    .font(ty.sm)
                    .color(t.destructive_surface_foreground)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
                )
                .child(pill_btn(
                    "archive-retry",
                    &loc(s, "重试", "Retry"),
                    false,
                    false,
                    false,
                    |s: &mut AppState, tx: &mut Tx| {
                        tx.instant();
                        let _ = s.request_sessions_list(None, None, true, false);
                    },
                    t,
                )),
        );
    }
    if busy {
        section = section.child(
            text(loc(s, "正在处理…", "Processing…"))
                .key("archive-working")
                .font(ty.xs)
                .color(t.foreground_subtle),
        );
    }
    if let Some(result) = s.m3.data.get("archiveResult") {
        let succeeded = field_u64(result, "succeeded");
        let failed = field_u64(result, "failed");
        let skipped = field_u64(result, "skipped");
        section = section.child(
            text(loc(
                s,
                &format!(
                    "成功 {} 项，失败 {} 项，跳过 {} 项",
                    succeeded, failed, skipped
                ),
                &format!(
                    "Succeeded: {}; failed: {}; skipped: {}",
                    succeeded, failed, skipped
                ),
            ))
            .key("archive-result")
            .font(ty.sm)
            .color(t.foreground_subtle),
        );
    }

    if let Some(confirm_ids) = archive_confirm_ids(s) {
        let count = confirm_ids.len();
        let confirm_title = loc(
            s,
            &format!("永久删除这 {} 个归档会话？", count),
            &format!("Permanently delete {} archived sessions?", count),
        );
        let confirm_desc = loc(
            s,
            "会话记录将从当前设备或所属远端永久删除，无法在应用中恢复。请确认以下范围。",
            "Session records will be permanently removed from this device or their remote host. You cannot restore them in the app. Review the scope below.",
        );
        let mut confirm_card = col()
            .key("archive-confirm")
            .w_full()
            .radius(12.0)
            .fill(t.card)
            .border(1.0, t.destructive)
            .padding(16.0)
            .gap(10.0)
            .child(
                text(confirm_title)
                    .key("archive-confirm-title")
                    .font(ty.lg)
                    .color(t.foreground),
            )
            .child(
                text(confirm_desc)
                    .key("archive-confirm-description")
                    .font(ty.sm)
                    .color(t.foreground_subtle)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            );
        let mut scope = col().key("archive-confirm-scope").w_full().gap(4.0);
        let mut shown: usize = 0;
        for id in &confirm_ids {
            if shown >= 6 {
                break;
            }
            if let Some(task) = groups
                .iter()
                .flat_map(|group| group.tasks.iter())
                .find(|task| &task.session_id == id)
            {
                scope = scope.child(
                    text(format!("• {}", task.title))
                        .font(ty.sm)
                        .color(t.foreground)
                        .truncate()
                        .w_full()
                        .min_w(0.0),
                );
                shown += 1;
            }
        }
        if count > shown {
            scope = scope.child(
                text(format!("… +{}", count - shown))
                    .font(ty.xs)
                    .color(t.foreground_subtle),
            );
        }
        confirm_card = confirm_card.child(scope);
        let confirm_label = loc(
            s,
            &format!("永久删除 {} 个会话", count),
            &format!("Permanently delete {} sessions", count),
        );
        let delete_ids = confirm_ids.clone();
        confirm_card = confirm_card.child(
            row()
                .key("archive-confirm-actions")
                .w_full()
                .items_center()
                .justify_end()
                .gap(8.0)
                .child(pill_btn(
                    "archive-confirm-cancel",
                    &loc(s, "取消", "Cancel"),
                    false,
                    false,
                    false,
                    |s: &mut AppState, tx: &mut Tx| {
                        s.m3.data.remove("archiveConfirm");
                        tx.instant();
                    },
                    t,
                ))
                .child(pill_btn(
                    "archive-confirm-action",
                    &confirm_label,
                    false,
                    false,
                    true,
                    move |s: &mut AppState, tx: &mut Tx| {
                        let mut succeeded = 0u64;
                        for id in &delete_ids {
                            if s.request_session_delete(id).is_ok() {
                                succeeded += 1;
                            }
                        }
                        let failed = delete_ids.len() as u64 - succeeded;
                        s.m3.data.remove("archiveConfirm");
                        s.m3.data.insert(
                            "archiveResult".to_string(),
                            json!({"succeeded": succeeded, "failed": failed, "skipped": 0}),
                        );
                        tx.instant();
                    },
                    t,
                )),
        );
        section = section.child(confirm_card);
    }

    if busy && total_archived == 0 {
        section = section.child(
            loading_box(
                &loc(s, "正在加载归档会话…", "Loading archived sessions…"),
                t,
                k,
            )
            .key("archive-loading"),
        );
    } else if total_archived == 0 {
        section = section.child(
            empty_box(
                &loc(s, "暂无已归档会话", "No archived sessions"),
                &loc(
                    s,
                    "归档后的会话会显示在这里，可取消归档或永久删除。",
                    "Archived conversations appear here to unarchive or permanently delete.",
                ),
                t,
            )
            .key("archive-empty"),
        );
    } else if groups.is_empty() {
        section = section.child(
            empty_box(
                &loc(s, "没有匹配的归档会话", "No matching archived sessions"),
                &loc(
                    s,
                    "尝试调整搜索关键词或项目筛选。",
                    "Try adjusting your search or project filter.",
                ),
                t,
            )
            .key("archive-no-results"),
        );
    } else {
        let mut list = col().key("archive-groups").w_full().gap(10.0);
        for group in &groups {
            let group_key = group.key.clone();
            let expanded = archive_group_expanded(s, &group_key);
            let limit = archive_group_limit(s, &group_key);
            let count = group.tasks.len();
            let toggle_key = group_key.clone();
            let toggle_btn_el = row()
                .key(format!("archive-group-toggle-{}", group_key))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("button")
                .label(group.name.clone())
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    archive_toggle_group(s, &toggle_key);
                    tx.instant();
                })
                .child(icons::icon_el(&icons::FOLDER, 16.0, t.foreground_subtle))
                .child(
                    text(group.name.clone())
                        .font(ty.sm_medium)
                        .color(t.foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    text(loc(
                        s,
                        &format!("{} 个会话", count),
                        &format!("{} sessions", count),
                    ))
                    .font(ty.xs)
                    .color(t.foreground_subtle),
                )
                .child(icons::icon_el(
                    if expanded {
                        &icons::CHEVRON_DOWN
                    } else {
                        &icons::CHEVRON_RIGHT
                    },
                    14.0,
                    t.foreground_subtle,
                ));
            let unarchive_ids: Vec<String> = group
                .tasks
                .iter()
                .map(|task| task.session_id.clone())
                .collect();
            let delete_group_ids: Vec<String> = group
                .tasks
                .iter()
                .map(|task| task.session_id.clone())
                .collect();
            let mut group_card = card(t)
                .key(format!("archive-group-{}", group_key))
                .gap(10.0)
                .child(
                    row()
                        .key(format!("archive-group-header-{}", group_key))
                        .w_full()
                        .items_center()
                        .gap(8.0)
                        .child(toggle_btn_el)
                        .child(pill_btn(
                            &format!("archive-group-unarchive-{}", group_key),
                            &loc(s, "全部取消归档", "Unarchive all"),
                            false,
                            false,
                            false,
                            move |s: &mut AppState, tx: &mut Tx| {
                                tx.instant();
                                for id in &unarchive_ids {
                                    s.request_archive_session(id, false);
                                }
                            },
                            t,
                        ))
                        .child(pill_btn(
                            &format!("archive-group-delete-{}", group_key),
                            &loc(s, "永久删除", "Permanently delete"),
                            false,
                            false,
                            true,
                            move |s: &mut AppState, tx: &mut Tx| {
                                archive_begin_confirm(s, delete_group_ids.clone());
                                tx.instant();
                            },
                            t,
                        )),
                );
            if expanded {
                let mut task_list = col()
                    .key(format!("archive-group-tasks-{}", group_key))
                    .w_full()
                    .radius(10.0)
                    .border(1.0, t.border)
                    .fill(t.surface)
                    .clip_rounded(10.0);
                for task in group.tasks.iter().take(limit) {
                    let time_ms = if sort_created {
                        task.created_at
                    } else {
                        task.updated_at
                    };
                    let time_text = if time_ms > 0 {
                        fmt_ms(time_ms.max(0) as u64)
                    } else {
                        String::new()
                    };
                    let sid = task.session_id.clone();
                    let delete_sid = sid.clone();
                    let restore_sid = sid.clone();
                    task_list = task_list.child(
                        row()
                            .key(format!("archive-task-{}", sid))
                            .w_full()
                            .items_center()
                            .gap(8.0)
                            .px(12.0)
                            .py(8.0)
                            .child(
                                col()
                                    .grow(1.0)
                                    .shrink()
                                    .min_w(0.0)
                                    .gap(2.0)
                                    .child(
                                        text(task.title.clone())
                                            .font(ty.base_medium)
                                            .color(t.foreground)
                                            .truncate()
                                            .w_full()
                                            .min_w(0.0),
                                    )
                                    .child(
                                        text(time_text)
                                            .font(ty.xs)
                                            .color(t.foreground_subtle)
                                            .truncate()
                                            .w_full()
                                            .min_w(0.0),
                                    ),
                            )
                            .child(icon_btn(
                                &format!("archive-delete-{}", sid),
                                &icons::TRASH_2,
                                &loc(
                                    s,
                                    &format!("永久删除“{}”", task.title),
                                    &format!("Permanently delete “{}”", task.title),
                                ),
                                move |s: &mut AppState, tx: &mut Tx| {
                                    archive_begin_confirm(s, vec![delete_sid.clone()]);
                                    tx.instant();
                                },
                                t,
                            ))
                            .child(pill_btn(
                                &format!("archive-unarchive-{}", sid),
                                &loc(s, "取消归档", "Unarchive"),
                                false,
                                false,
                                false,
                                move |s: &mut AppState, tx: &mut Tx| {
                                    tx.instant();
                                    s.request_archive_session(&restore_sid, false);
                                },
                                t,
                            )),
                    );
                }
                group_card = group_card.child(task_list);
                if count > limit {
                    let more_key = group_key.clone();
                    group_card = group_card.child(pill_btn(
                        &format!("archive-show-more-{}", group_key),
                        &loc(s, "显示更多", "Show more"),
                        false,
                        false,
                        false,
                        move |s: &mut AppState, tx: &mut Tx| {
                            archive_show_more(s, &more_key);
                            tx.instant();
                        },
                        t,
                    ));
                }
            }
            list = list.child(group_card);
        }
        section = section.child(list);
    }

    root.child(section)
}

fn shares_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let title = loc(s, "分享管理", "Shares");
    let subtitle = loc(
        s,
        "管理已发布的会话分享链接。",
        "Manage published conversation share links.",
    );
    let keys = ["shares", "shares.list", "shares.mutate", "shares.publish"];
    let data = s.m3_get("shares");
    let mut root = col()
        .key("m3-section-shares")
        .w_full()
        .gap(14.0)
        .child(section_header(&title, &subtitle, t).key("m3-shares-header"));
    let mut actions = row()
        .key("m3-shares-actions")
        .w_full()
        .items_center()
        .justify_end()
        .gap(8.0);
    actions = actions.child(pill_btn(
        "m3-shares-refresh",
        &loc(s, "刷新", "Refresh"),
        false,
        false,
        false,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.m3_rpc("shares.list", json!({}));
        },
        t,
    ));
    root = root.child(actions);
    if let Some(err) = m3_error(s, &keys) {
        root = root.child(error_box(&err, t).key("m3-shares-error"));
    }
    if let Some(notice_el) = status_notice_row(s, t, "m3-shares-notice") {
        root = root.child(notice_el);
    }
    if m3_loading(s, &keys) && data.is_none() {
        return root.child(
            loading_box(&loc(s, "正在加载分享…", "Loading shares…"), t, k).key("m3-shares-loading"),
        );
    }
    let Some(value) = data else {
        return root.child(
            empty_box(
                &loc(s, "暂无分享", "No shares yet"),
                &loc(
                    s,
                    "发布会话分享后会显示在这里。",
                    "Published conversation shares will appear here.",
                ),
                t,
            )
            .key("m3-shares-empty"),
        );
    };
    if !field_bool(value, "available", true) {
        return root.child(host_only_box(s, "会话分享", "Shares", t).key("m3-shares-host-only"));
    }
    let shares = field_arr(value, "shares");
    if shares.is_empty() {
        return root.child(
            empty_box(
                &loc(s, "暂无分享", "No shares yet"),
                &loc(
                    s,
                    "发布会话分享后会显示在这里。",
                    "Published conversation shares will appear here.",
                ),
                t,
            )
            .key("m3-shares-empty"),
        );
    }
    let mut list = col().key("m3-shares-list").w_full().gap(10.0);
    for share in shares {
        let id = field_str(share, "id").to_string();
        let title_text = field_str(share, "title");
        let status = field_str(share, "status");
        let visibility = field_str(share, "visibility");
        let importable = field_bool(share, "importable", false);
        let url = field_str(share, "url").to_string();
        let expires = field_time(share, "expiresAt");
        let created = field_time(share, "createdAt");
        let mut info = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
            row()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(
                    text(if title_text.trim().is_empty() {
                        id.clone()
                    } else {
                        title_text.to_string()
                    })
                    .font(ty.base_medium)
                    .color(t.foreground)
                    .truncate()
                    .shrink()
                    .min_w(0.0),
                )
                .child(badge(
                    if status.is_empty() { "unknown" } else { status },
                    tone_for_status(status),
                    t,
                ))
                .child(if importable {
                    badge(&loc(s, "可导入", "Importable"), BadgeTone::Accent, t)
                } else {
                    el()
                }),
        );
        let mut meta = Vec::new();
        if !visibility.is_empty() {
            meta.push(visibility.to_string());
        }
        if !created.is_empty() {
            meta.push(format!("{} {}", loc(s, "创建", "Created"), created));
        }
        if !expires.is_empty() {
            meta.push(format!("{} {}", loc(s, "过期", "Expires"), expires));
        }
        if !meta.is_empty() {
            info = info.child(
                text(meta.join(" · "))
                    .font(ty.xs)
                    .color(t.foreground_subtle)
                    .truncate()
                    .w_full(),
            );
        }
        if !url.is_empty() {
            info = info.child(
                text(url.clone())
                    .font(ty.mono_sm)
                    .color(t.foreground_subtle)
                    .truncate()
                    .w_full(),
            );
        }
        let mut actions = row().items_center().gap(6.0);
        if !url.is_empty() {
            let copy_url = url.clone();
            actions = actions.child(pill_btn(
                &format!("m3-share-copy-{}", id),
                &loc(s, "复制链接", "Copy URL"),
                false,
                false,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    tx.copy(copy_url.clone());
                    let notice = loc(s, "已复制分享链接", "Share link copied");
                    s.m3.status_notice = Some(notice);
                    tx.instant();
                },
                t,
            ));
        }
        let mutate_id = id.clone();
        let action = if status == "active" {
            "revoke"
        } else {
            "restore"
        };
        let mutate_label = if action == "revoke" {
            loc(s, "撤销", "Revoke")
        } else {
            loc(s, "恢复", "Restore")
        };
        actions = actions.child(pill_btn(
            &format!("m3-share-mutate-{}", id),
            &mutate_label,
            false,
            false,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.m3_rpc(
                    "shares.mutate",
                    json!({"shareId": mutate_id, "action": action}),
                );
            },
            t,
        ));
        let delete_id = id.clone();
        let confirm_tag = format!("share:{}", id);
        let confirming = s.m3.confirm_delete_key.as_deref() == Some(confirm_tag.as_str());
        actions = actions.child(pill_btn(
            &format!("m3-share-delete-{}", id),
            &if confirming {
                loc(s, "确认删除", "Confirm delete")
            } else {
                loc(s, "删除", "Delete")
            },
            confirming,
            false,
            true,
            move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                if s.m3.confirm_delete_key.as_deref() == Some(confirm_tag.as_str()) {
                    s.m3_rpc(
                        "shares.mutate",
                        json!({"shareId": delete_id, "action": "delete"}),
                    );
                    s.m3.confirm_delete_key = None;
                } else {
                    s.m3.confirm_delete_key = Some(confirm_tag.clone());
                }
            },
            t,
        ));
        list = list.child(
            card(t).key(format!("m3-share-card-{}", id)).child(
                row()
                    .key(format!("m3-share-{}", id))
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(info)
                    .child(actions),
            ),
        );
    }
    root.child(list)
}

// ── Ecosystem modal views ───────────────────────────────────────────────────

fn fmt_ms(ms: u64) -> String {
    let total_minutes = ms / 60_000;
    let minutes = total_minutes % 60;
    let total_hours = total_minutes / 60;
    let hours = total_hours % 24;
    let days = (total_hours / 24) as i64;
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02} UTC",
        year, month, day, hours, minutes
    )
}

fn field_time(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => {
            let ms = number
                .as_u64()
                .or_else(|| number.as_i64().map(|n| n.max(0) as u64))
                .unwrap_or(0);
            if ms == 0 { String::new() } else { fmt_ms(ms) }
        }
        _ => String::new(),
    }
}

fn field_group(label: String, input: El, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    col()
        .w_full()
        .gap(4.0)
        .child(text(label).font(ty.xs_medium).color(t.foreground_subtle))
        .child(input)
}

fn find_entry<'a>(list: &'a [Value], id: &str) -> Option<&'a Value> {
    list.iter().find(|item| field_str(item, "id") == id)
}

fn matches_query(entry: &Value, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let contains = |key: &str| field_str(entry, key).to_ascii_lowercase().contains(query);
    contains("id")
        || contains("name")
        || contains("description")
        || contains("category")
        || contains("author")
}

fn auto_edit_id(s: &AppState) -> Option<String> {
    s.m3.data
        .get("autoEditingId")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn close_auto_form(s: &mut AppState) {
    s.m3.auto_form_open = false;
    s.m3.auto_title.clear();
    s.m3.auto_prompt.clear();
    s.m3.auto_schedule.clear();
    s.m3.data.remove("autoEditingId");
}

fn escape_auto_form(s: &mut AppState, tx: &mut Tx) {
    close_auto_form(s);
    tx.instant();
}

fn close_bot_form(s: &mut AppState) {
    s.m3.bot_form_open = false;
    s.m3.bot_name.clear();
    s.m3.bot_secret.clear();
}

fn escape_bot_form(s: &mut AppState, tx: &mut Tx) {
    close_bot_form(s);
    tx.instant();
}

fn arg_label(arg: &Value) -> String {
    if let Some(text) = arg.as_str() {
        return text.to_string();
    }
    let name = field_str(arg, "name");
    if name.is_empty() {
        return String::new();
    }
    let default = field_str(arg, "default");
    if default.is_empty() {
        return name.to_string();
    }
    format!("{}={}", name, default)
}

#[allow(dead_code)]
pub fn automations_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let keys = ["automations", "automations.list", "automations.mutate"];
    let data = s.m3_get("automations");
    let mut root = col().key("m3-ecosystem-automations").w_full().gap(14.0);

    let mut tabs = row().w_full().items_center().gap(6.0);
    for (tab, zh, en, key) in [
        (
            AutomationsTab::Automations,
            "自动化",
            "Automations",
            "m3-automations-tab-automations",
        ),
        (
            AutomationsTab::Workflows,
            "工作流",
            "Workflows",
            "m3-automations-tab-workflows",
        ),
        (
            AutomationsTab::OffPeak,
            "低谷时段",
            "Off-peak",
            "m3-automations-tab-offpeak",
        ),
    ] {
        let label = loc(s, zh, en);
        tabs = tabs.child(pill_btn(
            key,
            &label,
            s.m3.automations_tab == tab,
            false,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                s.m3.automations_tab = tab;
                s.m3.confirm_delete_key = None;
                tx.instant();
            },
            t,
        ));
    }
    root = root.child(tabs.child(row().grow(1.0).justify_end().child(icon_btn(
        "m3-automations-refresh",
        &icons::REFRESH_CW,
        &loc(s, "刷新", "Refresh"),
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.m3_rpc("automations.list", json!({}));
        },
        t,
    ))));

    if let Some(err) = m3_error(s, &keys) {
        root = root.child(error_box(&err, t));
    }
    if m3_loading(s, &keys) && data.is_none() {
        return root.child(loading_box(
            &loc(s, "正在加载自动化…", "Loading automations…"),
            t,
            k,
        ));
    }
    let Some(value) = data else {
        return root.child(empty_box(
            &loc(s, "暂无自动化", "No automations yet"),
            &loc(
                s,
                "点击刷新加载自动化与工作流。",
                "Refresh to load automations and workflows.",
            ),
            t,
        ));
    };
    if !field_bool(value, "available", true) {
        return root.child(host_only_box(
            s,
            "自动化与工作流",
            "Automations & Workflows",
            t,
        ));
    }
    let automations = field_arr(value, "automations");
    let workflows = field_arr(value, "workflows");
    let off_peak = field_arr(value, "offPeak");

    let content = match s.m3.automations_tab {
        AutomationsTab::Automations => {
            let mut section = col().key("m3-automations-tab-content").w_full().gap(12.0);
            let editing = auto_edit_id(s);
            let mut head = row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text(loc(s, "定时自动化", "Scheduled automations"))
                        .font(ty.sm_medium)
                        .color(t.foreground)
                        .grow(1.0),
                )
                .child(badge(
                    &format!("{}", automations.len()),
                    BadgeTone::Neutral,
                    t,
                ));
            if !s.m3.auto_form_open {
                head = head.child(pill_btn(
                    "m3-automation-new",
                    &loc(s, "新建自动化", "New automation"),
                    false,
                    true,
                    false,
                    |s: &mut AppState, tx: &mut Tx| {
                        close_auto_form(s);
                        s.m3.auto_form_open = true;
                        tx.instant();
                    },
                    t,
                ));
            }
            section = section.child(head);
            if s.m3.auto_form_open {
                let form_title = if editing.is_some() {
                    loc(s, "编辑自动化", "Edit automation")
                } else {
                    loc(s, "新建自动化", "New automation")
                };
                let form = col()
                    .key("m3-automation-form")
                    .w_full()
                    .radius(12.0)
                    .fill(t.card)
                    .border(1.0, t.border)
                    .padding(16.0)
                    .gap(10.0)
                    .child(text(form_title).font(ty.sm_medium).color(t.foreground))
                    .child(field_group(
                        loc(s, "标题", "Title"),
                        m3_input(
                            &s.m3.auto_title,
                            "m3-auto-title",
                            &loc(s, "例如：每日健康检查", "e.g. Daily health check"),
                            false,
                            t,
                            k,
                            |s: &mut AppState| &mut s.m3.auto_title,
                            escape_auto_form,
                        ),
                        t,
                    ))
                    .child(field_group(
                        loc(s, "提示词", "Prompt"),
                        m3_input(
                            &s.m3.auto_prompt,
                            "m3-auto-prompt",
                            &loc(s, "自动化要执行的指令", "Instructions for the automation"),
                            false,
                            t,
                            k,
                            |s: &mut AppState| &mut s.m3.auto_prompt,
                            escape_auto_form,
                        ),
                        t,
                    ))
                    .child(field_group(
                        loc(s, "计划", "Schedule"),
                        m3_input(
                            &s.m3.auto_schedule,
                            "m3-auto-schedule",
                            &loc(s, "例如：每天 09:00", "e.g. Daily 09:00"),
                            false,
                            t,
                            k,
                            |s: &mut AppState| &mut s.m3.auto_schedule,
                            escape_auto_form,
                        ),
                        t,
                    ))
                    .child(
                        row()
                            .w_full()
                            .items_center()
                            .gap(8.0)
                            .child(pill_btn(
                                "m3-auto-save",
                                &loc(s, "保存", "Save"),
                                false,
                                true,
                                false,
                                |s: &mut AppState, tx: &mut Tx| {
                                    let title = s.m3.auto_title.text.trim().to_string();
                                    if title.is_empty() {
                                        return;
                                    }
                                    let prompt = s.m3.auto_prompt.text.trim().to_string();
                                    let schedule_raw = s.m3.auto_schedule.text.trim().to_string();
                                    let schedule = if schedule_raw.is_empty() {
                                        loc(s, "每天 09:00", "Daily 09:00")
                                    } else {
                                        schedule_raw
                                    };
                                    let payload = json!({
                                        "title": title,
                                        "prompt": prompt,
                                        "scheduleText": schedule,
                                    });
                                    if let Some(edit_id) = auto_edit_id(s) {
                                        s.m3_rpc(
                                            "automations.mutate",
                                            json!({
                                                "action": "update",
                                                "id": edit_id,
                                                "payload": payload,
                                            }),
                                        );
                                    } else {
                                        s.m3_rpc(
                                            "automations.mutate",
                                            json!({"action": "create", "payload": payload}),
                                        );
                                    }
                                    close_auto_form(s);
                                    tx.instant();
                                },
                                t,
                            ))
                            .child(pill_btn(
                                "m3-auto-cancel",
                                &loc(s, "取消", "Cancel"),
                                false,
                                false,
                                false,
                                |s: &mut AppState, tx: &mut Tx| {
                                    close_auto_form(s);
                                    tx.instant();
                                },
                                t,
                            )),
                    );
                section = section.child(form);
            }
            if automations.is_empty() {
                section = section.child(empty_box(
                    &loc(s, "暂无自动化", "No automations yet"),
                    &loc(
                        s,
                        "点击“新建自动化”创建第一个定时任务。",
                        "Create your first scheduled task with New automation.",
                    ),
                    t,
                ));
            } else {
                for item in automations {
                    let id = field_str(item, "id").to_string();
                    let title = field_str(item, "title").to_string();
                    let prompt = field_str(item, "prompt").to_string();
                    let schedule = field_str(item, "scheduleText").to_string();
                    let enabled = field_bool(item, "enabled", true);
                    let status = field_str(item, "status").to_string();
                    let last_run = field_time(item, "lastRunAt");
                    let next_run = field_time(item, "nextRunAt");
                    let workspace = field_str(item, "workspacePath").to_string();

                    let toggle_id = id.clone();
                    let run_id = id.clone();
                    let delete_id = id.clone();
                    let confirm_tag = format!("automation:{}", id);
                    let confirming =
                        s.m3.confirm_delete_key.as_deref() == Some(confirm_tag.as_str());
                    let edit_title = title.clone();
                    let edit_prompt = prompt.clone();
                    let edit_schedule = schedule.clone();
                    let edit_id = id.clone();
                    let delete_confirm_tag = confirm_tag.clone();
                    let delete_edit_id = id.clone();

                    let mut head = row().w_full().items_center().gap(8.0).child(
                        text(if title.trim().is_empty() {
                            id.clone()
                        } else {
                            title.clone()
                        })
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .truncate()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                    );
                    if !status.is_empty() {
                        head = head.child(badge(&status, tone_for_status(&status), t));
                    } else if enabled {
                        head =
                            head.child(badge(&loc(s, "已启用", "Enabled"), BadgeTone::Success, t));
                    } else {
                        head =
                            head.child(badge(&loc(s, "已暂停", "Paused"), BadgeTone::Neutral, t));
                    }
                    head = head.child(toggle_btn(
                        &format!("m3-automation-toggle-{}", id),
                        enabled,
                        move |s: &mut AppState, tx: &mut Tx| {
                            tx.instant();
                            s.m3_rpc(
                                "automations.mutate",
                                json!({
                                    "action": "toggle",
                                    "id": toggle_id.clone(),
                                    "payload": {"enabled": !enabled},
                                }),
                            );
                        },
                        t,
                    ));
                    let mut card_el = col()
                        .key(format!("m3-automation-{}", id))
                        .w_full()
                        .radius(12.0)
                        .fill(t.card)
                        .border(1.0, t.border)
                        .padding(16.0)
                        .gap(10.0)
                        .child(head);
                    if !prompt.trim().is_empty() {
                        card_el = card_el.child(
                            text(prompt.clone())
                                .font(ty.sm)
                                .color(t.foreground_subtle)
                                .wrap()
                                .w_full()
                                .min_w(0.0),
                        );
                    }
                    let has_meta = !schedule.is_empty()
                        || !last_run.is_empty()
                        || !next_run.is_empty()
                        || !workspace.is_empty();
                    if has_meta {
                        let mut meta = row().w_full().items_center().gap(8.0).flex_wrap();
                        if !schedule.is_empty() {
                            meta = meta.child(badge(&schedule, BadgeTone::Neutral, t));
                        }
                        if !last_run.is_empty() {
                            meta = meta.child(
                                text(format!("{} {}", loc(s, "上次运行", "Last run"), last_run))
                                    .font(ty.xs)
                                    .color(t.foreground_subtle),
                            );
                        }
                        if !next_run.is_empty() {
                            meta = meta.child(
                                text(format!("{} {}", loc(s, "下次运行", "Next run"), next_run))
                                    .font(ty.xs)
                                    .color(t.foreground_subtle),
                            );
                        }
                        if !workspace.is_empty() {
                            meta = meta.child(
                                text(workspace)
                                    .font(ty.xs)
                                    .color(t.foreground_subtle)
                                    .truncate()
                                    .max_w(240.0),
                            );
                        }
                        card_el = card_el.child(meta);
                    }
                    let actions = row()
                        .w_full()
                        .items_center()
                        .gap(6.0)
                        .flex_wrap()
                        .child(pill_btn(
                            &format!("m3-automation-run-{}", id),
                            &loc(s, "立即运行", "Run now"),
                            false,
                            false,
                            false,
                            move |s: &mut AppState, tx: &mut Tx| {
                                tx.instant();
                                s.m3_rpc(
                                    "automations.mutate",
                                    json!({"action": "runNow", "id": run_id.clone()}),
                                );
                            },
                            t,
                        ))
                        .child(pill_btn(
                            &format!("m3-automation-edit-{}", id),
                            &loc(s, "编辑", "Edit"),
                            false,
                            false,
                            false,
                            move |s: &mut AppState, tx: &mut Tx| {
                                close_auto_form(s);
                                s.m3.auto_title.replace_text(edit_title.clone());
                                s.m3.auto_prompt.replace_text(edit_prompt.clone());
                                s.m3.auto_schedule.replace_text(edit_schedule.clone());
                                s.m3.data.insert(
                                    "autoEditingId".to_string(),
                                    Value::String(edit_id.clone()),
                                );
                                s.m3.auto_form_open = true;
                                tx.instant();
                            },
                            t,
                        ))
                        .child(pill_btn(
                            &format!("m3-automation-delete-{}", id),
                            &if confirming {
                                loc(s, "确认删除", "Confirm delete")
                            } else {
                                loc(s, "删除", "Delete")
                            },
                            confirming,
                            false,
                            true,
                            move |s: &mut AppState, tx: &mut Tx| {
                                tx.instant();
                                if s.m3.confirm_delete_key.as_deref()
                                    == Some(delete_confirm_tag.as_str())
                                {
                                    s.m3_rpc(
                                        "automations.mutate",
                                        json!({
                                            "action": "delete",
                                            "id": delete_id.clone(),
                                        }),
                                    );
                                    s.m3.confirm_delete_key = None;
                                    if auto_edit_id(s).as_deref() == Some(delete_edit_id.as_str()) {
                                        close_auto_form(s);
                                    }
                                } else {
                                    s.m3.confirm_delete_key = Some(delete_confirm_tag.clone());
                                }
                            },
                            t,
                        ));
                    card_el = card_el.child(actions);
                    section = section.child(card_el);
                }
            }
            section
        }
        AutomationsTab::Workflows => {
            let mut section = col().key("m3-workflows-tab-content").w_full().gap(12.0);
            section = section.child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(
                        text(loc(s, "已保存工作流", "Saved workflows"))
                            .font(ty.sm_medium)
                            .color(t.foreground)
                            .grow(1.0),
                    )
                    .child(badge(
                        &format!("{}", workflows.len()),
                        BadgeTone::Neutral,
                        t,
                    )),
            );
            if workflows.is_empty() {
                section = section.child(empty_box(
                    &loc(s, "暂无工作流", "No saved workflows"),
                    &loc(
                        s,
                        "保存的工作流会显示在这里。",
                        "Saved workflows will appear here.",
                    ),
                    t,
                ));
            } else {
                for item in workflows {
                    let id = field_str(item, "id").to_string();
                    let name = field_str(item, "name").to_string();
                    let description = field_str(item, "description").to_string();
                    let scope = field_str(item, "scope").to_string();
                    let updated_at = field_time(item, "updatedAt");
                    let script = field_str(item, "script").to_string();
                    let args = field_arr(item, "args");
                    let scope_payload = if scope == "global" {
                        "global"
                    } else {
                        "project"
                    };
                    let run_id = id.clone();
                    let run_name = name.clone();
                    let delete_id = id.clone();
                    let delete_name = name.clone();
                    let confirm_tag = format!("workflow:{}", id);
                    let confirming =
                        s.m3.confirm_delete_key.as_deref() == Some(confirm_tag.as_str());
                    let delete_confirm_tag = confirm_tag.clone();

                    let mut head = row().w_full().items_center().gap(8.0).child(
                        text(if name.is_empty() {
                            id.clone()
                        } else {
                            name.clone()
                        })
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .truncate()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                    );
                    if !scope.is_empty() {
                        head = head.child(badge(&scope, BadgeTone::Neutral, t));
                    }
                    if !updated_at.is_empty() {
                        head = head.child(text(updated_at).font(ty.xs).color(t.foreground_subtle));
                    }
                    let mut card_el = col()
                        .key(format!("m3-workflow-{}", id))
                        .w_full()
                        .radius(12.0)
                        .fill(t.card)
                        .border(1.0, t.border)
                        .padding(16.0)
                        .gap(10.0)
                        .child(head);
                    if !description.trim().is_empty() {
                        card_el = card_el.child(
                            text(description)
                                .font(ty.sm)
                                .color(t.foreground_subtle)
                                .wrap()
                                .w_full()
                                .min_w(0.0),
                        );
                    }
                    if !args.is_empty() {
                        let mut arg_row = row().w_full().items_center().gap(6.0).flex_wrap();
                        for arg in args {
                            let label = arg_label(arg);
                            if !label.is_empty() {
                                arg_row = arg_row.child(badge(&label, BadgeTone::Accent, t));
                            }
                        }
                        card_el = card_el.child(arg_row);
                    }
                    if !script.trim().is_empty() {
                        card_el = card_el.child(
                            col()
                                .w_full()
                                .px(10.0)
                                .py(8.0)
                                .radius(8.0)
                                .fill(t.background)
                                .border(1.0, t.border)
                                .child(
                                    text(script)
                                        .font(ty.mono_sm)
                                        .color(t.foreground_subtle)
                                        .wrap()
                                        .w_full()
                                        .min_w(0.0),
                                ),
                        );
                    }
                    let actions = row()
                        .w_full()
                        .items_center()
                        .gap(6.0)
                        .flex_wrap()
                        .child(pill_btn(
                            &format!("m3-workflow-run-{}", id),
                            &loc(s, "运行", "Run"),
                            false,
                            true,
                            false,
                            move |s: &mut AppState, tx: &mut Tx| {
                                tx.instant();
                                let mut payload =
                                    json!({"name": run_name.clone(), "scope": scope_payload});
                                if let Some(session) = s.active_session() {
                                    payload["sessionId"] =
                                        Value::String(session.session_id.clone());
                                    if !session.workspace_path.trim().is_empty() {
                                        payload["workspacePath"] =
                                            Value::String(session.workspace_path.clone());
                                    }
                                    if let Some(identity) = session.workspace_identity.as_deref() {
                                        if !identity.trim().is_empty() {
                                            payload["workspaceIdentity"] =
                                                Value::String(identity.to_string());
                                        }
                                    }
                                }
                                s.m3_rpc(
                                    "automations.mutate",
                                    json!({
                                        "action": "runWorkflow",
                                        "id": run_id.clone(),
                                        "payload": payload,
                                    }),
                                );
                            },
                            t,
                        ))
                        .child(pill_btn(
                            &format!("m3-workflow-delete-{}", id),
                            &if confirming {
                                loc(s, "确认删除", "Confirm delete")
                            } else {
                                loc(s, "删除", "Delete")
                            },
                            confirming,
                            false,
                            true,
                            move |s: &mut AppState, tx: &mut Tx| {
                                tx.instant();
                                if s.m3.confirm_delete_key.as_deref()
                                    == Some(delete_confirm_tag.as_str())
                                {
                                    s.m3_rpc(
                                        "automations.mutate",
                                        json!({
                                            "action": "deleteWorkflow",
                                            "id": delete_id.clone(),
                                            "payload": {
                                                "name": delete_name.clone(),
                                                "scope": scope_payload,
                                            },
                                        }),
                                    );
                                    s.m3.confirm_delete_key = None;
                                } else {
                                    s.m3.confirm_delete_key = Some(delete_confirm_tag.clone());
                                }
                            },
                            t,
                        ));
                    card_el = card_el.child(actions);
                    section = section.child(card_el);
                }
            }
            section
        }
        AutomationsTab::OffPeak => {
            let mut section = col().key("m3-offpeak-tab-content").w_full().gap(12.0);
            section = section.child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(
                        text(loc(s, "低谷时段任务", "Off-peak tasks"))
                            .font(ty.sm_medium)
                            .color(t.foreground)
                            .grow(1.0),
                    )
                    .child(badge(&format!("{}", off_peak.len()), BadgeTone::Neutral, t)),
            );
            if off_peak.is_empty() {
                section = section.child(empty_box(
                    &loc(s, "暂无低谷时段任务", "No off-peak tasks"),
                    &loc(
                        s,
                        "低峰时段排队的任务会显示在这里。",
                        "Tasks queued for off-peak hours will appear here.",
                    ),
                    t,
                ));
            } else {
                for item in off_peak {
                    let id = field_str(item, "id").to_string();
                    let title = field_str(item, "title").to_string();
                    let status = field_str(item, "status").to_string();
                    let created = field_time(item, "createdAt");
                    let workspace = field_str(item, "workspacePath").to_string();
                    let mut head = row().w_full().items_center().gap(8.0).child(
                        text(if title.is_empty() { id.clone() } else { title })
                            .font(ty.base_medium)
                            .color(t.foreground)
                            .truncate()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    );
                    if !status.is_empty() {
                        head = head.child(badge(&status, tone_for_status(&status), t));
                    }
                    let has_meta = !created.is_empty() || !workspace.is_empty();
                    let mut card_el = col()
                        .key(format!("m3-offpeak-{}", id))
                        .w_full()
                        .radius(12.0)
                        .fill(t.card)
                        .border(1.0, t.border)
                        .padding(16.0)
                        .gap(8.0)
                        .child(head);
                    if has_meta {
                        let mut meta = row().w_full().items_center().gap(8.0).flex_wrap();
                        if !created.is_empty() {
                            meta = meta.child(
                                text(format!("{} {}", loc(s, "创建", "Created"), created))
                                    .font(ty.xs)
                                    .color(t.foreground_subtle),
                            );
                        }
                        if !workspace.is_empty() {
                            meta = meta.child(
                                text(workspace)
                                    .font(ty.xs)
                                    .color(t.foreground_subtle)
                                    .truncate()
                                    .max_w(260.0),
                            );
                        }
                        card_el = card_el.child(meta);
                    }
                    section = section.child(card_el);
                }
            }
            section
        }
    };
    root.child(content)
}

fn plugin_status_badges(
    inst: Option<&Value>,
    cat: Option<&Value>,
    s: &AppState,
    t: &ZCodeTokens,
) -> El {
    let mut badges = row().items_center().gap(6.0).flex_wrap();
    if let Some(entry) = inst {
        if field_bool(entry, "enabled", true) {
            badges = badges.child(badge(&loc(s, "已启用", "Enabled"), BadgeTone::Success, t));
        } else {
            badges = badges.child(badge(&loc(s, "已停用", "Disabled"), BadgeTone::Neutral, t));
        }
        if field_bool(entry, "updateAvailable", false) {
            badges = badges.child(badge(
                &loc(s, "可更新", "Update available"),
                BadgeTone::Warning,
                t,
            ));
        }
        if field_bool(entry, "builtIn", false) {
            badges = badges.child(badge(&loc(s, "内置", "Built-in"), BadgeTone::Accent, t));
        }
        if field_bool(entry, "trusted", false) {
            badges = badges.child(badge(&loc(s, "可信", "Trusted"), BadgeTone::Neutral, t));
        }
        let scope = field_str(entry, "scope");
        if !scope.is_empty() {
            badges = badges.child(badge(scope, BadgeTone::Neutral, t));
        }
    } else if let Some(entry) = cat {
        badges = badges.child(badge(
            &loc(s, "未安装", "Not installed"),
            BadgeTone::Neutral,
            t,
        ));
        let source = field_str(entry, "source");
        if !source.is_empty() {
            badges = badges.child(badge(source, BadgeTone::Neutral, t));
        }
    }
    badges
}

fn plugin_actions(
    scope: &str,
    id: &str,
    inst: Option<&Value>,
    cat_present: bool,
    confirming: bool,
    confirm_tag: &str,
    s: &AppState,
    t: &ZCodeTokens,
) -> El {
    let mut actions = row().items_center().gap(6.0).flex_wrap();
    if let Some(entry) = inst {
        let enabled = field_bool(entry, "enabled", true);
        let update_available = field_bool(entry, "updateAvailable", false);
        let built_in = field_bool(entry, "builtIn", false);
        if update_available {
            let update_id = id.to_string();
            actions = actions.child(pill_btn(
                &format!("m3-plugin-{}-update-{}", scope, id),
                &loc(s, "更新", "Update"),
                false,
                true,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    s.m3_rpc("plugins.update", json!({"pluginId": update_id.clone()}));
                },
                t,
            ));
        }
        let toggle_id = id.to_string();
        actions = actions.child(toggle_btn(
            &format!("m3-plugin-{}-toggle-{}", scope, id),
            enabled,
            move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.m3_rpc(
                    "plugins.setEnabled",
                    json!({"pluginId": toggle_id.clone(), "enabled": !enabled}),
                );
            },
            t,
        ));
        if built_in {
            let restore_id = id.to_string();
            actions = actions.child(pill_btn(
                &format!("m3-plugin-{}-restore-{}", scope, id),
                &loc(s, "恢复内置", "Restore built-in"),
                false,
                false,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    s.m3_rpc(
                        "plugins.restoreBuiltin",
                        json!({"pluginId": restore_id.clone()}),
                    );
                },
                t,
            ));
        } else {
            let uninstall_id = id.to_string();
            let tag = confirm_tag.to_string();
            let label = if confirming {
                loc(s, "确认卸载", "Confirm uninstall")
            } else {
                loc(s, "卸载", "Uninstall")
            };
            actions = actions.child(pill_btn(
                &format!("m3-plugin-{}-uninstall-{}", scope, id),
                &label,
                confirming,
                false,
                true,
                move |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    if s.m3.confirm_delete_key.as_deref() == Some(tag.as_str()) {
                        s.m3_rpc(
                            "plugins.uninstall",
                            json!({"pluginId": uninstall_id.clone()}),
                        );
                        s.m3.confirm_delete_key = None;
                    } else {
                        s.m3.confirm_delete_key = Some(tag.clone());
                    }
                },
                t,
            ));
        }
    } else if cat_present {
        let install_id = id.to_string();
        actions = actions.child(pill_btn(
            &format!("m3-plugin-{}-install-{}", scope, id),
            &loc(s, "安装", "Install"),
            false,
            true,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.m3_rpc(
                    "plugins.install",
                    json!({"pluginId": install_id.clone(), "scope": "user"}),
                );
            },
            t,
        ));
    }
    actions
}

fn plugin_card(
    scope: &str,
    id: &str,
    inst: Option<&Value>,
    cat: Option<&Value>,
    selected: bool,
    s: &AppState,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let pick = |key: &str| -> String {
        inst.map(|entry| field_str(entry, key))
            .filter(|value| !value.is_empty())
            .or_else(|| {
                cat.map(|entry| field_str(entry, key))
                    .filter(|value| !value.is_empty())
            })
            .unwrap_or("")
            .to_string()
    };
    let name = {
        let value = pick("name");
        if value.is_empty() {
            id.to_string()
        } else {
            value
        }
    };
    let version = pick("version");
    let description = pick("description");
    let category = pick("category");
    let author = pick("author");
    let source = pick("source");
    let confirm_tag = format!("plugin:{}:{}", scope, id);
    let confirming = s.m3.confirm_delete_key.as_deref() == Some(confirm_tag.as_str());
    let mut meta_parts: Vec<String> = Vec::new();
    if !author.is_empty() {
        meta_parts.push(author);
    }
    if !category.is_empty() {
        meta_parts.push(category);
    }
    if !source.is_empty() {
        meta_parts.push(source);
    }
    let select_id = id.to_string();
    let mut head = row().w_full().items_center().gap(8.0).child(
        text(name)
            .font(ty.base_medium)
            .color(t.foreground)
            .truncate()
            .grow(1.0)
            .shrink()
            .min_w(0.0),
    );
    if !version.is_empty() {
        head = head.child(badge(&format!("v{}", version), BadgeTone::Neutral, t));
    }
    head = head.child(pill_btn(
        &format!("m3-plugin-{}-details-{}", scope, id),
        &loc(s, "详情", "Details"),
        selected,
        false,
        false,
        move |s: &mut AppState, tx: &mut Tx| {
            s.m3.selected_store_plugin = Some(select_id.clone());
            tx.instant();
        },
        t,
    ));
    let mut body = col()
        .key(format!("m3-store-{}-card-{}", scope, id))
        .w_full()
        .radius(12.0)
        .fill(t.card)
        .border(1.0, t.border)
        .padding(14.0)
        .gap(8.0)
        .child(head)
        .child(plugin_status_badges(inst, cat, s, t));
    if !description.is_empty() {
        body = body.child(
            text(description)
                .font(ty.sm)
                .color(t.foreground_subtle)
                .wrap()
                .w_full()
                .min_w(0.0),
        );
    }
    if !meta_parts.is_empty() {
        body = body.child(
            text(meta_parts.join(" · "))
                .font(ty.xs)
                .color(t.foreground_subtle)
                .truncate()
                .w_full(),
        );
    }
    body.child(plugin_actions(
        scope,
        id,
        inst,
        cat.is_some(),
        confirming,
        &confirm_tag,
        s,
        t,
    ))
}

fn plugin_detail_card(
    id: &str,
    inst: Option<&Value>,
    cat: Option<&Value>,
    s: &AppState,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let pick = |key: &str| -> String {
        inst.map(|entry| field_str(entry, key))
            .filter(|value| !value.is_empty())
            .or_else(|| {
                cat.map(|entry| field_str(entry, key))
                    .filter(|value| !value.is_empty())
            })
            .unwrap_or("")
            .to_string()
    };
    let name = {
        let value = pick("name");
        if value.is_empty() {
            id.to_string()
        } else {
            value
        }
    };
    let version = pick("version");
    let description = pick("description");
    let category = pick("category");
    let author = pick("author");
    let source = pick("source");
    let confirm_tag = format!("plugin:detail:{}", id);
    let confirming = s.m3.confirm_delete_key.as_deref() == Some(confirm_tag.as_str());
    let mut meta_parts: Vec<String> = Vec::new();
    if !author.is_empty() {
        meta_parts.push(author);
    }
    if !category.is_empty() {
        meta_parts.push(category);
    }
    if !source.is_empty() {
        meta_parts.push(source);
    }
    let mut detail = col()
        .key("m3-store-detail-panel")
        .w_full()
        .radius(12.0)
        .fill(t.card)
        .border(1.0, t.border)
        .padding(16.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text(loc(s, "插件详情", "Plugin details"))
                        .font(ty.sm_medium)
                        .color(t.foreground)
                        .grow(1.0),
                )
                .child(icon_btn(
                    "m3-store-detail-close",
                    &icons::X,
                    &loc(s, "关闭详情", "Close details"),
                    |s: &mut AppState, tx: &mut Tx| {
                        s.m3.selected_store_plugin = None;
                        tx.instant();
                    },
                    t,
                )),
        )
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text(name)
                        .font(ty.lg)
                        .color(t.foreground)
                        .truncate()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(if version.is_empty() {
                    el()
                } else {
                    badge(&format!("v{}", version), BadgeTone::Neutral, t)
                }),
        )
        .child(plugin_status_badges(inst, cat, s, t))
        .child(
            text(format!("{}: {}", loc(s, "插件 ID", "Plugin ID"), id))
                .font(ty.mono_sm)
                .color(t.foreground_subtle)
                .truncate()
                .w_full(),
        );
    if !description.is_empty() {
        detail = detail.child(
            text(description)
                .font(ty.sm)
                .color(t.foreground_subtle)
                .wrap()
                .w_full()
                .min_w(0.0),
        );
    }
    if !meta_parts.is_empty() {
        detail = detail.child(
            text(meta_parts.join(" · "))
                .font(ty.xs)
                .color(t.foreground_subtle)
                .wrap()
                .w_full()
                .min_w(0.0),
        );
    }
    detail.child(plugin_actions(
        "detail",
        id,
        inst,
        cat.is_some(),
        confirming,
        &confirm_tag,
        s,
        t,
    ))
}

#[allow(dead_code)]
pub fn plugin_store_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let keys = [
        "plugins",
        "plugins.list",
        "plugins.install",
        "plugins.setEnabled",
        "plugins.uninstall",
        "plugins.update",
        "plugins.restoreBuiltin",
    ];
    let data = s.m3_get("plugins");
    let mut root = col().key("m3-ecosystem-plugin-store").w_full().gap(14.0);

    let mut tabs = row().w_full().items_center().gap(6.0);
    for (tab, zh, en, key) in [
        (StoreTab::All, "全部", "All", "m3-store-tab-all"),
        (StoreTab::Public, "公共", "Public", "m3-store-tab-public"),
        (
            StoreTab::Community,
            "社区",
            "Community",
            "m3-store-tab-community",
        ),
        (
            StoreTab::Personal,
            "个人",
            "Personal",
            "m3-store-tab-personal",
        ),
        (StoreTab::Sources, "来源", "Sources", "m3-store-tab-sources"),
    ] {
        let label = loc(s, zh, en);
        tabs = tabs.child(pill_btn(
            key,
            &label,
            s.m3.store_tab == tab,
            false,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                s.m3.store_tab = tab;
                s.m3.confirm_delete_key = None;
                tx.instant();
            },
            t,
        ));
    }
    root = root.child(tabs.child(row().grow(1.0).justify_end().child(icon_btn(
        "m3-store-refresh",
        &icons::REFRESH_CW,
        &loc(s, "刷新插件", "Refresh plugins"),
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.m3_rpc("plugins.list", json!({"includeStore": true}));
        },
        t,
    ))));

    if let Some(err) = m3_error(s, &keys) {
        root = root.child(error_box(&err, t));
    }
    if m3_loading(s, &keys) && data.is_none() {
        return root.child(loading_box(
            &loc(s, "正在加载插件…", "Loading plugins…"),
            t,
            k,
        ));
    }
    let Some(value) = data else {
        return root.child(empty_box(
            &loc(s, "暂无插件数据", "No plugin data yet"),
            &loc(
                s,
                "点击刷新加载插件与商店目录。",
                "Refresh to load installed plugins and the store catalog.",
            ),
            t,
        ));
    };
    if !field_bool(value, "available", true) {
        return root.child(host_only_box(s, "插件商店", "Plugin Store", t));
    }
    let installed = field_arr(value, "installed");
    let catalog = field_arr(value, "catalog");
    let sources = field_arr(value, "sources");

    if s.m3.store_tab == StoreTab::Sources {
        let mut list = col().key("m3-store-sources").w_full().gap(10.0);
        if sources.is_empty() {
            list = list.child(empty_box(
                &loc(s, "暂无插件来源", "No plugin sources"),
                &loc(
                    s,
                    "插件市场来源会显示在这里。",
                    "Configured marketplaces will appear here.",
                ),
                t,
            ));
        } else {
            for source in sources {
                let sid = field_str(source, "id").to_string();
                let name = field_str(source, "name");
                let url = field_str(source, "url");
                let enabled = field_bool(source, "enabled", true);
                let mut info = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(8.0)
                        .child(
                            text(if name.is_empty() { sid.as_str() } else { name }.to_string())
                                .font(ty.base_medium)
                                .color(t.foreground)
                                .truncate()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0),
                        )
                        .child(if enabled {
                            badge(&loc(s, "已启用", "Enabled"), BadgeTone::Success, t)
                        } else {
                            badge(&loc(s, "已停用", "Disabled"), BadgeTone::Neutral, t)
                        }),
                );
                if !url.is_empty() {
                    info = info.child(
                        text(url.to_string())
                            .font(ty.mono_sm)
                            .color(t.foreground_subtle)
                            .truncate()
                            .w_full(),
                    );
                }
                list = list.child(card(t).child(info));
            }
        }
        return root.child(list);
    }

    let query = s.m3.store_search.text.trim().to_ascii_lowercase();
    root = root.child(m3_search_input(
        &s.m3.store_search,
        "m3-store-search",
        &loc(s, "搜索插件…", "Search plugins…"),
        t,
        k,
        |s: &mut AppState| &mut s.m3.store_search,
        |s: &mut AppState, tx: &mut Tx| {
            if s.m3.store_search.text.is_empty() {
                s.close_ecosystem_modal();
                tx.instant();
                tx.focus_when_shown("composer-input", false);
            } else {
                s.m3.store_search.clear();
                tx.instant();
            }
        },
    ));

    if let Some(selected) = s.m3.selected_store_plugin.clone() {
        let inst = find_entry(installed, &selected);
        let cat = find_entry(catalog, &selected);
        if inst.is_some() || cat.is_some() {
            root = root.child(plugin_detail_card(&selected, inst, cat, s, t));
        }
    }

    let filtered_installed: Vec<&Value> = installed
        .iter()
        .filter(|entry| matches_query(*entry, &query))
        .collect();
    let mut installed_section = col().key("m3-store-installed").w_full().gap(10.0).child(
        row()
            .w_full()
            .items_center()
            .gap(8.0)
            .child(
                text(loc(s, "已安装", "Installed"))
                    .font(ty.sm_medium)
                    .color(t.foreground)
                    .grow(1.0),
            )
            .child(badge(
                &format!("{}", filtered_installed.len()),
                BadgeTone::Neutral,
                t,
            )),
    );
    if filtered_installed.is_empty() {
        installed_section = installed_section.child(
            text(loc(
                s,
                if query.is_empty() {
                    "尚未安装插件"
                } else {
                    "没有匹配的已安装插件"
                },
                if query.is_empty() {
                    "No plugins installed yet"
                } else {
                    "No installed plugins match your search"
                },
            ))
            .font(ty.sm)
            .color(t.foreground_subtle),
        );
    } else {
        for entry in filtered_installed {
            let id = field_str(entry, "id").to_string();
            let cat = find_entry(catalog, &id);
            let selected = s.m3.selected_store_plugin.as_deref() == Some(id.as_str());
            installed_section = installed_section.child(plugin_card(
                "installed",
                &id,
                Some(entry),
                cat,
                selected,
                s,
                t,
            ));
        }
    }
    root = root.child(installed_section);

    let filtered_catalog: Vec<&Value> = catalog
        .iter()
        .filter(|entry| match s.m3.store_tab {
            StoreTab::All => true,
            StoreTab::Public => {
                let source = field_str(*entry, "source");
                source.is_empty() || source == "official" || source == "public"
            }
            StoreTab::Community => field_str(*entry, "source") == "community",
            StoreTab::Personal => field_str(*entry, "source") == "personal",
            StoreTab::Sources => true,
        })
        .filter(|entry| matches_query(*entry, &query))
        .collect();
    let mut catalog_section = col().key("m3-store-catalog").w_full().gap(10.0).child(
        row()
            .w_full()
            .items_center()
            .gap(8.0)
            .child(
                text(loc(s, "插件目录", "Catalog"))
                    .font(ty.sm_medium)
                    .color(t.foreground)
                    .grow(1.0),
            )
            .child(badge(
                &format!("{}", filtered_catalog.len()),
                BadgeTone::Neutral,
                t,
            )),
    );
    if filtered_catalog.is_empty() {
        catalog_section = catalog_section.child(empty_box(
            &loc(s, "未找到插件", "No plugins found"),
            &loc(
                s,
                "尝试其他分类或搜索关键词。",
                "Try another category or search term.",
            ),
            t,
        ));
    } else {
        for entry in filtered_catalog {
            let id = field_str(entry, "id").to_string();
            let inst = find_entry(installed, &id);
            let selected = s.m3.selected_store_plugin.as_deref() == Some(id.as_str());
            catalog_section = catalog_section.child(plugin_card(
                "catalog",
                &id,
                inst,
                Some(entry),
                selected,
                s,
                t,
            ));
        }
    }
    root.child(catalog_section)
}

pub fn bots_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let keys = ["bots", "bots.list", "bots.mutate"];
    let data = s.m3_get("bots");
    let mut root = col().key("m3-ecosystem-bots").w_full().gap(14.0);

    let mut header = row()
        .key("m3-bots-header")
        .w_full()
        .items_center()
        .gap(8.0)
        .child(
            text(loc(s, "消息渠道机器人", "Messaging bots"))
                .font(ty.sm_medium)
                .color(t.foreground)
                .grow(1.0),
        );
    if let Some(value) = data {
        if field_bool(value, "running", false) {
            header = header.child(badge(&loc(s, "运行中", "Running"), BadgeTone::Success, t));
        } else {
            header = header.child(badge(&loc(s, "未运行", "Stopped"), BadgeTone::Neutral, t));
        }
    }
    header = header.child(pill_btn(
        "m3-bot-add",
        &loc(s, "添加机器人", "Add bot"),
        s.m3.bot_form_open,
        false,
        false,
        |s: &mut AppState, tx: &mut Tx| {
            if s.m3.bot_form_open {
                close_bot_form(s);
            } else {
                close_bot_form(s);
                s.m3.bot_form_open = true;
            }
            tx.instant();
        },
        t,
    ));
    header = header.child(icon_btn(
        "m3-bots-refresh",
        &icons::REFRESH_CW,
        &loc(s, "刷新机器人", "Refresh bots"),
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.m3_rpc("bots.list", json!({}));
        },
        t,
    ));
    root = root.child(header);

    if let Some(err) = m3_error(s, &keys) {
        root = root.child(error_box(&err, t).key("m3-bots-error"));
    }
    let notice_text = s.m3.status_notice.clone().or_else(|| {
        s.m3_get("botTest").and_then(|value| {
            let direct = field_str(value, "message");
            if !direct.trim().is_empty() {
                Some(direct.to_string())
            } else {
                value
                    .get("result")
                    .map(|result| field_str(result, "message").to_string())
                    .filter(|message| !message.trim().is_empty())
            }
        })
    });
    if let Some(notice) = notice_text {
        if let Some(notice_el) = notice_row(s, t, "m3-bots-notice", &notice) {
            root = root.child(notice_el);
        }
    }

    if s.m3.bot_form_open {
        let mut provider_row = row().w_full().items_center().gap(6.0).flex_wrap();
        for (provider, zh, en, key) in [
            ("feishu", "飞书", "Feishu", "m3-bot-provider-feishu"),
            ("lark", "Lark", "Lark", "m3-bot-provider-lark"),
            (
                "telegram",
                "Telegram",
                "Telegram",
                "m3-bot-provider-telegram",
            ),
            ("weixin", "企业微信", "WeCom", "m3-bot-provider-weixin"),
            ("webhook", "Webhook", "Webhook", "m3-bot-provider-webhook"),
        ] {
            let label = loc(s, zh, en);
            provider_row = provider_row.child(pill_btn(
                key,
                &label,
                s.m3.bot_provider == provider,
                false,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.m3.bot_provider = provider.to_string();
                    tx.instant();
                },
                t,
            ));
        }
        let form = col()
            .key("m3-bot-form")
            .w_full()
            .radius(12.0)
            .fill(t.card)
            .border(1.0, t.border)
            .padding(16.0)
            .gap(10.0)
            .child(
                text(loc(s, "添加机器人", "Add bot"))
                    .font(ty.sm_medium)
                    .color(t.foreground),
            )
            .child(field_group(
                loc(s, "名称", "Name"),
                m3_input(
                    &s.m3.bot_name,
                    "m3-bot-name",
                    &loc(s, "例如：研发助手", "e.g. Dev assistant"),
                    false,
                    t,
                    k,
                    |s: &mut AppState| &mut s.m3.bot_name,
                    escape_bot_form,
                ),
                t,
            ))
            .child(field_group(loc(s, "渠道", "Channel"), provider_row, t))
            .child(field_group(
                loc(s, "密钥", "Secret"),
                m3_input(
                    &s.m3.bot_secret,
                    "m3-bot-secret",
                    &loc(
                        s,
                        "输入机器人密钥（仅写入）",
                        "Enter bot secret (write-only)",
                    ),
                    true,
                    t,
                    k,
                    |s: &mut AppState| &mut s.m3.bot_secret,
                    escape_bot_form,
                ),
                t,
            ))
            .child(
                text(loc(
                    s,
                    "密钥仅用于保存，不会显示或回读。",
                    "Secrets are write-only and never displayed or read back.",
                ))
                .font(ty.xs)
                .color(t.foreground_subtle)
                .wrap()
                .w_full()
                .min_w(0.0),
            )
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(pill_btn(
                        "m3-bot-save",
                        &loc(s, "保存", "Save"),
                        false,
                        true,
                        false,
                        |s: &mut AppState, tx: &mut Tx| {
                            let name = s.m3.bot_name.text.trim().to_string();
                            if name.is_empty() {
                                return;
                            }
                            let provider = s.m3.bot_provider.clone();
                            let secret = s.m3.bot_secret.text.clone();
                            let payload = json!({
                                "name": name,
                                "provider": provider,
                                "secret": secret,
                            });
                            s.m3.bot_secret.clear();
                            s.m3_rpc("bots.mutate", json!({"action": "save", "payload": payload}));
                            close_bot_form(s);
                            tx.instant();
                        },
                        t,
                    ))
                    .child(pill_btn(
                        "m3-bot-cancel",
                        &loc(s, "取消", "Cancel"),
                        false,
                        false,
                        false,
                        |s: &mut AppState, tx: &mut Tx| {
                            close_bot_form(s);
                            tx.instant();
                        },
                        t,
                    )),
            );
        root = root.child(form);
    }

    if m3_loading(s, &keys) && data.is_none() {
        return root.child(
            loading_box(&loc(s, "正在加载机器人…", "Loading bots…"), t, k).key("m3-bots-loading"),
        );
    }
    let Some(value) = data else {
        return root.child(
            empty_box(
                &loc(s, "暂无机器人", "No bots yet"),
                &loc(
                    s,
                    "点击“添加机器人”连接消息渠道。",
                    "Use Add bot to connect a messaging channel.",
                ),
                t,
            )
            .key("m3-bots-empty"),
        );
    };
    if !field_bool(value, "available", true) {
        return root.child(host_only_box(s, "机器人", "Bots", t).key("m3-bots-host-only"));
    }
    let issues = field_arr(value, "storageIssues");
    if !issues.is_empty() {
        let mut issue_card = col()
            .key("m3-bot-storage-issues")
            .w_full()
            .radius(12.0)
            .fill(t.card)
            .border(1.0, t.border)
            .padding(14.0)
            .gap(6.0)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.warning))
                    .child(
                        text(loc(s, "存储问题", "Storage issues"))
                            .font(ty.sm_medium)
                            .color(t.foreground),
                    ),
            );
        for issue in issues {
            if let Some(issue_text) = issue.as_str() {
                if !issue_text.trim().is_empty() {
                    issue_card = issue_card.child(
                        text(issue_text.to_string())
                            .font(ty.sm)
                            .color(t.foreground_subtle)
                            .wrap()
                            .w_full()
                            .min_w(0.0),
                    );
                }
            }
        }
        root = root.child(issue_card);
    }
    let bots = field_arr(value, "bots");
    if bots.is_empty() {
        return root.child(
            empty_box(
                &loc(s, "暂无机器人", "No bots yet"),
                &loc(
                    s,
                    "点击“添加机器人”连接消息渠道。",
                    "Use Add bot to connect a messaging channel.",
                ),
                t,
            )
            .key("m3-bots-empty"),
        );
    }
    let mut list = col().key("m3-bots-list").w_full().gap(10.0);
    for bot in bots {
        let id = field_str(bot, "id").to_string();
        let name = field_str(bot, "name").to_string();
        let provider = field_str(bot, "provider").to_string();
        let enabled = field_bool(bot, "enabled", true);
        let status = field_str(bot, "status").to_string();
        let has_secret = field_bool(bot, "hasSecret", false);
        let workspace = field_str(bot, "workspacePath").to_string();
        let bind_code = field_str(bot, "bindCode").to_string();

        let toggle_id = id.clone();
        let test_id = id.clone();
        let reset_id = id.clone();
        let delete_id = id.clone();
        let confirm_tag = format!("bot:{}", id);
        let confirming = s.m3.confirm_delete_key.as_deref() == Some(confirm_tag.as_str());
        let delete_confirm_tag = confirm_tag.clone();

        let mut head = row().w_full().items_center().gap(8.0).flex_wrap().child(
            text(if name.is_empty() { id.clone() } else { name })
                .font(ty.base_medium)
                .color(t.foreground)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
        if !provider.is_empty() {
            head = head.child(badge(&provider, BadgeTone::Neutral, t));
        }
        if !status.is_empty() {
            head = head.child(badge(&status, tone_for_status(&status), t));
        }
        if has_secret {
            head = head.child(badge(
                &loc(s, "已配置密钥", "Secret configured"),
                BadgeTone::Success,
                t,
            ));
        } else {
            head = head.child(badge(
                &loc(s, "未配置密钥", "No secret"),
                BadgeTone::Neutral,
                t,
            ));
        }
        head = head.child(toggle_btn(
            &format!("m3-bot-toggle-{}", id),
            enabled,
            move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.m3_rpc(
                    "bots.mutate",
                    json!({
                        "action": "toggle",
                        "id": toggle_id.clone(),
                        "payload": {"enabled": !enabled},
                    }),
                );
            },
            t,
        ));
        let mut card_el = col()
            .key(format!("m3-bot-{}", id))
            .w_full()
            .radius(12.0)
            .fill(t.card)
            .border(1.0, t.border)
            .padding(16.0)
            .gap(10.0)
            .child(head);
        let has_meta = !bind_code.is_empty() || !workspace.is_empty();
        if has_meta {
            let mut meta = row().w_full().items_center().gap(8.0).flex_wrap();
            if !bind_code.is_empty() {
                meta = meta.child(
                    text(format!("{}: {}", loc(s, "绑定码", "Bind code"), bind_code))
                        .font(ty.mono_sm)
                        .color(t.foreground_subtle),
                );
            }
            if !workspace.is_empty() {
                meta = meta.child(
                    text(workspace)
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .truncate()
                        .max_w(260.0),
                );
            }
            card_el = card_el.child(meta);
        }
        let actions = row()
            .w_full()
            .items_center()
            .gap(6.0)
            .flex_wrap()
            .child(pill_btn(
                &format!("m3-bot-test-{}", id),
                &loc(s, "测试连接", "Test"),
                false,
                false,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    s.m3_rpc(
                        "bots.mutate",
                        json!({"action": "test", "id": test_id.clone()}),
                    );
                },
                t,
            ))
            .child(pill_btn(
                &format!("m3-bot-reset-{}", id),
                &loc(s, "重置状态", "Reset state"),
                false,
                false,
                false,
                move |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    s.m3_rpc(
                        "bots.mutate",
                        json!({"action": "resetState", "id": reset_id.clone()}),
                    );
                },
                t,
            ))
            .child(pill_btn(
                &format!("m3-bot-delete-{}", id),
                &if confirming {
                    loc(s, "确认删除", "Confirm delete")
                } else {
                    loc(s, "删除", "Delete")
                },
                confirming,
                false,
                true,
                move |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    if s.m3.confirm_delete_key.as_deref() == Some(delete_confirm_tag.as_str()) {
                        s.m3_rpc(
                            "bots.mutate",
                            json!({"action": "delete", "id": delete_id.clone()}),
                        );
                        s.m3.confirm_delete_key = None;
                    } else {
                        s.m3.confirm_delete_key = Some(delete_confirm_tag.clone());
                    }
                },
                t,
            ));
        card_el = card_el.child(actions);
        list = list.child(card_el);
    }
    root.child(list)
}

#[allow(dead_code)]
pub fn share_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let Some(session) = s.active_session() else {
        return col().key("m3-ecosystem-share").w_full().gap(14.0).child(
            empty_box(
                &loc(s, "没有活动会话", "No active session"),
                &loc(
                    s,
                    "打开一个会话后再分享。",
                    "Open a conversation before sharing it.",
                ),
                t,
            )
            .key("m3-share-empty"),
        );
    };
    let session_id = session.session_id.clone();
    let session_title = if session.title.trim().is_empty() {
        session_id.clone()
    } else {
        session.title.clone()
    };
    let workspace_path = session.workspace_path.clone();
    let workspace_identity = session.workspace_identity.clone();

    let mut root = col().key("m3-ecosystem-share").w_full().gap(14.0);

    root = root.child(
        card(t)
            .key("m3-share-session")
            .child(
                text(loc(s, "当前会话", "Active conversation"))
                    .font(ty.xs_medium)
                    .color(t.foreground_subtle),
            )
            .child(
                text(session_title)
                    .font(ty.base_medium)
                    .color(t.foreground)
                    .truncate()
                    .w_full(),
            )
            .child(
                text(format!("{}: {}", loc(s, "会话", "Session"), session_id))
                    .font(ty.mono_sm)
                    .color(t.foreground_subtle)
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

    let mut options = col()
        .key("m3-share-options")
        .w_full()
        .radius(12.0)
        .fill(t.card)
        .border(1.0, t.border)
        .padding(16.0)
        .gap(12.0);

    let mut visibility_pills = row().w_full().items_center().gap(6.0).flex_wrap();
    for (value, zh, en, key) in [
        (
            "link",
            "拥有链接的人可查看",
            "Anyone with link",
            "m3-share-visibility-link",
        ),
        (
            "private",
            "仅自己可见",
            "Only me",
            "m3-share-visibility-private",
        ),
    ] {
        let label = loc(s, zh, en);
        visibility_pills = visibility_pills.child(pill_btn(
            key,
            &label,
            s.m3.share_visibility == value,
            false,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                s.m3.share_visibility = value.to_string();
                tx.instant();
            },
            t,
        ));
    }
    options = options.child(field_group(
        loc(s, "可见范围", "Visibility"),
        visibility_pills,
        t,
    ));

    let mut expiry_pills = row().w_full().items_center().gap(6.0).flex_wrap();
    for option in [1u32, 7, 30] {
        let label = if option == 1 {
            loc(s, "1 天", "1 day")
        } else {
            loc(s, &format!("{} 天", option), &format!("{} days", option))
        };
        let key = format!("m3-share-expires-{}", option);
        expiry_pills = expiry_pills.child(pill_btn(
            &key,
            &label,
            s.m3.share_expires_days == option,
            false,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                s.m3.share_expires_days = option;
                tx.instant();
            },
            t,
        ));
    }
    options = options.child(field_group(loc(s, "有效期", "Expires in"), expiry_pills, t));

    options = options.child(setting_row(
        &loc(s, "允许导入", "Allow import"),
        &loc(
            s,
            "获得链接的人可以将分享内容导入到自己的工作区。",
            "Anyone with the link can import this share into their workspace.",
        ),
        toggle_btn(
            "m3-share-importable",
            s.m3.share_importable,
            |s: &mut AppState, tx: &mut Tx| {
                s.m3.share_importable = !s.m3.share_importable;
                tx.instant();
            },
            t,
        ),
        t,
    ));
    root = root.child(options);

    let publish_session_id = session_id.clone();
    let publish_workspace_path = workspace_path.clone();
    let publish_workspace_identity = workspace_identity.clone();
    let publishing = s.m3_is_loading("sharePublished");
    let mut publish_row = row()
        .key("m3-share-publish-row")
        .w_full()
        .items_center()
        .gap(8.0)
        .child(pill_btn(
            "m3-share-publish",
            &loc(s, "发布分享", "Publish share"),
            false,
            true,
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                if s.m3_is_loading("sharePublished") {
                    return;
                }
                let visibility = s.m3.share_visibility.clone();
                let expires = s.m3.share_expires_days.max(1);
                let importable = s.m3.share_importable;
                let mut payload = json!({
                    "sessionId": publish_session_id.clone(),
                    "workspacePath": publish_workspace_path.clone(),
                    "visibility": visibility,
                    "expiresInDays": expires,
                    "importable": importable,
                });
                if let Some(identity) = publish_workspace_identity.as_deref() {
                    if !identity.trim().is_empty() {
                        payload["workspaceIdentity"] = Value::String(identity.to_string());
                    }
                }
                s.m3.confirm_delete_key = None;
                s.m3_rpc("shares.publish", payload);
                tx.instant();
            },
            t,
        ));
    publish_row = publish_row.child(
        text(loc(
            s,
            "发布后可复制链接，或在设置中管理已有分享。",
            "After publishing, copy the link or manage shares in Settings.",
        ))
        .font(ty.xs)
        .color(t.foreground_subtle)
        .wrap()
        .grow(1.0)
        .shrink()
        .min_w(0.0),
    );
    root = root.child(publish_row);

    if publishing {
        root = root.child(
            loading_box(&loc(s, "正在发布分享…", "Publishing share…"), t, k)
                .key("m3-share-publishing"),
        );
    }
    if let Some(err) = s.m3_error("sharePublished") {
        root = root.child(error_box(&err, t).key("m3-share-error"));
    }
    let publish_failed = s.m3_error("sharePublished").is_some();
    if let Some(value) = s
        .m3_get("sharePublished")
        .filter(|_| !publish_failed && !publishing)
    {
        let ok = field_bool(value, "ok", true);
        if !ok {
            let message = {
                let msg = field_str(value, "message");
                if msg.is_empty() {
                    field_str(value, "error").to_string()
                } else {
                    msg.to_string()
                }
            };
            if !message.is_empty() && s.m3_error("sharePublished").is_none() {
                root = root.child(error_box(&message, t).key("m3-share-publish-error"));
            }
        } else {
            let share = value.get("share");
            let url = {
                let direct = field_str(value, "url");
                if !direct.is_empty() {
                    direct.to_string()
                } else {
                    share
                        .map(|item| field_str(item, "url").to_string())
                        .unwrap_or_default()
                }
            };
            let expires_at = share
                .map(|item| field_time(item, "expiresAt"))
                .unwrap_or_default();
            let visibility = share
                .map(|item| field_str(item, "visibility").to_string())
                .unwrap_or_default();
            let importable = share
                .map(|item| field_bool(item, "importable", false))
                .unwrap_or(false);
            let mut result = col()
                .key("m3-share-result")
                .w_full()
                .radius(12.0)
                .fill(t.card)
                .border(1.0, t.border)
                .padding(16.0)
                .gap(10.0)
                .child(
                    row()
                        .key("m3-share-result-header")
                        .w_full()
                        .items_center()
                        .gap(8.0)
                        .child(badge(&loc(s, "已发布", "Published"), BadgeTone::Success, t))
                        .child(
                            text(loc(s, "分享链接", "Share link"))
                                .font(ty.sm_medium)
                                .color(t.foreground)
                                .grow(1.0),
                        ),
                );
            if !url.is_empty() {
                result = result.child(
                    text(url.clone())
                        .key("m3-share-result-url")
                        .font(ty.mono_sm)
                        .color(t.foreground)
                        .wrap()
                        .w_full()
                        .min_w(0.0),
                );
            }
            let mut meta_bits: Vec<String> = Vec::new();
            if !visibility.is_empty() {
                meta_bits.push(format!(
                    "{}: {}",
                    loc(s, "可见范围", "Visibility"),
                    visibility
                ));
            }
            if !expires_at.is_empty() {
                meta_bits.push(format!("{}: {}", loc(s, "过期时间", "Expires"), expires_at));
            }
            if share.is_some() {
                meta_bits.push(format!(
                    "{}: {}",
                    loc(s, "允许导入", "Importable"),
                    if importable {
                        loc(s, "是", "Yes")
                    } else {
                        loc(s, "否", "No")
                    }
                ));
            }
            if !meta_bits.is_empty() {
                result = result.child(
                    text(meta_bits.join(" · "))
                        .key("m3-share-result-meta")
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .wrap()
                        .w_full(),
                );
            }
            let copy_url = url.clone();
            let mut result_actions = row()
                .key("m3-share-result-actions")
                .w_full()
                .items_center()
                .gap(6.0)
                .flex_wrap();
            if !copy_url.is_empty() {
                result_actions = result_actions.child(pill_btn(
                    "m3-share-copy-published",
                    &loc(s, "复制链接", "Copy link"),
                    false,
                    false,
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        tx.copy(copy_url.clone());
                        let notice = loc(s, "已复制分享链接", "Share link copied");
                        s.m3.status_notice = Some(notice);
                        tx.instant();
                    },
                    t,
                ));
            }
            result_actions = result_actions.child(pill_btn(
                "m3-share-manage",
                &loc(s, "管理分享", "Manage shares"),
                false,
                true,
                false,
                |s: &mut AppState, tx: &mut Tx| {
                    s.close_ecosystem_modal();
                    s.open_settings_section(SettingsSection::Shares);
                    tx.instant();
                },
                t,
            ));
            result = result.child(result_actions);
            root = root.child(result);
        }
    } else {
        root = root.child(
            row()
                .key("m3-share-manage-row")
                .w_full()
                .items_center()
                .justify_end()
                .child(pill_btn(
                    "m3-share-manage-empty",
                    &loc(s, "管理分享", "Manage shares"),
                    false,
                    false,
                    false,
                    |s: &mut AppState, tx: &mut Tx| {
                        s.close_ecosystem_modal();
                        s.open_settings_section(SettingsSection::Shares);
                        tx.instant();
                    },
                    t,
                )),
        );
    }
    if let Some(notice_el) = status_notice_row(s, t, "m3-share-notice") {
        root = root.child(notice_el);
    }
    root
}
