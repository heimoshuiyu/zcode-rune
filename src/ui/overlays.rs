//! Floating error banner, Settings dialog, Command palette and Add-project modal.
//!
//! Phase 1–3 overlays for ZCode Rune:
//! - dismissible floating error banner (fatal > last_error > connection error)
//! - Settings: theme / locale / UI font size (persisted via save_settings),
//!   reduced motion / show thinking, Demo replay controls, Browser Use Chrome
//!   extension bridge, Account / OAuth (system browser + deep-link callback),
//!   and bridge connection diagnostics (PID / RSS / stderr tail)
//! - Command palette: searchable via command_palette_query with quick actions
//!   including terminal, diff, Chrome bridge and Workflow demo
//! - Add-project modal bound to add_project_path

use rune::{
    Color, Cursor, Cx, Edge, El, Icon, Key, KeyEvent, ScrollFade, ScrollSpec, Spring, SpringPair,
    Transition, Tx, col, el, row, text,
};
use rune_kit::{Kit, ScrollBar, TextInput};

use crate::i18n::Locale;
use crate::icons;
use crate::m3_state::{EcosystemModal, MainView, SettingsSection};
use crate::protocol::SessionsCreateParams;
use crate::state::{AppState, CommandCenterTab, PreviewTab, SideTabKind};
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

fn workspace_path(s: &AppState) -> Option<String> {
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
    s.active_project()
        .and_then(|project| project.primary_root.clone())
        .filter(|root| !root.trim().is_empty())
}

fn close_palette(s: &mut AppState) {
    s.clear_command_palette_query();
    s.command_palette_open = false;
}

fn close_add_project(s: &mut AppState) {
    s.add_project_open = false;
    s.clear_add_project_path();
    s.clear_pending_file_dialog();
}

fn confirm_add_project(s: &mut AppState) {
    let path = s.add_project_path_text().trim().to_string();
    if path.is_empty() {
        return;
    }
    let _ = s.request_project_open(&path, None);
    s.add_project_open = false;
    s.clear_add_project_path();
    s.clear_pending_file_dialog();
}

/// 28x28 ghost icon button (rounded-lg, 16 px glyph, hover / press washes).
fn ghost_icon(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: String,
    t: &ZCodeTokens,
    k: &Kit,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key: String = key.into();
    let button = el()
        .key(key)
        .size(28.0, 28.0)
        .radius(8.0)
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
            rune::icon(glyph, 16.0)
                .color(t.foreground_subtle)
                .group_color(t.foreground)
                .a11y_hidden(),
        );
    k.apply_interaction_motion(button)
}

/// 32px pill button (primary brand fill / secondary neutral fill).
fn pill_button(
    key: impl Into<String>,
    label: String,
    glyph: Option<&'static Icon>,
    primary: bool,
    enabled: bool,
    t: &ZCodeTokens,
    k: &Kit,
    on_press: impl Fn(&mut AppState) + 'static,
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
        .fill(if primary { t.brand } else { t.secondary })
        .hover(if primary {
            t.background.alpha(0.16)
        } else {
            t.hover
        })
        .press(t.selected)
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
        button = button.child(icons::icon_el(
            glyph,
            14.0,
            if primary {
                t.primary_foreground
            } else {
                t.foreground
            },
        ));
    }
    button = button.child(text(label).font(ty.button).color(if primary {
        t.primary_foreground
    } else {
        t.foreground
    }));
    k.apply_interaction_motion(button)
}

fn active_error(s: &AppState) -> Option<(String, String)> {
    if let Some(err) = &s.connection.fatal_error {
        if !err.message.trim().is_empty() || !err.code.trim().is_empty() {
            return Some((err.code.clone(), err.message.clone()));
        }
    }
    if let Some(err) = &s.last_error {
        if !err.message.trim().is_empty() || !err.code.trim().is_empty() {
            return Some((err.code.clone(), err.message.clone()));
        }
    }
    if let Some(err) = &s.connection.last_error {
        if !err.message.trim().is_empty() || !err.code.trim().is_empty() {
            return Some((err.code.clone(), err.message.clone()));
        }
    }
    None
}

fn error_banner(s: &AppState, t: &ZCodeTokens, k: &Kit, code: &str, message: &str) -> El {
    let ty = t.typography();
    let display = if code.trim().is_empty() {
        message.to_string()
    } else if message.trim().is_empty() {
        code.to_string()
    } else {
        format!("{}: {}", code, message)
    };
    row()
        .key("zcode-error-banner")
        .w_full()
        .max_w(760.0)
        .min_h(40.0)
        .py(8.0)
        .pl(12.0)
        .pr(8.0)
        .gap(8.0)
        .items_center()
        .radius(12.0)
        .fill(t.popover)
        .border(0.5, t.border)
        .shadow(4.0, 16.0, Color::BLACK.alpha(0.22))
        .transition(
            Transition::move_edge(Edge::Top)
                .combined(Transition::opacity())
                .springs(SpringPair::new(
                    Spring::new(0.28, 0.0),
                    Spring::new(0.16, 0.0),
                )),
        )
        .role("alert")
        .child(icons::icon_el(&icons::TRIANGLE_ALERT, 16.0, t.destructive))
        .child(
            text(display)
                .font(ty.base_medium)
                .color(t.foreground)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(ghost_icon(
            "error-banner-close",
            &icons::X,
            s.tr("common.close"),
            t,
            k,
            |s: &mut AppState, _tx: &mut Tx| {
                s.connection.fatal_error = None;
                s.connection.last_error = None;
                s.last_error = None;
            },
        ))
}

fn modal_layer(key: &'static str, panel: El, dismiss: fn(&mut AppState), k: &Kit) -> El {
    modal_layer_tx(
        key,
        panel,
        move |s: &mut AppState, _tx: &mut Tx| dismiss(s),
        k,
    )
}

fn modal_layer_tx(
    key: &'static str,
    panel: El,
    dismiss: impl Fn(&mut AppState, &mut Tx) + Copy + 'static,
    _k: &Kit,
) -> El {
    // Overlay/modal mounts intentionally have no fade or scale transition so
    // opening/closing and session switches never flash an unintended animation.
    let scrim = el()
        .key(format!("{key}-scrim"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(Color::BLACK.alpha(0.50))
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| dismiss(s, tx));
    let card = panel.transition(Transition::none());
    let host = col()
        .key(format!("{key}-host"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .padding(16.0)
        .child(card);
    el().key(key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(scrim)
        .child(host)
}

fn add_project_modal(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let title = s.tr("workspaceSidebar.addProject");
    let description = loc(
        s,
        "输入本地项目目录的绝对路径，然后确认打开。",
        "Enter the absolute path of a local project folder and confirm.",
    );
    let input = row()
        .key("add-project-input")
        .w_full()
        .h(36.0)
        .items_center()
        .px(10.0)
        .radius(8.0)
        .border(1.0, t.input_border)
        .fill(t.input)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .child(
            TextInput::new(&s.add_project_path)
                .plain()
                .width(None)
                .autofocus()
                .placeholder(loc(s, "例如 /path/to/project", "e.g. /path/to/project"))
                .text_style(ty.base)
                .on_edit(|s: &mut AppState| &mut s.add_project_path)
                .on_submit(|s: &mut AppState, _tx: &mut Tx| confirm_add_project(s))
                .build(k),
        );
    let can_confirm = !s.add_project_path_text().trim().is_empty();
    let actions = row()
        .w_full()
        .justify_end()
        .gap(8.0)
        .items_center()
        .child(pill_button(
            "add-project-cancel",
            s.tr("common.cancel"),
            None,
            false,
            true,
            t,
            k,
            |s: &mut AppState| close_add_project(s),
        ))
        .child(pill_button(
            "add-project-confirm",
            s.tr("common.confirm"),
            None,
            true,
            can_confirm,
            t,
            k,
            |s: &mut AppState| confirm_add_project(s),
        ));
    col()
        .key("add-project-modal")
        .w(480.0)
        .max_w_frac(0.92)
        .radius(16.0)
        .fill(t.popover)
        .border(1.0, t.popover_border)
        .shadow(8.0, 28.0, Color::BLACK.alpha(0.30))
        .clip_rounded(16.0)
        .role("dialog")
        .label(title.clone())
        .focus_return("composer-input")
        .modal(true, |s: &mut AppState| close_add_project(s))
        .child(
            row()
                .w_full()
                .px(20.0)
                .pt(16.0)
                .pb(12.0)
                .gap(12.0)
                .items_center()
                .justify_between()
                .child(text(title).font(ty.xl).color(t.foreground))
                .child(ghost_icon(
                    "add-project-close",
                    &icons::X,
                    s.tr("common.close"),
                    t,
                    k,
                    |s: &mut AppState, _tx: &mut Tx| close_add_project(s),
                )),
        )
        .child(
            col()
                .w_full()
                .px(20.0)
                .pb(14.0)
                .gap(10.0)
                .child(
                    text(description)
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .wrap(),
                )
                .child(input),
        )
        .child(row().w_full().px(20.0).pb(16.0).child(actions))
}

struct PaletteAction {
    id: &'static str,
    label: String,
    shortcut: &'static str,
    glyph: &'static Icon,
    haystack: String,
    run: Box<dyn Fn(&mut AppState, &mut Tx)>,
}

fn mk_action(
    id: &'static str,
    label: String,
    shortcut: &'static str,
    keywords: &'static str,
    glyph: &'static Icon,
    run: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> PaletteAction {
    let haystack = format!("{} {} {} {}", label, shortcut, keywords, id).to_lowercase();
    PaletteAction {
        id,
        label,
        shortcut,
        glyph,
        haystack,
        run: Box::new(run),
    }
}

fn quick_actions(s: &AppState) -> Vec<PaletteAction> {
    let zh = is_zh(s);
    let dark = s.theme_mode.is_dark();
    let mut actions = Vec::new();

    if dark {
        actions.push(mk_action(
            "theme",
            s.tr("quickPick.command.switchThemeToLight"),
            "",
            "theme light appearance 主题 浅色",
            &icons::SUN,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.toggle_theme();
            },
        ));
    } else {
        actions.push(mk_action(
            "theme",
            s.tr("quickPick.command.switchThemeToDark"),
            "",
            "theme dark appearance 主题 深色",
            &icons::MOON,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.toggle_theme();
            },
        ));
    }

    let locale_label = if zh {
        "切换语言：English".to_string()
    } else {
        "Switch language: 中文简体".to_string()
    };
    actions.push(mk_action(
        "locale",
        locale_label,
        "",
        "language locale 语言 切换",
        &icons::LANGUAGES,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.toggle_locale();
            let _ = s.save_settings();
        },
    ));

    actions.push(mk_action(
        "new-task",
        s.tr("workspaceSidebar.newConversation"),
        "Ctrl+N",
        "new task session 新建任务",
        &icons::PLUS,
        |s: &mut AppState, tx: &mut Tx| {
            // 从 Automations/PluginStore/Settings 发起新建任务时立即回到工作区，避免主区仍停在旧视图。
            s.exit_secondary_view_to_workspace();
            tx.settle();
            tx.focus_when_shown("composer-input", false);
            let project_id = s.active_project_id.clone().or_else(|| {
                s.active_session()
                    .and_then(|session| session.project_id.clone())
            });
            let params = SessionsCreateParams {
                project_id,
                workspace_path: None,
                model_selection: None,
                first_message: None,
                mode: Some(s.settings.mode.clone()),
                plan_enabled: Some(s.settings.plan_enabled),
                session_id: None,
            };
            let sent = matches!(s.request_session_create(params), Ok(Some(_)));
            if !sent {
                s.clear_active_session();
            }
            s.clear_composer();
            s.cancel_rename_session();
        },
    ));

    actions.push(mk_action(
        "open-workspace",
        s.tr("titleBar.menu.file.openWorkspace"),
        "Ctrl+O",
        "open workspace folder project 打开工作区 项目",
        &icons::FOLDER_OPEN,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.add_project_open = true;
        },
    ));

    let sidebar_label = if zh {
        "切换侧边栏".to_string()
    } else {
        "Toggle sidebar".to_string()
    };
    let sidebar_glyph = if s.settings.sidebar_open {
        &icons::PANEL_LEFT_COLLAPSED
    } else {
        &icons::PANEL_LEFT_EXPANDED
    };
    actions.push(mk_action(
        "toggle-sidebar",
        sidebar_label,
        "Ctrl+B",
        "sidebar panel 侧边栏",
        sidebar_glyph,
        |s: &mut AppState, _tx: &mut Tx| {
            s.toggle_sidebar();
        },
    ));

    let pane_label = if s.settings.side_pane_open {
        s.tr("sidePane.collapse")
    } else {
        s.tr("sidePane.expand")
    };
    let pane_glyph = if s.settings.side_pane_open {
        &icons::PANEL_RIGHT_COLLAPSED
    } else {
        &icons::PANEL_RIGHT_EXPANDED
    };
    actions.push(mk_action(
        "toggle-side-pane",
        pane_label,
        "Ctrl+\\",
        "side pane preview panel 侧边面板 预览",
        pane_glyph,
        |s: &mut AppState, _tx: &mut Tx| {
            let open = s.toggle_side_pane();
            if open {
                s.preview.open = true;
            } else {
                s.preview.close();
            }
        },
    ));

    actions.push(mk_action(
        "settings",
        s.tr("settings.title"),
        "Ctrl+,",
        "settings preferences 设置",
        &icons::SETTINGS,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.open_settings_section(SettingsSection::General);
        },
    ));

    actions.push(mk_action(
        "automations",
        loc(s, "自动化", "Automations"),
        "",
        "automations workflows schedule off-peak 自动化 工作流 计划任务 定时",
        &icons::CLOCK,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.open_main_view(MainView::Automations);
        },
    ));

    actions.push(mk_action(
        "plugin-store",
        loc(s, "插件市场", "Plugin Marketplace"),
        "",
        "plugin store marketplace catalog install 插件市场 插件商店 插件 市场 安装",
        &icons::BLOCKS,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.open_main_view(MainView::PluginStore);
        },
    ));

    actions.push(mk_action(
        "web-remote-control",
        loc(s, "移动端远程控制", "Mobile remote control"),
        "",
        "web remote control mobile qr phone pair 远程 手机 扫码 配对",
        &icons::MONITOR,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.open_ecosystem_modal(EcosystemModal::WebRemoteControl);
        },
    ));

    actions.push(mk_action(
        "bots",
        loc(s, "机器人管理", "Manage bots"),
        "",
        "bots bot messaging feishu telegram wecom webhook remote control 机器人 飞书 消息 远程控制",
        &icons::BOT,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.open_ecosystem_modal(EcosystemModal::WebRemoteControl);
        },
    ));

    actions.push(mk_action(
        "share-session",
        loc(s, "分享会话", "Share Session"),
        "",
        "share session publish link revoke 分享会话 分享 链接",
        &icons::SHARE_2,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.open_ecosystem_modal(EcosystemModal::Share);
        },
    ));

    actions.push(mk_action(
        "model-providers",
        loc(s, "模型供应商", "Model Providers"),
        "",
        "model providers byok api key custom 模型供应商 模型 供应商",
        &icons::PACKAGE,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.open_settings_section(SettingsSection::ModelProvider);
        },
    ));

    actions.push(mk_action(
        "mcp",
        "MCP".to_string(),
        "",
        "mcp servers tools stdio http sse 服务器 工具",
        &icons::PLUG,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.open_settings_section(SettingsSection::Mcp);
        },
    ));

    actions.push(mk_action(
        "skills",
        loc(s, "技能", "Skills"),
        "",
        "skills skill catalog 技能",
        &icons::SPARKLES,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.open_settings_section(SettingsSection::Skill);
        },
    ));

    actions.push(mk_action(
        "usage",
        loc(s, "用量", "Usage"),
        "",
        "usage tokens cost billing quota 用量 统计 费用 额度",
        &icons::BAR_CHART_3,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.open_settings_section(SettingsSection::Usage);
        },
    ));

    actions.push(mk_action(
        "open-terminal",
        loc(s, "打开终端", "Open terminal"),
        "Ctrl+\u{60}",
        "terminal pty shell 终端",
        &icons::SQUARE_TERMINAL,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            let _ = s.open_side_pane();
            s.preview.open = true;
            s.set_preview_tab(PreviewTab::Terminal);
            if s.terminal.tab_count() == 0 {
                let cwd = workspace_path(s);
                let _ = s.request_terminal_create_default(cwd.as_deref());
            }
        },
    ));

    actions.push(mk_action(
        "view-diff",
        loc(s, "查看变更 Diff", "View changes diff"),
        "",
        "diff changes git review staged unstaged 变更 差异",
        &icons::GIT_BRANCH,
        |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            let _ = s.open_side_pane();
            s.preview.open = true;
            s.set_preview_tab(PreviewTab::Diff);
            if let Some(ws) = workspace_path(s) {
                if s.git.status.is_none() {
                    let _ = s.request_git_status(&ws);
                }
                if s.git.branches.is_empty() {
                    let _ = s.request_git_branches(&ws);
                }
            }
        },
    ));

    let browser_running = s.browser_ext.running;
    let browser_label = if browser_running {
        loc(s, "停止 Chrome 扩展桥", "Stop Chrome extension bridge")
    } else {
        loc(s, "启动 Chrome 扩展桥", "Start Chrome extension bridge")
    };
    actions.push(mk_action(
        "browser-ext",
        browser_label,
        "",
        "chrome browser extension bridge browserExt 扩展桥 浏览器",
        &icons::GLOBE,
        |s: &mut AppState, _tx: &mut Tx| {
            if s.browser_ext.running {
                let _ = s.request_browser_ext_stop();
            } else {
                let _ = s.request_browser_ext_start();
            }
        },
    ));

    actions.push(mk_action(
        "workflow-demo",
        loc(s, "打开 Workflow 演示", "Open Workflow demo"),
        "",
        "workflow timeline run demo 工作流 演示",
        &icons::ROCKET,
        |s: &mut AppState, tx: &mut Tx| {
            tx.settle();
            tx.focus_when_shown("composer-input", false);
            if s.session_by_id("sess_rune_workflow").is_some() {
                let _ = s.select_session_and_subscribe("sess_rune_workflow");
            }
            let session_id = s.active_session_id.clone();
            let workspace = workspace_path(s);
            let _ = s.request_workflow_list_runs(session_id, workspace);
        },
    ));

    actions.push(mk_action(
        "refresh",
        loc(s, "刷新工作区", "Refresh workspace"),
        "",
        "refresh reload workspace 刷新 工作区",
        &icons::REFRESH_CW,
        |s: &mut AppState, _tx: &mut Tx| {
            let _ = s.refresh_workspace_data();
        },
    ));

    actions.push(mk_action(
        "ping",
        loc(s, "Ping 桥接", "Ping bridge"),
        "",
        "ping bridge health 桥接 健康检查",
        &icons::TARGET,
        |s: &mut AppState, _tx: &mut Tx| {
            let _ = s.request_ping(None);
        },
    ));

    actions
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PaletteKind {
    Command,
    Conversation,
    File,
}

enum PaletteItem {
    Action(PaletteAction),
    Conversation {
        session_id: String,
        title: String,
        subtitle: String,
    },
    File {
        path: String,
        name: String,
        relative: String,
    },
}

impl PaletteItem {
    fn kind(&self) -> PaletteKind {
        match self {
            PaletteItem::Action(_) => PaletteKind::Command,
            PaletteItem::Conversation { .. } => PaletteKind::Conversation,
            PaletteItem::File { .. } => PaletteKind::File,
        }
    }

    fn row_height(&self) -> f32 {
        match self {
            PaletteItem::Action(_) => 36.0,
            PaletteItem::Conversation { .. } => 44.0,
            PaletteItem::File { .. } => 40.0,
        }
    }

    fn run(self, s: &mut AppState, tx: &mut Tx) {
        match self {
            PaletteItem::Action(action) => (action.run)(s, tx),
            PaletteItem::Conversation { session_id, .. } => {
                tx.settle();
                let _ = s.select_session_and_subscribe(&session_id);
            }
            PaletteItem::File { path, name, .. } => {
                tx.instant();
                let _ = s.open_preview_file(&path);
                s.open_or_focus_side_tab(SideTabKind::File, Some(path), Some(name));
            }
        }
    }
}

fn palette_path_base(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    if base.is_empty() {
        trimmed.to_string()
    } else {
        base.to_string()
    }
}

fn palette_relative_time(s: &AppState, at_ms: i64) -> String {
    let delta = (crate::state::now_ms() - at_ms).max(0);
    if delta < 60_000 {
        loc(s, "刚刚", "just now")
    } else if delta < 3_600_000 {
        let minutes = delta / 60_000;
        if is_zh(s) {
            format!("{minutes} 分钟前")
        } else if minutes == 1 {
            "1m ago".to_string()
        } else {
            format!("{minutes}m ago")
        }
    } else if delta < 86_400_000 {
        let hours = delta / 3_600_000;
        if is_zh(s) {
            format!("{hours} 小时前")
        } else if hours == 1 {
            "1h ago".to_string()
        } else {
            format!("{hours}h ago")
        }
    } else {
        let days = delta / 86_400_000;
        if is_zh(s) {
            format!("{days} 天前")
        } else if days == 1 {
            "1d ago".to_string()
        } else {
            format!("{days}d ago")
        }
    }
}

fn session_project_label(s: &AppState, session: &crate::protocol::SessionSummary) -> String {
    if let Some(project_id) = session.project_id.as_deref() {
        if let Some(project) = s.projects.iter().find(|p| p.id == project_id) {
            if !project.name.trim().is_empty() {
                return project.name.clone();
            }
        }
    }
    let base = palette_path_base(&session.workspace_path);
    if base.is_empty() {
        loc(s, "工作区", "Workspace")
    } else {
        base
    }
}

fn filtered_conversation_items(s: &AppState, query: &str, limit: usize) -> Vec<PaletteItem> {
    let mut sessions: Vec<&crate::protocol::SessionSummary> = s
        .sessions
        .iter()
        .filter(|session| !session.archived)
        .collect();
    sessions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    let mut items = Vec::new();
    for session in sessions {
        let title = if session.title.trim().is_empty() {
            loc(s, "未命名对话", "Untitled conversation")
        } else {
            session.title.clone()
        };
        let project = session_project_label(s, session);
        if !query.is_empty()
            && !title.to_ascii_lowercase().contains(query)
            && !project.to_ascii_lowercase().contains(query)
        {
            continue;
        }
        let subtitle = format!(
            "{} · {}",
            project,
            palette_relative_time(s, session.updated_at)
        );
        items.push(PaletteItem::Conversation {
            session_id: session.session_id.clone(),
            title,
            subtitle,
        });
        if items.len() >= limit {
            break;
        }
    }
    items
}

fn palette_file_relative(s: &AppState, path: &str) -> String {
    if let Some(workspace) = workspace_path(s) {
        let root = workspace.trim_end_matches(['/', '\\']);
        if let Some(rest) = path
            .strip_prefix(root)
            .and_then(|rest| rest.strip_prefix(['/', '\\']))
        {
            if !rest.is_empty() {
                return rest.to_string();
            }
        }
    }
    path.to_string()
}

fn filtered_file_items(s: &AppState, query: &str, limit: usize) -> Vec<PaletteItem> {
    let mut items = Vec::new();
    for entry in &s.files.entries {
        if entry.is_dir() {
            continue;
        }
        let relative = palette_file_relative(s, &entry.path);
        if !query.is_empty()
            && !entry.name.to_ascii_lowercase().contains(query)
            && !relative.to_ascii_lowercase().contains(query)
            && !entry.path.to_ascii_lowercase().contains(query)
        {
            continue;
        }
        items.push(PaletteItem::File {
            path: entry.path.clone(),
            name: entry.name.clone(),
            relative,
        });
        if items.len() >= limit {
            break;
        }
    }
    items
}

fn filtered_palette_actions(s: &AppState) -> Vec<PaletteAction> {
    let query = s.command_palette_text().trim().to_ascii_lowercase();
    quick_actions(s)
        .into_iter()
        .filter(|action| query.is_empty() || action.haystack.contains(query.as_str()))
        .collect()
}

/// Command Center items for the active scope tab (commands + conversations + files).
fn palette_items(s: &AppState) -> Vec<PaletteItem> {
    let query = s.command_palette_text().trim().to_ascii_lowercase();
    match s.command_center_tab {
        CommandCenterTab::All => {
            let mut items: Vec<PaletteItem> = filtered_palette_actions(s)
                .into_iter()
                .map(PaletteItem::Action)
                .collect();
            items.extend(filtered_conversation_items(s, &query, 8));
            items.extend(filtered_file_items(s, &query, 8));
            items
        }
        CommandCenterTab::Commands => filtered_palette_actions(s)
            .into_iter()
            .map(PaletteItem::Action)
            .collect(),
        CommandCenterTab::Conversations => filtered_conversation_items(s, &query, 20),
        CommandCenterTab::Files => filtered_file_items(s, &query, 30),
    }
}

fn palette_kind_label(s: &AppState, kind: PaletteKind) -> String {
    match kind {
        PaletteKind::Command => loc(s, "命令", "Commands"),
        PaletteKind::Conversation => loc(s, "对话", "Conversations"),
        PaletteKind::File => loc(s, "文件", "Files"),
    }
}

fn yolo_confirm_dialog(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let title = loc(s, "要启用完全访问吗？", "Enable full access?");
    let description = loc(
        s,
        "完全访问模式下，Agent 读写文件、运行命令时将大幅减少确认提示。仅在你信任当前项目与提示词时启用。",
        "In full access mode, the agent will show far fewer confirmation prompts when reading and writing files or running commands. Only enable this when you trust the current project and prompt.",
    );
    col()
        .key("yolo-confirm-dialog")
        .w(460.0)
        .max_w_frac(0.92)
        .radius(16.0)
        .fill(t.popover)
        .border(1.0, t.popover_border)
        .shadow(8.0, 28.0, Color::BLACK.alpha(0.30))
        .clip_rounded(16.0)
        .role("dialog")
        .label(title.clone())
        .focus_return("composer-input")
        .modal(true, |s: &mut AppState| s.yolo_confirm_open = false)
        .transition(Transition::none())
        .child(
            row()
                .w_full()
                .px(20.0)
                .pt(18.0)
                .pb(6.0)
                .gap(10.0)
                .items_center()
                .child(icons::icon_el(&icons::SHIELD_ALERT, 18.0, t.warning))
                .child(
                    text(title)
                        .font(ty.xl)
                        .color(t.foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .wrap(),
                ),
        )
        .child(
            col().w_full().px(20.0).pb(6.0).child(
                text(description)
                    .font(ty.sm)
                    .color(t.foreground_subtle)
                    .wrap(),
            ),
        )
        .child(
            row()
                .w_full()
                .justify_end()
                .px(20.0)
                .pt(12.0)
                .pb(16.0)
                .gap(8.0)
                .items_center()
                .child(pill_button(
                    "yolo-confirm-cancel",
                    loc(s, "取消", "Cancel"),
                    None,
                    false,
                    true,
                    t,
                    k,
                    |s: &mut AppState| s.yolo_confirm_open = false,
                ))
                .child(pill_button(
                    "yolo-confirm-accept",
                    loc(s, "启用完全访问", "Enable full access"),
                    None,
                    true,
                    true,
                    t,
                    k,
                    |s: &mut AppState| s.confirm_yolo_mode(),
                )),
        )
}

fn command_palette(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let items = palette_items(s);
    let item_count = items.len();
    let active_index = if item_count == 0 {
        0
    } else {
        s.palette_active_index.min(item_count - 1)
    };

    let search_row = row()
        .key("palette-search")
        .w_full()
        .h(32.0)
        .items_center()
        .gap(8.0)
        .px(10.0)
        .radius(16.0)
        .border(1.0, t.input_border)
        .fill(t.input)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .clip_x()
        .child(icons::icon_el(&icons::SEARCH, 16.0, t.foreground_subtle))
        .child(
            row()
                .key("palette-search-slot")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_center()
                .clip_x()
                .child(
                    TextInput::new(&s.command_palette_query)
                        .plain()
                        .width(None)
                        .autofocus()
                        .placeholder(s.tr("quickPick.placeholder"))
                        .text_style(ty.base)
                        .on_edit(|s: &mut AppState| {
                            s.palette_active_index = 0;
                            &mut s.command_palette_query
                        })
                        .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
                            if ev.mods.shift
                                || ev.mods.cmd
                                || ev.mods.alt
                                || ev.mods.ctrl
                                || ev.mods.logo
                            {
                                return false;
                            }
                            if matches!(ev.key, Key::Escape) {
                                close_palette(s);
                                return true;
                            }
                            let items = palette_items(s);
                            let count = items.len();
                            if count == 0 {
                                return false;
                            }
                            let max = count - 1;
                            match ev.key {
                                Key::Down => {
                                    s.palette_active_index =
                                        (s.palette_active_index.min(max) + 1) % count;
                                    tx.instant();
                                    true
                                }
                                Key::Up => {
                                    let cur = s.palette_active_index.min(max);
                                    s.palette_active_index = if cur == 0 { max } else { cur - 1 };
                                    tx.instant();
                                    true
                                }
                                Key::Enter => {
                                    let idx = s.palette_active_index.min(max);
                                    if let Some(item) = items.into_iter().nth(idx) {
                                        item.run(s, tx);
                                    }
                                    close_palette(s);
                                    true
                                }
                                Key::Escape => {
                                    close_palette(s);
                                    true
                                }
                                _ => false,
                            }
                        })
                        .build(k),
                ),
        );

    let mut tabs_row = row().key("cc-tabs").w_full().gap(4.0).items_center();
    for (tab, key, zh, en) in [
        (CommandCenterTab::All, "cc-tab-all", "全部", "All"),
        (
            CommandCenterTab::Commands,
            "cc-tab-commands",
            "命令",
            "Commands",
        ),
        (
            CommandCenterTab::Conversations,
            "cc-tab-conversations",
            "对话",
            "Conversations",
        ),
        (CommandCenterTab::Files, "cc-tab-files", "文件", "Files"),
    ] {
        let selected = s.command_center_tab == tab;
        let label = loc(s, zh, en);
        let tab_button = row()
            .key(key)
            .h(26.0)
            .px(10.0)
            .items_center()
            .justify_center()
            .radius(8.0)
            .fill(if selected {
                t.selected
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(if selected { t.selected } else { t.hover })
            .press_fill(t.selected)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(label.clone())
            .transition(Transition::none())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.command_center_tab = tab;
                s.palette_active_index = 0;
                if matches!(tab, CommandCenterTab::Files) && s.files.entries.is_empty() {
                    if let Some(ws) = workspace_path(s) {
                        let _ = s.request_files_list(&ws, false);
                    }
                }
            })
            .child(text(label).font(ty.sm_medium).color(if selected {
                t.foreground
            } else {
                t.foreground_subtle
            }));
        tabs_row = tabs_row.child(tab_button);
    }
    let header = col()
        .key("palette-header")
        .w_full()
        .padding(8.0)
        .gap(8.0)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(search_row)
        .child(tabs_row);

    let list_height = if items.is_empty() {
        80.0
    } else {
        let mut height = 8.0_f32;
        let mut last_kind: Option<PaletteKind> = None;
        for item in &items {
            let kind = item.kind();
            if last_kind != Some(kind) {
                height += 30.0;
                last_kind = Some(kind);
            }
            height += item.row_height();
        }
        height.clamp(120.0, 460.0)
    };

    let mut list = col().key("palette-list").w_full().padding(4.0).gap(1.0);
    if items.is_empty() {
        list = list.child(
            row().w_full().px(10.0).py(18.0).justify_center().child(
                text(s.tr("quickPick.empty"))
                    .font(ty.sm)
                    .color(t.foreground_subtle),
            ),
        );
    } else {
        let mut last_kind: Option<PaletteKind> = None;
        for (idx, item) in items.into_iter().enumerate() {
            let kind = item.kind();
            if last_kind != Some(kind) {
                last_kind = Some(kind);
                list = list.child(
                    row().w_full().px(10.0).pt(6.0).pb(4.0).child(
                        text(palette_kind_label(s, kind))
                            .font(ty.sm_medium)
                            .color(t.foreground_subtle),
                    ),
                );
            }
            let active = idx == active_index;
            let row_fill = if active {
                t.selected
            } else {
                Color::TRANSPARENT
            };
            let hover_fill = if active { t.selected } else { t.hover };
            let icon_color = if active {
                t.foreground
            } else {
                t.foreground_subtle
            };
            match item {
                PaletteItem::Action(action) => {
                    let PaletteAction {
                        id,
                        label,
                        shortcut,
                        glyph,
                        run,
                        ..
                    } = action;
                    let mut item_row = row()
                        .key(format!("palette-item-{}", id))
                        .w_full()
                        .h(36.0)
                        .px(10.0)
                        .gap(10.0)
                        .items_center()
                        .radius(12.0)
                        .fill(row_fill)
                        .hover(hover_fill)
                        .press(t.selected)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .focus_ring(2.0, 1.0, t.border_focus)
                        .role("button")
                        .label(label.clone())
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            run(s, tx);
                            close_palette(s);
                        })
                        .child(icons::icon_el(glyph, 14.0, icon_color))
                        .child(
                            text(label)
                                .font(ty.base)
                                .color(t.foreground)
                                .truncate()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0),
                        );
                    if !shortcut.is_empty() {
                        item_row = item_row.child(
                            row()
                                .h(20.0)
                                .px(6.0)
                                .items_center()
                                .justify_center()
                                .radius(4.0)
                                .fill(t.surface)
                                .child(
                                    text(shortcut.to_string())
                                        .font(ty.xs)
                                        .color(t.foreground_subtle),
                                ),
                        );
                    }
                    list = list.child(k.apply_interaction_motion(item_row));
                }
                PaletteItem::Conversation {
                    session_id,
                    title,
                    subtitle,
                } => {
                    let sid = session_id.clone();
                    let row_label = format!("{} · {}", title, subtitle);
                    let item_row = row()
                        .key(format!("palette-conversation-{}", session_id))
                        .w_full()
                        .h(44.0)
                        .px(10.0)
                        .gap(10.0)
                        .items_center()
                        .radius(12.0)
                        .fill(row_fill)
                        .hover(hover_fill)
                        .press(t.selected)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .focus_ring(2.0, 1.0, t.border_focus)
                        .role("button")
                        .label(row_label)
                        .transition(Transition::none())
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            tx.settle();
                            let _ = s.select_session_and_subscribe(&sid);
                            close_palette(s);
                        })
                        .child(icons::icon_el(&icons::MESSAGE_SQUARE, 14.0, icon_color))
                        .child(
                            col()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .gap(1.0)
                                .child(
                                    text(title)
                                        .font(ty.base)
                                        .color(t.foreground)
                                        .truncate()
                                        .w_full(),
                                )
                                .child(
                                    text(subtitle)
                                        .font(ty.xs)
                                        .color(t.foreground_subtle)
                                        .truncate()
                                        .w_full(),
                                ),
                        );
                    list = list.child(k.apply_interaction_motion(item_row));
                }
                PaletteItem::File {
                    path,
                    name,
                    relative,
                } => {
                    let path_click = path.clone();
                    let name_click = name.clone();
                    let row_label = format!("{} · {}", name, relative);
                    let item_row = row()
                        .key(format!("palette-file-{}", path))
                        .w_full()
                        .h(40.0)
                        .px(10.0)
                        .gap(10.0)
                        .items_center()
                        .radius(12.0)
                        .fill(row_fill)
                        .hover(hover_fill)
                        .press(t.selected)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .focus_ring(2.0, 1.0, t.border_focus)
                        .role("button")
                        .label(row_label)
                        .transition(Transition::none())
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            tx.instant();
                            let _ = s.open_preview_file(&path_click);
                            s.open_or_focus_side_tab(
                                SideTabKind::File,
                                Some(path_click.clone()),
                                Some(name_click.clone()),
                            );
                            close_palette(s);
                        })
                        .child(icons::icon_el(&icons::FILE_TEXT, 14.0, icon_color))
                        .child(
                            col()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .gap(1.0)
                                .child(
                                    text(name)
                                        .font(ty.base)
                                        .color(t.foreground)
                                        .truncate()
                                        .w_full(),
                                )
                                .child(
                                    text(relative)
                                        .font(ty.xs)
                                        .color(t.foreground_subtle)
                                        .truncate()
                                        .w_full(),
                                ),
                        );
                    list = list.child(k.apply_interaction_motion(item_row));
                }
            }
        }
    }
    let list_scroll = col()
        .key("palette-list-scroll")
        .w_full()
        .h(list_height)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_fade(
            ScrollFade::strength(20.0)
                .linear()
                .end_only()
                .with_end(ScrollFade::strength(8.0)),
        )
        .child(list)
        .scroll_bar(k);
    let footer = row()
        .key("palette-footer")
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .border_sides([0.5, 0.0, 0.0, 0.0], t.border)
        .child(
            text(loc(
                s,
                "↑↓ 选择 · Enter 确认 · Esc 关闭",
                "↑↓ select · Enter run · Esc close",
            ))
            .font(ty.xs)
            .color(t.foreground_subtle),
        );

    col()
        .key("command-palette")
        .w(512.0)
        .max_w_frac(0.92)
        .radius(16.0)
        .fill(t.popover)
        .border(1.0, t.popover_border)
        .shadow(8.0, 28.0, Color::BLACK.alpha(0.30))
        .clip_rounded(16.0)
        .role("dialog")
        .label(s.tr("commandCenter.open"))
        .focus_return("composer-input")
        .transition(Transition::none())
        .modal(true, |s: &mut AppState| close_palette(s))
        .child(header)
        .child(list_scroll)
        .child(footer)
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: &ZCodeTokens, k: &Kit) -> El {
    let banner = active_error(s).map(|(code, message)| error_banner(s, t, k, &code, &message));
    let mut layer = el()
        .key("zcode-overlays")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let mut banner_row = row().key("zcode-banner-row").w_full().justify_center();
    if let Some(banner) = banner {
        banner_row = banner_row.child(banner);
    }
    let banner_host = col()
        .key("zcode-banner-host")
        .pin(Some(0.0), Some(12.0), Some(0.0), None)
        .child(banner_row);
    layer = layer.child(banner_host);
    if s.command_palette_open {
        let panel = command_palette(s, t, k);
        layer = layer.child(modal_layer("zcode-palette", panel, close_palette, k));
    }
    if let Some(panel) = super::settings::ecosystem_modal(s, t, k) {
        layer = layer.child(modal_layer_tx(
            "zcode-ecosystem",
            panel,
            |s: &mut AppState, tx: &mut Tx| {
                s.close_ecosystem_modal();
                tx.instant();
            },
            k,
        ));
    }
    if s.add_project_open {
        let panel = add_project_modal(s, t, k);
        layer = layer.child(modal_layer(
            "zcode-add-project",
            panel,
            close_add_project,
            k,
        ));
    }
    if s.yolo_confirm_open {
        let panel = yolo_confirm_dialog(s, t, k);
        layer = layer.child(modal_layer_tx(
            "zcode-yolo-confirm",
            panel,
            |s: &mut AppState, _tx: &mut Tx| s.yolo_confirm_open = false,
            k,
        ));
    }
    layer
}
