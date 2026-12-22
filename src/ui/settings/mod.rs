//! Categorized Settings modal (22 visible sections + hidden Workspace File Search)
//! and shared UI helpers used by `basics`, `capabilities`, and
//! `data_and_ecosystem`.

pub mod automations;
pub mod basics;
pub mod capabilities;
pub mod data_and_ecosystem;
pub mod model_provider;
pub mod plugin_store;
pub mod usage;

use rune::{
    Align, Color, Cursor, Curve, Cx, Easing, El, Icon, Key, KeyEvent, ScrollFade, ScrollSpec,
    Spring, Transition, Tx, col, el, row, text,
};
use rune_kit::{Kit, Loader, ScrollBar, ScrollBarStyle, TextInput};

use crate::i18n::Locale;
use crate::icons;
use crate::m3_state::{EcosystemModal, MainView, SettingsGroup, SettingsSection};
use crate::state::AppState;
use crate::theme::ZCodeTokens;

pub fn is_zh(s: &AppState) -> bool {
    matches!(s.locale, Locale::ZhCn)
}

pub fn loc(s: &AppState, zh: &str, en: &str) -> String {
    if is_zh(s) {
        zh.to_string()
    } else {
        en.to_string()
    }
}

pub fn section_header(title: &str, subtitle: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let mut head = col()
        .w_full()
        .gap(4.0)
        .child(text(title.to_string()).font(ty.xl).color(t.foreground));
    if !subtitle.trim().is_empty() {
        head = head.child(
            text(subtitle.to_string())
                .font(ty.sm)
                .color(t.foreground_subtle)
                .w_full()
                .min_w(0.0)
                .shrink()
                .wrap(),
        );
    }
    head
}

pub fn card(t: &ZCodeTokens) -> El {
    col()
        .w_full()
        .radius(12.0)
        .fill(t.card)
        .border(1.0, t.border)
        .padding(16.0)
        .gap(12.0)
}

pub fn setting_row(title: &str, desc: &str, control: El, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let mut left = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
        text(title.to_string())
            .font(ty.base_medium)
            .color(t.foreground),
    );
    if !desc.trim().is_empty() {
        left = left.child(
            text(desc.to_string())
                .font(ty.sm)
                .color(t.foreground_subtle)
                .w_full()
                .min_w(0.0)
                .shrink()
                .wrap(),
        );
    }
    row()
        .w_full()
        .items_center()
        .gap(16.0)
        .child(left)
        .child(control)
}

fn ghost_hover_motion(el: El) -> El {
    el.hover_motion(
        Curve::tween(0.12, Easing::EASE_OUT),
        Curve::tween(0.10, Easing::EASE_OUT),
    )
}

pub fn toggle_btn(
    key: &str,
    checked: bool,
    on_toggle: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let track = row()
        .key(key.to_string())
        .role("switch")
        .checked(checked)
        .size(36.0, 20.0)
        .radius(10.0)
        .padding(2.0)
        .items_center()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .fill(if checked { t.brand } else { t.surface_hover })
        .motion(Spring::new(0.18, 0.0))
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            on_toggle(s, tx);
            tx.instant();
        });
    let track = if checked {
        track.justify_end()
    } else {
        track.justify_start()
    };
    ghost_hover_motion(track).child(el().size(16.0, 16.0).radius(8.0).fill(if checked {
        t.background
    } else {
        t.foreground_subtle
    }))
}

pub fn pill_btn(
    key: &str,
    label: &str,
    active: bool,
    primary: bool,
    danger: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let (fill, fg) = if danger {
        if primary || active {
            (t.destructive, t.destructive_foreground)
        } else {
            (t.destructive_surface, t.destructive)
        }
    } else if primary {
        (t.brand, t.primary_foreground)
    } else if active {
        (t.secondary, t.foreground)
    } else {
        (Color::TRANSPARENT, t.foreground)
    };
    let hover_bg = if primary || (danger && (primary || active)) {
        t.background.alpha(0.14)
    } else if danger {
        t.destructive_surface
    } else {
        t.hover
    };
    let mut button = row()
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
        .fill(fill)
        .hover(hover_bg)
        .press(t.selected)
        .press_scale(0.98)
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            on_press(s, tx);
            tx.instant();
        })
        .child(text(label.to_string()).font(ty.sm_medium).color(
            if primary || (danger && active) {
                fg
            } else if danger {
                t.destructive
            } else {
                t.foreground
            },
        ));
    if active && !primary && !danger {
        button = button.border(1.0, t.border);
    }
    ghost_hover_motion(button)
}

pub fn icon_btn(
    key: &str,
    icon: &'static Icon,
    label: &str,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
    t: &ZCodeTokens,
) -> El {
    let label_text = label.to_string();
    let button = el()
        .key(key.to_string())
        .size(28.0, 28.0)
        .center()
        .radius(8.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label_text.clone())
        .help(label_text)
        .fill(Color::TRANSPARENT)
        .hover_group_pointer()
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .press_scale(0.96)
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            on_press(s, tx);
            tx.instant();
        })
        .child(
            rune::icon(icon, 16.0)
                .color(t.foreground_subtle)
                .group_color(t.foreground)
                .a11y_hidden(),
        );
    ghost_hover_motion(button)
}

pub enum BadgeTone {
    Neutral,
    Success,
    Warning,
    Danger,
    Accent,
}

pub fn badge(label: &str, tone: BadgeTone, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let (fill, ink) = match tone {
        BadgeTone::Neutral => (t.surface, t.foreground_subtle),
        BadgeTone::Success => (t.success_surface, t.success_surface_foreground),
        BadgeTone::Warning => (t.warning_surface, t.warning_surface_foreground),
        BadgeTone::Danger => (t.destructive_surface, t.destructive_surface_foreground),
        BadgeTone::Accent => (t.selected, t.foreground),
    };
    row()
        .h(20.0)
        .px(7.0)
        .items_center()
        .justify_center()
        .radius(6.0)
        .fill(fill)
        .child(text(label.to_string()).font(ty.xs_medium).color(ink))
}

pub fn empty_box(title: &str, desc: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let mut box_el = col()
        .w_full()
        .items_center()
        .justify_center()
        .py(28.0)
        .px(16.0)
        .gap(6.0)
        .radius(10.0)
        .fill(t.background)
        .border(1.0, t.border)
        .child(
            text(title.to_string())
                .font(ty.base_medium)
                .color(t.foreground)
                .w_full()
                .align(Align::Center),
        );
    if !desc.trim().is_empty() {
        box_el = box_el.child(
            text(desc.to_string())
                .font(ty.sm)
                .color(t.foreground_subtle)
                .w_full()
                .align(Align::Center)
                .wrap(),
        );
    }
    box_el
}

pub fn loading_box(label: &str, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    col()
        .w_full()
        .items_center()
        .justify_center()
        .py(24.0)
        .px(16.0)
        .gap(8.0)
        .child(
            Loader::new()
                .size(18.0)
                .color(t.foreground_subtle)
                .period(1.0)
                .essential(true)
                .build(k),
        )
        .child(
            text(label.to_string())
                .font(ty.sm)
                .color(t.foreground_subtle),
        )
}

pub fn error_box(msg: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .w_full()
        .items_start()
        .gap(8.0)
        .px(12.0)
        .py(10.0)
        .radius(10.0)
        .fill(t.destructive_surface)
        .border(1.0, t.destructive)
        .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.destructive))
        .child(
            text(msg.to_string())
                .font(ty.sm)
                .color(t.destructive_surface_foreground)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap(),
        )
}

pub fn host_only_box(s: &AppState, feature_zh: &str, feature_en: &str, t: &ZCodeTokens) -> El {
    let feature = if is_zh(s) { feature_zh } else { feature_en };
    let title = loc(s, "仅桌面端可用", "Desktop host only");
    let desc = if is_zh(s) {
        format!("{feature} 仅在连接到 ZCode Desktop Host 时可用。")
    } else {
        format!("{feature} is only available when connected to the ZCode Desktop Host.")
    };
    empty_box(&title, &desc, t)
}

pub fn progress_bar(ratio: f32, t: &ZCodeTokens) -> El {
    let frac = if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.0
    };
    row()
        .w_full()
        .h(6.0)
        .radius(3.0)
        .fill(t.surface_hover)
        .clip_rounded(3.0)
        .child(row().h(6.0).w_frac(frac).radius(3.0).fill(t.brand))
}

pub fn modal_frame(
    key: &str,
    title: &str,
    subtitle: &str,
    width: f32,
    body: El,
    footer_left: Option<El>,
    on_close: impl Fn(&mut AppState, &mut Tx) + Copy + 'static,
    s: &AppState,
    t: &ZCodeTokens,
    _k: &Kit,
) -> El {
    let ty = t.typography();
    let close_label = s.tr("common.close");
    let close_title = loc(s, "关闭", "Close");

    let mut heading = col()
        .key(format!("{key}-heading"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(text(title.to_string()).font(ty.xl).color(t.foreground));
    if !subtitle.trim().is_empty() {
        heading = heading.child(
            text(subtitle.to_string())
                .font(ty.sm)
                .color(t.foreground_subtle)
                .truncate_fade(),
        );
    }
    let header = row()
        .key(format!("{key}-header"))
        .w_full()
        .shrink_by(0.0)
        .px(20.0)
        .py(14.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(heading)
        .child(icon_btn(
            &format!("{key}-close"),
            &icons::X,
            &close_title,
            move |s: &mut AppState, tx: &mut Tx| on_close(s, tx),
            t,
        ));

    let body_slot = col()
        .key(format!("{key}-body"))
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .child(body);

    let notice_text =
        s.m3.status_notice
            .as_deref()
            .filter(|msg| !msg.trim().is_empty());
    let left_content = if let Some(msg) = notice_text {
        row()
            .key(format!("{key}-status-notice"))
            .w_full()
            .items_center()
            .gap(6.0)
            .px(10.0)
            .py(4.0)
            .radius(8.0)
            .fill(t.surface)
            .border(1.0, t.border)
            .transition(Transition::none())
            .child(icons::icon_el(&icons::INFO, 13.0, t.foreground_subtle))
            .child(
                text(msg.to_string())
                    .font(ty.xs)
                    .color(t.foreground_subtle)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .truncate_fade(),
            )
            .child(
                row()
                    .key(format!("{key}-status-notice-dismiss"))
                    .size(18.0, 18.0)
                    .shrink_by(0.0)
                    .center()
                    .radius(4.0)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .focus_ring(2.0, 1.0, t.border_focus)
                    .role("button")
                    .label(loc(s, "关闭提示", "Dismiss"))
                    .fill(Color::TRANSPARENT)
                    .hover_fill(t.hover)
                    .press_fill(t.selected)
                    .transition(Transition::none())
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        s.m3.status_notice = None;
                        tx.instant();
                    })
                    .child(
                        rune::icon(&icons::X, 11.0)
                            .color(t.foreground_subtle)
                            .a11y_hidden(),
                    ),
            )
    } else {
        let fallback = footer_left.unwrap_or_else(|| {
            text(loc(s, "按 Esc 关闭", "Press Esc to close"))
                .font(ty.xs)
                .color(t.foreground_subtle)
        });
        el().key(format!("{key}-footer-fallback"))
            .w_full()
            .min_w(0.0)
            .child(fallback)
    };
    let done_key = format!("{key}-done");
    let done = pill_btn(
        &done_key,
        &close_label,
        false,
        true,
        false,
        move |s: &mut AppState, tx: &mut Tx| on_close(s, tx),
        t,
    );
    let footer = row()
        .key(format!("{key}-footer"))
        .w_full()
        .shrink_by(0.0)
        .px(20.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .border_sides([0.5, 0.0, 0.0, 0.0], t.border)
        .child(
            col()
                .key(format!("{key}-footer-left"))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(left_content),
        )
        .child(done);

    col()
        .key(format!("{key}-modal"))
        .w(width)
        .max_w_frac(0.94)
        .h(820.0)
        .max_h_frac(0.92)
        .min_h(0.0)
        .radius(16.0)
        .fill(t.popover)
        .border(1.0, t.popover_border)
        .shadow(8.0, 28.0, Color::BLACK.alpha(0.30))
        .clip_rounded(16.0)
        .role("dialog")
        .label(title.to_string())
        .focus_return("composer-input")
        .modal_tx(true, on_close)
        .child(header)
        .child(body_slot)
        .child(footer)
}

fn section_icon(section: SettingsSection) -> &'static Icon {
    match section {
        SettingsSection::General => &icons::SETTINGS,
        SettingsSection::Appearance => &icons::PALETTE,
        SettingsSection::ModelProvider => &icons::PACKAGE,
        SettingsSection::Browser => &icons::GLOBE,
        SettingsSection::ComputerUse => &icons::MONITOR,
        SettingsSection::RemoteDevices => &icons::HARD_DRIVE,
        SettingsSection::Shortcuts => &icons::KEYBOARD,
        SettingsSection::WorkspaceFileSearch => &icons::SEARCH,
        SettingsSection::Personalization => &icons::USER,
        SettingsSection::AgentBehavior => &icons::SLIDERS_HORIZONTAL,
        SettingsSection::Memory => &icons::BRAIN,
        SettingsSection::Subagents => &icons::BOT,
        SettingsSection::Plugin => &icons::BLOCKS,
        SettingsSection::Mcp => &icons::CABLE,
        SettingsSection::Skill => &icons::WAND_SPARKLES,
        SettingsSection::Commands => &icons::SQUARE_TERMINAL,
        SettingsSection::Hooks => &icons::ANCHOR,
        SettingsSection::DataSync => &icons::REFRESH_CW,
        SettingsSection::Usage => &icons::BAR_CHART_3,
        SettingsSection::Projects => &icons::FOLDER,
        SettingsSection::Worktrees => &icons::GIT_BRANCH,
        SettingsSection::Archives => &icons::ARCHIVE,
        SettingsSection::Shares => &icons::SHARE_2,
    }
}

fn group_label(group: SettingsGroup, zh: bool) -> &'static str {
    match group {
        SettingsGroup::Basics => {
            if zh {
                "基础设置"
            } else {
                "Basics"
            }
        }
        SettingsGroup::AgentCapabilities => {
            if zh {
                "Agent 能力"
            } else {
                "Agent capabilities"
            }
        }
        SettingsGroup::DataAndStats => {
            if zh {
                "数据与统计"
            } else {
                "Data and statistics"
            }
        }
    }
}

fn group_key(group: SettingsGroup) -> &'static str {
    match group {
        SettingsGroup::Basics => "basics",
        SettingsGroup::AgentCapabilities => "agentCapabilities",
        SettingsGroup::DataAndStats => "dataAndStats",
    }
}

fn section_matches(section: SettingsSection, query: &str) -> bool {
    if query.is_empty() {
        return !section.is_hidden();
    }
    if section.is_hidden() {
        return section.label(true).to_lowercase().contains(query)
            || section.label(false).to_lowercase().contains(query)
            || section.keywords().to_lowercase().contains(query)
            || section.id().to_lowercase().contains(query);
    }
    section.label(true).to_lowercase().contains(query)
        || section.label(false).to_lowercase().contains(query)
        || section.keywords().to_lowercase().contains(query)
        || section.id().to_lowercase().contains(query)
}

fn compact_notice(key: &str, s: &AppState, msg: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .key(format!("{key}-status-notice"))
        .grow(1.0)
        .min_w(0.0)
        .items_center()
        .gap(6.0)
        .px(10.0)
        .py(4.0)
        .radius(8.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .transition(Transition::none())
        .child(icons::icon_el(&icons::INFO, 13.0, t.foreground_subtle))
        .child(
            text(msg.to_string())
                .font(ty.xs)
                .color(t.foreground_subtle)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate_fade(),
        )
        .child(
            row()
                .key(format!("{key}-status-notice-dismiss"))
                .size(18.0, 18.0)
                .shrink_by(0.0)
                .center()
                .radius(4.0)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("button")
                .label(loc(s, "关闭提示", "Dismiss"))
                .fill(Color::TRANSPARENT)
                .hover_fill(t.hover)
                .press_fill(t.selected)
                .transition(Transition::none())
                .on_press(|s: &mut AppState, tx: &mut Tx| {
                    s.m3.status_notice = None;
                    tx.instant();
                })
                .child(
                    rune::icon(&icons::X, 11.0)
                        .color(t.foreground_subtle)
                        .a11y_hidden(),
                ),
        )
}

fn help_icon_button(key: &str, s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let label = loc(s, "帮助", "Help");
    ghost_hover_motion(
        row()
            .key(key.to_string())
            .size(28.0, 28.0)
            .shrink_by(0.0)
            .center()
            .radius(8.0)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(label.clone())
            .help(label)
            .fill(Color::TRANSPARENT)
            .hover_fill(t.hover)
            .press_fill(t.selected)
            .transition(Transition::none())
            .child(text("?").font(ty.base_medium).color(t.foreground_subtle)),
    )
}

pub fn sidebar(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let zh = is_zh(s);
    let query = s.m3.settings_search.text.trim().to_lowercase();
    let selected = s.m3.section;

    let drag_spacer = row()
        .key("settings-drag-spacer")
        .w_full()
        .h(48.0)
        .shrink_by(0.0)
        .window_drag()
        .pl(if cfg!(target_os = "macos") { 72.0 } else { 0.0 });

    let back_label = loc(s, "返回工作区", "Back to workspace");
    let back = ghost_hover_motion(
        row()
            .key("settings-back")
            .w_full()
            .h(32.0)
            .px(10.0)
            .gap(8.0)
            .items_center()
            .radius(9999.0)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(back_label.clone())
            .fill(t.surface)
            .hover(t.surface_hover)
            .press(t.selected)
            .transition(Transition::none())
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                s.m3.settings_search.clear();
                s.open_main_view(MainView::Workspace);
                tx.instant();
            })
            .child(icons::icon_el(
                &icons::ARROW_LEFT,
                16.0,
                t.foreground_subtle,
            ))
            .child(
                text(back_label)
                    .font(ty.base)
                    .color(t.foreground_subtle)
                    .truncate_fade(),
            ),
    );

    let search_input = TextInput::new(&s.m3.settings_search)
        .plain()
        .leading_icon(&icons::SEARCH)
        .leading_icon_size(15.0)
        .placeholder(loc(s, "搜索设置", "Search settings"))
        .text_style(ty.base)
        .height(28.0)
        .width(None)
        .autofocus()
        .on_edit(|s: &mut AppState| &mut s.m3.settings_search)
        .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                // Esc 退出设置时统一回工作区（与官方 Settings 退出语义一致），不停留在底层二级视图。
                s.m3.settings_search.clear();
                s.open_main_view(MainView::Workspace);
                tx.instant();
                tx.focus("composer-input", false);
                true
            } else {
                false
            }
        })
        .build(k)
        .key("settings-search");
    let search_box = row()
        .key("settings-search-box")
        .w_full()
        .h(32.0)
        .px(10.0)
        .items_center()
        .gap(6.0)
        .radius(9999.0)
        .border(1.0, t.input_border)
        .fill(t.input)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .child(search_input);

    let mut nav_items: Vec<El> = Vec::new();
    for group in [
        SettingsGroup::Basics,
        SettingsGroup::AgentCapabilities,
        SettingsGroup::DataAndStats,
    ] {
        let group_sections: Vec<SettingsSection> = SettingsSection::ALL
            .iter()
            .copied()
            .filter(|section| section.group() == group && section_matches(*section, &query))
            .collect();
        if group_sections.is_empty() {
            continue;
        }
        nav_items.push(
            row()
                .key(format!("settings-group-{}", group_key(group)))
                .w_full()
                .h(26.0)
                .px(10.0)
                .items_center()
                .child(
                    text(group_label(group, zh))
                        .font(ty.sm_medium)
                        .color(t.foreground_subtle),
                ),
        );
        for section in group_sections {
            let is_selected = section == selected;
            let item = row()
                .key(format!("settings-nav-{}", section.id()))
                .w_full()
                .h(32.0)
                .px(10.0)
                .gap(8.0)
                .items_center()
                .radius(10.0)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("button")
                .label(section.label(zh).to_string())
                .fill(if is_selected {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .hover(if is_selected { t.selected } else { t.hover })
                .press(t.selected)
                .transition(Transition::none())
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.open_settings_section(section);
                    tx.instant();
                })
                .child(icons::icon_el(
                    section_icon(section),
                    16.0,
                    if is_selected {
                        t.foreground
                    } else {
                        t.foreground_subtle
                    },
                ))
                .child(
                    text(section.label(zh))
                        .font(if is_selected { ty.sm_medium } else { ty.sm })
                        .color(if is_selected {
                            t.foreground
                        } else {
                            t.foreground_subtle
                        })
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate_fade(),
                );
            nav_items.push(ghost_hover_motion(item));
        }
    }
    if nav_items.is_empty() {
        nav_items.push(
            row()
                .key("settings-nav-empty")
                .w_full()
                .px(10.0)
                .py(16.0)
                .child(
                    text(loc(s, "未找到相关设置", "No matching settings"))
                        .font(ty.sm)
                        .color(t.foreground_subtle),
                ),
        );
    }
    let nav = col()
        .key("settings-nav")
        .w_full()
        .px(8.0)
        .pb(12.0)
        .gap(2.0)
        .children(nav_items);
    let nav_scroll = col()
        .key("settings-sidebar-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_fade(ScrollFade::strength(16.0).end_only())
        .child(nav)
        .scroll_bar(k);
    let footer_slot = col()
        .key("settings-sidebar-footer")
        .w_full()
        .shrink_by(0.0)
        .child(super::sidebar::footer_view(s, t, k, true));

    col()
        .key("settings-sidebar")
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .fill(t.sidebar)
        .child(drag_spacer)
        .child(
            col()
                .key("settings-back-host")
                .w_full()
                .shrink_by(0.0)
                .px(8.0)
                .pt(8.0)
                .pb(4.0)
                .child(back),
        )
        .child(
            col()
                .key("settings-search-host")
                .w_full()
                .shrink_by(0.0)
                .px(12.0)
                .pb(8.0)
                .child(search_box),
        )
        .child(nav_scroll)
        .child(footer_slot)
}

pub fn content(s: &AppState, cx: &Cx<AppState>, t: &ZCodeTokens, k: &Kit) -> El {
    let selected = s.m3.section;
    let notice_text =
        s.m3.status_notice
            .as_deref()
            .filter(|msg| !msg.trim().is_empty());
    let mut topbar = row()
        .key("settings-topbar")
        .w_full()
        .h(48.0)
        .shrink_by(0.0)
        .window_drag()
        .pl(24.0)
        .pr(if cfg!(target_os = "macos") { 24.0 } else { 8.0 })
        .gap(8.0)
        .items_center();
    if let Some(msg) = notice_text {
        topbar = topbar.child(compact_notice("settings", s, msg, t));
    } else {
        topbar = topbar.child(el().grow(1.0));
    }
    topbar = topbar.child(help_icon_button("settings-help", s, t));
    if !cfg!(target_os = "macos") {
        topbar = topbar.child(crate::ui::header::window_controls(s, cx, t, k));
    }

    let section_view = match selected {
        SettingsSection::ModelProvider => model_provider::view(s, t, k),
        SettingsSection::Usage => usage::view(s, t, k),
        _ => match selected.group() {
            SettingsGroup::Basics => basics::view(selected, s, t, k),
            SettingsGroup::AgentCapabilities => capabilities::view(selected, s, t, k),
            SettingsGroup::DataAndStats => data_and_ecosystem::view(selected, s, t, k),
        },
    };
    let center = col()
        .key("settings-content")
        .w_full()
        .max_w(896.0)
        .self_center()
        .px(32.0)
        .pb(40.0)
        .gap(24.0)
        .child(
            col()
                .key(format!("settings-section-{}", selected.id()))
                .w_full()
                .child(section_view),
        );
    let scroll = col()
        .key("settings-content-scroll")
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_fade(ScrollFade::strength(24.0).end_only())
        .child(center)
        .scroll_bar_styled(ScrollBarStyle::from_kit(k).always_visible());

    col()
        .key("settings-content-frame")
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .fill(t.background)
        .child(topbar)
        .child(scroll)
}

fn main_view_page(
    key: &str,
    title: &str,
    max_w: f32,
    body: El,
    s: &AppState,
    cx: &Cx<AppState>,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let notice_text =
        s.m3.status_notice
            .as_deref()
            .filter(|msg| !msg.trim().is_empty());
    let mut header = row()
        .key(format!("{key}-breadcrumb"))
        .w_full()
        .h(48.0)
        .shrink_by(0.0)
        .window_drag()
        .pl(24.0)
        .pr(if cfg!(target_os = "macos") { 24.0 } else { 8.0 })
        .gap(8.0)
        .items_center();
    if !title.trim().is_empty() {
        header = header.child(
            text(title.to_string())
                .font(ty.base_medium)
                .color(t.foreground_subtle),
        );
    }
    if let Some(msg) = notice_text {
        header = header
            .child(el().grow(1.0))
            .child(compact_notice(key, s, msg, t));
    } else {
        header = header.child(el().grow(1.0));
    }
    header = header.child(help_icon_button(&format!("{key}-help"), s, t));
    if !cfg!(target_os = "macos") {
        header = header.child(crate::ui::header::window_controls(s, cx, t, k));
    }

    let center = col()
        .key(format!("{key}-content"))
        .w_full()
        .max_w(max_w)
        .self_center()
        .px(24.0)
        .py(24.0)
        .gap(16.0)
        .child(body);
    let scroll = col()
        .key(format!("{key}-scroll"))
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_fade(ScrollFade::strength(16.0).end_only())
        .child(center)
        .scroll_bar(k);

    col()
        .key(key.to_string())
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.background)
        .child(header)
        .child(scroll)
}

pub fn automations_page(s: &AppState, cx: &Cx<AppState>, t: &ZCodeTokens, k: &Kit) -> El {
    main_view_page(
        "automations-page",
        "",
        1024.0,
        automations::view(s, t, k),
        s,
        cx,
        t,
        k,
    )
}

pub fn plugin_store_page(s: &AppState, cx: &Cx<AppState>, t: &ZCodeTokens, k: &Kit) -> El {
    main_view_page(
        "plugin-store-page",
        "",
        896.0,
        plugin_store::view(s, t, k),
        s,
        cx,
        t,
        k,
    )
}

fn dialog_close_btn(
    key: &str,
    s: &AppState,
    t: &ZCodeTokens,
    on_close: impl Fn(&mut AppState, &mut Tx) + Copy + 'static,
) -> El {
    let close_title = loc(s, "关闭", "Close");
    icon_btn(
        key,
        &icons::X,
        &close_title,
        move |s: &mut AppState, tx: &mut Tx| on_close(s, tx),
        t,
    )
}

fn footerless_dialog(
    key: &str,
    label: &str,
    width: f32,
    height_frac: f32,
    max_h: f32,
    header: El,
    body: El,
    on_close: impl Fn(&mut AppState, &mut Tx) + Copy + 'static,
    t: &ZCodeTokens,
) -> El {
    col()
        .key(format!("{key}-modal"))
        .w(width)
        .max_w_frac(0.94)
        .h_frac(height_frac)
        .max_h(max_h)
        .min_h(0.0)
        .radius(16.0)
        .fill(t.popover)
        .border(1.0, t.popover_border)
        .shadow(8.0, 28.0, Color::BLACK.alpha(0.30))
        .clip_rounded(16.0)
        .role("dialog")
        .label(label.to_string())
        .focus_return("composer-input")
        .modal_tx(true, on_close)
        .child(header)
        .child(
            col()
                .key(format!("{key}-body"))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(body),
        )
}

fn web_remote_dialog(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    on_close: impl Fn(&mut AppState, &mut Tx) + Copy + 'static,
) -> El {
    let ty = t.typography();
    let title = loc(s, "移动端远程控制", "Mobile remote control");
    let desc = loc(
        s,
        "扫码或在手机上打开链接，即可远程控制当前工作区。",
        "Scan the QR code or open the link on your phone to control this workspace.",
    );
    let header = row()
        .key("ecosystem-web-remote-control-header")
        .w_full()
        .shrink_by(0.0)
        .px(20.0)
        .pt(20.0)
        .pb(4.0)
        .gap(12.0)
        .items_center()
        .child(
            row()
                .key("ecosystem-web-remote-control-icon-box")
                .size(40.0, 40.0)
                .shrink_by(0.0)
                .center()
                .radius(10.0)
                .fill(t.surface)
                .border(1.0, t.border)
                .child(icons::icon_el(&icons::MONITOR, 20.0, t.foreground)),
        )
        .child(
            col()
                .key("ecosystem-web-remote-control-heading")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(text(title.clone()).font(ty.lg).color(t.foreground))
                .child(
                    text(desc)
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .w_full()
                        .min_w(0.0)
                        .shrink()
                        .wrap(),
                ),
        )
        .child(dialog_close_btn(
            "ecosystem-web-remote-control-close",
            s,
            t,
            on_close,
        ));
    footerless_dialog(
        "ecosystem-web-remote-control",
        &title,
        896.0,
        0.92,
        820.0,
        header,
        super::bots_dialog::web_remote_control_view(s, t, k),
        on_close,
        t,
    )
}

fn bots_radix_dialog(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    on_close: impl Fn(&mut AppState, &mut Tx) + Copy + 'static,
) -> El {
    let ty = t.typography();
    let title = loc(s, "机器人", "Bots");
    let desc = loc(
        s,
        "把外部聊天工具和 Webhook 接入 ZCode 机器人。",
        "Connect external chats and webhooks to ZCode bots.",
    );
    let header = row()
        .key("ecosystem-bots-header")
        .w_full()
        .shrink_by(0.0)
        .px(16.0)
        .pt(16.0)
        .pb(4.0)
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(icons::icon_el(&icons::BOT, 20.0, t.foreground))
        .child(text(title.clone()).font(ty.lg).color(t.foreground))
        .child(
            text(desc)
                .font(ty.sm)
                .color(t.foreground_subtle)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap(),
        )
        .child(dialog_close_btn("ecosystem-bots-close", s, t, on_close));
    footerless_dialog(
        "ecosystem-bots",
        &title,
        896.0,
        0.88,
        672.0,
        header,
        super::bots_dialog::bots_dialog_view(s, t, k),
        on_close,
        t,
    )
}

pub fn share_radix_dialog(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    on_close: impl Fn(&mut AppState, &mut Tx) + Copy + 'static,
) -> El {
    let title = loc(s, "分享对话", "Share conversation");
    let header = row()
        .key("ecosystem-share-header")
        .w_full()
        .shrink_by(0.0)
        .px(16.0)
        .pt(12.0)
        .pb(0.0)
        .items_center()
        .justify_end()
        .child(dialog_close_btn("ecosystem-share-close", s, t, on_close));
    footerless_dialog(
        "ecosystem-share",
        &title,
        760.0,
        0.86,
        680.0,
        header,
        crate::ui::share_dialog::view(s, t, k),
        on_close,
        t,
    )
}

pub fn ecosystem_modal(s: &AppState, t: &ZCodeTokens, k: &Kit) -> Option<El> {
    let on_close = |s: &mut AppState, tx: &mut Tx| {
        s.close_ecosystem_modal();
        tx.instant();
    };
    match s.m3.ecosystem_modal {
        EcosystemModal::None => None,
        EcosystemModal::WebRemoteControl => Some(web_remote_dialog(s, t, k, on_close)),
        EcosystemModal::Bots => Some(bots_radix_dialog(s, t, k, on_close)),
        EcosystemModal::Share => Some(share_radix_dialog(s, t, k, on_close)),
    }
}
