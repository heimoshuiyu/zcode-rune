//! Left project/task sidebar — 1:1 ZCode workspace sidebar (Zai Light / Zai Dark).
//!
//! Wave 26a layout (ZCode `ProjectSidebar`): 48 px drag spacer → primary navigation
//! (New task / Automations / Plugin Marketplace) → task-list region (hairline + title +
//! Search/Filter icon buttons) → scrollable view-mode list → footer (account trigger +
//! profile popover + remote-control/settings).

use std::cell::RefCell;
use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;

use rune::{
    Color, Cursor, Cx, Edge, Effect, El, FileDialogOptions, FileDialogResult, Icon, Key, KeyEvent,
    Reveal, ScrollFade, ScrollSpec, Spring, SpringPair, Transition, Tx, col, el, row, text,
};
use rune_kit::{Kit, Loader, Placement, Popover, TextInput};

use crate::i18n::Locale;
use crate::icons::{self, icon_el};
use crate::m3_state::{EcosystemModal, MainView, SettingsSection, SidebarViewMode};
use crate::protocol::{ProjectSummary, SessionSummary, SessionsCreateParams};
use crate::state::{AppState, BridgeStatus, ThemePref, now_ms};
use crate::theme::ZCodeTokens;

macro_rules! local_icon {
    ($name:literal, $body:literal) => {
        Icon {
            name: $name,
            view: 24.0,
            body: concat!(
                "<g fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
                $body,
                "</g>"
            ),
        }
    };
}

// Lucide glyphs not present in `src/icons.rs` (owned by another worker in this wave).
static ICON_MESSAGE_CIRCLE_PLUS: Icon = local_icon!(
    "lucide:message-circle-plus",
    r#"<path d="M7.9 20A9 9 0 1 0 4 16.1L2 22Z"/><path d="M8 12h8"/><path d="M12 8v8"/>"#
);
static ICON_CALENDAR_CLOCK: Icon = local_icon!(
    "lucide:calendar-clock",
    r#"<path d="M21 7.5V6a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h3.5"/><path d="M16 2v4"/><path d="M8 2v4"/><path d="M3 10h5"/><path d="M17.5 17.5 16 16.3V14"/><circle cx="16" cy="16" r="6"/>"#
);
static ICON_LIST_FILTER: Icon = local_icon!(
    "lucide:list-filter",
    r#"<path d="M3 6h18"/><path d="M7 12h10"/><path d="M10 18h4"/>"#
);
static ICON_HASH: Icon = local_icon!(
    "lucide:hash",
    r#"<line x1="4" x2="20" y1="9" y2="9"/><line x1="4" x2="20" y1="15" y2="15"/><line x1="10" x2="8" y1="3" y2="21"/><line x1="16" x2="14" y1="3" y2="21"/>"#
);
static ICON_BELL: Icon = local_icon!(
    "lucide:bell",
    r#"<path d="M10.268 21a2 2 0 0 0 3.464 0"/><path d="M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326"/>"#
);
static ICON_SMARTPHONE: Icon = local_icon!(
    "lucide:smartphone",
    r#"<rect width="14" height="20" x="5" y="2" rx="2" ry="2"/><path d="M12 18h.01"/>"#
);
static ICON_LOG_IN: Icon = local_icon!(
    "lucide:log-in",
    r#"<path d="m10 17 5-5-5-5"/><path d="M15 12H3"/><path d="M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4"/>"#
);
static ICON_PENCIL_RULER: Icon = local_icon!(
    "lucide:pencil-ruler",
    r#"<path d="M13 7 8.7 2.7a2.41 2.41 0 0 0-3.4 0L2.7 5.3a2.41 2.41 0 0 0 0 3.4L7 13"/><path d="m8 6 2-2"/><path d="m18 16 2-2"/><path d="m17 11 4.3 4.3c.94.94.94 2.46 0 3.4l-2.6 2.6c-.94.94-2.46.94-3.4 0L11 17"/><path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/><path d="m15 5 4 4"/>"#
);
static ICON_ZOOM_IN: Icon = local_icon!(
    "lucide:zoom-in",
    r#"<circle cx="11" cy="11" r="8"/><line x1="21" x2="16.65" y1="21" y2="16.65"/><line x1="11" x2="11" y1="8" y2="14"/><line x1="8" x2="14" y1="11" y2="11"/>"#
);

fn is_zh(s: &AppState) -> bool {
    matches!(s.locale, Locale::ZhCn)
}

fn loc(s: &AppState, zh: &str, en: &str) -> String {
    if is_zh(s) {
        zh.to_string()
    } else {
        en.to_string()
    }
}

fn half_alpha(c: Color) -> Color {
    c.alpha(c.a * 0.5)
}

thread_local! {
    /// Project ids collapsed by the user in this window. Empty = all expanded (default).
    static COLLAPSED_PROJECTS: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

fn project_collapsed(project_id: &str) -> bool {
    COLLAPSED_PROJECTS.with(|set| set.borrow().contains(project_id))
}

fn toggle_project_collapsed(project_id: &str) {
    COLLAPSED_PROJECTS.with(|set| {
        let mut set = set.borrow_mut();
        if !set.remove(project_id) {
            set.insert(project_id.to_string());
        }
    });
}

/// Sidebar entrypoint: 264px default width, full height, `t.sidebar` background.
pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: &ZCodeTokens, k: &Kit) -> El {
    // Always rendered at the full sidebar width: mod.rs wraps this in the
    // `sidebar-region` clipped row whose 0.30s width spring reveals/hides it.
    // The closed state keeps the 4px peek strip (the region clip) but marks the
    // subtree inert so hidden controls cannot be tabbed, hovered or clicked.
    let mut root = col()
        .key("workspace-sidebar")
        .w(s.settings.sidebar_width)
        .h_full()
        .min_h(0.0)
        .fill(t.sidebar)
        .clip_soft(0.0)
        .child(top_bar(s, t, k))
        .child(primary_nav(s, t, k))
        .child(task_list_region(s, t, k))
        .child(footer_view(s, t, k, false));
    if !s.settings.sidebar_open {
        // Rune 5c175346 verified API: El::inert(self) -> Self is a no-arg marker.
        root = root.inert();
    }
    root
}

// ── Top 48px drag spacer: collapse / back / forward (no brand logo) ─────────

fn top_bar(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let mut bar = row()
        .key("sidebar-drag-bar")
        .w_full()
        .h(48.0)
        .shrink_by(0.0)
        .items_center()
        .gap(2.0)
        .px(8.0)
        .window_drag();
    if cfg!(target_os = "macos") {
        // 匹配官方 desktopWindowButtonPosition.ts 的左留白 96px，并与 traffic_lights(22, 23)（中心约 y=30pt）垂直居中对齐。
        bar = bar.h(52.0).pl(96.0).pt(8.0);
    }

    let collapse_label = collapse_sidebar_label(s);
    let collapse = ghost_button(
        k,
        t,
        &icons::PANEL_LEFT,
        16.0,
        28.0,
        t.radius_md,
        t.foreground,
        t.foreground,
        t.hover,
    )
    .key("sidebar-collapse-button")
    .label(collapse_label.clone())
    .help(collapse_label)
    .on_press(|s: &mut AppState, tx: &mut Tx| {
        tx.animated();
        let _ = s.toggle_sidebar();
    });

    let back = nav_button(
        t,
        k,
        "sidebar-nav-back",
        &icons::ARROW_LEFT,
        loc(s, "后退", "Back"),
        s.can_nav_back(),
        |s: &mut AppState, tx: &mut Tx| {
            let workspace_target = s.nav_target_is_workspace(false);
            s.nav_back();
            if workspace_target {
                tx.settle();
            } else {
                tx.instant();
            }
        },
    );
    let forward = nav_button(
        t,
        k,
        "sidebar-nav-forward",
        &icons::ARROW_RIGHT,
        loc(s, "前进", "Forward"),
        s.can_nav_forward(),
        |s: &mut AppState, tx: &mut Tx| {
            let workspace_target = s.nav_target_is_workspace(true);
            s.nav_forward();
            if workspace_target {
                tx.settle();
            } else {
                tx.instant();
            }
        },
    );

    bar.child(collapse).child(back).child(forward)
}

fn nav_button(
    t: &ZCodeTokens,
    k: &Kit,
    key: &'static str,
    icon: &'static Icon,
    label: String,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let btn = ghost_button(
        k,
        t,
        icon,
        16.0,
        28.0,
        t.radius_md,
        if enabled {
            t.foreground
        } else {
            t.foreground_subtlest
        },
        t.foreground,
        t.hover,
    )
    .key(key)
    .label(label.clone())
    .help(label);
    if enabled {
        btn.on_press(move |s: &mut AppState, tx: &mut Tx| on_press(s, tx))
    } else {
        btn.disabled(true).opacity(0.45)
    }
}

// ── Primary navigation: New task / Automations / Plugin Marketplace ─────────

fn shortcut_hint(s: &AppState, command_id: &str) -> String {
    let null = serde_json::Value::Null;
    let overrides = s.official_settings.get("shortcutBindings").unwrap_or(&null);
    crate::shortcuts::primary_label(command_id, overrides, cfg!(target_os = "macos"))
}

fn primary_nav(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let new_label = loc(s, "新建任务", "New task");
    let hint = shortcut_hint(s, "newTask");
    let mut new_btn = row()
        .key("sidebar-new-task")
        .w_full()
        .h(32.0)
        .shrink_by(0.0)
        .items_center()
        .gap(8.0)
        .pl(10.0)
        .pr(10.0)
        .radius(t.radius_lg)
        .cursor(Cursor::Pointer)
        .fill(Color::TRANSPARENT)
        .hover_fill(t.surface_hover)
        .hover_group()
        .label(new_label.clone())
        .child(
            icon_el(&ICON_MESSAGE_CIRCLE_PLUS, 16.0, t.foreground_subtle).group_color(t.foreground),
        )
        .child(
            text(new_label)
                .font(ty.base_medium)
                .color(t.foreground)
                .truncate_fade()
                .grow(1.0)
                .min_w(0.0),
        );
    if !hint.trim().is_empty() {
        new_btn = new_btn.child(text(hint).font(ty.xs).color(t.foreground_subtlest).shrink());
    }
    let new_btn = new_btn
        .on_press(|s: &mut AppState, tx: &mut Tx| new_task(s, tx))
        .focusable(true);
    let new_btn = k
        .apply_interaction_motion(new_btn)
        .press_scale(0.985)
        .focus_ring(2.0, 1.0, t.border_focus);

    let automations = nav_item(
        s,
        t,
        k,
        "sidebar-nav-automations",
        &ICON_CALENDAR_CLOCK,
        loc(s, "自动化", "Automations"),
        s.main_view == MainView::Automations,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.open_main_view(MainView::Automations);
        },
    );
    let plugins = nav_item(
        s,
        t,
        k,
        "sidebar-nav-plugins",
        &icons::BLOCKS,
        loc(s, "插件市场", "Plugin Marketplace"),
        s.main_view == MainView::PluginStore,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.open_main_view(MainView::PluginStore);
        },
    );

    col()
        .key("sidebar-primary-nav")
        .w_full()
        .shrink_by(0.0)
        .gap(4.0)
        .px(8.0)
        .py(12.0)
        .child(new_btn)
        .child(automations)
        .child(plugins)
}

fn nav_item(
    _s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    key: &'static str,
    icon: &'static Icon,
    label: String,
    active: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let ty = t.typography();
    let btn = row()
        .key(key)
        .w_full()
        .h(32.0)
        .shrink_by(0.0)
        .items_center()
        .gap(8.0)
        .pl(10.0)
        .pr(10.0)
        .radius(t.radius_lg)
        .cursor(Cursor::Pointer)
        .fill(if active {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(if active { t.selected } else { t.surface_hover })
        .hover_group()
        .label(label.clone())
        .child(
            icon_el(
                icon,
                16.0,
                if active {
                    t.foreground
                } else {
                    t.foreground_subtle
                },
            )
            .group_color(t.foreground),
        )
        .child(
            text(label)
                .font(if active { ty.base_medium } else { ty.base })
                .color(if active {
                    t.foreground
                } else {
                    t.foreground_subtle
                })
                .truncate_fade()
                .grow(1.0)
                .min_w(0.0)
                .group_color(t.foreground),
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| on_press(s, tx))
        .focusable(true);
    k.apply_interaction_motion(btn)
        .press_scale(0.985)
        .focus_ring(2.0, 1.0, t.border_focus)
}
// ── Task-list region: hairline + header + scrollable view list ──────────────

fn task_list_region(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    col()
        .key("sidebar-task-list-region")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(0.0)
        .child(
            el().key("sidebar-task-list-divider")
                .w_full()
                .h(1.0)
                .fill(half_alpha(t.border)),
        )
        .child(list_header(s, t, k))
        .child(scroll_area(s, t, k))
}

fn list_header(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let title = loc(s, "任务列表", "Task list");
    let search_label = loc(s, "搜索", "Search");
    let filter_label = loc(s, "筛选视图", "Filter view");

    let search = ghost_button(
        k,
        t,
        &icons::SEARCH,
        14.0,
        28.0,
        t.radius_md,
        t.foreground_subtle,
        t.foreground,
        t.hover,
    )
    .key("sidebar-search-open")
    .label(search_label.clone())
    .help(search_label)
    .on_press(|s: &mut AppState, tx: &mut Tx| {
        tx.instant();
        s.close_overlays();
        s.sidebar_account_menu_open = false;
        s.sidebar_account_submenu = None;
        s.sidebar_filter_open = false;
        s.clear_search();
        s.clear_command_palette_query();
        s.palette_active_index = 0;
        s.command_palette_open = true;
    });

    let filter_open = s.sidebar_filter_open;
    let filter = ghost_button(
        k,
        t,
        &ICON_LIST_FILTER,
        14.0,
        28.0,
        t.radius_md,
        if filter_open {
            t.foreground
        } else {
            t.foreground_subtle
        },
        t.foreground,
        if filter_open { t.selected } else { t.hover },
    )
    .key("sidebar-filter-trigger")
    .label(filter_label.clone())
    .help(filter_label)
    .on_press(|s: &mut AppState, tx: &mut Tx| {
        tx.instant();
        s.close_all_popovers_except("");
        s.sidebar_account_menu_open = false;
        s.sidebar_account_submenu = None;
        s.sidebar_filter_open = !s.sidebar_filter_open;
    });

    row()
        .key("sidebar-list-header")
        .w_full()
        .shrink_by(0.0)
        .items_center()
        .gap(1.0)
        .pl(8.0)
        .pr(8.0)
        .pt(10.0)
        .pb(8.0)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .h(28.0)
                .items_center()
                .px(10.0)
                .child(
                    text(title)
                        .font(ty.base_medium)
                        .color(t.foreground_subtle)
                        .truncate_fade(),
                ),
        )
        .child(search)
        .child(filter)
}

// ── Scrollable Projects / Grouped / Timeline / Unread sections ──────────────

fn scroll_area(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let archived_count = s.sessions.iter().filter(|sess| sess.archived).count();
    // Keep the toggle reachable even when hiding archived sessions makes the fetched
    // list empty (the bridge filters archived sessions out on sessions.list).
    let show_archived_toggle =
        archived_count > 0 || !s.sessions.is_empty() || !s.include_archived_sessions;

    let mut list = col()
        .key("sidebar-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(12.0)
        .pb(12.0)
        .scroll(ScrollSpec::default())
        .scroll_fade(ScrollFade::strength(16.0).linear().full_at(0.01));

    match s.sidebar_view_mode {
        SidebarViewMode::Projects => {
            if let Some(section) = pinned_section(s, t, k, "") {
                list = list.child(section);
            }
            if let Some(section) = projects_section(s, t, k, "") {
                list = list.child(section);
            }
            if let Some(section) = tasks_section(s, t, k, "") {
                list = list.child(section);
            }
        }
        SidebarViewMode::Grouped => {
            list = list.child(grouped_section(s, t, k));
        }
        SidebarViewMode::Timeline => {
            list = list.child(timeline_section(s, t, k));
        }
        SidebarViewMode::Unread => {
            list = list.child(unread_section(s, t, k));
        }
    }
    if show_archived_toggle {
        list = list.child(archived_toggle(s, t, k, archived_count));
    }
    k.scroll_bar(list)
}

fn section_header_el(
    key: &'static str,
    icon: &'static Icon,
    label: String,
    count: usize,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    row()
        .key(key)
        .w_full()
        .h(28.0)
        .items_center()
        .gap(6.0)
        .pl(18.0)
        .pr(8.0)
        .child(icon_el(icon, 14.0, t.foreground_subtlest))
        .child(
            text(label)
                .font(ty.base_medium)
                .color(t.foreground_subtlest)
                .truncate_fade()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            text(count.to_string())
                .font(ty.xs)
                .color(t.foreground_subtlest),
        )
}

fn empty_rows_text(label: String, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    col().key("sidebar-empty-state").w_full().px(8.0).child(
        row()
            .w_full()
            .pl(10.0)
            .py(6.0)
            .child(text(label).font(ty.base).color(t.foreground_subtlest)),
    )
}

fn grouped_section(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let mut groups: Vec<(String, String, Vec<&SessionSummary>)> = Vec::new();
    for project in &s.projects {
        let sessions: Vec<&SessionSummary> = s
            .sessions_for_project(&project.id)
            .into_iter()
            .filter(|sess| !sess.archived)
            .collect();
        if sessions.is_empty() {
            continue;
        }
        let name = if project.name.trim().is_empty() {
            project
                .primary_root
                .clone()
                .filter(|p| !p.trim().is_empty())
                .unwrap_or_else(|| project.id.clone())
        } else {
            project.name.clone()
        };
        groups.push((project.id.clone(), name, sessions));
    }
    let known: HashSet<&str> = s.projects.iter().map(|p| p.id.as_str()).collect();
    let orphans: Vec<&SessionSummary> = s
        .sessions
        .iter()
        .filter(|sess| !sess.archived)
        .filter(|sess| match sess.project_id.as_deref() {
            Some(pid) => !known.contains(pid),
            None => true,
        })
        .collect();
    if !orphans.is_empty() {
        groups.push((
            "ungrouped".to_string(),
            loc(s, "未分组", "Ungrouped"),
            orphans,
        ));
    }
    if groups.is_empty() {
        let key = if s.connection.status == crate::state::BridgeStatus::Disconnected
            && s.sessions.is_empty()
            && s.projects.is_empty()
        {
            "taskList.loading"
        } else {
            "taskList.noTasks"
        };
        return col()
            .key("sidebar-grouped")
            .w_full()
            .child(empty_rows_text(s.tr(key), t));
    }
    let mut out = col().key("sidebar-grouped").w_full().gap(12.0);
    for (gid, name, sessions) in groups {
        let header = row()
            .key(format!("group-header-{gid}"))
            .w_full()
            .h(28.0)
            .items_center()
            .gap(6.0)
            .pl(18.0)
            .pr(8.0)
            .child(icon_el(&icons::FOLDER, 14.0, t.foreground_subtlest))
            .child(
                text(name)
                    .font(t.typography().base_medium)
                    .color(t.foreground_subtlest)
                    .truncate_fade()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                text(sessions.len().to_string())
                    .font(t.typography().xs)
                    .color(t.foreground_subtlest),
            );
        let rows = col()
            .w_full()
            .px(8.0)
            .gap(0.0)
            .children(sessions.iter().map(|sess| session_row(s, t, k, *sess)));
        out = out.child(
            col()
                .key(format!("group-section-{gid}"))
                .w_full()
                .gap(0.0)
                .child(header)
                .child(rows),
        );
    }
    out
}

fn timeline_section(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let mut sessions: Vec<&SessionSummary> =
        s.sessions.iter().filter(|sess| !sess.archived).collect();
    sessions.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.session_id.cmp(&b.session_id))
    });
    if sessions.is_empty() {
        let key = if s.connection.status == crate::state::BridgeStatus::Disconnected
            && s.sessions.is_empty()
            && s.projects.is_empty()
        {
            "taskList.loading"
        } else {
            "taskList.noTasks"
        };
        return col()
            .key("sidebar-timeline")
            .w_full()
            .child(empty_rows_text(s.tr(key), t));
    }
    let header = section_header_el(
        "sidebar-timeline-header",
        &icons::CLOCK,
        loc(s, "最近更新", "Recently updated"),
        sessions.len(),
        t,
    );
    let rows = col()
        .w_full()
        .px(8.0)
        .gap(0.0)
        .children(sessions.iter().map(|sess| session_row(s, t, k, *sess)));
    col()
        .key("sidebar-timeline")
        .w_full()
        .gap(0.0)
        .child(header)
        .child(rows)
}

fn unread_section(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let mut sessions: Vec<&SessionSummary> = s
        .sessions
        .iter()
        .filter(|sess| !sess.archived && sess.unread_at.is_some())
        .collect();
    sessions.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.session_id.cmp(&b.session_id))
    });
    if sessions.is_empty() {
        return col().key("sidebar-unread").w_full().child(empty_rows_text(
            loc(s, "没有未读任务", "No unread tasks"),
            t,
        ));
    }
    let header = section_header_el(
        "sidebar-unread-header",
        &ICON_BELL,
        loc(s, "未读", "Unread"),
        sessions.len(),
        t,
    );
    let rows = col()
        .w_full()
        .px(8.0)
        .gap(0.0)
        .children(sessions.iter().map(|sess| session_row(s, t, k, *sess)));
    col()
        .key("sidebar-unread")
        .w_full()
        .gap(0.0)
        .child(header)
        .child(rows)
}
/// Pinned section: pinned && !archived sessions, running first, then updated_at desc.
/// Pinned sessions are excluded from project groups and the ungrouped Tasks section.
fn pinned_section(s: &AppState, t: &ZCodeTokens, k: &Kit, query: &str) -> Option<El> {
    let ty = t.typography();
    let filtering = !query.is_empty();
    let mut pinned: Vec<&SessionSummary> = s
        .sessions
        .iter()
        .filter(|sess| sess.pinned && !sess.archived)
        .filter(|sess| !filtering || session_matches(sess, query))
        .collect();
    if pinned.is_empty() {
        return None;
    }
    pinned.sort_by(|a, b| {
        let ra = session_running(s, a);
        let rb = session_running(s, b);
        rb.cmp(&ra)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
            .then_with(|| a.session_id.cmp(&b.session_id))
    });
    let label = pinned_section_label(s);
    let header = row()
        .key("sidebar-pinned-header")
        .w_full()
        .h(28.0)
        .items_center()
        .pl(8.0)
        .pr(4.0)
        .child(
            row()
                .grow(1.0)
                .h(28.0)
                .items_center()
                .gap(6.0)
                .px(10.0)
                .hover_group()
                .child(icon_el(&icons::PIN, 12.0, t.foreground_subtlest).group_color(t.foreground))
                .child(
                    text(label)
                        .font(ty.base_medium)
                        .color(t.foreground_subtlest)
                        .group_color(t.foreground),
                ),
        );
    let list = col()
        .w_full()
        .px(8.0)
        .gap(0.0)
        .motion(Spring::new(0.26, 0.0))
        .children(pinned.iter().map(|sess| session_row(s, t, k, *sess)));
    Some(
        col()
            .key("pinned-section")
            .w_full()
            .gap(0.0)
            .child(header)
            .child(list),
    )
}

/// Compact archived toggle row: toggles include_archived_sessions and shows the
/// archived count only while archived sessions are visible.
fn archived_toggle(s: &AppState, t: &ZCodeTokens, k: &Kit, archived_count: usize) -> El {
    let ty = t.typography();
    let visible = s.include_archived_sessions;
    let label = s.tr("project.archived");
    let tip = archived_toggle_label(s, visible);
    let mut row_el = row()
        .key("sidebar-archived-toggle")
        .w_full()
        .h(28.0)
        .items_center()
        .gap(6.0)
        .pl(8.0)
        .pr(8.0)
        .radius(t.radius_md)
        .cursor(Cursor::Pointer)
        .fill(Color::TRANSPARENT)
        .hover_fill(t.surface_hover)
        .hover_group()
        .label(tip.clone())
        .help(tip)
        .child(
            icon_el(
                &icons::ARCHIVE,
                14.0,
                if visible {
                    t.foreground
                } else {
                    t.foreground_subtle
                },
            )
            .group_color(t.foreground),
        )
        .child(
            text(label)
                .font(ty.sm)
                .color(if visible {
                    t.foreground
                } else {
                    t.foreground_subtle
                })
                .truncate_fade()
                .grow(1.0)
                .min_w(0.0)
                .group_color(t.foreground),
        );
    if visible {
        row_el = row_el.child(
            row()
                .h(16.0)
                .px(5.0)
                .items_center()
                .radius(t.radius_sm)
                .fill(t.surface)
                .child(
                    text(archived_count.to_string())
                        .font(ty.xs_medium)
                        .color(t.foreground_subtle),
                ),
        );
    }
    let row_el = row_el.on_press(|s: &mut AppState, tx: &mut Tx| {
        tx.instant();
        s.toggle_include_archived();
    });
    col().w_full().px(8.0).child(
        k.apply_interaction_motion(row_el)
            .press_scale(0.985)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus),
    )
}

fn projects_section(s: &AppState, t: &ZCodeTokens, k: &Kit, query: &str) -> Option<El> {
    let ty = t.typography();
    let filtering = !query.is_empty();
    let mut items: Vec<El> = Vec::new();
    let mut any = false;

    for project in &s.projects {
        let raw_sessions = s.sessions_for_project(&project.id);
        // Pinned (non-archived) sessions live in the top Pinned section only, and archived
        // sessions only appear while the archived toggle is visible.
        let sessions: Vec<&SessionSummary> = raw_sessions
            .iter()
            .copied()
            .filter(|sess| !(sess.pinned && !sess.archived))
            .filter(|sess| !sess.archived || s.include_archived_sessions)
            .collect();
        let name_match = project_matches_query(project, query);
        let show_sessions: Vec<&SessionSummary> = if !filtering || name_match {
            sessions.clone()
        } else {
            sessions
                .iter()
                .copied()
                .filter(|sess| session_matches(*sess, query))
                .collect()
        };
        if filtering && !name_match && show_sessions.is_empty() {
            continue;
        }
        any = true;
        let collapsed = !filtering && project_collapsed(&project.id);
        items.push(project_row(
            s,
            t,
            k,
            project,
            show_sessions.len(),
            collapsed,
        ));
        if !show_sessions.is_empty() && !collapsed {
            let nested = col()
                .key(format!("project-children-{}", project.id))
                .w_full()
                .pl(12.0)
                .gap(0.0)
                .motion(Spring::new(0.26, 0.0))
                .transition(fold_transition())
                .children(show_sessions.iter().map(|sess| session_row(s, t, k, *sess)));
            items.push(nested);
        } else if !filtering && raw_sessions.is_empty() {
            items.push(
                row().w_full().pl(46.0).py(4.0).child(
                    text(s.tr("taskList.noTasks"))
                        .font(ty.sm)
                        .color(t.foreground_subtlest),
                ),
            );
        }
    }

    if filtering && !any {
        return None;
    }

    let add_label = s.tr("workspaceSidebar.addProject");
    let add_btn = ghost_button(
        k,
        t,
        &icons::PLUS,
        14.0,
        24.0,
        t.radius_md,
        t.foreground_subtle,
        t.foreground,
        t.hover,
    )
    .label(add_label.clone())
    .help(add_label)
    .on_press(|s: &mut AppState, tx: &mut Tx| open_add_project(s, tx));

    let header = row()
        .key("sidebar-projects-header")
        .w_full()
        .h(28.0)
        .items_center()
        .pl(8.0)
        .pr(4.0)
        .child(
            row()
                .grow(1.0)
                .h(28.0)
                .items_center()
                .gap(4.0)
                .px(10.0)
                .hover_group()
                .child(
                    text(s.tr("workspaceSidebar.projectsSection"))
                        .font(ty.base_medium)
                        .color(t.foreground_subtlest)
                        .group_color(t.foreground),
                ),
        )
        .child(add_btn);

    let mut list_col = col()
        .w_full()
        .px(8.0)
        .gap(0.0)
        .motion(Spring::new(0.26, 0.0))
        .children(items);
    if !filtering {
        list_col = list_col.child(open_project_button(s, t, k));
    }
    Some(
        col()
            .key("projects-section")
            .w_full()
            .gap(0.0)
            .child(header)
            .child(list_col),
    )
}

fn tasks_section(s: &AppState, t: &ZCodeTokens, k: &Kit, query: &str) -> Option<El> {
    let ty = t.typography();
    let filtering = !query.is_empty();
    let known: HashSet<&str> = s.projects.iter().map(|p| p.id.as_str()).collect();
    let has_pinned = s.sessions.iter().any(|sess| sess.pinned && !sess.archived);
    let orphans: Vec<&SessionSummary> = s
        .sessions
        .iter()
        .filter(|sess| match sess.project_id.as_deref() {
            Some(pid) => !known.contains(pid),
            None => true,
        })
        .filter(|sess| !(sess.pinned && !sess.archived))
        .filter(|sess| !sess.archived || s.include_archived_sessions)
        .filter(|sess| !filtering || session_matches(*sess, query))
        .collect();
    // Hide the empty bottom Tasks / "No tasks" section once any project (or pinned section)
    // exists; it only carries project-less conversations and the global loading/empty state.
    if orphans.is_empty() && (filtering || !s.projects.is_empty() || has_pinned) {
        return None;
    }

    let new_label = s.tr("workspaceSidebar.newConversation");
    let new_btn = ghost_button(
        k,
        t,
        &icons::MESSAGE_SQUARE_TEXT,
        14.0,
        24.0,
        t.radius_md,
        t.foreground_subtle,
        t.foreground,
        t.hover,
    )
    .label(new_label.clone())
    .help(new_label)
    .on_press(|s: &mut AppState, tx: &mut Tx| new_task(s, tx));

    let header = row()
        .key("sidebar-tasks-header")
        .w_full()
        .h(28.0)
        .items_center()
        .pl(8.0)
        .pr(4.0)
        .child(
            row()
                .grow(1.0)
                .h(28.0)
                .items_center()
                .gap(4.0)
                .px(10.0)
                .hover_group()
                .child(
                    text(s.tr("workspaceSidebar.conversationsSection"))
                        .font(ty.base_medium)
                        .color(t.foreground_subtlest)
                        .group_color(t.foreground),
                ),
        )
        .child(new_btn);

    let list = if orphans.is_empty() {
        let key = if s.connection.status == BridgeStatus::Disconnected
            && s.sessions.is_empty()
            && s.projects.is_empty()
        {
            "taskList.loading"
        } else {
            "taskList.noTasks"
        };
        col().w_full().px(8.0).child(
            row()
                .w_full()
                .pl(10.0)
                .py(6.0)
                .child(text(s.tr(key)).font(ty.base).color(t.foreground_subtlest)),
        )
    } else {
        col()
            .w_full()
            .px(8.0)
            .gap(0.0)
            .motion(Spring::new(0.26, 0.0))
            .children(orphans.iter().map(|sess| session_row(s, t, k, *sess)))
    };

    Some(
        col()
            .key("tasks-section")
            .w_full()
            .gap(0.0)
            .child(header)
            .child(list),
    )
}

// ── Project row + open project button ───────────────────────────────────────

fn project_row(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    project: &ProjectSummary,
    visible_count: usize,
    collapsed: bool,
) -> El {
    let ty = t.typography();
    let active = s.active_project_id.as_deref() == Some(project.id.as_str());
    let name = if project.name.trim().is_empty() {
        project
            .primary_root
            .clone()
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| project.id.clone())
    } else {
        project.name.clone()
    };

    let toggle_label = project_toggle_label(s, collapsed);
    let chevron = icon_el(&icons::CHEVRON_DOWN, 12.0, t.foreground_subtlest)
        .icon_rotation(if collapsed { -FRAC_PI_2 } else { 0.0 })
        .motion(Spring::new(0.15, 0.0))
        .group_color(t.foreground);
    let toggle_id = project.id.clone();
    let toggle_btn = k
        .apply_interaction_motion(
            row()
                .key(format!("project-toggle-{}", project.id))
                .size(20.0, 20.0)
                .center()
                .radius(t.radius_sm)
                .cursor(Cursor::Pointer)
                .fill(Color::TRANSPARENT)
                .hover_fill(t.hover)
                .hover_group()
                .label(toggle_label.clone())
                .help(toggle_label)
                .child(chevron)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    tx.animated();
                    s.select_project(&toggle_id);
                    toggle_project_collapsed(&toggle_id);
                }),
        )
        .press_scale(0.9)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus);

    // ZCode folder rows are never selected-filled: only the active session row carries
    // the selection pill, so the project stays a quiet hover-only row.
    let mut row_el = row()
        .key(format!("project-{}", project.id))
        .w_full()
        .h(32.0)
        .items_center()
        .gap(6.0)
        .pl(6.0)
        .pr(8.0)
        .radius(t.radius_lg)
        .cursor(Cursor::Pointer)
        .fill(Color::TRANSPARENT)
        .hover_fill(t.surface_hover)
        .hover_group()
        .child(toggle_btn)
        .child(icon_el(
            if collapsed {
                &icons::FOLDER
            } else {
                &icons::FOLDER_OPEN
            },
            16.0,
            if active {
                t.foreground
            } else {
                t.foreground_subtle
            },
        ))
        .child(
            text(name.clone())
                .key(format!("project-title-{}-{}", project.id, name))
                .font(if active { ty.base_medium } else { ty.base })
                .color(t.foreground)
                .truncate_fade()
                .grow(1.0)
                .min_w(0.0)
                .transition(title_transition()),
        );
    if visible_count > 0 {
        row_el = row_el.child(
            text(visible_count.to_string())
                .font(ty.xs)
                .color(t.foreground_subtle),
        );
    }
    if let Some(root) = project
        .primary_root
        .clone()
        .filter(|r| !r.trim().is_empty())
    {
        row_el = row_el.help(root);
    }
    let id = project.id.clone();
    let row_el = row_el.on_press(move |s: &mut AppState, tx: &mut Tx| {
        tx.instant();
        s.select_project(&id);
    });
    k.apply_interaction_motion(row_el)
        .press_scale(0.985)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
}

fn open_project_button(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let label = s.tr("workspaceSidebar.addProject");
    let btn = row()
        .key("sidebar-add-project")
        .w_full()
        .h(32.0)
        .items_center()
        .gap(8.0)
        .pl(8.0)
        .pr(8.0)
        .radius(t.radius_lg)
        .cursor(Cursor::Pointer)
        .fill(Color::TRANSPARENT)
        .hover_fill(t.surface_hover)
        .hover_group()
        .label(label.clone())
        .help(label.clone())
        .child(icon_el(&icons::FOLDER_OPEN, 16.0, t.foreground_subtle).group_color(t.foreground))
        .child(
            text(label)
                .font(ty.base)
                .color(t.foreground_subtle)
                .truncate_fade()
                .grow(1.0)
                .min_w(0.0)
                .group_color(t.foreground),
        )
        .child(icon_el(&icons::PLUS, 14.0, t.foreground_subtlest).group_color(t.foreground))
        .on_press(|s: &mut AppState, tx: &mut Tx| open_add_project(s, tx));
    k.apply_interaction_motion(btn)
        .press_scale(0.985)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
}

// ── Session row (status dot / running / amber permission badge / rename / delete) ──

fn session_row(s: &AppState, t: &ZCodeTokens, k: &Kit, sess: &SessionSummary) -> El {
    if s.rename_session_id.as_deref() == Some(sess.session_id.as_str()) {
        return rename_row(s, t, k, sess);
    }
    let ty = t.typography();
    let sid = sess.session_id.as_str();
    let active = s.active_session_id.as_deref() == Some(sid);
    let permission = s
        .conversation(sid)
        .map(|c| !c.pending_permissions.is_empty())
        .unwrap_or(false)
        || (active && s.permissions.pending_count() > 0);
    let running = session_running(s, sess);
    let failed = sess.last_error.is_some()
        || matches!(sess.status.as_deref(), Some("failed" | "error" | "errored"));
    let unread = sess.unread_at.is_some() && !active;
    let running_workflow = s
        .workflows
        .iter()
        .find(|run| run.is_running() && !run.session_id.is_empty() && run.session_id == sid);
    // 浏览器扩展连接是全局状态，只在当前活跃会话行提示，避免每行重复占宽。
    let show_browser_ext = active && s.browser_ext.connected;
    // 归档二次确认期间操作按钮常驻可见，尾部元信息也需要同步隐藏。
    let archive_confirming = !sess.archived && s.archive_confirm_session.as_deref() == Some(sid);

    let (indicator_kind, indicator) = if permission {
        (
            "permission",
            el().size(8.0, 8.0).radius(4.0).fill(t.warning),
        )
    } else if running {
        (
            "running",
            Loader::new()
                .size(15.0)
                .color(t.foreground_subtle)
                .period(1.0)
                .essential(true)
                .build(k),
        )
    } else if failed {
        (
            "failed",
            el().size(7.0, 7.0).radius(3.5).fill(t.destructive),
        )
    } else if unread {
        ("unread", el().size(7.0, 7.0).radius(3.5).fill(t.icon_blue))
    } else {
        (
            "idle",
            el().size(6.0, 6.0)
                .radius(3.0)
                .fill(t.foreground_subtlest)
                .opacity(0.55),
        )
    };
    let indicator = indicator
        .key(format!("session-indicator-{}-{}", sid, indicator_kind))
        .motion(Spring::new(0.15, 0.0))
        .transition(indicator_transition());

    let title = if sess.title.trim().is_empty() {
        s.tr("taskList.untitled")
    } else {
        sess.title.clone()
    };
    let title_key = format!("session-title-{}-{}", sid, title);

    let mut content = row()
        .w_full()
        .h(28.0)
        .items_center()
        .gap(8.0)
        .pl(10.0)
        .pr(6.0)
        .child(row().size(16.0, 16.0).center().child(indicator))
        .child(
            text(title)
                .key(title_key)
                .font(if active { ty.base_medium } else { ty.base })
                .color(t.foreground)
                .truncate_fade()
                .grow(1.0)
                .min_w(0.0)
                .motion(Spring::new(0.16, 0.0))
                .transition(title_transition()),
        );

    if running_workflow.is_some() || show_browser_ext {
        let mut hints = row().items_center().gap(4.0);
        if let Some(run) = running_workflow {
            let tip = workflow_hint_label(s, Some(run.title.as_str()));
            hints = hints.child(hint_chip(&icons::ROCKET, t.icon_purple, t, tip));
        }
        if show_browser_ext {
            let tip = browser_ext_hint_label(s);
            hints = hints.child(hint_chip(&icons::GLOBE, t.icon_blue, t, tip));
        }
        content = content.child(hints);
    }

    // 修复原因：任务行 hover/focus 显示右侧 4 个操作按钮时，常驻状态徽标（如 "Awaiting approval"）
    // 与相对时间会被操作浮层截断（light-session.png 的 "Aw" 截断）。与官方 TaskListItem 一致，
    // 操作按钮可见期间隐藏尾部元信息；归档二次确认时操作按钮常驻，元信息也始终隐藏。
    let meta_rest = if archive_confirming && !running {
        0.0
    } else {
        1.0
    };
    let meta = if permission {
        Some(permission_badge(s, t).key(format!("session-meta-{sid}")))
    } else if sess.archived {
        Some(
            row()
                .key(format!("session-meta-{sid}"))
                .h(16.0)
                .px(5.0)
                .items_center()
                .radius(t.radius_sm)
                .fill(t.surface)
                .child(
                    text(s.tr("project.archived"))
                        .font(ty.xs_medium)
                        .color(t.foreground_subtle),
                ),
        )
    } else if let Some(label) = relative_time(sess.updated_at, now_ms()) {
        Some(
            text(label)
                .key(format!("session-meta-{sid}"))
                .font(ty.sm)
                .color(t.foreground_subtle),
        )
    } else {
        None
    };
    if let Some(meta) = meta {
        content = content.child(meta.group_opacity(meta_rest, 0.0));
    }

    // Hover-revealed actions: pinned over the trailing metadata so the title keeps full room.

    let pin_id = sess.session_id.clone();
    let pin_pinned = sess.pinned;
    let pin_label = pin_task_label(s, pin_pinned);
    let pin_btn = ghost_button(
        k,
        t,
        &icons::PIN,
        13.0,
        22.0,
        t.radius_sm,
        if pin_pinned {
            t.foreground
        } else {
            t.foreground_subtle
        },
        t.foreground,
        t.hover,
    )
    .key(format!("session-pin-{sid}"))
    .label(pin_label.clone())
    .help(pin_label)
    .on_press(move |s: &mut AppState, tx: &mut Tx| {
        tx.instant();
        s.request_pin_session(&pin_id, !pin_pinned);
    });

    let rename_id = sess.session_id.clone();
    let rename_label = rename_task_label(s);
    let rename_btn = ghost_button(
        k,
        t,
        &icons::PENCIL,
        13.0,
        22.0,
        t.radius_sm,
        t.foreground_subtle,
        t.foreground,
        t.hover,
    )
    .key(format!("session-rename-{sid}"))
    .label(rename_label.clone())
    .help(rename_label)
    .on_press(move |s: &mut AppState| {
        s.begin_rename_session(&rename_id);
    });

    let delete_id = sess.session_id.clone();
    let delete_label = delete_task_label(s);
    let delete_btn = ghost_button(
        k,
        t,
        &icons::TRASH_2,
        13.0,
        22.0,
        t.radius_sm,
        t.foreground_subtle,
        t.destructive,
        t.hover,
    )
    .key(format!("session-delete-{sid}"))
    .label(delete_label.clone())
    .help(delete_label)
    .on_press(move |s: &mut AppState| delete_session(s, &delete_id));

    let archive_id = sess.session_id.clone();
    let archive_btn = if sess.archived {
        let restore_label = archive_task_label(s, true);
        ghost_button(
            k,
            t,
            &icons::ARCHIVE_RESTORE,
            13.0,
            22.0,
            t.radius_sm,
            t.foreground_subtle,
            t.foreground,
            t.hover,
        )
        .key(format!("session-restore-{sid}"))
        .label(restore_label.clone())
        .help(restore_label)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            if s.archive_confirm_session.as_deref() == Some(archive_id.as_str()) {
                s.archive_confirm_session = None;
            }
            s.request_archive_session(&archive_id, false);
        })
    } else if archive_confirming && !running {
        // Second step: destructive inline "Confirm" pill (always visible while pending;
        // Escape / clicking elsewhere cancels via state.archive_confirm_session).
        let confirm_label = s.tr("common.confirm");
        let confirm_id = sess.session_id.clone();
        k.apply_interaction_motion(
            row()
                .key(format!("session-archive-{sid}"))
                .h(20.0)
                .px(8.0)
                .items_center()
                .justify_center()
                .radius(t.radius_sm)
                .cursor(Cursor::Pointer)
                .fill(t.destructive)
                .hover_fill(t.destructive)
                .label(confirm_label.clone())
                .help(confirm_label.clone())
                .child(
                    text(confirm_label)
                        .font(ty.xs_medium)
                        .color(t.destructive_foreground),
                )
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    s.archive_confirm_session = None;
                    s.request_archive_session(&confirm_id, true);
                }),
        )
        .press_scale(0.94)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
    } else if running {
        // Archiving is blocked while the session is running (prewarm/running/streaming).
        let blocked_label = archive_blocked_label(s);
        row()
            .key(format!("session-archive-{sid}"))
            .size(22.0, 22.0)
            .center()
            .radius(t.radius_sm)
            .fill(Color::TRANSPARENT)
            .opacity(0.4)
            .disabled(true)
            .label(blocked_label.clone())
            .help(blocked_label)
            .child(icon_el(&icons::ARCHIVE, 13.0, t.foreground_subtlest))
    } else {
        let archive_label = archive_task_label(s, false);
        ghost_button(
            k,
            t,
            &icons::ARCHIVE,
            13.0,
            22.0,
            t.radius_sm,
            t.foreground_subtle,
            t.foreground,
            t.hover,
        )
        .key(format!("session-archive-{sid}"))
        .label(archive_label.clone())
        .help(archive_label)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.archive_confirm_session = Some(archive_id.clone());
        })
    };

    let actions = row()
        .pin(None, Some(0.0), Some(2.0), Some(0.0))
        .items_center()
        .gap(2.0)
        .pl(4.0)
        .pr(2.0)
        .radius(t.radius_md)
        .fill(t.sidebar)
        .group_opacity(
            if archive_confirming && !running {
                1.0
            } else {
                0.0
            },
            1.0,
        )
        .child(pin_btn)
        .child(rename_btn)
        .child(archive_btn)
        .child(delete_btn);

    let mut row_el = row()
        .key(format!("session-{}", sid))
        .w_full()
        .h(28.0)
        .items_center()
        .radius(t.radius_lg)
        .cursor(Cursor::Pointer)
        .hover_group()
        .motion(Spring::new(0.26, 0.0))
        .transition(fold_transition())
        .fill(Color::TRANSPARENT);
    row_el = if active {
        row_el.hover(t.hover)
    } else {
        row_el.hover_fill(t.surface_hover)
    };
    if active {
        // Sliding selection pill: matched + matched_in_place keeps it behind the row
        // labels while it glides between session rows on selection changes.
        row_el = row_el.child(
            el().key("sidebar-active-pill")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(t.radius_lg)
                .fill(t.selected)
                .matched("sidebar-active-pill")
                .matched_in_place()
                .matched_motion(Spring::new(0.26, 0.0))
                .transition(active_pill_transition()),
        );
    }
    row_el = row_el.child(content).child(actions);

    let select_id = sess.session_id.clone();
    let row_el = row_el.on_press(move |s: &mut AppState, tx: &mut Tx| {
        tx.settle();
        let _ = s.select_session_and_subscribe(&select_id);
        tx.focus_when_shown("composer-input", false);
    });
    k.apply_interaction_motion(row_el)
        .press_scale(0.985)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
}

fn permission_badge(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .h(20.0)
        .px(8.0)
        .items_center()
        .justify_center()
        .radius(t.radius_full)
        .fill(t.interaction_confirmation_surface)
        .child(
            text(s.tr("taskList.permissionTag"))
                .font(ty.sm_medium)
                .color(t.interaction_confirmation_foreground),
        )
}

fn rename_row(s: &AppState, t: &ZCodeTokens, k: &Kit, sess: &SessionSummary) -> El {
    let ty = t.typography();
    let active = s.active_session_id.as_deref() == Some(sess.session_id.as_str());
    let input = TextInput::new(&s.rename_task)
        .plain()
        .text_style(ty.base)
        .height(24.0)
        .width(None)
        .placeholder(s.tr("taskList.untitled"))
        .on_edit(|s: &mut AppState| &mut s.rename_task)
        .on_submit(|s: &mut AppState, _tx: &mut Tx| commit_rename(s))
        .on_key(|s: &mut AppState, ev: &KeyEvent, _tx: &mut Tx| {
            if ev.key == Key::Escape {
                s.cancel_rename_session();
                true
            } else {
                false
            }
        })
        .build(k);

    let save_label = s.tr("common.save");
    let confirm = ghost_button(
        k,
        t,
        &icons::CHECK,
        14.0,
        24.0,
        t.radius_sm,
        t.success,
        t.success,
        t.hover,
    )
    .label(save_label.clone())
    .help(save_label)
    .on_press(|s: &mut AppState| commit_rename(s));

    let cancel_label = s.tr("common.cancel");
    let cancel = ghost_button(
        k,
        t,
        &icons::X,
        14.0,
        24.0,
        t.radius_sm,
        t.foreground_subtle,
        t.foreground,
        t.hover,
    )
    .label(cancel_label.clone())
    .help(cancel_label)
    .on_press(|s: &mut AppState| s.cancel_rename_session());

    let mut row_el = row()
        .key(format!("session-rename-{}", sess.session_id))
        .w_full()
        .h(28.0)
        .items_center()
        .radius(t.radius_lg)
        .fill(Color::TRANSPARENT);
    if active {
        row_el = row_el.child(
            el().key("sidebar-active-pill")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(t.radius_lg)
                .fill(t.selected)
                .matched("sidebar-active-pill")
                .matched_in_place()
                .matched_motion(Spring::new(0.26, 0.0))
                .transition(active_pill_transition()),
        );
    }
    row_el.child(
        row()
            .w_full()
            .h(28.0)
            .items_center()
            .gap(4.0)
            .pl(10.0)
            .pr(4.0)
            .child(
                row()
                    .size(16.0, 16.0)
                    .center()
                    .child(el().size(6.0, 6.0).radius(3.0).fill(t.success)),
            )
            .child(row().grow(1.0).min_w(0.0).items_center().child(input))
            .child(confirm)
            .child(cancel),
    )
}

// ── Footer: account trigger + profile menu + remote / settings ──────────────

/// ZCode footer shared by the workspace sidebar and the settings sidebar.
/// Renders only when `!in_settings`: mobile remote-control trigger; settings button
/// switches to "Back to workspace" in settings.
pub fn footer_view(s: &AppState, t: &ZCodeTokens, k: &Kit, in_settings: bool) -> El {
    let mut footer = row()
        .key("sidebar-footer")
        .w_full()
        .shrink_by(0.0)
        .items_center()
        .gap(8.0)
        .px(16.0)
        .pt(8.0)
        .pb(16.0)
        .child(account_trigger(s, t, k));

    let mut actions = row()
        .key("sidebar-footer-actions")
        .shrink_by(0.0)
        .items_center()
        .gap(6.0);

    if !in_settings {
        let remote_label = loc(s, "移动端远程控制", "Mobile remote control");
        let remote = ghost_button(
            k,
            t,
            &ICON_SMARTPHONE,
            16.0,
            28.0,
            t.radius_md,
            t.foreground_subtle,
            t.foreground,
            t.hover,
        )
        .key("sidebar-web-remote-trigger")
        .label(remote_label.clone())
        .help(remote_label)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.close_all_popovers_except("");
            s.sidebar_account_menu_open = false;
            s.sidebar_account_submenu = None;
            s.sidebar_filter_open = false;
            s.open_ecosystem_modal(EcosystemModal::WebRemoteControl);
        });
        actions = actions.child(remote);
    }

    let settings_label = if in_settings {
        loc(s, "返回工作区", "Back to workspace")
    } else {
        s.tr("settings.title")
    };
    let settings_btn = ghost_button(
        k,
        t,
        &icons::SETTINGS,
        16.0,
        28.0,
        t.radius_md,
        t.foreground_subtle,
        t.foreground,
        t.hover,
    )
    .key("sidebar-settings-button")
    .label(settings_label.clone())
    .help(settings_label)
    .on_press(move |s: &mut AppState, tx: &mut Tx| {
        tx.instant();
        if in_settings {
            s.open_main_view(MainView::Workspace);
        } else {
            s.close_all_popovers_except("");
            s.sidebar_account_menu_open = false;
            s.sidebar_account_submenu = None;
            s.sidebar_filter_open = false;
            s.open_settings_section(SettingsSection::General);
        }
    });
    actions = actions.child(settings_btn);
    footer = footer.child(actions);
    footer
}

fn account_trigger(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let signed_in = s.auth.authenticated;
    let label = if signed_in {
        account_display_name(s)
    } else {
        loc(s, "连接使用", "Connect")
    };
    let open = s.sidebar_account_menu_open;
    let trigger = row()
        .key("sidebar-account-trigger")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(32.0)
        .items_center()
        .gap(8.0)
        .pl(0.0)
        .pr(4.0)
        .radius(t.radius_lg)
        .cursor(Cursor::Pointer)
        .fill(if open { t.selected } else { Color::TRANSPARENT })
        .hover_fill(if open { t.selected } else { t.surface_hover })
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .label(label.clone())
        .help(label.clone())
        .child(avatar_el(s, t, k, 28.0))
        .child(
            text(label)
                .font(ty.semibold)
                .color(if signed_in {
                    t.foreground
                } else {
                    t.foreground_subtle
                })
                .truncate_fade()
                .grow(1.0)
                .min_w(0.0)
                .group_color(t.foreground),
        )
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.close_all_popovers_except("");
            s.sidebar_filter_open = false;
            if s.sidebar_account_menu_open {
                s.sidebar_account_menu_open = false;
                s.sidebar_account_submenu = None;
            } else {
                s.sidebar_account_menu_open = true;
                s.sidebar_account_submenu = None;
            }
        });
    k.apply_interaction_motion(trigger).press_scale(0.985)
}

fn avatar_el(s: &AppState, t: &ZCodeTokens, k: &Kit, size: f32) -> El {
    let restoring = s.auth_pending.is_some() && !s.auth.authenticated;
    let inner = if restoring {
        Loader::new()
            .size((size - 10.0).max(10.0))
            .color(t.foreground_subtle)
            .period(1.0)
            .essential(true)
            .build(k)
    } else if s.auth.authenticated {
        let name = account_display_name(s);
        let initial = name
            .chars()
            .find(|c| !c.is_whitespace())
            .map(|c| c.to_uppercase().collect::<String>())
            .unwrap_or_else(|| "Z".to_string());
        let ty = t.typography();
        text(initial).font(ty.sm_medium).color(t.foreground)
    } else {
        icon_el(
            &icons::USER,
            (size * 0.5).max(12.0),
            t.foreground.alpha(0.85),
        )
    };
    row()
        .size(size, size)
        .center()
        .shrink_by(0.0)
        .radius(size * 0.5)
        .fill(t.background)
        .border(1.0, t.border)
        .child(inner)
}

fn account_display_name(s: &AppState) -> String {
    s.auth
        .account_label
        .clone()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| s.auth.provider.clone().filter(|v| !v.trim().is_empty()))
        .unwrap_or_else(|| "ZCode".to_string())
}

fn close_account_menu(s: &mut AppState) {
    s.sidebar_account_menu_open = false;
    s.sidebar_account_submenu = None;
}

fn popover_kit(k: &Kit, t: &ZCodeTokens) -> Kit {
    let mut pk = k.clone();
    pk.radius.md = t.radius_lg;
    pk.c.surface_raised = t.popover;
    let mut pm = pk
        .metrics
        .popover
        .unwrap_or_else(|| rune_kit::PopoverMetrics::kit(&pk));
    pm.border_width = 1.0;
    pm.border_color = Some(t.popover_border);
    pk.metrics.popover = Some(pm);
    pk
}

fn overlay_wrap(key: &'static str, layer: Vec<El>) -> Option<El> {
    if layer.is_empty() {
        None
    } else {
        Some(
            el().key(key)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .children(layer),
        )
    }
}

/// Floating view-filter radio popover (按项目 / 按项目分组 / 最近更新 / 按未读).
pub fn filter_menu_popover(s: &AppState, t: &ZCodeTokens, k: &Kit) -> Option<El> {
    if !s.sidebar_filter_open {
        return None;
    }
    let pk = popover_kit(k, t);
    let mut layer: Vec<El> = Vec::new();
    Popover::new("sidebar-filter-popover")
        .anchor_key("sidebar-filter-trigger")
        .content_key("sidebar-filter-popover")
        .open(true)
        .placement(Placement::BottomStart)
        .gutter(6.0)
        .width(200.0)
        .padding(4.0)
        .surface_fill(t.popover)
        .label(loc(s, "筛选视图", "Filter view"))
        .close_on_escape(true)
        .on_close_tx(|s: &mut AppState, tx: &mut Tx| {
            s.sidebar_filter_open = false;
            tx.instant();
        })
        .child(filter_menu_body(s, t))
        .build_overlay(&pk, &mut layer);
    overlay_wrap("sidebar-filter-overlay", layer)
}

fn filter_menu_body(s: &AppState, t: &ZCodeTokens) -> El {
    let options: [(SidebarViewMode, &'static Icon, String, &'static str); 4] = [
        (
            SidebarViewMode::Projects,
            &icons::FOLDER,
            loc(s, "按项目", "By project"),
            "sidebar-filter-projects",
        ),
        (
            SidebarViewMode::Grouped,
            &ICON_HASH,
            loc(s, "按项目分组", "Group by project"),
            "sidebar-filter-grouped",
        ),
        (
            SidebarViewMode::Timeline,
            &icons::CLOCK,
            loc(s, "最近更新", "Recently updated"),
            "sidebar-filter-timeline",
        ),
        (
            SidebarViewMode::Unread,
            &ICON_BELL,
            loc(s, "按未读", "Unread"),
            "sidebar-filter-unread",
        ),
    ];
    let mut body = col().key("sidebar-filter-menu").w_full().gap(1.0);
    for (mode, icon, label, key) in options {
        let active = s.sidebar_view_mode == mode;
        let trailing = if active {
            Some(icon_el(&icons::CHECK, 14.0, t.foreground_subtle))
        } else {
            None
        };
        body = body.child(menu_item(
            key,
            icon,
            label,
            trailing,
            active,
            move |s: &mut AppState, tx: &mut Tx| {
                s.sidebar_view_mode = mode;
                s.sidebar_filter_open = false;
                tx.instant();
            },
            t,
        ));
    }
    body
}

/// Floating account / profile menu popover (anchored to the footer account trigger).
pub fn account_menu_popover(s: &AppState, t: &ZCodeTokens, k: &Kit) -> Option<El> {
    if !s.sidebar_account_menu_open {
        return None;
    }
    let pk = popover_kit(k, t);
    let mut layer: Vec<El> = Vec::new();
    Popover::new("sidebar-account-popover")
        .anchor_key("sidebar-account-trigger")
        .content_key("sidebar-account-popover")
        .open(true)
        .placement(Placement::TopStart)
        .gutter(8.0)
        .width(256.0)
        .padding(4.0)
        .surface_fill(t.popover)
        .label(loc(s, "账号菜单", "Account menu"))
        .close_on_escape(true)
        .on_close_tx(|s: &mut AppState, tx: &mut Tx| {
            close_account_menu(s);
            tx.instant();
        })
        .child(account_menu_body(s, t, k))
        .build_overlay(&pk, &mut layer);
    overlay_wrap("sidebar-account-overlay", layer)
}

/// Convenience collector for the root overlay layer: mounts the filter and account
/// popovers (workspace sidebar or settings sidebar footer) above the shell.
pub fn push_overlays(
    s: &AppState,
    _cx: &mut Cx<AppState>,
    t: &ZCodeTokens,
    k: &Kit,
    layer: &mut Vec<El>,
) {
    if let Some(popover) = filter_menu_popover(s, t, k) {
        layer.push(popover);
    }
    if let Some(popover) = account_menu_popover(s, t, k) {
        layer.push(popover);
    }
}

fn menu_item(
    key: &str,
    icon: &'static Icon,
    label: String,
    trailing: Option<El>,
    active: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let mut item = row()
        .key(key.to_string())
        .w_full()
        .h(32.0)
        .shrink_by(0.0)
        .items_center()
        .gap(8.0)
        .px(8.0)
        .radius(t.radius_md)
        .cursor(Cursor::Pointer)
        .fill(if active {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(t.menu_hover)
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.clone())
        .help(label.clone())
        .child(icon_el(icon, 16.0, t.foreground_subtle).group_color(t.foreground))
        .child(
            text(label)
                .font(ty.base)
                .color(t.foreground)
                .truncate_fade()
                .grow(1.0)
                .min_w(0.0)
                .group_color(t.foreground),
        );
    if let Some(el) = trailing {
        item = item.child(el);
    }
    item.on_press(move |s: &mut AppState, tx: &mut Tx| on_press(s, tx))
}

fn menu_separator(key: &str, t: &ZCodeTokens) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .py(4.0)
        .child(el().w_full().h(1.0).fill(t.border))
}

fn submenu_option(
    key: &str,
    label: String,
    active: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let mut item = row()
        .key(key.to_string())
        .w_full()
        .h(32.0)
        .shrink_by(0.0)
        .items_center()
        .gap(8.0)
        .px(8.0)
        .radius(t.radius_md)
        .cursor(Cursor::Pointer)
        .fill(Color::TRANSPARENT)
        .hover_fill(t.menu_hover)
        .hover_group()
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.clone())
        .help(label.clone())
        .child(
            text(label)
                .font(if active { ty.base_medium } else { ty.base })
                .color(t.foreground)
                .truncate_fade()
                .grow(1.0)
                .min_w(0.0)
                .group_color(t.foreground),
        );
    if active {
        item = item.child(icon_el(&icons::CHECK, 14.0, t.foreground));
    }
    item.on_press(move |s: &mut AppState, tx: &mut Tx| on_press(s, tx))
}

fn submenu_header(s: &AppState, t: &ZCodeTokens, title: String) -> El {
    let ty = t.typography();
    let back_label = loc(s, "返回", "Back");
    let back = row()
        .key("account-submenu-back")
        .size(24.0, 24.0)
        .center()
        .radius(t.radius_sm)
        .cursor(Cursor::Pointer)
        .fill(Color::TRANSPARENT)
        .hover_fill(t.hover)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(back_label.clone())
        .help(back_label)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.sidebar_account_submenu = None;
            tx.instant();
        })
        .child(icon_el(&icons::CHEVRON_LEFT, 14.0, t.foreground_subtle));
    row()
        .key("account-submenu-header")
        .w_full()
        .h(32.0)
        .items_center()
        .gap(6.0)
        .px(4.0)
        .child(back)
        .child(
            text(title)
                .font(ty.sm_medium)
                .color(t.foreground_subtle)
                .truncate_fade()
                .grow(1.0)
                .min_w(0.0),
        )
}

fn account_menu_body(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    match s.sidebar_account_submenu.as_deref() {
        Some("language") => account_language_menu(s, t),
        Some("theme") => account_theme_menu(s, t),
        Some("mode") => account_mode_menu(s, t),
        Some("zoom") => account_zoom_menu(s, t),
        _ => account_main_menu(s, t, k),
    }
}

fn account_main_menu(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let signed_in = s.auth.authenticated;
    let mut menu = col().key("account-main-menu").w_full().gap(1.0);

    if signed_in {
        let name = account_display_name(s);
        let id_text = s
            .auth
            .account_label
            .clone()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| name.clone());
        let copied = s.is_copied("sidebar-account-id");
        let copy_label = loc(s, "点击复制用户 ID", "Click to copy user ID");
        let copy_id = id_text.clone();
        let copy_btn = row()
            .key("account-copy-id")
            .size(20.0, 20.0)
            .center()
            .shrink_by(0.0)
            .radius(t.radius_sm)
            .cursor(Cursor::Pointer)
            .fill(Color::TRANSPARENT)
            .hover_fill(t.hover)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(copy_label.clone())
            .help(copy_label)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                tx.copy(copy_id.clone());
                s.mark_copied("sidebar-account-id");
                tx.instant();
            })
            .child(if copied {
                icon_el(&icons::CHECK, 12.0, t.success)
            } else {
                icon_el(&icons::COPY, 12.0, t.foreground_subtle)
            });

        let mut name_row = row()
            .key("account-profile-name-row")
            .w_full()
            .items_center()
            .gap(6.0)
            .child(
                text(name)
                    .font(ty.base_medium)
                    .color(t.foreground)
                    .truncate_fade()
                    .grow(1.0)
                    .min_w(0.0),
            );
        if let Some(provider) = s.auth.provider.as_deref().filter(|v| !v.trim().is_empty()) {
            name_row = name_row.child(
                row()
                    .key("account-provider-badge")
                    .h(16.0)
                    .px(5.0)
                    .items_center()
                    .shrink_by(0.0)
                    .radius(t.radius_sm)
                    .fill(t.surface)
                    .child(
                        text(provider.to_string())
                            .font(ty.xs)
                            .color(t.foreground_subtle),
                    ),
            );
        }

        let profile = row()
            .key("account-profile-header")
            .w_full()
            .items_center()
            .gap(10.0)
            .px(8.0)
            .py(6.0)
            .child(avatar_el(s, t, k, 32.0))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(name_row)
                    .child(
                        row()
                            .key("account-id-row")
                            .w_full()
                            .items_center()
                            .gap(4.0)
                            .child(
                                text(format!("ID: {id_text}"))
                                    .font(ty.sm)
                                    .color(t.foreground_subtle)
                                    .truncate_fade()
                                    .grow(1.0)
                                    .min_w(0.0),
                            )
                            .child(copy_btn),
                    ),
            );
        menu = menu
            .child(profile)
            .child(menu_separator("account-sep-profile", t));
    }

    let chevron = || Some(icon_el(&icons::CHEVRON_RIGHT, 14.0, t.foreground_subtlest));
    menu = menu
        .child(menu_item(
            "account-menu-language",
            &icons::GLOBE,
            loc(s, "界面语言", "Language"),
            chevron(),
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.sidebar_account_submenu = Some("language".to_string());
                tx.instant();
            },
            t,
        ))
        .child(menu_item(
            "account-menu-theme",
            &icons::PALETTE,
            loc(s, "界面主题", "App theme"),
            chevron(),
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.sidebar_account_submenu = Some("theme".to_string());
                tx.instant();
            },
            t,
        ))
        .child(menu_item(
            "account-menu-mode",
            &ICON_PENCIL_RULER,
            loc(s, "界面模式", "Interface mode"),
            chevron(),
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.sidebar_account_submenu = Some("mode".to_string());
                tx.instant();
            },
            t,
        ))
        .child(menu_item(
            "account-menu-zoom",
            &ICON_ZOOM_IN,
            loc(s, "界面缩放", "Interface zoom"),
            chevron(),
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.sidebar_account_submenu = Some("zoom".to_string());
                tx.instant();
            },
            t,
        ))
        .child(menu_separator("account-sep-usage", t))
        .child(menu_item(
            "account-menu-usage",
            &icons::BAR_CHART_3,
            loc(s, "使用统计", "Usage stats"),
            None,
            false,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                close_account_menu(s);
                s.open_settings_section(SettingsSection::Usage);
            },
            t,
        ))
        .child(menu_item(
            "account-menu-upgrade",
            &icons::ROCKET,
            loc(s, "升级", "Upgrade"),
            None,
            false,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                close_account_menu(s);
                s.open_settings_section(SettingsSection::ModelProvider);
            },
            t,
        ));

    if signed_in {
        menu = menu
            .child(menu_separator("account-sep-disconnect", t))
            .child(menu_item(
                "account-menu-disconnect",
                &icons::LOG_OUT,
                loc(s, "断开连接", "Disconnect"),
                None,
                false,
                |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    close_account_menu(s);
                    s.request_auth_logout();
                },
                t,
            ));
    } else {
        let connect_label = loc(s, "连接使用", "Connect");
        menu = menu
            .child(menu_separator("account-sep-connect", t))
            .child(menu_item(
                "account-menu-connect",
                &ICON_LOG_IN,
                connect_label,
                None,
                false,
                |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    close_account_menu(s);
                    let mut url = s
                        .auth_pending
                        .as_ref()
                        .map(|pending| pending.authorize_url.clone())
                        .filter(|url| !url.trim().is_empty());
                    if url.is_none() && !s.auth.login_url.trim().is_empty() {
                        url = Some(s.auth.login_url.clone());
                    }
                    let _ = s.request_auth_start_oauth(None);
                    if let Some(url) = url {
                        let _ = tx.open_url(&url);
                    }
                },
                t,
            ));
    }
    menu
}

fn set_local_official_str(s: &mut AppState, key: &str, value: &str) {
    if let Some(obj) = s.official_settings.as_object_mut() {
        obj.insert(
            key.to_string(),
            serde_json::Value::String(value.to_string()),
        );
    }
}

fn account_language_menu(s: &AppState, t: &ZCodeTokens) -> El {
    let system_pref = matches!(s.official_str("localePreference"), "" | "system");
    let mut menu = col()
        .key("account-submenu-language")
        .w_full()
        .gap(1.0)
        .child(submenu_header(s, t, loc(s, "界面语言", "Language")));
    menu = menu.child(submenu_option(
        "account-lang-system",
        loc(s, "系统默认", "System default"),
        system_pref,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            let sys = Locale::detect_system();
            s.locale = sys;
            set_local_official_str(s, "localePreference", "system");
            set_local_official_str(s, "locale", sys.tag());
            s.patch_shared_settings(serde_json::json!({
                "locale": sys.tag(),
                "localePreference": "system",
            }));
            let _ = s.save_settings();
            close_account_menu(s);
        },
        t,
    ));
    for locale in Locale::ALL {
        menu = menu.child(submenu_option(
            &format!("account-lang-{}", locale.tag()),
            locale.native_name().to_string(),
            !system_pref && s.locale == locale,
            move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.set_locale(locale);
                set_local_official_str(s, "locale", locale.tag());
                set_local_official_str(s, "localePreference", locale.tag());
                let _ = s.save_settings();
                close_account_menu(s);
            },
            t,
        ));
    }
    menu
}

fn account_theme_menu(s: &AppState, t: &ZCodeTokens) -> El {
    let prefs: [(ThemePref, &str, &str, &str); 3] = [
        (
            ThemePref::System,
            "系统默认",
            "System default",
            "account-theme-system",
        ),
        (
            ThemePref::Dark,
            "深色主题",
            "Dark theme",
            "account-theme-dark",
        ),
        (
            ThemePref::Light,
            "浅色主题",
            "Light theme",
            "account-theme-light",
        ),
    ];
    let mut menu = col()
        .key("account-submenu-theme")
        .w_full()
        .gap(1.0)
        .child(submenu_header(s, t, loc(s, "界面主题", "App theme")));
    for (pref, zh, en, key) in prefs {
        menu = menu.child(submenu_option(
            key,
            loc(s, zh, en),
            s.settings.theme_pref == pref,
            move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.set_theme_pref(pref);
                let _ = s.save_settings();
                close_account_menu(s);
            },
            t,
        ));
    }
    menu
}

fn interface_mode(s: &AppState) -> String {
    if let Some(value) = s
        .m3_get("interfaceMode")
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty())
    {
        return value.to_string();
    }
    let official = s.official_str("interfaceMode");
    if !official.is_empty() {
        return official.to_string();
    }
    "coding".to_string()
}

fn set_interface_mode(s: &mut AppState, mode: &str) {
    s.m3.data.insert(
        "interfaceMode".to_string(),
        serde_json::Value::String(mode.to_string()),
    );
    set_local_official_str(s, "interfaceMode", mode);
    s.patch_shared_settings(serde_json::json!({ "interfaceMode": mode }));
}

fn account_mode_menu(s: &AppState, t: &ZCodeTokens) -> El {
    let current = interface_mode(s);
    let coding = current.is_empty() || current == "coding";
    let mut menu = col()
        .key("account-submenu-mode")
        .w_full()
        .gap(1.0)
        .child(submenu_header(s, t, loc(s, "界面模式", "Interface mode")));
    menu = menu
        .child(submenu_option(
            "account-mode-coding",
            loc(s, "编程模式", "Coding mode"),
            coding,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                set_interface_mode(s, "coding");
                close_account_menu(s);
            },
            t,
        ))
        .child(submenu_option(
            "account-mode-office",
            loc(s, "办公模式", "Office mode"),
            !coding,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                set_interface_mode(s, "office");
                close_account_menu(s);
            },
            t,
        ));
    menu
}

fn account_zoom_menu(s: &AppState, t: &ZCodeTokens) -> El {
    let mut menu = col()
        .key("account-submenu-zoom")
        .w_full()
        .gap(1.0)
        .child(submenu_header(s, t, loc(s, "界面缩放", "Interface zoom")));
    menu = menu
        .child(submenu_option(
            "account-zoom-in",
            loc(s, "放大", "Zoom in"),
            false,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.adjust_ui_font_size(1.0);
                let _ = s.save_settings();
                close_account_menu(s);
            },
            t,
        ))
        .child(submenu_option(
            "account-zoom-out",
            loc(s, "缩小", "Zoom out"),
            false,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.adjust_ui_font_size(-1.0);
                let _ = s.save_settings();
                close_account_menu(s);
            },
            t,
        ))
        .child(submenu_option(
            "account-zoom-reset",
            loc(s, "实际大小", "Actual size"),
            false,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.set_ui_font_size(14.0);
                let _ = s.save_settings();
                close_account_menu(s);
            },
            t,
        ));
    menu
}
// ── Shared local helpers ────────────────────────────────────────────────────

/// OpenCode sidebar fold reveal (Top, feather 10 pt) combined with opacity fade,
/// GLIDE 0.26 s in / 0.22 s out. Used for project children expand/collapse.
fn fold_transition() -> Transition {
    let effect = Effect {
        opacity: 0.0,
        reveal: Some(Reveal {
            edge: Edge::Top,
            feather: 10.0,
        }),
        ..Effect::IDENTITY
    };
    Transition {
        insertion: effect,
        removal: effect,
        ..Transition::opacity()
    }
    .springs(SpringPair::new(
        Spring::new(0.26, 0.0),
        Spring::new(0.22, 0.0),
    ))
}

/// OpenCode session title replace: blur_replace sigma 1.5 / scale .96, .35 in / .28 out.
fn title_transition() -> Transition {
    Transition::blur_replace().springs(SpringPair::new(
        Spring::new(0.35, 0.0),
        Spring::new(0.28, 0.0),
    ))
}

/// Active selection pill fade when it appears/disappears without a matched flight:
/// out .22 / in .20 (OpenCode sidebar row transition).
fn active_pill_transition() -> Transition {
    Transition::opacity().springs(SpringPair::new(
        Spring::new(0.22, 0.0),
        Spring::new(0.20, 0.0),
    ))
}

/// Indicator swap fade: out .15 / in .11.
fn indicator_transition() -> Transition {
    Transition::opacity().springs(SpringPair::new(
        Spring::new(0.15, 0.0),
        Spring::new(0.11, 0.0),
    ))
}

/// Ghost icon button: transparent at rest, hover fill, icon brightens via hover group,
/// token hover/press motion, subtle press scale and keyboard focus ring.
fn ghost_button(
    k: &Kit,
    t: &ZCodeTokens,
    icon: &'static Icon,
    icon_size: f32,
    side: f32,
    radius: f32,
    color: Color,
    hover_color: Color,
    hover_bg: Color,
) -> El {
    let button = row()
        .size(side, side)
        .center()
        .radius(radius)
        .cursor(Cursor::Pointer)
        .fill(Color::TRANSPARENT)
        .hover_fill(hover_bg)
        .hover_group()
        .child(icon_el(icon, icon_size, color).group_color(hover_color));
    k.apply_interaction_motion(button)
        .press_scale(0.94)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
}

/// "Add project" opens both the native folder picker (Rune `Tx::open_folder`) and the
/// in-app fallback dialog (`add_project_open`). The fallback stays usable when the OS
/// picker is unavailable (portal-less Linux / headless runs) or the user cancels.
fn open_add_project(s: &mut AppState, tx: &mut Tx) {
    s.add_project_open = true;
    s.begin_add_project_dialog();
    let title = s.tr("workspaceSidebar.addProject");
    let options = FileDialogOptions {
        title,
        ..Default::default()
    };
    tx.open_folder(
        options,
        |s: &mut AppState, result: FileDialogResult, _tx: &mut Tx| match result {
            Ok(Some(path)) => {
                let path = path.to_string_lossy().to_string();
                let had_pending = s.pending_file_dialog.is_some();
                match s.apply_file_dialog_result(Some(path.as_str())) {
                    Ok(_) => {
                        if !had_pending {
                            // 回退弹窗已先行消费 pending：原生选择结果仍应以该目录打开项目。
                            s.set_add_project_path(path.clone());
                            let _ = s.request_project_open(&path, None);
                        }
                        s.add_project_open = false;
                    }
                    Err(_) => {
                        s.set_add_project_path(path);
                        s.add_project_open = true;
                    }
                }
            }
            Ok(None) => {
                // 用户取消系统选择器：清掉 pending，保留手动输入回退弹窗。
                s.clear_pending_file_dialog();
            }
            Err(_) => {
                // 无桌面 portal / 无头环境：原生选择器不可用，退回手动路径弹窗。
                s.clear_pending_file_dialog();
                s.add_project_open = true;
            }
        },
    );
}

/// Compact 16px hint chip for session-row workflow / browser-extension state.
fn hint_chip(icon: &'static Icon, color: Color, t: &ZCodeTokens, tip: String) -> El {
    row()
        .size(16.0, 16.0)
        .center()
        .radius(8.0)
        .fill(t.surface)
        .label(tip.clone())
        .help(tip)
        .child(icon_el(icon, 11.0, color))
}

fn new_task(s: &mut AppState, tx: &mut Tx) {
    // 从 Automations/PluginStore/Settings 发起新建任务时立即回到工作区，避免主区仍停在旧视图。
    s.exit_secondary_view_to_workspace();
    let project_id = s
        .active_project_id
        .clone()
        .or_else(|| s.projects.first().map(|p| p.id.clone()));
    let mut params = SessionsCreateParams::default();
    params.project_id = project_id;
    match s.request_session_create(params) {
        Ok(Some(_)) => {}
        _ => s.clear_active_session(),
    }
    // OpenCode new-task handoff: land the draft settled and hand focus to the composer.
    tx.settle();
    tx.focus_when_shown("composer-input", false);
}

fn commit_rename(s: &mut AppState) {
    let Some(id) = s.rename_session_id.clone() else {
        return;
    };
    let title = s.rename_task.text.trim().to_string();
    if title.is_empty() {
        s.cancel_rename_session();
        return;
    }
    match s.request_session_rename(&id, &title) {
        Ok(Some(_)) => {}
        _ => {
            if let Some(mut sess) = s.session_by_id(&id).cloned() {
                sess.title = title;
                sess.title_overridden = true;
                s.upsert_session(sess);
            }
            s.cancel_rename_session();
        }
    }
}

fn delete_session(s: &mut AppState, id: &str) {
    if s.rename_session_id.as_deref() == Some(id) {
        s.cancel_rename_session();
    }
    if s.archive_confirm_session.as_deref() == Some(id) {
        s.archive_confirm_session = None;
    }
    match s.request_session_delete(id) {
        Ok(Some(_)) => {}
        _ => s.remove_session(id),
    }
}

fn project_matches_query(project: &ProjectSummary, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    if project.name.to_lowercase().contains(query) {
        return true;
    }
    if project
        .primary_root
        .as_deref()
        .map(|root| root.to_lowercase().contains(query))
        .unwrap_or(false)
    {
        return true;
    }
    project
        .roots
        .iter()
        .any(|root| root.root_path.to_lowercase().contains(query))
}

fn session_matches(sess: &SessionSummary, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    sess.title.to_lowercase().contains(query)
        || sess.session_id.to_lowercase().contains(query)
        || sess.workspace_path.to_lowercase().contains(query)
        || sess
            .provider
            .as_deref()
            .map(|v| v.to_lowercase().contains(query))
            .unwrap_or(false)
        || sess
            .model
            .as_deref()
            .map(|v| v.to_lowercase().contains(query))
            .unwrap_or(false)
}

fn relative_time(updated_at: i64, now: i64) -> Option<String> {
    if updated_at <= 0 {
        return None;
    }
    let secs = (now - updated_at) / 1000;
    if secs < 60 {
        return None;
    }
    if secs < 3_600 {
        return Some(format!("{}m", secs / 60));
    }
    if secs < 86_400 {
        return Some(format!("{}h", secs / 3_600));
    }
    if secs < 604_800 {
        return Some(format!("{}d", secs / 86_400));
    }
    if secs < 31_536_000 {
        return Some(format!("{}w", secs / 604_800));
    }
    Some(format!("{}y", secs / 31_536_000))
}

// Keys absent from the frozen 150-key i18n subset: localized inline for the two locales.
fn collapse_sidebar_label(s: &AppState) -> String {
    match s.locale {
        Locale::ZhCn => "收起侧栏".to_string(),
        Locale::EnUs => "Collapse sidebar".to_string(),
    }
}

fn project_toggle_label(s: &AppState, collapsed: bool) -> String {
    match (s.locale, collapsed) {
        (Locale::ZhCn, true) => "展开项目".to_string(),
        (Locale::ZhCn, false) => "折叠项目".to_string(),
        (Locale::EnUs, true) => "Expand project".to_string(),
        (Locale::EnUs, false) => "Collapse project".to_string(),
    }
}

fn rename_task_label(s: &AppState) -> String {
    match s.locale {
        Locale::ZhCn => "重命名任务".to_string(),
        Locale::EnUs => "Rename task".to_string(),
    }
}

fn delete_task_label(s: &AppState) -> String {
    match s.locale {
        Locale::ZhCn => "删除任务".to_string(),
        Locale::EnUs => "Delete task".to_string(),
    }
}

fn workflow_hint_label(s: &AppState, title: Option<&str>) -> String {
    let base = match s.locale {
        Locale::ZhCn => "工作流运行中",
        Locale::EnUs => "Workflow running",
    };
    match title.map(str::trim).filter(|t| !t.is_empty()) {
        Some(title) => format!("{base}: {title}"),
        None => base.to_string(),
    }
}

fn browser_ext_hint_label(s: &AppState) -> String {
    match s.locale {
        Locale::ZhCn => "浏览器扩展已连接".to_string(),
        Locale::EnUs => "Browser extension connected".to_string(),
    }
}

/// Shared running predicate for rows and Pinned-section ordering (preserves Wave 13b).
fn session_running(s: &AppState, sess: &SessionSummary) -> bool {
    let sid = sess.session_id.as_str();
    s.is_session_streaming(sid)
        || s.pending_send
            .as_ref()
            .and_then(|p| p.session_id.as_deref())
            == Some(sid)
        || match sess.phase.as_deref() {
            Some(p) => matches!(p, "prewarming" | "running"),
            None => matches!(
                sess.status.as_deref(),
                Some("running" | "streaming" | "busy" | "in_progress" | "working")
            ),
        }
}

fn pinned_section_label(s: &AppState) -> String {
    match s.locale {
        Locale::ZhCn => "已置顶".to_string(),
        Locale::EnUs => "Pinned".to_string(),
    }
}

fn pin_task_label(s: &AppState, pinned: bool) -> String {
    match (s.locale, pinned) {
        (Locale::ZhCn, true) => "取消置顶任务".to_string(),
        (Locale::ZhCn, false) => "置顶任务".to_string(),
        (Locale::EnUs, true) => "Unpin task".to_string(),
        (Locale::EnUs, false) => "Pin task".to_string(),
    }
}

fn archive_task_label(s: &AppState, archived: bool) -> String {
    match (s.locale, archived) {
        (Locale::ZhCn, true) => "取消归档任务".to_string(),
        (Locale::ZhCn, false) => "归档任务".to_string(),
        (Locale::EnUs, true) => "Unarchive task".to_string(),
        (Locale::EnUs, false) => "Archive task".to_string(),
    }
}

fn archive_blocked_label(s: &AppState) -> String {
    match s.locale {
        Locale::ZhCn => "任务运行中，请先停止后再归档".to_string(),
        Locale::EnUs => "Stop the running task before archiving".to_string(),
    }
}

fn archived_toggle_label(s: &AppState, visible: bool) -> String {
    match (s.locale, visible) {
        (Locale::ZhCn, true) => "隐藏已归档会话".to_string(),
        (Locale::ZhCn, false) => "显示已归档会话".to_string(),
        (Locale::EnUs, true) => "Hide archived sessions".to_string(),
        (Locale::EnUs, false) => "Show archived sessions".to_string(),
    }
}
