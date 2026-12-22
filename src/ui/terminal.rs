//! Interactive multi-tab ANSI PTY terminal panel for the Side Pane Terminal tab.
//!
//! Layout matches ZCode's terminal panel: a 36 px tab bar (tabs with icon/title/shell/
//! status + close, then new-terminal / clear / Ctrl+C actions), a dark monospace
//! terminal output area (Ghostty VT grid adapted from OpenCode Desktop, MIT, when
//! `has_ghostty_vt` is enabled; otherwise `AnsiLogView` bound to the tab's `AnsiLog`),
//! and a bottom command input row bound to `tab.input` (Enter submits `…\r`, Up/Down
//! cycle history, exited sessions show an exit-code badge and Restart). With no open
//! tabs the body shows an empty-state card with an "Open Terminal" button.

#[cfg(not(has_ghostty_vt))]
use rune::ScrollSpec;
use rune::{Align, Color, Cursor, Cx, El, Icon, Key, KeyEvent, Tx, col, el, row, text};
#[cfg(not(has_ghostty_vt))]
use rune_kit::{AnsiLogView, AnsiPalette, ScrollBar};
use rune_kit::{Kit, TextInput};

use crate::i18n::Locale;
use crate::icons;
use crate::protocol::TerminalCreateParams;
use crate::state::AppState;
use crate::terminal::TerminalTab;
use crate::theme::ZCodeTokens;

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

/// Workspace root for new terminals: active session cwd → git workspace → active project root.
fn workspace_cwd(s: &AppState) -> Option<String> {
    if let Some(session_id) = s.active_session_id.as_deref() {
        if let Some(ws) = s.session_workspace(session_id) {
            if !ws.trim().is_empty() {
                return Some(ws);
            }
        }
    }
    if let Some(ws) = s.git.workspace_path.as_deref() {
        if !ws.trim().is_empty() {
            return Some(ws.to_string());
        }
    }
    if let Some(project) = s.active_project() {
        if let Some(root) = project.primary_root.as_deref() {
            if !root.trim().is_empty() {
                return Some(root.to_string());
            }
        }
        if let Some(root) = project.roots.first() {
            if !root.root_path.trim().is_empty() {
                return Some(root.root_path.clone());
            }
        }
    }
    None
}

fn request_new_terminal(s: &mut AppState) {
    let cwd = workspace_cwd(s);
    let _ = s.request_terminal_create(TerminalCreateParams {
        cwd,
        cols: Some(80),
        rows: Some(24),
        title: None,
    });
}

#[cfg(has_ghostty_vt)]
/// Drain terminal-generated query replies so the PTY receives them with the next send.
fn flush_terminal_pending(s: &mut AppState, id: &str) {
    let pending = s
        .terminal
        .tab_mut(id)
        .map(|tab| tab.take_pending_writes())
        .unwrap_or_default();
    if !pending.is_empty() {
        let text = String::from_utf8_lossy(&pending).into_owned();
        let _ = s.terminal_send_raw(id, &text);
    }
}

/// Submit the active tab's input line to the PTY using a CR terminator (`...\r`).
fn submit_terminal_input(s: &mut AppState) {
    #[cfg(has_ghostty_vt)]
    if let Some(id) = s.terminal.active().map(|tab| tab.id.clone()) {
        flush_terminal_pending(s, &id);
    }
    let payload = {
        let Some(tab) = s.terminal.active_mut() else {
            return;
        };
        let data = match tab.submit_input() {
            Some(line) => format!("{line}\r"),
            // 空行按 Enter 仍向 PTY 发送裸 CR，保持真实终端语义。
            None if tab.input.text.is_empty() => "\r".to_string(),
            None => return,
        };
        (tab.id.clone(), data)
    };
    let _ = s.request_terminal_write(&payload.0, &payload.1);
}

fn restart_terminal(s: &mut AppState, old_id: String, cwd: Option<String>) {
    let _ = s.request_terminal_dispose(&old_id);
    s.terminal.remove(&old_id);
    let cwd = cwd
        .filter(|p| !p.trim().is_empty())
        .or_else(|| workspace_cwd(s));
    let _ = s.request_terminal_create(TerminalCreateParams {
        cwd,
        cols: Some(80),
        rows: Some(24),
        title: None,
    });
}

#[cfg(not(has_ghostty_vt))]
fn terminal_palette(t: &ZCodeTokens) -> AnsiPalette {
    AnsiPalette {
        colors: [
            t.terminal_black,
            t.terminal_red,
            t.terminal_green,
            t.terminal_yellow,
            t.terminal_blue,
            t.terminal_magenta,
            t.terminal_cyan,
            t.terminal_white,
            t.terminal_bright_black,
            t.terminal_bright_red,
            t.terminal_bright_green,
            t.terminal_bright_yellow,
            t.terminal_bright_blue,
            t.terminal_bright_magenta,
            t.terminal_bright_cyan,
            t.terminal_bright_white,
        ],
        default_fg: t.terminal_fg,
        default_bg: t.terminal_bg,
        dim_alpha: 0.62,
    }
}

/// 24×24 ghost icon button (rounded-md) used by the tab bar.
fn ghost_icon(
    key: impl Into<String>,
    glyph: &'static Icon,
    size: f32,
    label: String,
    t: &ZCodeTokens,
    k: &Kit,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key: String = key.into();
    let button = el()
        .key(key)
        .size(24.0, 24.0)
        .radius(6.0)
        .center()
        .fill(Color::TRANSPARENT)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .hover_group_pointer()
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .on_press(move |s: &mut AppState, tx: &mut Tx| on_press(s, tx))
        .child(
            rune::icon(glyph, size)
                .color(t.foreground_subtle)
                .group_color(t.foreground)
                .a11y_hidden(),
        );
    k.apply_interaction_motion(button)
}

/// Compact 24 px outlined chip button used for Ctrl+C and Clear.
fn chip_button(
    key: impl Into<String>,
    label: String,
    glyph: Option<&'static Icon>,
    enabled: bool,
    t: &ZCodeTokens,
    k: &Kit,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let ty = t.typography();
    let key: String = key.into();
    let mut button = row()
        .key(key)
        .h(24.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .justify_center()
        .radius(6.0)
        .fill(Color::TRANSPARENT)
        .border(0.5, t.border)
        .hover(if enabled { t.hover } else { Color::TRANSPARENT })
        .press(if enabled {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .focusable(enabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.clone())
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .on_press(move |s: &mut AppState| {
            if enabled {
                on_press(s);
            }
        });
    if !enabled {
        button = button.opacity(0.45);
    }
    if let Some(glyph) = glyph {
        button = button.child(icons::icon_el(glyph, 12.0, t.foreground_subtle));
    }
    button = button.child(text(label).font(ty.mono_sm).color(t.foreground_subtle));
    k.apply_interaction_motion(button)
}

/// 32 px brand-filled primary button used by the empty-state card.
fn primary_button(
    key: impl Into<String>,
    label: String,
    glyph: Option<&'static Icon>,
    t: &ZCodeTokens,
    k: &Kit,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let ty = t.typography();
    let key: String = key.into();
    let mut button = row()
        .key(key)
        .h(32.0)
        .px(12.0)
        .gap(6.0)
        .items_center()
        .justify_center()
        .radius(8.0)
        .fill(t.brand)
        .hover(t.background.alpha(0.16))
        .press(t.selected)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.clone())
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut AppState, tx: &mut Tx| on_press(s, tx));
    if let Some(glyph) = glyph {
        button = button.child(icons::icon_el(glyph, 14.0, t.primary_foreground));
    }
    button = button.child(text(label).font(ty.button).color(t.primary_foreground));
    k.apply_interaction_motion(button)
}

fn tab_chip(s: &AppState, t: &ZCodeTokens, k: &Kit, tab: &TerminalTab, active: bool) -> El {
    let ty = t.typography();
    let title_color = if active {
        t.foreground
    } else {
        t.foreground_subtle
    };
    let icon_color = if active {
        t.foreground
    } else {
        t.foreground_subtle
    };
    let shell = tab
        .shell
        .rsplit('/')
        .next()
        .unwrap_or(tab.shell.as_str())
        .trim();
    let tab_id = tab.id.clone();

    let mut select = row()
        .key(format!("terminal-tab-select-{}", tab.id))
        .h(28.0)
        .items_center()
        .gap(6.0)
        .pl(8.0)
        .pr(if tab.exited_code.is_some() { 2.0 } else { 4.0 })
        .min_w(0.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(format!("{} — {}", tab.title, tab.shell))
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.terminal.select(&tab_id);
        })
        .child(icons::icon_el(&icons::SQUARE_TERMINAL, 14.0, icon_color))
        .child(
            text(tab.title.clone())
                .font(ty.sm_medium)
                .color(title_color)
                .max_w(110.0)
                .truncate(),
        );
    if !shell.is_empty() {
        select = select.child(
            text(shell.to_string())
                .font(ty.xs)
                .color(t.foreground_subtle)
                .max_w(52.0)
                .truncate(),
        );
    }
    match tab.exited_code {
        Some(code) => {
            let (bg, fg) = if code == 0 {
                (t.success_surface, t.success_surface_foreground)
            } else {
                (t.destructive_surface, t.destructive_surface_foreground)
            };
            let badge_text = if is_zh(s) {
                format!("退出 {code}")
            } else {
                format!("exit {code}")
            };
            select = select.child(
                row()
                    .key(format!("terminal-tab-exit-{}", tab.id))
                    .h(16.0)
                    .px(5.0)
                    .items_center()
                    .radius(4.0)
                    .fill(bg)
                    .child(text(badge_text).font(ty.xs_2).color(fg)),
            );
        }
        None => {
            select = select.child(
                el().key(format!("terminal-tab-dot-{}", tab.id))
                    .size(6.0, 6.0)
                    .radius(3.0)
                    .fill(t.success),
            );
        }
    }

    let close_label = loc(s, "关闭终端", "Close terminal");
    let close_id = tab.id.clone();
    let close = el()
        .key(format!("terminal-tab-close-{}", tab.id))
        .size(24.0, 24.0)
        .center()
        .radius(6.0)
        .fill(Color::TRANSPARENT)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(close_label)
        .cursor(Cursor::Pointer)
        .hover_group_pointer()
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            let _ = s.request_terminal_dispose(&close_id);
            s.terminal.remove(&close_id);
        })
        .child(
            rune::icon(&icons::X, 14.0)
                .color(t.foreground_subtle)
                .group_color(t.foreground)
                .a11y_hidden(),
        );
    let close = k.apply_interaction_motion(close);

    row()
        .key(format!("terminal-tab-{}", tab.id))
        .h(28.0)
        .shrink_by(0.0)
        .items_center()
        .radius(8.0)
        .fill(if active {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(if active { Color::TRANSPARENT } else { t.hover })
        .child(k.apply_interaction_motion(select))
        .child(close)
}

fn tab_bar(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let active_id = s.terminal.active().map(|tab| tab.id.clone());
    let has_active = active_id.is_some();
    let mut tabs = row()
        .key("terminal-tabs")
        .items_center()
        .gap(4.0)
        .grow(1.0)
        .min_w(0.0)
        .clip_x();
    for tab in &s.terminal.tabs {
        let active = active_id.as_deref() == Some(tab.id.as_str());
        tabs = tabs.child(tab_chip(s, t, k, tab, active));
    }

    let new_label = loc(s, "新建终端", "New Terminal");
    let clear_label = loc(s, "清空", "Clear");
    let actions = row()
        .key("terminal-tabbar-actions")
        .items_center()
        .gap(4.0)
        .shrink_by(0.0)
        .child(chip_button(
            "terminal-ctrl-c",
            "Ctrl+C".to_string(),
            None,
            has_active,
            t,
            k,
            |s: &mut AppState| {
                if let Some(id) = s.terminal.active().map(|tab| tab.id.clone()) {
                    let _ = s.terminal_send_raw(&id, "\x03");
                }
            },
        ))
        .child(chip_button(
            "terminal-clear",
            clear_label.clone(),
            Some(&icons::TRASH_2),
            has_active,
            t,
            k,
            |s: &mut AppState| {
                if let Some(tab) = s.terminal.active_mut() {
                    tab.clear();
                }
            },
        ))
        .child(ghost_icon(
            "terminal-new-tab",
            &icons::PLUS,
            14.0,
            new_label,
            t,
            k,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                request_new_terminal(s);
            },
        ));

    row()
        .key("terminal-tabbar")
        .w_full()
        .h(36.0)
        .shrink_by(0.0)
        .items_center()
        .gap(6.0)
        .pl(8.0)
        .pr(6.0)
        .fill(t.header)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(tabs)
        .child(actions)
}

fn empty_card(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let title = loc(s, "终端", "Terminal");
    let detail = loc(
        s,
        "在当前工作区启动交互式终端，运行命令并查看实时输出。",
        "Start an interactive shell in the current workspace and view live output.",
    );
    let open_label = loc(s, "打开终端", "Open Terminal");
    col()
        .key("terminal-empty")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .justify_center()
        .padding(24.0)
        .child(
            col()
                .key("terminal-empty-card")
                .w_full()
                .max_w(340.0)
                .items_center()
                .gap(10.0)
                .padding(24.0)
                .radius(16.0)
                .fill(t.card)
                .border(0.5, t.card_border)
                .shadow(1.0, 4.0, Color::BLACK.alpha(0.08))
                .child(
                    el().key("terminal-empty-icon")
                        .size(44.0, 44.0)
                        .center()
                        .radius(12.0)
                        .fill(t.surface)
                        .child(icons::icon_el(
                            &icons::SQUARE_TERMINAL,
                            22.0,
                            t.foreground_subtle,
                        )),
                )
                .child(text(title).font(ty.base_medium).color(t.foreground))
                .child(
                    text(detail)
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .max_w(280.0)
                        .align(Align::Center)
                        .wrap(),
                )
                .child(row().pt(4.0).child(primary_button(
                    "terminal-open",
                    open_label,
                    Some(&icons::PLUS),
                    t,
                    k,
                    |s: &mut AppState, tx: &mut Tx| {
                        request_new_terminal(s);
                        // 修复原因：打开后空态按钮会卸载，若焦点残留则 Enter 会重复触发创建；
                        // 立即清焦，并在终端输入框挂载后把焦点交给它。
                        tx.blur();
                        tx.focus_when_shown("terminal-input", false);
                    },
                ))),
        )
}

fn terminal_input_row(s: &AppState, t: &ZCodeTokens, k: &Kit, tab: &TerminalTab) -> El {
    let ty = t.typography();
    let exited = tab.exited_code;
    let prompt = if exited.is_some() { ">" } else { "$" };
    let placeholder = loc(
        s,
        "输入命令，Enter 发送，↑/↓ 历史",
        "Type a command, Enter to send, ↑/↓ history",
    );
    let input = TextInput::new(&tab.input)
        .plain()
        .text_style(ty.mono)
        .height(28.0)
        .width(None)
        .label(loc(s, "终端命令输入", "Terminal command input"))
        .placeholder(placeholder)
        .on_edit_opt(|s: &mut AppState| s.terminal.active_mut().map(|tab| &mut tab.input))
        .on_submit(|s: &mut AppState, _tx: &mut Tx| submit_terminal_input(s))
        .on_key_preview(|s: &mut AppState, ev: &KeyEvent, _tx: &mut Tx| {
            if ev.mods.shift || ev.mods.cmd || ev.mods.alt || ev.mods.ctrl || ev.mods.logo {
                return false;
            }
            match ev.key {
                Key::Up => {
                    if let Some(tab) = s.terminal.active_mut() {
                        let _ = tab.history_previous();
                    }
                    true
                }
                Key::Down => {
                    if let Some(tab) = s.terminal.active_mut() {
                        let _ = tab.history_next();
                    }
                    true
                }
                _ => false,
            }
        })
        .build(k)
        .key("terminal-input");

    // TextInput width(None) fills its parent (w_full); wrap it in a grow/shrink
    // slot so it fills the row's remaining width after the prompt instead of
    // overflowing the row's right edge by the prompt + gap width.
    let input_slot = row()
        .key("terminal-input-slot")
        .grow(1.0)
        .min_w(0.0)
        .shrink()
        .radius(6.0)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .child(input);

    let mut input_row = row()
        .key("terminal-input-row")
        .w_full()
        .h(40.0)
        .shrink_by(0.0)
        .items_center()
        .gap(8.0)
        .px(12.0)
        .fill(t.terminal_bg)
        .border_sides([0.5, 0.0, 0.0, 0.0], t.border)
        .child(
            text(prompt.to_string())
                .key("terminal-prompt")
                .font(ty.mono)
                .color(if exited.is_some() {
                    t.foreground_subtle
                } else {
                    t.terminal_green
                }),
        )
        .child(input_slot);

    if let Some(code) = exited {
        let (bg, fg) = if code == 0 {
            (t.success_surface, t.success_surface_foreground)
        } else {
            (t.destructive_surface, t.destructive_surface_foreground)
        };
        let badge_label = if is_zh(s) {
            format!("退出 {code}")
        } else {
            format!("exit {code}")
        };
        let restart_label = loc(s, "重启", "Restart");
        let old_id = tab.id.clone();
        let cwd = if tab.cwd.trim().is_empty() {
            None
        } else {
            Some(tab.cwd.clone())
        };
        let restart = row()
            .key("terminal-restart")
            .h(24.0)
            .px(8.0)
            .gap(4.0)
            .items_center()
            .justify_center()
            .radius(6.0)
            .fill(t.secondary)
            .hover(t.hover)
            .press(t.selected)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(restart_label.clone())
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut AppState| restart_terminal(s, old_id.clone(), cwd.clone()))
            .child(icons::icon_el(&icons::ROTATE_CCW, 12.0, t.foreground))
            .child(text(restart_label).font(ty.sm_medium).color(t.foreground));
        let restart = k.apply_interaction_motion(restart);
        input_row = input_row
            .child(
                row()
                    .key("terminal-exit-badge")
                    .h(22.0)
                    .px(8.0)
                    .items_center()
                    .radius(11.0)
                    .fill(bg)
                    .child(text(badge_label).font(ty.sm_medium).color(fg)),
            )
            .child(restart);
    }
    input_row
}

#[cfg(not(has_ghostty_vt))]
fn terminal_body(s: &AppState, t: &ZCodeTokens, k: &Kit, tab: &TerminalTab, _scale: f32) -> El {
    let ty = t.typography();
    let log_view = AnsiLogView::new(&tab.log)
        .style(ty.mono)
        .palette(terminal_palette(t))
        .wrap_anywhere(true)
        .selectable(true)
        .selection_color(t.terminal_selection)
        .internal_scroll(false)
        .pad_x(12.0)
        .pad_y(8.0)
        .plain()
        .build(k);

    let output_content = if tab.log.is_empty() {
        let hint_title = format!("{} · {}", tab.shell, tab.cwd);
        let hint_body = loc(
            s,
            "输入命令后按 Enter 执行，↑/↓ 浏览历史。",
            "Type a command and press Enter; ↑/↓ browses history.",
        );
        col()
            .key("terminal-output-content")
            .w_full()
            .min_w(0.0)
            .padding(12.0)
            .gap(4.0)
            .child(
                text(hint_title)
                    .font(ty.mono_sm)
                    .color(t.terminal_fg.alpha(0.78))
                    .truncate(),
            )
            .child(
                text(hint_body)
                    .font(ty.mono_sm)
                    .color(t.terminal_fg.alpha(0.48))
                    .wrap(),
            )
            .child(log_view)
    } else {
        col()
            .key("terminal-output-content")
            .w_full()
            .min_w(0.0)
            .child(log_view)
    };

    let output = col()
        .key(format!("terminal-output-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .clip_soft(0.0)
        .fill(t.terminal_bg)
        .scroll(ScrollSpec::stick_bottom())
        .child(output_content)
        .scroll_bar(k);

    let input_row = terminal_input_row(s, t, k, tab);

    col()
        .key("terminal-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(output)
        .child(input_row)
}

#[cfg(has_ghostty_vt)]
const G_CELL_H: f32 = 18.0;
#[cfg(has_ghostty_vt)]
const G_PAD: f32 = 10.0;

/// Measure the mono face's advance the way ghostty-web does: round the cell to a whole device
/// pixel and add tracking so shaped runs land exactly on that cell width.
#[cfg(has_ghostty_vt)]
fn terminal_cell_metrics(style: rune::TextStyle, scale: f32) -> (f32, f32) {
    use std::cell::RefCell;
    use std::collections::HashMap;
    type MetricCache = HashMap<(u32, u32, u64, u64), (f32, f32)>;
    thread_local! {
        static CACHE: RefCell<MetricCache> = RefCell::new(HashMap::new());
    }
    let scale = if scale > 0.0 && scale.is_finite() {
        scale
    } else {
        1.0
    };
    let family = match style.family {
        rune::Family::Named(list) => ((list.as_ptr() as u64) << 2) | 1,
        rune::Family::Sans => 2,
        rune::Family::Mono => 3,
        rune::Family::SystemMono => 4,
    };
    let key = (
        style.size.to_bits(),
        scale.to_bits(),
        rune::text::font_epoch(),
        family,
    );
    if let Some(metrics) = CACHE.with(|cache| cache.borrow().get(&key).copied()) {
        return metrics;
    }
    let mut advance = rune::text::advance("MMMMMMMMMM", style.tracking(0.0)) / 10.0;
    if !(advance > 1.0) {
        advance = (style.size * 0.6).max(6.0);
    }
    let cell_w = (advance * scale).round().max(1.0) / scale;
    let metrics = (cell_w, advance);
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= 64 {
            cache.clear();
        }
        cache.insert(key, metrics);
    });
    metrics
}

#[cfg(has_ghostty_vt)]
fn ghostty_fg(cell: &crate::vt::RenderedCell) -> rune::Color {
    let c = cell.fg.to_rune();
    if cell.flags.contains(crate::vt::CellFlags::FAINT) {
        c.alpha(0.55)
    } else {
        c
    }
}

#[cfg(has_ghostty_vt)]
fn ghostty_grid_safe(single: Option<char>) -> bool {
    let Some(ch) = single else {
        return false;
    };
    ch.is_ascii_graphic() || ch == ' ' || ('\u{00A0}'..='\u{024F}').contains(&ch)
}

#[cfg(has_ghostty_vt)]
fn ghostty_grid_row(
    row_data: &crate::vt::TerminalRow,
    base_style: rune::TextStyle,
    t: &ZCodeTokens,
    cell_w: f32,
    cell_h: f32,
    scale: f32,
    default_fg: rune::Color,
) -> rune::GridRow {
    use crate::vt::{CellFlags, UnderlineKind};
    use rune::{LineCap, Shape, Span, TextStyle};
    let text_end = row_data
        .cells
        .iter()
        .rposition(|cell| {
            !cell.flags.contains(CellFlags::WIDE_SPACER_TAIL)
                && !cell.flags.contains(CellFlags::INVISIBLE)
                && cell.width == 1
                && cell
                    .grapheme
                    .single_char()
                    .is_some_and(|ch| ch != ' ' && ghostty_grid_safe(Some(ch)))
        })
        .map_or(0, |i| i + 1);
    let mut shape = Shape::new();
    let mut line_text = String::with_capacity(text_end);
    let mut line_spans: Vec<Span> = Vec::new();
    let mut pinned: Vec<(u16, u16, String, TextStyle, rune::Color)> = Vec::new();
    for (idx, cell) in row_data.cells.iter().enumerate() {
        let col_idx = idx as u16;
        if cell.flags.contains(CellFlags::WIDE_SPACER_TAIL)
            || cell.flags.contains(CellFlags::INVISIBLE)
        {
            if idx < text_end {
                line_text.push(' ');
            }
            continue;
        }
        let fg = ghostty_fg(cell);
        if cell.flags.contains(CellFlags::STRIKETHROUGH) {
            let x0 = f32::from(col_idx) * cell_w;
            let x1 = x0 + f32::from(cell.width.max(1)) * cell_w;
            let ym = (cell_h * 0.52).round();
            shape = shape.line([x0, ym], [x1, ym], 1.0, LineCap::Butt, fg);
        }
        if !matches!(cell.underline, UnderlineKind::None | UnderlineKind::Single) {
            let ul_c = cell.underline_color.map_or(fg, |c| c.to_rune());
            shape = crate::vt::draw_special_underline(
                shape,
                cell.underline,
                f32::from(col_idx) * cell_w,
                f32::from(cell.width.max(1)) * cell_w,
                cell_h,
                ul_c,
            );
        }
        let single = cell.grapheme.single_char();
        if let Some(ch) = single
            && crate::vt::draw_cell_art(
                &mut shape,
                ch,
                f32::from(col_idx) * cell_w,
                cell_w,
                cell_h,
                scale,
                fg,
            )
        {
            if idx < text_end {
                line_text.push(' ');
            }
            continue;
        }
        if cell.width != 1 || !ghostty_grid_safe(single) {
            if idx < text_end {
                line_text.push(' ');
            }
            if !cell.grapheme.is_empty() && single != Some(' ') {
                if cell.underline == UnderlineKind::Single {
                    let ul_c = cell.underline_color.map_or(fg, |c| c.to_rune());
                    let x0 = f32::from(col_idx) * cell_w;
                    let x1 = x0 + f32::from(cell.width.max(1)) * cell_w;
                    let uy = (cell_h - 2.0).max(1.0);
                    shape = shape.line([x0, uy], [x1, uy], 1.0, LineCap::Butt, ul_c);
                }
                let mut cell_style = base_style;
                if cell.flags.contains(CellFlags::BOLD) {
                    cell_style.weight = 700.0;
                }
                if cell.flags.contains(CellFlags::ITALIC) {
                    cell_style.italic = true;
                }
                pinned.push((
                    col_idx,
                    u16::from(cell.width.max(1)),
                    row_data.cell_string(cell),
                    cell_style,
                    fg,
                ));
            }
            continue;
        }
        if idx >= text_end {
            continue;
        }
        let byte_start = line_text.len();
        if let Some(ch) = single {
            line_text.push(ch);
        } else {
            line_text.push(' ');
        }
        let byte_end = line_text.len();
        let weight = cell.flags.contains(CellFlags::BOLD).then_some(700.0);
        let italic = cell.flags.contains(CellFlags::ITALIC);
        let underline = (cell.underline == UnderlineKind::Single)
            .then(|| cell.underline_color.map_or(fg, |c| c.to_rune()));
        if let Some(last) = line_spans.last_mut()
            && last.end as usize == byte_start
            && last.color == Some(fg)
            && last.weight == weight
            && last.italic == italic
            && last.underline == underline
        {
            last.end = byte_end as u32;
        } else {
            let mut sp = Span::new(byte_start, byte_end).color(fg);
            sp.weight = weight;
            sp.italic = italic;
            sp.underline = underline;
            line_spans.push(sp);
        }
    }
    let mut row = rune::GridRow::new(line_text, line_spans, base_style)
        .wraps(row_data.wrapped)
        .color(default_fg);
    for span in &*row_data.bg_spans {
        if let Some(bg) = span.color {
            row = row.fill(span.start_col, span.end_col, bg.to_rune());
        }
        if span.selected {
            row = row.fill(span.start_col, span.end_col, t.terminal_selection);
        }
    }
    for (col, width, text, style, fg) in pinned {
        row = row.cell(col, width, text, style, fg);
    }
    row.shape(shape)
}

#[cfg(has_ghostty_vt)]
fn terminal_handle_layout(
    s: &mut AppState,
    id: &str,
    rect: [f32; 4],
    cell_w: f32,
    cell_h: f32,
    cell_w_px: u32,
    cell_h_px: u32,
) {
    flush_terminal_pending(s, id);
    let w = (rect[2] - G_PAD * 2.0).max(cell_w * 10.0);
    let h = (rect[3] - G_PAD * 2.0).max(cell_h * 2.0);
    let cols = ((w / cell_w).floor() as i64).clamp(10, 400) as u32;
    let rows = ((h / cell_h).floor() as i64).clamp(2, 200) as u32;
    if s.terminal.resize_grid(id, cols, rows, cell_w_px, cell_h_px) {
        let _ = s.request_terminal_resize(id, cols, rows);
    }
}

#[cfg(has_ghostty_vt)]
fn terminal_handle_key(s: &mut AppState, id: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let platform = tx.key_platform();
    let (pending, encoded) = {
        let Some(tab) = s.terminal.tab_mut(id) else {
            return false;
        };
        let pending = tab.take_pending_writes();
        let encoded = tab.encode_key_event(ev, platform);
        (pending, encoded)
    };
    match encoded {
        Some(bytes) if bytes.is_empty() => {
            // Undefined Ghostty chords (Ctrl+`, Ctrl+, …) encode to nothing: do not swallow them,
            // let the app-level shortcut handler see the key. Flush pending VT replies first.
            if !pending.is_empty() {
                let text = String::from_utf8_lossy(&pending).into_owned();
                let _ = s.terminal_send_raw(id, &text);
                tx.instant();
            }
            false
        }
        Some(bytes) => {
            let mut out = pending;
            out.extend_from_slice(&bytes);
            if !out.is_empty() {
                let text = String::from_utf8_lossy(&out).into_owned();
                let _ = s.terminal_send_raw(id, &text);
            }
            if let Some(tab) = s.terminal.tab_mut(id) {
                tab.scroll_terminal(crate::vt::ScrollOp::Bottom);
            }
            tx.instant();
            true
        }
        None => {
            if !pending.is_empty() {
                let text = String::from_utf8_lossy(&pending).into_owned();
                let _ = s.terminal_send_raw(id, &text);
                tx.instant();
            }
            false
        }
    }
}

#[cfg(has_ghostty_vt)]
fn terminal_handle_wheel(s: &mut AppState, id: &str, ev: rune::WheelEvent, tx: &mut Tx) -> bool {
    if ev.dy == 0.0 {
        return false;
    }
    let Some(snap) = s.terminal.tab(id).and_then(|tab| tab.terminal_snapshot()) else {
        return false;
    };
    let alt_screen = snap.alt_screen;
    drop(snap);
    let step = if ev.precise { G_CELL_H } else { G_CELL_H * 0.5 };
    let Some(lines) = s
        .terminal
        .tab_mut(id)
        .map(|tab| tab.wheel_scroll_lines(ev.dy, step, !ev.precise))
    else {
        return false;
    };
    if lines == 0 {
        tx.instant();
        return true;
    }
    if alt_screen {
        // Alternate screen has no scrollback: xterm alternate-scroll sends arrow keys.
        flush_terminal_pending(s, id);
        let key = if lines > 0 {
            crate::vt::GhosttyKey::ArrowUp
        } else {
            crate::vt::GhosttyKey::ArrowDown
        };
        let n = lines.unsigned_abs().min(50);
        let mut bytes = Vec::new();
        if let Some(tab) = s.terminal.tab_mut(id) {
            for _ in 0..n {
                bytes.extend_from_slice(&tab.encode_named_key(key));
            }
        }
        if !bytes.is_empty() {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let _ = s.terminal_send_raw(id, &text);
        }
    } else if let Some(tab) = s.terminal.tab_mut(id) {
        // Natural scrolling: positive dy shows older lines.
        tab.scroll_terminal(crate::vt::ScrollOp::Delta(-lines));
    }
    tx.instant();
    true
}

#[cfg(has_ghostty_vt)]
fn terminal_body(s: &AppState, t: &ZCodeTokens, k: &Kit, tab: &TerminalTab, scale: f32) -> El {
    let ty = t.typography();
    let input_row = terminal_input_row(s, t, k, tab);
    let Some(snap) = tab.terminal_snapshot() else {
        return col()
            .key("terminal-body")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(
                col()
                    .key(format!("terminal-output-{}", tab.id))
                    .w_full()
                    .grow(1.0)
                    .padding(12.0)
                    .fill(t.terminal_bg)
                    .child(
                        text(loc(s, "终端模拟器不可用", "Terminal emulator unavailable"))
                            .font(ty.mono_sm)
                            .color(t.terminal_fg),
                    ),
            )
            .child(input_row);
    };
    let raw_style = ty.mono;
    let (cell_w, advance) = terminal_cell_metrics(raw_style, scale);
    let cell_h = G_CELL_H;
    let cell_w_px = (cell_w * scale).round().max(1.0) as u32;
    let cell_h_px = (cell_h * scale).round().max(1.0) as u32;
    let base_style = raw_style.tracking(cell_w - advance);
    let grid_bg = snap.bg.to_rune();
    let grid_fg = snap.fg.to_rune();
    let mut rows = Vec::with_capacity(snap.rows.max(1) as usize);
    for row in snap.screen_rows.iter() {
        rows.push(std::rc::Rc::new(ghostty_grid_row(
            row, base_style, t, cell_w, cell_h, scale, grid_fg,
        )));
    }
    let target_rows = snap.rows.max(1) as usize;
    let blank =
        std::rc::Rc::new(rune::GridRow::new(String::new(), Vec::new(), base_style).color(grid_fg));
    while rows.len() < target_rows {
        rows.push(std::rc::Rc::clone(&blank));
    }
    let grid_key = format!("terminal-grid-{}", tab.id);
    let id_for_key = tab.id.clone();
    let id_for_wheel = tab.id.clone();
    let focus_key = grid_key.clone();
    let mut grid = rune::grid(snap.cols.max(1), cell_w, cell_h, rows)
        .key(grid_key)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .cursor(Cursor::Text)
        .label(loc(s, "终端输入", "Terminal input"))
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            tx.focus(focus_key.clone(), false);
        })
        .on_key(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            terminal_handle_key(s, &id_for_key, ev, tx)
        })
        .on_wheel(move |s: &mut AppState, ev: rune::WheelEvent, tx: &mut Tx| {
            terminal_handle_wheel(s, &id_for_wheel, ev, tx)
        });
    if snap.cursor.visible && snap.cursor.in_viewport {
        grid = grid
            .grid_caret(snap.cursor.col, snap.cursor.row)
            .grid_caret_color(snap.cursor_color.to_rune());
    }
    let id_for_layout = tab.id.clone();
    let output = col()
        .key(format!("terminal-output-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .clip_soft(0.0)
        .fill(grid_bg)
        .on_layout(move |s: &mut AppState, rect: [f32; 4]| {
            terminal_handle_layout(
                s,
                &id_for_layout,
                rect,
                cell_w,
                cell_h,
                cell_w_px,
                cell_h_px,
            );
        })
        .child(
            col()
                .key("terminal-output-content")
                .w_full()
                .min_w(0.0)
                .padding(G_PAD)
                .child(grid),
        );
    col()
        .key("terminal-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(output)
        .child(input_row)
}

/// Build the terminal panel for the Side Pane Terminal tab.
pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: &ZCodeTokens, k: &Kit) -> El {
    #[cfg(has_ghostty_vt)]
    {
        let dark = t.mode.is_dark();
        for tab in &s.terminal.tabs {
            tab.sync_terminal_theme(dark);
        }
    }
    let scale = cx.env().scale;
    let bar = tab_bar(s, t, k);
    let body = match s.terminal.active() {
        Some(tab) => terminal_body(s, t, k, tab, scale),
        None => empty_card(s, t, k),
    };
    col()
        .key("terminal-panel")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .child(bar)
        .child(body)
}
