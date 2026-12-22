//! Right-hand Side Pane: Preview / File / Diff / Terminal tabs.
//!
//! Phase 1–3 capabilities mirrored from ZCode:
//! - File tab: expandable directory tree using files.expanded_dirs and
//!   files.list, with per-row hover actions (reveal_path / open_path).
//! - Preview tab: markdown_ext preprocessing + Markdown, native image/SVG
//!   decode via rune::image, on-demand external-open cards for PDF / Office /
//!   HTML / media / binary (zero resident Chromium / LibreOffice), and CodeView
//!   with an active-line highlight badge.
//! - Diff tab: branch dropdown (git.branches), Unified / Split toggle, Staged /
//!   Unstaged groups with per-row stage/unstage actions, compact commit box, and
//!   a real parsed unified/split diff from rune_kit::diff::parse.
//! - Terminal tab: delegates to super::terminal::view.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
#[cfg(unix)]
use std::process::{Command, Stdio};

use rune::{
    Color, Cursor, Cx, El, Icon, Key, KeyEvent, ScrollFade, ScrollSpec, SurfaceFit, Transition, Tx,
    col, el, row, text,
};
use rune_kit::diff::{FileDiff, LineKind, SplitRow, parse as parse_diff};
use rune_kit::{
    CodeView, Kit, Markdown, Placement, Popover, ScrollBar, ScrollBarStyle, TextArea, TextInput,
};
use serde_json::Value;

use crate::i18n::Locale;
use crate::icons;
use crate::markdown_ext::preprocess_markdown;
use crate::protocol::FileEntry;
use crate::state::{AppState, OpenSideTab, PreviewTab, SideTabKind};
use crate::theme::ZCodeTokens;

static WRAP_TEXT_ICON: Icon = Icon::svg(
    "lucide:wrap-text",
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M3 12h15a3 3 0 1 1 0 6h-4"/><path d="m16 16-2 2 2 2"/><path d="M3 18h7"/></svg>"#,
);

#[derive(Default)]
struct FileTreeCache {
    root: String,
    listings: HashMap<String, Vec<FileEntry>>,
}

struct FileTreeRow {
    entry: FileEntry,
    depth: usize,
    expanded: bool,
}

thread_local! {
    static FILE_TREE_CACHE: RefCell<FileTreeCache> = RefCell::new(FileTreeCache::default());
    static IMAGE_CACHE: RefCell<HashMap<String, Result<(u32, u32, rune::Pixels), String>>> =
        RefCell::new(HashMap::new());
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

fn basename(path: &str) -> String {
    path.rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or(path)
        .to_string()
}

/// Workspace root used for file listing / git status when no explicit path is known.
fn workspace_root(s: &AppState) -> Option<String> {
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
    if let Some(path) = s.files.current_path.as_deref() {
        if !path.trim().is_empty() {
            return Some(path.to_string());
        }
    }
    None
}

/// 判断字符串路径是否为 POSIX 或 Windows 绝对路径（`/`、`\\`、`C:\\`、`C:/`），
/// 避免 Windows 盘符路径被当作相对路径重复拼接到 workspace 根目录后。
pub(crate) fn is_abs_path_str(path: &str) -> bool {
    let bytes = path.as_bytes();
    if path.starts_with('/') || path.starts_with("\\\\") {
        return true;
    }
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'/' || bytes[2] == b'\\')
}

/// 按 `root` 风格拼接工作区相对路径；若 `rel` 已是绝对路径则原样返回。
pub(crate) fn join_workspace_path(root: &str, rel: &str) -> String {
    let trimmed = rel.trim();
    if trimmed.is_empty() || is_abs_path_str(trimmed) {
        return trimmed.to_string();
    }
    let sep = if root.contains('\\') && !root.contains('/') {
        '\\'
    } else {
        '/'
    };
    let clean_root = root.trim_end_matches(['/', '\\']);
    let clean_rel = trimmed.trim_start_matches(['/', '\\']);
    if clean_root.is_empty() {
        format!("{sep}{clean_rel}")
    } else {
        format!("{clean_root}{sep}{clean_rel}")
    }
}

/// Resolve a workspace-relative path to an absolute local path for native open/decode.
fn resolve_target(s: &AppState, path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() || is_abs_path_str(trimmed) {
        trimmed.to_string()
    } else if let Some(root) = workspace_root(s) {
        join_workspace_path(&root, trimmed)
    } else {
        trimmed.to_string()
    }
}

fn language_for(path: &str) -> &'static str {
    let ext = path
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "rs" => "rust",
        "ts" | "tsx" | "mts" | "cts" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "json" | "jsonc" => "json",
        "md" | "markdown" | "mdx" => "markdown",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "html" | "htm" => "html",
        "css" | "scss" | "less" => "css",
        "py" => "python",
        "go" => "go",
        "sh" | "bash" | "zsh" => "bash",
        "sql" => "sql",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" => "cpp",
        "java" => "java",
        "rb" => "ruby",
        "php" => "php",
        "xml" => "xml",
        "swift" => "swift",
        "kt" | "kts" => "kotlin",
        "lua" => "lua",
        "zig" => "zig",
        "diff" | "patch" => "diff",
        _ => "",
    }
}

fn is_markdown(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".mdx")
}

fn is_svg_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".svg") || path.to_ascii_lowercase().ends_with(".svgz")
}

fn file_icon(name: &str) -> &'static Icon {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".gif")
        || lower.ends_with(".webp")
        || lower.ends_with(".svg")
        || lower.ends_with(".ico")
    {
        &icons::IMAGE
    } else if lower.ends_with(".rs")
        || lower.ends_with(".ts")
        || lower.ends_with(".tsx")
        || lower.ends_with(".js")
        || lower.ends_with(".jsx")
        || lower.ends_with(".mjs")
        || lower.ends_with(".json")
        || lower.ends_with(".py")
        || lower.ends_with(".go")
        || lower.ends_with(".sh")
        || lower.ends_with(".html")
        || lower.ends_with(".css")
        || lower.ends_with(".toml")
        || lower.ends_with(".yaml")
        || lower.ends_with(".yml")
    {
        &icons::FILE_CODE
    } else if is_markdown(&lower) || lower.ends_with(".txt") || lower.ends_with(".rst") {
        &icons::FILE_TEXT
    } else {
        &icons::FILE
    }
}

fn tab_icon(tab: PreviewTab) -> &'static Icon {
    match tab {
        PreviewTab::Preview => &icons::EYE,
        PreviewTab::File => &icons::FILE_TEXT,
        PreviewTab::Diff => &icons::GIT_BRANCH,
        PreviewTab::Terminal => &icons::SQUARE_TERMINAL,
    }
}

fn tab_label(s: &AppState, tab: PreviewTab) -> String {
    if is_zh(s) {
        match tab {
            PreviewTab::Preview => "预览".to_string(),
            PreviewTab::File => "文件".to_string(),
            PreviewTab::Diff => "变更".to_string(),
            PreviewTab::Terminal => "终端".to_string(),
        }
    } else {
        match tab {
            PreviewTab::Preview => "Preview".to_string(),
            PreviewTab::File => "File".to_string(),
            PreviewTab::Diff => "Diff".to_string(),
            PreviewTab::Terminal => "Terminal".to_string(),
        }
    }
}

fn loader_el(k: &Kit, color: Color, size: f32) -> El {
    rune_kit::Loader::new()
        .size(size)
        .color(color)
        .period(1.0)
        .essential(true)
        .build(k)
}

/// 28x28 ghost icon button (rounded-lg, 16 px glyph, hover / press washes).
fn ghost_icon(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: String,
    t: &ZCodeTokens,
    k: &Kit,
    on_press: impl Fn(&mut AppState) + 'static,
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
        .on_press(move |s: &mut AppState| on_press(s))
        .child(
            rune::icon(glyph, 16.0)
                .color(t.foreground_subtle)
                .group_color(t.foreground)
                .a11y_hidden(),
        );
    k.apply_interaction_motion(button)
}

/// 24x24 compact action button used on file rows.
fn compact_action(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: String,
    t: &ZCodeTokens,
    k: &Kit,
    on_press: impl Fn(&mut AppState) + 'static,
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
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .on_press(move |s: &mut AppState| on_press(s))
        .child(
            rune::icon(glyph, 14.0)
                .color(t.foreground_subtle)
                .a11y_hidden(),
        );
    k.apply_interaction_motion(button)
}

/// 28x28 ghost icon button with Tx access (for instant/settle transitions).
fn action_icon_button(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: String,
    enabled: bool,
    t: &ZCodeTokens,
    k: &Kit,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key: String = key.into();
    let mut button = el()
        .key(key)
        .size(28.0, 28.0)
        .radius(8.0)
        .center()
        .fill(Color::TRANSPARENT)
        .focusable(enabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .hover(if enabled { t.hover } else { Color::TRANSPARENT })
        .press(if enabled {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
        })
        .child(
            rune::icon(glyph, 16.0)
                .color(t.foreground_subtle)
                .a11y_hidden(),
        );
    if !enabled {
        button = button.opacity(0.35);
    }
    k.apply_interaction_motion(button)
}

/// 24x24 compact action with Tx access (file row delete etc.).
fn compact_action_tx(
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
        .size(24.0, 24.0)
        .radius(6.0)
        .center()
        .fill(Color::TRANSPARENT)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .on_press(move |s: &mut AppState, tx: &mut Tx| on_press(s, tx))
        .child(
            rune::icon(glyph, 14.0)
                .color(t.foreground_subtle)
                .a11y_hidden(),
        );
    k.apply_interaction_motion(button)
}

/// Small text/icon header action pill (edit/save/table view etc.).
fn header_action_button(
    key: impl Into<String>,
    glyph: Option<&'static Icon>,
    label: String,
    active: bool,
    enabled: bool,
    t: &ZCodeTokens,
    k: &Kit,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let ty = t.typography();
    let key: String = key.into();
    let mut button = row()
        .key(key)
        .h(28.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .radius(8.0)
        .fill(if active {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(if active || !enabled {
            Color::TRANSPARENT
        } else {
            t.hover
        })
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
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
        });
    if let Some(glyph) = glyph {
        button = button.child(icons::icon_el(
            glyph,
            14.0,
            if active || enabled {
                t.foreground
            } else {
                t.foreground_subtle
            },
        ));
    }
    button = button.child(
        text(label)
            .font(if active { ty.sm_medium } else { ty.sm })
            .color(if active || enabled {
                t.foreground
            } else {
                t.foreground_subtle
            }),
    );
    if !enabled {
        button = button.opacity(0.45);
    }
    k.apply_interaction_motion(button)
}

fn empty_state(t: &ZCodeTokens, glyph: &'static Icon, title: String, detail: String) -> El {
    let ty = t.typography();
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .justify_center()
        .gap(8.0)
        .padding(24.0)
        .child(icons::icon_el(glyph, 28.0, t.foreground_subtlest))
        .child(text(title).font(ty.base_medium).color(t.foreground_subtle))
        .child(text(detail).font(ty.sm).color(t.foreground_subtle).wrap())
}

fn loading_state(t: &ZCodeTokens, k: &Kit, title: String, detail: String) -> El {
    let ty = t.typography();
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .justify_center()
        .gap(8.0)
        .padding(24.0)
        .child(loader_el(k, t.foreground_subtle, 24.0))
        .child(text(title).font(ty.base_medium).color(t.foreground_subtle))
        .child(text(detail).font(ty.sm).color(t.foreground_subtle).wrap())
}

fn hint_block(t: &ZCodeTokens, message: String, color: Color) -> El {
    let ty = t.typography();
    row()
        .w_full()
        .padding(12.0)
        .child(text(message).font(ty.sm).color(color).wrap_anywhere())
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{} B", bytes)
    }
}

fn pill_text(value: &str, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row()
        .h(18.0)
        .px(5.0)
        .items_center()
        .radius(4.0)
        .fill(t.surface)
        .child(
            text(value.to_string())
                .font(ty.xs)
                .color(t.foreground_subtle),
        )
}

/// Primary/secondary 32px action button (used by preview fallback cards).
fn preview_action_button(
    key: impl Into<String>,
    label: String,
    glyph: &'static Icon,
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
    button = button.child(icons::icon_el(
        glyph,
        14.0,
        if primary {
            t.primary_foreground
        } else {
            t.foreground
        },
    ));
    button = button.child(text(label).font(ty.button).color(if primary {
        t.primary_foreground
    } else {
        t.foreground
    }));
    k.apply_interaction_motion(button)
}

/// Lazily load data when a tab becomes active.
fn preview_kind_to_side_kind(tab: PreviewTab) -> SideTabKind {
    match tab {
        PreviewTab::Preview => SideTabKind::Preview,
        PreviewTab::File => SideTabKind::File,
        PreviewTab::Diff => SideTabKind::Diff,
        PreviewTab::Terminal => SideTabKind::Terminal,
    }
}

fn side_kind_str(kind: SideTabKind) -> &'static str {
    match kind {
        SideTabKind::Launcher => "launcher",
        SideTabKind::Preview => "preview",
        SideTabKind::File => "file",
        SideTabKind::Diff => "diff",
        SideTabKind::Terminal => "terminal",
    }
}

fn side_kind_preview_tab(kind: SideTabKind) -> Option<PreviewTab> {
    match kind {
        SideTabKind::Launcher => None,
        SideTabKind::Preview => Some(PreviewTab::Preview),
        SideTabKind::File => Some(PreviewTab::File),
        SideTabKind::Diff => Some(PreviewTab::Diff),
        SideTabKind::Terminal => Some(PreviewTab::Terminal),
    }
}

fn side_tab_icon(kind: SideTabKind) -> &'static Icon {
    match kind {
        SideTabKind::Launcher => &icons::FILE_PLUS,
        SideTabKind::Preview => tab_icon(PreviewTab::Preview),
        SideTabKind::File => tab_icon(PreviewTab::File),
        SideTabKind::Diff => &icons::FILE_DIFF,
        SideTabKind::Terminal => &icons::TERMINAL,
    }
}

fn side_tab_label(s: &AppState, kind: SideTabKind, tab: Option<&OpenSideTab>) -> String {
    match kind {
        SideTabKind::Launcher => loc(s, "新标签页", "New tab"),
        _ => {
            if let Some(title) = tab
                .and_then(|entry| entry.title.as_deref())
                .map(str::trim)
                .filter(|title| !title.is_empty())
            {
                return title.to_string();
            }
            match side_kind_preview_tab(kind) {
                Some(preview_tab) => tab_label(s, preview_tab),
                None => loc(s, "新标签页", "New tab"),
            }
        }
    }
}

fn has_selected_preview_file(s: &AppState) -> bool {
    s.preview
        .path
        .as_deref()
        .is_some_and(|path| !path.trim().is_empty())
        || s.preview.file.is_some()
        || s.files
            .selected_path
            .as_deref()
            .is_some_and(|path| !path.trim().is_empty())
}

#[derive(Clone)]
struct SideTabEntry {
    index: Option<usize>,
    id: u64,
    kind: SideTabKind,
    label: String,
    icon: &'static Icon,
    key: String,
}

fn side_tab_entries(s: &AppState) -> Vec<SideTabEntry> {
    let mut entries = Vec::new();
    if s.side_tabs.is_empty() {
        // 无持久标签时：默认显示 4.2.1 Launcher 虚拟标签；程序化切到其它
        // PreviewTab（File/Diff/Terminal/已选文件 Preview）仍直接展示对应内容。
        let mut kind =
            if s.settings.preview_tab == PreviewTab::Preview && !has_selected_preview_file(s) {
                SideTabKind::Launcher
            } else {
                preview_kind_to_side_kind(s.settings.preview_tab)
            };
        if s.settings.preview_tab == PreviewTab::File && s.preview_highlight_line.is_some() {
            kind = SideTabKind::Preview;
        }
        let key = if kind == SideTabKind::Launcher {
            "preview-tab-launcher-0".to_string()
        } else {
            format!("preview-tab-{}", side_kind_str(kind))
        };
        entries.push(SideTabEntry {
            index: None,
            id: 0,
            kind,
            label: side_tab_label(s, kind, None),
            icon: side_tab_icon(kind),
            key,
        });
        return entries;
    }
    let mut seen_kinds: HashSet<&'static str> = HashSet::new();
    for (index, tab) in s.side_tabs.iter().enumerate() {
        let kind_key = side_kind_str(tab.kind);
        let key = if tab.kind == SideTabKind::Launcher {
            format!("preview-tab-launcher-{}", tab.id)
        } else if seen_kinds.insert(kind_key) {
            format!("preview-tab-{}", kind_key)
        } else {
            format!("preview-tab-{}-{}", kind_key, tab.id)
        };
        entries.push(SideTabEntry {
            index: Some(index),
            id: tab.id,
            kind: tab.kind,
            label: side_tab_label(s, tab.kind, Some(tab)),
            icon: side_tab_icon(tab.kind),
            key,
        });
    }
    entries
}

/// Lazily load data when a side tab becomes active.
fn ensure_side_tab_data(s: &mut AppState, kind: SideTabKind) {
    match kind {
        SideTabKind::File => {
            s.clear_preview_highlight();
            if s.files.current_path.is_none() {
                if let Some(root) = workspace_root(s) {
                    let include_hidden = s.files.show_hidden;
                    let _ = s.request_files_list(&root, include_hidden);
                }
            }
        }
        SideTabKind::Preview => {
            if s.preview.file.is_none() {
                if let Some(path) = s.preview.path.clone() {
                    let _ = s.request_files_read(&path, None, None);
                }
            }
        }
        SideTabKind::Diff => {
            if let Some(root) = workspace_root(s) {
                if s.git.status.is_none() {
                    let _ = s.request_git_status(&root);
                }
                if s.git.branches.is_empty() {
                    let _ = s.request_git_branches(&root);
                }
            }
        }
        SideTabKind::Terminal | SideTabKind::Launcher => {}
    }
}

fn open_tab(s: &mut AppState, tab: PreviewTab) {
    let _ = s.open_side_pane();
    s.diff_branch_menu_open = false;
    let kind = preview_kind_to_side_kind(tab);
    s.open_or_focus_side_tab(kind, None, None);
    ensure_side_tab_data(s, kind);
}

fn activate_side_entry(s: &mut AppState, entry: &SideTabEntry) {
    if let Some(index) = entry.index {
        s.activate_side_tab(index);
        ensure_side_tab_data(s, entry.kind);
    }
    s.side_tab_overview_open = false;
}

fn close_side_entry(s: &mut AppState, entry: &SideTabEntry) {
    if entry.index.is_some() {
        s.close_side_tab(entry.id);
    } else {
        s.preview.close();
        s.close_side_pane();
    }
    s.side_tab_overview_open = false;
}

fn open_preview_path(s: &mut AppState, path: &str) {
    let _ = s.open_preview_file(path);
    let _ = s.open_side_pane();
    s.open_or_focus_side_tab(SideTabKind::Preview, None, None);
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: &ZCodeTokens, k: &Kit, pane_w: f32) -> El {
    let entries = side_tab_entries(s);
    let active_index = if s.side_tabs.is_empty() {
        0
    } else {
        s.active_side_tab.min(s.side_tabs.len().saturating_sub(1))
    };
    let active_index = active_index.min(entries.len().saturating_sub(1));
    let active_kind = entries
        .get(active_index)
        .map(|entry| entry.kind)
        .unwrap_or(SideTabKind::Launcher);
    // code-comment jump 会以 File tab + pending highlight 打开预览，沿用旧行为
    // 直接展示 Preview 内容。
    let content_kind = if active_kind == SideTabKind::File && s.preview_highlight_line.is_some() {
        SideTabKind::Preview
    } else {
        active_kind
    };
    let body = match content_kind {
        SideTabKind::Launcher => launcher_tab(s, t, k),
        SideTabKind::Preview => preview_tab(s, t, k),
        SideTabKind::File => file_tab(s, t, k),
        SideTabKind::Diff => diff_tab(s, t, k),
        SideTabKind::Terminal => super::terminal::view(s, cx, t, k),
    };
    let mut root = col()
        .key("side-pane-preview")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(t.background)
        .radius(12.0)
        .border(0.5, t.border)
        .clip_rounded(12.0)
        .shadow(1.0, 4.0, Color::BLACK.alpha(0.10))
        .child(tab_bar(s, cx, &entries, active_index, pane_w, t, k))
        .child(body);
    if s.side_tab_overview_open {
        root = root.child(tab_overview_popover(
            s,
            &entries,
            active_index,
            pane_w,
            t,
            k,
        ));
    }
    if !s.settings.side_pane_open {
        root = root.inert();
    }
    root
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TabDensity {
    Full,
    Tight,
    ActiveLabelOnly,
    IconsOnly,
}

const SIDE_TAB_CLOSE_SIZE: f32 = 14.0;

fn side_tab_close_button(
    key: String,
    label: String,
    t: &ZCodeTokens,
    k: &Kit,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let button = el()
        .key(key)
        .size(SIDE_TAB_CLOSE_SIZE, SIDE_TAB_CLOSE_SIZE)
        .shrink_by(0.0)
        .radius(4.0)
        .center()
        .fill(Color::TRANSPARENT)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            on_press(s, tx);
            tx.instant();
        })
        .child(
            rune::icon(&icons::X, 9.0)
                .color(t.foreground_subtle)
                .a11y_hidden(),
        );
    k.apply_interaction_motion(button)
}

fn tab_bar(
    s: &AppState,
    cx: &Cx<AppState>,
    entries: &[SideTabEntry],
    active_index: usize,
    pane_w: f32,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let show_wc = !cfg!(target_os = "macos") && s.settings.side_pane_open;
    // 固定占用：左右 padding 16 + overview/+ /全屏/收起 4×28 + 栏 gaps +
    // 非 macOS 的 divider(1+8) 与 window_controls(3×28+2×2)，再留 8pt 余量。
    let bar_gap_count = if show_wc { 6.0 } else { 4.0 };
    let fixed = 16.0 + bar_gap_count * 4.0 + 4.0 * 28.0 + if show_wc { 9.0 + 88.0 } else { 0.0 };
    let avail = (pane_w - fixed - 8.0).max(0.0);
    let label_widths: Vec<f32> = entries
        .iter()
        .map(|entry| rune::text::advance(&entry.label, ty.sm_medium).ceil())
        .collect();
    let gaps = 2.0 * entries.len().saturating_sub(1) as f32;
    let full_w = gaps
        + entries
            .iter()
            .zip(&label_widths)
            .map(|(_, width)| 60.0 + width)
            .sum::<f32>();
    let tight_w = gaps
        + entries
            .iter()
            .zip(&label_widths)
            .map(|(_, width)| 48.0 + width)
            .sum::<f32>();
    let active_only_w = gaps
        + entries
            .iter()
            .zip(&label_widths)
            .enumerate()
            .map(|(index, (_, width))| {
                if index == active_index {
                    52.0 + width
                } else {
                    32.0
                }
            })
            .sum::<f32>();
    let icon_count = entries.len().max(1) as f32;
    let icon_w = (((avail - gaps) / icon_count).floor()).clamp(14.0, 32.0);
    let density = if full_w <= avail {
        TabDensity::Full
    } else if tight_w <= avail {
        TabDensity::Tight
    } else if active_only_w <= avail {
        TabDensity::ActiveLabelOnly
    } else {
        TabDensity::IconsOnly
    };

    let mut tabs = row()
        .key("side-pane-tabs")
        .items_center()
        .gap(2.0)
        .shrink()
        .min_w(0.0)
        .clip_x();
    for (index, entry) in entries.iter().enumerate() {
        let selected = index == active_index;
        let label_w = label_widths.get(index).copied().unwrap_or(0.0);
        let (show_label, show_close, pad_x, inner_gap, width) = match density {
            TabDensity::Full => (true, true, 10.0, 6.0, 60.0 + label_w),
            TabDensity::Tight => (true, true, 6.0, 4.0, 48.0 + label_w),
            TabDensity::ActiveLabelOnly => {
                if selected {
                    (true, true, 8.0, 4.0, 52.0 + label_w)
                } else {
                    (false, false, 0.0, 0.0, 32.0)
                }
            }
            TabDensity::IconsOnly => (false, false, 0.0, 0.0, icon_w),
        };
        let entry_click = entry.clone();
        let mut tab_row = row()
            .key(entry.key.clone())
            .w(width)
            .h(32.0)
            .shrink_by(0.0)
            .items_center()
            .justify_center()
            .radius(8.0)
            .fill(Color::TRANSPARENT)
            .hover(if selected {
                Color::TRANSPARENT
            } else {
                t.hover
            })
            .press(t.selected)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(entry.label.clone())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                if entry_click.index.is_some() {
                    activate_side_entry(s, &entry_click);
                } else if let Some(preview_tab) = side_kind_preview_tab(entry_click.kind) {
                    open_tab(s, preview_tab);
                } else {
                    s.side_tab_overview_open = false;
                }
                tx.instant();
            });
        if show_label {
            tab_row = tab_row.px(pad_x).gap(inner_gap);
        } else {
            tab_row = tab_row.help(entry.label.clone());
        }
        if selected {
            let pill_key = if entry.kind == SideTabKind::Launcher {
                format!("{}-pill", entry.key)
            } else {
                format!("preview-tab-pill-{}", side_kind_str(entry.kind))
            };
            tab_row = tab_row.child(
                el().key(pill_key)
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .radius(8.0)
                    .fill(t.selected)
                    .matched("preview-tab-pill")
                    .matched_in_place(),
            );
        }
        tab_row = tab_row.child(
            icons::icon_el(
                entry.icon,
                14.0,
                if selected {
                    t.foreground
                } else {
                    t.foreground_subtle
                },
            )
            .shrink_by(0.0),
        );
        if show_label {
            tab_row = tab_row.child(
                text(entry.label.clone())
                    .font(if selected { ty.sm_medium } else { ty.sm })
                    .color(if selected {
                        t.foreground
                    } else {
                        t.foreground_subtle
                    })
                    .truncate()
                    .shrink()
                    .min_w(0.0),
            );
        }
        if show_close {
            let entry_close = entry.clone();
            tab_row = tab_row.child(side_tab_close_button(
                format!("{}-close", entry.key),
                loc(s, "关闭标签页", "Close tab"),
                t,
                k,
                move |s: &mut AppState, _tx: &mut Tx| {
                    close_side_entry(s, &entry_close);
                },
            ));
        }
        tabs = tabs.child(k.apply_interaction_motion(tab_row));
    }

    let overview = action_icon_button(
        "side-pane-tab-overview-trigger",
        &icons::CHEVRONS_DOWN,
        loc(s, "全部标签页", "All tabs"),
        true,
        t,
        k,
        |s: &mut AppState, tx: &mut Tx| {
            s.side_tab_overview_open = !s.side_tab_overview_open;
            tx.instant();
        },
    );
    let new_tab = action_icon_button(
        "side-pane-new-tab",
        &icons::PLUS,
        loc(s, "新标签页", "New tab"),
        true,
        t,
        k,
        |s: &mut AppState, tx: &mut Tx| {
            s.open_new_side_launcher();
            tx.instant();
        },
    );
    let full_view = action_icon_button(
        "side-pane-full-view-toggle",
        if s.side_pane_full_view {
            &icons::MINIMIZE_2
        } else {
            &icons::MAXIMIZE_2
        },
        if s.side_pane_full_view {
            loc(s, "退出全屏", "Exit full view")
        } else {
            loc(s, "全屏", "Full view")
        },
        true,
        t,
        k,
        |s: &mut AppState, tx: &mut Tx| {
            s.side_pane_full_view = !s.side_pane_full_view;
            tx.instant();
        },
    );
    let collapse = action_icon_button(
        "side-pane-close",
        &icons::PANEL_RIGHT_CLOSE,
        s.tr("common.close"),
        true,
        t,
        k,
        |s: &mut AppState, tx: &mut Tx| {
            s.preview.close();
            s.close_side_pane();
            s.side_pane_full_view = false;
            tx.instant();
        },
    );
    let mut bar = row()
        .key("side-pane-tabbar")
        .w_full()
        .h(t.side_pane_tab_bar_height)
        .shrink()
        .items_center()
        .px(8.0)
        .gap(4.0)
        .window_drag()
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(overview)
        .child(tabs)
        .child(new_tab)
        .child(el().grow(1.0).min_w(0.0))
        .child(full_view)
        .child(collapse);
    if show_wc {
        bar = bar
            .child(
                el().key("side-pane-wc-divider")
                    .w(1.0)
                    .h(14.0)
                    .mx(4.0)
                    .shrink_by(0.0)
                    .fill(t.border)
                    .a11y_hidden(),
            )
            .child(crate::ui::header::window_controls(s, cx, t, k));
    }
    bar
}

fn tab_overview_popover(
    s: &AppState,
    entries: &[SideTabEntry],
    active_index: usize,
    pane_w: f32,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let ty = t.typography();
    let width = (pane_w - 16.0).clamp(180.0, 280.0);
    let mut list = col().key("side-tab-overview-list").w_full().gap(2.0);
    for (index, entry) in entries.iter().enumerate() {
        let selected = index == active_index;
        let entry_click = entry.clone();
        let entry_close = entry.clone();
        let row_el = row()
            .key(format!("side-tab-overview-{}", entry.key))
            .w_full()
            .h(32.0)
            .items_center()
            .gap(8.0)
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
            .label(entry.label.clone())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                activate_side_entry(s, &entry_click);
                tx.instant();
            })
            .child(
                icons::icon_el(
                    entry.icon,
                    14.0,
                    if selected {
                        t.foreground
                    } else {
                        t.foreground_subtle
                    },
                )
                .shrink_by(0.0),
            )
            .child(
                text(entry.label.clone())
                    .font(ty.sm)
                    .color(t.foreground)
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .child(side_tab_close_button(
                format!("side-tab-overview-close-{}", entry.key),
                loc(s, "关闭标签页", "Close tab"),
                t,
                k,
                move |s: &mut AppState, _tx: &mut Tx| {
                    close_side_entry(s, &entry_close);
                },
            ));
        list = list.child(k.apply_interaction_motion(row_el));
    }
    col()
        .key("side-pane-tab-overview-popover")
        .absolute(8.0, 44.0)
        .w(width)
        .padding(6.0)
        .gap(4.0)
        .radius(10.0)
        .fill(t.popover)
        .border(1.0, t.popover_border)
        .shadow(8.0, 24.0, Color::BLACK.alpha(0.28))
        .role("menu")
        .child(
            text(loc(s, "标签页", "Tabs"))
                .key("side-tab-overview-heading")
                .font(ty.xs_medium)
                .color(t.foreground_subtle)
                .px(8.0)
                .pt(2.0),
        )
        .child(list)
}

fn open_external_url(url: &str, tx: &mut Tx) {
    // 安全修复：只允许明确的 http(s) URL，拒绝控制字符、空白和引号，避免外部打开器被参数或命令注入。
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://"))
        || url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '"' || c == '\'')
    {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        // 安全修复：Windows 不再通过 cmd /C start 转发 URL（cmd 会解释 & | ^ % 等元字符），
        // 直接交给 Rune 平台打开器，由框架重新校验 http/https/mailto 协议。
        let _ = tx.open_url(url);
    }
    #[cfg(unix)]
    {
        #[cfg(target_os = "macos")]
        let spawned = Command::new("open")
            .arg("--")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        #[cfg(not(target_os = "macos"))]
        let spawned = Command::new("xdg-open")
            .arg("--")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match spawned {
            Ok(child) => drop(child),
            Err(_) => {
                let _ = tx.open_url(url);
            }
        }
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    {
        let _ = tx.open_url(url);
    }
}

fn launcher_loaded_files(s: &AppState) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push_entry = |entry: &FileEntry| {
        if entry.is_dir() {
            return;
        }
        let path = entry.path.trim();
        if path.is_empty() {
            return;
        }
        if seen.insert(path.to_string()) {
            files.push(path.to_string());
        }
    };
    for entry in &s.files.entries {
        push_entry(entry);
    }
    FILE_TREE_CACHE.with(|cell| {
        let cache = cell.borrow();
        for entries in cache.listings.values() {
            for entry in entries {
                push_entry(entry);
            }
        }
    });
    files
}

fn launcher_entry_row(
    key: &str,
    glyph: &'static Icon,
    title: String,
    subtitle: String,
    open_label: String,
    t: &ZCodeTokens,
    k: &Kit,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let ty = t.typography();
    let button = row()
        .key(key.to_string())
        .w_full()
        .items_center()
        .gap(12.0)
        .px(10.0)
        .py(8.0)
        .radius(12.0)
        .fill(Color::TRANSPARENT)
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(title.clone())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            on_press(s, tx);
            tx.instant();
        })
        .child(
            row()
                .key(format!("{}-icon", key))
                .size(40.0, 40.0)
                .shrink_by(0.0)
                .radius(10.0)
                .fill(t.surface)
                .border(0.5, t.border)
                .items_center()
                .justify_center()
                .child(icons::icon_el(glyph, 18.0, t.foreground_subtle)),
        )
        .child(
            col()
                .key(format!("{}-copy", key))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(title)
                        .font(ty.base_medium)
                        .color(t.foreground)
                        .truncate()
                        .w_full()
                        .min_w(0.0),
                )
                .child(
                    text(subtitle)
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .truncate()
                        .w_full()
                        .min_w(0.0),
                ),
        )
        .child(
            row()
                .key(format!("{}-open", key))
                .h(28.0)
                .px(12.0)
                .shrink_by(0.0)
                .radius(14.0)
                .fill(t.secondary)
                .items_center()
                .justify_center()
                .child(text(open_label).font(ty.xs_medium).color(t.foreground)),
        );
    k.apply_interaction_motion(button)
}

fn launcher_tab(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let query = s.side_launcher_query.text.trim().to_string();
    let query_lower = query.to_ascii_lowercase();
    let is_url = query_lower.starts_with("http://") || query_lower.starts_with("https://");
    let input = TextInput::new(&s.side_launcher_query)
        .plain()
        .width(None)
        .height(32.0)
        .placeholder(loc(s, "搜索文件或输入网址", "Search files or enter URL"))
        .text_style(ty.base)
        .on_edit(|s: &mut AppState| &mut s.side_launcher_query)
        .on_change(|_s: &mut AppState, tx: &mut Tx| tx.instant())
        .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                if s.side_launcher_query.text.is_empty() {
                    s.close_side_pane();
                } else {
                    s.side_launcher_query.clear();
                }
                tx.instant();
                true
            } else {
                false
            }
        })
        .build(k)
        .key("side-launcher-search-input");
    let search = row()
        .key("side-launcher-search")
        .w_full()
        .h(44.0)
        .items_center()
        .gap(8.0)
        .px(14.0)
        .radius(9999.0)
        .fill(t.input)
        .border(1.0, t.input_border)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .clip_x()
        .child(icons::icon_el(&icons::SEARCH, 16.0, t.foreground_subtle).shrink_by(0.0))
        .child(
            row()
                .key("side-launcher-search-slot")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_center()
                .clip_x()
                .child(input),
        );

    let open_label = loc(s, "打开", "Open");
    let mut content = col()
        .key("preview-launcher-tab")
        .w_full()
        .max_w(520.0)
        .padding(24.0)
        .gap(14.0)
        .child(search);
    if !query.is_empty() {
        if is_url {
            let url = query.clone();
            let label = loc(
                s,
                &format!("在外部浏览器打开 {}", url),
                &format!("Open in browser: {}", url),
            );
            let click_url = url.clone();
            content = content.child(
                row()
                    .key("side-launcher-open-url")
                    .w_full()
                    .items_center()
                    .gap(10.0)
                    .px(12.0)
                    .py(10.0)
                    .radius(12.0)
                    .fill(t.surface)
                    .border(0.5, t.border)
                    .hover(t.hover)
                    .press(t.selected)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .focus_ring(2.0, 1.0, t.border_focus)
                    .role("button")
                    .label(label.clone())
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        open_external_url(&click_url, tx);
                        let notice = loc(
                            s,
                            &format!("已在外部浏览器打开 {}", click_url),
                            &format!("Opened in browser: {}", click_url),
                        );
                        s.push_ui_notice(notice);
                        tx.instant();
                    })
                    .child(
                        icons::icon_el(&icons::EXTERNAL_LINK, 16.0, t.foreground_subtle)
                            .shrink_by(0.0),
                    )
                    .child(
                        text(label)
                            .font(ty.sm_medium)
                            .color(t.foreground)
                            .truncate()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    ),
            );
        } else {
            let files = launcher_loaded_files(s);
            let matches: Vec<String> = files
                .into_iter()
                .filter(|path| {
                    path.to_ascii_lowercase().contains(&query_lower)
                        || basename(path).to_ascii_lowercase().contains(&query_lower)
                })
                .take(12)
                .collect();
            if matches.is_empty() {
                content = content.child(
                    text(loc(s, "没有匹配的文件", "No matching files"))
                        .key("side-launcher-no-files")
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .px(6.0),
                );
            } else {
                let mut results = col().key("side-launcher-file-results").w_full().gap(2.0);
                for (index, path) in matches.into_iter().enumerate() {
                    let name = basename(&path);
                    let click_path = path.clone();
                    results = results.child(
                        row()
                            .key(format!("side-launcher-file-{}", index))
                            .w_full()
                            .items_center()
                            .gap(10.0)
                            .px(10.0)
                            .py(8.0)
                            .radius(8.0)
                            .fill(Color::TRANSPARENT)
                            .hover(t.hover)
                            .press(t.selected)
                            .cursor(Cursor::Pointer)
                            .focusable(true)
                            .focus_ring(2.0, 1.0, t.border_focus)
                            .role("button")
                            .label(name.clone())
                            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                                open_preview_path(s, &click_path);
                                tx.instant();
                            })
                            .child(
                                icons::icon_el(file_icon(&name), 14.0, t.foreground_subtle)
                                    .shrink_by(0.0),
                            )
                            .child(
                                col()
                                    .grow(1.0)
                                    .shrink()
                                    .min_w(0.0)
                                    .gap(1.0)
                                    .child(
                                        text(name)
                                            .font(ty.sm_medium)
                                            .color(t.foreground)
                                            .truncate()
                                            .w_full()
                                            .min_w(0.0),
                                    )
                                    .child(
                                        text(path)
                                            .font(ty.xs)
                                            .color(t.foreground_subtle)
                                            .truncate()
                                            .w_full()
                                            .min_w(0.0),
                                    ),
                            ),
                    );
                }
                content = content.child(results);
            }
        }
    }
    if let Some(notice) =
        s.m3.status_notice
            .as_deref()
            .map(str::trim)
            .filter(|notice| !notice.is_empty())
    {
        content = content.child(
            row()
                .key("side-launcher-notice")
                .w_full()
                .items_center()
                .gap(8.0)
                .px(10.0)
                .py(8.0)
                .radius(8.0)
                .fill(t.surface)
                .border(0.5, t.border)
                .child(icons::icon_el(&icons::INFO, 14.0, t.foreground_subtle).shrink_by(0.0))
                .child(
                    text(notice.to_string())
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .wrap()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                ),
        );
    }
    content = content.child(
        text(loc(s, "打开", "Open"))
            .key("side-launcher-open-heading")
            .font(ty.sm_medium)
            .color(t.foreground_subtle)
            .px(4.0),
    );
    let browser_url = if is_url { Some(query.clone()) } else { None };
    let browser_url_click = browser_url;
    content = content.child(launcher_entry_row(
        "side-launcher-files",
        &icons::FOLDER,
        loc(s, "文件", "Files"),
        loc(
            s,
            "从目录中选择一个文件",
            "Choose a file from the directory",
        ),
        open_label.clone(),
        t,
        k,
        |s: &mut AppState, _tx: &mut Tx| {
            s.open_or_focus_side_tab(SideTabKind::File, None, None);
            ensure_side_tab_data(s, SideTabKind::File);
        },
    ));
    content = content.child(launcher_entry_row(
        "side-launcher-browser",
        &icons::GLOBE,
        loc(s, "浏览器", "Browser"),
        loc(s, "浏览网页和预览应用。", "Browse web pages and preview apps."),
        open_label.clone(),
        t,
        k,
        move |s: &mut AppState, tx: &mut Tx| {
            if let Some(url) = browser_url_click.as_deref() {
                open_external_url(url, tx);
                let notice = loc(
                    s,
                    &format!("已在外部浏览器打开 {}", url),
                    &format!("Opened in browser: {}", url),
                );
                s.push_ui_notice(notice);
            } else {
                let notice = loc(
                    s,
                    "独立模式使用 Chrome 扩展或外部浏览器；请在上方输入网址后打开。",
                    "Standalone mode uses the Chrome extension or external browser; enter a URL above to open it.",
                );
                s.push_ui_notice(notice);
            }
        },
    ));
    content = content.child(launcher_entry_row(
        "side-launcher-terminal",
        &icons::TERMINAL,
        loc(s, "终端", "Terminal"),
        loc(
            s,
            "运行命令和查看输出。",
            "Run commands and inspect output.",
        ),
        open_label.clone(),
        t,
        k,
        |s: &mut AppState, _tx: &mut Tx| {
            s.open_or_focus_side_tab(SideTabKind::Terminal, None, None);
        },
    ));
    content = content.child(launcher_entry_row(
        "side-launcher-review",
        &icons::FILE_DIFF,
        loc(s, "审查", "Review"),
        loc(s, "查看代码变更与差异。", "Review code changes and diffs."),
        open_label,
        t,
        k,
        |s: &mut AppState, _tx: &mut Tx| {
            s.open_or_focus_side_tab(SideTabKind::Diff, None, None);
            ensure_side_tab_data(s, SideTabKind::Diff);
        },
    ));

    col()
        .key("side-launcher-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(content)
        .scroll_bar(k)
        .on_layout_tx(|s: &mut AppState, _rect: [f32; 4], tx: &mut Tx| {
            let Some(root) = workspace_root(s) else {
                return;
            };
            let requested =
                s.m3.data
                    .get("sideLauncherFilesRoot")
                    .and_then(Value::as_str)
                    .map(str::to_string);
            if requested.as_deref() != Some(root.as_str())
                && s.files.entries.is_empty()
                && !s.files.loading
            {
                s.m3.data.insert(
                    "sideLauncherFilesRoot".to_string(),
                    Value::String(root.clone()),
                );
                let include_hidden = s.files.show_hidden;
                let _ = s.request_files_list(&root, include_hidden);
                tx.instant();
            }
        })
}

fn sub_header(t: &ZCodeTokens, key: &'static str) -> El {
    row()
        .key(key)
        .w_full()
        .h(t.preview_header_height)
        .shrink()
        .items_center()
        .px(12.0)
        .gap(8.0)
        .fill(t.surface)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
}

// ── File tab ────────────────────────────────────────────────────────────────

fn sync_file_tree(s: &AppState, root: &str) {
    let current = s.files.current_path.clone();
    let entries = s.files.entries.clone();
    let can_store = !s.files.loading && s.files.error.is_none();
    FILE_TREE_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.root != root {
            cache.root = root.to_string();
            cache.listings.clear();
        }
        if can_store {
            if let Some(current) = current {
                cache.listings.insert(current, entries);
            }
        }
    });
}

fn collect_file_rows(
    cache: &FileTreeCache,
    dir: &str,
    depth: usize,
    expanded_dirs: &HashSet<String>,
    out: &mut Vec<FileTreeRow>,
) {
    if depth > 8 {
        return;
    }
    let Some(entries) = cache.listings.get(dir) else {
        return;
    };
    for entry in entries {
        let is_dir = entry.is_dir();
        let expanded = is_dir && expanded_dirs.contains(&entry.path);
        out.push(FileTreeRow {
            entry: entry.clone(),
            depth,
            expanded,
        });
        if expanded {
            collect_file_rows(cache, &entry.path, depth + 1, expanded_dirs, out);
        }
    }
}

fn file_tab(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let root = workspace_root(s)
        .or_else(|| s.files.current_path.clone())
        .unwrap_or_default();
    let rows = if root.is_empty() {
        Vec::new()
    } else {
        sync_file_tree(s, &root);
        FILE_TREE_CACHE.with(|cell| {
            let cache = cell.borrow();
            let mut rows = Vec::new();
            collect_file_rows(&cache, &root, 0, &s.files.expanded_dirs, &mut rows);
            rows
        })
    };
    let root_label = if root.is_empty() {
        loc(s, "未选择工作区", "No workspace selected")
    } else {
        root.clone()
    };
    let mut head = sub_header(t, "file-tab-header")
        .child(icons::icon_el(&icons::FOLDER, 14.0, t.foreground_subtle))
        .child(
            text(root_label)
                .font(ty.sm_medium)
                .color(t.foreground)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    if s.files.loading {
        head = head.child(
            row()
                .key("file-tab-loading")
                .gap(6.0)
                .items_center()
                .child(loader_el(k, t.foreground_subtle, 14.0))
                .child(
                    text(s.tr("common.loading"))
                        .font(ty.xs)
                        .color(t.foreground_subtle),
                ),
        );
    }
    if !root.is_empty() {
        head = head.child(action_icon_button(
            "file-new-file",
            &icons::FILE_PLUS,
            loc(s, "新建文件", "New file"),
            true,
            t,
            k,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.start_new_entry(false);
                tx.focus_when_shown("file-new-entry-input", false);
            },
        ));
        head = head.child(action_icon_button(
            "file-new-dir",
            &icons::FOLDER_PLUS,
            loc(s, "新建文件夹", "New folder"),
            true,
            t,
            k,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.start_new_entry(true);
                tx.focus_when_shown("file-new-entry-input", false);
            },
        ));
    }
    head = head.child(ghost_icon(
        "file-tab-refresh",
        &icons::REFRESH_CW,
        loc(s, "刷新文件列表", "Refresh files"),
        t,
        k,
        |s: &mut AppState| {
            let target = workspace_root(s).or_else(|| s.files.current_path.clone());
            if let Some(target) = target {
                FILE_TREE_CACHE.with(|cell| {
                    let mut cache = cell.borrow_mut();
                    let root_listing = cache.listings.get(&target).cloned();
                    cache.listings.clear();
                    if let Some(listing) = root_listing {
                        cache.listings.insert(target.clone(), listing);
                    }
                });
                let include_hidden = s.files.show_hidden;
                let _ = s.request_files_list(&target, include_hidden);
            }
        },
    ));

    let search_active = !s.project_search_query.text.trim().is_empty();
    let body = if search_active {
        project_search_results_view(s, t, k)
    } else if root.is_empty() {
        empty_state(
            t,
            &icons::FOLDER_OPEN,
            loc(s, "未选择工作区", "No workspace selected"),
            loc(
                s,
                "打开一个项目后在此浏览工作区文件",
                "Open a project to browse workspace files here",
            ),
        )
    } else if rows.is_empty() && s.files.loading {
        hint_block(t, s.tr("common.loading"), t.foreground_subtle)
    } else if let Some(err) = s.files.error.as_ref().filter(|e| !e.trim().is_empty()) {
        if rows.is_empty() {
            hint_block(t, err.clone(), t.destructive)
        } else {
            let mut list = col().key("file-list").w_full().padding(6.0).gap(1.0);
            list = list.child(hint_block(t, err.clone(), t.destructive));
            for row in rows {
                list = list.child(file_row(row, s, t, k));
            }
            col()
                .key("file-list-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(list)
                .scroll_bar(k)
        }
    } else if rows.is_empty() {
        col().w_full().grow(1.0).min_h(0.0).child(empty_state(
            t,
            &icons::FOLDER_OPEN,
            loc(s, "目录为空", "This folder is empty"),
            loc(
                s,
                "点击右上角刷新按钮加载工作区文件",
                "Use the refresh button to load workspace files",
            ),
        ))
    } else {
        let mut list = col().key("file-list").w_full().padding(6.0).gap(1.0);
        for row in rows {
            list = list.child(file_row(row, s, t, k));
        }
        col()
            .key("file-list-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .child(list)
            .scroll_bar(k)
    };

    let mut root_el = col()
        .key("preview-file-tab")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(head)
        .child(project_search_bar(s, t, k));
    if let Some(is_dir) = s.new_entry_is_dir {
        root_el = root_el.child(file_new_entry_bar(s, is_dir, t, k));
    }
    root_el.child(body)
}

fn project_search_bar(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let input = TextInput::new(&s.project_search_query)
        .plain()
        .width(None)
        .placeholder(loc(s, "项目搜索…", "Search project…"))
        .text_style(t.typography().sm)
        .on_edit(|s: &mut AppState| &mut s.project_search_query)
        .on_change(|s: &mut AppState, _tx: &mut Tx| {
            let query = s.project_search_query.text.trim().to_string();
            s.request_files_search_text(&query);
        })
        .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                s.clear_project_search();
                tx.instant();
                tx.focus_when_shown("composer-input", false);
                return true;
            }
            false
        })
        .build(k)
        .key("project-search-input");
    let mut field = row()
        .key("project-search-input-shell")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(30.0)
        .items_center()
        .gap(6.0)
        .px(8.0)
        .radius(8.0)
        .border(0.5, t.input_border)
        .fill(t.input)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .clip_x()
        .child(icons::icon_el(&icons::SEARCH, 14.0, t.foreground_subtle))
        .child(
            row()
                .key("project-search-input-slot")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_center()
                .clip_x()
                .child(input),
        );
    if s.project_search_loading {
        field = field.child(loader_el(k, t.foreground_subtle, 14.0));
    } else if !s.project_search_query.text.trim().is_empty() {
        let clear = el()
            .key("project-search-clear")
            .size(20.0, 20.0)
            .radius(5.0)
            .center()
            .fill(Color::TRANSPARENT)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(loc(s, "清除搜索", "Clear search"))
            .cursor(Cursor::Pointer)
            .hover_fill(t.hover)
            .press_fill(t.selected)
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.clear_project_search();
            })
            .child(
                rune::icon(&icons::X, 12.0)
                    .color(t.foreground_subtle)
                    .a11y_hidden(),
            );
        field = field.child(k.apply_interaction_motion(clear));
    }
    row()
        .key("project-search-bar")
        .w_full()
        .px(8.0)
        .py(5.0)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(field)
}

fn project_search_results_view(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    if s.project_search_results.is_empty() {
        if s.project_search_loading {
            return col()
                .key("project-search-state")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .items_center()
                .justify_center()
                .gap(8.0)
                .child(loader_el(k, t.foreground_subtle, 18.0))
                .child(
                    text(loc(s, "正在搜索…", "Searching…"))
                        .font(ty.sm)
                        .color(t.foreground_subtle),
                );
        }
        return col()
            .key("project-search-state")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .justify_center()
            .gap(8.0)
            .child(icons::icon_el(&icons::SEARCH, 20.0, t.foreground_subtlest))
            .child(
                text(loc(s, "没有匹配结果", "No matches"))
                    .font(ty.sm)
                    .color(t.foreground_subtle),
            );
    }
    let mut list = col()
        .key("project-search-results")
        .w_full()
        .padding(6.0)
        .gap(1.0);
    for (idx, m) in s.project_search_results.iter().enumerate() {
        let open_target = if !m.path.trim().is_empty() {
            m.path.clone()
        } else {
            m.relative_path.clone()
        };
        let rel = if !m.relative_path.trim().is_empty() {
            m.relative_path.clone()
        } else {
            m.path.clone()
        };
        let line = m.line;
        let snippet = m.text.trim().to_string();
        let item = row()
            .key(format!("project-search-result-{}-{}:{}", idx, rel, line))
            .w_full()
            .px(8.0)
            .py(4.0)
            .gap(6.0)
            .items_center()
            .radius(6.0)
            .fill(Color::TRANSPARENT)
            .hover(t.hover)
            .press(t.selected)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(format!("{}:{}", rel, line))
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                let target = resolve_target(s, &open_target);
                let _ = s.open_preview_file(&target);
                s.open_or_focus_side_tab(SideTabKind::Preview, None, None);
            })
            .child(icons::icon_el(&icons::FILE_CODE, 12.0, t.foreground_subtle))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(1.0)
                    .child(
                        row()
                            .w_full()
                            .gap(4.0)
                            .items_center()
                            .child(
                                text(rel)
                                    .font(ty.sm)
                                    .color(t.foreground)
                                    .truncate()
                                    .grow(1.0)
                                    .shrink()
                                    .min_w(0.0),
                            )
                            .child(
                                text(format!(":{}", line))
                                    .font(ty.mono_sm)
                                    .color(t.foreground_subtle),
                            ),
                    )
                    .child(
                        text(snippet)
                            .font(ty.mono_sm)
                            .color(t.foreground_subtle)
                            .truncate()
                            .w_full(),
                    ),
            );
        list = list.child(k.apply_interaction_motion(item));
    }
    col()
        .key("project-search-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(list)
        .scroll_bar(k)
}

fn file_new_entry_bar(s: &AppState, is_dir: bool, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let can_submit = !s.new_entry_name.text.trim().is_empty();
    let placeholder = if is_dir {
        loc(s, "文件夹名…", "Folder name…")
    } else {
        loc(s, "文件名…", "File name…")
    };
    let entry_glyph: &'static Icon = if is_dir { &icons::FOLDER } else { &icons::FILE };
    let target_prefix = s
        .new_entry_target_dir
        .as_deref()
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
        .map(|dir| {
            let name = basename(dir.trim_end_matches(['/', '\\']));
            if name.trim().is_empty() {
                format!("{}/", dir.trim_end_matches('/'))
            } else {
                format!("{}/", name)
            }
        });
    let input = TextInput::new(&s.new_entry_name)
        .plain()
        .width(None)
        .autofocus()
        .placeholder(placeholder)
        .text_style(ty.sm)
        .on_edit(|s: &mut AppState| &mut s.new_entry_name)
        .on_submit(|s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.submit_new_entry();
        })
        .on_key_preview(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                s.cancel_new_entry();
                tx.instant();
                return true;
            }
            false
        })
        .build(k)
        .key("file-new-entry-input");
    let confirm = row()
        .key("file-new-entry-confirm")
        .h(26.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .radius(6.0)
        .fill(if can_submit { t.brand } else { t.secondary })
        .hover(if can_submit {
            t.background.alpha(0.16)
        } else {
            Color::TRANSPARENT
        })
        .press(t.selected)
        .focusable(can_submit)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(loc(s, "创建", "Create"))
        .cursor(if can_submit {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if !s.new_entry_name.text.trim().is_empty() {
                tx.instant();
                s.submit_new_entry();
            }
        })
        .child(icons::icon_el(
            &icons::CHECK,
            12.0,
            if can_submit {
                t.primary_foreground
            } else {
                t.foreground_subtle
            },
        ))
        .child(
            text(loc(s, "创建", "Create"))
                .font(ty.xs_medium)
                .color(if can_submit {
                    t.primary_foreground
                } else {
                    t.foreground_subtle
                }),
        );
    let cancel = el()
        .key("file-new-entry-cancel")
        .size(26.0, 26.0)
        .radius(6.0)
        .center()
        .fill(Color::TRANSPARENT)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(loc(s, "取消", "Cancel"))
        .cursor(Cursor::Pointer)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.cancel_new_entry();
        })
        .child(
            rune::icon(&icons::X, 14.0)
                .color(t.foreground_subtle)
                .a11y_hidden(),
        );
    let mut confirm = confirm;
    if !can_submit {
        confirm = confirm.opacity(0.55);
    }
    let mut slot = row()
        .key("file-new-entry-slot")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(28.0)
        .items_center()
        .gap(4.0)
        .px(8.0)
        .radius(6.0)
        .border(0.5, t.input_border)
        .fill(t.input)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .clip_x();
    if let Some(prefix) = target_prefix {
        slot = slot.child(
            text(prefix)
                .font(ty.xs)
                .color(t.foreground_subtle)
                .truncate()
                .max_w(96.0),
        );
    }
    slot = slot.child(
        row()
            .key("file-new-entry-input-slot")
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .items_center()
            .clip_x()
            .child(input),
    );
    row()
        .key("file-new-entry-bar")
        .w_full()
        .px(8.0)
        .py(5.0)
        .gap(6.0)
        .items_center()
        .fill(t.surface)
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(icons::icon_el(entry_glyph, 14.0, t.foreground_subtle))
        .child(slot)
        .child(k.apply_interaction_motion(confirm))
        .child(k.apply_interaction_motion(cancel))
}

fn file_row(tree_row: FileTreeRow, s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let FileTreeRow {
        entry,
        depth,
        expanded,
    } = tree_row;
    let is_dir = entry.is_dir();
    let path = entry.path.clone();
    let name = entry.name.clone();
    let icon = if is_dir {
        if expanded {
            &icons::FOLDER_OPEN
        } else {
            &icons::FOLDER
        }
    } else {
        file_icon(&name)
    };
    let dir_base = path.trim_end_matches(['/', '\\']);
    let is_descendant = |sel: &str| {
        sel.strip_prefix(dir_base)
            .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('\\'))
    };
    let has_selected_descendant = is_dir
        && (s.files.selected_path.as_deref().is_some_and(is_descendant)
            || s.preview.path.as_deref().is_some_and(is_descendant));
    let selected = s.preview.path.as_deref() == Some(path.as_str())
        || s.files.selected_path.as_deref() == Some(path.as_str())
        || has_selected_descendant;
    let indent = depth as f32 * 14.0;
    let main_path = path.clone();
    let main = row()
        .key(format!("file-main-{}", path))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .items_center()
        .gap(6.0)
        .pl(indent)
        .pr(4.0)
        .radius(6.0)
        .fill(Color::TRANSPARENT)
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(name.clone())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            if is_dir {
                let now_expanded = s.files.toggle_dir(&main_path);
                if now_expanded {
                    let include_hidden = s.files.show_hidden;
                    let _ = s.request_files_list(&main_path, include_hidden);
                }
            } else {
                let _ = s.open_preview_file(&main_path);
                s.open_or_focus_side_tab(SideTabKind::Preview, None, None);
            }
        })
        .child(if is_dir {
            icons::icon_el(
                if expanded {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                12.0,
                t.foreground_subtlest,
            )
        } else {
            el().w(12.0)
        })
        .child(icons::icon_el(icon, 14.0, t.foreground_subtle))
        .child(
            text(name)
                .font(ty.base)
                .color(if selected {
                    t.foreground
                } else {
                    t.foreground_subtle
                })
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    let main = k.apply_interaction_motion(main);
    let reveal_path = path.clone();
    let reveal = compact_action(
        format!("file-reveal-{}", path),
        &icons::FOLDER_OPEN,
        loc(s, "在文件管理器中显示", "Reveal in file manager"),
        t,
        k,
        move |_s: &mut AppState| {
            let _ = rune::reveal_path(reveal_path.as_str());
        },
    )
    .group_opacity(0.0, 1.0);
    let open_path_value = path.clone();
    let open = compact_action(
        format!("file-open-{}", path),
        &icons::EXTERNAL_LINK,
        loc(s, "用系统应用打开", "Open in default app"),
        t,
        k,
        move |_s: &mut AppState| {
            let _ = rune::open_path(open_path_value.as_str());
        },
    )
    .group_opacity(0.0, 1.0);
    let confirming = s.delete_file_confirm.as_deref() == Some(path.as_str());
    let delete = if confirming {
        let del_path = path.clone();
        let button = row()
            .key(format!("file-delete-confirm-{}", path))
            .h(24.0)
            .px(6.0)
            .gap(3.0)
            .items_center()
            .radius(6.0)
            .fill(t.destructive_surface)
            .hover(t.hover)
            .press(t.selected)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(loc(s, "确认删除", "Confirm delete"))
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.request_file_delete(&del_path);
            })
            .child(icons::icon_el(&icons::TRASH_2, 12.0, t.destructive))
            .child(
                text(loc(s, "确认", "Confirm"))
                    .font(ty.xs_medium)
                    .color(t.destructive),
            );
        k.apply_interaction_motion(button)
    } else {
        let del_path = path.clone();
        compact_action_tx(
            format!("file-delete-{}", path),
            &icons::TRASH_2,
            loc(s, "删除", "Delete"),
            t,
            k,
            move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.delete_file_confirm = Some(del_path.clone());
            },
        )
        .group_opacity(0.0, 1.0)
    };

    row()
        .key(format!("file-entry-{}", path))
        .w_full()
        .h(28.0)
        .gap(2.0)
        .items_center()
        .radius(6.0)
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover_group()
        .child(main)
        .child(reveal)
        .child(open)
        .child(delete)
}

// ── Preview tab ─────────────────────────────────────────────────────────────

fn external_open_button(s: &AppState, t: &ZCodeTokens, k: &Kit, path: &str) -> El {
    let enabled = !path.trim().is_empty();
    let label_full = loc(s, "外部打开", "Open externally");
    let owned = path.to_string();
    let mut button = el()
        .key("preview-open-external")
        .size(28.0, 28.0)
        .radius(8.0)
        .center()
        .fill(Color::TRANSPARENT)
        .hover(if enabled { t.hover } else { Color::TRANSPARENT })
        .press(if enabled {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .focusable(enabled)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label_full)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .on_press(move |_s: &mut AppState| {
            if enabled {
                let _ = rune::open_path(owned.as_str());
            }
        })
        .child(
            rune::icon(&icons::EXTERNAL_LINK, 16.0)
                .color(t.foreground_subtle)
                .a11y_hidden(),
        );
    if !enabled {
        button = button.opacity(0.35);
    }
    k.apply_interaction_motion(button)
}

fn preview_error_state(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    err: &str,
    path: &str,
    external_target: &str,
) -> El {
    let ty = t.typography();
    let mut card = col()
        .key("preview-error-card")
        .w_full()
        .max_w(430.0)
        .items_center()
        .gap(8.0)
        .padding(20.0)
        .radius(16.0)
        .fill(t.surface)
        .border(0.5, t.border)
        .child(icons::icon_el(&icons::TRIANGLE_ALERT, 30.0, t.destructive))
        .child(
            text(loc(s, "无法预览此文件", "Could not preview this file"))
                .font(ty.lg)
                .color(t.foreground),
        )
        .child(
            text(err.to_string())
                .font(ty.sm)
                .color(t.foreground_subtle)
                .wrap()
                .max_w_full(),
        );
    if !path.trim().is_empty() {
        card = card.child(
            text(path.to_string())
                .font(ty.xs)
                .color(t.foreground_subtle)
                .wrap_anywhere()
                .max_w(380.0),
        );
        let target = external_target.to_string();
        let enabled = !target.trim().is_empty();
        card = card.child(preview_action_button(
            "preview-error-open-external",
            loc(s, "用系统应用打开", "Open in default app"),
            &icons::EXTERNAL_LINK,
            true,
            enabled,
            t,
            k,
            move |_s: &mut AppState| {
                if !target.trim().is_empty() {
                    let _ = rune::open_path(target.as_str());
                }
            },
        ));
    }
    col()
        .key("preview-error-state")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .justify_center()
        .padding(20.0)
        .child(card)
}

fn preview_tab(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let file = s.preview.file.as_ref().or(s.files.preview.as_ref());
    let path = s
        .preview
        .path
        .clone()
        .or_else(|| file.map(|f| f.path.clone()))
        .or_else(|| s.files.current_path.clone());
    let shown_path = path.clone().unwrap_or_default();
    let name = basename(&shown_path).trim().to_string();
    let name = if name.is_empty() {
        loc(s, "预览", "Preview")
    } else {
        name
    };
    let kind = s.preview.preview_kind().unwrap_or_else(|| {
        if file.is_some_and(|f| f.is_binary) {
            "binary".to_string()
        } else if is_markdown(&shown_path) {
            "markdown".to_string()
        } else if is_svg_path(&shown_path) {
            "svg".to_string()
        } else {
            "text".to_string()
        }
    });
    let media_kind = super::media_preview::is_video_path(&shown_path)
        || super::media_preview::is_audio_path(&shown_path);
    let delimited_kind = super::table_preview::is_delimited_path(&shown_path);
    let html_kind = super::html_preview::is_html_path(&shown_path);
    let editable = matches!(kind.as_str(), "text" | "html")
        && !media_kind
        && !delimited_kind
        && file.is_some();
    let edit_content = file.map(|f| f.content.clone()).unwrap_or_default();
    let meta_local_path = s
        .preview
        .meta
        .as_ref()
        .and_then(|meta| meta.local_path.clone())
        .filter(|p| !p.trim().is_empty());
    let external_target = resolve_target(
        s,
        &meta_local_path
            .clone()
            .or_else(|| {
                file.map(|f| f.path.clone())
                    .filter(|p| !p.trim().is_empty())
            })
            .or_else(|| path.clone())
            .unwrap_or_default(),
    );
    let resolved_path = if external_target.trim().is_empty() {
        shown_path.clone()
    } else {
        external_target.clone()
    };
    let mime = s
        .preview
        .meta
        .as_ref()
        .and_then(|meta| meta.mime_type.clone())
        .filter(|m| !m.trim().is_empty());
    let wrap = s.preview.wrap;
    let wrap_label = s.tr("codeViewer.wrapLines");
    let highlight_line = s.preview_highlight_line;

    let mut head = sub_header(t, "preview-header")
        .child(icons::icon_el(&icons::FILE_TEXT, 14.0, t.foreground_subtle))
        .child(
            text(name)
                .font(ty.base_medium)
                .color(t.foreground)
                .truncate()
                .shrink()
                .max_w(150.0),
        )
        .child(
            text(path.clone().unwrap_or_default())
                .font(ty.xs)
                .color(t.foreground_subtle)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    if let Some(line) = highlight_line {
        let badge = row()
            .key("preview-highlight-badge")
            .h(22.0)
            .px(6.0)
            .gap(4.0)
            .items_center()
            .radius(6.0)
            .fill(t.accent)
            .hover(t.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(loc(s, "清除行高亮", "Clear line highlight"))
            .on_press(|s: &mut AppState| {
                s.clear_preview_highlight();
            })
            .child(
                text(format!("Ln {}", line))
                    .font(ty.xs_medium)
                    .color(t.interaction_ask_foreground),
            )
            .child(
                rune::icon(&icons::X, 10.0)
                    .color(t.interaction_ask_foreground)
                    .a11y_hidden(),
            );
        head = head.child(k.apply_interaction_motion(badge));
    }
    if delimited_kind && s.table_raw_mode {
        head = head.child(header_action_button(
            "table-view-toggle",
            Some(&icons::TABLE),
            loc(s, "表格视图", "Table view"),
            false,
            true,
            t,
            k,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.table_raw_mode = false;
            },
        ));
    }
    if html_kind && s.html_raw_mode && !s.file_edit_mode {
        head = head.child(header_action_button(
            "html-view-toggle",
            Some(&icons::EYE),
            loc(s, "预览", "Preview"),
            false,
            true,
            t,
            k,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.html_raw_mode = false;
            },
        ));
    }
    if editable {
        if s.file_edit_mode {
            if s.file_dirty {
                head = head.child(
                    el().key("preview-dirty-dot")
                        .size(6.0, 6.0)
                        .radius(3.0)
                        .fill(t.warning)
                        .transition(Transition::none()),
                );
            }
            let save_label = loc(s, "保存", "Save");
            let saving = s.file_saving;
            let mut save = row()
                .key("preview-save-button")
                .h(28.0)
                .px(8.0)
                .gap(4.0)
                .items_center()
                .radius(8.0)
                .fill(t.selected)
                .hover(t.hover)
                .press(t.selected)
                .focusable(!saving)
                .focus_ring(2.0, 1.0, t.border_focus)
                .role("button")
                .label(save_label.clone())
                .cursor(if saving {
                    Cursor::Default
                } else {
                    Cursor::Pointer
                })
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    if !s.file_saving {
                        tx.instant();
                        let _ = s.save_active_file();
                    }
                })
                .child(if saving {
                    loader_el(k, t.foreground_subtle, 14.0)
                } else {
                    icons::icon_el(&icons::SAVE, 14.0, t.foreground)
                })
                .child(text(save_label).font(ty.sm_medium).color(t.foreground));
            if saving {
                save = save.opacity(0.75);
            }
            head = head.child(k.apply_interaction_motion(save));
            head = head.child(header_action_button(
                "preview-cancel-edit",
                None,
                loc(s, "取消", "Cancel"),
                false,
                !saving,
                t,
                k,
                |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    s.cancel_file_edit_mode();
                },
            ));
        } else {
            let edit_content = edit_content.clone();
            head = head.child(header_action_button(
                "preview-edit-button",
                Some(&icons::PENCIL),
                loc(s, "编辑", "Edit"),
                false,
                true,
                t,
                k,
                move |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    s.enter_file_edit_mode(&edit_content);
                    tx.focus_when_shown("preview-file-editor", false);
                },
            ));
        }
    }
    head = head.child(external_open_button(s, t, k, &external_target));
    if (kind == "markdown" || kind == "text" || (kind == "html" && s.html_raw_mode))
        && !s.file_edit_mode
        && !media_kind
    {
        let wrap_button = el()
            .key("preview-wrap-toggle")
            .size(28.0, 28.0)
            .radius(8.0)
            .center()
            .fill(if wrap { t.selected } else { Color::TRANSPARENT })
            .hover(if wrap { Color::TRANSPARENT } else { t.hover })
            .press(t.selected)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(wrap_label)
            .on_press(|s: &mut AppState| {
                s.preview.toggle_wrap();
            })
            .child(
                rune::icon(&WRAP_TEXT_ICON, 16.0)
                    .color(if wrap {
                        t.foreground
                    } else {
                        t.foreground_subtle
                    })
                    .a11y_hidden(),
            );
        head = head.child(k.apply_interaction_motion(wrap_button));
    }

    let body = if s.preview.loading {
        loading_state(
            t,
            k,
            s.tr("codeViewer.loadingFile"),
            loc(s, "正在读取文件内容", "Reading file contents"),
        )
    } else if let Some(err) = s.preview.error.as_ref().filter(|e| !e.trim().is_empty()) {
        preview_error_state(
            s,
            t,
            k,
            err,
            path.as_deref().unwrap_or(""),
            &external_target,
        )
    } else if file.is_none() && s.preview.path.is_some() {
        loading_state(
            t,
            k,
            s.tr("codeViewer.loadingFile"),
            loc(s, "正在读取文件内容", "Reading file contents"),
        )
    } else if super::pdf_preview::is_pdf_path(&resolved_path) {
        super::pdf_preview::view(s, &resolved_path, t, k)
    } else if super::office_preview::is_office_path(&resolved_path) {
        super::office_preview::view(s, &resolved_path, t, k)
    } else if let Some(file) = file {
        if s.file_edit_mode && editable {
            editor_body(s, t, k)
        } else if media_kind {
            let media_path = if external_target.trim().is_empty() {
                shown_path.clone()
            } else {
                external_target.clone()
            };
            super::media_preview::view(s, &media_path, t, k)
        } else if delimited_kind && !s.table_raw_mode {
            super::table_preview::view(s, &shown_path, &file.content, t, k)
        } else if delimited_kind && s.table_raw_mode {
            code_body(
                s,
                t,
                k,
                &file.content,
                &shown_path,
                wrap,
                highlight_line,
                file.truncated,
            )
        } else if html_kind && !s.html_raw_mode && !s.file_edit_mode {
            super::html_preview::view(s, &shown_path, &file.content, t, k)
        } else if html_kind && s.html_raw_mode && !s.file_edit_mode {
            code_body(
                s,
                t,
                k,
                &file.content,
                &shown_path,
                wrap,
                highlight_line,
                file.truncated,
            )
        } else {
            match kind.as_str() {
                "markdown" => markdown_body(&file.content, wrap, t, k),
                "image" | "svg" => {
                    let decode_path = resolve_target(
                        s,
                        &meta_local_path.clone().unwrap_or_else(|| file.path.clone()),
                    );
                    image_body(
                        s,
                        t,
                        k,
                        &kind,
                        &decode_path,
                        mime.as_deref(),
                        &external_target,
                    )
                }
                "pdf" | "office" | "html" | "media" | "binary" => external_preview_card(
                    s,
                    t,
                    k,
                    &kind,
                    &external_target,
                    mime.as_deref(),
                    file.total_bytes,
                ),
                _ => code_body(
                    s,
                    t,
                    k,
                    &file.content,
                    &shown_path,
                    wrap,
                    highlight_line,
                    file.truncated,
                ),
            }
        }
    } else {
        empty_state(
            t,
            &icons::FILE_TEXT,
            loc(s, "还没有打开的文件", "No file open yet"),
            loc(
                s,
                "在文件标签页选择文件以查看预览",
                "Pick a file in the File tab to preview it",
            ),
        )
    };

    col()
        .key("preview-preview-tab")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(head)
        .child(body)
}

fn markdown_body(content: &str, wrap: bool, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let projection = preprocess_markdown(content);
    let mut inner = col()
        .key("markdown-preview-content")
        .w_full()
        .padding(16.0)
        .gap(10.0);
    if !projection.code_comments.is_empty() {
        let mut comments = col().key("markdown-code-comments").w_full().gap(6.0);
        comments = comments.child(
            row()
                .gap(6.0)
                .items_center()
                .child(icons::icon_el(&icons::FILE_CODE, 14.0, t.foreground_subtle))
                .child(
                    text(format!(
                        "Code comments · {}",
                        projection.code_comments.len()
                    ))
                    .font(ty.sm_medium)
                    .color(t.foreground_subtle),
                ),
        );
        for (idx, comment) in projection.code_comments.iter().enumerate() {
            let location = match (comment.start_line, comment.end_line) {
                (Some(start), Some(end)) if end > start => {
                    format!("{}:{}-{}", comment.file, start, end)
                }
                (Some(start), _) => format!("{}:{}", comment.file, start),
                _ => comment.file.clone(),
            };
            let mut title_row = row().w_full().gap(6.0).items_center().child(
                text(comment.title.clone())
                    .font(ty.sm_medium)
                    .color(t.foreground)
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            );
            if let Some(priority) = comment.priority {
                title_row = title_row.child(pill_text(&format!("P{}", priority), t));
            }
            let card = col()
                .key(format!("code-comment-{}", idx))
                .w_full()
                .gap(3.0)
                .padding(8.0)
                .radius(8.0)
                .fill(t.surface)
                .border(0.5, t.border)
                .child(title_row)
                .child(
                    text(comment.body.clone())
                        .font(ty.sm)
                        .color(t.foreground_subtle)
                        .wrap(),
                )
                .child(
                    text(location)
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .truncate()
                        .w_full(),
                );
            comments = comments.child(card);
        }
        inner = inner.child(comments);
    }
    inner = inner.child(
        Markdown::new(projection.visible_text)
            .key("preview-markdown")
            .selectable(true)
            .wrap_code(wrap)
            .wrap_anywhere(wrap)
            .build(k),
    );
    col()
        .key("preview-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(inner)
        .scroll_bar(k)
}

fn decode_image_cached(
    path: &str,
    svg: bool,
    mime: Option<&str>,
) -> Result<(u32, u32, rune::Pixels), String> {
    if path.trim().is_empty() {
        return Err("image path is empty".to_string());
    }
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("not a regular file".to_string());
    }
    if meta.len() > 16 * 1024 * 1024 {
        return Err(format!("file is too large ({} bytes)", meta.len()));
    }
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| {
            time.duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|d| d.as_nanos())
        })
        .unwrap_or(0);
    let is_svg =
        svg || is_svg_path(path) || mime.is_some_and(|m| m.to_ascii_lowercase().contains("svg"));
    let key = format!(
        "{}|{}|{}|{}",
        path,
        meta.len(),
        modified,
        if is_svg { "svg" } else { "raster" }
    );
    if let Some(hit) = IMAGE_CACHE.with(|cell| cell.borrow().get(&key).cloned()) {
        return hit;
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let decoded = if is_svg {
        rune::image::svg_rgba_with_options(&bytes, &rune::image::SvgRasterOptions::new(1600))
            .map_err(|e| e.to_string())
    } else {
        let limits = rune::image::ImageLimits::new()
            .with_max_alloc(64 * 1024 * 1024)
            .with_max_pixels(32_000_000);
        rune::image::raster_rgba_contain(&bytes, 1600, 1600, limits).map_err(|e| e.to_string())
    };
    let result = decoded.map(|(w, h, rgba)| (w, h, rune::Pixels::from_rgba(w, h, rgba)));
    IMAGE_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.len() >= 8 {
            cache.clear();
        }
        cache.insert(key, result.clone());
    });
    result
}

fn image_body(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    kind: &str,
    decode_path: &str,
    mime: Option<&str>,
    external_target: &str,
) -> El {
    let ty = t.typography();
    match decode_image_cached(decode_path, kind == "svg", mime) {
        Ok((width, height, pixels)) => {
            let display_height = (height as f32).clamp(96.0, 360.0);
            let mut info = row().w_full().items_center().gap(6.0).child(
                text(format!("{} × {} px", width, height))
                    .font(ty.sm)
                    .color(t.foreground_subtle),
            );
            if let Some(mime) = mime.filter(|m| !m.trim().is_empty()) {
                info = info.child(pill_text(mime, t));
            }
            if let Ok(meta) = std::fs::metadata(decode_path) {
                info = info.child(pill_text(&format_bytes(meta.len()), t));
            }
            col()
                .key("preview-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(
                    col().w_full().padding(16.0).gap(10.0).child(info).child(
                        row()
                            .w_full()
                            .padding(12.0)
                            .radius(12.0)
                            .fill(t.background)
                            .border(0.5, t.border)
                            .child(
                                el().key("preview-image")
                                    .w_full()
                                    .h(display_height)
                                    .pixels_fit(&pixels, SurfaceFit::Fit),
                            ),
                    ),
                )
                .scroll_bar(k)
        }
        Err(reason) => preview_card(
            s,
            t,
            k,
            &icons::IMAGE,
            loc(s, "无法显示图片预览", "Image preview unavailable"),
            loc(
                s,
                "未能在本地解码该图片，可尝试用系统应用打开。",
                "This image could not be decoded locally. Try opening it in your system app.",
            ),
            Some(reason),
            external_target,
            mime,
            0,
        ),
    }
}

fn external_preview_card(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    kind: &str,
    path: &str,
    mime: Option<&str>,
    total_bytes: u64,
) -> El {
    let (glyph, title) = match kind {
        "pdf" => (&icons::FILE_TEXT, loc(s, "PDF 文档", "PDF document")),
        "office" => (&icons::FILE, loc(s, "Office 文档", "Office document")),
        "html" => (&icons::GLOBE, loc(s, "HTML 页面", "HTML page")),
        "media" => (&icons::IMAGE, loc(s, "媒体文件", "Media file")),
        _ => (&icons::FILE, loc(s, "二进制文件", "Binary file")),
    };
    preview_card(
        s,
        t,
        k,
        glyph,
        title,
        loc(
            s,
            "主程序不常驻 Chromium 或 LibreOffice；需要时交给系统默认应用按需打开。",
            "The app keeps no Chromium or LibreOffice resident; open on demand with the system default app.",
        ),
        None,
        path,
        mime,
        total_bytes,
    )
}

#[allow(clippy::too_many_arguments)]
fn preview_card(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    glyph: &'static Icon,
    title: String,
    message: String,
    detail: Option<String>,
    path: &str,
    mime: Option<&str>,
    total_bytes: u64,
) -> El {
    let ty = t.typography();
    let mut card = col()
        .w_full()
        .max_w(430.0)
        .items_center()
        .gap(8.0)
        .padding(20.0)
        .radius(16.0)
        .fill(t.surface)
        .border(0.5, t.border)
        .child(icons::icon_el(glyph, 32.0, t.foreground_subtle))
        .child(text(title).font(ty.lg).color(t.foreground));
    if !path.trim().is_empty() {
        card = card.child(
            text(basename(path))
                .font(ty.sm_medium)
                .color(t.foreground_subtle)
                .truncate()
                .max_w(360.0),
        );
    }
    card = card.child(text(message).font(ty.sm).color(t.foreground_subtle).wrap());
    if let Some(detail) = detail.filter(|d| !d.trim().is_empty()) {
        card = card.child(
            text(detail)
                .font(ty.xs)
                .color(t.destructive)
                .wrap_anywhere(),
        );
    }
    let mut meta_line = row().items_center().gap(6.0);
    if let Some(mime) = mime.filter(|m| !m.trim().is_empty()) {
        meta_line = meta_line.child(pill_text(mime, t));
    }
    if total_bytes > 0 {
        meta_line = meta_line.child(pill_text(&format_bytes(total_bytes), t));
    }
    let has_meta = mime.is_some_and(|m| !m.trim().is_empty()) || total_bytes > 0;
    if has_meta {
        card = card.child(meta_line);
    }
    let target = path.to_string();
    card = card.child(preview_action_button(
        "preview-card-open-external",
        loc(s, "用系统应用打开", "Open in default app"),
        &icons::EXTERNAL_LINK,
        true,
        !target.trim().is_empty(),
        t,
        k,
        move |_s: &mut AppState| {
            if !target.trim().is_empty() {
                let _ = rune::open_path(target.as_str());
            }
        },
    ));
    if !path.trim().is_empty() {
        card = card.child(
            text(path.to_string())
                .font(ty.xs)
                .color(t.foreground_subtle)
                .wrap_anywhere(),
        );
    }
    col()
        .key("preview-external-card")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .justify_center()
        .padding(20.0)
        .child(card)
}

fn code_body(
    s: &AppState,
    t: &ZCodeTokens,
    k: &Kit,
    content: &str,
    shown_path: &str,
    wrap: bool,
    highlight_line: Option<usize>,
    truncated: bool,
) -> El {
    let ty = t.typography();
    if content.trim().is_empty() && !truncated {
        return empty_state(
            t,
            &icons::FILE_TEXT,
            loc(s, "空文件", "Empty file"),
            loc(
                s,
                "这个文件没有可显示的内容",
                "This file has no content to display",
            ),
        );
    }
    let mut stack = if wrap {
        col().w_full()
    } else {
        col().shrink_by(0.0)
    };
    if truncated {
        stack = stack.child(
            row()
                .w_full()
                .px(12.0)
                .py(6.0)
                .gap(6.0)
                .items_center()
                .fill(t.warning_surface)
                .child(icons::icon_el(&icons::TRIANGLE_ALERT, 14.0, t.warning))
                .child(
                    text(s.tr("codeViewer.partialPreview"))
                        .font(ty.sm)
                        .color(t.warning)
                        .wrap(),
                ),
        );
    }
    let active_line = highlight_line.map(|line| line.saturating_sub(1));
    let mut code_font = ty.mono;
    code_font.size = s.settings.code_font_size.clamp(10.0, 20.0);
    code_font.line_height = code_font.size * 1.55;
    let viewer = CodeView::new(content)
        .key("preview-code")
        .language(language_for(shown_path))
        .plain()
        .internal_scroll(false)
        .line_numbers(s.settings.code_line_numbers)
        .selectable(true)
        .active_line(active_line)
        .wrap(wrap)
        .wrap_anywhere(wrap)
        .style(code_font)
        .build(k);
    let pane = if wrap {
        col().w_full().padding(12.0)
    } else {
        col().shrink_by(0.0).padding(12.0)
    };
    stack = stack.child(pane.child(viewer));
    let vertical = ScrollBarStyle::from_kit(k);
    let horizontal = ScrollBarStyle::from_kit(k).always_visible().horizontal();
    let mut scroll = col()
        .key("preview-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll_xy()
        .child(stack)
        .scroll_bars_xy_styled(vertical, horizontal);
    if !wrap {
        scroll = scroll.scroll_fade(ScrollFade::strength(24.0).end_only());
    }
    scroll
}

fn editor_body(s: &AppState, _t: &ZCodeTokens, k: &Kit) -> El {
    let editor = TextArea::new(&s.file_editor)
        .plain()
        .width(None)
        .auto_grow(8, 32)
        .scroll_bar_styled(ScrollBarStyle::from_kit(k).always_visible())
        .scroll_fade(ScrollFade::strength(16.0).end_only())
        .label(loc(s, "编辑文件内容", "Edit file contents"))
        .on_edit(|s: &mut AppState| &mut s.file_editor)
        .on_change(|s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.file_dirty = true;
        })
        .build(k)
        .key("preview-file-editor");
    col()
        .key("preview-editor-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(12.0)
        .child(editor)
}

// ── Diff tab ────────────────────────────────────────────────────────────────

fn value_str(item: &Value, keys: &[&str]) -> String {
    for key in keys {
        if let Some(value) = item.get(*key).and_then(Value::as_str) {
            if !value.is_empty() {
                return value.to_string();
            }
        }
    }
    String::new()
}

fn section_label(t: &ZCodeTokens, label: String, count: usize) -> El {
    let ty = t.typography();
    row()
        .w_full()
        .px(8.0)
        .pt(6.0)
        .pb(2.0)
        .gap(6.0)
        .items_center()
        .child(text(label).font(ty.sm_medium).color(t.foreground_subtle))
        .child(
            row()
                .h(18.0)
                .px(5.0)
                .items_center()
                .radius(4.0)
                .fill(t.surface)
                .child(
                    text(count.to_string())
                        .font(ty.xs)
                        .color(t.foreground_subtle),
                ),
        )
}

fn stage_action_button(
    key: String,
    glyph: &'static Icon,
    label: String,
    staged_action: bool,
    path: String,
    t: &ZCodeTokens,
    k: &Kit,
) -> El {
    let button = el()
        .key(key)
        .size(26.0, 26.0)
        .radius(6.0)
        .center()
        .fill(t.surface)
        .border(0.5, t.border)
        .hover_fill(t.hover)
        .press_fill(t.selected)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut AppState| {
            if let Some(ws) = workspace_root(s) {
                if staged_action {
                    let _ = s.request_git_unstage(&ws, vec![path.clone()]);
                } else {
                    let _ = s.request_git_stage(&ws, vec![path.clone()]);
                }
            }
        })
        .child(
            rune::icon(glyph, 14.0)
                .color(t.foreground_subtle)
                .a11y_hidden(),
        );
    k.apply_interaction_motion(button)
}

fn change_row(item: &Value, staged_group: bool, s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let rel = value_str(item, &["workspaceRelativePath", "repoRelativePath", "path"]);
    let abs = value_str(item, &["path", "workspaceRelativePath", "repoRelativePath"]);
    let open_path = if abs.is_empty() {
        rel.clone()
    } else {
        abs.clone()
    };
    let git_path = if abs.is_empty() {
        rel.clone()
    } else {
        abs.clone()
    };
    let kind = value_str(item, &["kind"]);
    let added = item.get("added").and_then(Value::as_i64).unwrap_or(0);
    let removed = item.get("removed").and_then(Value::as_i64).unwrap_or(0);
    let (letter, color) = match kind.as_str() {
        "modified" | "changed" => ("M", t.git_modified),
        "added" => ("A", t.git_added),
        "deleted" => ("D", t.git_deleted),
        "renamed" => ("R", t.git_renamed),
        "untracked" => ("U", t.git_untracked),
        "conflicted" => ("!", t.destructive),
        _ => ("M", t.git_modified),
    };
    let selected = s
        .git
        .selected_path
        .as_deref()
        .is_some_and(|p| p == abs.as_str() || p == rel.as_str())
        || s.preview
            .path
            .as_deref()
            .is_some_and(|p| p == abs.as_str() || p == rel.as_str());
    let source: &'static str = if staged_group { "staged" } else { "unstaged" };
    let display_path = if rel.is_empty() {
        abs.clone()
    } else {
        rel.clone()
    };

    let mut main = row()
        .key(format!("git-change-main-{}-{}", source, display_path))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .min_h(28.0)
        .px(6.0)
        .py(3.0)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .fill(Color::TRANSPARENT)
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(display_path.clone())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            if open_path.is_empty() {
                return;
            }
            let Some(ws) = workspace_root(s) else {
                return;
            };
            s.preview.open_diff(open_path.clone());
            let _ = s.request_git_diff(&ws, &open_path, Some(staged_group), Some(source));
            s.open_or_focus_side_tab(SideTabKind::Diff, None, None);
        })
        .child(text(letter).font(ty.mono_sm).color(color).w(14.0))
        .child(
            text(display_path.clone())
                .font(ty.sm)
                .color(if selected {
                    t.foreground
                } else {
                    t.foreground_subtle
                })
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    if added > 0 {
        main = main.child(
            text(format!("+{}", added))
                .font(ty.mono_sm)
                .color(t.diff_added),
        );
    }
    if removed > 0 {
        main = main.child(
            text(format!("-{}", removed))
                .font(ty.mono_sm)
                .color(t.diff_removed),
        );
    }
    let main = k.apply_interaction_motion(main);
    let action = if staged_group {
        stage_action_button(
            format!("git-unstage-{}", display_path),
            &icons::MINUS,
            loc(s, "取消暂存", "Unstage"),
            true,
            git_path,
            t,
            k,
        )
    } else {
        stage_action_button(
            format!("git-stage-{}", display_path),
            &icons::PLUS,
            loc(s, "暂存", "Stage"),
            false,
            git_path,
            t,
            k,
        )
    };

    row()
        .key(format!("git-change-{}-{}", source, display_path))
        .w_full()
        .min_h(28.0)
        .gap(4.0)
        .items_center()
        .radius(6.0)
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .child(main)
        .child(action)
}

fn branch_trigger(s: &AppState, t: &ZCodeTokens, open: bool, k: &Kit) -> El {
    let ty = t.typography();
    let current = s
        .git
        .current_branch
        .clone()
        .or_else(|| s.git.branch_name().map(|b| b.to_string()))
        .filter(|b| !b.trim().is_empty())
        .unwrap_or_else(|| loc(s, "无分支", "No branch"));
    let trigger = row()
        .key("diff-branch-trigger")
        .h(28.0)
        .px(8.0)
        .gap(5.0)
        .items_center()
        .radius(8.0)
        .fill(if open { t.selected } else { t.surface })
        .border(0.5, t.border)
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(loc(s, "切换分支", "Switch branch"))
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.close_all_popovers_except("diff-branch");
            s.diff_branch_menu_open = !s.diff_branch_menu_open;
            if s.diff_branch_menu_open {
                if let Some(ws) = workspace_root(s) {
                    let _ = s.request_git_branches(&ws);
                }
            }
            tx.instant();
        })
        .child(icons::icon_el(
            &icons::GIT_BRANCH,
            14.0,
            t.foreground_subtle,
        ))
        .child(
            text(current)
                .font(ty.sm_medium)
                .color(t.foreground)
                .truncate()
                .max_w(120.0),
        )
        .child(icons::icon_el(
            if open {
                &icons::CHEVRON_UP
            } else {
                &icons::CHEVRON_DOWN
            },
            12.0,
            t.foreground_subtle,
        ));
    k.apply_interaction_motion(trigger)
}

fn branch_create_row(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let can_create = !s.new_branch_name.text.trim().is_empty();
    let input = TextInput::new(&s.new_branch_name)
        .plain()
        .width(None)
        .placeholder(loc(s, "新分支名…", "New branch name…"))
        .text_style(ty.sm)
        .on_edit(|s: &mut AppState| &mut s.new_branch_name)
        .on_submit(|s: &mut AppState, tx: &mut Tx| {
            let name = s.new_branch_name.text.trim().to_string();
            if !name.is_empty() {
                tx.instant();
                s.request_git_create_branch(&name);
            }
        })
        .build(k)
        .key("diff-new-branch-input");
    let mut add = el()
        .key("diff-new-branch-add")
        .size(28.0, 28.0)
        .radius(6.0)
        .center()
        .fill(t.surface)
        .border(0.5, t.border)
        .focusable(can_create)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(loc(s, "创建分支", "Create branch"))
        .cursor(if can_create {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .hover(if can_create {
            t.hover
        } else {
            Color::TRANSPARENT
        })
        .press(if can_create {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            let name = s.new_branch_name.text.trim().to_string();
            if !name.is_empty() {
                tx.instant();
                s.request_git_create_branch(&name);
            }
        })
        .child(icons::icon_el(
            &icons::PLUS,
            14.0,
            if can_create {
                t.foreground
            } else {
                t.foreground_subtle
            },
        ));
    if !can_create {
        add = add.opacity(0.45);
    }
    row()
        .key("diff-new-branch-row")
        .w_full()
        .px(4.0)
        .pt(4.0)
        .pb(2.0)
        .gap(4.0)
        .items_center()
        .child(
            row()
                .key("diff-new-branch-slot")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h(28.0)
                .items_center()
                .px(8.0)
                .radius(6.0)
                .border(0.5, t.input_border)
                .fill(t.input)
                .focus_visible_within_ring(2.0, 1.0, t.border_focus)
                .clip_x()
                .child(input),
        )
        .child(k.apply_interaction_motion(add))
}

fn branch_menu_list(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let mut list = col()
        .key("diff-branch-menu")
        .w_full()
        .padding(4.0)
        .gap(1.0)
        .child(branch_create_row(s, t, k));
    if s.git.branches.is_empty() {
        list = list.child(
            row()
                .key("diff-branch-loading")
                .w_full()
                .px(8.0)
                .py(8.0)
                .gap(6.0)
                .items_center()
                .child(loader_el(k, t.foreground_subtle, 14.0))
                .child(
                    text(loc(s, "正在加载分支…", "Loading branches…"))
                        .font(ty.sm)
                        .color(t.foreground_subtle),
                ),
        );
    } else {
        let current_name = s
            .git
            .current_branch
            .clone()
            .or_else(|| s.git.branch_name().map(|b| b.to_string()));
        for branch in &s.git.branches {
            let is_current =
                branch.current || current_name.as_deref() == Some(branch.name.as_str());
            let name = branch.name.clone();
            let mut details = String::new();
            if let Some(upstream) = branch.upstream.as_deref().filter(|u| !u.trim().is_empty()) {
                details.push_str(upstream);
            }
            if let Some(ahead) = branch.ahead.filter(|n| *n > 0) {
                details.push_str(&format!(" ↑{}", ahead));
            }
            if let Some(behind) = branch.behind.filter(|n| *n > 0) {
                details.push_str(&format!(" ↓{}", behind));
            }
            let mut branch_row = row()
                .key(format!("diff-branch-{}", name))
                .w_full()
                .h(28.0)
                .px(8.0)
                .gap(6.0)
                .items_center()
                .radius(6.0)
                .fill(if is_current {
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
                .label(name.clone())
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    tx.instant();
                    s.diff_branch_menu_open = false;
                    if let Some(ws) = workspace_root(s) {
                        let _ = s.request_git_switch_branch(&ws, &name);
                    }
                });
            if is_current {
                branch_row = branch_row.child(icons::icon_el(&icons::CHECK, 14.0, t.success));
            } else {
                branch_row = branch_row.child(el().w(14.0));
            }
            branch_row = branch_row.child(
                text(branch.name.clone())
                    .font(ty.sm_medium)
                    .color(count_color(is_current, t))
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            );
            if !details.is_empty() {
                branch_row = branch_row.child(
                    text(details)
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .truncate()
                        .max_w(120.0),
                );
            }
            list = list.child(k.apply_interaction_motion(branch_row));
        }
    }
    list
}

pub fn push_overlays(
    s: &AppState,
    _cx: &mut Cx<AppState>,
    t: &ZCodeTokens,
    k: &Kit,
    layer: &mut Vec<El>,
) {
    if !s.diff_branch_menu_open {
        return;
    }
    let body = col()
        .key("diff-branch-scroll")
        .w_full()
        .max_h(240.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(branch_menu_list(s, t, k))
        .scroll_bar(k);
    Popover::new("diff-branch-popover")
        .anchor_key("diff-branch-trigger")
        .open(s.diff_branch_menu_open)
        .placement(Placement::BottomStart)
        .gutter(6.0)
        .width(240.0)
        .padding(6.0)
        .close_on_escape(true)
        .on_close(|s: &mut AppState| s.diff_branch_menu_open = false)
        .child(body)
        .build_overlay(k, layer);
}

fn count_color(selected: bool, t: &ZCodeTokens) -> Color {
    if selected {
        t.foreground
    } else {
        t.foreground_subtle
    }
}

fn split_toggle_buttons(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let mut group = row()
        .key("diff-mode-toggle")
        .gap(2.0)
        .padding(2.0)
        .radius(8.0)
        .fill(t.background);
    for (label_en, label_zh, value) in [("Unified", "统一", false), ("Split", "分栏", true)] {
        let selected = s.diff_split == value;
        let label = loc(s, label_zh, label_en);
        let mut button = row()
            .key(format!("diff-mode-{}", label_en.to_ascii_lowercase()))
            .h(24.0)
            .px(8.0)
            .items_center()
            .radius(6.0)
            .fill(Color::TRANSPARENT)
            .hover(if selected {
                Color::TRANSPARENT
            } else {
                t.hover
            })
            .press(t.selected)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, t.border_focus)
            .role("button")
            .label(label.clone())
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                if s.diff_split != value {
                    let _ = s.toggle_diff_split();
                }
            });
        if selected {
            button = button.child(
                el().key(format!("diff-mode-pill-{}", label_en.to_ascii_lowercase()))
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .radius(6.0)
                    .fill(t.secondary)
                    .matched("diff-mode-pill")
                    .matched_in_place(),
            );
        }
        button = button.child(
            text(label)
                .font(if selected { ty.sm_medium } else { ty.sm })
                .color(if selected {
                    t.foreground
                } else {
                    t.foreground_subtle
                }),
        );
        group = group.child(k.apply_interaction_motion(button));
    }
    group
}

fn submit_commit(s: &mut AppState) {
    let message = s.commit_message_text().trim().to_string();
    if message.is_empty() {
        return;
    }
    let Some(ws) = workspace_root(s) else {
        return;
    };
    let _ = s.request_git_commit(&ws, &message);
}

fn submit_commit_and_push(s: &mut AppState) {
    let message = s.commit_message_text().trim().to_string();
    if message.is_empty() {
        return;
    }
    let Some(ws) = workspace_root(s) else {
        return;
    };
    // 复用现有 state.rs 的 git RPC：commit 请求先入队，再发 push；bridge 按序处理。
    let _ = s.request_git_commit(&ws, &message);
    s.request_git_push();
}

fn commit_box(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let input = row()
        .key("git-commit-input")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(30.0)
        .items_center()
        .px(8.0)
        .radius(8.0)
        .border(0.5, t.input_border)
        .fill(t.input)
        .focus_visible_within_ring(2.0, 1.0, t.border_focus)
        .child(
            TextInput::new(&s.commit_message)
                .plain()
                .width(None)
                .placeholder(loc(s, "提交信息…", "Commit message…"))
                .text_style(ty.sm)
                .on_edit(|s: &mut AppState| &mut s.commit_message)
                .on_submit(|s: &mut AppState, _tx: &mut Tx| submit_commit(s))
                .build(k),
        );
    let can_commit = !s.commit_message_text().trim().is_empty();
    let label = loc(s, "提交", "Commit");
    let mut button = row()
        .key("git-commit-submit")
        .h(28.0)
        .px(10.0)
        .gap(5.0)
        .items_center()
        .justify_center()
        .radius(8.0)
        .fill(if can_commit { t.brand } else { t.secondary })
        .hover(if can_commit {
            t.background.alpha(0.16)
        } else {
            t.hover
        })
        .press(t.selected)
        .focusable(can_commit)
        .role("button")
        .label(label.clone())
        .cursor(if can_commit {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .focus_ring(2.0, 1.0, t.border_focus)
        .on_press(move |s: &mut AppState| {
            if !s.commit_message_text().trim().is_empty() {
                submit_commit(s);
            }
        })
        .child(icons::icon_el(
            &icons::CHECK,
            12.0,
            if can_commit {
                t.primary_foreground
            } else {
                t.foreground_subtle
            },
        ))
        .child(text(label).font(ty.sm_medium).color(if can_commit {
            t.primary_foreground
        } else {
            t.foreground_subtle
        }));
    if !can_commit {
        button = button.opacity(0.55);
    }
    let button = k.apply_interaction_motion(button);
    let push_label = loc(s, "提交并推送", "Commit + Push");
    let mut push_button = row()
        .key("git-commit-push")
        .h(28.0)
        .px(10.0)
        .gap(5.0)
        .shrink_by(0.0)
        .items_center()
        .justify_center()
        .radius(8.0)
        .fill(Color::TRANSPARENT)
        .border(1.0, t.border)
        .hover(if can_commit {
            t.hover
        } else {
            Color::TRANSPARENT
        })
        .press(t.selected)
        .focusable(can_commit)
        .role("button")
        .label(push_label.clone())
        .cursor(if can_commit {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .focus_ring(2.0, 1.0, t.border_focus)
        .on_press(move |s: &mut AppState| {
            if !s.commit_message_text().trim().is_empty() {
                submit_commit_and_push(s);
            }
        })
        .child(icons::icon_el(
            &icons::UPLOAD,
            12.0,
            if can_commit {
                t.foreground
            } else {
                t.foreground_subtle
            },
        ))
        .child(text(push_label).font(ty.sm_medium).color(if can_commit {
            t.foreground
        } else {
            t.foreground_subtle
        }));
    if !can_commit {
        push_button = push_button.opacity(0.55);
    }
    let push_button = k.apply_interaction_motion(push_button);
    row()
        .key("git-commit-box")
        .w_full()
        .px(10.0)
        .py(6.0)
        .gap(6.0)
        .items_center()
        .border_sides([0.5, 0.0, 0.0, 0.0], t.border)
        .child(input)
        .child(button)
        .child(push_button)
}

fn parsed_diff(s: &AppState) -> Option<(String, Vec<FileDiff>)> {
    let diff = s.preview.diff.as_ref().or(s.git.diff.as_ref())?;
    let mut files = diff.patch.as_deref().map(parse_diff).unwrap_or_default();
    if files.is_empty() {
        if let (Some(before), Some(after)) = (
            diff.before_content.as_deref(),
            diff.after_content.as_deref(),
        ) {
            if before != after {
                files = vec![FileDiff::from_texts(diff.path.clone(), before, after)];
            }
        }
    }
    Some((diff.path.clone(), files))
}

fn diff_line_number(number: Option<u32>, width: f32, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    row().w(width).justify_end().child(
        text(number.map(|n| n.to_string()).unwrap_or_default())
            .font(ty.mono_sm)
            .color(t.foreground_subtle),
    )
}

fn unified_line_row(key: String, line: &rune_kit::diff::Line, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let (fill, color, prefix) = match line.kind {
        LineKind::Context => (None, t.foreground, " "),
        LineKind::Added => (Some(t.success_surface), t.diff_added, "+"),
        LineKind::Removed => (Some(t.destructive_surface), t.diff_removed, "-"),
    };
    let mut row_el = row()
        .key(key)
        .w_full()
        .min_h(18.0)
        .px(6.0)
        .py(1.0)
        .gap(4.0)
        .items_start();
    if let Some(bg) = fill {
        row_el = row_el.fill(bg);
    }
    row_el
        .child(diff_line_number(line.old, 30.0, t))
        .child(diff_line_number(line.new, 30.0, t))
        .child(
            text(prefix.to_string())
                .font(ty.mono_sm)
                .color(color)
                .w(10.0),
        )
        .child(
            text(line.text.clone())
                .font(ty.mono_sm)
                .color(color)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap_anywhere(),
        )
}

fn hunk_header_row(key: String, hunk: &rune_kit::diff::Hunk, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let mut header = format!(
        "@@ -{},{} +{},{} @@",
        hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
    );
    if !hunk.section.trim().is_empty() {
        header.push(' ');
        header.push_str(&hunk.section);
    }
    row()
        .key(key)
        .w_full()
        .px(8.0)
        .py(2.0)
        .fill(t.surface)
        .child(
            text(header)
                .font(ty.mono_sm)
                .color(t.foreground_subtle)
                .wrap_anywhere(),
        )
}

fn diff_file_header(key: String, file: &FileDiff, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let mut header = row()
        .key(key)
        .w_full()
        .px(8.0)
        .py(4.0)
        .gap(6.0)
        .items_center()
        .fill(t.background)
        .child(icons::icon_el(&icons::FILE_CODE, 14.0, t.foreground_subtle))
        .child(
            text(file.path().to_string())
                .font(ty.sm_medium)
                .color(t.foreground)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    if file.binary {
        header = header.child(pill_text("binary", t));
    }
    let additions = file.additions();
    let deletions = file.deletions();
    if additions > 0 {
        header = header.child(
            text(format!("+{}", additions))
                .font(ty.mono_sm)
                .color(t.diff_added),
        );
    }
    if deletions > 0 {
        header = header.child(
            text(format!("-{}", deletions))
                .font(ty.mono_sm)
                .color(t.diff_removed),
        );
    }
    header
}

fn render_unified_file(index: usize, file: &FileDiff, t: &ZCodeTokens) -> El {
    let mut col_el = col()
        .key(format!("diff-file-unified-{}", index))
        .w_full()
        .radius(8.0)
        .border(0.5, t.border)
        .clip_rounded(8.0)
        .child(diff_file_header(
            format!("diff-file-header-u-{}", index),
            file,
            t,
        ));
    if file.hunks.is_empty() && file.binary {
        col_el = col_el.child(hint_block(
            t,
            "Binary diff".to_string(),
            t.foreground_subtle,
        ));
    }
    for (hi, hunk) in file.hunks.iter().enumerate() {
        col_el = col_el.child(hunk_header_row(
            format!("udiff-hunk-{}-{}", index, hi),
            hunk,
            t,
        ));
        for (li, line) in hunk.lines.iter().enumerate() {
            col_el = col_el.child(unified_line_row(
                format!("udiff-{}-{}-{}", index, hi, li),
                line,
                t,
            ));
        }
    }
    col_el
}

fn split_cell(
    key_prefix: &str,
    line: Option<&rune_kit::diff::Line>,
    old_side: bool,
    t: &ZCodeTokens,
) -> El {
    let ty = t.typography();
    let (fill, color, prefix) = match line {
        None => (Some(t.panel), t.foreground_subtle, ""),
        Some(line) => match line.kind {
            LineKind::Context => (None, t.foreground, " "),
            LineKind::Added => (Some(t.success_surface), t.diff_added, "+"),
            LineKind::Removed => (Some(t.destructive_surface), t.diff_removed, "-"),
        },
    };
    let number = line.and_then(|line| if old_side { line.old } else { line.new });
    let mut cell = row()
        .key(format!(
            "{}-{}",
            key_prefix,
            if old_side { "old" } else { "new" }
        ))
        .w_frac(0.5)
        .min_w(0.0)
        .min_h(18.0)
        .px(4.0)
        .py(1.0)
        .gap(4.0)
        .items_start();
    if old_side {
        cell = cell.border_sides([0.0, 1.0, 0.0, 0.0], t.border);
    }
    if let Some(bg) = fill {
        cell = cell.fill(bg);
    }
    cell = cell.child(diff_line_number(number, 28.0, t));
    if line.is_some() {
        cell = cell
            .child(
                text(prefix.to_string())
                    .font(ty.mono_sm)
                    .color(color)
                    .w(10.0),
            )
            .child(
                text(line.map(|l| l.text.clone()).unwrap_or_default())
                    .font(ty.mono_sm)
                    .color(color)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .wrap_anywhere(),
            );
    } else {
        cell = cell.child(el().w(10.0)).child(el().grow(1.0));
    }
    cell
}

fn render_split_file(index: usize, file: &FileDiff, t: &ZCodeTokens) -> El {
    let mut col_el = col()
        .key(format!("diff-file-split-{}", index))
        .w_full()
        .radius(8.0)
        .border(0.5, t.border)
        .clip_rounded(8.0)
        .child(diff_file_header(
            format!("diff-file-header-s-{}", index),
            file,
            t,
        ));
    for (hi, hunk) in file.hunks.iter().enumerate() {
        col_el = col_el.child(hunk_header_row(
            format!("sdiff-hunk-{}-{}", index, hi),
            hunk,
            t,
        ));
        for (ri, split) in hunk.split_rows().enumerate() {
            let (left, right): (Option<&rune_kit::diff::Line>, Option<&rune_kit::diff::Line>) =
                match split {
                    SplitRow::Line(i) => {
                        let line = hunk.lines.get(i);
                        match line.map(|line| line.kind) {
                            Some(LineKind::Removed) => (line, None),
                            Some(LineKind::Added) => (None, line),
                            _ => (line, line),
                        }
                    }
                    SplitRow::Pair { del, add } => (hunk.lines.get(del), hunk.lines.get(add)),
                };
            let key = format!("sdiff-{}-{}-{}", index, hi, ri);
            col_el = col_el.child(
                row()
                    .key(key.clone())
                    .w_full()
                    .items_stretch()
                    .child(split_cell(&key, left, true, t))
                    .child(split_cell(&key, right, false, t)),
            );
        }
    }
    col_el
}

fn diff_empty_state(s: &AppState, t: &ZCodeTokens) -> El {
    let ty = t.typography();
    let has_status = s.git.status.is_some();
    let (glyph, title, detail) = if !has_status {
        (
            &icons::GIT_BRANCH,
            loc(s, "尚未加载 Git 状态", "Git status not loaded yet"),
            loc(
                s,
                "点击右上角刷新按钮加载分支与变更",
                "Use the refresh button to load branches and changes",
            ),
        )
    } else if s.git.change_count() == (0, 0) {
        (
            &icons::CHECK,
            loc(s, "工作区干净", "Working tree clean"),
            loc(s, "没有未提交的变更", "No uncommitted changes"),
        )
    } else {
        (
            &icons::GIT_BRANCH,
            loc(s, "选择变更查看差异", "Select a change to view its diff"),
            loc(
                s,
                "点击上方已暂存或未暂存条目加载对应 unified / split 差异",
                "Pick a Staged or Unstaged entry above to load its unified / split diff",
            ),
        )
    };
    col()
        .key("diff-empty")
        .w_full()
        .min_h(200.0)
        .grow(1.0)
        .items_center()
        .justify_center()
        .gap(8.0)
        .padding(24.0)
        .child(icons::icon_el(glyph, 28.0, t.foreground_subtlest))
        .child(text(title).font(ty.base_medium).color(t.foreground_subtle))
        .child(text(detail).font(ty.sm).color(t.foreground_subtle).wrap())
}

fn diff_view_area(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let mut body = col().key("diff-view-body").w_full().padding(8.0).gap(8.0);
    if s.preview.loading {
        body = body.child(
            row()
                .key("diff-loading")
                .w_full()
                .px(12.0)
                .py(4.0)
                .gap(8.0)
                .items_center()
                .child(loader_el(k, t.foreground_subtle, 14.0))
                .child(
                    text(s.tr("common.loading"))
                        .font(ty.sm)
                        .color(t.foreground_subtle),
                ),
        );
    } else if let Some(err) = s.preview.error.as_ref().filter(|e| !e.trim().is_empty()) {
        body = body.child(hint_block(t, err.clone(), t.destructive));
    } else if let Some((_, files)) = parsed_diff(s) {
        if files.is_empty() {
            body = body.child(diff_empty_state(s, t));
        } else {
            for (index, file) in files.iter().enumerate() {
                body = body.child(if s.diff_split {
                    render_split_file(index, file, t)
                } else {
                    render_unified_file(index, file, t)
                });
            }
        }
    } else {
        body = body.child(diff_empty_state(s, t));
    }
    col()
        .key("diff-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(body)
        .scroll_bar(k)
}

fn git_actions_bar(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let enabled = s.git_busy.is_none();
    let mut bar = row()
        .key("git-actions-bar")
        .w_full()
        .px(8.0)
        .py(4.0)
        .gap(2.0)
        .items_center()
        .border_sides([0.0, 0.0, 0.5, 0.0], t.border)
        .child(action_icon_button(
            "git-fetch",
            &icons::REFRESH_CW,
            loc(s, "获取远程更新", "Fetch"),
            enabled,
            t,
            k,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.request_git_fetch();
            },
        ))
        .child(action_icon_button(
            "git-pull",
            &icons::ARROW_DOWN_TO_LINE,
            loc(s, "拉取", "Pull"),
            enabled,
            t,
            k,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.request_git_pull();
            },
        ))
        .child(action_icon_button(
            "git-push",
            &icons::UPLOAD,
            loc(s, "推送", "Push"),
            enabled,
            t,
            k,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.request_git_push();
            },
        ))
        .child(action_icon_button(
            "git-stash",
            &icons::ARCHIVE_BOX,
            loc(s, "暂存改动到 Stash", "Stash changes"),
            enabled,
            t,
            k,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.request_git_stash(None);
            },
        ))
        .child(action_icon_button(
            "git-stash-pop",
            &icons::ROTATE_CCW,
            loc(s, "弹出最近 Stash", "Pop stash"),
            enabled,
            t,
            k,
            |s: &mut AppState, tx: &mut Tx| {
                tx.instant();
                s.request_git_stash_pop();
            },
        ));
    if let Some(busy) = s.git_busy.as_deref() {
        let label = if busy.trim().is_empty() {
            loc(s, "处理中…", "Working…")
        } else {
            busy.to_string()
        };
        bar = bar.child(rune::spacer()).child(
            row()
                .key("git-busy")
                .gap(5.0)
                .items_center()
                .child(loader_el(k, t.foreground_subtle, 14.0))
                .child(
                    text(label)
                        .font(ty.xs)
                        .color(t.foreground_subtle)
                        .truncate()
                        .max_w(120.0),
                ),
        );
    }
    bar
}

fn git_log_section(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let open = s.git_log_open;
    let title = loc(s, "提交历史 (Log)", "Commit history (Log)");
    let header = row()
        .key("git-log-toggle")
        .w_full()
        .px(12.0)
        .py(6.0)
        .gap(6.0)
        .items_center()
        .hover(t.hover)
        .press(t.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, t.border_focus)
        .role("button")
        .label(title.clone())
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            tx.instant();
            s.toggle_git_log();
        })
        .child(icons::icon_el(
            if open {
                &icons::CHEVRON_DOWN
            } else {
                &icons::CHEVRON_RIGHT
            },
            12.0,
            t.foreground_subtle,
        ))
        .child(icons::icon_el(&icons::CLOCK, 14.0, t.foreground_subtle))
        .child(
            text(title)
                .font(ty.sm_medium)
                .color(t.foreground)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            text(format!("{}", s.git_log.len()))
                .font(ty.xs)
                .color(t.foreground_subtle),
        );
    let mut section = col()
        .key("git-log-section")
        .w_full()
        .shrink()
        .min_h(0.0)
        .border_sides([0.5, 0.0, 0.0, 0.0], t.border)
        .child(k.apply_interaction_motion(header));
    if open {
        let mut list = col().key("git-log-list").w_full().px(8.0).pb(6.0).gap(1.0);
        if s.git_log.is_empty() {
            list = list.child(
                row().w_full().px(4.0).py(6.0).child(
                    text(loc(s, "暂无提交历史", "No commits yet"))
                        .font(ty.sm)
                        .color(t.foreground_subtle),
                ),
            );
        } else {
            for (idx, commit) in s.git_log.iter().take(30).enumerate() {
                let hash = if commit.short_hash.trim().is_empty() {
                    commit.hash.as_str()
                } else {
                    commit.short_hash.as_str()
                };
                let meta = match (
                    commit.author.trim().is_empty(),
                    commit.date.trim().is_empty(),
                ) {
                    (true, true) => String::new(),
                    (false, true) => commit.author.clone(),
                    (true, false) => commit.date.clone(),
                    (false, false) => format!("{} · {}", commit.author, commit.date),
                };
                let mut line = row()
                    .key(format!("git-log-{}-{}", idx, hash))
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .py(2.0)
                    .child(
                        text(hash.to_string())
                            .font(ty.mono_sm)
                            .color(t.foreground_subtle),
                    )
                    .child(
                        text(commit.subject.clone())
                            .font(ty.sm)
                            .color(t.foreground)
                            .truncate()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    );
                if !meta.is_empty() {
                    line = line.child(
                        text(meta)
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .truncate()
                            .max_w(150.0),
                    );
                }
                list = list.child(line);
            }
        }
        section = section.child(
            col()
                .key("git-log-scroll")
                .w_full()
                .max_h(150.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(list)
                .scroll_bar(k),
        );
    }
    section
}

fn diff_tab(s: &AppState, t: &ZCodeTokens, k: &Kit) -> El {
    let ty = t.typography();
    let menu_open = s.diff_branch_menu_open;
    let (unstaged_count, staged_count) = s.git.change_count();
    let mut added_total = 0i64;
    let mut removed_total = 0i64;
    if let Some(status) = &s.git.status {
        for item in status.unstaged.iter().chain(status.staged.iter()) {
            added_total += item.get("added").and_then(Value::as_i64).unwrap_or(0);
            removed_total += item.get("removed").and_then(Value::as_i64).unwrap_or(0);
        }
    }
    let mut head = sub_header(t, "diff-tab-header").child(branch_trigger(s, t, menu_open, k));
    if added_total > 0 {
        head = head.child(
            text(format!("+{}", added_total))
                .key("diff-total-added")
                .font(ty.mono_sm)
                .color(t.diff_added),
        );
    }
    if removed_total > 0 {
        head = head.child(
            text(format!("-{}", removed_total))
                .key("diff-total-removed")
                .font(ty.mono_sm)
                .color(t.diff_removed),
        );
    }
    head = head
        .child(rune::spacer().key("diff-header-spacer"))
        .child(split_toggle_buttons(s, t, k))
        .child(ghost_icon(
            "diff-tab-refresh",
            &icons::REFRESH_CW,
            loc(s, "刷新 Git 状态与分支", "Refresh git status and branches"),
            t,
            k,
            |s: &mut AppState| {
                if let Some(root) = workspace_root(s) {
                    let _ = s.request_git_status(&root);
                    let _ = s.request_git_branches(&root);
                }
            },
        ));

    let mut root = col()
        .key("preview-diff-tab")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(head)
        .child(git_actions_bar(s, t, k));

    let total_changes = unstaged_count + staged_count;
    let mut changes_list = col()
        .key("diff-changes-list")
        .w_full()
        .padding(4.0)
        .gap(1.0);
    if let Some(status) = &s.git.status {
        if !status.staged.is_empty() {
            changes_list = changes_list.child(section_label(
                t,
                loc(s, "已暂存", "Staged"),
                status.staged.len(),
            ));
            for item in &status.staged {
                changes_list = changes_list.child(change_row(item, true, s, t, k));
            }
        }
        if !status.unstaged.is_empty() {
            changes_list = changes_list.child(section_label(
                t,
                loc(s, "未暂存", "Unstaged"),
                status.unstaged.len(),
            ));
            for item in &status.unstaged {
                changes_list = changes_list.child(change_row(item, false, s, t, k));
            }
        }
        if total_changes == 0 {
            changes_list = changes_list.child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .px(8.0)
                    .py(8.0)
                    .child(icons::icon_el(&icons::CHECK, 14.0, t.success))
                    .child(
                        text(loc(s, "工作区干净，没有未提交的变更", "Working tree clean"))
                            .font(ty.sm)
                            .color(t.foreground_subtle),
                    ),
            );
        }
    } else {
        changes_list = changes_list.child(hint_block(
            t,
            loc(s, "点击刷新加载 Git 变更", "Refresh to load git changes"),
            t.foreground_subtle,
        ));
    }
    let sections = usize::from(staged_count > 0) + usize::from(unstaged_count > 0);
    let children = total_changes + sections;
    let mut changes_height = 8.0
        + sections as f32 * 27.0
        + total_changes as f32 * 30.0
        + children.saturating_sub(1) as f32;
    if children == 0 {
        changes_height = 48.0;
    }
    let changes_height = changes_height.clamp(48.0, 220.0);
    let changes_panel = col()
        .key("diff-changes")
        .w_full()
        .h(changes_height)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(changes_list)
        .scroll_bar(k);
    root = root.child(changes_panel).child(commit_box(s, t, k));
    if let Some(last) = &s.git.last_commit {
        let hash = last
            .hash
            .as_deref()
            .map(|h| h.chars().take(8).collect::<String>())
            .unwrap_or_default();
        let summary = last.summary.clone().unwrap_or_default();
        let line = if hash.is_empty() {
            summary
        } else if summary.is_empty() {
            hash
        } else {
            format!("{} · {}", hash, summary)
        };
        if !line.trim().is_empty() {
            root = root.child(
                row()
                    .key("diff-last-commit")
                    .w_full()
                    .px(12.0)
                    .py(3.0)
                    .child(
                        text(line)
                            .font(ty.xs)
                            .color(t.foreground_subtle)
                            .truncate()
                            .w_full(),
                    ),
            );
        }
    }
    root = root.child(git_log_section(s, t, k));
    root = root.child(diff_view_area(s, t, k));
    root
}

#[cfg(test)]
mod path_tests {
    use super::{is_abs_path_str, join_workspace_path};

    #[test]
    fn handles_windows_and_posix_paths() {
        assert!(is_abs_path_str("/tmp/a.xlsx"));
        assert!(is_abs_path_str(r"C:\zcode-rune-test\samples\sample.xlsx"));
        assert!(is_abs_path_str("C:/zcode-rune-test/samples/sample.xlsx"));
        assert!(is_abs_path_str(r"\\server\share\a.xlsx"));
        assert!(!is_abs_path_str(r"samples\sample.xlsx"));
        assert!(!is_abs_path_str("sample.xlsx"));
        assert_eq!(
            join_workspace_path(
                r"C:\zcode-rune-test\samples",
                r"C:\zcode-rune-test\samples\sample.xlsx"
            ),
            r"C:\zcode-rune-test\samples\sample.xlsx"
        );
        assert_eq!(
            join_workspace_path(r"C:\zcode-rune-test\samples", "sample.xlsx"),
            r"C:\zcode-rune-test\samples\sample.xlsx"
        );
        assert_eq!(
            join_workspace_path("/tmp/samples/", "sub/a.xlsx"),
            "/tmp/samples/sub/a.xlsx"
        );
    }
}
