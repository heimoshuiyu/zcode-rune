//! Root ZCode shell composition (Phase 1–3 + Wave 18 motion/popovers).
//!
//! `root_view` wraps the whole tree in the app's `KitTheme` and paints the desktop
//! frame (4 px `t.background` inset), the project sidebar (4 px sliver when
//! collapsed), the `t.background` conversation panel (header + timeline + composer,
//! the composer hidden while a permission card is active) and the optional Side
//! Pane column. Both pane dividers are 4 px draggable hot zones with a 2 px hover
//! highlight line; dragging updates the persisted sidebar / side-pane widths via
//! `El::on_drag` without animation lag, while opening/closing the Side Pane springs
//! its slot width via a `Live<f32>` binding. Floating popovers are pushed into the
//! kit root layer by `overlays` / `header` / `composer` / `preview`.

pub mod bots_dialog;
pub mod brand_icons;
pub mod composer;
pub mod header;
pub mod html_preview;
pub mod media_preview;
pub mod office_preview;
pub mod overlays;
pub mod pdf_preview;
pub mod preview;
pub mod qr;
pub mod settings;
pub mod share_dialog;
pub mod sidebar;
pub mod table_preview;
pub mod terminal;
pub mod timeline;
pub mod welcome_screen;
pub mod workflow;

use std::cell::Cell;

use rune::{
    Color, Cursor, Cx, Drag, DragOperation, DropDescription, DropFeedback, DropInfo, El, Live,
    Phase, Spring, SpringPair, Transition, Tx, col, el, row, text,
};
use rune_kit::KitCx;

use crate::i18n::Locale;
use crate::icons;
use crate::m3_state::MainView;
use crate::state::AppState;

const HANDLE_WIDTH: f32 = 4.0;
const COLLAPSED_SIDEBAR_WIDTH: f32 = 4.0;
const SIDEBAR_DRAG_MIN: f32 = 264.0;
const CARD_RADIUS: f32 = 10.0;
const SIDE_PANE_DRAG_MIN: f32 = 280.0;
const SIDE_PANE_DRAG_MAX: f32 = 900.0;
const SIDE_PANE_SPRING: f32 = 0.30;
const SIDEBAR_SPRING: f32 = 0.30;

thread_local! {
    static SIDEBAR_WIDTH: Live<f32> = Live::new(0.0);
    static SIDEBAR_TARGET: Cell<f32> = Cell::new(0.0);
    static SIDEBAR_WAS_OPEN: Cell<bool> = Cell::new(false);
    static SIDEBAR_WAS_SETTINGS: Cell<bool> = Cell::new(false);
    static SIDEBAR_INITIALIZED: Cell<bool> = Cell::new(false);
    static SIDE_PANE_WIDTH: Live<f32> = Live::new(0.0);
    static SIDE_PANE_TARGET: Cell<f32> = Cell::new(0.0);
    static SIDE_PANE_WAS_OPEN: Cell<bool> = Cell::new(false);
    static SIDE_PANE_INITIALIZED: Cell<bool> = Cell::new(false);
}

/// 4 px resize hot zone with a centred 2 px highlight line that lights up on
/// hover (and keyboard focus of the hover group).
fn resize_handle(
    key: &'static str,
    label: &'static str,
    width: f32,
    t: &crate::theme::ZCodeTokens,
) -> El {
    row()
        .key(key)
        .w(width)
        .h_full()
        .shrink_by(0.0)
        .items_center()
        .justify_center()
        .role("separator")
        .label(label.to_string())
        .cursor(Cursor::ResizeEw)
        .hit()
        .hover_group()
        .child(
            el().w(t.resize_handle_line_width)
                .h_full()
                .radius(t.resize_handle_line_width * 0.5)
                .fill(Color::TRANSPARENT)
                .group_fill(t.resize_handle),
        )
}

/// Translucent veil shown over the conversation while files are dragged in.
fn drop_veil(s: &AppState, t: &crate::theme::ZCodeTokens) -> El {
    let ty = t.typography();
    let label = match s.locale {
        Locale::EnUs => "Drop to attach",
        Locale::ZhCn => "松开以添加附件",
    };
    el().key("drop-veil")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .w_full()
        .h_full()
        .fill(t.background.alpha(0.72))
        .transition(Transition::opacity().springs(SpringPair::new(
            Spring::new(0.18, 0.0),
            Spring::new(0.14, 0.0),
        )))
        .inert()
        .a11y_hidden()
        .center()
        .child(
            row()
                .key("drop-veil-pill")
                .h(44.0)
                .px(18.0)
                .gap(8.0)
                .items_center()
                .radius(t.radius_full)
                .fill(t.popover)
                .border(1.0, t.popover_border)
                .shadow(4.0, 16.0, Color::BLACK.alpha(0.20))
                .child(icons::icon_el(&icons::HAND, 18.0, t.foreground))
                .child(text(label).font(ty.base_medium).color(t.foreground)),
        )
}

/// Build the complete ZCode desktop shell for `AppState`.
pub fn root_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    if s.settings.reduced_motion {
        cx.reduced_motion(true);
    }
    cx.with_kit(&s.kit_theme, |cx| {
        let k = cx.kit();
        let t = &s.tokens;
        if s.is_awaiting_auth_gate() {
            return rune_kit::root(
                col()
                    .key("auth-gate-splash")
                    .w_full()
                    .h_full()
                    .items_center()
                    .justify_center()
                    .fill(t.background)
                    .child(
                        col()
                            .key("auth-gate-splash-loader")
                            .items_center()
                            .justify_center()
                            .child(
                                rune_kit::Loader::new()
                                    .size(24.0)
                                    .color(t.foreground_subtle)
                                    .period(1.0)
                                    .essential(true)
                                    .build(&k),
                            ),
                    ),
                std::iter::empty::<El>(),
            );
        }
        if s.should_show_welcome_gate() {
            return rune_kit::root(welcome_screen::view(s, cx, t, &k), std::iter::empty::<El>());
        }
        let window_w = cx.window_width().max(320.0);
        let card_inset = if cfg!(target_os = "windows") {
            t.chrome_inset_win
        } else if cfg!(target_os = "macos") {
            t.chrome_inset_macos
        } else {
            t.chrome_inset_linux
        };
        let settings_page = s.settings_open;
        let sidebar_min = SIDEBAR_DRAG_MIN.max(t.sidebar_min_width);
        let sidebar_max = (window_w * 0.5).max(sidebar_min);
        let open_sidebar_w = s.settings.sidebar_width.clamp(sidebar_min, sidebar_max);
        let workspace_sidebar_open = s.settings.sidebar_open;
        let sidebar_visible = settings_page || workspace_sidebar_open;
        let sidebar_target = if sidebar_visible {
            open_sidebar_w
        } else {
            COLLAPSED_SIDEBAR_WIDTH
        };
        let sidebar_w = if workspace_sidebar_open {
            open_sidebar_w
        } else {
            COLLAPSED_SIDEBAR_WIDTH
        };

        // Smooth open/close width spring via Live<f32>, while width resizes (drag,
        // cancel restore, window budget changes) snap instantly so dragging never
        // lags the pointer. First view, reduced motion and full-page Settings
        // enter/leave also snap.
        let sidebar_first_view = !SIDEBAR_INITIALIZED.with(|initialized| initialized.replace(true));
        let sidebar_prev_target = SIDEBAR_TARGET.with(|c| c.get());
        let sidebar_prev_open = SIDEBAR_WAS_OPEN.with(|c| c.get());
        let sidebar_prev_settings = SIDEBAR_WAS_SETTINGS.with(|c| c.get());
        let sidebar_toggled = sidebar_prev_open != workspace_sidebar_open;
        let page_changed = sidebar_prev_settings != settings_page;
        if sidebar_first_view
            || sidebar_toggled
            || page_changed
            || (sidebar_prev_target - sidebar_target).abs() > f32::EPSILON
        {
            let animate_toggle =
                !sidebar_first_view && !page_changed && sidebar_toggled && !cx.is_reduced_motion();
            SIDEBAR_WIDTH.with(|live| {
                if animate_toggle {
                    live.set(sidebar_target);
                } else {
                    live.snap(sidebar_target);
                }
            });
            SIDEBAR_TARGET.with(|c| c.set(sidebar_target));
            SIDEBAR_WAS_OPEN.with(|c| c.set(workspace_sidebar_open));
            SIDEBAR_WAS_SETTINGS.with(|c| c.set(settings_page));
        }
        let sidebar_width_binding =
            SIDEBAR_WIDTH.with(|live| live.smooth(Spring::new(SIDEBAR_SPRING, 0.0)));

        // Sidebar ↔ main-panel divider: dragging right widens the sidebar, clamped
        // to 264 px..50% of the window; hidden while the sidebar is collapsed.
        let sidebar_handle =
            resize_handle("sidebar-center-handle", "Resize sidebar", HANDLE_WIDTH, t)
                .hidden(!sidebar_visible)
                .on_drag(
                    move |s: &mut AppState, d: &mut Drag, _tx: &mut Tx| match d.phase {
                        Phase::Down => {
                            d.data = s.settings.sidebar_width;
                        }
                        Phase::Move => {
                            let next = (d.data + d.dx).clamp(SIDEBAR_DRAG_MIN, sidebar_max);
                            let _ = s.set_sidebar_width(next);
                        }
                        Phase::Up => {
                            if d.cancelled() {
                                let _ = s.set_sidebar_width(d.data);
                            }
                            let _ = s.save_settings();
                        }
                    },
                );

        let left = if settings_page {
            settings::sidebar(s, t, &k)
        } else {
            sidebar::view(s, cx, t, &k)
        };
        let sidebar_region = row()
            .key("sidebar-region")
            .h_full()
            .min_w(0.0)
            .shrink_by(0.0)
            .w(sidebar_target)
            .live_width(sidebar_width_binding)
            .clip_soft(0.0)
            .child(left);

        let mut shell = row()
            .key("zcode-workspace-shell")
            .w_full()
            .h_full()
            .fill(t.sidebar)
            .gap(0.0)
            .child(sidebar_region)
            .child(sidebar_handle);

        if settings_page {
            let card = col()
                .key("settings-content-card")
                .w_full()
                .h_full()
                .min_w(0.0)
                .min_h(0.0)
                .radius(CARD_RADIUS)
                .fill(t.background)
                .border(1.0, t.border)
                .clip_rounded(CARD_RADIUS)
                .child(settings::content(s, cx, t, &k));
            let right = row()
                .key("settings-content-inset")
                .grow(1.0)
                .min_w(0.0)
                .min_h(0.0)
                .h_full()
                .padding(card_inset)
                .child(card);
            shell = shell.child(right);
            let mut layer = vec![overlays::view(s, cx, t, &k)];
            sidebar::push_overlays(s, cx, t, &k, &mut layer);
            return rune_kit::root(shell, layer);
        }

        if !matches!(s.main_view, MainView::Workspace) {
            let card = match s.main_view {
                MainView::Automations => col()
                    .key("automations-page-card")
                    .w_full()
                    .h_full()
                    .min_w(0.0)
                    .min_h(0.0)
                    .radius(CARD_RADIUS)
                    .fill(t.background)
                    .border(1.0, t.border)
                    .clip_rounded(CARD_RADIUS)
                    .child(settings::automations_page(s, cx, t, &k)),
                MainView::PluginStore => col()
                    .key("plugin-store-page-card")
                    .w_full()
                    .h_full()
                    .min_w(0.0)
                    .min_h(0.0)
                    .radius(CARD_RADIUS)
                    .fill(t.background)
                    .border(1.0, t.border)
                    .clip_rounded(CARD_RADIUS)
                    .child(settings::plugin_store_page(s, cx, t, &k)),
                MainView::Workspace => unreachable!(),
            };
            let right = row()
                .key("main-view-inset")
                .grow(1.0)
                .min_w(0.0)
                .min_h(0.0)
                .h_full()
                .padding(card_inset)
                .child(card);
            shell = shell.child(right);
            let mut layer = vec![overlays::view(s, cx, t, &k)];
            sidebar::push_overlays(s, cx, t, &k, &mut layer);
            return rune_kit::root(shell, layer);
        }

        // Workspace: conversation panel inside the rounded-10 right card; composer
        // hidden while a blocking interaction (permission request or AskUser) is
        // active. Files dropped anywhere on the panel attach to the composer.
        let mut center = col()
            .key("conversation-panel")
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .radius(CARD_RADIUS)
            .fill(t.background)
            .border(1.0, t.border)
            .clip_rounded(CARD_RADIUS)
            .child(header::view(s, cx, t, &k))
            .on_drop_files(|s: &mut AppState, files, tx: &mut Tx| {
                for path in files {
                    let _ = s.attach_path(path.as_path());
                }
                s.drop_hovering = false;
                tx.animated();
                tx.follow_edge();
            })
            .on_drop_hover(|s: &mut AppState, over: bool, tx: &mut Tx| {
                s.drop_hovering = over;
                tx.animated();
            })
            .drop_feedback(|_s: &AppState, info: &DropInfo<'_>| {
                let Some(op) = info.default_operation() else {
                    return DropFeedback::none();
                };
                let desc = match op {
                    DragOperation::Move => DropDescription::move_to("ZCode"),
                    DragOperation::Link => DropDescription::link_in("ZCode"),
                    _ => DropDescription::copy_to("ZCode"),
                };
                DropFeedback::from(op).description(desc)
            });
        let center_draft = timeline::is_draft_welcome(s) && !s.has_blocking_interaction();
        if center_draft {
            center = center.child(el().key("draft-top-spacer").grow(0.85).min_h(0.0));
        }
        center = center.child(timeline::view(s, cx, t, &k));
        if !s.has_blocking_interaction() {
            center = center.child(composer::view(s, cx, t, &k));
        }
        if center_draft {
            center = center.child(el().key("draft-bottom-spacer").grow(1.15).min_h(0.0));
        }
        if s.drop_hovering {
            center = center.child(drop_veil(s, t));
        }
        let side_open = s.settings.side_pane_open;
        let side_full = side_open && s.side_pane_full_view;
        let main_card = row()
            .key("workspace-main-inset")
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .h_full()
            .padding(card_inset)
            .hidden(side_full)
            .child(center);
        shell = shell.child(main_card);

        // Side Pane width budget (45% default of the actual window, min 240 px,
        // honouring a stored explicit width; conversation keeps >= 360 px when room).
        let state_default =
            (s.settings.window_width * t.side_pane_open_fraction).max(t.side_pane_min_width);
        let default_w = (window_w * t.side_pane_open_fraction)
            .max(t.side_pane_min_width)
            .min(window_w);
        let stored = s.settings.side_pane_width;
        let desired = if (stored - state_default).abs() < 1.0 {
            default_w
        } else {
            stored
        };
        let full_w =
            (window_w - card_inset * 2.0 - sidebar_w - HANDLE_WIDTH).max(t.side_pane_min_width);
        let max_side = window_w
            - card_inset * 3.0
            - sidebar_w
            - HANDLE_WIDTH
            - t.resize_handle_hot_width
            - t.conversation_column_min_width;
        let pane_w = if side_full {
            full_w
        } else {
            desired
                .max(t.side_pane_min_width)
                .min(max_side.max(t.side_pane_min_width))
        };

        // Conversation ↔ Side Pane divider: dragging left widens the pane. The
        // separator and right card inset stay inside the animated region so the
        // preview card itself gets exactly `pane_w` and aligns top/right/bottom
        // with `workspace-main-inset` (keeping Linux `header-window-controls` at identical (x, y)).
        let side_total = if side_full {
            pane_w + card_inset * 2.0
        } else if side_open {
            pane_w + t.resize_handle_hot_width + card_inset
        } else {
            0.0
        };

        // Smooth open/close width spring via Live<f32>, while width resizes (drag,
        // cancel restore, window/sidebar budget changes) snap instantly so dragging
        // never lags behind the pointer. The first view snaps (deterministic scenes).
        let first_view = !SIDE_PANE_INITIALIZED.with(|initialized| initialized.replace(true));
        let prev_target = SIDE_PANE_TARGET.with(|c| c.get());
        let prev_open = SIDE_PANE_WAS_OPEN.with(|c| c.get());
        let toggled = prev_open != side_open;
        if first_view || toggled || (prev_target - side_total).abs() > f32::EPSILON {
            // A toggle always wins over a simultaneous target change (e.g. window resize).
            let animate_toggle = !first_view && toggled && !cx.is_reduced_motion();
            SIDE_PANE_WIDTH.with(|live| {
                if animate_toggle {
                    live.set(side_total);
                } else {
                    live.snap(side_total);
                }
            });
            SIDE_PANE_TARGET.with(|c| c.set(side_total));
            SIDE_PANE_WAS_OPEN.with(|c| c.set(side_open));
        }
        let side_width_binding =
            SIDE_PANE_WIDTH.with(|live| live.smooth(Spring::new(SIDE_PANE_SPRING, 0.0)));

        let pane_start = pane_w;
        let separator = resize_handle(
            "side-pane-resize-handle",
            "Resize side pane",
            t.resize_handle_hot_width,
            t,
        )
        .hidden(!side_open || side_full)
        .on_drag(
            move |s: &mut AppState, d: &mut Drag, _tx: &mut Tx| match d.phase {
                Phase::Down => {
                    d.data = pane_start;
                }
                Phase::Move => {
                    let next = (d.data - d.dx).clamp(SIDE_PANE_DRAG_MIN, SIDE_PANE_DRAG_MAX);
                    let _ = s.set_side_pane_width(next);
                }
                Phase::Up => {
                    if d.cancelled() {
                        let _ = s.set_side_pane_width(d.data);
                    }
                    let _ = s.save_settings();
                }
            },
        );

        let side_region = row()
            .key("side-pane-region")
            .h_full()
            .min_w(0.0)
            .shrink_by(0.0)
            .w(side_total)
            .live_width(side_width_binding)
            .clip_soft(0.0)
            .child(separator)
            .child(
                row()
                    .key("side-pane-inset")
                    .h_full()
                    .min_w(0.0)
                    .shrink_by(0.0)
                    .pt(card_inset)
                    .pb(card_inset)
                    .pr(card_inset)
                    .pl(if side_full { card_inset } else { 0.0 })
                    .child(
                        col()
                            .key("side-pane-slot")
                            .w(pane_w)
                            .h_full()
                            .shrink_by(0.0)
                            .radius(CARD_RADIUS)
                            .fill(t.background)
                            .border(1.0, t.border)
                            .clip_rounded(CARD_RADIUS)
                            .child(preview::view(s, cx, t, &k, pane_w)),
                    ),
            );
        shell = shell.child(side_region);

        let mut layer = vec![overlays::view(s, cx, t, &k)];
        sidebar::push_overlays(s, cx, t, &k, &mut layer);
        header::push_overlays(s, cx, t, &k, &mut layer);
        composer::push_overlays(s, cx, t, &k, &mut layer);
        preview::push_overlays(s, cx, t, &k, &mut layer);
        rune_kit::root(shell, layer)
    })
}
