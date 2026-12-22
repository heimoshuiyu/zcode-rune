//! Workspace header for the ZCode shell (48 px tall, draggable).
//!
//! Layout (Wave 26a parity):
//! - left: leading padding when the sidebar is collapsed (plus restore controls),
//!   the 28 px ghost Folder workspace trigger (floating workspace-info popover),
//!   then the session title (semibold, max 400 px, fade-truncated, `blur_replace`
//!   crossfade when the title changes) or the inline rename field. Draft / empty
//!   conversations omit the title and keep a transparent bottom border;
//! - right: Share (active task only), Help (`?`), Terminal (hidden in Office mode),
//!   Side Pane toggle (closed only) and 28x28 ghost window controls on Windows/
//!   Linux (hidden on macOS).
//!
//! The whole band drags the window (`.window_drag()`); interactive children keep
//! their own presses in Rune. Buttons carry the kit interaction motion curves and
//! keyboard focus rings; the workspace popover is mounted into the root layer by
//! `push_overlays`.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use rune::{
    Color, Cursor, Cx, El, Icon, IntoPressHandler, Key, KeyEvent, Spring, SpringPair, Transition,
    Tx, col, el, row, spacer, text,
};
use rune_kit::{Kit, Loader, Placement, Popover, ScrollBar, TextInput};

use crate::i18n::Locale;
use crate::icons;
use crate::m3_state::EcosystemModal;
use crate::protocol::SessionsCreateParams;
use crate::state::{AppState, PreviewTab, SideTabKind};
use crate::theme::ZCodeTokens;

const CHROME_BUTTON: f32 = 28.0;
const CHROME_RADIUS: f32 = 8.0;
const GHOST_ICON: f32 = 16.0;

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

// Lucide CircleHelp glyph (not present in `src/icons.rs`).
static ICON_CIRCLE_HELP: Icon = local_icon!(
    "lucide:circle-help",
    r#"<circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/><path d="M12 17h.01"/>"#
);

fn half_alpha(c: Color) -> Color {
    c.alpha(c.a * 0.5)
}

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

/// Start a new draft task in the active project (header "+" button and Ctrl+N).
/// Falls back to the centred draft (no active session) when no bridge is attached.
pub fn new_task(s: &mut AppState) {
    // 从 Automations/PluginStore/Settings 发起新建任务时立即回到工作区，避免主区仍停在旧视图。
    s.exit_secondary_view_to_workspace();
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
}

/// Toggle the interactive terminal: open the Side Pane on the Terminal tab, or
/// close the Side Pane when the terminal is already the visible tab.
pub fn toggle_terminal(s: &mut AppState) {
    if s.settings.side_pane_open && s.preview.tab == PreviewTab::Terminal {
        s.close_side_pane();
    } else {
        let _ = s.open_side_pane();
        s.set_preview_tab(PreviewTab::Terminal);
    }
}

/// Commit the inline title edit (Enter in the header rename field).
fn commit_rename(s: &mut AppState) {
    let Some(session_id) = s.rename_session_id.clone() else {
        return;
    };
    let title = s.rename_text().trim().to_string();
    if title.is_empty() {
        s.cancel_rename_session();
        return;
    }
    match s.request_session_rename(&session_id, &title) {
        Ok(Some(_)) => {}
        _ => {
            // No bridge (offline scenes / disconnected host): rename locally so the
            // header title updates immediately, matching the sidebar's inline rename.
            if let Some(mut session) = s.session_by_id(&session_id).cloned() {
                session.title = title;
                session.title_overridden = true;
                s.upsert_session(session);
            }
            s.cancel_rename_session();
        }
    }
}

/// 28x28 ghost icon button (rounded-lg, 16 px glyph, hover/press washes, kit
/// interaction motion and a keyboard focus ring).
#[allow(clippy::too_many_arguments)]
fn ghost_icon_button<M>(
    k: &Kit,
    key: &'static str,
    glyph: &'static Icon,
    label: String,
    rest_fill: Color,
    icon_color: Color,
    hover_icon: Color,
    hover_bg: Color,
    press_bg: Color,
    on_press: impl IntoPressHandler<M>,
) -> El {
    let button = el()
        .key(key)
        .size(CHROME_BUTTON, CHROME_BUTTON)
        .radius(CHROME_RADIUS)
        .center()
        .fill(rest_fill)
        .focusable(true)
        .role("button")
        .label(label.clone())
        .help(label)
        .cursor(Cursor::Pointer)
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .hover_group_pointer()
        .hover_fill(hover_bg)
        .press_fill(press_bg)
        .on_press(on_press)
        .child(
            rune::icon(glyph, GHOST_ICON)
                .color(icon_color)
                .group_color(hover_icon)
                .a11y_hidden(),
        );
    k.apply_interaction_motion(button)
}

/// Relative "recent activity" text for the workspace info popover.
fn recent_activity(s: &AppState, at_ms: i64) -> String {
    let delta = (crate::state::now_ms() - at_ms).max(0);
    if delta < 60_000 {
        loc(s, "刚刚", "just now")
    } else if delta < 3_600_000 {
        let minutes = delta / 60_000;
        if is_zh(s) {
            format!("{minutes} 分钟前")
        } else if minutes == 1 {
            "1 minute ago".to_string()
        } else {
            format!("{minutes} minutes ago")
        }
    } else if delta < 86_400_000 {
        let hours = delta / 3_600_000;
        if is_zh(s) {
            format!("{hours} 小时前")
        } else if hours == 1 {
            "1 hour ago".to_string()
        } else {
            format!("{hours} hours ago")
        }
    } else {
        let days = delta / 86_400_000;
        if is_zh(s) {
            format!("{days} 天前")
        } else if days == 1 {
            "1 day ago".to_string()
        } else {
            format!("{days} days ago")
        }
    }
}

fn meta_value_row(glyph: &'static Icon, label: String, value: String, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(icons::icon_el(glyph, 14.0, t.foreground_subtle))
        .child(text(label).font(ty.sm).color(t.foreground_subtle))
        .child(spacer())
        .child(
            text(value)
                .font(ty.sm_medium)
                .color(t.foreground)
                .truncate_fade()
                .max_w(132.0),
        )
}

/// Workspace info content: name, path, branch, tasks count and last activity.
fn workspace_popover_content(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let project = s.active_project();
    let session_workspace = s
        .active_session_id
        .as_deref()
        .and_then(|id| s.session_workspace(id));
    let name = project
        .map(|p| p.name.clone())
        .or_else(|| {
            session_workspace.as_deref().and_then(|path| {
                let trimmed = path.trim_end_matches(['/', '\\']);
                let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
                (!base.is_empty()).then(|| base.to_string())
            })
        })
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| loc(s, "未打开工作区", "No workspace"));
    let path = project
        .and_then(|p| {
            p.primary_root
                .clone()
                .or_else(|| p.roots.first().map(|root| root.root_path.clone()))
        })
        .or(session_workspace)
        .filter(|path| !path.trim().is_empty())
        .unwrap_or_else(|| loc(s, "无工作区路径", "No workspace path"));
    let branch = s
        .git
        .branch_name()
        .map(str::to_string)
        .or_else(|| s.git.current_branch.clone())
        .filter(|branch| !branch.is_empty())
        .unwrap_or_else(|| loc(s, "无分支", "No branch"));
    let task_count = project
        .map(|p| p.session_count)
        .unwrap_or(s.sessions.len() as i64);

    let mut content = col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(icons::icon_el(&icons::FOLDER, 16.0, t.foreground_subtle))
                .child(
                    text(name)
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .truncate_fade()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                ),
        )
        .child(
            text(path)
                .font(ty.mono_sm)
                .color(t.foreground_subtle)
                .wrap()
                .wrap_anywhere(),
        )
        .child(el().w_full().h(1.0).fill(t.border))
        .child(meta_value_row(
            &icons::GIT_BRANCH,
            loc(s, "分支", "Branch"),
            branch,
            t,
        ))
        .child(meta_value_row(
            &icons::MESSAGE_SQUARE,
            s.tr("workspaceSidebar.workspaces"),
            task_count.to_string(),
            t,
        ));
    if let Some(at_ms) = project.and_then(|p| p.last_activity_at) {
        content = content.child(meta_value_row(
            &icons::CLOCK,
            loc(s, "最近活动", "Recent activity"),
            recent_activity(s, at_ms),
            t,
        ));
    }
    content
}

/// Non-macOS minimize / maximize / close window controls (28×28 ghost buttons).
pub fn window_controls(s: &AppState, cx: &Cx<AppState>, t: &ZCodeTokens, k: &Kit) -> El {
    let close_label = s.tr("common.close");
    let close_button = el()
        .key("window-close")
        .size(CHROME_BUTTON, CHROME_BUTTON)
        .radius(CHROME_RADIUS)
        .center()
        .focusable(true)
        .role("button")
        .label(close_label.clone())
        .help(close_label)
        .cursor(Cursor::Pointer)
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .hover_group_pointer()
        .hover_fill(t.destructive)
        .press_fill(t.destructive)
        .on_press(|_s: &mut AppState, tx: &mut Tx| tx.close_window())
        .child(
            rune::icon(&icons::X, GHOST_ICON)
                .color(t.foreground)
                .group_color(t.destructive_foreground)
                .a11y_hidden(),
        );
    let maximize_label = if cx.is_maximized() {
        loc(s, "还原", "Restore")
    } else {
        loc(s, "最大化", "Maximize")
    };
    row()
        .key("header-window-controls")
        .items_center()
        .gap(2.0)
        .shrink_by(0.0)
        .child(ghost_icon_button(
            k,
            "window-minimize",
            &icons::MINUS,
            loc(s, "最小化", "Minimize"),
            Color::TRANSPARENT,
            t.foreground,
            t.foreground,
            t.hover,
            t.selected,
            |_s: &mut AppState, tx: &mut Tx| {
                tx.animated();
                tx.minimize();
            },
        ))
        .child(ghost_icon_button(
            k,
            "window-maximize",
            if cx.is_maximized() {
                &icons::WINDOW_RESTORE
            } else {
                &icons::WINDOW_MAXIMIZE
            },
            maximize_label,
            Color::TRANSPARENT,
            t.foreground,
            t.foreground,
            t.hover,
            t.selected,
            |_s: &mut AppState, tx: &mut Tx| {
                tx.animated();
                tx.toggle_maximized();
            },
        ))
        .child(k.apply_interaction_motion(close_button))
}

fn header_git_workspace(s: &AppState) -> Option<String> {
    s.active_session_id
        .as_deref()
        .and_then(|id| s.session_workspace(id))
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty())
}

struct EditorChoice {
    id: &'static str,
    label: &'static str,
    command: PathBuf,
    file_manager: bool,
}

#[cfg(not(windows))]
fn find_command_in_path(command: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(command);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(windows)]
fn find_command_in_path(command: &str) -> Option<PathBuf> {
    // Windows 编辑器入口通常是 code.cmd / cursor.cmd 或 .exe shim，按 PATHEXT 探测。
    let mut extensions: Vec<String> = Vec::new();
    if let Ok(pathext) = std::env::var("PATHEXT") {
        for part in pathext.split(';') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !extensions
                .iter()
                .any(|ext| ext.eq_ignore_ascii_case(trimmed))
            {
                extensions.push(trimmed.to_string());
            }
        }
    }
    for required in [".COM", ".EXE", ".BAT", ".CMD"] {
        if !extensions
            .iter()
            .any(|ext| ext.eq_ignore_ascii_case(required))
        {
            extensions.push(required.to_string());
        }
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for ext in &extensions {
            let candidate = dir.join(format!("{command}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Cached PATH probe for external editors; the system file manager is always listed.
fn editor_choices() -> &'static [EditorChoice] {
    static CHOICES: OnceLock<Vec<EditorChoice>> = OnceLock::new();
    CHOICES.get_or_init(|| {
        let mut choices = Vec::new();
        for (id, label, command) in [
            ("vscode", "VS Code", "code"),
            ("cursor", "Cursor", "cursor"),
            ("zed", "Zed", "zed"),
        ] {
            if let Some(program) = find_command_in_path(command) {
                choices.push(EditorChoice {
                    id,
                    label,
                    command: program,
                    file_manager: false,
                });
            }
        }
        let file_manager_command = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(target_os = "windows") {
            "explorer.exe"
        } else {
            "xdg-open"
        };
        choices.push(EditorChoice {
            id: "file-manager",
            label: "File Manager",
            command: PathBuf::from(file_manager_command),
            file_manager: true,
        });
        choices
    })
}

fn launch_editor(s: &mut AppState, choice: &EditorChoice, workspace: &str, label: &str) {
    let mut cmd = Command::new(&choice.command);
    // Windows explorer 不识别 "--" 参数终止符，文件管理器直接传目录；
    // 其余编辑器（含 Windows 下探测到的 .cmd/.bat shim）保留 "--" 防止目录名以 "-" 开头被当作选项。
    // .cmd/.bat 不手工拼接 shell 字符串，交由 Rust std 做批处理参数安全转义。
    #[cfg(windows)]
    let skip_separator = choice.file_manager;
    #[cfg(not(windows))]
    let skip_separator = false;
    if !skip_separator {
        cmd.arg("--");
    }
    let spawned = cmd
        .arg(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match spawned {
        Ok(child) => {
            // 不等待外部编辑器退出，直接分离进程；失败只通过 notice 提示。
            drop(child);
            s.header_editor_menu_open = false;
            s.push_ui_notice(format!("{} {}", loc(s, "已打开", "Opened in"), label));
        }
        Err(err) => {
            s.push_ui_notice(format!(
                "{}: {}",
                loc(s, "无法打开外部编辑器", "Could not open external editor"),
                err
            ));
        }
    }
}

fn editor_menu_content(s: &AppState, workspace: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let name = workspace
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(workspace);
    let mut list = col()
        .key("header-editor-menu-content")
        .w_full()
        .gap(2.0)
        .child(
            row()
                .w_full()
                .px(8.0)
                .pt(4.0)
                .pb(4.0)
                .gap(6.0)
                .items_center()
                .child(icons::icon_el(
                    &icons::FOLDER_OPEN,
                    13.0,
                    t.foreground_subtle,
                ))
                .child(
                    text(name.to_string())
                        .font(ty.xs_medium)
                        .color(t.foreground_subtle)
                        .truncate()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                ),
        );
    for choice in editor_choices() {
        let label = if choice.file_manager {
            loc(s, "文件管理器", "File Manager")
        } else {
            choice.label.to_string()
        };
        let glyph = if choice.file_manager {
            &icons::FOLDER_OPEN
        } else {
            &icons::FILE_CODE
        };
        let ws = workspace.to_string();
        let label_for_run = label.clone();
        let item = row()
            .key(format!("header-editor-option-{}", choice.id))
            .w_full()
            .h(32.0)
            .px(8.0)
            .gap(8.0)
            .items_center()
            .radius(6.0)
            .fill(Color::TRANSPARENT)
            .hover_fill(t.hover)
            .press_fill(t.selected)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(label.clone())
            .transition(Transition::none())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                launch_editor(s, choice, &ws, &label_for_run);
            })
            .child(icons::icon_el(glyph, 14.0, t.foreground_subtle))
            .child(
                text(label)
                    .font(ty.base)
                    .color(t.foreground)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .truncate(),
            );
        list = list.child(item);
    }
    list
}

fn git_menu_action(
    key: &'static str,
    glyph: &'static Icon,
    label: String,
    t: &ZCodeTokens,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let ty = t.typography();
    let mut item = row()
        .key(key)
        .w_full()
        .h(30.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .fill(Color::TRANSPARENT)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label.clone())
        .transition(Transition::none())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.header_git_menu_open = false;
            on_press(s, tx);
        })
        .child(icons::icon_el(glyph, 14.0, t.foreground_subtle))
        .child(
            text(label)
                .font(ty.base)
                .color(t.foreground)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        );
    item = item.transition(Transition::none());
    item
}

fn git_menu_content(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let workspace = header_git_workspace(s);
    let mut menu = col()
        .key("header-git-menu-content")
        .w_full()
        .gap(2.0)
        .child(
            row()
                .w_full()
                .px(8.0)
                .pt(4.0)
                .pb(4.0)
                .items_center()
                .gap(6.0)
                .child(icons::icon_el(
                    &icons::GIT_BRANCH,
                    13.0,
                    t.foreground_subtle,
                ))
                .child(
                    text(loc(s, "分支", "Branches"))
                        .font(ty.xs_medium)
                        .color(t.foreground_subtle),
                ),
        );
    let branches = &s.git.branches;
    if s.git.branches_loading && branches.is_empty() {
        menu = menu.child(
            row()
                .w_full()
                .h(34.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .child(
                    Loader::new()
                        .size(14.0)
                        .color(t.foreground_subtle)
                        .period(1.0)
                        .essential(true)
                        .build(k),
                )
                .child(
                    text(loc(s, "正在加载分支…", "Loading branches…"))
                        .font(ty.sm)
                        .color(t.foreground_subtle),
                ),
        );
    } else if branches.is_empty() {
        menu = menu.child(
            row().w_full().px(8.0).py(6.0).child(
                text(loc(s, "暂无本地分支", "No local branches"))
                    .font(ty.sm)
                    .color(t.foreground_subtle),
            ),
        );
    } else {
        let mut branch_list = col()
            .key("header-git-branch-list")
            .w_full()
            .max_h(220.0)
            .shrink()
            .min_h(0.0)
            .gap(1.0)
            .scroll(rune::ScrollSpec::default());
        let current_branch = s
            .git
            .current_branch
            .clone()
            .or_else(|| s.git.branch_name().map(str::to_string));
        for branch in branches {
            let is_current =
                branch.current || current_branch.as_deref() == Some(branch.name.as_str());
            let branch_name = branch.name.clone();
            let branch_for_click = branch_name.clone();
            let ws = workspace.clone();
            let mut trailing = String::new();
            if let Some(ahead) = branch.ahead.filter(|n| *n > 0) {
                trailing.push_str(&format!("↑{ahead}"));
            }
            if let Some(behind) = branch.behind.filter(|n| *n > 0) {
                if !trailing.is_empty() {
                    trailing.push(' ');
                }
                trailing.push_str(&format!("↓{behind}"));
            }
            let mut item = row()
                .key(format!("header-git-branch-{}", branch_name))
                .w_full()
                .h(28.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .radius(6.0)
                .fill(if is_current {
                    t.surface
                } else {
                    Color::TRANSPARENT
                })
                .hover_fill(t.hover)
                .press_fill(t.selected)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("button")
                .label(branch_name.clone())
                .transition(Transition::none())
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    s.header_git_menu_open = false;
                    if !is_current {
                        if let Some(ws) = ws.as_deref() {
                            let _ = s.request_git_switch_branch(ws, &branch_for_click);
                        }
                    }
                })
                .child(if is_current {
                    icons::icon_el(&icons::CHECK, 14.0, t.foreground)
                } else {
                    icons::icon_el(&icons::GIT_BRANCH, 14.0, t.foreground_subtle)
                })
                .child(
                    text(branch_name)
                        .font(ty.sm_medium)
                        .color(t.foreground)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                );
            if !trailing.is_empty() {
                item = item.child(text(trailing).font(ty.xs).color(t.foreground_subtle));
            }
            branch_list = branch_list.child(item);
        }
        branch_list = branch_list.scroll_bar(k);
        menu = menu.child(branch_list);
    }
    menu = menu.child(
        el().key("header-git-menu-divider")
            .w_full()
            .h(1.0)
            .my(4.0)
            .fill(t.border),
    );
    let ws_diff = workspace.clone();
    menu = menu.child(git_menu_action(
        "header-git-action-diff",
        &icons::FILE_DIFF,
        loc(s, "查看变更 / 提交", "View changes / Commit"),
        t,
        move |s: &mut AppState, _tx: &mut Tx| {
            s.open_or_focus_side_tab(SideTabKind::Diff, None, None);
            if let Some(ws) = ws_diff.as_deref() {
                if s.git.status.is_none() {
                    let _ = s.request_git_status(ws);
                }
                if s.git.branches.is_empty() {
                    let _ = s.request_git_branches(ws);
                }
            }
        },
    ));
    menu = menu.child(git_menu_action(
        "header-git-action-pull",
        &icons::DOWNLOAD,
        loc(s, "拉取", "Pull"),
        t,
        |s: &mut AppState, _tx: &mut Tx| s.request_git_pull(),
    ));
    menu.child(git_menu_action(
        "header-git-action-push",
        &icons::UPLOAD,
        loc(s, "推送", "Push"),
        t,
        |s: &mut AppState, _tx: &mut Tx| s.request_git_push(),
    ))
}

/// Mount the floating workspace-info popover into the root overlay layer.
pub fn push_overlays(
    s: &AppState,
    cx: &mut Cx<AppState>,
    t: &ZCodeTokens,
    k: &Kit,
    layer: &mut Vec<El>,
) {
    let _ = cx;
    // Match ZCode's menu surface: rounded-lg (8 px) popover fill + visible border.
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

    Popover::new("header-workspace-popover")
        .anchor_key("header-workspace-trigger")
        .content_key("header-workspace-popover")
        .open(s.header_workspace_open)
        .placement(Placement::BottomStart)
        .gutter(6.0)
        .width(260.0)
        .padding(12.0)
        .surface_fill(t.popover)
        .close_on_escape(true)
        .on_close(|s: &mut AppState| {
            s.header_workspace_open = false;
            s.pending_focus_composer = true;
        })
        .child(workspace_popover_content(s, t))
        .build_overlay(&pk, layer);

    if s.header_git_menu_open {
        Popover::new("header-git-menu-popover")
            .anchor_key("header-git-menu-trigger")
            .content_key("header-git-menu-popover")
            .open(true)
            .placement(Placement::BottomEnd)
            .gutter(6.0)
            .width(248.0)
            .padding(6.0)
            .surface_fill(t.popover)
            .label(loc(s, "Git 分支与操作", "Git branch and actions"))
            .close_on_escape(true)
            .on_close(|s: &mut AppState| {
                s.header_git_menu_open = false;
            })
            .child(git_menu_content(s, t, &pk))
            .build_overlay(&pk, layer);
    }

    if s.header_editor_menu_open {
        if let Some(workspace) = header_git_workspace(s) {
            Popover::new("header-editor-menu-popover")
                .anchor_key("header-editor-menu-trigger")
                .content_key("header-editor-menu-popover")
                .open(true)
                .placement(Placement::BottomEnd)
                .gutter(6.0)
                .width(220.0)
                .padding(6.0)
                .surface_fill(t.popover)
                .label(loc(s, "在编辑器中打开", "Open in editor"))
                .close_on_escape(true)
                .on_close(|s: &mut AppState| {
                    s.header_editor_menu_open = false;
                })
                .child(editor_menu_content(s, &workspace, t))
                .build_overlay(&pk, layer);
        }
    }
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let session = s.active_session();
    let session_id = s
        .active_session_id
        .clone()
        .or_else(|| session.map(|item| item.session_id.clone()));
    let title = session
        .map(|item| item.title.clone())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| s.tr("taskList.untitled"));
    // Draft / empty conversations (no selected session, or a session without any rows)
    // omit the title and render a transparent bottom border. 乐观草稿发送与刚提升的会话
    // 都按会话头渲染，避免 sessions.create 返回时标题/底边框再跳一次。
    let pending_session = s
        .pending_send
        .as_ref()
        .and_then(|pending| pending.session_id.as_deref());
    let is_draft = match s.active_session_id.as_deref() {
        None => !s.has_pending_draft_send(),
        Some(id) => {
            s.rows(id).is_empty()
                && !s.is_session_streaming(id)
                && pending_session != Some(id)
                && s.draft_promoted_session.as_deref() != Some(id)
                && !matches!(
                    s.session_by_id(id).and_then(|item| item.phase.as_deref()),
                    Some("prewarming" | "running")
                )
        }
    };

    // ── left: collapsed-sidebar tools, workspace trigger, title / inline rename ──
    let mut left = row()
        .key("header-left")
        .items_center()
        .gap(4.0)
        .h_full()
        .grow(1.0)
        .min_w(0.0);

    if !s.settings.sidebar_open {
        let back_enabled = s.can_nav_back();
        let back = ghost_icon_button(
            k,
            "header-nav-back",
            &icons::ARROW_LEFT,
            loc(s, "后退", "Back"),
            Color::TRANSPARENT,
            if back_enabled {
                t.foreground_subtle
            } else {
                t.foreground_subtlest
            },
            t.foreground,
            t.hover,
            t.selected,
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
        let back = if back_enabled {
            back
        } else {
            back.disabled(true).opacity(0.45)
        };
        let forward_enabled = s.can_nav_forward();
        let forward = ghost_icon_button(
            k,
            "header-nav-forward",
            &icons::ARROW_RIGHT,
            loc(s, "前进", "Forward"),
            Color::TRANSPARENT,
            if forward_enabled {
                t.foreground_subtle
            } else {
                t.foreground_subtlest
            },
            t.foreground,
            t.hover,
            t.selected,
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
        let forward = if forward_enabled {
            forward
        } else {
            forward.disabled(true).opacity(0.45)
        };
        left = left
            .child(ghost_icon_button(
                k,
                "header-expand-sidebar",
                &icons::PANEL_LEFT,
                loc(s, "展开侧栏", "Expand sidebar"),
                Color::TRANSPARENT,
                t.foreground_subtle,
                t.foreground,
                t.hover,
                t.selected,
                |s: &mut AppState, tx: &mut Tx| {
                    s.toggle_sidebar();
                    tx.animated();
                },
            ))
            .child(back)
            .child(forward)
            .child(ghost_icon_button(
                k,
                "header-new-task",
                &icons::PLUS,
                s.tr("workspaceSidebar.newConversation"),
                Color::TRANSPARENT,
                t.foreground_subtle,
                t.foreground,
                t.hover,
                t.selected,
                |s: &mut AppState, tx: &mut Tx| {
                    new_task(s);
                    tx.settle();
                    tx.focus_when_shown("composer-input", false);
                },
            ));
    }

    // Draft welcome header hides the workspace Folder trigger so the card's top-left
    // stays blank like ZCode 4.2.1 (no stray folder glyph above the greeting).
    let hide_workspace_trigger =
        is_draft || session.is_some_and(|item| item.title.trim().is_empty());
    let workspace_open = s.header_workspace_open;
    if !hide_workspace_trigger {
        left = left.child(ghost_icon_button(
            k,
            "header-workspace-trigger",
            if workspace_open {
                &icons::FOLDER_OPEN
            } else {
                &icons::FOLDER
            },
            loc(s, "工作区信息", "Workspace info"),
            if workspace_open {
                t.selected
            } else {
                Color::TRANSPARENT
            },
            if workspace_open {
                t.foreground
            } else {
                t.foreground_subtle
            },
            t.foreground,
            if workspace_open { t.selected } else { t.hover },
            t.selected,
            |s: &mut AppState, tx: &mut Tx| {
                s.close_all_popovers_except("header-workspace");
                s.sidebar_account_menu_open = false;
                s.sidebar_account_submenu = None;
                s.sidebar_filter_open = false;
                s.header_workspace_open = !s.header_workspace_open;
                tx.animated();
            },
        ));
    }

    let renaming = s.rename_session_id.is_some() && s.rename_session_id == session_id;
    if renaming {
        let input = TextInput::new(&s.rename_task)
            .label("Rename task")
            .text_style(ty.base)
            .width(Some(260.0))
            .autofocus()
            .select_all_on_focus(true)
            .on_edit(|s: &mut AppState| &mut s.rename_task)
            .on_submit(|s: &mut AppState, tx: &mut Tx| {
                commit_rename(s);
                tx.animated();
            })
            .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| -> bool {
                if matches!(ev.key, Key::Escape) {
                    s.cancel_rename_session();
                    tx.instant();
                    tx.focus("composer-input", false);
                    true
                } else {
                    false
                }
            })
            .build(k)
            .key("header-rename-input");
        left = left.child(el().key("header-rename-wrap").min_w(0.0).child(input));
    } else if !is_draft {
        // Title: semibold, capped at 400 px with a faded truncation; a renamed title
        // is a new keyed text node so the old one blur-replaces into the new one.
        let title_spring = Spring::new(0.35, 0.0);
        let title_transition = Transition::blur_replace()
            .combined(Transition::opacity())
            .springs(SpringPair::new(
                title_spring,
                Spring::new(title_spring.duration * 0.8, 0.0),
            ));
        let mut title_hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in title.as_bytes() {
            title_hash ^= u64::from(*byte);
            title_hash = title_hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        let title_key = format!("header-session-title-{title_hash:016x}");
        left = left.child(
            row()
                .key("header-session-title")
                .h_full()
                .items_center()
                .max_w(400.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(title)
                        .key(title_key)
                        .font(ty.semibold)
                        .color(t.foreground)
                        .max_w(400.0)
                        .shrink()
                        .truncate_fade()
                        .transition(title_transition),
                ),
        );
    }

    // ── right: Share (active task only), Help, Terminal, Side Pane, window controls ──
    let mut right = row()
        .key("header-right")
        .items_center()
        .gap(2.0)
        .h_full()
        .shrink_by(0.0);

    let session_workspace = header_git_workspace(s);
    let git_branch = s
        .git
        .branch_name()
        .map(str::to_string)
        .or_else(|| s.git.current_branch.clone())
        .filter(|branch| !branch.trim().is_empty());
    let git_available =
        session_workspace.is_some() && (s.git.status.is_some() || git_branch.is_some());
    if git_available {
        let (unstaged, staged) = s.git.change_count();
        let dirty_count = unstaged + staged;
        let branch_label = git_branch.clone().unwrap_or_else(|| loc(s, "Git", "Git"));
        let open = s.header_git_menu_open;
        let ws_for_click = session_workspace.clone();
        let trigger_label = format!(
            "{} {}{}",
            loc(s, "Git 分支", "Git branch"),
            branch_label,
            if dirty_count > 0 {
                format!(" · {dirty_count}")
            } else {
                String::new()
            }
        );
        let mut trigger = row()
            .key("header-git-menu-trigger")
            .h(CHROME_BUTTON)
            .px(7.0)
            .gap(4.0)
            .items_center()
            .radius(CHROME_RADIUS)
            .fill(if open { t.selected } else { Color::TRANSPARENT })
            .hover_fill(if open { t.selected } else { t.hover })
            .press_fill(t.selected)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(trigger_label.clone())
            .help(trigger_label)
            .transition(Transition::none())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.close_all_popovers_except("header-git");
                let opening = !s.header_git_menu_open;
                s.header_editor_menu_open = false;
                s.header_workspace_open = false;
                s.sidebar_filter_open = false;
                s.sidebar_account_menu_open = false;
                s.sidebar_account_submenu = None;
                s.header_git_menu_open = opening;
                if opening {
                    if let Some(ws) = ws_for_click.as_deref() {
                        if s.git.branches.is_empty() && !s.git.branches_loading {
                            let _ = s.request_git_branches(ws);
                        }
                        if s.git.status.is_none() {
                            let _ = s.request_git_status(ws);
                        }
                    }
                }
            })
            .child(icons::icon_el(
                &icons::GIT_BRANCH,
                14.0,
                if open {
                    t.foreground
                } else {
                    t.foreground_subtle
                },
            ))
            .child(
                text(branch_label)
                    .font(ty.xs_medium)
                    .color(if open {
                        t.foreground
                    } else {
                        t.foreground_subtle
                    })
                    .max_w(96.0)
                    .truncate_fade(),
            );
        if dirty_count > 0 {
            trigger = trigger.child(
                row()
                    .key("header-git-dirty-pill")
                    .h(16.0)
                    .px(5.0)
                    .radius(4.0)
                    .center()
                    .fill(t.surface)
                    .child(
                        text(dirty_count.to_string())
                            .font(ty.xs_medium)
                            .color(t.foreground_subtle),
                    ),
            );
        }
        right = right.child(k.apply_interaction_motion(trigger));
    }
    // Compact external-editor trigger: only when an active session has a workspace.
    if session_workspace.is_some() {
        let editor_open = s.header_editor_menu_open;
        right = right.child(ghost_icon_button(
            k,
            "header-editor-menu-trigger",
            &icons::EXTERNAL_LINK,
            loc(s, "在编辑器中打开", "Open in editor"),
            if editor_open {
                t.selected
            } else {
                Color::TRANSPARENT
            },
            if editor_open {
                t.foreground
            } else {
                t.foreground_subtle
            },
            t.foreground,
            if editor_open { t.selected } else { t.hover },
            t.selected,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.close_all_popovers_except("header-editor");
                let opening = !s.header_editor_menu_open;
                s.header_git_menu_open = false;
                s.header_workspace_open = false;
                s.sidebar_filter_open = false;
                s.sidebar_account_menu_open = false;
                s.sidebar_account_submenu = None;
                s.header_editor_menu_open = opening;
            },
        ));
    }

    // Share current conversation (only when a session is open): opens the Share ecosystem modal.
    if s.active_session_id.is_some() {
        right = right.child(ghost_icon_button(
            k,
            "header-share-button",
            &icons::SHARE_2,
            loc(s, "分享对话", "Share"),
            Color::TRANSPARENT,
            t.foreground_subtle,
            t.foreground,
            t.hover,
            t.selected,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.open_ecosystem_modal(EcosystemModal::Share);
            },
        ));
    }

    // Help menu trigger (CircleHelp): opens the ZCode product docs.
    let help_label = loc(s, "帮助", "Help");
    right = right.child(ghost_icon_button(
        k,
        "header-help-button",
        &ICON_CIRCLE_HELP,
        help_label,
        Color::TRANSPARENT,
        t.foreground_subtle,
        t.foreground,
        t.hover,
        t.selected,
        |_s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            let _ = tx.open_url("https://zcode.z.ai/docs");
        },
    ));

    // Compact terminal shortcut: hidden in Office interface mode; opens the Side
    // Pane on the Terminal tab (or closes it when the terminal is already visible).
    let office_mode = s
        .m3_get("interfaceMode")
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty())
        .or_else(|| {
            let official = s.official_str("interfaceMode");
            (!official.is_empty()).then_some(official)
        })
        == Some("office");
    if !office_mode {
        let terminal_open = s.settings.side_pane_open && s.preview.tab == PreviewTab::Terminal;
        let terminal_label = loc(s, "切换终端", "Toggle terminal");
        right = right.child(ghost_icon_button(
            k,
            "header-terminal-toggle",
            &icons::SQUARE_TERMINAL,
            terminal_label,
            if terminal_open {
                t.selected
            } else {
                Color::TRANSPARENT
            },
            if terminal_open {
                t.foreground
            } else {
                t.foreground_subtle
            },
            t.foreground,
            if terminal_open { t.selected } else { t.hover },
            t.selected,
            |s: &mut AppState, tx: &mut Tx| {
                toggle_terminal(s);
                tx.animated();
            },
        ));
    }

    // Side Pane toggle: rendered only while the Side Pane is closed (ZCode moves
    // the close action into the Side Pane tab header when open).
    if !s.settings.side_pane_open {
        let pane_label = s.tr("sidePane.expand");
        let pane_help = loc(s, "切换面板", "Toggle panel");
        right = right.child(
            ghost_icon_button(
                k,
                "header-side-pane-toggle",
                &icons::PANEL_RIGHT_COLLAPSED,
                pane_label,
                Color::TRANSPARENT,
                t.foreground_subtle,
                t.foreground,
                t.hover,
                t.selected,
                |s: &mut AppState, tx: &mut Tx| {
                    s.toggle_side_pane();
                    if s.settings.reduced_motion {
                        tx.instant();
                    } else {
                        tx.animated();
                    }
                },
            )
            .help(pane_help),
        );
    }

    // 非 macOS 下窗口右上角控制按钮；右侧分屏打开时移交 preview 顶栏，始终贴紧窗口最右上角。
    if !cfg!(target_os = "macos") && !s.settings.side_pane_open {
        right = right.child(window_controls(s, cx, t, k));
    }

    let bottom_border = if is_draft {
        Color::TRANSPARENT
    } else {
        half_alpha(t.border)
    };

    let mut root = row()
        .key("workspace-header")
        .w_full()
        .h(t.header_height)
        .shrink_by(0.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .justify_between()
        .window_drag()
        .border_sides([0.0, 0.0, 1.0, 0.0], bottom_border);
    if !s.settings.sidebar_open {
        // ZCode reserves leading space for the collapsed-sidebar top overlay /
        // native traffic lights; keep the restore controls clear of that edge.
        root = root.pl(if cfg!(target_os = "macos") {
            92.0
        } else {
            38.0
        });
    }
    root.child(left).child(right)
}
