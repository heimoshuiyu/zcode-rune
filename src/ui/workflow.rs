//! Dynamic Workflow read-only timeline card (Phase 2/3 §3).
//!
//! `view_run` renders one `WorkflowRun` as a calm, high-density card: a top bar
//! with workflow icon, title, status pill, total duration and completion
//! progress, the optional run summary, and a vertical node timeline. Each node
//! gets a left-rail status dot and connector, a compact header row (kind tag,
//! label, dependency badges, step duration, status icon), optional summary,
//! destructive error box and an expandable monospace detail block.

use rune::{
    Color, Cursor, Curve, Cx, Easing, El, GrowthSpec, Icon, ScrollSpec, Spring, TextStyle,
    Transition, Tx, col, el, row, spacer, text,
};
use rune_kit::{Kit, ScrollBar};

use crate::i18n::Locale;
use crate::icons;
use crate::protocol::{WorkflowRun, WorkflowRunNode};
use crate::state::AppState;
use crate::theme::{ZCodeTokens, ZCodeType};

const WORKFLOW_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect width="8" height="8" x="3" y="3" rx="2"/><path d="M7 11v4a2 2 0 0 0 2 2h4"/><rect width="8" height="8" x="13" y="13" rx="2"/></svg>"#;
static WORKFLOW_ICON: Icon = Icon::svg("lucide:workflow", WORKFLOW_SVG);

/// Slot index used inside `AppState::tool_expanded` for workflow node rows.
/// The first tuple component is the node's unique `wf-node-{run}-{node}` key,
/// so these entries never collide with timeline tool rows.
const NODE_TOGGLE_SLOT: i64 = 0;

#[derive(Clone, Copy)]
struct StatusColors {
    bg: Color,
    fg: Color,
    solid: Color,
}

fn status_colors(status: &str, t: &ZCodeTokens) -> StatusColors {
    match status {
        "running" => StatusColors {
            bg: t.progress_surface,
            fg: t.progress_surface_foreground,
            solid: t.progress_surface_foreground,
        },
        "completed" => StatusColors {
            bg: t.success_surface,
            fg: t.success_surface_foreground,
            solid: t.success,
        },
        "failed" => StatusColors {
            bg: t.destructive_surface,
            fg: t.destructive_surface_foreground,
            solid: t.destructive,
        },
        "blocked" => StatusColors {
            bg: t.warning_surface,
            fg: t.warning_surface_foreground,
            solid: t.warning,
        },
        _ => StatusColors {
            bg: t.surface,
            fg: t.foreground_subtle,
            solid: t.foreground_subtle,
        },
    }
}

fn pick_text(s: &AppState, zh: &'static str, en: &'static str) -> String {
    if matches!(s.locale, Locale::EnUs) {
        en.to_string()
    } else {
        zh.to_string()
    }
}

fn status_label(s: &AppState, status: &str) -> String {
    match status {
        "running" => pick_text(s, "运行中", "Running"),
        "completed" => pick_text(s, "已完成", "Completed"),
        "failed" => pick_text(s, "失败", "Failed"),
        "blocked" => pick_text(s, "已阻塞", "Blocked"),
        "pending" => pick_text(s, "等待中", "Pending"),
        other if !other.trim().is_empty() => other.to_string(),
        _ => pick_text(s, "等待中", "Pending"),
    }
}

/// Format a duration as milliseconds under one second, otherwise seconds with
/// up to two decimals (`320ms`, `1.2s`, `4.28s`).
fn format_duration(ms: i64) -> String {
    let ms = ms.max(0);
    if ms < 1000 {
        return format!("{ms}ms");
    }
    let whole = ms / 1000;
    let rem = ms % 1000;
    if rem == 0 {
        format!("{whole}s")
    } else if rem % 100 == 0 {
        format!("{whole}.{}s", rem / 100)
    } else {
        format!("{whole}.{:02}s", rem / 10)
    }
}

fn run_duration_text(run: &WorkflowRun) -> String {
    if let Some(ms) = run.duration_ms {
        return format_duration(ms);
    }
    if let Some(finished) = run.finished_at {
        if run.started_at > 0 && finished >= run.started_at {
            return format_duration(finished - run.started_at);
        }
    }
    if run.is_running() {
        "…".to_string()
    } else {
        "0ms".to_string()
    }
}

fn status_pill(s: &AppState, status: &str, t: &ZCodeTokens, ty: ZCodeType, k: &Kit) -> El {
    let colors = status_colors(status, t);
    let indicator = if status == "running" {
        rune_kit::Loader::new()
            .size(10.0)
            .color(colors.solid)
            .period(1.0)
            .essential(true)
            .build(k)
            .shrink_by(0.0)
    } else {
        el().size(6.0, 6.0)
            .radius(3.0)
            .fill(colors.solid)
            .shrink_by(0.0)
    };
    row()
        .h(20.0)
        .px(7.0)
        .gap(5.0)
        .items_center()
        .radius(t.radius_full)
        .fill(colors.bg)
        .shrink_by(0.0)
        .child(indicator)
        .child(
            text(status_label(s, status))
                .font(ty.xs_medium)
                .color(colors.fg)
                .nowrap(),
        )
}

fn node_dot(status: &str, colors: StatusColors, t: &ZCodeTokens, k: &Kit) -> El {
    let dot = match status {
        "pending" => el()
            .size(8.0, 8.0)
            .radius(4.0)
            .border(1.5, t.foreground_subtle),
        "running" => rune_kit::Loader::new()
            .size(14.0)
            .color(colors.solid)
            .period(1.0)
            .essential(true)
            .build(k),
        "failed" | "blocked" => el()
            .size(14.0, 14.0)
            .radius(7.0)
            .fill(colors.solid.alpha(0.16))
            .center()
            .child(el().size(7.0, 7.0).radius(3.5).fill(colors.solid)),
        _ => el().size(8.0, 8.0).radius(4.0).fill(colors.solid),
    };
    el().w(16.0).h(20.0).center().child(dot)
}

fn node_status_icon(status: &str, t: &ZCodeTokens, k: &Kit) -> El {
    match status {
        "completed" => icons::icon_el(&icons::CHECK, t.icon_size_sm, t.success).shrink_by(0.0),
        "failed" => icons::icon_el(&icons::CIRCLE_X, t.icon_size_sm, t.destructive).shrink_by(0.0),
        "blocked" => icons::icon_el(&icons::CIRCLE_ALERT, t.icon_size_sm, t.warning).shrink_by(0.0),
        "running" => rune_kit::Loader::new()
            .size(t.icon_size_sm)
            .color(t.progress_surface_foreground)
            .period(1.0)
            .essential(true)
            .build(k)
            .shrink_by(0.0),
        _ => icons::icon_el(&icons::CIRCLE, t.icon_size_sm, t.foreground_subtle).shrink_by(0.0),
    }
}

fn dep_label(run: &WorkflowRun, dep: &str) -> String {
    if let Some(node) = run.nodes.iter().find(|node| node.id == dep) {
        if !node.label.trim().is_empty() {
            return node.label.clone();
        }
    }
    dep.to_string()
}

fn dep_badge(name: String, t: &ZCodeTokens, ty: ZCodeType) -> El {
    row()
        .h(18.0)
        .px(5.0)
        .gap(3.0)
        .items_center()
        .radius(t.radius_sm)
        .fill(t.surface)
        .shrink_by(0.0)
        .child(icons::icon_el(&icons::ARROW_RIGHT, 10.0, t.foreground_subtle).shrink_by(0.0))
        .child(
            text(name)
                .font(ty.xs)
                .color(t.foreground_subtle)
                .truncate()
                .max_w(110.0),
        )
}

fn error_box(message: &str, run_id: &str, node_id: &str, t: &ZCodeTokens, ty: ZCodeType) -> El {
    row()
        .key(format!("wf-node-error-{run_id}-{node_id}"))
        .w_full()
        .items_start()
        .gap(6.0)
        .fill(t.destructive_surface)
        .border(1.0, t.destructive.alpha(0.28))
        .radius(t.radius_lg)
        .px(10.0)
        .py(8.0)
        .child(icons::icon_el(&icons::TRIANGLE_ALERT, t.icon_size_sm, t.destructive).shrink_by(0.0))
        .child(
            text(message.to_string())
                .font(ty.sm)
                .color(t.destructive_surface_foreground)
                .wrap()
                .wrap_anywhere()
                .selectable(true)
                .grow(1.0)
                .min_w(0.0),
        )
}

fn node_view(
    s: &AppState,
    t: &ZCodeTokens,
    ty: ZCodeType,
    k: &Kit,
    run: &WorkflowRun,
    node: &WorkflowRunNode,
    is_last: bool,
) -> El {
    let colors = status_colors(&node.status, t);
    let node_key = format!("wf-node-{}-{}", run.id, node.id);
    let has_detail = node
        .detail
        .as_deref()
        .is_some_and(|detail| !detail.trim().is_empty());
    // Running and failed nodes open by default; the disclosure bit stores a
    // user toggle so the default stays deterministic without extra state.
    let default_open = matches!(node.status.as_str(), "running" | "failed");
    let toggled = s.is_tool_expanded(&node_key, NODE_TOGGLE_SLOT);
    let expanded = if default_open { !toggled } else { toggled };

    let line_color = match node.status.as_str() {
        "running" => t.workflow_trace_strong,
        "pending" => t.workflow_rule,
        _ => t.workflow_trace,
    };

    let mut rail = col()
        .key(format!("wf-rail-{}-{}", run.id, node.id))
        .w(16.0)
        .shrink_by(0.0)
        .items_center();
    rail = rail.child(node_dot(&node.status, colors, t, k));
    if !is_last {
        rail = rail.child(
            el().w(1.5)
                .grow(1.0)
                .min_h(10.0)
                .radius(0.75)
                .fill(line_color),
        );
    }

    let kind_text = if node.kind.trim().is_empty() {
        "step".to_string()
    } else {
        node.kind.clone()
    };
    let kind_style = TextStyle::new(t.text_xs, 500.0).mono().lh(14.0);
    let kind_tag = row()
        .h(18.0)
        .px(5.0)
        .items_center()
        .radius(t.radius_sm)
        .fill(t.surface)
        .shrink_by(0.0)
        .child(
            text(kind_text)
                .font(kind_style)
                .color(t.foreground_subtle)
                .nowrap(),
        );

    let label_text = if node.label.trim().is_empty() {
        node.id.clone()
    } else {
        node.label.clone()
    };
    let status_text = status_label(s, &node.status);
    let duration_text = node.duration_ms.filter(|ms| *ms >= 0).map(format_duration);
    let mut a11y_parts = vec![label_text.clone(), status_text];
    if let Some(duration) = &duration_text {
        a11y_parts.push(duration.clone());
    }
    let a11y_label = a11y_parts.join(" · ");

    let mut head = row()
        .key(node_key.clone())
        .w_full()
        .min_w(0.0)
        .items_center()
        .gap(6.0)
        .py(1.0);
    if has_detail {
        let key_click = node_key.clone();
        head = head
            .cursor(Cursor::Pointer)
            .radius(t.radius_sm)
            .hover_fill(t.hover)
            .press_fill(t.selected)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(a11y_label)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                let _ = s.toggle_tool(&key_click, NODE_TOGGLE_SLOT);
                tx.animated();
            })
            .child(
                rune::icon(&icons::CHEVRON_RIGHT, 12.0)
                    .color(t.foreground_subtle)
                    .icon_rotation(if expanded {
                        std::f32::consts::FRAC_PI_2
                    } else {
                        0.0
                    })
                    .token_motion(k.motion.disclosure)
                    .a11y_hidden(),
            );
    } else {
        head = head.child(el().w(12.0));
    }
    head = head.child(kind_tag).child(
        text(label_text)
            .font(ty.base_medium)
            .color(t.foreground)
            .truncate()
            .shrink()
            .min_w(0.0),
    );

    if !node.depends_on.is_empty() {
        let max_badges = 2usize;
        for dep in node.depends_on.iter().take(max_badges) {
            head = head.child(dep_badge(dep_label(run, dep), t, ty));
        }
        if node.depends_on.len() > max_badges {
            head = head.child(
                row()
                    .h(18.0)
                    .px(5.0)
                    .items_center()
                    .radius(t.radius_sm)
                    .fill(t.surface)
                    .shrink_by(0.0)
                    .child(
                        text(format!("+{}", node.depends_on.len() - max_badges))
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .nowrap(),
                    ),
            );
        }
    }

    head = head.child(spacer());
    if let Some(duration) = duration_text {
        head = head.child(
            text(duration)
                .font(ty.xs_medium)
                .color(t.foreground_subtle)
                .nowrap(),
        );
    }
    head = head.child(node_status_icon(&node.status, t, k));

    let mut content = col()
        .w_full()
        .min_w(0.0)
        .gap(5.0)
        .growth(GrowthSpec::default());
    if !is_last {
        content = content.pb(14.0);
    }
    content = content.child(k.apply_interaction_motion(head));

    if let Some(summary) = node
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        content = content.child(
            text(summary.to_string())
                .key(format!("wf-node-summary-{}-{}", run.id, node.id))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .wrap()
                .wrap_anywhere()
                .max_w_full(),
        );
    }

    if let Some(message) = node
        .error
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        content = content.child(error_box(message, &run.id, &node.id, t, ty));
    }

    if has_detail && expanded {
        let detail = node.detail.as_deref().unwrap_or("").trim_end().to_string();
        content = content.child(
            col()
                .key(format!("wf-node-detail-{}-{}", run.id, node.id))
                .w_full()
                .clip_soft(0.0)
                .fold_glide(Spring::new(0.20, 0.0))
                .fold_feather(12.0)
                .fill(t.background)
                .border(0.5, t.border)
                .radius(t.radius_lg)
                .px(10.0)
                .py(8.0)
                .child(
                    col()
                        .w_full()
                        .max_h(180.0)
                        .scroll(ScrollSpec::default())
                        .child(
                            text(detail)
                                .font(ty.mono_sm)
                                .color(t.foreground_subtle)
                                .wrap()
                                .wrap_anywhere()
                                .selectable(true),
                        )
                        .scroll_bar(k),
                ),
        );
    }

    row()
        .key(format!("wf-node-item-{}-{}", run.id, node.id))
        .w_full()
        .items_stretch()
        .gap(10.0)
        .child(rail)
        .child(content)
}

/// Render a Dynamic Workflow run as a read-only timeline card.
pub fn view_run(
    s: &AppState,
    cx: &mut Cx<AppState>,
    t: &ZCodeTokens,
    k: &Kit,
    run: &WorkflowRun,
) -> El {
    let _ = &*cx;
    let ty = t.typography();
    let status = run.status.as_str();
    let title = if run.title.trim().is_empty() {
        run.id.clone()
    } else {
        run.title.clone()
    };
    let completed = run.completed_nodes();
    let total = run.nodes.len();
    let frac = if total == 0 {
        0.0
    } else {
        (completed as f32 / total as f32).clamp(0.0, 1.0)
    };
    let bar_color = status_colors(status, t).solid;
    let duration_text = run_duration_text(run);
    let count_text = format!("{completed}/{total}");

    let mut progress_track = row()
        .key(format!("wf-progress-{}", run.id))
        .w(72.0)
        .h(3.0)
        .shrink_by(0.0)
        .radius(1.5)
        .fill(t.surface_hover);
    if frac > 0.0 {
        progress_track =
            progress_track.child(row().h(3.0).w_frac(frac).radius(1.5).fill(bar_color));
    }

    let left = row()
        .key(format!("wf-title-{}", run.id))
        .items_center()
        .gap(8.0)
        .grow(1.0)
        .min_w(0.0)
        .child(
            icons::icon_el(&WORKFLOW_ICON, t.icon_size_default, t.foreground_subtle).shrink_by(0.0),
        )
        .child(
            text(title)
                .font(ty.base_medium)
                .color(t.foreground)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .child(status_pill(s, status, t, ty, k));

    let right = row()
        .key(format!("wf-meta-{}", run.id))
        .items_center()
        .gap(8.0)
        .shrink_by(0.0)
        .child(
            text(duration_text)
                .font(ty.xs_medium)
                .color(t.foreground_subtle)
                .nowrap(),
        )
        .child(
            text(count_text)
                .font(ty.xs_medium)
                .color(t.foreground_subtle)
                .nowrap(),
        )
        .child(progress_track);

    let top = row()
        .key(format!("wf-top-{}", run.id))
        .w_full()
        .items_center()
        .gap(10.0)
        .child(left)
        .child(right);

    let mut card = col()
        .key(format!("wf-run-{}", run.id))
        .w_full()
        .transition(Transition::offset(0.0, 6.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.28, Easing::EASE_OUT),
            Curve::tween(0.18, Easing::EASE_OUT),
        )
        .radius(16.0)
        .border(1.0, t.border)
        .fill(t.card)
        .padding(14.0)
        .gap(12.0)
        .child(top);

    if let Some(summary) = run
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        card = card.child(
            text(summary.to_string())
                .key(format!("wf-summary-{}", run.id))
                .font(ty.sm)
                .color(t.foreground_subtle)
                .wrap()
                .wrap_anywhere()
                .max_w_full(),
        );
    }

    let mut timeline = col()
        .key(format!("wf-timeline-{}", run.id))
        .w_full()
        .gap(0.0);
    if run.nodes.is_empty() {
        timeline = timeline.child(
            text(pick_text(s, "暂无节点", "No workflow nodes yet"))
                .font(ty.sm)
                .color(t.foreground_subtle),
        );
    } else {
        let last_index = run.nodes.len().saturating_sub(1);
        for (idx, node) in run.nodes.iter().enumerate() {
            timeline = timeline.child(node_view(s, t, ty, k, run, node, idx == last_index));
        }
    }

    card.child(timeline)
}
