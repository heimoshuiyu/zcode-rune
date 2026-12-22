//! ZCode Rune desktop entrypoint (Phase 1–3).
//!
//! Wires CLI/env bridge configuration (`--demo`, `--live`, `--no-bridge`,
//! `--demo-rate`, `--zcode-theme`, `--zcode-locale`, `--open-workspace`, ...),
//! the Rune `KitTheme`, bridge polling/waker, the full ZCode UI (`ui::root_view`),
//! headless scenes, deep links / opened files and global keyboard shortcuts.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

pub mod bridge;
pub mod i18n;
pub mod icons;
pub mod m3_state;
pub mod markdown_ext;
pub mod persist;
pub mod protocol;
pub mod scenes;
pub mod shortcuts;
pub mod state;
pub mod terminal;
pub mod theme;
pub mod ui;
pub mod vt;

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use rune::{App, AppHandle, AppSpec, Cx, El, Key, KeyEvent, PrewarmEffects, Titlebar, Tx, Waker};

use crate::bridge::BridgeConfig;
use crate::m3_state::{EcosystemModal, MainView, SettingsSection};
use crate::state::{AppState, BridgeStatus, PreviewTab, now_ms};
use serde_json::Value;

/// Last `auth_pending.authorizeUrl` handed to the system browser. `poll` runs on
/// every bridge wake/frame, so remembering the URL keeps a pending OAuth flow
/// from opening a new browser tab on each poll.
const APP_ID: &str = "ai.zcode.rune";

static LAST_OPENED_AUTH_URL: Mutex<Option<String>> = Mutex::new(None);
static APP_HANDLE: OnceLock<AppHandle<AppState>> = OnceLock::new();

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_console {
    use std::ffi::c_void;

    const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        #[link_name = "AttachConsole"]
        fn attach_console(dw_process_id: u32) -> i32;
        #[link_name = "GetStdHandle"]
        fn get_std_handle(n_std_handle: u32) -> *mut c_void;
        #[link_name = "SetStdHandle"]
        fn set_std_handle(n_std_handle: u32, h_handle: *mut c_void) -> i32;
    }

    pub fn attach_parent_console_for_cli() {
        // 双击启动（无 CLI 参数）保持无控制台；带 --tree/--snap/--help 等参数时附着父终端。
        if std::env::args_os().len() <= 1 {
            return;
        }
        // AttachConsole 会覆盖 PEB 的三个标准句柄槽；先保存调用方重定向的 stdout/stderr/stdin。
        let previous = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|which| {
            // SAFETY: GetStdHandle only reads this process's standard handle table.
            let handle = unsafe { get_std_handle(which) };
            let handle = if handle as isize == -1 {
                std::ptr::null_mut()
            } else {
                handle
            };
            (which, handle)
        });
        // SAFETY: AttachConsole(ATTACH_PARENT_PROCESS) takes no pointers and fails harmlessly when
        // the process was started without a parent console.
        if unsafe { attach_console(ATTACH_PARENT_PROCESS) } == 0 {
            return;
        }
        for (which, handle) in previous {
            if !handle.is_null() {
                // SAFETY: restore a caller-supplied redirected handle overwritten by AttachConsole.
                let _ = unsafe { set_std_handle(which, handle) };
            }
        }
    }
}

/// Restore the last persisted Rune window bounds (clamped to the desktop minimum
/// and a sane maximum) for AppSpec's initial window size.
fn initial_window_size() -> (f32, f32) {
    let Some(saved) = crate::persist::load().ok().flatten() else {
        return (1440.0, 900.0);
    };
    let width = if saved.window_width > 0.0 {
        saved.window_width.clamp(880.0, 3840.0)
    } else {
        1440.0
    };
    let height = if saved.window_height > 0.0 {
        saved.window_height.clamp(560.0, 2160.0)
    } else {
        900.0
    };
    (width, height)
}

fn init_state() -> AppState {
    let config = BridgeConfig::from_env_args();
    let mut state = AppState::from_config(&config);
    state.refresh_perf_stats();
    state.start_bridge(&config);
    if let Ok(mut last) = LAST_OPENED_AUTH_URL.lock() {
        *last = None;
    }
    apply_cli_args(&mut state);
    state
}

/// Handle startup CLI arguments not consumed by `BridgeConfig`:
/// `--open-workspace <path>` / `--open-workspace=<path>` opens (or queues) a
/// project, and `zcode-rune://...` / `zcode://...` arguments are routed as deep
/// links (OAuth callbacks) through `AppState::handle_deep_link`.
fn apply_cli_args(state: &mut AppState) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--open-workspace" {
            if let Some(value) = args.get(i + 1) {
                let path = value.trim();
                if !path.is_empty() && !path.starts_with('-') {
                    open_workspace_arg(state, path);
                    i += 1;
                }
            }
        } else if let Some(value) = arg.strip_prefix("--open-workspace=") {
            let path = value.trim();
            if !path.is_empty() {
                open_workspace_arg(state, path);
            }
        } else if arg == "--zcode-locale" || arg == "--initial-locale" {
            if let Some(value) = args.get(i + 1) {
                let tag = value.trim();
                if !tag.is_empty() && !tag.starts_with('-') {
                    state.locale_cli_override = Some(tag.to_string());
                    i += 1;
                }
            }
        } else if let Some(value) = arg
            .strip_prefix("--zcode-locale=")
            .or_else(|| arg.strip_prefix("--initial-locale="))
        {
            let tag = value.trim();
            if !tag.is_empty() {
                state.locale_cli_override = Some(tag.to_string());
            }
        } else if is_app_deep_link(arg) {
            let _ = state.handle_deep_link(arg.trim());
        }
        i += 1;
    }
}

fn open_workspace_arg(state: &mut AppState, path: &str) {
    match state.request_project_open(path, None) {
        Ok(Some(_)) => {}
        // No attached bridge: pre-fill the Add Project dialog instead.
        _ => state.set_add_project_path(path),
    }
}

fn is_app_deep_link(arg: &str) -> bool {
    let lower = arg.trim().to_ascii_lowercase();
    lower.starts_with("zcode-rune://") || lower.starts_with("zcode://")
}

fn setup(state: &mut AppState, waker: Waker) {
    ui::media_preview::set_app_waker(waker.clone());
    ui::pdf_preview::set_app_waker(waker.clone());
    ui::office_preview::set_app_waker(waker.clone());
    state.set_bridge_waker(waker);
}

fn active_media_path(state: &AppState) -> Option<String> {
    if !state.settings.side_pane_open
        || state.preview.tab != PreviewTab::Preview
        || state.preview.loading
        || state.preview.error.is_some()
    {
        return None;
    }
    let meta_local = state
        .preview
        .meta
        .as_ref()
        .and_then(|meta| meta.local_path.clone())
        .filter(|path| !path.trim().is_empty());
    let file_path = state
        .preview
        .file
        .as_ref()
        .map(|file| file.path.clone())
        .filter(|path| !path.trim().is_empty());
    let preview_path = state
        .preview
        .path
        .clone()
        .filter(|path| !path.trim().is_empty());
    let files_path = state
        .files
        .preview
        .as_ref()
        .map(|file| file.path.clone())
        .filter(|path| !path.trim().is_empty());
    let path = meta_local.or(file_path).or(preview_path).or(files_path)?;
    let trimmed = path.trim();
    let resolved = if trimmed.is_empty() || ui::preview::is_abs_path_str(trimmed) {
        trimmed.to_string()
    } else if let Some(root) = state
        .active_session_id
        .as_deref()
        .and_then(|session_id| state.session_workspace(session_id))
        .or_else(|| {
            state
                .active_project()
                .and_then(|project| project.primary_root.clone())
        })
    {
        ui::preview::join_workspace_path(&root, trimmed)
    } else {
        trimmed.to_string()
    };
    if ui::media_preview::is_video_path(&resolved) || ui::media_preview::is_audio_path(&resolved) {
        Some(resolved)
    } else {
        None
    }
}

fn poll(state: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let prev_active = state.active_session_id.clone();
    let mut changed = state.poll_bridge();
    if state.bots_poll_tick(now_ms().max(0) as u64, tx) {
        changed = true;
    }
    let instant_commit = std::mem::take(&mut state.pending_instant);
    let suppress_settle = std::mem::take(&mut state.suppress_next_active_settle);
    let active_changed = state.active_session_id != prev_active;
    let pending_settle = std::mem::take(&mut state.pending_settle);
    if (active_changed && !suppress_settle) || pending_settle {
        state.stream_delta_pending = false;
        tx.settle();
        if state.active_session_id.is_some() && !suppress_settle {
            tx.focus_when_shown("composer-input", false);
        }
        changed = true;
    } else if active_changed && suppress_settle {
        // 乐观草稿提升为真实会话时保留提交事务启动的 spring，不 settle 也不重设焦点。
        state.stream_delta_pending = false;
        if !state.settings.reduced_motion {
            tx.animated();
        }
        changed = true;
    } else {
        let stream_delta = std::mem::take(&mut state.stream_delta_pending);
        if instant_commit {
            tx.instant();
            changed = true;
        } else if stream_delta
            || (changed && !state.settings.reduced_motion && state.is_draft_transition_active())
        {
            // 过渡窗口内后台快照/用量更新若改变工具栏右侧宽度（如出现上下文环），
            // 须标记为 animated，避免无输入提交被视作瞬切而让右侧按钮组提前跳到终态边缘。
            if !state.settings.reduced_motion {
                tx.animated();
            }
            changed = true;
        }
    }
    if std::mem::take(&mut state.pending_focus_composer) {
        tx.focus_when_shown("composer-input", false);
        changed = true;
    }
    let media_path = active_media_path(state);
    if ui::media_preview::sync_playback(media_path.as_deref(), tx) {
        changed = true;
    }
    let pdf_dirty = ui::pdf_preview::take_dirty();
    let office_dirty = ui::office_preview::take_dirty();
    if pdf_dirty || office_dirty {
        tx.instant();
        changed = true;
    }
    if state.advance_disclosure_closings(now, tx) {
        changed = true;
    }
    let (draft_window_done, draft_window_rem_ms) = state.advance_draft_transition_window();
    if draft_window_done {
        if !state.settings.reduced_motion {
            tx.animated();
        }
        changed = true;
    } else if let Some(rem_ms) = draft_window_rem_ms {
        tx.wake_after(std::time::Duration::from_millis(rem_ms.max(1)));
    }
    if state.refresh_perf_if_due(now_ms(), 1000) {
        changed = true;
    }
    // OAuth: when auth.startOAuth produced an authorizeUrl, open it once in the
    // system browser. The callback comes back through the deep link hook.
    let pending_url = state
        .auth_pending
        .as_ref()
        .map(|pending| pending.authorize_url.trim().to_string())
        .filter(|url| !url.is_empty());
    let mut last = LAST_OPENED_AUTH_URL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match pending_url {
        Some(url) => {
            if last.as_deref() != Some(url.as_str()) {
                let _ = tx.open_url(&url);
                *last = Some(url);
            }
            // Only open the authorizeUrl returned by auth.startOAuth once;
            // keeping stale auth_pending would let Connect open it again.
            state.auth_pending = None;
        }
        None => {
            *last = None;
        }
    }
    // No wake_after loop while idle: bridge stdout/stderr lines wake Rune
    // through the Waker in setup(), and perf stats refresh on those frames.
    changed
}

fn view(state: &AppState, cx: &mut Cx<AppState>) -> El {
    ui::root_view(state, cx)
}

fn open_settings(state: &mut AppState) {
    state.open_settings_section(SettingsSection::General);
}

fn open_command_palette(state: &mut AppState) {
    state.close_overlays();
    state.clear_search();
    state.clear_command_palette_query();
    state.palette_active_index = 0;
    state.command_palette_open = true;
}

/// `1` / `2` / `3` pick the matching option of the active permission request
/// when no text input has focus (mirrors clicking the numbered option rows).
fn permission_digit(ev: &KeyEvent) -> Option<usize> {
    if ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.logo {
        return None;
    }
    match &ev.key {
        Key::Text(text) => match text.as_str() {
            "1" => Some(0),
            "2" => Some(1),
            "3" => Some(2),
            _ => None,
        },
        _ => None,
    }
}

/// Rune deep link hook (custom-scheme URLs via `zcode-rune://` / `zcode://`).
fn on_open_url(state: &mut AppState, url: &str, _tx: &mut Tx) {
    if let Err(err) = state.handle_deep_link(url) {
        state.set_client_error("auth.callback_failed", err.to_string());
    }
    if let Some(handle) = APP_HANDLE.get() {
        handle.open();
    }
}

/// Files opened with the app (Finder / xdg-open / headless `open_files`) are
/// attached to the composer draft.
fn on_open_files(state: &mut AppState, paths: &[PathBuf], _tx: &mut Tx) {
    for path in paths {
        let _ = state.attach_path(path.as_path());
    }
}

/// Global shortcuts:
/// Ctrl+` toggle terminal, Ctrl+N new task, Ctrl+B toggle sidebar,
/// Ctrl+backslash toggle Side Pane, Ctrl+, settings, Ctrl+K quick search,
/// 1/2/3 pick and answer a pending permission option while no text input is focused;
/// Escape dismisses inline rename, overlays and composer pickers before
/// cancelling a running generation.
fn shortcut_overrides(state: &AppState) -> Value {
    state
        .official_settings
        .get("shortcutBindings")
        .cloned()
        .filter(Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}))
}

fn handle_shortcut_recording(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) {
    let Some(recording) = state.m3.shortcut_recording.clone() else {
        return;
    };
    if matches!(ev.key, Key::Escape) {
        state.m3.shortcut_recording = None;
        tx.instant();
        return;
    }
    if matches!(ev.key, Key::Backspace) {
        let overrides = shortcut_overrides(state);
        match crate::shortcuts::build_overrides_after_clear(&overrides, &recording.command_id) {
            Ok(next) => {
                state.m3.shortcut_recording = None;
                state.save_shortcut_bindings(next);
            }
            Err(owner_id) => {
                let owner_name = crate::shortcuts::find_command(owner_id)
                    .map(|command| match state.locale {
                        crate::i18n::Locale::ZhCn => command.label_zh,
                        crate::i18n::Locale::EnUs => command.label_en,
                    })
                    .unwrap_or(owner_id);
                let message = match state.locale {
                    crate::i18n::Locale::ZhCn => format!("已被「{owner_name}」占用"),
                    crate::i18n::Locale::EnUs => format!("Already used by \"{owner_name}\""),
                };
                state.m3.shortcut_recording = None;
                state
                    .m3
                    .data
                    .insert("shortcutNotice".to_string(), serde_json::json!(message));
            }
        }
        tx.instant();
        return;
    }
    let mac = crate::shortcuts::is_mac();
    match crate::shortcuts::record_shortcut_from_key_event(ev, mac) {
        crate::shortcuts::RecordOutcome::Pending => {
            if let Some(current) = state.m3.shortcut_recording.as_mut() {
                current.preview = None;
                current.error = None;
                current.conflict_binding = None;
                current.conflict_owner = None;
            }
            tx.instant();
        }
        crate::shortcuts::RecordOutcome::Invalid(error) => {
            let code = match error {
                crate::shortcuts::RecordError::NoModifier => "no-modifier",
                crate::shortcuts::RecordError::UnsupportedKey => "unsupported-key",
            };
            if let Some(current) = state.m3.shortcut_recording.as_mut() {
                current.preview = None;
                current.error = Some(code.to_string());
                current.conflict_binding = None;
                current.conflict_owner = None;
            }
            tx.instant();
        }
        crate::shortcuts::RecordOutcome::Binding(binding) => {
            let overrides = shortcut_overrides(state);
            let preview = crate::shortcuts::format_binding_label(&binding, mac);
            let conflict =
                crate::shortcuts::check_conflict(&recording.command_id, &binding, &overrides, mac);
            let effective = crate::shortcuts::resolve_effective_bindings(&overrides);
            let same_as_target = recording
                .binding_index
                .and_then(|index| {
                    effective
                        .get(recording.command_id.as_str())
                        .and_then(|items| items.get(index))
                })
                .is_some_and(|current| crate::shortcuts::is_same_binding(current, &binding));
            let conflict =
                if conflict == crate::shortcuts::ConflictResult::Duplicate && same_as_target {
                    crate::shortcuts::ConflictResult::None
                } else {
                    conflict
                };
            match conflict {
                crate::shortcuts::ConflictResult::None => {
                    let next = crate::shortcuts::build_overrides_after_replace(
                        &overrides,
                        &recording.command_id,
                        recording.binding_index,
                        &binding,
                    );
                    state.m3.shortcut_recording = None;
                    state.save_shortcut_bindings(next);
                    tx.instant();
                }
                crate::shortcuts::ConflictResult::Duplicate => {
                    if let Some(current) = state.m3.shortcut_recording.as_mut() {
                        current.preview = Some(preview);
                        current.error = Some("duplicate".to_string());
                        current.conflict_binding = None;
                        current.conflict_owner = None;
                    }
                    tx.instant();
                }
                crate::shortcuts::ConflictResult::Reserved => {
                    if let Some(current) = state.m3.shortcut_recording.as_mut() {
                        current.preview = Some(preview);
                        current.error = Some("reserved".to_string());
                        current.conflict_binding = None;
                        current.conflict_owner = None;
                    }
                    tx.instant();
                }
                crate::shortcuts::ConflictResult::Occupied { owner_id } => {
                    if let Some(current) = state.m3.shortcut_recording.as_mut() {
                        current.preview = Some(preview);
                        current.error = Some("occupied".to_string());
                        current.conflict_binding = Some(binding);
                        current.conflict_owner = Some(owner_id.to_string());
                    }
                    tx.instant();
                }
            }
        }
    }
}

fn handle_shortcut_key_search(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) {
    if matches!(ev.key, Key::Escape) {
        state.m3.shortcut_key_search_armed = false;
        tx.instant();
        return;
    }
    if matches!(ev.key, Key::Backspace) {
        state.m3.shortcut_key_search_binding = None;
        tx.instant();
        return;
    }
    let mac = crate::shortcuts::is_mac();
    if let crate::shortcuts::RecordOutcome::Binding(binding) =
        crate::shortcuts::record_shortcut_from_key_event(ev, mac)
    {
        state.m3.shortcut_key_search_binding = Some(binding);
        state.m3.shortcut_key_search_armed = false;
        tx.instant();
    }
}

fn dispatch_global_shortcut(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let overrides = shortcut_overrides(state);
    let effective = crate::shortcuts::resolve_effective_bindings(&overrides);
    let mac = crate::shortcuts::is_mac();
    let matched = crate::shortcuts::COMMANDS.iter().find(|command| {
        command.scope == crate::shortcuts::ShortcutScope::Global
            && effective.get(command.id).is_some_and(|bindings| {
                bindings
                    .iter()
                    .any(|binding| crate::shortcuts::matches_binding(ev, binding, mac))
            })
    });
    let Some(command) = matched else {
        return false;
    };
    match command.id {
        "openCommandCenter" => {
            open_command_palette(state);
            if state.settings.reduced_motion {
                tx.instant();
            }
        }
        "openSettings" => {
            open_settings(state);
            tx.instant();
        }
        "findInTask" => {
            state.open_find();
            tx.instant();
            tx.focus("timeline-find-input", false);
        }
        "toggleSidebar" => {
            state.toggle_sidebar();
            tx.instant();
        }
        "switchTheme" => {
            state.toggle_theme();
            tx.instant();
        }
        "toggleTerminal" => {
            let switching_tab =
                state.settings.side_pane_open && state.preview.tab != PreviewTab::Terminal;
            ui::header::toggle_terminal(state);
            if switching_tab || state.settings.reduced_motion {
                tx.instant();
            }
        }
        "toggleSidePane" => {
            state.toggle_side_pane();
            tx.instant();
        }
        "toggleSidePaneFullView" => {
            if state.settings.side_pane_open {
                state.close_side_pane();
            } else {
                let _ = state.open_side_pane();
                let width = state.settings.window_width;
                let _ = state.set_side_pane_width(width);
            }
            tx.instant();
        }
        "previousConversation" => {
            if state.select_adjacent_session(false) {
                tx.instant();
            }
        }
        "nextConversation" => {
            if state.select_adjacent_session(true) {
                tx.instant();
            }
        }
        "navigateBack" => {
            let changed = state.can_nav_back();
            let workspace_target = state.nav_target_is_workspace(false);
            state.nav_back();
            if changed {
                if workspace_target {
                    tx.settle();
                } else {
                    tx.instant();
                }
            }
        }
        "navigateForward" => {
            let changed = state.can_nav_forward();
            let workspace_target = state.nav_target_is_workspace(true);
            state.nav_forward();
            if changed {
                if workspace_target {
                    tx.settle();
                } else {
                    tx.instant();
                }
            }
        }
        "openModelMenu" => {
            let opening = !state.models.picker_open;
            state.close_all_popovers_except("model");
            state.models.picker_open = opening;
            if opening
                && state.models.providers.is_empty()
                && state.connection.status == BridgeStatus::Ready
            {
                let _ = state.request_models_list(None);
            }
            tx.instant();
        }
        "cycleSessionMode" => {
            state.cycle_session_mode();
            tx.instant();
        }
        "cycleThoughtLevel" => {
            state.cycle_thought_level();
            tx.instant();
        }
        "newTask" => {
            ui::header::new_task(state);
            state.pending_settle = true;
            state.pending_focus_composer = true;
            tx.settle();
            tx.focus_when_shown("composer-input", false);
        }
        "openWorkspace" => {
            state.close_overlays();
            state.add_project_open = true;
            tx.instant();
            tx.focus("add-project-input", false);
        }
        "closeActiveContext" => {
            if state.settings_open {
                state.m3.settings_search.clear();
                state.open_main_view(MainView::Workspace);
            } else if state.m3.ecosystem_modal != EcosystemModal::None
                || state.command_palette_open
                || state.add_project_open
            {
                state.close_overlays();
            } else if state.settings.side_pane_open {
                state.close_side_pane();
            } else if state.active_session_id.is_some() {
                state.clear_active_session();
            }
            tx.instant();
        }
        "zoomIn" => {
            state.adjust_ui_font_size(1.0);
            tx.instant();
        }
        "zoomOut" => {
            state.adjust_ui_font_size(-1.0);
            tx.instant();
        }
        "resetZoom" => {
            state.set_ui_font_size(14.0);
            tx.instant();
        }
        "toggleInterfaceMode" => {
            let next = if state.interface_mode() == "office" {
                "coding"
            } else {
                "office"
            };
            state.set_interface_mode(next);
            tx.instant();
        }
        "openOnboarding" => {
            let message = match state.locale {
                crate::i18n::Locale::ZhCn => "引导页在当前版本中暂不可用。",
                crate::i18n::Locale::EnUs => "Onboarding is not available in this build.",
            };
            state.push_ui_notice(message);
            tx.instant();
        }
        "toggleVoiceInput" => {
            let message = match state.locale {
                crate::i18n::Locale::ZhCn => "语音输入在当前版本中暂不可用。",
                crate::i18n::Locale::EnUs => "Voice input is not available in this build.",
            };
            state.push_ui_notice(message);
            tx.instant();
        }
        _ => {}
    }
    true
}

fn on_key(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if state.m3.shortcut_recording.is_some() {
        handle_shortcut_recording(state, ev, tx);
        return true;
    }
    if state.m3.shortcut_key_search_armed {
        handle_shortcut_key_search(state, ev, tx);
        return true;
    }
    if dispatch_global_shortcut(state, ev, tx) {
        return true;
    }
    if ev.is_command('s')
        && !ev.mods.alt
        && !ev.mods.shift
        && state.file_edit_mode
        && state.file_dirty
    {
        state.save_active_file();
        tx.instant();
        return true;
    }
    if !tx.text_focused()
        && !state.settings_open
        && !state.command_palette_open
        && state.m3.ecosystem_modal == EcosystemModal::None
        && !state.permissions.submitting
    {
        if let Some(index) = permission_digit(ev) {
            let option_id = state.permissions.active().and_then(|interaction| {
                interaction
                    .options()
                    .get(index)
                    .map(|option| option.option_id.clone())
            });
            if let Some(option_id) = option_id {
                if state.permissions.select_option(&option_id) {
                    // ZCode's PermissionDialog number shortcuts both highlight the
                    // option and respond with it immediately.
                    let _ = state.reply_permission_selected(Some(&option_id));
                    return true;
                }
            }
        }
    }
    if matches!(ev.key, Key::Escape) {
        if state.close_transient_popovers() {
            tx.instant();
            return true;
        }
        if state.mention_open {
            state.dismiss_mention();
            tx.instant();
            return true;
        }
        if state.find_open {
            state.close_find();
            tx.instant();
            return true;
        }
        if state.archive_confirm_session.is_some() {
            state.archive_confirm_session = None;
            tx.instant();
            return true;
        }
        if state.editing_row.is_some() {
            state.cancel_editing_row();
            tx.instant();
            return true;
        }
        if state.editing_queue_item.is_some() {
            state.cancel_editing_queue_item();
            tx.instant();
            return true;
        }
        if state.new_entry_is_dir.is_some() || state.delete_file_confirm.is_some() {
            if state.new_entry_is_dir.is_some() {
                state.cancel_new_entry();
            }
            state.delete_file_confirm = None;
            tx.instant();
            return true;
        }
        if state.rename_session_id.is_some() {
            state.cancel_rename_session();
            state.pending_focus_composer = true;
            return true;
        }
        if state.m3.ecosystem_modal == EcosystemModal::Bots && state.m3.bots_rename_active {
            state.m3.bots_rename_active = false;
            tx.instant();
            return true;
        }
        if state.m3.bots_confirm_delete.is_some() {
            state.m3.bots_confirm_delete = None;
            tx.instant();
            return true;
        }
        if state.m3.bots_confirm_recover {
            state.m3.bots_confirm_recover = false;
            tx.instant();
            return true;
        }
        if state.m3.ecosystem_modal != EcosystemModal::None {
            state.close_ecosystem_modal();
            tx.instant();
            return true;
        }
        if state.settings_open {
            // Esc 退出设置统一回工作区并清空设置搜索；palette/add-project 的 Esc 留在当前主视图。
            state.m3.settings_search.clear();
            state.open_main_view(MainView::Workspace);
            state.pending_focus_composer = true;
            tx.instant();
            return true;
        }
        if state.command_palette_open || state.add_project_open {
            state.close_overlays();
            state.pending_focus_composer = true;
            tx.instant();
            return true;
        }
        if state.close_all_popovers() {
            state.pending_focus_composer = true;
            return true;
        }
        if let Some(session_id) = state.active_session_id.as_deref() {
            if state.is_session_streaming(session_id) {
                let _ = state.cancel_active_session();
                return true;
            }
        }
        return false;
    }
    false
}

fn main() {
    #[cfg(windows)]
    win_console::attach_parent_console_for_cli();
    // Register app id and custom URL scheme before claiming single-instance so
    // a second launch (e.g. browser xdg-open zcode-rune://oauth/callback?...) hands
    // its link to the running window's `on_open_url` and exits cleanly.
    let headless = rune::is_headless();
    rune::set_app_id(APP_ID);
    // 只注册自有 scheme，避免抢占官方 ZCode Desktop 的 zcode:// 深链。
    rune::url_schemes(["zcode-rune"]);
    if !headless && !rune::single_instance(APP_ID) {
        return;
    }
    if !headless {
        // 后台预热系统字体，避免首次会话切换时才发现新字形并卡住排版线程。
        rune::text::prewarm_system_fonts();
    }

    let window_size = initial_window_size();
    let mut spec = AppSpec::new("ZCode Rune", window_size, init_state, view);
    spec.min_size = Some((880.0, 560.0));
    #[cfg(target_os = "macos")]
    {
        spec.families = (
            "Inter, ui-sans-serif, system-ui, PingFang SC, Hiragino Sans GB, Apple Color Emoji, Noto Sans CJK SC",
            "ui-monospace, SFMono-Regular, Menlo, Consolas, PingFang SC, Hiragino Sans GB, Apple Color Emoji, Noto Sans Mono CJK SC",
        );
    }
    #[cfg(not(target_os = "macos"))]
    {
        spec.families = (
            "Inter, ui-sans-serif, system-ui, Noto Sans CJK SC",
            "ui-monospace, SFMono-Regular, Menlo, Consolas, Noto Sans Mono CJK SC",
        );
    }
    spec.setup = Some(setup);
    spec.poll = Some(poll);
    spec.scenes = scenes::SCENES;
    spec.on_key = Some(on_key);
    let titlebar = if cfg!(target_os = "macos") {
        Titlebar::new(48.0)
            .traffic_lights(22.0, 23.0)
            .controls(true)
    } else {
        Titlebar::new(48.0).controls(false).own_frame(true)
    };
    let app = App::new(spec)
        .app_id(APP_ID)
        .titlebar(titlebar)
        // 首次冷缓存时，草稿→会话切换首次绘制隔离层/模糊/遮罩/变换/滚动渐隐会同步编译效果管线，
        // 在部分独显（如冷缓存的 NVIDIA 桌面卡）上可单帧卡顿约 640ms；首帧后后台预热避免切换卡帧。
        .prewarm_effects(
            PrewarmEffects::ISOLATION
                | PrewarmEffects::LAYER_BLUR
                | PrewarmEffects::MASK
                | PrewarmEffects::AFFINE
                | PrewarmEffects::SCROLL_FADE_BLUR,
        )
        .on_open_url(on_open_url)
        .on_open_files(on_open_files);
    #[cfg(target_os = "macos")]
    let app = app
        .script_fallback(*b"Hani", "PingFang SC")
        .emoji_family("Apple Color Emoji");
    #[cfg(not(target_os = "macos"))]
    let app = app
        .script_fallback(*b"Hani", "Noto Sans CJK SC")
        .emoji_family("Noto Color Emoji");
    let _ = APP_HANDLE.set(app.handle());
    app.run();
}
