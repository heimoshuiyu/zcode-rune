//! Application state for ZCode Rune: theme/locale, projects/sessions, v4
//! conversation snapshot + delta reduction, disclosure folds, editors, models,
//! files, git, permissions, preview, settings and perf sampling.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rune::TextEdit;
use rune_kit::KitTheme;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::bridge::{BridgeClient, BridgeConfig, BridgeMode, BridgeOutput};
use crate::i18n::{Locale, t, tf};
use crate::m3_state::{
    BotQrState, EcosystemModal, M3State, MainView, SettingsSection, SidebarViewMode,
};
use crate::persist::{
    CODE_FONT_SIZE_MAX, CODE_FONT_SIZE_MIN, DEFAULT_CODE_FONT_SIZE, DEFAULT_CODE_THEME_DARK,
    DEFAULT_CODE_THEME_LIGHT, PersistedSettings,
};
use crate::protocol::*;
use crate::terminal::TerminalState;
use crate::theme::{ThemeMode, ZCodeTokens, build_kit_theme, tokens_for_mode};

pub const THEME_STORAGE_KEY: &str = "zcode-theme";
pub const FONT_SIZE_STORAGE_KEY: &str = "zcode-ui-font-size-px";
pub const UI_FONT_SIZE_MIN: f32 = 12.0;
pub const UI_FONT_SIZE_MAX: f32 = 20.0;
pub const PAGE_SIZE_BYTES: u64 = 4096;

/// Wall-clock unix milliseconds.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn detect_system_locale() -> Locale {
    Locale::detect_system()
}

// ── /proc/self/statm perf sample ────────────────────────────────────────────

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PerfStats {
    pub ok: bool,
    pub page_size: u64,
    pub size_pages: u64,
    pub resident_pages: u64,
    pub shared_pages: u64,
    pub text_pages: u64,
    pub lib_pages: u64,
    pub data_pages: u64,
    pub dt_pages: u64,
    pub vsize_bytes: u64,
    pub rss_bytes: u64,
    pub shared_bytes: u64,
    pub sampled_at_ms: i64,
}

/// Read `/proc/self/statm` (7 page counts: size resident shared text lib data dt).
pub fn read_proc_self_statm() -> PerfStats {
    let sampled_at_ms = now_ms();
    let Ok(text) = std::fs::read_to_string("/proc/self/statm") else {
        return PerfStats {
            sampled_at_ms,
            ..Default::default()
        };
    };
    let nums: Vec<u64> = text
        .split_whitespace()
        .take(7)
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() < 2 {
        return PerfStats {
            sampled_at_ms,
            ..Default::default()
        };
    }
    let get = |i: usize| nums.get(i).copied().unwrap_or(0);
    let page = PAGE_SIZE_BYTES;
    PerfStats {
        ok: true,
        page_size: page,
        size_pages: get(0),
        resident_pages: get(1),
        shared_pages: get(2),
        text_pages: get(3),
        lib_pages: get(4),
        data_pages: get(5),
        dt_pages: get(6),
        vsize_bytes: get(0).saturating_mul(page),
        rss_bytes: get(1).saturating_mul(page),
        shared_bytes: get(2).saturating_mul(page),
        sampled_at_ms,
    }
}

/// Alias for `read_proc_self_statm`.
pub fn read_perf_stats() -> PerfStats {
    read_proc_self_statm()
}

// ── Preferences & UI state structs ──────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePref {
    pub fn from_str_lossy(s: &str) -> ThemePref {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" | "zai-light" => ThemePref::Light,
            "dark" | "zai-dark" => ThemePref::Dark,
            "system" | "auto" => ThemePref::System,
            _ => ThemePref::System,
        }
    }
    pub const fn as_str(self) -> &'static str {
        match self {
            ThemePref::System => "system",
            ThemePref::Light => "light",
            ThemePref::Dark => "dark",
        }
    }
    pub fn resolve(self, system_dark: bool) -> ThemeMode {
        match self {
            ThemePref::System => {
                if system_dark {
                    ThemeMode::ZaiDark
                } else {
                    ThemeMode::ZaiLight
                }
            }
            ThemePref::Light => ThemeMode::ZaiLight,
            ThemePref::Dark => ThemeMode::ZaiDark,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreviewTab {
    #[default]
    Preview,
    File,
    Diff,
    Terminal,
}

/// Side Pane tab kinds: launcher plus the four content tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SideTabKind {
    #[default]
    Launcher,
    Preview,
    File,
    Diff,
    Terminal,
}

impl SideTabKind {
    fn preview_tab(self) -> Option<PreviewTab> {
        match self {
            SideTabKind::Launcher => None,
            SideTabKind::Preview => Some(PreviewTab::Preview),
            SideTabKind::File => Some(PreviewTab::File),
            SideTabKind::Diff => Some(PreviewTab::Diff),
            SideTabKind::Terminal => Some(PreviewTab::Terminal),
        }
    }
}

/// One open Side Pane tab; dynamic ids let the shell key tabs without collisions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenSideTab {
    pub id: u64,
    pub kind: SideTabKind,
    pub path: Option<String>,
    pub title: Option<String>,
}

/// Command Center filter tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommandCenterTab {
    #[default]
    All,
    Commands,
    Conversations,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeepLinkRoute {
    AuthCallback,
    ShareImport,
    Ignore,
}

// 修复原因：旧逻辑只要 URL 含 code= 且以 zcode 开头或带 state= 就当作 OAuth 回调，
// 会把设置页等任意深链误送进 auth.handleCallback；这里只接受协议+精确回调路径。
fn parse_deep_link_route(url: &str) -> DeepLinkRoute {
    let lower = url.trim().to_ascii_lowercase();
    let rest = if let Some(rest) = lower.strip_prefix("zcode-rune://") {
        rest
    } else if let Some(rest) = lower.strip_prefix("zcode://") {
        rest
    } else {
        return DeepLinkRoute::Ignore;
    };
    let path = rest.split(['?', '#']).next().unwrap_or("");
    let path = path.trim_matches('/');
    if path == "auth/callback" || path == "oauth/callback" {
        DeepLinkRoute::AuthCallback
    } else if path == "share/import" {
        DeepLinkRoute::ShareImport
    } else {
        DeepLinkRoute::Ignore
    }
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) =
                (hex_digit(bytes[index + 1]), hex_digit(bytes[index + 2]))
            {
                out.push((high << 4) | low);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// 分享深链与官方 Desktop 一致：只把 query 里的 code 填进导入框，而不是整条 URL。
fn extract_share_import_code(url: &str) -> Option<String> {
    let query_start = url.find('?')? + 1;
    let query = url[query_start..].split('#').next().unwrap_or("");
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        if key == "code" {
            let decoded = percent_decode(value);
            let code = decoded.trim();
            if !code.is_empty() {
                return Some(code.to_string());
            }
        }
    }
    None
}

impl PreviewTab {
    pub const ALL: [PreviewTab; 4] = [
        PreviewTab::Preview,
        PreviewTab::File,
        PreviewTab::Diff,
        PreviewTab::Terminal,
    ];
    pub const fn as_str(self) -> &'static str {
        match self {
            PreviewTab::Preview => "preview",
            PreviewTab::File => "file",
            PreviewTab::Diff => "diff",
            PreviewTab::Terminal => "terminal",
        }
    }
    pub const fn label_key(self) -> &'static str {
        match self {
            PreviewTab::Preview => "preview.tab.preview",
            PreviewTab::File => "preview.tab.file",
            PreviewTab::Diff => "preview.tab.changes",
            PreviewTab::Terminal => "preview.tab.terminal",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BridgeStatus {
    #[default]
    Disconnected,
    Ready,
    Failed,
    Exited,
}

/// Phase 2/3 capability flags advertised as optional strings in
/// `bridge.ready` / `hello` → `capabilities` (keys `terminal`, `git.write`,
/// `workflow`, `browserExt`, `auth`, `attachments`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FeatureCaps {
    pub terminal: bool,
    pub git_write: bool,
    pub workflow: bool,
    pub browser_ext: bool,
    pub auth: bool,
    pub attachments: bool,
}

/// Which OS picker a `pending_file_dialog` is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PendingFileDialogKind {
    #[default]
    File,
    Folder,
    Save,
}

/// In-flight file/folder dialog request tracked by the app state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingFileDialog {
    pub kind: PendingFileDialogKind,
    /// `add_project`, `attach`, `preview`, ...
    pub purpose: String,
    pub title: String,
}

impl PendingFileDialog {
    pub fn new(
        kind: PendingFileDialogKind,
        purpose: impl Into<String>,
        title: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            purpose: purpose.into(),
            title: title.into(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BridgeConnection {
    pub status: BridgeStatus,
    pub mode: Option<BridgeMode>,
    pub info: Option<BridgeInfo>,
    pub last_error: Option<BridgeError>,
    pub fatal_error: Option<BridgeErrorEvent>,
    pub stderr_tail: Vec<String>,
    pub exit_code: Option<i32>,
    pub stdout_closed: bool,
    pub bootstrapped: bool,
    pub requests_sent: u64,
    pub responses_ok: u64,
    pub responses_err: u64,
    pub events_received: u64,
    pub last_pong_at: Option<i64>,
    pub last_pong_nonce: Option<Value>,
    pub last_unknown_event: Option<String>,
    pub feature_caps: FeatureCaps,
}

#[derive(Debug, Clone, Default)]
pub struct ObservedSessionConfig {
    pub synced: bool,
    pub permission_grant_id: Option<String>,
    pub plan_transition_id: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ConversationState {
    pub session_id: String,
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub subscription_id: Option<String>,
    pub topic: Option<String>,
    pub log_epoch: String,
    /// Last processed stream sequence (snapshot.toSeq / delta.toSeq).
    pub seq: i64,
    pub revision: i64,
    pub snapshot: Option<ConversationSnapshot>,
    pub status: Option<SessionStatusEvent>,
    pub pending_permissions: Vec<PendingInteraction>,
    pub streaming: bool,
    pub gap_detected: bool,
    pub observed_config: ObservedSessionConfig,
}

impl ConversationState {
    pub fn rows(&self) -> &[ConversationRow] {
        self.snapshot
            .as_ref()
            .map(|s| s.rows.window.as_slice())
            .unwrap_or(&[])
    }

    pub fn rows_mut(&mut self) -> Option<&mut Vec<ConversationRow>> {
        self.snapshot.as_mut().map(|s| &mut s.rows.window)
    }

    pub fn row(&self, row_id: i64) -> Option<&ConversationRow> {
        self.snapshot
            .as_ref()
            .and_then(|s| s.rows.window.iter().find(|r| r.row_id == row_id))
    }

    pub fn apply_snapshot(&mut self, ev: &SessionSnapshotEvent) {
        self.session_id = ev.session_id.clone();
        self.workspace_path = ev.workspace_path.clone();
        self.workspace_identity = ev.workspace_identity.clone();
        self.subscription_id = Some(ev.subscription_id.clone());
        self.topic = Some(ev.topic.clone());
        self.log_epoch = ev.log_epoch.clone();
        self.seq = ev.to_seq;
        self.revision = ev.snapshot.revision;
        let mut snapshot = ev.snapshot.clone();
        snapshot.rows.window.sort_by_key(|r| r.row_id);
        if snapshot.rows.first_row_id.is_none() {
            snapshot.rows.first_row_id = snapshot.rows.window.first().map(|r| r.row_id);
        }
        if !snapshot.rows.has_more {
            if let (Some(first), Some(first_row_id)) =
                (snapshot.rows.window.first(), snapshot.rows.first_row_id)
            {
                if first.row_id > first_row_id {
                    snapshot.rows.has_more = true;
                }
            }
        }
        snapshot.seq = ev.to_seq;
        snapshot.log_epoch = ev.log_epoch.clone();
        self.pending_permissions = snapshot.pending_interactions.clone();
        self.snapshot = Some(snapshot);
        self.gap_detected = false;
        self.refresh_streaming();
    }

    pub fn refresh_streaming(&mut self) {
        if let Some(snapshot) = &self.snapshot {
            self.streaming = snapshot.control.is_running()
                || snapshot.rows.window.iter().any(|r| r.is_streaming());
        } else if let Some(status) = &self.status {
            self.streaming = matches!(status.phase.as_str(), "prewarming" | "running");
        } else {
            self.streaming = false;
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ModelsState {
    pub revision: i64,
    pub providers: Vec<ModelProviderView>,
    pub preferred_selection: Option<ModelSelection>,
    pub effective_selection: Option<ModelSelection>,
    pub selection_issue: Option<String>,
    pub default_selection: Option<ModelSelection>,
    pub active_selection: Option<ModelSelection>,
    pub picker_open: bool,
    pub reasoning_open: bool,
}

impl ModelsState {
    pub fn apply_list(&mut self, result: ModelsListResult) {
        self.revision = result.revision;
        self.providers = result.providers;
        self.preferred_selection = result.preferred_selection;
        self.effective_selection = result.effective_selection;
        self.selection_issue = result.selection_issue;
        self.default_selection = result.default_selection;
        if self.active_selection.is_none() {
            self.active_selection = self
                .default_selection
                .clone()
                .or_else(|| self.effective_selection.clone())
                .or_else(|| self.preferred_selection.clone());
        }
    }

    pub fn set_default(&mut self, selection: ModelSelection) {
        self.default_selection = Some(selection.clone());
        self.active_selection = Some(selection);
    }

    pub fn set_active(&mut self, selection: ModelSelection) {
        self.active_selection = Some(selection);
    }

    pub fn find_provider(&self, provider_id: &str) -> Option<&ModelProviderView> {
        self.providers.iter().find(|p| p.provider_id == provider_id)
    }

    pub fn find_model(&self, provider_id: &str, model_id: &str) -> Option<&ModelOptionView> {
        self.find_provider(provider_id)?
            .models
            .iter()
            .find(|m| m.model_id == model_id)
    }

    pub fn reasoning_levels(&self, provider_id: &str, model_id: &str) -> Vec<String> {
        self.find_model(provider_id, model_id)
            .map(|m| m.reasoning_levels.clone())
            .unwrap_or_default()
    }

    pub fn selected_reasoning_levels(&self) -> Vec<String> {
        match &self.active_selection {
            Some(sel) => self.reasoning_levels(&sel.provider_id, &sel.model_id),
            None => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FilesState {
    pub current_path: Option<String>,
    pub entries: Vec<FileEntry>,
    pub preview: Option<FileTextSlice>,
    /// Extended preview metadata from the last `files.read` (Phase 2 §4).
    pub preview_meta: Option<FilePreviewMeta>,
    pub selected_path: Option<String>,
    pub show_hidden: bool,
    pub expanded_dirs: HashSet<String>,
    pub loading: bool,
    pub error: Option<String>,
}

impl FilesState {
    pub fn apply_list(&mut self, result: FilesListResult) {
        self.current_path = Some(result.path);
        self.entries = result.entries;
        self.loading = false;
        self.error = None;
    }

    pub fn apply_read(&mut self, slice: FileTextSlice) {
        self.preview = Some(slice);
        self.loading = false;
        self.error = None;
    }

    pub fn apply_read_with_meta(&mut self, slice: FileTextSlice, meta: FilePreviewMeta) {
        self.preview = Some(slice);
        self.preview_meta = Some(meta);
        self.loading = false;
        self.error = None;
    }

    pub fn select(&mut self, path: impl Into<String>) {
        self.selected_path = Some(path.into());
    }

    pub fn toggle_dir(&mut self, path: &str) -> bool {
        if self.expanded_dirs.contains(path) {
            self.expanded_dirs.remove(path);
            false
        } else {
            self.expanded_dirs.insert(path.to_string());
            true
        }
    }

    pub fn is_dir_expanded(&self, path: &str) -> bool {
        self.expanded_dirs.contains(path)
    }
}

#[derive(Debug, Clone, Default)]
pub struct GitState {
    pub workspace_path: Option<String>,
    pub status: Option<GitStatusResult>,
    pub diff: Option<GitDiffResult>,
    pub selected_path: Option<String>,
    pub changes_open: bool,
    pub loading: bool,
    pub error: Option<String>,
    /// Branches from `git.branches` (Phase 2 §2).
    pub branches: Vec<GitBranchInfo>,
    pub current_branch: Option<String>,
    pub branches_loading: bool,
    pub last_commit: Option<GitCommitResult>,
}

impl GitState {
    pub fn apply_status(&mut self, result: GitStatusResult) {
        if let Some(branch) = result.summary.get("branchName").and_then(Value::as_str) {
            if !branch.is_empty() {
                self.current_branch = Some(branch.to_string());
            }
        }
        self.status = Some(result);
        self.loading = false;
        self.error = None;
    }

    pub fn apply_branches(&mut self, result: GitBranchesResult) {
        if let Some(current) = &result.current {
            self.current_branch = Some(current.clone());
        }
        let flagged_current = result
            .branches
            .iter()
            .find(|branch| branch.current)
            .map(|branch| branch.name.clone());
        self.branches = result.branches;
        if let Some(current) = flagged_current {
            self.current_branch = Some(current);
        }
        self.branches_loading = false;
    }

    pub fn set_current_branch(&mut self, branch: &str) {
        self.current_branch = Some(branch.to_string());
        for entry in &mut self.branches {
            entry.current = entry.name == branch;
        }
    }

    pub fn branch_names(&self) -> Vec<&str> {
        self.branches.iter().map(|b| b.name.as_str()).collect()
    }

    pub fn apply_diff(&mut self, result: GitDiffResult) {
        self.selected_path = Some(result.path.clone());
        self.diff = Some(result);
        self.loading = false;
        self.error = None;
    }

    pub fn change_count(&self) -> (usize, usize) {
        match &self.status {
            Some(s) => (s.unstaged.len(), s.staged.len()),
            None => (0, 0),
        }
    }

    pub fn branch_name(&self) -> Option<&str> {
        self.status
            .as_ref()?
            .summary
            .get("branchName")
            .and_then(Value::as_str)
    }
}

#[derive(Debug, Clone, Default)]
pub struct PreviewState {
    pub open: bool,
    pub tab: PreviewTab,
    pub path: Option<String>,
    pub file: Option<FileTextSlice>,
    /// Phase 2 metadata (localPath/mimeType/previewKind/base64) for `file`.
    pub meta: Option<FilePreviewMeta>,
    pub diff: Option<GitDiffResult>,
    pub wrap: bool,
    pub loading: bool,
    pub error: Option<String>,
}

impl PreviewState {
    pub fn open_file(&mut self, path: impl Into<String>) {
        self.open = true;
        self.tab = PreviewTab::File;
        self.path = Some(path.into());
        self.meta = None;
        self.loading = true;
        self.error = None;
    }

    /// Preview metadata classification of the currently loaded file.
    pub fn preview_kind(&self) -> Option<String> {
        let file = self.file.as_ref()?;
        Some(
            self.meta
                .as_ref()
                .map(|meta| meta.effective_kind(&file.path, file.is_binary))
                .unwrap_or_else(|| {
                    let path = file.path.to_ascii_lowercase();
                    if file.is_binary {
                        "binary".to_string()
                    } else if path.ends_with(".md") || path.ends_with(".markdown") {
                        "markdown".to_string()
                    } else {
                        "text".to_string()
                    }
                }),
        )
    }

    pub fn local_image_path(&self) -> Option<&str> {
        self.meta
            .as_ref()?
            .local_path
            .as_deref()
            .filter(|p| !p.is_empty())
    }

    pub fn mime_type(&self) -> Option<&str> {
        self.meta
            .as_ref()
            .and_then(|meta| meta.mime_type.as_deref())
    }

    pub fn open_diff(&mut self, path: impl Into<String>) {
        self.open = true;
        self.tab = PreviewTab::Diff;
        self.path = Some(path.into());
        self.loading = true;
        self.error = None;
    }

    pub fn open_tab(&mut self, tab: PreviewTab) {
        self.open = true;
        self.tab = tab;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.loading = false;
    }

    pub fn set_file(&mut self, slice: FileTextSlice) {
        self.path = Some(slice.path.clone());
        self.file = Some(slice);
        self.loading = false;
        self.error = None;
    }

    pub fn set_file_with_meta(&mut self, slice: FileTextSlice, meta: FilePreviewMeta) {
        self.path = Some(slice.path.clone());
        self.file = Some(slice);
        self.meta = Some(meta);
        self.loading = false;
        self.error = None;
    }

    pub fn set_diff(&mut self, diff: GitDiffResult) {
        self.path = Some(diff.path.clone());
        self.diff = Some(diff);
        self.loading = false;
        self.error = None;
    }

    pub fn toggle_wrap(&mut self) -> bool {
        self.wrap = !self.wrap;
        self.wrap
    }
}

#[derive(Debug, Clone, Default)]
pub struct PermissionsState {
    pub pending: Vec<PendingInteraction>,
    pub resolved_ids: Vec<String>,
    pub active_id: Option<String>,
    pub selected_option_id: Option<String>,
    pub free_text: String,
    pub submitting: bool,
}

impl PermissionsState {
    pub fn replace(&mut self, pending: Vec<PendingInteraction>) {
        self.pending = pending;
        if let Some(id) = &self.active_id {
            if !self.pending.iter().any(|p| &p.interaction_id == id) {
                self.active_id = self.pending.first().map(|p| p.interaction_id.clone());
            }
        }
        if self.active_id.is_none() {
            self.active_id = self.pending.first().map(|p| p.interaction_id.clone());
        }
        if self.pending.is_empty() {
            self.submitting = false;
            self.free_text.clear();
        }
        self.ensure_selected_option();
    }

    pub fn upsert(&mut self, interaction: PendingInteraction) {
        upsert_pending(&mut self.pending, interaction);
        if self.active_id.is_none() {
            self.active_id = self.pending.first().map(|p| p.interaction_id.clone());
        }
        self.ensure_selected_option();
    }

    pub fn resolve(&mut self, interaction_id: &str) {
        let before = self.pending.len();
        self.pending.retain(|p| p.interaction_id != interaction_id);
        if self.pending.len() != before {
            if self.resolved_ids.len() >= 64 {
                self.resolved_ids.remove(0);
            }
            self.resolved_ids.push(interaction_id.to_string());
        }
        if self.active_id.as_deref() == Some(interaction_id) {
            self.active_id = self.pending.first().map(|p| p.interaction_id.clone());
            self.selected_option_id = None;
            self.free_text.clear();
        }
        if self.pending.is_empty() {
            self.submitting = false;
        }
        self.ensure_selected_option();
    }

    pub fn active(&self) -> Option<&PendingInteraction> {
        if let Some(id) = &self.active_id {
            if let Some(found) = self.pending.iter().find(|p| &p.interaction_id == id) {
                return Some(found);
            }
        }
        self.pending.first()
    }

    pub fn active_permission(&self) -> Option<PermissionRequestPayload> {
        self.active().and_then(|p| p.permission_payload())
    }

    pub fn ensure_selected_option(&mut self) {
        let options = self.active().map(|p| p.options()).unwrap_or_default();
        let valid = self
            .selected_option_id
            .as_ref()
            .is_some_and(|id| options.iter().any(|o| &o.option_id == id));
        if !valid {
            self.selected_option_id = options
                .iter()
                .find(|o| o.kind == "allowOnce")
                .or_else(|| options.iter().find(|o| o.kind == "allowAlways"))
                .or_else(|| {
                    options
                        .iter()
                        .find(|o| o.option_id != PERMISSION_FULL_ACCESS_OPTION_ID)
                })
                .map(|o| o.option_id.clone());
        }
    }

    pub fn select_option(&mut self, option_id: &str) -> bool {
        let valid = self
            .active()
            .map(|p| p.options().iter().any(|o| o.option_id == option_id))
            .unwrap_or(false);
        if valid {
            self.selected_option_id = Some(option_id.to_string());
        }
        valid
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
}

#[derive(Debug, Clone)]
pub struct SettingsState {
    pub theme_pref: ThemePref,
    pub system_dark: bool,
    pub ui_font_size_px: f32,
    pub font_smoothing: bool,
    pub code_theme_light: String,
    pub code_theme_dark: String,
    pub code_line_numbers: bool,
    pub code_wrap: bool,
    pub code_font_size: f32,
    pub notification_enabled: bool,
    pub notification_sound_enabled: bool,
    pub sidebar_open: bool,
    pub sidebar_width: f32,
    pub side_pane_open: bool,
    pub side_pane_width: f32,
    pub preview_tab: PreviewTab,
    pub reduced_motion: bool,
    pub reduced_transparency: bool,
    pub increased_contrast: bool,
    pub developer_mode: bool,
    pub show_thinking: bool,
    pub show_timestamps: bool,
    pub followup_mode: String,
    pub mode: String,
    pub plan_enabled: bool,
    pub welcome_skipped: bool,
    pub window_width: f32,
    pub window_height: f32,
    pub window_maximized: bool,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            theme_pref: ThemePref::Dark,
            system_dark: true,
            ui_font_size_px: 14.0,
            font_smoothing: true,
            code_theme_light: DEFAULT_CODE_THEME_LIGHT.to_string(),
            code_theme_dark: DEFAULT_CODE_THEME_DARK.to_string(),
            code_line_numbers: true,
            code_wrap: false,
            code_font_size: DEFAULT_CODE_FONT_SIZE,
            notification_enabled: true,
            notification_sound_enabled: true,
            sidebar_open: true,
            sidebar_width: 264.0,
            side_pane_open: false,
            side_pane_width: 0.0,
            preview_tab: PreviewTab::Preview,
            reduced_motion: false,
            reduced_transparency: false,
            increased_contrast: false,
            developer_mode: false,
            show_thinking: true,
            show_timestamps: false,
            followup_mode: "queue".into(),
            mode: "build".into(),
            plan_enabled: false,
            welcome_skipped: false,
            window_width: 1280.0,
            window_height: 800.0,
            window_maximized: false,
        }
    }
}

impl SettingsState {
    pub fn apply_font_size(&mut self, px: f32) -> f32 {
        self.ui_font_size_px = px.round().clamp(UI_FONT_SIZE_MIN, UI_FONT_SIZE_MAX);
        self.ui_font_size_px
    }

    pub fn adjust_font_size(&mut self, delta: f32) -> f32 {
        self.apply_font_size(self.ui_font_size_px + delta)
    }

    pub fn apply_code_font_size(&mut self, px: f32) -> f32 {
        let px = if px.is_finite() {
            px
        } else {
            DEFAULT_CODE_FONT_SIZE
        };
        self.code_font_size = px.clamp(CODE_FONT_SIZE_MIN, CODE_FONT_SIZE_MAX);
        self.code_font_size
    }

    pub fn adjust_code_font_size(&mut self, delta: f32) -> f32 {
        self.apply_code_font_size(self.code_font_size + delta)
    }

    pub fn font_scale(&self) -> f32 {
        self.ui_font_size_px / 14.0
    }

    pub fn toggle_sidebar(&mut self) -> bool {
        self.sidebar_open = !self.sidebar_open;
        self.sidebar_open
    }

    pub fn set_sidebar_width(&mut self, width: f32) -> f32 {
        let max = (self.window_width * 0.5).max(264.0);
        self.sidebar_width = width.clamp(264.0, max);
        self.sidebar_width
    }

    pub fn toggle_side_pane(&mut self) -> bool {
        if self.side_pane_open {
            self.side_pane_open = false;
        } else {
            self.side_pane_open = true;
            if self.side_pane_width < 240.0 {
                self.side_pane_width = self.default_side_pane_width();
            }
        }
        self.side_pane_open
    }

    pub fn default_side_pane_width(&self) -> f32 {
        (self.window_width * 0.45).max(240.0).min(self.window_width)
    }

    pub fn open_side_pane(&mut self) -> f32 {
        self.side_pane_open = true;
        if self.side_pane_width < 240.0 {
            self.side_pane_width = self.default_side_pane_width();
        }
        self.side_pane_width
    }

    pub fn close_side_pane(&mut self) {
        self.side_pane_open = false;
    }

    pub fn set_side_pane_width(&mut self, width: f32) -> f32 {
        let max = self.window_width.max(240.0);
        self.side_pane_width = width.clamp(240.0, max);
        self.side_pane_width
    }

    pub fn set_window_size(&mut self, width: f32, height: f32) {
        self.window_width = width.max(320.0);
        self.window_height = height.max(240.0);
    }
}

/// Stage of the optimistic composer send pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingSendStage {
    Creating,
    Subscribing,
    Sending,
}

/// Payload preserved while a composer send is in flight so any failure can
/// restore the draft, attachments and settings exactly.
#[derive(Debug, Clone)]
pub struct PendingSend {
    pub raw_text: String,
    pub text: String,
    pub attachments: Vec<Attachment>,
    pub model_selection: Option<ModelSelection>,
    pub mode: Option<String>,
    pub plan_enabled: Option<bool>,
    pub project_id: Option<String>,
    pub session_id: Option<String>,
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub local_id: String,
    pub stage: PendingSendStage,
    pub request_id: Option<u64>,
}

/// Optimistic local user prompt rendered immediately on submit until the
/// matching persisted `userInput` row arrives from the bridge.
#[derive(Debug, Clone)]
pub struct LocalPromptEcho {
    pub local_id: String,
    pub session_id: Option<String>,
    pub text: String,
    pub attachment_names: Vec<String>,
    pub known_max_row_id: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
pub struct EditingRowState {
    pub session_id: String,
    pub row_id: i64,
    pub entity_id: String,
    pub original_text: String,
    pub rewind_files: bool,
}

#[derive(Debug, Clone)]
pub struct EditingQueueState {
    pub session_id: String,
    pub queue_item_id: String,
}

#[derive(Debug, Clone)]
pub enum MentionCandidate {
    File(WorkspaceFileEntry),
    Command(SlashCommandEntry),
    Skill(SkillEntry),
}

#[derive(Debug, Clone)]
enum PendingSessionMutation {
    Pin { session_id: String, pinned: bool },
    Archive { session_id: String, archived: bool },
    Unread { session_id: String, unread: bool },
}

#[derive(Debug, Clone)]
struct PendingFileSave {
    request_id: u64,
    path: String,
    content: String,
}

#[derive(Debug, Clone)]
struct PendingNewEntry {
    request_id: u64,
    list_path: String,
}

#[derive(Debug, Clone)]
struct PendingFileDelete {
    request_id: u64,
    list_path: String,
}

#[derive(Debug, Clone)]
struct PendingFileRename {
    request_id: u64,
    list_path: String,
}

/// 浏览器式导航历史项：工作区会话/草稿、自动化、或插件市场。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavEntry {
    Workspace(Option<String>),
    Automations,
    PluginStore,
}

// ── AppState ────────────────────────────────────────────────────────────────

pub struct AppState {
    pub tokens: ZCodeTokens,
    pub kit_theme: KitTheme,
    pub theme_mode: ThemeMode,
    pub locale: Locale,
    pub settings: SettingsState,
    /// Full last-known official ZCode AppSettings object (settings.get/update/changed).
    pub official_settings: Value,
    /// Milestone 3-A settings navigation, ecosystem modals and RPC caches.
    pub m3: M3State,
    /// Headless `--scene` / screenshot rendering: never sync shared settings or persist prefs.
    pub scene_mode: bool,

    // bridge
    pub connection: BridgeConnection,
    pub bridge: Option<BridgeClient>,
    pub bridge_lines_received: u64,
    pub bridge_events_received: u64,
    pub last_ack: Option<CommandAck>,
    pub last_error: Option<BridgeError>,
    pub last_result: Option<Value>,

    // projects & sessions
    pub projects: Vec<ProjectSummary>,
    pub sessions: Vec<SessionSummary>,
    pub active_project_id: Option<String>,
    pub active_session_id: Option<String>,
    pub include_archived_sessions: bool,
    pub pending_subscribe_session: Option<String>,
    pub projects_dirty: bool,
    pub sessions_dirty: bool,
    pub last_projects_changed: Option<ProjectsChangedEvent>,
    pub last_sessions_changed: Option<SessionsChangedEvent>,

    // v4 conversations
    pub conversations: HashMap<String, ConversationState>,
    /// (sessionId, rowId) pairs whose thinking block is expanded (default collapsed).
    pub thinking_expanded: HashSet<(String, i64)>,
    /// (sessionId, rowId) pairs whose tool call detail is expanded (default collapsed).
    pub tool_expanded: HashSet<(String, i64)>,
    /// Optimistic user prompts awaiting reconciliation with persisted rows.
    pub local_prompts: Vec<LocalPromptEcho>,
    next_local_prompt_seq: u64,
    /// (sessionId, rowId) -> local_id for matched prompt flight handoff.
    pub matched_user_rows: HashMap<(String, i64), String>,
    /// Whether the timeline viewport is currently pinned to its bottom edge.
    pub timeline_at_bottom: bool,
    /// Whether the user scrolled far enough up to show the jump-to-latest affordance.
    pub timeline_far_from_bottom: bool,
    /// Rows currently playing their collapse fold, with an optional deadline.
    pub thinking_closing: HashMap<(String, i64), Option<f64>>,
    pub tool_closing: HashMap<(String, i64), Option<f64>>,
    /// Thinking rows playing their crisp 0.20s opening fold before streaming.
    pub thinking_opening: HashMap<(String, i64), Option<f64>>,
    /// Thinking rows the user explicitly toggled (blocks auto-collapse).
    pub thinking_user_toggled: HashSet<(String, i64)>,
    /// Thinking rows observed streaming on the previous delta pass.
    pub thinking_prev_streaming: HashSet<(String, i64)>,
    prompt_history: VecDeque<String>,
    prompt_history_idx: Option<usize>,
    prompt_history_draft: Option<String>,
    /// Whether a bridge delta/status update should animate the next commit.
    pub stream_delta_pending: bool,
    /// Optional fallbacks for callers that cannot hand a Tx to state.
    pub pending_focus_composer: bool,
    pub pending_settle: bool,
    pub pending_instant: bool,
    pub pending_workflow_session: Option<String>,
    last_poll_now: f64,

    // editors
    pub composer: TextEdit,
    pub search: TextEdit,
    pub rename_task: TextEdit,
    pub commit_message: TextEdit,
    pub add_project_path: TextEdit,
    pub command_palette_query: TextEdit,

    // domain panels
    pub models: ModelsState,
    pub files: FilesState,
    pub git: GitState,
    pub permissions: PermissionsState,
    pub preview: PreviewState,

    // Milestone 2 workbench power
    pub git_log: Vec<GitCommitEntry>,
    pub git_log_open: bool,
    pub git_busy: Option<String>,
    pub new_branch_name: TextEdit,
    pub file_edit_mode: bool,
    pub file_editor: TextEdit,
    pub file_dirty: bool,
    pub file_saving: bool,
    pub table_raw_mode: bool,
    pub html_raw_mode: bool,
    pub project_search_query: TextEdit,
    pub project_search_results: Vec<TextSearchMatch>,
    pub project_search_loading: bool,
    pub new_entry_name: TextEdit,
    pub new_entry_is_dir: Option<bool>,
    pub new_entry_target_dir: Option<String>,
    pub delete_file_confirm: Option<String>,
    pending_file_save: Option<PendingFileSave>,
    pending_new_entry: Option<PendingNewEntry>,
    pending_file_delete: Option<PendingFileDelete>,
    pending_file_rename: Option<PendingFileRename>,
    project_search_request_id: Option<u64>,
    pub browser_backends: Vec<BrowserBackendDescriptor>,
    pub browser_connected_count: u32,
    pub browser_execute_result: Option<BrowserExtExecuteResult>,

    // Phase 2/3 domain state
    pub terminal: TerminalState,
    pub workflows: Vec<WorkflowRun>,
    pub workflow_selected_id: Option<String>,
    pub composer_attachments: Vec<Attachment>,
    pub browser_ext: BrowserExtStatus,
    pub auth: AuthStatusResult,
    pub auth_pending: Option<AuthStartOAuthResult>,
    pub auth_loaded: bool,
    pub models_loaded: bool,
    pub welcome_api_key_mode: bool,
    pub welcome_api_provider: String,
    pub welcome_api_key: TextEdit,
    pub welcome_region: String,
    pub welcome_no_model_dismissed: bool,
    pub draft_project_menu_open: bool,
    pub diff_split: bool,
    pub preview_highlight_line: Option<usize>,
    pub deep_link_last: Option<String>,
    /// Full raw deep link kept out of the UI for duplicate detection only.
    pub last_raw_deep_link: Option<String>,
    pub pending_file_dialog: Option<PendingFileDialog>,
    /// In-flight composer send (draft auto-create → subscribe → send).
    pub pending_send: Option<PendingSend>,
    /// 跳过下一次 active_session_id 变化触发的 settle，让草稿乐观切换保留在飞动画。
    pub suppress_next_active_settle: bool,
    /// 刚从乐观草稿提升为真实会话的 ID；过渡窗口内的初始快照与首次状态事件不触发 settle。
    pub draft_promoted_session: Option<String>,
    /// 草稿乐观切换过渡保护截止时间戳（毫秒，约 750ms 覆盖 0.40s 无回弹弹簧）。
    pub draft_transition_until_ms: i64,
    /// 草稿过渡窗口结束后是否需要唤醒一次重绘，让延后挂载的上下文用量环平稳淡入。
    pub draft_transition_wake_pending: bool,
    /// 已发送 agent.prewarm 的工作区键，避免重复预热；bridge 重连/不可用时清空。
    pub last_prewarmed_workspace: Option<String>,
    /// Floating popover visibility flags shared with the UI shell.
    pub diff_branch_menu_open: bool,
    pub header_workspace_open: bool,
    pub composer_focused: bool,
    pub palette_active_index: usize,
    copied_key: Option<String>,
    copied_until: Option<f64>,

    // Wave 36 shell popovers, side-pane tabs and command-center state
    pub composer_mode_menu_open: bool,
    pub context_usage_popover_open: bool,
    pub yolo_confirm_open: bool,
    pub mcp_scope_popover_open: bool,
    pub header_editor_menu_open: bool,
    pub header_git_menu_open: bool,
    pub command_center_tab: CommandCenterTab,
    pub locale_cli_override: Option<String>,
    pub side_tabs: Vec<OpenSideTab>,
    pub active_side_tab: usize,
    pub next_side_tab_id: u64,
    pub side_tab_overview_open: bool,
    pub side_pane_full_view: bool,
    pub side_launcher_query: TextEdit,

    // shell UI flags / full-page main views / navigation history
    pub main_view: MainView,
    pub nav_history: Vec<NavEntry>,
    pub nav_index: usize,
    pub sidebar_view_mode: SidebarViewMode,
    pub sidebar_filter_open: bool,
    pub sidebar_account_menu_open: bool,
    pub sidebar_account_submenu: Option<String>,
    pub settings_open: bool,
    pub command_palette_open: bool,
    pub add_project_open: bool,
    pub rename_session_id: Option<String>,
    pub sidebar_scroll: f32,
    pub conversation_scroll: f32,

    // Milestone 1 everyday features
    pub drop_hovering: bool,
    pub loading_older: bool,
    pub mention_open: bool,
    pub mention_trigger: char,
    pub mention_query: String,
    pub mention_active_index: usize,
    pub mention_files: Vec<WorkspaceFileEntry>,
    pub mention_commands: Vec<SlashCommandEntry>,
    pub mention_skills: Vec<SkillEntry>,
    mention_start_byte: Option<usize>,
    mention_dismissed_key: Option<String>,
    mention_last_signature: Option<String>,
    mention_files_request: Option<(u64, String)>,
    commands_loaded_workspace: Option<String>,
    commands_request_key: Option<String>,
    pub find_open: bool,
    pub find_query: TextEdit,
    pub find_active_index: usize,
    pub find_scroll_row: Option<i64>,
    pub editing_row: Option<EditingRowState>,
    pub editing_queue_item: Option<EditingQueueState>,
    pending_edit_request_id: Option<u64>,
    pub user_input_question_idx: usize,
    pub user_input_answers: HashMap<usize, Vec<String>>,
    pub user_input_custom: TextEdit,
    pub user_input_custom_drafts: HashMap<usize, String>,
    pub archive_confirm_session: Option<String>,
    paste_seq: u64,
    official_locale: Option<String>,
    locale_explicit_override: bool,
    locale_cli_locked: bool,
    loading_older_request: Option<(u64, String)>,
    pending_session_mutations: HashMap<u64, PendingSessionMutation>,

    // demo controls snapshot
    pub demo_config: Option<DemoConfigureResult>,
    pub demo_last_replay: Option<DemoReplayResult>,
    pub demo_state: Option<DemoStateResult>,
    pub demo_rate: f64,
    pub demo_chunk_chars: u32,

    // perf
    pub perf_stats: PerfStats,
    pub perf_samples: u64,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new(ThemeMode::ZaiDark, Locale::ZhCn)
    }
}

impl AppState {
    pub fn new(theme_mode: ThemeMode, locale: Locale) -> Self {
        let tokens = tokens_for_mode(theme_mode);
        let kit_theme = build_kit_theme(theme_mode);
        let mut settings = SettingsState::default();
        settings.theme_pref = if theme_mode.is_dark() {
            ThemePref::Dark
        } else {
            ThemePref::Light
        };
        settings.system_dark = theme_mode.is_dark();
        let perf_stats = read_proc_self_statm();
        let mut preview = PreviewState::default();
        preview.wrap = settings.code_wrap;
        Self {
            tokens,
            kit_theme,
            theme_mode,
            locale,
            settings,
            official_settings: Value::Object(serde_json::Map::new()),
            m3: M3State::default(),
            scene_mode: crate::persist::running_under_scene(),
            connection: BridgeConnection::default(),
            bridge: None,
            bridge_lines_received: 0,
            bridge_events_received: 0,
            last_ack: None,
            last_error: None,
            last_result: None,
            projects: Vec::new(),
            sessions: Vec::new(),
            active_project_id: None,
            active_session_id: None,
            include_archived_sessions: true,
            pending_subscribe_session: None,
            projects_dirty: false,
            sessions_dirty: false,
            last_projects_changed: None,
            last_sessions_changed: None,
            conversations: HashMap::new(),
            thinking_expanded: HashSet::new(),
            tool_expanded: HashSet::new(),
            local_prompts: Vec::new(),
            next_local_prompt_seq: 0,
            matched_user_rows: HashMap::new(),
            timeline_at_bottom: true,
            timeline_far_from_bottom: false,
            thinking_closing: HashMap::new(),
            tool_closing: HashMap::new(),
            thinking_opening: HashMap::new(),
            thinking_user_toggled: HashSet::new(),
            thinking_prev_streaming: HashSet::new(),
            prompt_history: VecDeque::new(),
            prompt_history_idx: None,
            prompt_history_draft: None,
            stream_delta_pending: false,
            pending_focus_composer: false,
            pending_settle: false,
            pending_instant: false,
            pending_workflow_session: None,
            last_poll_now: 0.0,
            composer: TextEdit::new(""),
            search: TextEdit::new(""),
            rename_task: TextEdit::new(""),
            commit_message: TextEdit::new(""),
            add_project_path: TextEdit::new(""),
            command_palette_query: TextEdit::new(""),
            models: ModelsState::default(),
            files: FilesState::default(),
            git: GitState::default(),
            permissions: PermissionsState::default(),
            preview,
            git_log: Vec::new(),
            git_log_open: false,
            git_busy: None,
            new_branch_name: TextEdit::new(""),
            file_edit_mode: false,
            file_editor: TextEdit::new(""),
            file_dirty: false,
            file_saving: false,
            table_raw_mode: false,
            html_raw_mode: false,
            project_search_query: TextEdit::new(""),
            project_search_results: Vec::new(),
            project_search_loading: false,
            new_entry_name: TextEdit::new(""),
            new_entry_is_dir: None,
            new_entry_target_dir: None,
            delete_file_confirm: None,
            pending_file_save: None,
            pending_new_entry: None,
            pending_file_delete: None,
            pending_file_rename: None,
            project_search_request_id: None,
            browser_backends: Vec::new(),
            browser_connected_count: 0,
            browser_execute_result: None,
            terminal: TerminalState::new(),
            workflows: Vec::new(),
            workflow_selected_id: None,
            composer_attachments: Vec::new(),
            browser_ext: BrowserExtStatus::default(),
            auth: AuthStatusResult::default(),
            auth_pending: None,
            auth_loaded: false,
            models_loaded: false,
            welcome_api_key_mode: false,
            welcome_api_provider: "bigmodel".to_string(),
            welcome_api_key: TextEdit::new(""),
            welcome_region: "cn".to_string(),
            welcome_no_model_dismissed: false,
            draft_project_menu_open: false,
            diff_split: false,
            preview_highlight_line: None,
            deep_link_last: None,
            last_raw_deep_link: None,
            pending_file_dialog: None,
            pending_send: None,
            suppress_next_active_settle: false,
            draft_promoted_session: None,
            draft_transition_until_ms: 0,
            draft_transition_wake_pending: false,
            last_prewarmed_workspace: None,
            diff_branch_menu_open: false,
            header_workspace_open: false,
            composer_focused: false,
            palette_active_index: 0,
            copied_key: None,
            copied_until: None,
            composer_mode_menu_open: false,
            context_usage_popover_open: false,
            yolo_confirm_open: false,
            mcp_scope_popover_open: false,
            header_editor_menu_open: false,
            header_git_menu_open: false,
            command_center_tab: CommandCenterTab::default(),
            locale_cli_override: None,
            side_tabs: Vec::new(),
            active_side_tab: 0,
            next_side_tab_id: 1,
            side_tab_overview_open: false,
            side_pane_full_view: false,
            side_launcher_query: TextEdit::new(""),
            main_view: MainView::Workspace,
            nav_history: vec![NavEntry::Workspace(None)],
            nav_index: 0,
            sidebar_view_mode: SidebarViewMode::Projects,
            sidebar_filter_open: false,
            sidebar_account_menu_open: false,
            sidebar_account_submenu: None,
            settings_open: false,
            command_palette_open: false,
            add_project_open: false,
            rename_session_id: None,
            sidebar_scroll: 0.0,
            conversation_scroll: 0.0,
            drop_hovering: false,
            loading_older: false,
            mention_open: false,
            mention_trigger: '@',
            mention_query: String::new(),
            mention_active_index: 0,
            mention_files: Vec::new(),
            mention_commands: Vec::new(),
            mention_skills: Vec::new(),
            mention_start_byte: None,
            mention_dismissed_key: None,
            mention_last_signature: None,
            mention_files_request: None,
            commands_loaded_workspace: None,
            commands_request_key: None,
            find_open: false,
            find_query: TextEdit::new(""),
            find_active_index: 0,
            find_scroll_row: None,
            editing_row: None,
            editing_queue_item: None,
            pending_edit_request_id: None,
            user_input_question_idx: 0,
            user_input_answers: HashMap::new(),
            user_input_custom: TextEdit::new(""),
            user_input_custom_drafts: HashMap::new(),
            archive_confirm_session: None,
            paste_seq: 0,
            official_locale: None,
            locale_explicit_override: false,
            locale_cli_locked: false,
            loading_older_request: None,
            pending_session_mutations: HashMap::new(),
            demo_config: None,
            demo_last_replay: None,
            demo_state: None,
            demo_rate: crate::persist::DEFAULT_DEMO_RATE,
            demo_chunk_chars: crate::persist::DEFAULT_DEMO_CHUNK_CHARS,
            perf_stats,
            perf_samples: 1,
        }
    }

    /// Build state from a BridgeConfig: loads persisted settings (unless running
    /// under `--scene`), then applies explicit initial theme/locale/session overrides.
    pub fn from_config(config: &BridgeConfig) -> Self {
        let mut state = AppState::default();
        if !crate::persist::running_under_scene() {
            if let Ok(Some(saved)) = crate::persist::load() {
                state.apply_persisted_settings(&saved);
            }
        }
        if let Some(theme) = &config.initial_theme {
            state.set_theme_pref(ThemePref::from_str_lossy(theme));
        }
        if let Some(locale) = &config.initial_locale {
            let tag = locale.trim();
            if !tag.is_empty() {
                state.locale_cli_override = Some(tag.to_string());
            }
            if let Some(parsed) = Locale::from_tag(locale) {
                state.locale = parsed;
                state.locale_explicit_override = true;
                state.locale_cli_locked = true;
            }
        }
        if let Some(rate) = config.demo_rate {
            state.demo_rate = rate;
        }
        if let Some(chars) = config.demo_chunk_chars {
            state.demo_chunk_chars = chars;
        }
        if config.demo_rate.is_some()
            || config.demo_chunk_chars.is_some()
            || config.demo_auto_approve_ms.is_some()
        {
            state.demo_config = Some(DemoConfigureResult {
                rate: state.demo_rate,
                chunk_chars: state.demo_chunk_chars,
                paused: false,
                auto_approve_ms: config.demo_auto_approve_ms,
            });
        }
        if let Some(session) = &config.initial_session {
            state.active_session_id = Some(session.clone());
            state.pending_subscribe_session = Some(session.clone());
            state.pending_settle = true;
            state.stream_delta_pending = false;
        }
        state.connection.mode = Some(config.mode);
        state
    }

    // ── Theme & locale ──────────────────────────────────────────────────────

    pub fn set_theme_mode(&mut self, mode: ThemeMode) {
        self.theme_mode = mode;
        self.tokens = tokens_for_mode(mode);
        self.kit_theme = build_kit_theme(mode);
        self.settings.theme_pref = if mode.is_dark() {
            ThemePref::Dark
        } else {
            ThemePref::Light
        };
    }

    pub fn set_theme_pref(&mut self, pref: ThemePref) {
        self.settings.theme_pref = pref;
        let mode = pref.resolve(self.settings.system_dark);
        self.theme_mode = mode;
        self.tokens = tokens_for_mode(mode);
        self.kit_theme = build_kit_theme(mode);
    }

    pub fn set_system_dark(&mut self, dark: bool) {
        self.settings.system_dark = dark;
        if self.settings.theme_pref == ThemePref::System {
            let mode = ThemePref::System.resolve(dark);
            self.theme_mode = mode;
            self.tokens = tokens_for_mode(mode);
            self.kit_theme = build_kit_theme(mode);
        }
    }

    pub fn toggle_theme(&mut self) {
        let target = if self.theme_mode.is_dark() {
            ThemeMode::ZaiLight
        } else {
            ThemeMode::ZaiDark
        };
        self.set_theme_mode(target);
    }

    /// Persisted `zcode-theme` value: `system` | `light` | `dark`.
    pub fn theme_storage_value(&self) -> &'static str {
        self.settings.theme_pref.as_str()
    }

    /// Load a persisted `zcode-theme` value (legacy `light`/`dark`/`zai-*` accepted).
    pub fn apply_theme_storage(&mut self, value: &str) {
        self.set_theme_pref(ThemePref::from_str_lossy(value));
    }

    pub fn set_locale(&mut self, locale: Locale) {
        self.locale = locale;
        self.locale_explicit_override = true;
        self.locale_cli_locked = false;
        let tag = self.locale.tag();
        self.m3
            .data
            .insert("localePreference".to_string(), serde_json::json!(tag));
        self.patch_shared_settings(serde_json::json!({
            "locale": tag,
            "localePreference": tag,
        }));
    }

    pub fn toggle_locale(&mut self) {
        let locale = self.locale.toggle();
        self.set_locale(locale);
    }

    pub fn set_system_locale(&mut self) {
        let locale = detect_system_locale();
        self.locale = locale;
        self.locale_explicit_override = false;
        self.locale_cli_locked = false;
        self.m3
            .data
            .insert("localePreference".to_string(), serde_json::json!("system"));
        let tag = locale.tag();
        self.patch_shared_settings(serde_json::json!({
            "locale": tag,
            "localePreference": "system",
        }));
    }

    pub fn set_locale_preference(&mut self, preference: &str) {
        let preference = preference.trim();
        if preference == "system" {
            self.set_system_locale();
        } else if let Some(locale) = Locale::from_tag(preference) {
            self.set_locale(locale);
        }
    }

    pub fn locale_preference_is_system(&self) -> bool {
        self.official_settings
            .get("localePreference")
            .and_then(Value::as_str)
            == Some("system")
            || self.m3.data.get("localePreference").and_then(Value::as_str) == Some("system")
    }

    pub fn set_interface_mode(&mut self, mode: &str) {
        let normalized = if mode.trim() == "office" {
            "office"
        } else {
            "coding"
        };
        self.m3
            .data
            .insert("interfaceMode".to_string(), serde_json::json!(normalized));
        self.patch_shared_settings(serde_json::json!({
            "interfaceMode": normalized,
        }));
        self.pending_settle = true;
        self.stream_delta_pending = false;
    }

    pub fn interface_mode(&self) -> String {
        self.m3
            .data
            .get("interfaceMode")
            .and_then(Value::as_str)
            .or_else(|| {
                self.official_settings
                    .get("interfaceMode")
                    .and_then(Value::as_str)
            })
            .unwrap_or("coding")
            .to_string()
    }

    fn is_demo_connection(&self) -> bool {
        matches!(self.connection.mode, Some(BridgeMode::Demo))
            || self
                .connection
                .info
                .as_ref()
                .is_some_and(|info| info.is_demo() || info.capabilities.demo)
    }

    pub fn should_show_welcome_gate(&self) -> bool {
        self.auth_loaded
            && self.models_loaded
            && !self.is_demo_connection()
            && !self.scene_mode
            && !self.settings.welcome_skipped
            && !self.auth.authenticated
            && self.models.providers.is_empty()
    }

    pub fn is_awaiting_auth_gate(&self) -> bool {
        !self.is_demo_connection()
            && !self.scene_mode
            && !self.settings.welcome_skipped
            && (!self.auth_loaded || !self.models_loaded)
    }

    pub fn skip_welcome_gate(&mut self) {
        self.settings.welcome_skipped = true;
        self.welcome_api_key.clear();
        let _ = self.save_settings();
    }

    pub fn set_last_error(&mut self, error: Option<BridgeError>) {
        self.last_error = error;
    }

    /// Surface an error in the floating error banner without a bridge roundtrip.
    pub fn set_client_error(&mut self, code: &str, message: impl Into<String>) {
        self.set_last_error(Some(BridgeError {
            code: code.to_string(),
            message: message.into(),
            details: None,
            retryable: Some(false),
        }));
    }

    pub fn apply_locale_tag(&mut self, tag: &str) -> bool {
        if let Some(locale) = Locale::from_tag(tag) {
            self.locale = locale;
            true
        } else {
            false
        }
    }

    pub fn tr(&self, key: &str) -> String {
        t(self.locale, key)
    }

    pub fn trf(&self, key: &str, args: &[(&str, &str)]) -> String {
        tf(self.locale, key, args)
    }

    // ── Settings mutators ───────────────────────────────────────────────────

    pub fn set_ui_font_size(&mut self, px: f32) -> f32 {
        self.settings.apply_font_size(px)
    }

    pub fn adjust_ui_font_size(&mut self, delta: f32) -> f32 {
        self.settings.adjust_font_size(delta)
    }

    pub fn font_scale(&self) -> f32 {
        self.settings.font_scale()
    }

    pub fn toggle_sidebar(&mut self) -> bool {
        self.settings.toggle_sidebar()
    }

    pub fn set_sidebar_width(&mut self, width: f32) -> f32 {
        self.settings.set_sidebar_width(width)
    }

    pub fn toggle_side_pane(&mut self) -> bool {
        let open = self.settings.toggle_side_pane();
        if !open {
            self.diff_branch_menu_open = false;
            self.header_workspace_open = false;
            self.side_pane_full_view = false;
        }
        open
    }

    pub fn open_side_pane(&mut self) -> f32 {
        self.settings.open_side_pane()
    }

    pub fn close_side_pane(&mut self) {
        self.settings.close_side_pane();
        self.diff_branch_menu_open = false;
        self.header_workspace_open = false;
        self.side_pane_full_view = false;
    }

    fn close_shared_popover_flags(&mut self) -> bool {
        let mut closed = false;
        macro_rules! close_flag {
            ($flag:expr) => {
                if $flag {
                    $flag = false;
                    closed = true;
                }
            };
        }
        close_flag!(self.composer_mode_menu_open);
        close_flag!(self.context_usage_popover_open);
        close_flag!(self.yolo_confirm_open);
        close_flag!(self.mcp_scope_popover_open);
        close_flag!(self.header_editor_menu_open);
        close_flag!(self.header_git_menu_open);
        close_flag!(self.side_tab_overview_open);
        close_flag!(self.sidebar_filter_open);
        if self.sidebar_account_menu_open {
            self.sidebar_account_menu_open = false;
            self.sidebar_account_submenu = None;
            closed = true;
        }
        close_flag!(self.models.picker_open);
        close_flag!(self.models.reasoning_open);
        close_flag!(self.diff_branch_menu_open);
        close_flag!(self.header_workspace_open);
        close_flag!(self.draft_project_menu_open);
        closed
    }

    /// Close transient menus/popovers (Escape and outside-click entry point).
    pub fn close_transient_popovers(&mut self) -> bool {
        self.close_shared_popover_flags()
    }

    pub fn close_all_popovers(&mut self) -> bool {
        let mut closed = self.close_shared_popover_flags();
        if self.mention_open {
            self.mention_open = false;
            closed = true;
        }
        if self.archive_confirm_session.is_some() {
            self.archive_confirm_session = None;
            closed = true;
        }
        closed
    }

    pub fn close_all_popovers_except(&mut self, keep: &str) {
        if keep != "composer-mode" {
            self.composer_mode_menu_open = false;
        }
        if keep != "context-usage" {
            self.context_usage_popover_open = false;
        }
        if keep != "mcp-scope" {
            self.mcp_scope_popover_open = false;
        }
        if keep != "header-editor" {
            self.header_editor_menu_open = false;
        }
        if keep != "header-git" {
            self.header_git_menu_open = false;
        }
        if keep != "model" {
            self.models.picker_open = false;
        }
        if keep != "reasoning" {
            self.models.reasoning_open = false;
        }
        if keep != "diff-branch" {
            self.diff_branch_menu_open = false;
        }
        if keep != "header-workspace" {
            self.header_workspace_open = false;
        }
        if keep != "draft-project" {
            self.draft_project_menu_open = false;
        }
    }

    pub fn has_active_permission(&self) -> bool {
        self.permissions
            .pending
            .iter()
            .any(|interaction| interaction.permission_payload().is_some())
            || self
                .active_session_id
                .as_deref()
                .and_then(|session_id| self.conversations.get(session_id))
                .is_some_and(|conv| {
                    conv.pending_permissions
                        .iter()
                        .any(|interaction| interaction.permission_payload().is_some())
                })
    }

    pub fn mark_copied(&mut self, key: impl Into<String>) {
        self.copied_key = Some(key.into());
        self.copied_until = if self.last_poll_now > 0.0 {
            Some(self.last_poll_now + 2.0)
        } else {
            None
        };
    }

    pub fn is_copied(&self, key: &str) -> bool {
        self.copied_key.as_deref() == Some(key)
    }

    pub fn set_side_pane_width(&mut self, width: f32) -> f32 {
        self.settings.set_side_pane_width(width)
    }

    pub fn set_window_size(&mut self, width: f32, height: f32) {
        self.settings.set_window_size(width, height);
    }

    pub fn set_preview_tab(&mut self, tab: PreviewTab) {
        self.settings.preview_tab = tab;
        self.preview.open_tab(tab);
    }

    /// Sync `settings.preview_tab` (and the legacy preview state) from the active side tab.
    fn sync_side_tab_selection(&mut self) {
        let Some(tab) = self.side_tabs.get(self.active_side_tab).cloned() else {
            return;
        };
        if let Some(preview_tab) = tab.kind.preview_tab() {
            self.settings.preview_tab = preview_tab;
            self.preview.open_tab(preview_tab);
            if let Some(path) = tab.path {
                self.preview.path = Some(path);
            }
        }
    }

    fn push_side_tab(&mut self, tab: OpenSideTab) -> usize {
        self.side_tabs.push(tab);
        let index = self.side_tabs.len().saturating_sub(1);
        self.active_side_tab = index;
        self.settings.side_pane_open = true;
        self.sync_side_tab_selection();
        index
    }

    /// Open a side tab or focus an existing matching one (singleton content tabs reuse
    /// the same kind+path; Launcher and distinct paths open a new tab).
    pub fn open_or_focus_side_tab(
        &mut self,
        kind: SideTabKind,
        path: Option<String>,
        title: Option<String>,
    ) {
        if kind != SideTabKind::Launcher {
            if let Some(index) = self
                .side_tabs
                .iter()
                .position(|tab| tab.kind == kind && tab.path == path)
            {
                if let Some(new_title) = title {
                    self.side_tabs[index].title = Some(new_title);
                }
                self.active_side_tab = index;
                self.settings.side_pane_open = true;
                self.sync_side_tab_selection();
                return;
            }
        }
        // 在空“新标签页”里点击打开内容时原地替换，避免标签栏残留空白新标签页。
        if kind != SideTabKind::Launcher {
            if let Some(active) = self.side_tabs.get_mut(self.active_side_tab) {
                if active.kind == SideTabKind::Launcher && active.path.is_none() {
                    active.kind = kind;
                    active.path = path;
                    active.title = title;
                    self.settings.side_pane_open = true;
                    self.sync_side_tab_selection();
                    return;
                }
            }
        }
        let id = self.next_side_tab_id;
        self.next_side_tab_id = self.next_side_tab_id.saturating_add(1);
        self.push_side_tab(OpenSideTab {
            id,
            kind,
            path,
            title,
        });
    }

    /// Focus an existing empty launcher or push a fresh Launcher tab.
    pub fn open_new_side_launcher(&mut self) {
        self.side_launcher_query.clear();
        self.settings.side_pane_open = true;
        if let Some(index) = self
            .side_tabs
            .iter()
            .position(|tab| tab.kind == SideTabKind::Launcher && tab.path.is_none())
        {
            self.active_side_tab = index;
            return;
        }
        let id = self.next_side_tab_id;
        self.next_side_tab_id = self.next_side_tab_id.saturating_add(1);
        self.push_side_tab(OpenSideTab {
            id,
            kind: SideTabKind::Launcher,
            path: None,
            title: None,
        });
    }

    /// Activate an open side tab and restore its preview tab/path.
    pub fn activate_side_tab(&mut self, index: usize) {
        if index >= self.side_tabs.len() {
            return;
        }
        self.active_side_tab = index;
        self.sync_side_tab_selection();
    }

    /// Close a side tab; closing the last tab also closes the Side Pane and exits full view.
    pub fn close_side_tab(&mut self, id: u64) {
        let Some(index) = self.side_tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        self.side_tabs.remove(index);
        if self.side_tabs.is_empty() {
            self.active_side_tab = 0;
            self.settings.side_pane_open = false;
            self.side_pane_full_view = false;
            self.side_tab_overview_open = false;
            return;
        }
        if index < self.active_side_tab {
            self.active_side_tab = self.active_side_tab.saturating_sub(1);
        }
        self.active_side_tab = self.active_side_tab.min(self.side_tabs.len() - 1);
        self.sync_side_tab_selection();
    }

    /// Active side tab kind, falling back to the legacy preview tab when no tabs are open.
    pub fn active_side_tab_kind(&self) -> SideTabKind {
        if !self.side_tabs.is_empty() {
            let index = self.active_side_tab.min(self.side_tabs.len() - 1);
            return self.side_tabs[index].kind;
        }
        match self.settings.preview_tab {
            PreviewTab::Preview => SideTabKind::Preview,
            PreviewTab::File => SideTabKind::File,
            PreviewTab::Diff => SideTabKind::Diff,
            PreviewTab::Terminal => SideTabKind::Terminal,
        }
    }

    /// Display transient feedback through the shared notice slot.
    pub fn push_ui_notice(&mut self, text: impl Into<String>) {
        let text = text.into();
        if text.trim().is_empty() {
            self.m3.status_notice = None;
        } else {
            self.m3.status_notice = Some(text);
        }
    }

    pub fn toggle_reduced_motion(&mut self) -> bool {
        self.settings.reduced_motion = !self.settings.reduced_motion;
        self.settings.reduced_motion
    }

    pub fn toggle_developer_mode(&mut self) -> bool {
        self.settings.developer_mode = !self.settings.developer_mode;
        self.settings.developer_mode
    }

    pub fn set_show_thinking(&mut self, show: bool) {
        self.settings.show_thinking = show;
        self.patch_shared_settings(serde_json::json!({
            "messageStreamShowReasoning": show,
        }));
        let _ = self.save_settings();
    }

    pub fn set_followup_mode(&mut self, mode: &str) {
        let norm = match mode.trim() {
            "queue" => "queue",
            "guide" => "guide",
            _ => return,
        };
        self.settings.followup_mode = norm.to_string();
        self.pending_settle = true;
        self.stream_delta_pending = false;
        self.patch_shared_settings(serde_json::json!({
            "zcodeInteractionBehavior": norm,
        }));
        let _ = self.save_settings();
    }

    pub fn set_mode(&mut self, mode: &str) {
        if !mode.trim().is_empty() {
            self.settings.mode = mode.trim().to_string();
        }
    }

    /// Request a permission/session mode; yolo needs explicit confirmation first.
    pub fn request_set_permission_mode(&mut self, mode: &str) {
        let mode = mode.trim();
        if mode == "yolo" && self.settings.mode.trim() != "yolo" {
            self.yolo_confirm_open = true;
            return;
        }
        if !mode.is_empty() {
            self.yolo_confirm_open = false;
            self.settings.mode = mode.to_string();
        }
    }

    /// Confirm switching to yolo mode from the confirmation dialog.
    pub fn confirm_yolo_mode(&mut self) {
        self.settings.mode = "yolo".to_string();
        self.yolo_confirm_open = false;
    }

    pub fn set_plan_enabled(&mut self, enabled: bool) {
        self.settings.plan_enabled = enabled;
    }

    // ── Text editors (composer / search / rename) ───────────────────────────

    pub fn composer_text(&self) -> &str {
        &self.composer.text
    }

    pub fn set_composer_text(&mut self, text: impl Into<String>) {
        self.composer.replace_text(text.into());
    }

    pub fn clear_composer(&mut self) {
        self.composer.clear();
    }

    pub fn take_composer_text(&mut self) -> String {
        let text = self.composer.text.clone();
        self.composer.clear();
        text
    }

    pub fn record_prompt_history(&mut self, text: &str) {
        let trimmed = text.trim();
        if !trimmed.is_empty() && self.prompt_history.back().map(String::as_str) != Some(trimmed) {
            self.prompt_history.push_back(trimmed.to_string());
            while self.prompt_history.len() > 50 {
                self.prompt_history.pop_front();
            }
        }
        self.reset_prompt_history_nav();
    }

    pub fn reset_prompt_history_nav(&mut self) {
        self.prompt_history_idx = None;
        self.prompt_history_draft = None;
    }

    pub fn step_prompt_history(&mut self, older: bool) -> bool {
        if older {
            if self.prompt_history.is_empty() {
                return false;
            }
            let next_idx = match self.prompt_history_idx {
                None => {
                    if !self.composer.text.is_empty() {
                        return false;
                    }
                    self.prompt_history_draft = Some(self.composer.text.clone());
                    self.prompt_history.len() - 1
                }
                Some(0) => return true,
                Some(index) => index - 1,
            };
            let value = self.prompt_history[next_idx].clone();
            self.prompt_history_idx = Some(next_idx);
            self.composer.replace_text(value);
            let len = self.composer.text.len();
            self.composer.set_caret(len);
            true
        } else {
            let Some(index) = self.prompt_history_idx else {
                return false;
            };
            let text_len = self.composer.text.len();
            if self.composer.anchor != text_len || self.composer.focus != text_len {
                return false;
            }
            if index + 1 < self.prompt_history.len() {
                let next_idx = index + 1;
                let value = self.prompt_history[next_idx].clone();
                self.prompt_history_idx = Some(next_idx);
                self.composer.replace_text(value);
                let len = self.composer.text.len();
                self.composer.set_caret(len);
            } else {
                let draft = self.prompt_history_draft.take().unwrap_or_default();
                self.prompt_history_idx = None;
                self.composer.replace_text(draft);
                let len = self.composer.text.len();
                self.composer.set_caret(len);
            }
            true
        }
    }

    pub fn search_text(&self) -> &str {
        &self.search.text
    }

    pub fn set_search_text(&mut self, text: impl Into<String>) {
        self.search.replace_text(text.into());
    }

    pub fn clear_search(&mut self) {
        self.search.clear();
    }

    pub fn rename_text(&self) -> &str {
        &self.rename_task.text
    }

    pub fn set_rename_text(&mut self, text: impl Into<String>) {
        self.rename_task.replace_text(text.into());
    }

    pub fn clear_rename(&mut self) {
        self.rename_task.clear();
    }

    pub fn begin_rename_session(&mut self, session_id: &str) {
        self.rename_session_id = Some(session_id.to_string());
        if let Some(session) = self.session_by_id(session_id) {
            let title = session.title.clone();
            self.rename_task.replace_text(title);
        } else {
            self.rename_task.clear();
        }
    }

    pub fn cancel_rename_session(&mut self) {
        self.rename_session_id = None;
        self.rename_task.clear();
    }

    // ── Phase 2/3 editors (commit message / add-project path / palette query) ─

    pub fn commit_message_text(&self) -> &str {
        &self.commit_message.text
    }

    pub fn set_commit_message(&mut self, text: impl Into<String>) {
        self.commit_message.replace_text(text.into());
    }

    pub fn clear_commit_message(&mut self) {
        self.commit_message.clear();
    }

    pub fn add_project_path_text(&self) -> &str {
        &self.add_project_path.text
    }

    pub fn set_add_project_path(&mut self, text: impl Into<String>) {
        self.add_project_path.replace_text(text.into());
        let _ = self.close_all_popovers();
        self.add_project_open = true;
    }

    pub fn clear_add_project_path(&mut self) {
        self.add_project_path.clear();
    }

    pub fn confirm_add_project(&mut self) -> io::Result<Option<u64>> {
        let path = self.add_project_path.text.trim().to_string();
        if path.is_empty() {
            return Ok(None);
        }
        self.add_project_open = false;
        self.request_project_open(&path, None)
    }

    pub fn command_palette_text(&self) -> &str {
        &self.command_palette_query.text
    }

    pub fn set_command_palette_query(&mut self, text: impl Into<String>) {
        self.command_palette_query.replace_text(text.into());
    }

    pub fn clear_command_palette_query(&mut self) {
        self.command_palette_query.clear();
    }

    // ── Settings persistence ────────────────────────────────────────────────

    pub fn persisted_settings(&self) -> PersistedSettings {
        PersistedSettings {
            theme_pref: self.settings.theme_pref,
            locale: self.locale.tag().to_string(),
            ui_font_size_px: self.settings.ui_font_size_px,
            font_smoothing: self.settings.font_smoothing,
            code_theme_light: self.settings.code_theme_light.clone(),
            code_theme_dark: self.settings.code_theme_dark.clone(),
            code_line_numbers: self.settings.code_line_numbers,
            code_wrap: self.settings.code_wrap,
            code_font_size: self.settings.code_font_size,
            notification_enabled: self.settings.notification_enabled,
            notification_sound_enabled: self.settings.notification_sound_enabled,
            sidebar_open: self.settings.sidebar_open,
            sidebar_width: self.settings.sidebar_width,
            side_pane_open: self.settings.side_pane_open,
            side_pane_width: self.settings.side_pane_width,
            reduced_motion: self.settings.reduced_motion,
            show_thinking: self.settings.show_thinking,
            followup_mode: self.settings.followup_mode.clone(),
            mode: self.settings.mode.clone(),
            plan_enabled: self.settings.plan_enabled,
            welcome_skipped: self.settings.welcome_skipped,
            demo_rate: self.demo_rate,
            demo_chunk_chars: self.demo_chunk_chars,
            window_width: self.settings.window_width,
            window_height: self.settings.window_height,
            window_maximized: self.settings.window_maximized,
        }
    }

    pub fn apply_persisted_settings(&mut self, saved: &PersistedSettings) {
        self.set_theme_pref(saved.theme_pref);
        if let Some(locale) = Locale::from_tag(&saved.locale) {
            self.locale = locale;
        }
        self.settings.apply_font_size(saved.ui_font_size_px);
        self.settings.font_smoothing = saved.font_smoothing;
        self.settings.code_theme_light = if saved.code_theme_light.trim().is_empty() {
            DEFAULT_CODE_THEME_LIGHT.to_string()
        } else {
            saved.code_theme_light.clone()
        };
        self.settings.code_theme_dark = if saved.code_theme_dark.trim().is_empty() {
            DEFAULT_CODE_THEME_DARK.to_string()
        } else {
            saved.code_theme_dark.clone()
        };
        self.settings.code_line_numbers = saved.code_line_numbers;
        self.settings.code_wrap = saved.code_wrap;
        self.preview.wrap = saved.code_wrap;
        self.settings.apply_code_font_size(saved.code_font_size);
        self.settings.notification_enabled = saved.notification_enabled;
        self.settings.notification_sound_enabled = saved.notification_sound_enabled;
        self.settings.sidebar_open = saved.sidebar_open;
        self.settings.side_pane_open = saved.side_pane_open;
        self.settings
            .set_window_size(saved.window_width, saved.window_height);
        self.settings.window_maximized = saved.window_maximized;
        self.sidebar_width_apply(saved.sidebar_width);
        if saved.side_pane_width > 0.0 {
            self.settings.set_side_pane_width(saved.side_pane_width);
        } else {
            self.settings.side_pane_width = 0.0;
        }
        self.settings.reduced_motion = saved.reduced_motion;
        self.settings.show_thinking = saved.show_thinking;
        if matches!(saved.followup_mode.as_str(), "queue" | "guide") {
            self.settings.followup_mode = saved.followup_mode.clone();
        }
        if !saved.mode.trim().is_empty() {
            self.settings.mode = saved.mode.trim().to_string();
        }
        self.settings.plan_enabled = saved.plan_enabled;
        self.settings.welcome_skipped = saved.welcome_skipped;
        self.demo_rate = saved.demo_rate.clamp(1.0, 2000.0);
        self.demo_chunk_chars = saved.demo_chunk_chars.max(1);
    }

    fn sidebar_width_apply(&mut self, width: f32) {
        let _ = self.settings.set_sidebar_width(width);
    }

    /// Persist Rune-only preferences atomically (skipped under `--scene`).
    /// Never syncs shared ZCode settings here.
    pub fn save_settings(&mut self) -> io::Result<Option<std::path::PathBuf>> {
        if self.scene_mode {
            return Ok(None);
        }
        crate::persist::save(&self.persisted_settings())
    }

    /// Reload saved preferences; returns true when a file was applied.
    pub fn reload_settings(&mut self) -> io::Result<bool> {
        match crate::persist::load()? {
            Some(saved) => {
                self.apply_persisted_settings(&saved);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    // ── Phase 2/3: diff split, preview highlight, attachments, dialogs ──────

    pub fn toggle_diff_split(&mut self) -> bool {
        self.diff_split = !self.diff_split;
        self.diff_split
    }

    pub fn set_diff_split(&mut self, split: bool) {
        self.diff_split = split;
    }

    pub fn set_preview_highlight_line(&mut self, line: Option<usize>) {
        self.preview_highlight_line = line;
    }

    pub fn clear_preview_highlight(&mut self) {
        self.preview_highlight_line = None;
    }

    /// Infer attachment metadata (kind / MIME / size) from a filesystem path.
    pub fn attachment_from_path(path: &Path) -> Attachment {
        let path_string = path.to_string_lossy().into_owned();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| path_string.clone());
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let (kind, mime) = match ext.as_str() {
            "png" => ("image", "image/png"),
            "jpg" | "jpeg" => ("image", "image/jpeg"),
            "gif" => ("image", "image/gif"),
            "webp" => ("image", "image/webp"),
            "svg" => ("image", "image/svg+xml"),
            "bmp" | "ico" | "avif" => ("image", "image/*"),
            "md" | "markdown" | "mdx" => ("text", "text/markdown"),
            "txt" | "log" | "rs" | "ts" | "tsx" | "js" | "jsx" | "css" | "sh" | "bash" | "py"
            | "go" | "c" | "h" | "cpp" | "hpp" | "toml" | "yaml" | "yml" => ("text", "text/plain"),
            "json" => ("text", "application/json"),
            "html" | "htm" => ("text", "text/html"),
            "pdf" => ("pdf", "application/pdf"),
            "doc" => ("office", "application/msword"),
            "docx" => (
                "office",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            ),
            "xls" => ("office", "application/vnd.ms-excel"),
            "xlsx" => (
                "office",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            ),
            "ppt" => ("office", "application/vnd.ms-powerpoint"),
            "pptx" => (
                "office",
                "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            ),
            "odt" | "ods" | "odp" => ("office", "application/vnd.oasis.opendocument"),
            "mp4" | "mov" | "webm" | "mkv" => ("media", "video/*"),
            "mp3" | "wav" | "ogg" | "m4a" | "flac" => ("media", "audio/*"),
            _ => ("binary", "application/octet-stream"),
        };
        let size_bytes = std::fs::metadata(path).ok().map(|meta| meta.len());
        Attachment {
            path: path_string,
            name,
            kind: Some(kind.to_string()),
            mime_type: Some(mime.to_string()),
            size_bytes,
        }
    }

    fn attachment_limit_message(&self) -> String {
        match self.locale {
            Locale::EnUs => "You can add up to 10 attachments".to_string(),
            Locale::ZhCn => "最多只能添加 10 个附件".to_string(),
        }
    }

    /// Attach a local file to the composer draft (deduplicated by path).
    pub fn attach_path(&mut self, path: impl AsRef<Path>) -> Attachment {
        let attachment = Self::attachment_from_path(path.as_ref());
        if let Some(existing) = self
            .composer_attachments
            .iter_mut()
            .find(|a| a.path == attachment.path)
        {
            *existing = attachment.clone();
            return attachment;
        }
        if self.composer_attachments.len() >= MAX_CHAT_ATTACHMENTS {
            let message = self.attachment_limit_message();
            self.set_client_error("composer.attachment_limit", message);
            return attachment;
        }
        self.composer_attachments.push(attachment.clone());
        attachment
    }

    pub fn attach_pasted_image(&mut self, png_bytes: &[u8]) -> bool {
        if png_bytes.is_empty() {
            return false;
        }
        if self.composer_attachments.len() >= MAX_CHAT_ATTACHMENTS {
            let message = self.attachment_limit_message();
            self.set_client_error("composer.attachment_limit", message);
            return false;
        }
        self.paste_seq = self.paste_seq.saturating_add(1);
        let path = std::env::temp_dir().join(format!(
            "zcode-rune-paste-{}-{}.png",
            std::process::id(),
            self.paste_seq
        ));
        if let Err(err) = std::fs::write(&path, png_bytes) {
            self.set_client_error("composer.paste_failed", err.to_string());
            return false;
        }
        let _ = self.attach_path(&path);
        let path_string = path.to_string_lossy().into_owned();
        self.composer_attachments
            .iter()
            .any(|attachment| attachment.path == path_string)
    }

    pub fn remove_composer_attachment(&mut self, path: &str) -> bool {
        let before = self.composer_attachments.len();
        self.composer_attachments.retain(|a| a.path != path);
        self.composer_attachments.len() != before
    }

    pub fn clear_composer_attachments(&mut self) {
        self.composer_attachments.clear();
    }

    pub fn begin_file_dialog(
        &mut self,
        kind: PendingFileDialogKind,
        purpose: impl Into<String>,
        title: impl Into<String>,
    ) {
        self.pending_file_dialog = Some(PendingFileDialog::new(kind, purpose, title));
    }

    pub fn begin_add_project_dialog(&mut self) {
        self.begin_file_dialog(
            PendingFileDialogKind::Folder,
            "add_project",
            self.tr("workspaceSidebar.addProject"),
        );
    }

    pub fn begin_attach_dialog(&mut self) {
        self.begin_file_dialog(PendingFileDialogKind::File, "attach", "Attach file");
    }

    pub fn clear_pending_file_dialog(&mut self) {
        self.pending_file_dialog = None;
    }

    /// Apply the OS file dialog answer (or cancellation) to the pending purpose.
    pub fn apply_file_dialog_result(&mut self, path: Option<&str>) -> io::Result<Option<u64>> {
        let Some(dialog) = self.pending_file_dialog.take() else {
            return Ok(None);
        };
        let Some(path) = path.map(str::trim).filter(|p| !p.is_empty()) else {
            return Ok(None);
        };
        match dialog.purpose.as_str() {
            "add_project" => {
                self.set_add_project_path(path);
                self.request_project_open(path, None)
            }
            "attach" => {
                self.attach_path(Path::new(path));
                Ok(None)
            }
            "preview" => self.open_preview_file(path),
            _ => {
                self.set_add_project_path(path);
                Ok(None)
            }
        }
    }

    // ── Phase 2/3: workflows / deep link / terminal / git helpers ───────────

    pub fn workflow_by_id(&self, run_id: &str) -> Option<&WorkflowRun> {
        self.workflows.iter().find(|run| run.id == run_id)
    }

    pub fn selected_workflow(&self) -> Option<&WorkflowRun> {
        if let Some(id) = &self.workflow_selected_id {
            if let Some(run) = self.workflow_by_id(id) {
                return Some(run);
            }
        }
        self.workflows.first()
    }

    pub fn select_workflow(&mut self, run_id: &str) -> bool {
        if self.workflows.iter().any(|run| run.id == run_id) {
            self.workflow_selected_id = Some(run_id.to_string());
            true
        } else {
            false
        }
    }

    pub fn upsert_workflow(&mut self, run: WorkflowRun) {
        let id = run.id.clone();
        if let Some(existing) = self.workflows.iter_mut().find(|r| r.id == id) {
            *existing = run;
        } else {
            self.workflows.push(run);
        }
        if self.workflow_selected_id.is_none() {
            self.workflow_selected_id = Some(id);
        }
    }

    /// Handle an incoming deep link (`zcode-rune://...`): remember a redacted
    /// URL for display, dedupe on the full raw URL, and route OAuth callbacks
    /// (with the complete original URL) through `auth.handleCallback`.
    pub fn handle_deep_link(&mut self, url: &str) -> io::Result<Option<u64>> {
        if self.deep_link_last.is_some() && self.last_raw_deep_link.as_deref() == Some(url) {
            return Ok(None);
        }
        self.last_raw_deep_link = Some(url.to_string());
        self.deep_link_last = Some(redact_deep_link_url(url));
        match parse_deep_link_route(url) {
            DeepLinkRoute::AuthCallback => self.request_auth_handle_callback(url),
            DeepLinkRoute::ShareImport => {
                // 仅置位 share_import_open 只会切换弹窗内部标签，必须同步打开 Share 弹窗本体。
                self.open_ecosystem_modal(EcosystemModal::Share);
                self.m3.share_import_open = true;
                if let Some(code) = extract_share_import_code(url) {
                    self.m3.share_import_url.replace_text(code);
                } else {
                    self.m3.share_import_url.clear();
                }
                Ok(None)
            }
            DeepLinkRoute::Ignore => Ok(None),
        }
    }

    /// Submit the active terminal's input line to the PTY (with trailing newline).
    pub fn terminal_submit_input(&mut self) -> io::Result<Option<u64>> {
        let Some(id) = self.terminal.active().map(|tab| tab.id.clone()) else {
            return Ok(None);
        };
        let Some(line) = self
            .terminal
            .tab_mut(&id)
            .and_then(|tab| tab.submit_input())
        else {
            return Ok(None);
        };
        let data = format!("{line}\n");
        self.request_terminal_write(&id, &data)
    }

    pub fn terminal_send_raw(&mut self, id: &str, data: &str) -> io::Result<Option<u64>> {
        self.request_terminal_write(id, data)
    }

    pub fn submit_commit_message(&mut self, workspace_path: &str) -> io::Result<Option<u64>> {
        let message = self.commit_message.text.trim().to_string();
        if message.is_empty() {
            return Ok(None);
        }
        self.request_git_commit(workspace_path, &message)
    }

    // ── Projects & sessions ─────────────────────────────────────────────────

    pub fn set_projects(&mut self, mut projects: Vec<ProjectSummary>) {
        sort_projects(&mut projects);
        self.projects = projects;
        if let Some(active) = &self.active_project_id {
            if !self.projects.iter().any(|p| &p.id == active) {
                self.active_project_id = None;
            }
        }
        if self.active_project_id.is_none() {
            self.active_project_id = self.projects.first().map(|p| p.id.clone());
        }
    }

    pub fn upsert_project(&mut self, project: ProjectSummary) {
        if let Some(existing) = self.projects.iter_mut().find(|p| p.id == project.id) {
            *existing = project;
        } else {
            self.projects.push(project);
        }
        sort_projects(&mut self.projects);
    }

    pub fn remove_project(&mut self, project_id: &str) {
        self.projects.retain(|p| p.id != project_id);
        let workspace_roots: Vec<String> = self
            .sessions
            .iter()
            .filter(|s| s.project_id.as_deref() == Some(project_id))
            .map(|s| s.session_id.clone())
            .collect();
        self.sessions
            .retain(|s| s.project_id.as_deref() != Some(project_id));
        for session_id in workspace_roots {
            self.forget_session(&session_id);
        }
        if self.active_project_id.as_deref() == Some(project_id) {
            self.active_project_id = self.projects.first().map(|p| p.id.clone());
        }
    }

    pub fn select_project(&mut self, project_id: &str) {
        self.active_project_id = Some(project_id.to_string());
        if self.settings.side_pane_open {
            let _ = self.refresh_workspace_data();
        }
        self.maybe_prewarm_draft_agent();
    }

    fn has_available_model(&self) -> bool {
        self.models
            .providers
            .iter()
            .any(|provider| !provider.models.is_empty())
    }

    /// 草稿页空闲时后台预热目标工作区的 agent 运行时，避免首次发送等待冷启动。
    pub fn maybe_prewarm_draft_agent(&mut self) {
        if self.active_session_id.is_some() || !self.models_loaded || !self.has_available_model() {
            return;
        }
        let Some((workspace_path, project_id)) = self.draft_send_target() else {
            return;
        };
        let key = workspace_path.trim().to_string();
        if key.is_empty() || self.last_prewarmed_workspace.as_deref() == Some(key.as_str()) {
            return;
        }
        let params = serde_json::json!({
            "projectId": project_id,
            "workspacePath": workspace_path,
        });
        if matches!(self.bridge_send("agent.prewarm", &params), Ok(Some(_))) {
            self.last_prewarmed_workspace = Some(key);
        }
    }

    pub fn project_by_id(&self, project_id: &str) -> Option<&ProjectSummary> {
        self.projects.iter().find(|p| p.id == project_id)
    }

    pub fn active_project(&self) -> Option<&ProjectSummary> {
        self.active_project_id
            .as_deref()
            .and_then(|id| self.project_by_id(id))
    }

    pub fn set_sessions(&mut self, mut sessions: Vec<SessionSummary>) {
        // Keep a freshly created or actively subscribed session from disappearing
        // when a slightly stale `sessions.list` response arrives before SQLite catches up.
        if let Some(active) = self.active_session_id.clone() {
            if !sessions.iter().any(|s| s.session_id == active) {
                let keep = self
                    .pending_send
                    .as_ref()
                    .and_then(|p| p.session_id.as_deref())
                    == Some(active.as_str())
                    || self.conversations.contains_key(&active)
                    || self.pending_workflow_session.as_deref() == Some(active.as_str());
                if keep {
                    if let Some(existing) = self
                        .sessions
                        .iter()
                        .find(|s| s.session_id == active)
                        .cloned()
                    {
                        sessions.push(existing);
                    }
                } else {
                    self.active_session_id = None;
                    self.timeline_at_bottom = true;
                    self.timeline_far_from_bottom = false;
                    self.diff_branch_menu_open = false;
                    self.header_workspace_open = false;
                    self.sync_active_permissions();
                }
            }
        }
        let existing_states: HashMap<String, (Option<String>, Option<String>)> = self
            .sessions
            .iter()
            .map(|s| (s.session_id.clone(), (s.phase.clone(), s.status.clone())))
            .collect();
        for session in sessions.iter_mut() {
            let existing = existing_states.get(&session.session_id).cloned();
            self.sync_live_session_fields(session, existing);
        }
        sort_sessions(&mut sessions);
        self.sessions = sessions;
    }

    fn live_phase_for_session(&self, session_id: &str) -> Option<String> {
        let conv = self.conversations.get(session_id)?;
        if let Some(status) = conv.status.as_ref() {
            if !status.phase.is_empty() {
                return Some(status.phase.clone());
            }
        }
        conv.snapshot
            .as_ref()
            .map(|snap| snap.control.phase.clone())
            .filter(|phase| !phase.is_empty())
    }

    fn sync_live_session_fields(
        &self,
        session: &mut SessionSummary,
        existing: Option<(Option<String>, Option<String>)>,
    ) {
        let sid = session.session_id.clone();
        if self
            .pending_send
            .as_ref()
            .and_then(|p| p.session_id.as_deref())
            == Some(sid.as_str())
        {
            session.phase = Some("prewarming".into());
            session.status = Some("running".into());
            return;
        }
        if let Some(phase) = self.live_phase_for_session(&sid) {
            session.status = phase_to_status(&phase).map(ToOwned::to_owned);
            session.phase = Some(phase);
            return;
        }
        if session.phase.is_none() {
            if let Some((phase, status)) = existing {
                session.phase = phase;
                session.status = status;
            }
        } else if let Some(phase) = session.phase.as_deref() {
            session.status = phase_to_status(phase).map(ToOwned::to_owned);
        }
    }

    pub fn upsert_session(&mut self, mut session: SessionSummary) {
        let existing = self
            .sessions
            .iter()
            .find(|s| s.session_id == session.session_id)
            .map(|s| (s.phase.clone(), s.status.clone()));
        self.sync_live_session_fields(&mut session, existing);
        if let Some(existing) = self
            .sessions
            .iter_mut()
            .find(|s| s.session_id == session.session_id)
        {
            *existing = session;
        } else {
            self.sessions.push(session);
        }
        sort_sessions(&mut self.sessions);
    }

    pub fn remove_session(&mut self, session_id: &str) {
        self.sessions.retain(|s| s.session_id != session_id);
        if self.active_session_id.as_deref() == Some(session_id) {
            self.active_session_id = None;
            self.timeline_at_bottom = true;
            self.timeline_far_from_bottom = false;
            self.diff_branch_menu_open = false;
            self.header_workspace_open = false;
            self.sync_active_permissions();
        }
        self.forget_session(session_id);
    }

    fn forget_session(&mut self, session_id: &str) {
        self.conversations.remove(session_id);
        self.thinking_expanded.retain(|(sid, _)| sid != session_id);
        self.tool_expanded.retain(|(sid, _)| sid != session_id);
        self.thinking_closing
            .retain(|(sid, _), _| sid != session_id);
        self.tool_closing.retain(|(sid, _), _| sid != session_id);
        self.thinking_opening
            .retain(|(sid, _), _| sid != session_id);
        self.thinking_user_toggled
            .retain(|(sid, _)| sid != session_id);
        self.thinking_prev_streaming
            .retain(|(sid, _)| sid != session_id);
        self.matched_user_rows
            .retain(|(sid, _), _| sid != session_id);
        self.local_prompts
            .retain(|echo| echo.session_id.as_deref() != Some(session_id));
    }

    /// 选择会话（含重复点击当前会话）：立即退出 Automations/PluginStore/Settings 回工作区，
    /// 并把目标会话写入浏览器式导航历史。
    pub fn select_session(&mut self, session_id: &str) {
        self.select_session_inner(session_id, true);
    }

    fn select_session_inner(&mut self, session_id: &str, record_history: bool) {
        self.exit_secondary_view_to_workspace();
        if self.pending_workflow_session.as_deref() != Some(session_id) {
            self.pending_workflow_session = None;
        }
        if self.active_session_id.as_deref() != Some(session_id) {
            self.suppress_next_active_settle = false;
            self.draft_promoted_session = None;
            self.draft_transition_until_ms = 0;
            self.draft_transition_wake_pending = false;
        }
        let switched_session = self.active_session_id.as_deref() != Some(session_id);
        self.active_session_id = Some(session_id.to_string());
        if switched_session {
            // 切回已有会话时强制按该会话缓存快照恢复 mode/plan，避免沿用上一个会话的本地草稿状态。
            let cached_config = if let Some(conv) = self.conversations.get_mut(session_id) {
                conv.observed_config = ObservedSessionConfig::default();
                conv.snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.config.clone())
            } else {
                None
            };
            if let Some(config) = cached_config {
                self.sync_session_config_projection(session_id, &config);
            }
        }
        if let Some(project_id) = self
            .session_by_id(session_id)
            .and_then(|s| s.project_id.clone())
        {
            self.active_project_id = Some(project_id);
        }
        self.timeline_at_bottom = true;
        self.timeline_far_from_bottom = false;
        self.diff_branch_menu_open = false;
        self.header_workspace_open = false;
        self.pending_settle = true;
        self.stream_delta_pending = false;
        self.sync_active_permissions();
        if record_history {
            self.push_nav_entry(NavEntry::Workspace(Some(session_id.to_string())));
        }
    }

    /// 回到空白 New Task 草稿态：清掉会话提升的瞬态标志，并预热新草稿目标工作区。
    pub fn start_new_draft(&mut self) {
        self.start_new_draft_inner(true);
    }

    fn start_new_draft_inner(&mut self, record_history: bool) {
        self.exit_secondary_view_to_workspace();
        self.pending_workflow_session = None;
        self.active_session_id = None;
        self.suppress_next_active_settle = false;
        self.draft_promoted_session = None;
        self.draft_transition_until_ms = 0;
        self.draft_transition_wake_pending = false;
        self.timeline_at_bottom = true;
        self.timeline_far_from_bottom = false;
        self.diff_branch_menu_open = false;
        self.header_workspace_open = false;
        self.pending_settle = true;
        self.stream_delta_pending = false;
        self.sync_active_permissions();
        if record_history {
            self.push_nav_entry(NavEntry::Workspace(None));
        }
        self.maybe_prewarm_draft_agent();
    }

    pub fn clear_active_session(&mut self) {
        self.start_new_draft();
    }

    pub fn session_by_id(&self, session_id: &str) -> Option<&SessionSummary> {
        self.sessions.iter().find(|s| s.session_id == session_id)
    }

    pub fn active_session(&self) -> Option<&SessionSummary> {
        self.active_session_id
            .as_deref()
            .and_then(|id| self.session_by_id(id))
    }

    pub fn sessions_for_project(&self, project_id: &str) -> Vec<&SessionSummary> {
        self.sessions
            .iter()
            .filter(|s| s.project_id.as_deref() == Some(project_id))
            .collect()
    }

    pub fn session_workspace(&self, session_id: &str) -> Option<String> {
        self.session_by_id(session_id)
            .map(|s| s.workspace_path.clone())
            .filter(|p| !p.is_empty())
            .or_else(|| {
                self.conversations
                    .get(session_id)
                    .map(|c| c.workspace_path.clone())
                    .filter(|p| !p.is_empty())
            })
    }

    pub fn set_include_archived_sessions(&mut self, include: bool) {
        self.include_archived_sessions = include;
    }

    pub fn close_overlays(&mut self) {
        self.settings_open = false;
        self.command_palette_open = false;
        self.add_project_open = false;
        self.rename_session_id = None;
        self.m3.ecosystem_modal = EcosystemModal::None;
        self.draft_project_menu_open = false;
        let _ = self.close_all_popovers();
    }

    // ── M3-A settings navigation / ecosystem helpers ────────────────────────

    /// 若当前在二级主视图（Automations/PluginStore）或全页 Settings 中，立即回到工作区；
    /// 由 select_session/start_new_draft 等会话入口统一调用，避免主区停在旧视图而 active_session 已变。
    pub fn exit_secondary_view_to_workspace(&mut self) {
        if self.main_view != MainView::Workspace || self.settings_open {
            self.close_overlays();
            self.sidebar_filter_open = false;
            self.sidebar_account_menu_open = false;
            self.sidebar_account_submenu = None;
            self.main_view = MainView::Workspace;
        }
    }

    fn load_main_view_data(&mut self, view: MainView) {
        match view {
            MainView::Automations => {
                self.m3_rpc("automations.list", serde_json::json!({}));
            }
            MainView::PluginStore => {
                self.m3_rpc("plugins.list", serde_json::json!({ "includeStore": true }));
            }
            MainView::Workspace => {}
        }
    }

    pub fn push_nav_entry(&mut self, entry: NavEntry) {
        if self.nav_history.get(self.nav_index) == Some(&entry) {
            return;
        }
        self.nav_history.truncate(self.nav_index.saturating_add(1));
        self.nav_history.push(entry);
        const MAX_NAV_HISTORY: usize = 128;
        if self.nav_history.len() > MAX_NAV_HISTORY {
            let overflow = self.nav_history.len() - MAX_NAV_HISTORY;
            self.nav_history.drain(0..overflow);
        }
        self.nav_index = self.nav_history.len().saturating_sub(1);
    }

    fn replace_current_nav_entry(&mut self, entry: NavEntry) {
        if self.nav_history.is_empty() || self.nav_index >= self.nav_history.len() {
            self.push_nav_entry(entry);
            return;
        }
        self.nav_history.truncate(self.nav_index.saturating_add(1));
        let current = self.nav_index;
        self.nav_history[current] = entry;
        if current > 0 && self.nav_history[current - 1] == self.nav_history[current] {
            self.nav_history.remove(current);
            self.nav_index = current - 1;
        }
    }

    fn nav_entry_available(&self, entry: &NavEntry) -> bool {
        match entry {
            NavEntry::Workspace(Some(session_id)) => {
                self.sessions
                    .iter()
                    .any(|session| session.session_id == *session_id)
                    || self.conversations.contains_key(session_id)
            }
            NavEntry::Workspace(None) | NavEntry::Automations | NavEntry::PluginStore => true,
        }
    }

    /// 返回最近可回放的历史下标：跳过已删除会话条目与和当前历史项相同的条目。
    pub fn find_nav_target(&self, forward: bool) -> Option<usize> {
        let current = self.nav_history.get(self.nav_index);
        if forward {
            for index in self.nav_index.saturating_add(1)..self.nav_history.len() {
                let candidate = &self.nav_history[index];
                if Some(candidate) == current || !self.nav_entry_available(candidate) {
                    continue;
                }
                return Some(index);
            }
        } else {
            for index in (0..self.nav_index.min(self.nav_history.len())).rev() {
                let candidate = &self.nav_history[index];
                if Some(candidate) == current || !self.nav_entry_available(candidate) {
                    continue;
                }
                return Some(index);
            }
        }
        None
    }

    pub fn can_nav_back(&self) -> bool {
        self.find_nav_target(false).is_some()
    }

    pub fn can_nav_forward(&self) -> bool {
        self.find_nav_target(true).is_some()
    }

    /// 当前前进/后退目标是否为工作区（会话或草稿）；调用方据此选择 tx.settle() 或 tx.instant()。
    pub fn nav_target_is_workspace(&self, forward: bool) -> bool {
        self.find_nav_target(forward).is_some_and(|index| {
            matches!(self.nav_history.get(index), Some(NavEntry::Workspace(_)))
        })
    }

    fn apply_nav_entry(&mut self, entry: &NavEntry) {
        match entry {
            NavEntry::Workspace(Some(session_id)) => {
                self.select_session_inner(session_id, false);
                let has_subscription = self
                    .conversations
                    .get(session_id)
                    .and_then(|conversation| conversation.subscription_id.as_ref())
                    .is_some();
                if !has_subscription {
                    let _ = self.request_session_subscribe(session_id);
                }
            }
            NavEntry::Workspace(None) => self.start_new_draft_inner(false),
            NavEntry::Automations => self.replay_main_view(MainView::Automations),
            NavEntry::PluginStore => self.replay_main_view(MainView::PluginStore),
        }
    }

    fn replay_main_view(&mut self, view: MainView) {
        self.close_overlays();
        self.sidebar_filter_open = false;
        self.sidebar_account_menu_open = false;
        self.sidebar_account_submenu = None;
        self.main_view = view;
        self.pending_settle = true;
        self.stream_delta_pending = false;
        self.load_main_view_data(view);
    }

    pub fn nav_back(&mut self) {
        let Some(target) = self.find_nav_target(false) else {
            return;
        };
        self.nav_index = target;
        let entry = self.nav_history[target].clone();
        self.apply_nav_entry(&entry);
    }

    pub fn nav_forward(&mut self) {
        let Some(target) = self.find_nav_target(true) else {
            return;
        };
        self.nav_index = target;
        let entry = self.nav_history[target].clone();
        self.apply_nav_entry(&entry);
    }

    pub fn open_main_view(&mut self, view: MainView) {
        let was_same_view = self.main_view == view && !self.settings_open;
        self.close_overlays();
        self.sidebar_filter_open = false;
        self.sidebar_account_menu_open = false;
        self.sidebar_account_submenu = None;
        if was_same_view {
            match view {
                MainView::Automations => self.m3.reset_automations_subpage(),
                MainView::PluginStore => self.m3.reset_plugin_store_subpage(),
                MainView::Workspace => {}
            }
        }
        self.main_view = view;
        let entry = match view {
            MainView::Workspace => NavEntry::Workspace(self.active_session_id.clone()),
            MainView::Automations => NavEntry::Automations,
            MainView::PluginStore => NavEntry::PluginStore,
        };
        self.push_nav_entry(entry);
        self.load_main_view_data(view);
    }

    pub fn open_settings_section(&mut self, section: SettingsSection) {
        self.close_overlays();
        self.settings_open = true;
        self.m3.section = section;
        self.m3_load_section(section);
    }

    pub fn m3_load_section(&mut self, section: SettingsSection) {
        match section {
            SettingsSection::General => {
                let _ = self.request_settings_get();
                self.m3_rpc("system.info", serde_json::json!({}));
            }
            SettingsSection::Appearance
            | SettingsSection::AgentBehavior
            | SettingsSection::Shortcuts => {
                let _ = self.request_settings_get();
            }
            SettingsSection::ModelProvider => {
                self.m3_rpc("providers.get", serde_json::json!({}));
                self.m3_rpc("providers.getCodingPlanCredits", serde_json::json!({}));
            }
            SettingsSection::Browser => {
                let _ = self.request_browser_ext_status();
            }
            SettingsSection::ComputerUse => {
                self.m3_rpc("cua.status", serde_json::json!({}));
            }
            SettingsSection::RemoteDevices => {
                self.m3_rpc("remoteDevices.snapshot", serde_json::json!({}));
            }
            SettingsSection::WorkspaceFileSearch => {
                self.m3_rpc("ignore.read", serde_json::json!({}));
            }
            SettingsSection::Personalization => {
                self.m3_rpc("instructions.get", serde_json::json!({}));
            }
            SettingsSection::Memory => {
                self.m3_rpc("memory.load", serde_json::json!({}));
                self.m3_rpc("memory.listProject", serde_json::json!({}));
            }
            SettingsSection::Subagents => {
                self.m3_rpc("subagents.list", serde_json::json!({}));
            }
            SettingsSection::Plugin => {
                self.m3_rpc("plugins.list", serde_json::json!({}));
            }
            SettingsSection::Mcp => {
                self.m3_rpc("mcp.list", serde_json::json!({}));
            }
            SettingsSection::Skill => {
                self.m3_rpc("skills.list", serde_json::json!({}));
            }
            SettingsSection::Commands => {
                self.m3_rpc(
                    "commands.list",
                    serde_json::json!({ "includeDisabled": true }),
                );
            }
            SettingsSection::Hooks => {
                self.m3_rpc("hooks.list", serde_json::json!({}));
            }
            SettingsSection::DataSync => {
                self.m3_rpc("sync.status", serde_json::json!({}));
            }
            SettingsSection::Usage => {
                let range = if self.m3.usage_range.trim() == "30d" {
                    "30d"
                } else {
                    "7d"
                };
                self.m3_rpc("usage.get", serde_json::json!({ "range": range }));
                let provider_id = if self.m3.usage_tab.starts_with("codingPlan") {
                    self.m3
                        .usage_tab
                        .strip_prefix("codingPlan:")
                        .unwrap_or("")
                        .to_string()
                } else {
                    String::new()
                };
                let mut cp_params = serde_json::json!({ "range": range });
                let mut reset_params = serde_json::json!({ "action": "status" });
                if !provider_id.is_empty() {
                    cp_params["preferredProviderId"] = serde_json::json!(provider_id.clone());
                    reset_params["preferredProviderId"] = serde_json::json!(provider_id);
                }
                self.m3_rpc("usage.codingPlan", cp_params);
                self.m3_rpc("usage.reset", reset_params);
            }
            SettingsSection::Projects => {
                let _ = self.request_projects_list(false);
            }
            SettingsSection::Worktrees => {
                self.m3_rpc("worktrees.list", serde_json::json!({}));
            }
            SettingsSection::Archives => {
                let _ = self.request_sessions_list(None, None, true, false);
            }
            SettingsSection::Shares => {
                self.m3_rpc("shares.list", serde_json::json!({}));
                self.m3_rpc("shares.capabilities", serde_json::json!({}));
            }
        }
    }

    pub fn open_ecosystem_modal(&mut self, modal: EcosystemModal) {
        self.close_overlays();
        self.m3.confirm_delete_key = None;
        self.m3.status_notice = None;
        if modal == EcosystemModal::None {
            return;
        }
        self.m3.ecosystem_modal = modal;
        match modal {
            EcosystemModal::WebRemoteControl => {}
            EcosystemModal::Bots => {
                self.m3_rpc("bots.list", serde_json::json!({}));
            }
            EcosystemModal::Share => {
                self.m3_rpc("shares.list", serde_json::json!({}));
                self.m3_rpc("shares.capabilities", serde_json::json!({}));
            }
            EcosystemModal::None => {}
        }
    }

    pub fn close_ecosystem_modal(&mut self) {
        self.m3.ecosystem_modal = EcosystemModal::None;
        self.m3.confirm_delete_key = None;
        self.m3.status_notice = None;
        self.m3.bots_confirm_delete = None;
        self.m3.bots_confirm_recover = false;
        self.m3.bots_rename_active = false;
        self.m3.bots_status_in_flight = false;
    }

    pub fn open_bots_dialog(&mut self, entry_provider: Option<&str>) {
        self.close_overlays();
        self.m3.ecosystem_modal = EcosystemModal::Bots;
        self.m3.bots_entry_provider = entry_provider
            .map(str::trim)
            .filter(|provider| !provider.is_empty())
            .map(ToOwned::to_owned);
        self.m3.bots_confirm_delete = None;
        self.m3.bots_confirm_recover = false;
        self.m3.bots_rename_active = false;
        self.m3.status_notice = None;
        self.m3.bots_status_in_flight = false;
        self.m3.bots_next_status_ms = (now_ms().max(0) as u64).saturating_add(2000);
        self.m3_rpc("bots.list", serde_json::json!({}));
    }

    pub fn bots_start_create(&mut self, provider: &str) {
        let provider = provider.trim();
        if provider.is_empty() {
            return;
        }
        self.m3.bots_creating = true;
        self.m3.bots_creating_provider = Some(provider.to_string());
        self.m3.bots_selected_id = None;
        self.m3.bots_entry_provider = None;
        self.m3.bots_qr = None;
        self.m3.bots_bind_code = None;
        self.m3.bots_rename_active = false;
        let params = crate::m3_state::draft_bot_params(provider);
        self.m3_rpc("bots.mutate", params);
    }

    pub fn bots_begin_qr(&mut self, bot_id: &str, provider: &str) {
        let bot_id = bot_id.trim();
        let provider = provider.trim();
        if bot_id.is_empty() {
            return;
        }
        let action = match provider {
            "feishu" | "lark" => "beginFeishu",
            "weixin" => "beginWeixin",
            _ => return,
        };
        let interval_ms = if provider == "weixin" { 3000 } else { 5000 };
        self.m3.bots_qr = Some(BotQrState {
            bot_id: bot_id.to_string(),
            provider: provider.to_string(),
            domain: provider.to_string(),
            status: "starting".to_string(),
            interval_ms,
            ..Default::default()
        });
        self.m3.bots_bind_code = None;
        self.m3.bots_bind_countdown_sec = None;
        let mut payload = serde_json::json!({ "botId": bot_id });
        if action == "beginFeishu" {
            payload["domain"] = serde_json::json!(provider);
        }
        self.m3_rpc(
            "bots.mutate",
            serde_json::json!({
                "action": action,
                "id": bot_id,
                "payload": payload,
            }),
        );
    }

    pub fn bots_create_bind_code(&mut self, bot_id: &str) {
        let bot_id = bot_id.trim();
        if bot_id.is_empty() {
            return;
        }
        let params = self.m3.bind_code_params(bot_id);
        self.m3_rpc("bots.mutate", params);
    }

    pub fn bots_poll_tick(&mut self, now_ms: u64, tx: &mut rune::Tx) -> bool {
        // Zero wake_after / zero RPC work while the BotsDialog is closed.
        if self.m3.ecosystem_modal != EcosystemModal::Bots {
            self.m3.bots_status_in_flight = false;
            return false;
        }
        let mut changed = false;
        if now_ms >= self.m3.bots_next_status_ms && !self.m3.bots_status_in_flight {
            self.m3.bots_next_status_ms = now_ms.saturating_add(2000);
            self.m3_rpc_inner(
                "bots.mutate",
                serde_json::json!({ "action": "status" }),
                false,
            );
            let bind_active = self
                .m3
                .bots_bind_code
                .as_ref()
                .is_some_and(|bind| !bind.code.is_empty() && bind.expires_at_ms > now_ms);
            if bind_active || self.m3.needs_bot_states_refresh() {
                self.m3_rpc_inner("bots.list", serde_json::json!({}), false);
            }
            changed = true;
        }
        let qr_due = self.m3.bots_qr.as_ref().and_then(|qr| {
            let active = match qr.provider.as_str() {
                "weixin" => matches!(qr.status.as_str(), "pending" | "scanned"),
                "feishu" | "lark" => qr.status == "pending",
                _ => false,
            };
            if active && !qr.in_flight && now_ms >= qr.next_poll_ms {
                Some(qr.clone())
            } else {
                None
            }
        });
        if let Some(qr) = qr_due {
            if let Some(current) = self.m3.bots_qr.as_mut() {
                current.in_flight = true;
            }
            let params = if qr.provider == "weixin" {
                serde_json::json!({
                    "action": "pollWeixin",
                    "id": qr.bot_id,
                    "payload": { "qrCode": qr.session_id, "botId": qr.bot_id },
                })
            } else {
                serde_json::json!({
                    "action": "pollFeishu",
                    "id": qr.bot_id,
                    "payload": {
                        "deviceCode": qr.session_id,
                        "domain": qr.provider,
                        "pollDomain": qr.domain,
                    },
                })
            };
            self.m3_rpc_inner("bots.mutate", params, false);
            changed = true;
        }
        let mut auto_refresh_bind: Option<String> = None;
        if let Some(bind) = self.m3.bots_bind_code.clone() {
            let remaining = bind.expires_at_ms.saturating_sub(now_ms);
            if remaining == 0
                && bind.expires_at_ms > 0
                && now_ms >= bind.expires_at_ms
                && self.m3.bot_allows_auto_bind(&bind.bot_id)
            {
                auto_refresh_bind = Some(bind.bot_id.clone());
            }
            let second = remaining.saturating_add(999) / 1000;
            if self.m3.bots_bind_countdown_sec != Some(second) {
                self.m3.bots_bind_countdown_sec = Some(second);
                changed = true;
            }
        } else {
            self.m3.bots_bind_countdown_sec = None;
        }
        if let Some(bot_id) = auto_refresh_bind {
            self.m3.bots_bind_code = None;
            self.m3.bots_bind_countdown_sec = None;
            let params = self.m3.bind_code_params(&bot_id);
            self.m3_rpc_inner("bots.mutate", params, false);
            changed = true;
        }
        let mut next_due = if self.m3.bots_status_in_flight {
            now_ms.saturating_add(1000)
        } else {
            self.m3.bots_next_status_ms
        };
        if let Some(qr) = self.m3.bots_qr.as_ref() {
            let active = match qr.provider.as_str() {
                "weixin" => matches!(qr.status.as_str(), "pending" | "scanned"),
                "feishu" | "lark" => qr.status == "pending",
                _ => false,
            };
            if active {
                let due = if qr.in_flight {
                    now_ms.saturating_add(1000)
                } else {
                    qr.next_poll_ms
                };
                if due < next_due {
                    next_due = due;
                }
            }
        }
        if let Some(bind) = self.m3.bots_bind_code.as_ref() {
            if bind.expires_at_ms > now_ms {
                let next_second = now_ms.saturating_add(1000);
                if next_second < next_due {
                    next_due = next_second;
                }
            }
        }
        let delay = next_due.saturating_sub(now_ms).max(16);
        tx.wake_after(std::time::Duration::from_millis(delay));
        changed
    }

    pub fn m3_is_loading(&self, key: &str) -> bool {
        self.m3.loading.contains(key)
            || self
                .m3
                .loading
                .contains(crate::m3_state::domain_key_for(key))
    }

    pub fn m3_error(&self, key: &str) -> Option<&str> {
        self.m3.errors.get(key).map(String::as_str).or_else(|| {
            self.m3
                .errors
                .get(crate::m3_state::domain_key_for(key))
                .map(String::as_str)
        })
    }

    pub fn m3_get(&self, key: &str) -> Option<&Value> {
        self.m3
            .data
            .get(key)
            .or_else(|| self.m3.data.get(crate::m3_state::domain_key_for(key)))
    }

    pub fn m3_rpc(&mut self, method: &str, params: Value) {
        self.m3_rpc_inner(method, params, true);
    }

    fn m3_rpc_inner(&mut self, method: &str, mut params: Value, track_loading: bool) {
        let key = crate::m3_state::domain_key_for(method).to_string();
        if track_loading {
            self.m3.loading.insert(method.to_string());
            self.m3.loading.insert(key.clone());
            self.m3.errors.remove(&key);
            self.m3.errors.remove(method);
        }

        let accepts_workspace = matches!(
            method,
            "ignore.read"
                | "ignore.write"
                | "ignore.transform"
                | "memory.listProject"
                | "memory.readProject"
                | "subagents.list"
                | "subagents.setEnabled"
                | "subagents.save"
                | "subagents.delete"
                | "subagents.setModelOverride"
                | "plugins.list"
                | "plugins.setEnabled"
                | "plugins.install"
                | "plugins.uninstall"
                | "plugins.update"
                | "plugins.restoreBuiltin"
                | "plugins.describe"
                | "plugins.sources"
                | "plugins.configure"
                | "plugins.setTrust"
                | "mcp.list"
                | "mcp.save"
                | "mcp.delete"
                | "mcp.setTrust"
                | "mcp.oauth"
                | "skills.list"
                | "skills.setEnabled"
                | "skills.delete"
                | "skills.setCommon"
                | "commands.list"
                | "hooks.list"
                | "hooks.save"
                | "hooks.setTrust"
                | "automations.list"
                | "automations.mutate"
                | "automations.runs"
                | "automations.offPeak"
                | "automations.workflow"
                | "settingsSync.detect"
                | "settingsSync.importSelected"
                | "settingsSync.copyClaudeAgents"
                | "system.updateDataBaseDir"
                | "providers.get"
                | "providers.createFromTemplate"
                | "providers.saveCustom"
                | "providers.setEnabled"
                | "providers.deleteCustom"
                | "providers.reorder"
                | "providers.addModel"
                | "providers.updateModel"
                | "providers.deleteModel"
                | "providers.setFamilySelection"
                | "providers.getCodingPlanCredits"
                | "providers.test"
                | "usage.get"
                | "usage.codingPlan"
                | "usage.reset"
                | "shares.list"
                | "shares.publish"
                | "shares.mutate"
                | "shares.capabilities"
                | "shares.preflight"
                | "shares.getPreview"
                | "shares.import"
        );
        if accepts_workspace {
            if params.is_null() {
                params = Value::Object(serde_json::Map::new());
            }
            if params
                .as_object()
                .is_some_and(|obj| !obj.contains_key("workspacePath"))
            {
                if let Some((workspace_path, workspace_identity)) = self.active_workspace_root() {
                    if let Some(obj) = params.as_object_mut() {
                        obj.insert("workspacePath".to_string(), Value::String(workspace_path));
                        if let Some(identity) = workspace_identity {
                            if !obj.contains_key("workspaceIdentity") {
                                obj.insert(
                                    "workspaceIdentity".to_string(),
                                    Value::String(identity),
                                );
                            }
                        }
                    }
                }
            }
        }

        match self.bridge_send(method, &params) {
            Ok(request_id) => {
                self.m3.note_request(method, &params, request_id);
            }
            Err(err) => {
                if track_loading {
                    self.m3.loading.remove(&key);
                    self.m3.loading.remove(method);
                }
                self.m3.errors.insert(key, err.to_string());
            }
        }
    }

    fn flush_m3_followups(&mut self) {
        while let Some((method, params)) = self.m3.take_followup() {
            self.m3_rpc(method, params);
        }
    }

    fn resolve_m3_status_notice(&mut self) {
        if self.m3.status_notice.as_deref() == Some(crate::m3_state::BOTS_RECOVERY_SUCCESS_NOTICE) {
            let message = match self.locale {
                Locale::ZhCn => crate::m3_state::BOTS_RECOVERY_SUCCESS_NOTICE,
                Locale::EnUs => {
                    "Backed up and restored. You can add bots again. Backups are in the original file directory."
                }
            };
            self.m3.status_notice = Some(message.to_string());
        } else if self.m3.status_notice.as_deref()
            == Some(crate::m3_state::WORKFLOW_LAUNCH_SUCCESS_NOTICE)
        {
            let message = match self.locale {
                Locale::ZhCn => crate::m3_state::WORKFLOW_LAUNCH_SUCCESS_NOTICE,
                Locale::EnUs => "Workflow started in a new session",
            };
            self.m3.status_notice = Some(message.to_string());
        }
    }

    pub fn save_shortcut_bindings(&mut self, overrides: Value) {
        if self.m3.shortcut_saving {
            return;
        }
        self.m3.shortcut_saving = true;
        self.m3.shortcut_save_failed = false;
        self.m3.shortcut_recording = None;
        self.m3.data.remove("shortcutNotice");
        self.m3
            .data
            .insert("shortcutResetConfirm".to_string(), serde_json::json!(false));
        if let Some(existing) = self.official_settings.as_object_mut() {
            existing.insert("shortcutBindings".to_string(), overrides.clone());
        } else {
            self.official_settings = serde_json::json!({ "shortcutBindings": overrides.clone() });
        }
        let patch = serde_json::json!({ "shortcutBindings": overrides });
        match self.bridge_send("settings.update", &SettingsUpdateParams { patch }) {
            Ok(Some(_)) => {}
            Ok(None) => {
                self.m3.shortcut_saving = false;
            }
            Err(err) => {
                self.m3.shortcut_saving = false;
                self.m3.shortcut_save_failed = true;
                self.set_client_error("settings.update_failed", err.to_string());
            }
        }
    }

    pub fn cycle_session_mode(&mut self) -> bool {
        const MODES: &[&str] = &["build", "guarded", "yolo"];
        let current = self.settings.mode.trim();
        let index = MODES.iter().position(|mode| *mode == current).unwrap_or(0);
        let next = MODES[(index + 1) % MODES.len()];
        // plan_enabled is an independent toggle and never changes while cycling modes.
        self.request_set_permission_mode(next);
        true
    }

    pub fn cycle_thought_level(&mut self) -> bool {
        let Some(selection) = self.models.active_selection.clone() else {
            return false;
        };
        let levels = self
            .models
            .reasoning_levels(&selection.provider_id, &selection.model_id);
        if levels.is_empty() {
            return false;
        }
        let next_index = selection
            .reasoning_level()
            .and_then(|current| levels.iter().position(|level| level == current))
            .map(|index| (index + 1) % levels.len())
            .unwrap_or(0);
        let level = levels[next_index].clone();
        let next = ModelSelection::new(
            selection.provider_id.clone(),
            selection.model_id.clone(),
            Some(level.clone()),
        );
        let session_id = self.active_session_id.clone();
        let workspace_path = session_id
            .as_deref()
            .and_then(|sid| self.session_workspace(sid));
        let workspace_identity = session_id.as_deref().and_then(|sid| {
            self.conversation(sid)
                .and_then(|conversation| conversation.workspace_identity.clone())
        });
        let _ = self.request_models_select(ModelsSelectParams {
            provider_id: next.provider_id.clone(),
            model_id: next.model_id.clone(),
            reasoning_level: Some(level),
            session_id,
            workspace_path,
            workspace_identity,
        });
        self.models.set_active(next);
        true
    }

    pub fn select_adjacent_session(&mut self, forward: bool) -> bool {
        let len = self.sessions.len();
        if len == 0 {
            return false;
        }
        let current = self.active_session_id.as_deref().and_then(|active| {
            self.sessions
                .iter()
                .position(|session| session.session_id.as_str() == active)
        });
        let index = match (current, forward) {
            (Some(index), true) => (index + 1) % len,
            (Some(index), false) => (index + len - 1) % len,
            (None, true) => 0,
            (None, false) => len - 1,
        };
        let session_id = self.sessions[index].session_id.clone();
        let _ = self.select_session_and_subscribe(&session_id);
        true
    }

    fn official_value(&self, key: &str) -> Option<&Value> {
        if let Some(value) = self.official_settings.get(key) {
            return Some(value);
        }
        let mut current = &self.official_settings;
        for part in key.split('.') {
            current = current.get(part)?;
        }
        Some(current)
    }

    pub fn official_bool(&self, key: &str, default: bool) -> bool {
        self.official_value(key)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    }

    pub fn official_str(&self, key: &str) -> &str {
        self.official_value(key)
            .and_then(Value::as_str)
            .unwrap_or("")
    }

    pub fn official_u64(&self, key: &str, default: u64) -> u64 {
        self.official_value(key)
            .and_then(Value::as_u64)
            .unwrap_or(default)
    }

    // ── v4 conversation reduction & queries ─────────────────────────────────

    pub fn conversation(&self, session_id: &str) -> Option<&ConversationState> {
        self.conversations.get(session_id)
    }

    pub fn snapshot(&self, session_id: &str) -> Option<&ConversationSnapshot> {
        self.conversations
            .get(session_id)
            .and_then(|c| c.snapshot.as_ref())
    }

    pub fn rows(&self, session_id: &str) -> &[ConversationRow] {
        self.conversations
            .get(session_id)
            .map(|c| c.rows())
            .unwrap_or(&[])
    }

    pub fn row(&self, session_id: &str, row_id: i64) -> Option<&ConversationRow> {
        self.conversations
            .get(session_id)
            .and_then(|c| c.row(row_id))
    }

    pub fn local_prompts_for(&self, session_id: &str) -> Vec<&LocalPromptEcho> {
        self.local_prompts
            .iter()
            .filter(|echo| echo.session_id.as_deref() == Some(session_id))
            .collect()
    }

    /// 草稿发送等待 `sessions.create` 确认期间，先把界面看作会话态以立即开始过渡。
    pub fn has_pending_draft_send(&self) -> bool {
        self.active_session_id.is_none()
            && self.pending_send.as_ref().is_some_and(|pending| {
                pending.session_id.is_none() && pending.stage == PendingSendStage::Creating
            })
    }

    pub fn in_conversation_view(&self) -> bool {
        self.active_session_id.is_some() || self.has_pending_draft_send()
    }

    pub fn is_draft_transition_active(&self) -> bool {
        if self.settings.reduced_motion || now_ms() >= self.draft_transition_until_ms {
            return false;
        }
        self.has_pending_draft_send()
            || (self.draft_promoted_session.is_some()
                && self.active_session_id == self.draft_promoted_session)
    }

    /// 草稿过渡窗口到期时触发一次重绘；未到期时返回剩余毫秒数供单次 wake_after。
    pub fn advance_draft_transition_window(&mut self) -> (bool, Option<u64>) {
        if !self.draft_transition_wake_pending {
            return (false, None);
        }
        let now = now_ms();
        if self.settings.reduced_motion || now >= self.draft_transition_until_ms {
            self.draft_transition_wake_pending = false;
            return (true, None);
        }
        (false, Some((self.draft_transition_until_ms - now) as u64))
    }

    fn is_in_draft_promotion(&mut self, session_id: &str) -> bool {
        if self.draft_promoted_session.as_deref() != Some(session_id) {
            return false;
        }
        let within_window = now_ms() < self.draft_transition_until_ms;
        let send_still_in_flight = self
            .pending_send
            .as_ref()
            .is_some_and(|pending| pending.session_id.as_deref() == Some(session_id));
        if within_window || send_still_in_flight {
            true
        } else {
            self.draft_promoted_session = None;
            self.draft_transition_until_ms = 0;
            false
        }
    }

    /// 乐观草稿态下的本地用户消息回显（对应当前 Creating 阶段的 pending_send）。
    pub fn draft_local_prompts(&self) -> Vec<&LocalPromptEcho> {
        let Some(local_id) = self
            .pending_send
            .as_ref()
            .filter(|pending| {
                pending.session_id.is_none() && pending.stage == PendingSendStage::Creating
            })
            .map(|pending| pending.local_id.as_str())
        else {
            return Vec::new();
        };
        self.local_prompts
            .iter()
            .filter(|echo| echo.session_id.is_none() && echo.local_id == local_id)
            .collect()
    }

    pub fn matched_local_id_for_row(&self, session_id: &str, row_id: i64) -> Option<&str> {
        self.matched_user_rows
            .get(&(session_id.to_string(), row_id))
            .map(String::as_str)
    }

    pub fn has_matched_user_rows_for(&self, session_id: &str) -> bool {
        self.matched_user_rows
            .keys()
            .any(|(sid, _)| sid.as_str() == session_id)
    }

    fn reconcile_local_prompts(&mut self, session_id: &str) {
        if !self
            .local_prompts
            .iter()
            .any(|echo| echo.session_id.as_deref() == Some(session_id))
        {
            return;
        }
        let rows: Vec<(i64, String, usize)> = self
            .rows(session_id)
            .iter()
            .filter(|row| row.kind == "userInput")
            .map(|row| {
                let text = row.text.as_deref().unwrap_or("").trim().to_string();
                let attachment_count = row
                    .extra
                    .get("attachments")
                    .and_then(Value::as_array)
                    .map(|items| items.len())
                    .unwrap_or(0);
                (row.row_id, text, attachment_count)
            })
            .collect();
        if rows.is_empty() {
            return;
        }
        let echoes = self.local_prompts.clone();
        let mut remove_indices = Vec::new();
        for (index, echo) in echoes.into_iter().enumerate() {
            if echo.session_id.as_deref() != Some(session_id) {
                continue;
            }
            let echo_text = echo.text.trim();
            let mut found_key = None;
            for (row_id, row_text, attachment_count) in &rows {
                if *row_id <= echo.known_max_row_id {
                    continue;
                }
                let key = (session_id.to_string(), *row_id);
                if self.matched_user_rows.contains_key(&key) {
                    continue;
                }
                let matches = if !echo_text.is_empty() || !row_text.is_empty() {
                    row_text.as_str() == echo_text
                } else {
                    *attachment_count == echo.attachment_names.len()
                };
                if matches {
                    found_key = Some(key);
                    break;
                }
            }
            if let Some(key) = found_key {
                self.matched_user_rows.insert(key, echo.local_id.clone());
                remove_indices.push(index);
            }
        }
        while self.matched_user_rows.len() > 64 {
            let Some(oldest_key) = self
                .matched_user_rows
                .keys()
                .min_by_key(|(_, row_id)| *row_id)
                .cloned()
            else {
                break;
            };
            self.matched_user_rows.remove(&oldest_key);
        }
        if !remove_indices.is_empty() {
            let mut index = 0usize;
            self.local_prompts.retain(|_| {
                let keep = !remove_indices.contains(&index);
                index += 1;
                keep
            });
        }
    }

    fn update_thinking_auto_collapse(&mut self, session_id: &str, allow_collapse: bool) {
        let current: HashSet<(String, i64)> = self
            .rows(session_id)
            .iter()
            .filter(|row| row.kind == "reasoning" && row.is_streaming())
            .map(|row| (session_id.to_string(), row.row_id))
            .collect();
        if allow_collapse {
            let completed: Vec<(String, i64)> = self
                .thinking_prev_streaming
                .iter()
                .filter(|(sid, row_id)| {
                    sid.as_str() == session_id
                        && !current.contains(&(session_id.to_string(), *row_id))
                })
                .cloned()
                .collect();
            for (sid, row_id) in completed {
                let key = (sid.clone(), row_id);
                if self.is_thinking_expanded(&sid, row_id)
                    && !self.thinking_user_toggled.contains(&key)
                {
                    self.set_thinking_expanded(&sid, row_id, false);
                }
            }
        }
        self.thinking_prev_streaming
            .retain(|(sid, _)| sid.as_str() != session_id);
        self.thinking_prev_streaming.extend(current);
    }

    pub fn is_session_streaming(&self, session_id: &str) -> bool {
        self.conversations
            .get(session_id)
            .map(|c| c.streaming)
            .unwrap_or(false)
    }

    fn sync_active_permissions(&mut self) {
        let pending: Vec<PendingInteraction> = self
            .active_session_id
            .as_ref()
            .and_then(|sid| self.conversations.get(sid))
            .map(|c| {
                c.pending_permissions
                    .iter()
                    .filter(|interaction| interaction.permission_payload().is_some())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        self.permissions.replace(pending);
    }

    // ── Thinking / tool disclosure folds ────────────────────────────────────

    fn key(session_id: &str, row_id: i64) -> (String, i64) {
        (session_id.to_string(), row_id)
    }

    fn disclosure_closing_deadline(&self) -> Option<f64> {
        if self.last_poll_now > 0.0 {
            Some(self.last_poll_now + 0.40)
        } else {
            None
        }
    }

    fn thinking_opening_deadline(&self) -> Option<f64> {
        if self.last_poll_now > 0.0 {
            Some(self.last_poll_now + 0.20)
        } else {
            None
        }
    }

    pub fn toggle_thinking(&mut self, session_id: &str, row_id: i64) -> bool {
        let key = Self::key(session_id, row_id);
        self.thinking_user_toggled.insert(key.clone());
        if self.thinking_expanded.contains(&key) {
            self.thinking_expanded.remove(&key);
            self.thinking_opening.remove(&key);
            let deadline = self.disclosure_closing_deadline();
            self.thinking_closing.insert(key, deadline);
            false
        } else {
            self.thinking_expanded.insert(key.clone());
            self.thinking_closing.remove(&key);
            let opening = self.thinking_opening_deadline();
            self.thinking_opening.insert(key, opening);
            true
        }
    }

    pub fn set_thinking_expanded(&mut self, session_id: &str, row_id: i64, open: bool) {
        let key = Self::key(session_id, row_id);
        if open {
            self.thinking_expanded.insert(key.clone());
            self.thinking_closing.remove(&key);
            let opening = self.thinking_opening_deadline();
            self.thinking_opening.insert(key, opening);
        } else {
            self.thinking_expanded.remove(&key);
            self.thinking_opening.remove(&key);
            let deadline = self.disclosure_closing_deadline();
            self.thinking_closing.insert(key, deadline);
        }
    }

    pub fn is_thinking_expanded(&self, session_id: &str, row_id: i64) -> bool {
        self.thinking_expanded
            .contains(&Self::key(session_id, row_id))
    }

    pub fn is_thinking_opening(&self, session_id: &str, row_id: i64) -> bool {
        self.thinking_opening
            .contains_key(&Self::key(session_id, row_id))
    }

    pub fn is_thinking_settled_open(&self, session_id: &str, row_id: i64) -> bool {
        self.is_thinking_expanded(session_id, row_id)
            && !self.is_thinking_opening(session_id, row_id)
    }

    pub fn is_thinking_closing(&self, session_id: &str, row_id: i64) -> bool {
        self.thinking_closing
            .contains_key(&Self::key(session_id, row_id))
    }

    pub fn is_thinking_mounted(&self, session_id: &str, row_id: i64) -> bool {
        self.is_thinking_expanded(session_id, row_id)
            || self.is_thinking_closing(session_id, row_id)
    }

    pub fn toggle_tool(&mut self, session_id: &str, row_id: i64) -> bool {
        let key = Self::key(session_id, row_id);
        if self.tool_expanded.contains(&key) {
            self.tool_expanded.remove(&key);
            let deadline = self.disclosure_closing_deadline();
            self.tool_closing.insert(key, deadline);
            false
        } else {
            self.tool_expanded.insert(key.clone());
            self.tool_closing.remove(&key);
            true
        }
    }

    pub fn set_tool_expanded(&mut self, session_id: &str, row_id: i64, open: bool) {
        let key = Self::key(session_id, row_id);
        if open {
            self.tool_expanded.insert(key.clone());
            self.tool_closing.remove(&key);
        } else {
            self.tool_expanded.remove(&key);
            let deadline = self.disclosure_closing_deadline();
            self.tool_closing.insert(key, deadline);
        }
    }

    pub fn is_tool_expanded(&self, session_id: &str, row_id: i64) -> bool {
        self.tool_expanded.contains(&Self::key(session_id, row_id))
    }

    pub fn is_tool_closing(&self, session_id: &str, row_id: i64) -> bool {
        self.tool_closing
            .contains_key(&Self::key(session_id, row_id))
    }

    pub fn is_tool_mounted(&self, session_id: &str, row_id: i64) -> bool {
        self.is_tool_expanded(session_id, row_id) || self.is_tool_closing(session_id, row_id)
    }

    pub fn advance_disclosure_closings(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        self.last_poll_now = now;
        let has_disclosures = !self.thinking_closing.is_empty()
            || !self.tool_closing.is_empty()
            || !self.thinking_opening.is_empty();
        let has_copied = self.copied_key.is_some();
        if !has_disclosures && !has_copied {
            return false;
        }
        for value in self.thinking_closing.values_mut() {
            if value.is_none() {
                *value = Some(now + 0.40);
            }
        }
        for value in self.tool_closing.values_mut() {
            if value.is_none() {
                *value = Some(now + 0.40);
            }
        }
        for value in self.thinking_opening.values_mut() {
            if value.is_none() {
                *value = Some(now + 0.20);
            }
        }
        let mut min_until = f64::INFINITY;
        for value in self.thinking_closing.values() {
            if let Some(until) = value {
                if *until > now && *until < min_until {
                    min_until = *until;
                }
            }
        }
        for value in self.tool_closing.values() {
            if let Some(until) = value {
                if *until > now && *until < min_until {
                    min_until = *until;
                }
            }
        }
        for value in self.thinking_opening.values() {
            if let Some(until) = value {
                if *until > now && *until < min_until {
                    min_until = *until;
                }
            }
        }
        let before =
            self.thinking_closing.len() + self.tool_closing.len() + self.thinking_opening.len();
        self.thinking_closing
            .retain(|_, until| until.as_ref().is_some_and(|deadline| *deadline > now));
        self.tool_closing
            .retain(|_, until| until.as_ref().is_some_and(|deadline| *deadline > now));
        self.thinking_opening
            .retain(|_, until| until.as_ref().is_some_and(|deadline| *deadline > now));
        let after =
            self.thinking_closing.len() + self.tool_closing.len() + self.thinking_opening.len();
        let mut changed = after < before;
        if self.copied_key.is_some() {
            if self.copied_until.is_none() {
                self.copied_until = Some(now + 2.0);
            }
            if let Some(until) = self.copied_until {
                if now >= until {
                    self.copied_key = None;
                    self.copied_until = None;
                    changed = true;
                } else if until < min_until {
                    min_until = until;
                }
            }
        }
        if after > 0 || self.copied_key.is_some() {
            let remaining = if min_until.is_finite() {
                (min_until - now).max(0.016)
            } else {
                0.016
            };
            tx.wake_after(std::time::Duration::from_secs_f64(remaining));
        }
        changed
    }

    pub fn collapse_session_disclosures(&mut self, session_id: &str) {
        self.thinking_expanded.retain(|(sid, _)| sid != session_id);
        self.tool_expanded.retain(|(sid, _)| sid != session_id);
        self.thinking_closing
            .retain(|(sid, _), _| sid != session_id);
        self.tool_closing.retain(|(sid, _), _| sid != session_id);
        self.thinking_opening
            .retain(|(sid, _), _| sid != session_id);
    }

    pub fn collapse_all_disclosures(&mut self) {
        self.thinking_expanded.clear();
        self.tool_expanded.clear();
        self.thinking_closing.clear();
        self.tool_closing.clear();
        self.thinking_opening.clear();
    }

    // ── Bridge lifecycle ────────────────────────────────────────────────────

    /// Spawn and attach the Node bridge (or no-bridge inert client).
    pub fn start_bridge(&mut self, config: &BridgeConfig) -> bool {
        self.connection.mode = Some(config.mode);
        self.last_prewarmed_workspace = None;
        if !config.mode.is_active() {
            self.connection.status = BridgeStatus::Disconnected;
            return false;
        }
        match BridgeClient::spawn(config.clone()) {
            Ok(mut client) => {
                let params = HelloParams {
                    client: Some("zcode-rune".into()),
                    version: Some(env!("CARGO_PKG_VERSION").into()),
                };
                match client.hello(&params) {
                    Ok(_) => self.connection.requests_sent += 1,
                    Err(err) => self.record_client_error("bridge.hello_failed", &err.to_string()),
                }
                self.bridge = Some(client);
                true
            }
            Err(err) => {
                let mut message = err.to_string();
                if message.contains("failed to spawn")
                    && !message.contains("Node 24")
                    && !message.contains("ZCODE_RUNE_NODE")
                {
                    message.push_str(
                        "; Node.js 24+ is required (pass --node <path> or set ZCODE_RUNE_NODE, or bundle Node 24 beside the executable)",
                    );
                }
                self.connection.status = BridgeStatus::Failed;
                self.connection.last_error = Some(BridgeError {
                    code: "bridge.spawn_failed".into(),
                    message,
                    details: Some(serde_json::json!({ "mode": config.mode.as_str() })),
                    retryable: Some(true),
                });
                false
            }
        }
    }

    pub fn attach_bridge(&mut self, client: BridgeClient) {
        self.connection.mode = Some(client.mode());
        self.bridge = Some(client);
    }

    pub fn stop_bridge(&mut self) {
        if let Some(mut client) = self.bridge.take() {
            client.close();
        }
        self.last_prewarmed_workspace = None;
        if self.connection.status == BridgeStatus::Ready {
            self.connection.status = BridgeStatus::Exited;
        }
    }

    pub fn set_bridge_waker(&mut self, waker: rune::Waker) {
        if let Some(client) = self.bridge.as_mut() {
            client.set_waker(waker);
        }
    }

    fn record_client_error(&mut self, code: &str, message: &str) {
        let err = BridgeError {
            code: code.to_string(),
            message: message.to_string(),
            details: None,
            retryable: Some(false),
        };
        self.set_last_error(Some(err.clone()));
        self.connection.last_error = Some(err);
    }

    /// Drain bridge stdout/stderr, apply events/responses, update connection.
    /// Returns true when any UI-visible state changed.
    pub fn poll_bridge(&mut self) -> bool {
        let Some(client) = self.bridge.as_mut() else {
            return false;
        };
        let outputs = client.drain_output();
        let exit_code = client.try_exit_code();
        let stderr_tail = client.stderr_tail(40);
        if outputs.is_empty() && exit_code.is_none() && stderr_tail == self.connection.stderr_tail {
            return false;
        }
        let mut changed = false;
        let mut lines = Vec::new();
        let mut saw_closed = false;
        for output in outputs {
            changed = true;
            match output {
                BridgeOutput::Line(line) => lines.push(line),
                BridgeOutput::Stderr(line) => {
                    if self.connection.stderr_tail.len() >= 40 {
                        self.connection.stderr_tail.remove(0);
                    }
                    self.connection.stderr_tail.push(line);
                }
                BridgeOutput::Closed => saw_closed = true,
            }
        }
        if !stderr_tail.is_empty() {
            self.connection.stderr_tail = stderr_tail;
        }
        if let Some(code) = exit_code {
            if self.connection.exit_code != Some(code) {
                self.connection.exit_code = Some(code);
                self.last_prewarmed_workspace = None;
                changed = true;
            }
        }
        if saw_closed {
            self.connection.stdout_closed = true;
            self.last_prewarmed_workspace = None;
            match self.connection.status {
                BridgeStatus::Ready => self.connection.status = BridgeStatus::Exited,
                BridgeStatus::Disconnected => self.connection.status = BridgeStatus::Failed,
                _ => {}
            }
            changed = true;
        }
        for line in lines {
            if self.ingest_line(&line) {
                changed = true;
            }
        }
        changed
    }

    /// Parse and apply one NDJSON line from the bridge.
    pub fn ingest_line(&mut self, line: &str) -> bool {
        self.bridge_lines_received += 1;
        let parsed = match IncomingLine::parse(line) {
            Ok(parsed) => parsed,
            Err(err) => {
                self.set_last_error(Some(BridgeError {
                    code: "client.invalid_json".into(),
                    message: err.to_string(),
                    details: None,
                    retryable: Some(false),
                }));
                return true;
            }
        };
        let method = match parsed.id {
            Some(id) => self.bridge.as_mut().and_then(|c| c.take_pending_method(id)),
            None => None,
        };
        self.ingest_parsed(parsed, method)
    }

    /// Apply a pre-parsed incoming line (with an optional originating method).
    pub fn ingest_parsed(&mut self, parsed: IncomingLine, method: Option<String>) -> bool {
        if parsed.event.as_deref() == Some("bridge.ready") {
            let caps = parsed
                .params
                .as_ref()
                .and_then(|params| params.get("capabilities"));
            self.capture_capabilities(caps);
        }
        match parsed.into_message() {
            IncomingMessage::ResponseOk { id, result } => {
                self.connection.responses_ok += 1;
                self.apply_response_ok(id, method.as_deref(), result);
                true
            }
            IncomingMessage::ResponseErr { id, error } => {
                self.connection.responses_err += 1;
                if method.as_deref() == Some("agent.prewarm") {
                    // 预热失败不打扰用户，清掉记录等 provider/登录就绪后再重试。
                    self.last_prewarmed_workspace = None;
                    self.m3.clear_loading("agent.prewarm");
                    return true;
                }
                self.connection.last_error = Some(error.clone());
                self.set_last_error(Some(error.clone()));
                if id.is_some_and(|request_id| self.pending_edit_request_id == Some(request_id)) {
                    self.pending_edit_request_id = None;
                }
                if let Some(method_name) = method.as_deref() {
                    self.handle_pending_send_response_err(id, method_name, &error);
                    self.m3.clear_loading(method_name);
                    match method_name {
                        "session.loadOlder" => {
                            self.loading_older = false;
                            self.loading_older_request = None;
                        }
                        "files.search" => {
                            self.mention_files_request = None;
                        }
                        "commands.list" => {
                            self.commands_loaded_workspace = None;
                            self.commands_request_key = None;
                            self.m3
                                .handle_m3_error_with_id(method_name, id, &error.message);
                        }
                        "session.editQuery" | "queue.edit" => {
                            // Keep editing_row/editing_queue_item and composer draft;
                            // only release the in-flight edit request guard.
                            self.pending_edit_request_id = None;
                        }
                        "git.push" | "git.pull" | "git.fetch" | "git.createBranch"
                        | "git.deleteBranch" | "git.stash" | "git.stashPop" | "git.log" => {
                            self.git_busy = None;
                        }
                        "files.write" => {
                            self.pending_file_save = None;
                            self.pending_new_entry = None;
                            self.file_saving = false;
                        }
                        "files.createDir" => {
                            self.pending_new_entry = None;
                        }
                        "files.rename" => {
                            self.pending_file_rename = None;
                        }
                        "files.delete" => {
                            self.pending_file_delete = None;
                        }
                        "files.searchText" => {
                            self.project_search_loading = false;
                            self.project_search_request_id = Some(0);
                        }
                        "files.read" => {
                            let message = if error.message.trim().is_empty() {
                                error.code.clone()
                            } else {
                                error.message.clone()
                            };
                            self.preview.loading = false;
                            self.preview.error = Some(message);
                            self.preview.file = None;
                            self.file_edit_mode = false;
                            self.file_dirty = false;
                            self.file_saving = false;
                            self.pending_file_save = None;
                        }
                        _ => {
                            self.m3
                                .handle_m3_error_with_id(method_name, id, &error.message);
                        }
                    }
                    if let Some(request_id) = id {
                        self.pending_session_mutations.remove(&request_id);
                    }
                } else if self
                    .pending_send
                    .as_ref()
                    .is_some_and(|pending| pending.request_id == id)
                {
                    self.restore_pending_send();
                }
                true
            }
            IncomingMessage::Event(ev) => {
                self.connection.events_received += 1;
                self.bridge_events_received += 1;
                self.apply_bridge_event(ev)
            }
            IncomingMessage::UnknownEvent { event, .. } => {
                self.connection.last_unknown_event = Some(event);
                true
            }
            IncomingMessage::Malformed(msg) => {
                self.set_last_error(Some(BridgeError {
                    code: "client.malformed_line".into(),
                    message: msg,
                    details: None,
                    retryable: Some(false),
                }));
                true
            }
        }
    }

    fn decode<T: DeserializeOwned>(&mut self, method: &str, value: &Value) -> Option<T> {
        match serde_json::from_value::<T>(value.clone()) {
            Ok(parsed) => Some(parsed),
            Err(err) => {
                self.set_last_error(Some(BridgeError {
                    code: "client.invalid_result".into(),
                    message: format!("{method}: {err}"),
                    details: None,
                    retryable: Some(false),
                }));
                None
            }
        }
    }

    fn apply_response_ok(&mut self, id: u64, method: Option<&str>, result: Value) {
        let mut result = result;
        if method == Some("models.list") {
            redact_api_keys(&mut result);
        }
        self.last_result = Some(result.clone());
        let Some(method) = method else { return };
        self.m3.clear_loading(method);
        self.m3.errors.remove(method);
        self.m3
            .errors
            .remove(crate::m3_state::domain_key_for(method));
        match method {
            "hello" => {
                self.capture_capabilities(result.pointer("/info/capabilities"));
                if let Some(res) = self.decode::<HelloResult>(method, &result) {
                    let demo = res.info.is_demo() || res.info.capabilities.demo;
                    self.connection.mode = Some(if demo {
                        BridgeMode::Demo
                    } else {
                        BridgeMode::Live
                    });
                    self.connection.info = Some(res.info);
                    if self.connection.status == BridgeStatus::Disconnected {
                        self.connection.status = BridgeStatus::Ready;
                    }
                }
            }
            "ping" => {
                if let Some(res) = self.decode::<PingResult>(method, &result) {
                    self.connection.last_pong_at = Some(res.now);
                    self.connection.last_pong_nonce = res.nonce;
                }
            }
            "agent.prewarm" => {
                if result.get("available").and_then(Value::as_bool) == Some(false) {
                    self.last_prewarmed_workspace = None;
                }
            }
            "projects.list" => {
                if let Some(res) = self.decode::<ProjectsListResult>(method, &result) {
                    self.set_projects(res.projects);
                    self.projects_dirty = false;
                }
                self.maybe_prewarm_draft_agent();
            }
            "projects.open" => {
                if let Some(res) = self.decode::<ProjectsOpenResult>(method, &result) {
                    self.active_project_id = Some(res.project.id.clone());
                    self.upsert_project(res.project);
                    self.projects_dirty = false;
                    let _ = self.request_sessions_list(
                        None,
                        None,
                        self.include_archived_sessions,
                        false,
                    );
                }
                self.maybe_prewarm_draft_agent();
            }
            "projects.remove" => {
                if let Some(res) = self.decode::<ProjectsRemoveResult>(method, &result) {
                    if res.removed {
                        self.remove_project(&res.project_id);
                    }
                }
            }
            "sessions.list" => {
                if let Some(res) = self.decode::<SessionsListResult>(method, &result) {
                    self.set_sessions(res.sessions);
                    self.sessions_dirty = false;
                    self.after_sessions_loaded();
                }
            }
            "sessions.create" => {
                if let Some(res) = self.decode::<SessionsCreateResult>(method, &result) {
                    let session_id = res.session_id.clone();
                    let pending_matches =
                        self.pending_send_matches(Some(id), PendingSendStage::Creating);
                    let was_optimistic_draft = pending_matches && self.active_session_id.is_none();
                    let pending_local_id = if pending_matches {
                        self.pending_send
                            .as_ref()
                            .map(|pending| pending.local_id.clone())
                            .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    if pending_matches {
                        if let Some(pending) = self.pending_send.as_mut() {
                            pending.session_id = Some(session_id.clone());
                            if !res.workspace_path.is_empty() {
                                pending.workspace_path = res.workspace_path.clone();
                            }
                            if res.workspace_identity.is_some() {
                                pending.workspace_identity = res.workspace_identity.clone();
                            }
                            pending.stage = PendingSendStage::Subscribing;
                            pending.request_id = None;
                        }
                    }
                    let mut summary = if let Some(existing) = self
                        .sessions
                        .iter()
                        .find(|session| session.session_id == session_id)
                        .cloned()
                    {
                        let mut updated = existing;
                        if res.project_id.is_some() {
                            updated.project_id = res.project_id.clone();
                        }
                        if !res.workspace_path.is_empty() {
                            updated.workspace_path = res.workspace_path.clone();
                        }
                        if res.workspace_identity.is_some() {
                            updated.workspace_identity = res.workspace_identity.clone();
                        }
                        updated
                    } else {
                        let now = now_ms();
                        let title = t(self.locale, "taskList.untitled");
                        SessionSummary {
                            session_id: session_id.clone(),
                            project_id: res.project_id.clone(),
                            host_id: "local".into(),
                            workspace_path: res.workspace_path.clone(),
                            workspace_identity: res.workspace_identity.clone(),
                            title,
                            created_at: now,
                            updated_at: now,
                            ..Default::default()
                        }
                    };
                    if pending_matches && !pending_local_id.is_empty() {
                        summary.phase = Some("prewarming".into());
                        summary.status = Some("running".into());
                    }
                    let prev_transition_until = self.draft_transition_until_ms;
                    let prev_wake_pending = self.draft_transition_wake_pending;
                    // 乐观草稿/空白草稿新建会话时，新会话直接替换当前 Workspace(None) 历史项，
                    // 不额外插入重复条目；乐观过渡标志仍由下方分支原样保留。
                    // 仅当当前历史指针确实停在 Workspace(None) 时才原地替换，避免等待创建期间切到其他页后被覆盖。
                    let replace_workspace_entry = (was_optimistic_draft
                        || self.active_session_id.is_none())
                        && matches!(
                            self.nav_history.get(self.nav_index),
                            Some(NavEntry::Workspace(None))
                        );
                    self.upsert_session(summary);
                    if replace_workspace_entry {
                        self.select_session_inner(&session_id, false);
                        self.replace_current_nav_entry(NavEntry::Workspace(Some(
                            session_id.clone(),
                        )));
                    } else {
                        self.select_session(&session_id);
                    }
                    if was_optimistic_draft {
                        // 原地提升乐观草稿会话：关闭 settle 并保留过渡截止窗口，让草稿提交时启动的 spring 继续运行。
                        self.pending_settle = false;
                        self.suppress_next_active_settle = true;
                        self.draft_promoted_session = Some(session_id.clone());
                        self.draft_transition_until_ms = prev_transition_until;
                        self.draft_transition_wake_pending = prev_wake_pending;
                        self.stream_delta_pending = false;
                        // 刚由草稿提升的新会话已携带本次提交的 mode/plan，首帧快照不再反向覆盖草稿（对齐官方 draft-promotion）。
                        let conv = self.conversations.entry(session_id.clone()).or_default();
                        if conv.session_id.is_empty() {
                            conv.session_id = session_id.clone();
                        }
                        conv.observed_config.synced = true;
                    }
                    if pending_matches && !pending_local_id.is_empty() {
                        if let Some(echo) = self
                            .local_prompts
                            .iter_mut()
                            .find(|echo| echo.local_id == pending_local_id)
                        {
                            echo.session_id = Some(session_id.clone());
                        }
                    }
                    match self.request_session_subscribe(&session_id) {
                        Ok(Some(req_id)) => {
                            if pending_matches {
                                if let Some(pending) = self.pending_send.as_mut() {
                                    pending.request_id = Some(req_id);
                                }
                            }
                        }
                        Ok(None) => {
                            if pending_matches {
                                self.restore_pending_send();
                                self.set_client_error(
                                    "composer.subscribe_failed",
                                    "bridge is not connected",
                                );
                            }
                        }
                        Err(err) => {
                            if pending_matches {
                                self.restore_pending_send();
                                self.set_client_error("composer.subscribe_failed", err.to_string());
                            }
                        }
                    }
                } else if self.pending_send_matches(Some(id), PendingSendStage::Creating) {
                    self.restore_pending_send();
                }
            }
            "sessions.rename" => {
                if let Some(res) = self.decode::<SessionsRenameResult>(method, &result) {
                    self.upsert_session(res.session);
                    self.cancel_rename_session();
                }
            }
            "sessions.delete" => {
                if let Some(res) = self.decode::<SessionsDeleteResult>(method, &result) {
                    if res.deleted {
                        self.remove_session(&res.session_id);
                    }
                }
            }
            "session.subscribe" => {
                if let Some(res) = self.decode::<SessionSubscribeResult>(method, &result) {
                    let session_id = res.session_id.clone();
                    let conv = self.conversations.entry(session_id.clone()).or_default();
                    if conv.session_id.is_empty() {
                        conv.session_id = res.session_id;
                    }
                    if conv.workspace_path.is_empty() {
                        conv.workspace_path = res.workspace_path;
                    }
                    conv.subscription_id = Some(res.subscription_id);
                    conv.topic = Some(res.topic);
                    if !res.log_epoch.is_empty() {
                        conv.log_epoch = res.log_epoch;
                    }
                    if self.pending_send_matches(Some(id), PendingSendStage::Subscribing) {
                        self.send_pending_after_subscribe();
                    }
                } else if self.pending_send_matches(Some(id), PendingSendStage::Subscribing) {
                    self.restore_pending_send();
                }
            }
            "session.unsubscribe" => {
                let _ = self.decode::<SessionUnsubscribeResult>(method, &result);
            }
            "session.send" | "session.cancel" | "session.replyPermission" => {
                if let Some(res) = self.decode::<CommandAckResult>(method, &result) {
                    let ack = res.ack;
                    if method == "session.replyPermission" {
                        self.permissions.submitting = false;
                        self.stream_delta_pending = true;
                        if !ack.is_accepted() {
                            let code = ack
                                .reason_code
                                .clone()
                                .filter(|code| !code.trim().is_empty())
                                .unwrap_or_else(|| "command.rejected".to_string());
                            let message = ack
                                .message
                                .clone()
                                .filter(|message| !message.trim().is_empty())
                                .unwrap_or_else(|| self.tr("chat.permission.responseFailed"));
                            self.set_client_error(&code, message);
                        }
                    }
                    if method == "session.send"
                        && self.pending_send_matches(Some(id), PendingSendStage::Sending)
                    {
                        self.pending_send = None;
                    }
                    self.last_ack = Some(ack);
                } else if method == "session.replyPermission" {
                    self.permissions.submitting = false;
                } else if method == "session.send"
                    && self.pending_send_matches(Some(id), PendingSendStage::Sending)
                {
                    self.restore_pending_send();
                }
            }
            "models.list" => {
                if let Some(res) = self.decode::<ModelsListResult>(method, &result) {
                    self.models.apply_list(res);
                }
                self.models_loaded = true;
                if !self.has_available_model() {
                    self.last_prewarmed_workspace = None;
                }
                self.maybe_prewarm_draft_agent();
            }
            "models.select" => {
                if let Some(res) = self.decode::<ModelsSelectResult>(method, &result) {
                    let selection = res.selection;
                    if res.scope == "session" {
                        self.models.set_active(selection.clone());
                        if let Some(session_id) = self.active_session_id.clone() {
                            if let Some(session) = self
                                .sessions
                                .iter_mut()
                                .find(|s| s.session_id == session_id)
                            {
                                session.provider = Some(selection.provider_id.clone());
                                session.model = Some(selection.model_id.clone());
                                session.thought_level =
                                    selection.reasoning_level().map(ToOwned::to_owned);
                            }
                            if let Some(conv) = self.conversations.get_mut(&session_id) {
                                if let Some(snap) = conv.snapshot.as_mut() {
                                    snap.config.provider = selection.provider_id.clone();
                                    snap.config.model = selection.model_id.clone();
                                    if let Some(level) = selection.reasoning_level() {
                                        snap.config.thought = level.to_string();
                                    }
                                    snap.config.model_selection = Some(selection);
                                }
                            }
                        }
                    } else {
                        self.models.set_default(selection);
                    }
                }
            }
            "files.list" => {
                if let Some(res) = self.decode::<FilesListResult>(method, &result) {
                    self.files.apply_list(res);
                }
            }
            "files.read" => {
                if let Some(read) = self.decode::<FileReadResult>(method, &result) {
                    let (slice, meta) = read.into_parts();
                    let current_path = self
                        .preview
                        .path
                        .as_deref()
                        .or_else(|| self.preview.file.as_ref().map(|file| file.path.as_str()));
                    let file_path_changed = self
                        .preview
                        .file
                        .as_ref()
                        .is_some_and(|file| file.path != slice.path);
                    if current_path != Some(slice.path.as_str()) || file_path_changed {
                        self.reset_preview_file_modes();
                    }
                    self.files.apply_read_with_meta(slice.clone(), meta.clone());
                    if self.preview.open {
                        self.preview.set_file_with_meta(slice, meta);
                    }
                }
            }
            "files.write" => {
                let save = self.pending_file_save.take();
                let new_entry = self.pending_new_entry.take();
                let save = match save {
                    Some(pending) if pending.request_id == id => Some(pending),
                    Some(pending) => {
                        self.pending_file_save = Some(pending);
                        None
                    }
                    None => None,
                };
                let new_entry = match new_entry {
                    Some(pending) if pending.request_id == id => Some(pending),
                    Some(pending) => {
                        self.pending_new_entry = Some(pending);
                        None
                    }
                    None => None,
                };
                let had_save = save.is_some();
                let had_new_entry = new_entry.is_some() || self.pending_new_entry.is_some();
                if let Some(res) = self.decode::<FilesWriteResult>(method, &result) {
                    if res.ok {
                        if let Some(pending) = save {
                            self.file_saving = false;
                            self.file_dirty = false;
                            self.apply_saved_file_content(&pending.path, &pending.content);
                        } else if !had_new_entry && self.pending_file_save.is_none() {
                            self.file_saving = false;
                            self.file_dirty = false;
                            if let Some(path) = self.active_preview_file_path() {
                                let content = self.file_editor.text.clone();
                                self.apply_saved_file_content(&path, &content);
                            }
                        }
                        if let Some(pending) = new_entry {
                            self.refresh_files_after_mutation(Some(pending.list_path));
                        }
                    } else {
                        if had_save || self.file_saving {
                            self.file_saving = false;
                        }
                        self.set_client_error("files.write_failed", "write failed");
                    }
                } else if had_save {
                    self.file_saving = false;
                }
            }
            "files.createDir" => {
                let pending = self.pending_new_entry.take();
                let list_path = if pending.as_ref().is_some_and(|p| p.request_id == id) {
                    pending.map(|p| p.list_path)
                } else {
                    self.pending_new_entry = pending;
                    None
                };
                if let Some(res) = self.decode::<FilesCreateDirResult>(method, &result) {
                    if res.ok {
                        self.refresh_files_after_mutation(list_path);
                    } else {
                        self.set_client_error("files.createDir_failed", "create directory failed");
                    }
                }
            }
            "files.rename" => {
                let pending = self.pending_file_rename.take();
                let list_path = if pending.as_ref().is_some_and(|p| p.request_id == id) {
                    pending.map(|p| p.list_path)
                } else {
                    self.pending_file_rename = pending;
                    None
                };
                if let Some(res) = self.decode::<FilesRenameResult>(method, &result) {
                    if res.ok {
                        self.refresh_files_after_mutation(list_path);
                    } else {
                        self.set_client_error("files.rename_failed", "rename failed");
                    }
                }
            }
            "files.delete" => {
                let pending = self.pending_file_delete.take();
                let list_path = if pending.as_ref().is_some_and(|p| p.request_id == id) {
                    pending.map(|p| p.list_path)
                } else {
                    self.pending_file_delete = pending;
                    None
                };
                if let Some(res) = self.decode::<FilesDeleteResult>(method, &result) {
                    if res.ok {
                        self.refresh_files_after_mutation(list_path);
                    } else {
                        self.set_client_error("files.delete_failed", "delete failed");
                    }
                }
            }
            "files.searchText" => {
                let tracked = self.project_search_request_id.take();
                let latest = tracked.is_none_or(|tracked_id| tracked_id == id);
                if let Some(res) = self.decode::<FilesSearchTextResult>(method, &result) {
                    if latest {
                        self.project_search_loading = false;
                        self.project_search_results = res.matches;
                    }
                } else if latest {
                    self.project_search_loading = false;
                }
            }
            "git.status" => {
                if let Some(res) = self.decode::<GitStatusResult>(method, &result) {
                    if let Some(ws) = res.summary.get("workspacePath").and_then(Value::as_str) {
                        self.git.workspace_path = Some(ws.to_string());
                    }
                    self.git.apply_status(res);
                }
            }
            "git.diff" => {
                if let Some(diff) = self.decode::<GitDiffResult>(method, &result) {
                    self.git.apply_diff(diff.clone());
                    if self.preview.open && self.preview.tab == PreviewTab::Diff {
                        self.preview.set_diff(diff);
                    }
                }
            }
            "demo.configure" => {
                if let Some(res) = self.decode::<DemoConfigureResult>(method, &result) {
                    if res.rate.is_finite() && res.rate > 0.0 {
                        self.demo_rate = res.rate.clamp(1.0, 2000.0);
                    }
                    if res.chunk_chars > 0 {
                        self.demo_chunk_chars = res.chunk_chars;
                    }
                    self.demo_config = Some(res);
                }
            }
            "demo.replay" => {
                if let Some(res) = self.decode::<DemoReplayResult>(method, &result) {
                    self.demo_last_replay = Some(res);
                }
            }
            "demo.state" => {
                if let Some(res) = self.decode::<DemoStateResult>(method, &result) {
                    self.demo_state = Some(res);
                }
            }
            "terminal.create" => {
                if let Some(res) = self.decode::<TerminalCreateResult>(method, &result) {
                    self.terminal.upsert_created(&res);
                }
            }
            "terminal.write" | "terminal.resize" => {
                let _ = self.decode::<OkResult>(method, &result);
            }
            "terminal.dispose" => {
                let _ = self.decode::<OkResult>(method, &result);
            }
            "git.branches" => {
                if let Some(res) = self.decode::<GitBranchesResult>(method, &result) {
                    self.git.apply_branches(res);
                }
            }
            "git.switchBranch" => {
                if let Some(res) = self.decode::<GitSwitchBranchResult>(method, &result) {
                    if res.ok {
                        self.git.set_current_branch(&res.branch);
                        self.refresh_git_after_mutation();
                    }
                }
            }
            "git.stage" | "git.unstage" | "git.discard" => {
                if let Some(res) = self.decode::<OkResult>(method, &result) {
                    if res.ok {
                        if let Some(ws) = self.git.workspace_path.clone() {
                            let _ = self.request_git_status(&ws);
                        }
                    }
                }
            }
            "git.commit" => {
                if let Some(res) = self.decode::<GitCommitResult>(method, &result) {
                    if res.ok {
                        self.git.last_commit = Some(res);
                        self.commit_message.clear();
                        self.refresh_git_after_mutation();
                    }
                }
            }
            "git.push" => {
                self.git_busy = None;
                if let Some(res) = self.decode::<GitPushResult>(method, &result) {
                    if res.ok {
                        self.refresh_git_after_mutation();
                    } else {
                        let message = res
                            .output
                            .filter(|output| !output.trim().is_empty())
                            .unwrap_or_else(|| "git push failed".to_string());
                        self.set_client_error("git.push_failed", message);
                    }
                }
            }
            "git.pull" => {
                self.git_busy = None;
                if let Some(res) = self.decode::<GitPullResult>(method, &result) {
                    if res.ok {
                        self.refresh_git_after_mutation();
                    } else {
                        let message = res
                            .output
                            .filter(|output| !output.trim().is_empty())
                            .unwrap_or_else(|| "git pull failed".to_string());
                        self.set_client_error("git.pull_failed", message);
                    }
                }
            }
            "git.fetch" => {
                self.git_busy = None;
                if let Some(res) = self.decode::<GitFetchResult>(method, &result) {
                    if res.ok {
                        self.refresh_git_after_mutation();
                    } else {
                        let message = res
                            .output
                            .filter(|output| !output.trim().is_empty())
                            .unwrap_or_else(|| "git fetch failed".to_string());
                        self.set_client_error("git.fetch_failed", message);
                    }
                }
            }
            "git.createBranch" => {
                self.git_busy = None;
                if let Some(res) = self.decode::<GitCreateBranchResult>(method, &result) {
                    if res.ok {
                        if !res.branch.trim().is_empty() {
                            self.git.set_current_branch(&res.branch);
                        }
                        self.new_branch_name.clear();
                        self.refresh_git_after_mutation();
                    } else {
                        self.set_client_error("git.createBranch_failed", "create branch failed");
                    }
                }
            }
            "git.deleteBranch" => {
                self.git_busy = None;
                if let Some(res) = self.decode::<GitDeleteBranchResult>(method, &result) {
                    if res.ok {
                        self.refresh_git_after_mutation();
                    } else {
                        self.set_client_error("git.deleteBranch_failed", "delete branch failed");
                    }
                }
            }
            "git.stash" => {
                self.git_busy = None;
                if let Some(res) = self.decode::<GitStashResult>(method, &result) {
                    if res.ok {
                        self.refresh_git_after_mutation();
                    } else {
                        let message = res
                            .output
                            .filter(|output| !output.trim().is_empty())
                            .unwrap_or_else(|| "git stash failed".to_string());
                        self.set_client_error("git.stash_failed", message);
                    }
                }
            }
            "git.stashPop" => {
                self.git_busy = None;
                if let Some(res) = self.decode::<GitStashPopResult>(method, &result) {
                    if res.ok {
                        self.refresh_git_after_mutation();
                    } else {
                        let message = res
                            .output
                            .filter(|output| !output.trim().is_empty())
                            .unwrap_or_else(|| "git stash pop failed".to_string());
                        self.set_client_error("git.stashPop_failed", message);
                    }
                }
            }
            "git.log" => {
                self.git_busy = None;
                if let Some(res) = self.decode::<GitLogResult>(method, &result) {
                    self.git_log = res.commits;
                }
            }
            "workflow.listRuns" => {
                if let Some(res) = self.decode::<WorkflowListRunsResult>(method, &result) {
                    self.workflows = res.runs;
                    let selected_ok = self
                        .workflow_selected_id
                        .as_deref()
                        .is_some_and(|id| self.workflows.iter().any(|r| r.id == id));
                    if !selected_ok {
                        self.workflow_selected_id = self.workflows.first().map(|r| r.id.clone());
                    }
                }
            }
            "workflow.getRun" => {
                if let Some(res) = self.decode::<WorkflowGetRunResult>(method, &result) {
                    self.upsert_workflow(res.run);
                }
            }
            "browserExt.status" | "browserExt.start" | "browserExt.stop" => {
                if let Some(res) = self.decode::<BrowserExtStatus>(method, &result) {
                    self.browser_ext = res;
                }
            }
            "browserExt.tabs" => {
                if let Some(res) = self.decode::<BrowserExtTabsResult>(method, &result) {
                    self.browser_ext.tabs = res.tabs;
                }
            }
            "browserExt.describe" => {
                if let Some(res) = self.decode::<BrowserExtDescribeResult>(method, &result) {
                    self.browser_backends = res.browsers;
                    self.browser_connected_count = res.connected_count;
                }
            }
            "browserExt.execute" => {
                if let Some(res) = self.decode::<BrowserExtExecuteResult>(method, &result) {
                    if !res.ok {
                        let (code, message) = match res.error.as_ref() {
                            Some(Value::String(message)) => {
                                ("browserExt.execute_failed".to_string(), message.clone())
                            }
                            Some(Value::Object(error)) => (
                                error
                                    .get("code")
                                    .and_then(Value::as_str)
                                    .unwrap_or("browserExt.execute_failed")
                                    .to_string(),
                                error
                                    .get("message")
                                    .and_then(Value::as_str)
                                    .unwrap_or("browser command failed")
                                    .to_string(),
                            ),
                            _ => (
                                "browserExt.execute_failed".to_string(),
                                "browser command failed".to_string(),
                            ),
                        };
                        self.set_client_error(&code, message);
                    }
                    self.browser_execute_result = Some(res);
                }
            }
            "auth.status" => {
                if let Some(mut res) = self.decode::<AuthStatusResult>(method, &result) {
                    // Only auth.startOAuth's authorizeUrl may open the browser;
                    // auth.status loginUrl is informational and can be stale.
                    res.login_url.clear();
                    self.auth = res;
                    if self.auth.authenticated {
                        self.welcome_api_key.clear();
                    }
                }
                self.auth_loaded = true;
            }
            "auth.startOAuth" => {
                if let Some(res) = self.decode::<AuthStartOAuthResult>(method, &result) {
                    self.auth_pending = Some(res);
                }
            }
            "auth.handleCallback" => {
                if let Some(res) = self.decode::<AuthHandleCallbackResult>(method, &result) {
                    if res.ok {
                        self.auth_pending = None;
                        self.welcome_api_key.clear();
                        let _ = self.request_auth_status();
                    }
                }
            }
            "settings.get" | "settings.update" => {
                if let Some(res) = self.decode::<SettingsResult>(method, &result) {
                    self.apply_official_settings(&res.settings);
                }
                let _ = self.m3.handle_m3_response(method, &result);
            }
            "auth.logout" => {
                if let Some(res) = self.decode::<AuthLogoutResult>(method, &result) {
                    if res.ok {
                        let mut auth = res.auth;
                        auth.login_url.clear();
                        self.auth = auth;
                        self.auth_pending = None;
                        let _ = self.request_models_list(None);
                    } else {
                        self.set_client_error("auth.logout_failed", "logout was rejected");
                    }
                }
            }
            "sessions.pin" => {
                let pending = self.pending_session_mutations.remove(&id);
                if let Some(res) = self.decode::<SessionsPinResult>(method, &result) {
                    if res.ok {
                        if let Some(session) = res.session {
                            self.upsert_session(session);
                        } else if let Some(PendingSessionMutation::Pin { session_id, pinned }) =
                            pending
                        {
                            if let Some(session) = self
                                .sessions
                                .iter_mut()
                                .find(|session| session.session_id == session_id)
                            {
                                session.pinned = pinned;
                            }
                        }
                        self.pending_settle = true;
                        self.stream_delta_pending = false;
                    }
                }
            }
            "sessions.archive" => {
                let pending = self.pending_session_mutations.remove(&id);
                if let Some(res) = self.decode::<SessionsArchiveResult>(method, &result) {
                    if res.ok {
                        if let Some(session) = res.session {
                            self.upsert_session(session);
                        } else if let Some(PendingSessionMutation::Archive {
                            session_id,
                            archived,
                        }) = pending
                        {
                            if let Some(session) = self
                                .sessions
                                .iter_mut()
                                .find(|session| session.session_id == session_id)
                            {
                                session.archived = archived;
                            }
                        }
                        self.pending_settle = true;
                        self.stream_delta_pending = false;
                    }
                }
            }
            "sessions.setUnread" => {
                let pending = self.pending_session_mutations.remove(&id);
                if let Some(res) = self.decode::<SessionsSetUnreadResult>(method, &result) {
                    if res.ok {
                        if let Some(session) = res.session {
                            self.upsert_session(session);
                        } else if let Some(PendingSessionMutation::Unread { session_id, unread }) =
                            pending
                        {
                            if let Some(session) = self
                                .sessions
                                .iter_mut()
                                .find(|session| session.session_id == session_id)
                            {
                                session.unread_at = if unread { Some(now_ms()) } else { None };
                            }
                        }
                    }
                }
            }
            "session.loadOlder" => {
                let tracked = self.loading_older_request.take();
                self.loading_older = false;
                if let Some(res) = self.decode::<SessionLoadOlderResult>(method, &result) {
                    let session_id = tracked
                        .and_then(|(tracked_id, session_id)| {
                            (tracked_id == id).then_some(session_id)
                        })
                        .or_else(|| self.active_session_id.clone());
                    if let Some(session_id) = session_id {
                        if let Some(conv) = self.conversations.get_mut(&session_id) {
                            let stale = res.at_log_epoch.as_deref().is_some_and(|epoch| {
                                !conv.log_epoch.is_empty() && epoch != conv.log_epoch
                            });
                            if !stale {
                                if let Some(snapshot) = conv.snapshot.as_mut() {
                                    let mut seen: HashSet<i64> =
                                        snapshot.rows.window.iter().map(|row| row.row_id).collect();
                                    for row in res.rows {
                                        if seen.insert(row.row_id) {
                                            snapshot.rows.window.push(row);
                                        }
                                    }
                                    snapshot.rows.window.sort_by_key(|row| row.row_id);
                                    snapshot.rows.first_row_id =
                                        snapshot.rows.window.first().map(|row| row.row_id);
                                    snapshot.rows.total_count = snapshot
                                        .rows
                                        .total_count
                                        .max(snapshot.rows.window.len() as i64);
                                    snapshot.rows.has_more = res.has_more;
                                }
                                if self.active_session_id.as_deref() == Some(session_id.as_str()) {
                                    self.pending_settle = true;
                                    self.stream_delta_pending = false;
                                }
                            }
                        }
                    }
                }
            }
            "session.replyUserInput" => {
                if let Some(res) = self.decode::<SessionReplyUserInputResult>(method, &result) {
                    if !res.ok {
                        self.set_client_error(
                            "session.replyUserInput_failed",
                            "reply was rejected",
                        );
                    }
                    if let Some(ack) = res.ack {
                        if !ack.is_accepted() {
                            let code = ack
                                .reason_code
                                .clone()
                                .unwrap_or_else(|| "command.rejected".to_string());
                            let message = ack
                                .message
                                .clone()
                                .unwrap_or_else(|| "reply was rejected".to_string());
                            self.set_client_error(&code, message);
                        }
                        self.last_ack = Some(ack);
                    }
                }
            }
            "session.editQuery" => {
                if let Some(res) = self.decode::<SessionCommandResult>(method, &result) {
                    let is_stale = self
                        .pending_edit_request_id
                        .is_some_and(|pending| pending != id);
                    if !is_stale {
                        let accepted = res.ack.as_ref().is_some_and(|ack| ack.is_accepted());
                        let blocked = res
                            .ack
                            .as_ref()
                            .and_then(|ack| ack.result.as_ref())
                            .and_then(|result| result.get("disposition"))
                            .and_then(Value::as_str)
                            == Some("blocked");
                        if accepted && !blocked {
                            if self.editing_row.is_some() {
                                self.editing_row = None;
                                self.composer.clear();
                            }
                        } else {
                            let reason_code = res
                                .ack
                                .as_ref()
                                .and_then(|ack| ack.reason_code.clone())
                                .or_else(|| {
                                    res.ack
                                        .as_ref()
                                        .and_then(|ack| ack.result.as_ref())
                                        .and_then(|result| result.get("reasonCode"))
                                        .and_then(Value::as_str)
                                        .map(ToOwned::to_owned)
                                })
                                .unwrap_or_else(|| {
                                    if blocked {
                                        "session.editQuery_blocked".to_string()
                                    } else {
                                        "session.editQuery_rejected".to_string()
                                    }
                                });
                            let message = res
                                .ack
                                .as_ref()
                                .and_then(|ack| ack.message.clone())
                                .unwrap_or_else(|| {
                                    if blocked {
                                        "edit was blocked".to_string()
                                    } else {
                                        "edit was rejected".to_string()
                                    }
                                });
                            self.set_client_error(&reason_code, message);
                        }
                        self.pending_edit_request_id = None;
                    }
                    if let Some(ack) = res.ack {
                        self.last_ack = Some(ack);
                    }
                }
            }
            "queue.edit" => {
                if let Some(res) = self.decode::<SessionCommandResult>(method, &result) {
                    let is_stale = self
                        .pending_edit_request_id
                        .is_some_and(|pending| pending != id);
                    if !is_stale {
                        let accepted = res.ack.as_ref().is_some_and(|ack| ack.is_accepted());
                        if accepted {
                            if self.editing_queue_item.is_some() {
                                self.editing_queue_item = None;
                                self.composer.clear();
                            }
                        } else {
                            let code = res
                                .ack
                                .as_ref()
                                .and_then(|ack| ack.reason_code.clone())
                                .unwrap_or_else(|| "queue.edit_rejected".to_string());
                            let message = res
                                .ack
                                .as_ref()
                                .and_then(|ack| ack.message.clone())
                                .unwrap_or_else(|| "queue edit was rejected".to_string());
                            self.set_client_error(&code, message);
                        }
                        self.pending_edit_request_id = None;
                    }
                    if let Some(ack) = res.ack {
                        self.last_ack = Some(ack);
                    }
                }
            }
            "session.fork"
            | "session.rewindFiles"
            | "queue.delete"
            | "queue.sendNow"
            | "queue.setAutoDrain"
            | "queue.setFollowupMode" => {
                if let Some(res) = self.decode::<SessionCommandResult>(method, &result) {
                    if let Some(ack) = res.ack {
                        if !ack.is_accepted() {
                            let code = ack
                                .reason_code
                                .clone()
                                .unwrap_or_else(|| "command.rejected".to_string());
                            let message = ack
                                .message
                                .clone()
                                .unwrap_or_else(|| "command rejected".to_string());
                            self.set_client_error(&code, message);
                        }
                        self.last_ack = Some(ack);
                    }
                    if method == "session.fork" {
                        if let Some(new_session_id) = res
                            .session_id
                            .filter(|session_id| !session_id.trim().is_empty())
                        {
                            self.pending_subscribe_session = Some(new_session_id);
                            let _ = self.request_sessions_list(
                                None,
                                None,
                                self.include_archived_sessions,
                                false,
                            );
                        }
                    }
                }
            }
            "files.search" => {
                let tracked = self.mention_files_request.take();
                if let Some(res) = self.decode::<FilesSearchResult>(method, &result) {
                    let latest = match tracked {
                        Some((tracked_id, _)) => tracked_id == id,
                        None => true,
                    };
                    if latest {
                        self.mention_files = res.files;
                    }
                }
            }
            "commands.list" => {
                if let Some(res) = self.decode::<CommandsListResult>(method, &result) {
                    self.mention_commands = res.commands;
                    self.mention_skills = res.skills;
                    if let Some(key) = self.commands_request_key.take() {
                        self.commands_loaded_workspace = Some(key);
                    }
                }
                let _ = self.m3.handle_m3_response("commands.list", &result);
            }
            _ => {
                if let Some((refresh_method, refresh_params)) =
                    self.m3
                        .handle_m3_response_with_id(method, Some(id), &result)
                {
                    self.m3_rpc(refresh_method, refresh_params);
                }
                if method == "bots.list" && self.m3.ecosystem_modal == EcosystemModal::Bots {
                    self.pending_instant = true;
                }
                if method.starts_with("providers.")
                    && result.get("ok").and_then(Value::as_bool).unwrap_or(true)
                {
                    self.welcome_api_key.clear();
                }
                if let Some(session_id) = self.m3.pending_workflow_launch_session.take() {
                    // 只退出二级主视图，新会话由下方 select_session 写入唯一一条 Workspace 历史项。
                    self.exit_secondary_view_to_workspace();
                    let _ = self.request_sessions_list(
                        None,
                        None,
                        self.include_archived_sessions,
                        false,
                    );
                    self.select_session(&session_id);
                    if self.session_by_id(&session_id).is_some() {
                        let _ = self.request_session_subscribe(&session_id);
                    } else {
                        self.pending_workflow_session = Some(session_id);
                    }
                }
                self.resolve_m3_status_notice();
                self.flush_m3_followups();
            }
        }
    }

    fn after_sessions_loaded(&mut self) {
        if let Some(target) = self.pending_subscribe_session.take() {
            if self.sessions.iter().any(|s| s.session_id == target) {
                self.select_session(&target);
                let _ = self.request_session_subscribe(&target);
            } else if self.active_session_id.as_deref() == Some(target.as_str()) {
                self.active_session_id = None;
                self.timeline_at_bottom = true;
                self.timeline_far_from_bottom = false;
                self.diff_branch_menu_open = false;
                self.header_workspace_open = false;
                self.sync_active_permissions();
            }
            return;
        }
        if let Some(target) = self.pending_workflow_session.clone() {
            if self.sessions.iter().any(|s| s.session_id == target) {
                self.pending_workflow_session = None;
                self.select_session(&target);
                let _ = self.request_session_subscribe(&target);
            }
        }
        if let Some(active) = self.active_session_id.clone() {
            let known = self.sessions.iter().any(|s| s.session_id == active);
            if known {
                let needs_sub = self
                    .conversations
                    .get(&active)
                    .and_then(|c| c.subscription_id.as_ref())
                    .is_none();
                let subscribe_in_flight = self.pending_send.as_ref().is_some_and(|pending| {
                    pending.session_id.as_deref() == Some(active.as_str())
                        && pending.stage == PendingSendStage::Subscribing
                });
                if needs_sub && !subscribe_in_flight {
                    let _ = self.request_session_subscribe(&active);
                }
            }
        }
    }

    fn capture_capabilities(&mut self, caps: Option<&Value>) {
        let Some(Value::Object(map)) = caps else {
            return;
        };
        fn truthy(value: Option<&Value>) -> bool {
            match value {
                Some(Value::Bool(flag)) => *flag,
                Some(Value::String(text)) => {
                    let trimmed = text.trim();
                    !trimmed.is_empty()
                        && !matches!(
                            trimmed.to_ascii_lowercase().as_str(),
                            "false" | "0" | "off" | "none" | "no"
                        )
                }
                Some(Value::Array(items)) => !items.is_empty(),
                Some(Value::Object(_)) => true,
                Some(Value::Number(number)) => number.as_i64().unwrap_or(1) != 0,
                _ => false,
            }
        }
        let any = |keys: &[&str]| keys.iter().any(|key| truthy(map.get(*key)));
        let flags = &mut self.connection.feature_caps;
        flags.terminal |= any(&["terminal"]);
        flags.git_write |= any(&["git.write", "gitWrite", "git_write"]);
        flags.workflow |= any(&["workflow"]);
        flags.browser_ext |= any(&["browserExt", "browser_ext", "browserExtension"]);
        flags.auth |= any(&["auth", "oauth"]);
        flags.attachments |= any(&["attachments", "attachments.preview", "richPreview"]);
    }

    pub fn supports_terminal(&self) -> bool {
        self.connection.feature_caps.terminal
    }

    pub fn supports_git_write(&self) -> bool {
        self.connection.feature_caps.git_write
    }

    pub fn supports_workflow(&self) -> bool {
        self.connection.feature_caps.workflow
    }

    pub fn supports_browser_ext(&self) -> bool {
        self.connection.feature_caps.browser_ext
    }

    pub fn supports_auth(&self) -> bool {
        self.connection.feature_caps.auth
    }

    pub fn supports_attachments(&self) -> bool {
        self.connection.feature_caps.attachments
    }

    fn bootstrap_after_ready(&mut self) {
        if self.connection.bootstrapped {
            return;
        }
        self.connection.bootstrapped = true;
        let _ = self.request_projects_list(false);
        let _ = self.request_sessions_list(None, None, self.include_archived_sessions, false);
        let _ = self.request_models_list(None);
        if self.connection.feature_caps.auth {
            let _ = self.request_auth_status();
        }
        if self.connection.feature_caps.browser_ext {
            let _ = self.request_browser_ext_status();
        }
        if self.connection.feature_caps.workflow {
            let _ = self.request_workflow_list_runs(None, None);
        }
    }

    /// Apply one typed bridge event; returns true when state changed.
    pub fn apply_bridge_event(&mut self, ev: BridgeEvent) -> bool {
        match ev {
            BridgeEvent::BridgeReady(info) => {
                let demo = info.is_demo() || info.capabilities.demo;
                self.connection.mode = Some(if demo {
                    BridgeMode::Demo
                } else {
                    BridgeMode::Live
                });
                self.connection.info = Some(info);
                self.connection.status = BridgeStatus::Ready;
                self.commands_loaded_workspace = None;
                self.commands_request_key = None;
                self.mention_files_request = None;
                self.loading_older_request = None;
                self.loading_older = false;
                self.pending_session_mutations.clear();
                self.last_prewarmed_workspace = None;
                let _ = self.request_settings_get();
                self.bootstrap_after_ready();
                true
            }
            BridgeEvent::BridgeError(err) => {
                if err.fatal {
                    self.connection.status = BridgeStatus::Failed;
                    self.connection.fatal_error = Some(err.clone());
                    self.last_prewarmed_workspace = None;
                }
                self.set_last_error(Some(BridgeError {
                    code: err.code.clone(),
                    message: err.message.clone(),
                    details: err.details.clone(),
                    retryable: Some(!err.fatal),
                }));
                true
            }
            BridgeEvent::SessionSnapshot(ev) => self.apply_snapshot_event(&ev),
            BridgeEvent::SessionDelta(ev) => self.apply_delta_event(&ev),
            BridgeEvent::SessionStatus(ev) => self.apply_status_event(&ev),
            BridgeEvent::SessionPermission(ev) => self.apply_permission_event(&ev),
            BridgeEvent::ProjectsChanged(ev) => self.apply_projects_changed(ev),
            BridgeEvent::SessionsChanged(ev) => self.apply_sessions_changed(ev),
            BridgeEvent::TerminalData(ev) => {
                self.terminal.apply_data(&ev.id, &ev.data);
                true
            }
            BridgeEvent::TerminalExit(ev) => {
                self.terminal.apply_exit(&ev.id, ev.exit_code);
                true
            }
            BridgeEvent::BrowserExtChanged(status) => {
                let was_connected = self.browser_ext.connected;
                let previous_generation = self.browser_ext.generation;
                let connected = status.connected;
                let generation = status.generation;
                self.browser_ext = status;
                if !connected {
                    self.browser_backends.clear();
                    self.browser_connected_count = 0;
                } else if !was_connected || generation != previous_generation {
                    let _ = self.request_browser_ext_describe();
                }
                true
            }
            BridgeEvent::AuthChanged(mut status) => {
                let authenticated = status.authenticated;
                status.login_url.clear();
                self.auth = status;
                self.auth_loaded = true;
                self.auth_pending = None;
                self.last_prewarmed_workspace = None;
                if authenticated {
                    self.welcome_api_key.clear();
                    let _ = self.request_models_list(None);
                }
                true
            }
            BridgeEvent::ModelsChanged(mut payload) => {
                if payload.is_null() || payload.as_object().is_some_and(|map| map.is_empty()) {
                    let _ = self.request_models_list(None);
                    return true;
                }
                redact_api_keys(&mut payload);
                if let Some(res) = self.decode::<ModelsListResult>("models.changed", &payload) {
                    self.models.apply_list(res);
                    self.models_loaded = true;
                }
                if !self.has_available_model() {
                    self.last_prewarmed_workspace = None;
                }
                self.maybe_prewarm_draft_agent();
                true
            }
            BridgeEvent::SettingsChanged(ev) => {
                if ev.settings.is_object() {
                    self.apply_official_settings(&ev.settings);
                }
                true
            }
            BridgeEvent::ShareProgress(ev) => {
                let body = ev
                    .get("progress")
                    .filter(|value| value.is_object())
                    .unwrap_or(&ev);
                let pct = body
                    .get("pct")
                    .or_else(|| body.get("percent"))
                    .and_then(|value| {
                        value.as_u64().or_else(|| {
                            value
                                .as_f64()
                                .filter(|number| number.is_finite())
                                .map(|number| number.round() as u64)
                        })
                    })
                    .map(|pct| pct.min(100) as u8);
                if let Some(pct) = pct {
                    self.m3.share_progress_pct = Some(pct);
                }
                if let Some(stage) = body
                    .get("stage")
                    .or_else(|| body.get("phase"))
                    .and_then(Value::as_str)
                {
                    self.m3.share_progress_stage = stage.to_string();
                }
                true
            }
        }
    }

    fn sync_session_config_projection(&mut self, session_id: &str, config: &SessionConfigState) {
        if self.active_session_id.as_deref() != Some(session_id) {
            return;
        }
        let permission_grant_id = config
            .permission_grant
            .as_ref()
            .and_then(|value| value.get("interactionId"))
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
            .map(ToOwned::to_owned);
        let plan_transition_id = config
            .plan_transition
            .as_ref()
            .and_then(|value| value.get("toolCallId"))
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
            .map(ToOwned::to_owned);
        let Some((synced, previous_grant_id, previous_plan_id)) =
            self.conversations.get(session_id).map(|conv| {
                (
                    conv.observed_config.synced,
                    conv.observed_config.permission_grant_id.clone(),
                    conv.observed_config.plan_transition_id.clone(),
                )
            })
        else {
            return;
        };
        if !synced {
            // 会话首帧配置覆盖本地草稿的 mode/plan；之后未发送的草稿编辑不应被流式快照冲掉。
            if let Some(mode) = normalize_session_mode(&config.mode) {
                self.settings.mode = mode.to_string();
            }
            self.settings.plan_enabled = config
                .plan_enabled
                .unwrap_or_else(|| config.mode.trim() == "plan");
            if let Some(conv) = self.conversations.get_mut(session_id) {
                conv.observed_config = ObservedSessionConfig {
                    synced: true,
                    permission_grant_id,
                    plan_transition_id,
                };
            }
            return;
        }
        // 修复原因：官方 useDraftConfigControl 仅在 permissionGrant.interactionId /
        // planTransition.toolCallId 出现新关联时定向同步，避免后续快照覆盖未发送的草稿模式。
        let permission_changed =
            permission_grant_id.is_some() && permission_grant_id != previous_grant_id;
        let plan_changed = plan_transition_id.is_some() && plan_transition_id != previous_plan_id;
        if permission_changed {
            if let Some(mode) = normalize_session_mode(&config.mode) {
                self.settings.mode = mode.to_string();
            }
        }
        if plan_changed {
            if let Some(plan_enabled) = transition_plan_enabled(config) {
                self.settings.plan_enabled = plan_enabled;
            }
        }
        if permission_grant_id != previous_grant_id || plan_transition_id != previous_plan_id {
            if let Some(conv) = self.conversations.get_mut(session_id) {
                conv.observed_config = ObservedSessionConfig {
                    synced: true,
                    permission_grant_id,
                    plan_transition_id,
                };
            }
        }
    }

    pub fn apply_snapshot_event(&mut self, ev: &SessionSnapshotEvent) -> bool {
        {
            let conv = self.conversations.entry(ev.session_id.clone()).or_default();
            if conv.session_id.is_empty() {
                conv.session_id = ev.session_id.clone();
            }
            conv.apply_snapshot(ev);
        }
        let title = ev.snapshot.meta.title.clone();
        let title_source = ev.snapshot.meta.title_source.clone();
        let provider = ev.snapshot.config.provider.clone();
        let model = ev.snapshot.config.model.clone();
        let thought = ev.snapshot.config.thought.clone();
        let config = ev.snapshot.config.clone();
        let phase = ev.snapshot.control.phase.clone();
        if let Some(session) = self
            .sessions
            .iter_mut()
            .find(|s| s.session_id == ev.session_id)
        {
            if !title.is_empty() {
                session.title = title;
            }
            if title_source == "custom" {
                session.title_overridden = true;
            } else if !title_source.is_empty() {
                session.title_overridden = false;
            }
            if !provider.is_empty() {
                session.provider = Some(provider);
            }
            if !model.is_empty() {
                session.model = Some(model);
            }
            if !thought.is_empty() {
                session.thought_level = Some(thought);
            }
            if !phase.is_empty() {
                session.phase = Some(phase.clone());
                session.status = phase_to_status(&phase).map(ToOwned::to_owned);
            }
        }
        self.sync_session_config_projection(&ev.session_id, &config);
        self.reconcile_local_prompts(&ev.session_id);
        self.update_thinking_auto_collapse(&ev.session_id, false);
        self.sync_active_permissions();
        if self.active_session_id.as_deref() == Some(ev.session_id.as_str()) {
            if !self.is_in_draft_promotion(&ev.session_id) {
                self.pending_settle = true;
                self.stream_delta_pending = false;
            }
        }
        true
    }

    pub fn apply_delta_event(&mut self, ev: &SessionDeltaEvent) -> bool {
        let has_incremental_row_op = ev.deltas.iter().any(|delta| {
            matches!(
                delta.op.as_str(),
                "row.delta" | "row.appended" | "row.upserted"
            )
        });
        let before_config = self
            .conversations
            .get(&ev.session_id)
            .and_then(|conv| conv.snapshot.as_ref())
            .map(|snapshot| snapshot.config.clone());
        let mut perms_changed = false;
        {
            let conv = self.conversations.entry(ev.session_id.clone()).or_default();
            if conv.session_id.is_empty() {
                conv.session_id = ev.session_id.clone();
            }
            if !ev.workspace_path.is_empty() {
                conv.workspace_path = ev.workspace_path.clone();
            }
            if ev.workspace_identity.is_some() {
                conv.workspace_identity = ev.workspace_identity.clone();
            }
            conv.subscription_id = Some(ev.subscription_id.clone());
            conv.topic = Some(ev.topic.clone());
            if ev.from_seq > 0 && conv.seq > 0 && ev.from_seq != conv.seq {
                conv.gap_detected = true;
            }
            conv.seq = ev.to_seq;
            for delta in &ev.deltas {
                if reduce_delta(conv, delta) {
                    perms_changed = true;
                }
            }
            if let Some(snap) = conv.snapshot.as_mut() {
                snap.seq = ev.to_seq;
            }
            conv.revision = conv
                .snapshot
                .as_ref()
                .map(|s| s.revision)
                .unwrap_or(conv.revision);
            conv.refresh_streaming();
        }
        let after_config = self
            .conversations
            .get(&ev.session_id)
            .and_then(|conv| conv.snapshot.as_ref())
            .map(|snapshot| snapshot.config.clone());
        if after_config != before_config {
            if let Some(config) = after_config.as_ref() {
                self.sync_session_config_projection(&ev.session_id, config);
            }
        }
        self.reconcile_local_prompts(&ev.session_id);
        self.update_thinking_auto_collapse(&ev.session_id, true);
        if self.active_session_id.as_deref() == Some(ev.session_id.as_str())
            && !self.pending_settle
            && has_incremental_row_op
        {
            self.stream_delta_pending = true;
        }
        if perms_changed {
            self.sync_active_permissions();
        }
        true
    }

    pub fn apply_status_event(&mut self, ev: &SessionStatusEvent) -> bool {
        let previous_status = self
            .conversations
            .get(&ev.session_id)
            .and_then(|conv| conv.status.clone());
        let had_status = previous_status.is_some();
        let status_changed = previous_status.as_ref().is_some_and(|prev| {
            let pending_changed = match (
                prev.pending_interaction.as_ref(),
                ev.pending_interaction.as_ref(),
            ) {
                (None, None) => false,
                (Some(a), Some(b)) => {
                    a.permission_count != b.permission_count
                        || a.user_input_count != b.user_input_count
                }
                _ => true,
            };
            prev.phase != ev.phase || prev.title != ev.title || pending_changed
        });
        {
            let conv = self.conversations.entry(ev.session_id.clone()).or_default();
            if conv.session_id.is_empty() {
                conv.session_id = ev.session_id.clone();
            }
            if !ev.workspace_path.is_empty() {
                conv.workspace_path = ev.workspace_path.clone();
            }
            if !ev.subscription_id.is_empty() {
                conv.subscription_id = Some(ev.subscription_id.clone());
            }
            conv.revision = conv.revision.max(ev.revision);
            conv.status = Some(ev.clone());
            if let Some(snap) = conv.snapshot.as_mut() {
                if !ev.phase.is_empty() {
                    snap.control.phase = ev.phase.clone();
                }
                snap.control.session_ended = ev.session_ended;
                snap.control.can_stop = ev.can_stop;
                if !ev.stop_state.is_empty() {
                    snap.control.stop_state = ev.stop_state.clone();
                }
                if !ev.stop_target_kind.is_empty() {
                    snap.control.stop_target_kind = ev.stop_target_kind.clone();
                }
                if ev.active_work_count == 0 {
                    snap.control.active_works.clear();
                }
            }
            conv.refresh_streaming();
        }
        if let Some(session) = self
            .sessions
            .iter_mut()
            .find(|s| s.session_id == ev.session_id)
        {
            if !ev.title.is_empty() {
                session.title = ev.title.clone();
            }
            if !ev.title_source.is_empty() {
                session.title_overridden = ev.title_source == "custom";
            }
            if !ev.provider.is_empty() {
                session.provider = Some(ev.provider.clone());
            }
            if !ev.model.is_empty() {
                session.model = Some(ev.model.clone());
            }
            if !ev.thought.is_empty() {
                session.thought_level = Some(ev.thought.clone());
            }
            if !ev.phase.is_empty() {
                session.phase = Some(ev.phase.clone());
                session.status = phase_to_status(&ev.phase).map(ToOwned::to_owned);
            }
            if let Some(last_error) = &ev.last_error {
                if let Ok(parsed) = serde_json::from_value::<SessionLastError>(last_error.clone()) {
                    session.last_error = Some(parsed);
                }
            } else {
                session.last_error = None;
            }
        }
        if matches!(
            ev.phase.as_str(),
            "error" | "completedSuccess" | "completedInterrupted"
        ) && self.pending_send.is_none()
        {
            let sid = ev.session_id.as_str();
            self.local_prompts
                .retain(|echo| echo.session_id.as_deref() != Some(sid));
        }
        if self.active_session_id.as_deref() == Some(ev.session_id.as_str()) {
            if self.is_in_draft_promotion(&ev.session_id) {
                // 首次状态事件若在草稿过渡窗口内到达，不触发 settle，避免截断消息飞行与输入框展开动画。
                if status_changed {
                    self.stream_delta_pending = true;
                }
            } else if !had_status {
                self.pending_settle = true;
                self.stream_delta_pending = false;
            } else if !self.pending_settle && status_changed {
                self.stream_delta_pending = true;
            }
        }
        true
    }

    pub fn apply_permission_event(&mut self, ev: &SessionPermissionEvent) -> bool {
        let active = self.active_session_id.as_deref() == Some(ev.session_id.as_str());
        let had_status = self
            .conversations
            .get(&ev.session_id)
            .and_then(|conv| conv.status.as_ref())
            .is_some();
        {
            let conv = self.conversations.entry(ev.session_id.clone()).or_default();
            if conv.session_id.is_empty() {
                conv.session_id = ev.session_id.clone();
            }
            if !ev.workspace_path.is_empty() {
                conv.workspace_path = ev.workspace_path.clone();
            }
            if !ev.subscription_id.is_empty() {
                conv.subscription_id = Some(ev.subscription_id.clone());
            }
            match ev.action.as_str() {
                "request" => {
                    if let Some(interaction) = ev.pending_interaction() {
                        upsert_pending(&mut conv.pending_permissions, interaction.clone());
                        if let Some(snap) = conv.snapshot.as_mut() {
                            upsert_pending(&mut snap.pending_interactions, interaction);
                        }
                    }
                }
                "resolved" => {
                    conv.pending_permissions
                        .retain(|p| p.interaction_id != ev.interaction_id);
                    if let Some(snap) = conv.snapshot.as_mut() {
                        snap.pending_interactions
                            .retain(|p| p.interaction_id != ev.interaction_id);
                    }
                }
                _ => {}
            }
            conv.refresh_streaming();
        }
        if active {
            self.sync_active_permissions();
        }
        if active && had_status && !self.pending_settle {
            self.stream_delta_pending = true;
        }
        true
    }

    pub fn apply_projects_changed(&mut self, ev: ProjectsChangedEvent) -> bool {
        self.projects_dirty = true;
        self.last_projects_changed = Some(ev);
        let _ = self.request_projects_list(false);
        true
    }

    pub fn apply_sessions_changed(&mut self, ev: SessionsChangedEvent) -> bool {
        self.last_sessions_changed = Some(ev.clone());
        let is_delete = matches!(
            ev.reason.as_str(),
            "task_deleted" | "bridge_deleted" | "deleted"
        );
        if is_delete {
            if let Some(session_id) = ev.session_id {
                self.remove_session(&session_id);
            } else {
                self.sessions_dirty = true;
                let _ =
                    self.request_sessions_list(None, None, self.include_archived_sessions, false);
            }
        } else if let Some(session) = ev.session {
            let session_id = session.session_id.clone();
            let launched = self.pending_workflow_session.as_deref() == Some(session_id.as_str());
            self.upsert_session(session);
            if launched {
                self.pending_workflow_session = None;
                self.select_session(&session_id);
                let _ = self.request_session_subscribe(&session_id);
            }
        } else {
            // `live.mjs` emits `task_created` (and transient updates when the index row
            // is not yet readable) with `session: null`; refresh without removing the active session.
            self.sessions_dirty = true;
            let _ = self.request_sessions_list(None, None, self.include_archived_sessions, false);
        }
        true
    }

    // ── Typed bridge requests ───────────────────────────────────────────────

    fn bridge_send<P: Serialize>(&mut self, method: &str, params: &P) -> io::Result<Option<u64>> {
        let Some(client) = self.bridge.as_mut() else {
            return Ok(None);
        };
        if !client.is_active() {
            return Ok(None);
        }
        let id = client.request_typed(method, Some(params))?;
        self.connection.requests_sent += 1;
        Ok(Some(id))
    }

    // ── Shared ZCode settings (settings.get / settings.update / settings.changed) ──

    pub fn request_settings_get(&mut self) -> io::Result<Option<u64>> {
        self.bridge_send("settings.get", &SettingsGetParams {})
    }

    pub fn request_settings_update(&mut self, patch: Value) -> io::Result<Option<u64>> {
        self.bridge_send("settings.update", &SettingsUpdateParams { patch })
    }

    /// Push a single-key (or small object) patch to ZCode's official settings.
    /// Never called from `save_settings`; no-op in headless scenes or without a bridge.
    pub fn patch_shared_settings(&mut self, patch: serde_json::Value) {
        if self.scene_mode || self.bridge.is_none() {
            return;
        }
        if let Some(mode) = patch.get("interfaceMode").and_then(Value::as_str) {
            let mode = if mode == "office" { "office" } else { "coding" };
            self.m3
                .data
                .insert("interfaceMode".to_string(), serde_json::json!(mode));
        }
        if let Some(preference) = patch.get("localePreference").and_then(Value::as_str) {
            self.m3.data.insert(
                "localePreference".to_string(),
                serde_json::json!(preference),
            );
        }
        let is_shortcut_patch = patch.get("shortcutBindings").is_some();
        if is_shortcut_patch {
            self.m3.shortcut_saving = true;
            self.m3.shortcut_save_failed = false;
        }
        if let Err(err) = self.request_settings_update(patch) {
            if is_shortcut_patch {
                self.m3.shortcut_saving = false;
                self.m3.shortcut_save_failed = true;
            }
            self.set_client_error("settings.update_failed", err.to_string());
        }
    }

    /// Apply the four shared setting groups returned by ZCode's setting.json.
    /// Rune-only shell preferences are never touched here.
    pub fn apply_official_settings(&mut self, settings: &Value) {
        self.official_settings = settings.clone();
        let Some(obj) = settings.as_object() else {
            return;
        };
        self.m3.sync_general_from_settings(settings);
        if let Some(mode) = obj.get("interfaceMode").and_then(Value::as_str) {
            let mode = if mode.trim() == "office" {
                "office"
            } else {
                "coding"
            };
            self.m3
                .data
                .insert("interfaceMode".to_string(), serde_json::json!(mode));
        }
        let locale_preference = obj
            .get("localePreference")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if let Some(preference) = locale_preference {
            self.m3.data.insert(
                "localePreference".to_string(),
                serde_json::json!(preference),
            );
        }
        let system_locale = locale_preference == Some("system");
        let locale_value = obj
            .get("locale")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .or_else(|| locale_preference.filter(|value| matches!(*value, "zh-CN" | "en-US")));
        if let Some(tag) = locale_value {
            self.official_locale = Some(tag.to_string());
            if !self.locale_cli_locked {
                if system_locale {
                    self.locale = detect_system_locale();
                } else if matches!(tag, "zh-CN" | "en-US") {
                    if let Some(locale) = Locale::from_tag(tag) {
                        self.locale = locale;
                    }
                }
                // Any authoritative official locale (including ja-JP etc.) clears a prior
                // explicit Rune locale override so future saves never clobber it.
                self.locale_explicit_override = false;
            }
        } else if system_locale && !self.locale_cli_locked {
            self.locale = detect_system_locale();
            self.locale_explicit_override = false;
        }
        if let Some(show) = obj
            .get("messageStreamShowReasoning")
            .and_then(Value::as_bool)
        {
            self.settings.show_thinking = show;
        }
        if let Some(mode) = obj.get("zcodeInteractionBehavior").and_then(Value::as_str) {
            if matches!(mode, "queue" | "guide") {
                self.settings.followup_mode = mode.to_string();
            }
        }
        if let Some(size) = obj.get("desktopWindowSize").and_then(Value::as_object) {
            if let Some(width) = size.get("width").and_then(Value::as_f64) {
                if width.is_finite() {
                    self.settings.window_width = (width.round() as f32).max(480.0);
                }
            }
            if let Some(height) = size.get("height").and_then(Value::as_f64) {
                if height.is_finite() {
                    self.settings.window_height = (height.round() as f32).max(640.0);
                }
            }
            if let Some(maximized) = size.get("maximized").and_then(Value::as_bool) {
                self.settings.window_maximized = maximized;
            }
        }
        self.pending_settle = true;
        self.stream_delta_pending = false;
    }

    pub fn request_hello(&mut self) -> io::Result<Option<u64>> {
        let params = HelloParams {
            client: Some("zcode-rune".into()),
            version: Some(env!("CARGO_PKG_VERSION").into()),
        };
        self.bridge_send("hello", &params)
    }

    pub fn request_ping(&mut self, nonce: Option<Value>) -> io::Result<Option<u64>> {
        self.bridge_send("ping", &PingParams { nonce })
    }

    pub fn request_projects_list(&mut self, include_deleted: bool) -> io::Result<Option<u64>> {
        self.bridge_send(
            "projects.list",
            &ProjectsListParams {
                include_deleted: Some(include_deleted),
            },
        )
    }

    pub fn request_project_open(
        &mut self,
        path: &str,
        name: Option<String>,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "projects.open",
            &ProjectsOpenParams {
                path: path.to_string(),
                name,
            },
        )
    }

    pub fn request_project_remove(
        &mut self,
        project_id: &str,
        purge_data: bool,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "projects.remove",
            &ProjectsRemoveParams {
                project_id: project_id.to_string(),
                purge_data: Some(purge_data),
            },
        )
    }

    pub fn request_sessions_list(
        &mut self,
        project_id: Option<String>,
        workspace_path: Option<String>,
        include_archived: bool,
        include_deleted: bool,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "sessions.list",
            &SessionsListParams {
                project_id,
                workspace_path,
                include_archived: Some(include_archived),
                include_deleted: Some(include_deleted),
            },
        )
    }

    pub fn request_session_create(
        &mut self,
        mut params: SessionsCreateParams,
    ) -> io::Result<Option<u64>> {
        if params.model_selection.is_none() {
            params.model_selection = self.models.active_selection.clone();
        }
        self.bridge_send("sessions.create", &params)
    }

    pub fn request_session_rename(
        &mut self,
        session_id: &str,
        title: &str,
    ) -> io::Result<Option<u64>> {
        let workspace_path = self.require_workspace(session_id)?;
        let workspace_identity = self
            .session_by_id(session_id)
            .and_then(|s| s.workspace_identity.clone());
        self.bridge_send(
            "sessions.rename",
            &SessionsRenameParams {
                session_id: session_id.to_string(),
                workspace_path,
                workspace_identity,
                title: title.to_string(),
            },
        )
    }

    pub fn request_session_delete(&mut self, session_id: &str) -> io::Result<Option<u64>> {
        let workspace_path = self.require_workspace(session_id)?;
        let workspace_identity = self
            .session_by_id(session_id)
            .and_then(|s| s.workspace_identity.clone());
        self.bridge_send(
            "sessions.delete",
            &SessionsDeleteParams {
                session_id: session_id.to_string(),
                workspace_path,
                workspace_identity,
            },
        )
    }

    pub fn request_session_subscribe(&mut self, session_id: &str) -> io::Result<Option<u64>> {
        let workspace_path = self.require_workspace(session_id)?;
        let workspace_identity = self
            .session_by_id(session_id)
            .and_then(|s| s.workspace_identity.clone());
        self.bridge_send(
            "session.subscribe",
            &SessionSubscribeParams {
                session_id: session_id.to_string(),
                workspace_path,
                workspace_identity,
                base: None,
                visibility: Some("foreground".into()),
            },
        )
    }

    pub fn request_session_unsubscribe(&mut self, session_id: &str) -> io::Result<Option<u64>> {
        let workspace_path = self.require_workspace(session_id)?;
        let subscription_id = self
            .conversations
            .get(session_id)
            .and_then(|c| c.subscription_id.clone())
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "session is not subscribed")
            })?;
        let workspace_identity = self
            .session_by_id(session_id)
            .and_then(|s| s.workspace_identity.clone());
        self.bridge_send(
            "session.unsubscribe",
            &SessionUnsubscribeParams {
                session_id: session_id.to_string(),
                workspace_path,
                workspace_identity,
                subscription_id,
            },
        )
    }

    pub fn request_session_send_with(
        &mut self,
        mut params: SessionSendParams,
    ) -> io::Result<Option<u64>> {
        if params.workspace_path.is_empty() {
            params.workspace_path = self.require_workspace(&params.session_id)?;
        }
        if params.model_selection.is_none() {
            params.model_selection = self.models.active_selection.clone();
        }
        self.bridge_send("session.send", &params)
    }

    pub fn request_session_send(
        &mut self,
        session_id: &str,
        text: &str,
    ) -> io::Result<Option<u64>> {
        let workspace_path = self.require_workspace(session_id)?;
        self.request_session_send_with(SessionSendParams {
            session_id: session_id.to_string(),
            workspace_path,
            text: text.to_string(),
            ..Default::default()
        })
    }

    pub fn request_session_cancel(&mut self, session_id: &str) -> io::Result<Option<u64>> {
        let workspace_path = self.require_workspace(session_id)?;
        let expected_foreground_execution_id = self.foreground_execution_id(session_id);
        self.bridge_send(
            "session.cancel",
            &SessionCancelParams {
                session_id: session_id.to_string(),
                workspace_path,
                expected_foreground_execution_id,
                ..Default::default()
            },
        )
    }

    pub fn request_reply_permission(
        &mut self,
        session_id: &str,
        interaction_id: &str,
        option_id: Option<&str>,
        free_text: Option<&str>,
        action: Option<&str>,
    ) -> io::Result<Option<u64>> {
        let workspace_path = self.require_workspace(session_id)?;
        self.bridge_send(
            "session.replyPermission",
            &SessionReplyPermissionParams {
                session_id: session_id.to_string(),
                workspace_path,
                interaction_id: interaction_id.to_string(),
                option_id: option_id.map(ToOwned::to_owned),
                free_text: free_text.map(ToOwned::to_owned),
                action: action.map(ToOwned::to_owned),
                ..Default::default()
            },
        )
    }

    pub fn request_models_list(
        &mut self,
        selection: Option<ModelSelection>,
    ) -> io::Result<Option<u64>> {
        self.bridge_send("models.list", &ModelsListParams { selection })
    }

    pub fn request_models_select(
        &mut self,
        mut params: ModelsSelectParams,
    ) -> io::Result<Option<u64>> {
        if let Some(session_id) = params.session_id.clone() {
            if params.workspace_path.is_none() {
                params.workspace_path = Some(self.require_workspace(&session_id)?);
            }
        }
        self.bridge_send("models.select", &params)
    }

    pub fn request_files_list(
        &mut self,
        path: &str,
        include_hidden: bool,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "files.list",
            &FilesListParams {
                path: path.to_string(),
                include_hidden: Some(include_hidden),
            },
        )
    }

    pub fn request_files_read(
        &mut self,
        path: &str,
        offset: Option<u64>,
        length: Option<u64>,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "files.read",
            &FilesReadParams {
                path: path.to_string(),
                offset,
                length,
            },
        )
    }

    pub fn request_git_status(&mut self, workspace_path: &str) -> io::Result<Option<u64>> {
        self.bridge_send(
            "git.status",
            &GitStatusParams {
                workspace_path: workspace_path.to_string(),
            },
        )
    }

    pub fn request_git_diff(
        &mut self,
        workspace_path: &str,
        path: &str,
        staged: Option<bool>,
        source_id: Option<&str>,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "git.diff",
            &GitDiffParams {
                workspace_path: workspace_path.to_string(),
                path: path.to_string(),
                staged,
                source_id: source_id.map(ToOwned::to_owned),
            },
        )
    }

    pub fn request_demo_configure(
        &mut self,
        params: DemoConfigureParams,
    ) -> io::Result<Option<u64>> {
        self.bridge_send("demo.configure", &params)
    }

    pub fn request_demo_replay(
        &mut self,
        session_id: &str,
        reset: bool,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "demo.replay",
            &DemoReplayParams {
                session_id: session_id.to_string(),
                reset: Some(reset),
            },
        )
    }

    pub fn request_demo_state(&mut self, session_id: Option<&str>) -> io::Result<Option<u64>> {
        self.bridge_send(
            "demo.state",
            &DemoStateParams {
                session_id: session_id.map(ToOwned::to_owned),
            },
        )
    }

    // ── Phase 2/3 typed bridge request wrappers ─────────────────────────────

    pub fn request_terminal_create(
        &mut self,
        params: TerminalCreateParams,
    ) -> io::Result<Option<u64>> {
        self.bridge_send("terminal.create", &params)
    }

    pub fn request_terminal_create_default(
        &mut self,
        cwd: Option<&str>,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "terminal.create",
            &TerminalCreateParams {
                cwd: cwd.map(ToOwned::to_owned),
                ..Default::default()
            },
        )
    }

    pub fn request_terminal_write(&mut self, id: &str, data: &str) -> io::Result<Option<u64>> {
        self.bridge_send(
            "terminal.write",
            &TerminalWriteParams {
                id: id.to_string(),
                data: data.to_string(),
            },
        )
    }

    pub fn request_terminal_resize(
        &mut self,
        id: &str,
        cols: u32,
        rows: u32,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "terminal.resize",
            &TerminalResizeParams {
                id: id.to_string(),
                cols,
                rows,
            },
        )
    }

    pub fn request_terminal_dispose(&mut self, id: &str) -> io::Result<Option<u64>> {
        self.bridge_send(
            "terminal.dispose",
            &TerminalDisposeParams { id: id.to_string() },
        )
    }

    pub fn request_git_branches(&mut self, workspace_path: &str) -> io::Result<Option<u64>> {
        self.bridge_send(
            "git.branches",
            &GitBranchesParams {
                workspace_path: workspace_path.to_string(),
            },
        )
    }

    pub fn request_git_switch_branch(
        &mut self,
        workspace_path: &str,
        branch: &str,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "git.switchBranch",
            &GitSwitchBranchParams {
                workspace_path: workspace_path.to_string(),
                branch: branch.to_string(),
            },
        )
    }

    pub fn request_git_stage(
        &mut self,
        workspace_path: &str,
        paths: Vec<String>,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "git.stage",
            &GitStageParams {
                workspace_path: workspace_path.to_string(),
                paths,
            },
        )
    }

    pub fn request_git_unstage(
        &mut self,
        workspace_path: &str,
        paths: Vec<String>,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "git.unstage",
            &GitUnstageParams {
                workspace_path: workspace_path.to_string(),
                paths,
            },
        )
    }

    pub fn request_git_discard(
        &mut self,
        workspace_path: &str,
        paths: Vec<String>,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "git.discard",
            &GitDiscardParams {
                workspace_path: workspace_path.to_string(),
                paths,
            },
        )
    }

    pub fn request_git_commit(
        &mut self,
        workspace_path: &str,
        message: &str,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "git.commit",
            &GitCommitParams {
                workspace_path: workspace_path.to_string(),
                message: message.to_string(),
            },
        )
    }

    // ── Milestone 2 Git power operations ────────────────────────────────────

    fn workbench_workspace(&self) -> Option<(String, Option<String>)> {
        self.active_workspace_root().or_else(|| {
            self.git
                .workspace_path
                .clone()
                .filter(|path| !path.trim().is_empty())
                .map(|path| (path, None))
        })
    }

    fn file_workspace(&self) -> Option<(String, Option<String>)> {
        self.workbench_workspace().or_else(|| {
            self.files
                .current_path
                .clone()
                .filter(|path| !path.trim().is_empty())
                .map(|path| (path, None))
        })
    }

    fn send_git_op<P: Serialize>(
        &mut self,
        method: &str,
        busy: &str,
        error_code: &str,
        params: &P,
    ) -> bool {
        self.git_busy = Some(busy.to_string());
        match self.bridge_send(method, params) {
            Ok(Some(_)) => true,
            Ok(None) => {
                self.git_busy = None;
                self.set_client_error(error_code, "bridge is not connected");
                false
            }
            Err(err) => {
                self.git_busy = None;
                self.set_client_error(error_code, err.to_string());
                false
            }
        }
    }

    fn refresh_git_after_mutation(&mut self) {
        if let Some((workspace_path, _)) = self.workbench_workspace() {
            let _ = self.request_git_status(&workspace_path);
            let _ = self.request_git_branches(&workspace_path);
        }
    }

    fn refresh_files_after_mutation(&mut self, preferred_path: Option<String>) {
        let path = preferred_path
            .filter(|path| !path.trim().is_empty())
            .or_else(|| {
                self.files
                    .current_path
                    .clone()
                    .filter(|path| !path.trim().is_empty())
            })
            .or_else(|| self.file_workspace().map(|(path, _)| path));
        if let Some(path) = path {
            let include_hidden = self.files.show_hidden;
            let _ = self.request_files_list(&path, include_hidden);
        }
    }

    pub fn request_git_push(&mut self) {
        let Some((workspace_path, workspace_identity)) = self.workbench_workspace() else {
            self.set_client_error("git.push_failed", "no active workspace");
            return;
        };
        let params = GitPushParams {
            workspace_path,
            workspace_identity,
            remote: None,
            branch: None,
            set_upstream: None,
        };
        self.send_git_op("git.push", "push", "git.push_failed", &params);
    }

    pub fn request_git_pull(&mut self) {
        let Some((workspace_path, workspace_identity)) = self.workbench_workspace() else {
            self.set_client_error("git.pull_failed", "no active workspace");
            return;
        };
        let params = GitPullParams {
            workspace_path,
            workspace_identity,
        };
        self.send_git_op("git.pull", "pull", "git.pull_failed", &params);
    }

    pub fn request_git_fetch(&mut self) {
        let Some((workspace_path, workspace_identity)) = self.workbench_workspace() else {
            self.set_client_error("git.fetch_failed", "no active workspace");
            return;
        };
        let params = GitFetchParams {
            workspace_path,
            workspace_identity,
        };
        self.send_git_op("git.fetch", "fetch", "git.fetch_failed", &params);
    }

    pub fn request_git_create_branch(&mut self, name: &str) {
        let name = name.trim().to_string();
        if name.is_empty() {
            self.set_client_error("git.createBranch_failed", "branch name is required");
            return;
        }
        let Some((workspace_path, workspace_identity)) = self.workbench_workspace() else {
            self.set_client_error("git.createBranch_failed", "no active workspace");
            return;
        };
        let params = GitCreateBranchParams {
            workspace_path,
            workspace_identity,
            name,
            checkout: Some(true),
        };
        self.send_git_op(
            "git.createBranch",
            "createBranch",
            "git.createBranch_failed",
            &params,
        );
    }

    pub fn request_git_delete_branch(&mut self, name: &str, force: bool) {
        let name = name.trim().to_string();
        if name.is_empty() {
            self.set_client_error("git.deleteBranch_failed", "branch name is required");
            return;
        }
        let Some((workspace_path, workspace_identity)) = self.workbench_workspace() else {
            self.set_client_error("git.deleteBranch_failed", "no active workspace");
            return;
        };
        let params = GitDeleteBranchParams {
            workspace_path,
            workspace_identity,
            name,
            force: Some(force),
        };
        self.send_git_op(
            "git.deleteBranch",
            "deleteBranch",
            "git.deleteBranch_failed",
            &params,
        );
    }

    pub fn request_git_stash(&mut self, message: Option<String>) {
        let Some((workspace_path, workspace_identity)) = self.workbench_workspace() else {
            self.set_client_error("git.stash_failed", "no active workspace");
            return;
        };
        let message = message.and_then(|message| {
            let trimmed = message.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        });
        let params = GitStashParams {
            workspace_path,
            workspace_identity,
            message,
        };
        self.send_git_op("git.stash", "stash", "git.stash_failed", &params);
    }

    pub fn request_git_stash_pop(&mut self) {
        let Some((workspace_path, workspace_identity)) = self.workbench_workspace() else {
            self.set_client_error("git.stashPop_failed", "no active workspace");
            return;
        };
        let params = GitStashPopParams {
            workspace_path,
            workspace_identity,
        };
        self.send_git_op("git.stashPop", "stashPop", "git.stashPop_failed", &params);
    }

    pub fn request_git_log(&mut self, limit: Option<u32>) {
        let Some((workspace_path, workspace_identity)) = self.workbench_workspace() else {
            self.set_client_error("git.log_failed", "no active workspace");
            return;
        };
        let params = GitLogParams {
            workspace_path,
            workspace_identity,
            limit,
        };
        self.send_git_op("git.log", "log", "git.log_failed", &params);
    }

    pub fn toggle_git_log(&mut self) {
        self.git_log_open = !self.git_log_open;
        if self.git_log_open {
            self.request_git_log(None);
        }
    }

    // ── Milestone 2 file editing / tree / search ────────────────────────────

    fn reset_preview_file_modes(&mut self) {
        self.file_edit_mode = false;
        self.file_dirty = false;
        self.file_saving = false;
        self.table_raw_mode = false;
        self.html_raw_mode = false;
        self.pending_file_save = None;
    }

    fn active_preview_file_path(&self) -> Option<String> {
        self.preview
            .path
            .clone()
            .or_else(|| self.preview.file.as_ref().map(|slice| slice.path.clone()))
            .or_else(|| self.files.preview.as_ref().map(|slice| slice.path.clone()))
            .filter(|path| !path.trim().is_empty())
    }

    fn apply_saved_file_content(&mut self, path: &str, content: &str) {
        let bytes = content.len() as u64;
        if let Some(slice) = self.files.preview.as_mut() {
            if slice.path == path {
                slice.content = content.to_string();
                slice.offset = 0;
                slice.bytes_read = bytes;
                slice.total_bytes = bytes;
                slice.truncated = false;
            }
        }
        if let Some(slice) = self.preview.file.as_mut() {
            if slice.path == path {
                slice.content = content.to_string();
                slice.offset = 0;
                slice.bytes_read = bytes;
                slice.total_bytes = bytes;
                slice.truncated = false;
            }
        }
    }

    pub fn enter_file_edit_mode(&mut self, content: &str) {
        self.file_edit_mode = true;
        self.file_dirty = false;
        self.file_editor.replace_text(content);
        self.file_editor.set_caret(0);
    }

    pub fn cancel_file_edit_mode(&mut self) {
        self.file_edit_mode = false;
        self.file_dirty = false;
        self.file_saving = false;
        self.file_editor.clear();
    }

    pub fn save_active_file(&mut self) -> bool {
        if self.file_saving {
            return false;
        }
        let Some(path) = self.active_preview_file_path() else {
            return false;
        };
        let Some((workspace_path, workspace_identity)) = self.file_workspace() else {
            self.set_client_error("files.write_failed", "no active workspace");
            return false;
        };
        let content = self.file_editor.text.clone();
        let params = FilesWriteParams {
            workspace_path,
            workspace_identity,
            path: path.clone(),
            content: content.clone(),
        };
        self.file_saving = true;
        match self.bridge_send("files.write", &params) {
            Ok(Some(request_id)) => {
                self.pending_file_save = Some(PendingFileSave {
                    request_id,
                    path,
                    content,
                });
                true
            }
            Ok(None) => {
                self.file_saving = false;
                self.set_client_error("files.write_failed", "bridge is not connected");
                false
            }
            Err(err) => {
                self.file_saving = false;
                self.set_client_error("files.write_failed", err.to_string());
                false
            }
        }
    }

    pub fn start_new_entry(&mut self, is_dir: bool) {
        self.delete_file_confirm = None;
        self.new_entry_is_dir = Some(is_dir);
        self.new_entry_target_dir = self.active_workspace_root().map(|(path, _)| path);
        self.new_entry_name.replace_text("");
        self.new_entry_name.set_caret(0);
    }

    pub fn cancel_new_entry(&mut self) {
        self.new_entry_is_dir = None;
        self.new_entry_target_dir = None;
        self.new_entry_name.clear();
    }

    pub fn submit_new_entry(&mut self) {
        let Some(is_dir) = self.new_entry_is_dir else {
            return;
        };
        let name = self.new_entry_name.text.trim().to_string();
        if name.is_empty() {
            return;
        }
        let Some((workspace_path, workspace_identity)) = self.file_workspace() else {
            self.set_client_error("files.create_failed", "no active workspace");
            return;
        };
        let parent = self
            .new_entry_target_dir
            .clone()
            .filter(|path| !path.trim().is_empty())
            .or_else(|| self.active_workspace_root().map(|(path, _)| path))
            .unwrap_or_else(|| workspace_path.clone());
        let path = crate::ui::preview::join_workspace_path(&parent, &name);
        if !is_dir && self.files.entries.iter().any(|entry| entry.path == path) {
            self.set_client_error("files.exists", format!("File already exists: {path}"));
            return;
        }
        if is_dir {
            let params = FilesCreateDirParams {
                workspace_path,
                workspace_identity,
                path,
            };
            match self.bridge_send("files.createDir", &params) {
                Ok(Some(request_id)) => {
                    self.pending_new_entry = Some(PendingNewEntry {
                        request_id,
                        list_path: parent,
                    });
                    self.cancel_new_entry();
                }
                Ok(None) => {
                    self.set_client_error("files.createDir_failed", "bridge is not connected")
                }
                Err(err) => self.set_client_error("files.createDir_failed", err.to_string()),
            }
        } else {
            let params = FilesWriteParams {
                workspace_path,
                workspace_identity,
                path,
                content: String::new(),
            };
            match self.bridge_send("files.write", &params) {
                Ok(Some(request_id)) => {
                    self.pending_new_entry = Some(PendingNewEntry {
                        request_id,
                        list_path: parent,
                    });
                    self.cancel_new_entry();
                }
                Ok(None) => self.set_client_error("files.write_failed", "bridge is not connected"),
                Err(err) => self.set_client_error("files.write_failed", err.to_string()),
            }
        }
    }

    pub fn request_file_rename(&mut self, from: &str, to: &str) {
        let Some((workspace_path, workspace_identity)) = self.file_workspace() else {
            self.set_client_error("files.rename_failed", "no active workspace");
            return;
        };
        let list_path = self
            .files
            .current_path
            .clone()
            .filter(|path| !path.trim().is_empty())
            .unwrap_or_else(|| workspace_path.clone());
        let params = FilesRenameParams {
            workspace_path,
            workspace_identity,
            from: from.to_string(),
            to: to.to_string(),
        };
        match self.bridge_send("files.rename", &params) {
            Ok(Some(request_id)) => {
                self.pending_file_rename = Some(PendingFileRename {
                    request_id,
                    list_path,
                });
            }
            Ok(None) => self.set_client_error("files.rename_failed", "bridge is not connected"),
            Err(err) => self.set_client_error("files.rename_failed", err.to_string()),
        }
    }

    pub fn request_file_delete(&mut self, path: &str) {
        self.delete_file_confirm = None;
        let Some((workspace_path, workspace_identity)) = self.file_workspace() else {
            self.set_client_error("files.delete_failed", "no active workspace");
            return;
        };
        let list_path = self
            .files
            .current_path
            .clone()
            .filter(|path| !path.trim().is_empty())
            .unwrap_or_else(|| workspace_path.clone());
        let params = FilesDeleteParams {
            workspace_path,
            workspace_identity,
            path: path.to_string(),
        };
        match self.bridge_send("files.delete", &params) {
            Ok(Some(request_id)) => {
                self.pending_file_delete = Some(PendingFileDelete {
                    request_id,
                    list_path,
                });
            }
            Ok(None) => self.set_client_error("files.delete_failed", "bridge is not connected"),
            Err(err) => self.set_client_error("files.delete_failed", err.to_string()),
        }
    }

    pub fn clear_project_search(&mut self) {
        self.project_search_query.clear();
        self.project_search_results.clear();
        self.project_search_loading = false;
        // Invalidate any in-flight response so stale matches cannot repopulate.
        self.project_search_request_id = Some(0);
    }

    pub fn request_files_search_text(&mut self, query: &str) {
        let query = query.trim();
        if query.is_empty() {
            self.project_search_results.clear();
            self.project_search_loading = false;
            // Invalidate any in-flight response so it cannot repopulate cleared results.
            self.project_search_request_id = Some(0);
            return;
        }
        let Some((workspace_path, workspace_identity)) = self.file_workspace() else {
            self.project_search_results.clear();
            self.project_search_loading = false;
            self.set_client_error("files.searchText_failed", "no active workspace");
            return;
        };
        let params = FilesSearchTextParams {
            workspace_path,
            workspace_identity,
            query: query.to_string(),
            limit: None,
        };
        match self.bridge_send("files.searchText", &params) {
            Ok(Some(request_id)) => {
                self.project_search_loading = true;
                self.project_search_request_id = Some(request_id);
            }
            Ok(None) => {
                self.project_search_loading = false;
                self.set_client_error("files.searchText_failed", "bridge is not connected");
            }
            Err(err) => {
                self.project_search_loading = false;
                self.set_client_error("files.searchText_failed", err.to_string());
            }
        }
    }

    pub fn request_workflow_list_runs(
        &mut self,
        session_id: Option<String>,
        workspace_path: Option<String>,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "workflow.listRuns",
            &WorkflowListRunsParams {
                session_id,
                workspace_path,
            },
        )
    }

    pub fn request_workflow_get_run(
        &mut self,
        run_id: &str,
        session_id: Option<String>,
        workspace_path: Option<String>,
    ) -> io::Result<Option<u64>> {
        self.bridge_send(
            "workflow.getRun",
            &WorkflowGetRunParams {
                run_id: run_id.to_string(),
                session_id,
                workspace_path,
            },
        )
    }

    pub fn request_browser_ext_status(&mut self) -> io::Result<Option<u64>> {
        self.bridge_send("browserExt.status", &BrowserExtStatusParams {})
    }

    pub fn request_browser_ext_start(&mut self) -> io::Result<Option<u64>> {
        self.bridge_send("browserExt.start", &BrowserExtStartParams {})
    }

    pub fn request_browser_ext_stop(&mut self) -> io::Result<Option<u64>> {
        self.bridge_send("browserExt.stop", &BrowserExtStopParams {})
    }

    pub fn request_browser_ext_tabs(&mut self) -> io::Result<Option<u64>> {
        self.bridge_send("browserExt.tabs", &BrowserExtTabsParams {})
    }

    pub fn request_browser_ext_describe(&mut self) -> io::Result<Option<u64>> {
        self.bridge_send("browserExt.describe", &BrowserExtDescribeParams {})
    }

    pub fn request_browser_ext_execute(
        &mut self,
        params: BrowserExtExecuteParams,
    ) -> io::Result<Option<u64>> {
        self.bridge_send("browserExt.execute", &params)
    }

    pub fn request_auth_status(&mut self) -> io::Result<Option<u64>> {
        self.bridge_send("auth.status", &AuthStatusParams {})
    }

    pub fn request_auth_start_oauth(&mut self, provider: Option<&str>) -> io::Result<Option<u64>> {
        // Drop any stale pending URL; only the fresh auth.startOAuth response may open.
        self.auth_pending = None;
        self.bridge_send(
            "auth.startOAuth",
            &AuthStartOAuthParams {
                provider: provider.map(ToOwned::to_owned),
            },
        )
    }

    pub fn request_auth_handle_callback(&mut self, url: &str) -> io::Result<Option<u64>> {
        self.bridge_send(
            "auth.handleCallback",
            &AuthHandleCallbackParams {
                url: url.to_string(),
            },
        )
    }

    // ── Milestone 1 auth/session/queue/composer edit actions ────────────────

    fn session_workspace_identity(&self, session_id: &str) -> Option<String> {
        self.session_by_id(session_id)
            .and_then(|session| session.workspace_identity.clone())
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                self.conversations
                    .get(session_id)
                    .and_then(|conv| conv.workspace_identity.clone())
                    .filter(|value| !value.trim().is_empty())
            })
    }

    fn session_revision_epoch(&self, session_id: &str) -> Option<(i64, String)> {
        let conv = self.conversations.get(session_id)?;
        let snapshot = conv.snapshot.as_ref()?;
        let epoch = if snapshot.log_epoch.is_empty() {
            conv.log_epoch.clone()
        } else {
            snapshot.log_epoch.clone()
        };
        if epoch.is_empty() {
            return None;
        }
        Some((snapshot.revision, epoch))
    }

    fn session_base_revision(&self, session_id: &str) -> Option<i64> {
        self.snapshot(session_id)
            .map(|snapshot| snapshot.revision)
            .or_else(|| self.conversations.get(session_id).map(|conv| conv.revision))
    }

    pub fn request_auth_logout(&mut self) {
        let params = AuthLogoutParams {
            provider: None,
            all: Some(true),
        };
        if let Err(err) = self.bridge_send("auth.logout", &params) {
            self.set_client_error("auth.logout_failed", err.to_string());
        }
    }

    pub fn request_pin_session(&mut self, session_id: &str, pinned: bool) {
        let workspace_path = match self.require_workspace(session_id) {
            Ok(path) => path,
            Err(err) => {
                self.set_client_error("sessions.pin_failed", err.to_string());
                return;
            }
        };
        let workspace_identity = self.session_workspace_identity(session_id);
        let params = SessionsPinParams {
            session_id: session_id.to_string(),
            workspace_path,
            workspace_identity,
            pinned,
        };
        match self.bridge_send("sessions.pin", &params) {
            Ok(Some(id)) => {
                self.pending_session_mutations.insert(
                    id,
                    PendingSessionMutation::Pin {
                        session_id: session_id.to_string(),
                        pinned,
                    },
                );
            }
            Ok(None) => {}
            Err(err) => self.set_client_error("sessions.pin_failed", err.to_string()),
        }
    }

    pub fn request_archive_session(&mut self, session_id: &str, archived: bool) {
        let workspace_path = match self.require_workspace(session_id) {
            Ok(path) => path,
            Err(err) => {
                self.set_client_error("sessions.archive_failed", err.to_string());
                return;
            }
        };
        let workspace_identity = self.session_workspace_identity(session_id);
        let params = SessionsArchiveParams {
            session_id: session_id.to_string(),
            workspace_path,
            workspace_identity,
            archived,
        };
        match self.bridge_send("sessions.archive", &params) {
            Ok(Some(id)) => {
                self.pending_session_mutations.insert(
                    id,
                    PendingSessionMutation::Archive {
                        session_id: session_id.to_string(),
                        archived,
                    },
                );
            }
            Ok(None) => {}
            Err(err) => self.set_client_error("sessions.archive_failed", err.to_string()),
        }
    }

    pub fn request_set_unread(
        &mut self,
        session_id: &str,
        unread: bool,
        expected_unread_at: Option<i64>,
    ) {
        let workspace_path = match self.require_workspace(session_id) {
            Ok(path) => path,
            Err(err) => {
                self.set_client_error("sessions.setUnread_failed", err.to_string());
                return;
            }
        };
        let workspace_identity = self.session_workspace_identity(session_id);
        let params = SessionsSetUnreadParams {
            session_id: session_id.to_string(),
            workspace_path,
            workspace_identity,
            unread,
            expected_unread_at,
        };
        match self.bridge_send("sessions.setUnread", &params) {
            Ok(Some(id)) => {
                self.pending_session_mutations.insert(
                    id,
                    PendingSessionMutation::Unread {
                        session_id: session_id.to_string(),
                        unread,
                    },
                );
            }
            Ok(None) => {}
            Err(err) => self.set_client_error("sessions.setUnread_failed", err.to_string()),
        }
    }

    pub fn toggle_include_archived(&mut self) {
        self.include_archived_sessions = !self.include_archived_sessions;
        self.sessions_dirty = true;
        if let Err(err) =
            self.request_sessions_list(None, None, self.include_archived_sessions, false)
        {
            self.set_client_error("sessions.list_failed", err.to_string());
        }
    }

    pub fn request_load_older(&mut self, session_id: &str) {
        if self.loading_older {
            return;
        }
        let Some(before_row_id) =
            self.rows(session_id)
                .first()
                .map(|row| row.row_id)
                .or_else(|| {
                    self.snapshot(session_id)
                        .and_then(|snapshot| snapshot.rows.first_row_id)
                })
        else {
            return;
        };
        let workspace_path = match self.require_workspace(session_id) {
            Ok(path) => path,
            Err(err) => {
                self.set_client_error("session.loadOlder_failed", err.to_string());
                return;
            }
        };
        let workspace_identity = self.session_workspace_identity(session_id);
        let params = SessionLoadOlderParams {
            session_id: session_id.to_string(),
            workspace_path,
            workspace_identity,
            before_row_id,
            limit: Some(60),
        };
        self.loading_older = true;
        match self.bridge_send("session.loadOlder", &params) {
            Ok(Some(id)) => {
                self.loading_older_request = Some((id, session_id.to_string()));
            }
            Ok(None) => {
                self.loading_older = false;
                self.set_client_error("session.loadOlder_failed", "bridge is not connected");
            }
            Err(err) => {
                self.loading_older = false;
                self.set_client_error("session.loadOlder_failed", err.to_string());
            }
        }
    }

    pub fn request_reply_user_input(
        &mut self,
        session_id: &str,
        interaction_id: &str,
        answer: Value,
    ) -> io::Result<Option<u64>> {
        let workspace_path = self.require_workspace(session_id)?;
        let workspace_identity = self.session_workspace_identity(session_id);
        self.bridge_send(
            "session.replyUserInput",
            &SessionReplyUserInputParams {
                session_id: session_id.to_string(),
                workspace_path,
                workspace_identity,
                interaction_id: interaction_id.to_string(),
                answer,
            },
        )
    }

    pub fn start_editing_row(&mut self, sid: &str, row_id: i64, entity_id: String, text: String) {
        self.pending_edit_request_id = None;
        self.editing_queue_item = None;
        self.editing_row = Some(EditingRowState {
            session_id: sid.to_string(),
            row_id,
            entity_id,
            original_text: text.clone(),
            rewind_files: false,
        });
        self.composer.replace_text(text);
        let len = self.composer.text.len();
        self.composer.set_caret(len);
        self.close_mention_state();
    }

    pub fn cancel_editing_row(&mut self) {
        self.pending_edit_request_id = None;
        self.editing_row = None;
        self.composer.clear();
    }

    pub fn submit_editing_row(&mut self) -> bool {
        if self.pending_edit_request_id.is_some() {
            return false;
        }
        let Some(editing) = self.editing_row.clone() else {
            return false;
        };
        let workspace_path = match self.require_workspace(&editing.session_id) {
            Ok(path) => path,
            Err(err) => {
                self.set_client_error("session.editQuery_failed", err.to_string());
                return false;
            }
        };
        let Some((base_revision, base_log_epoch)) =
            self.session_revision_epoch(&editing.session_id)
        else {
            self.set_client_error("session.editQuery_failed", "session snapshot is not ready");
            return false;
        };
        let workspace_identity = self.session_workspace_identity(&editing.session_id);
        let new_text = self.composer.text.clone();
        let params = SessionEditQueryParams {
            session_id: editing.session_id.clone(),
            workspace_path,
            workspace_identity,
            row_id: editing.row_id,
            entity_id: editing.entity_id.clone(),
            new_text,
            base_revision,
            base_log_epoch,
            workspace_mode: Some(if editing.rewind_files {
                "rewind".to_string()
            } else {
                "preserve".to_string()
            }),
            attachments: None,
        };
        match self.bridge_send("session.editQuery", &params) {
            Ok(Some(id)) => {
                // Keep editing state + composer draft intact until an accepted,
                // non-blocked ACK arrives.
                self.pending_edit_request_id = Some(id);
                true
            }
            Ok(None) => {
                self.set_client_error("session.editQuery_failed", "bridge is not connected");
                false
            }
            Err(err) => {
                self.set_client_error("session.editQuery_failed", err.to_string());
                false
            }
        }
    }

    pub fn request_fork_row(&mut self, sid: &str, row_id: i64, entity_id: &str) {
        let workspace_path = match self.require_workspace(sid) {
            Ok(path) => path,
            Err(err) => {
                self.set_client_error("session.fork_failed", err.to_string());
                return;
            }
        };
        let Some((base_revision, base_log_epoch)) = self.session_revision_epoch(sid) else {
            self.set_client_error("session.fork_failed", "session snapshot is not ready");
            return;
        };
        let workspace_identity = self.session_workspace_identity(sid);
        let params = SessionForkParams {
            session_id: sid.to_string(),
            workspace_path,
            workspace_identity,
            row_id,
            entity_id: entity_id.to_string(),
            base_revision,
            base_log_epoch,
        };
        if let Err(err) = self.bridge_send("session.fork", &params) {
            self.set_client_error("session.fork_failed", err.to_string());
        }
    }

    pub fn request_rewind_files(&mut self, sid: &str, row_id: i64, entity_id: &str) {
        let workspace_path = match self.require_workspace(sid) {
            Ok(path) => path,
            Err(err) => {
                self.set_client_error("session.rewindFiles_failed", err.to_string());
                return;
            }
        };
        let Some((base_revision, base_log_epoch)) = self.session_revision_epoch(sid) else {
            self.set_client_error(
                "session.rewindFiles_failed",
                "session snapshot is not ready",
            );
            return;
        };
        let workspace_identity = self.session_workspace_identity(sid);
        let params = SessionRewindFilesParams {
            session_id: sid.to_string(),
            workspace_path,
            workspace_identity,
            row_id,
            entity_id: entity_id.to_string(),
            base_revision,
            base_log_epoch,
        };
        if let Err(err) = self.bridge_send("session.rewindFiles", &params) {
            self.set_client_error("session.rewindFiles_failed", err.to_string());
        }
    }

    pub fn request_delete_queue_item(&mut self, sid: &str, queue_item_id: &str) {
        let workspace_path = match self.require_workspace(sid) {
            Ok(path) => path,
            Err(err) => {
                self.set_client_error("queue.delete_failed", err.to_string());
                return;
            }
        };
        let Some(base_revision) = self.session_base_revision(sid) else {
            self.set_client_error("queue.delete_failed", "session snapshot is not ready");
            return;
        };
        let workspace_identity = self.session_workspace_identity(sid);
        let params = QueueDeleteParams {
            session_id: sid.to_string(),
            workspace_path,
            workspace_identity,
            queue_item_id: queue_item_id.to_string(),
            base_revision,
        };
        if let Err(err) = self.bridge_send("queue.delete", &params) {
            self.set_client_error("queue.delete_failed", err.to_string());
        }
    }

    pub fn request_send_queue_item_now(&mut self, sid: &str, queue_item_id: &str) {
        let workspace_path = match self.require_workspace(sid) {
            Ok(path) => path,
            Err(err) => {
                self.set_client_error("queue.sendNow_failed", err.to_string());
                return;
            }
        };
        let Some(base_revision) = self.session_base_revision(sid) else {
            self.set_client_error("queue.sendNow_failed", "session snapshot is not ready");
            return;
        };
        let workspace_identity = self.session_workspace_identity(sid);
        let params = QueueSendNowParams {
            session_id: sid.to_string(),
            workspace_path,
            workspace_identity,
            queue_item_id: queue_item_id.to_string(),
            base_revision,
        };
        if let Err(err) = self.bridge_send("queue.sendNow", &params) {
            self.set_client_error("queue.sendNow_failed", err.to_string());
        }
    }

    pub fn start_editing_queue_item(&mut self, sid: &str, queue_item_id: String, text: String) {
        self.pending_edit_request_id = None;
        self.editing_row = None;
        self.editing_queue_item = Some(EditingQueueState {
            session_id: sid.to_string(),
            queue_item_id,
        });
        self.composer.replace_text(text);
        let len = self.composer.text.len();
        self.composer.set_caret(len);
        self.close_mention_state();
    }

    pub fn cancel_editing_queue_item(&mut self) {
        self.pending_edit_request_id = None;
        self.editing_queue_item = None;
        self.composer.clear();
    }

    pub fn submit_editing_queue_item(&mut self) -> bool {
        if self.pending_edit_request_id.is_some() {
            return false;
        }
        let Some(editing) = self.editing_queue_item.clone() else {
            return false;
        };
        let workspace_path = match self.require_workspace(&editing.session_id) {
            Ok(path) => path,
            Err(err) => {
                self.set_client_error("queue.edit_failed", err.to_string());
                return false;
            }
        };
        let workspace_identity = self.session_workspace_identity(&editing.session_id);
        let new_text = self.composer.text.clone();
        let params = QueueEditParams {
            session_id: editing.session_id.clone(),
            workspace_path,
            workspace_identity,
            queue_item_id: editing.queue_item_id.clone(),
            new_text,
            editor_id: None,
        };
        match self.bridge_send("queue.edit", &params) {
            Ok(Some(id)) => {
                // Keep editing state + composer draft intact until an accepted ACK.
                self.pending_edit_request_id = Some(id);
                true
            }
            Ok(None) => {
                self.set_client_error("queue.edit_failed", "bridge is not connected");
                false
            }
            Err(err) => {
                self.set_client_error("queue.edit_failed", err.to_string());
                false
            }
        }
    }

    pub fn request_set_queue_auto_drain(&mut self, sid: &str, auto_drain: bool) {
        let workspace_path = match self.require_workspace(sid) {
            Ok(path) => path,
            Err(err) => {
                self.set_client_error("queue.setAutoDrain_failed", err.to_string());
                return;
            }
        };
        let Some(base_revision) = self.session_base_revision(sid) else {
            self.set_client_error("queue.setAutoDrain_failed", "session snapshot is not ready");
            return;
        };
        let workspace_identity = self.session_workspace_identity(sid);
        let params = QueueSetAutoDrainParams {
            session_id: sid.to_string(),
            workspace_path,
            workspace_identity,
            auto_drain,
            base_revision,
        };
        if let Err(err) = self.bridge_send("queue.setAutoDrain", &params) {
            self.set_client_error("queue.setAutoDrain_failed", err.to_string());
        }
    }

    pub fn request_set_queue_followup_mode(&mut self, sid: &str, mode: &str) {
        if !matches!(mode, "queue" | "guide") {
            return;
        }
        let workspace_path = match self.require_workspace(sid) {
            Ok(path) => path,
            Err(err) => {
                self.set_client_error("queue.setFollowupMode_failed", err.to_string());
                return;
            }
        };
        let Some(base_revision) = self.session_base_revision(sid) else {
            self.set_client_error(
                "queue.setFollowupMode_failed",
                "session snapshot is not ready",
            );
            return;
        };
        let workspace_identity = self.session_workspace_identity(sid);
        let params = QueueSetFollowupModeParams {
            session_id: sid.to_string(),
            workspace_path,
            workspace_identity,
            mode: mode.to_string(),
            base_revision,
        };
        if let Err(err) = self.bridge_send("queue.setFollowupMode", &params) {
            self.set_client_error("queue.setFollowupMode_failed", err.to_string());
        }
    }

    // ── AskUser / userInput dock ─────────────────────────────────────────────

    pub fn active_user_input(&self) -> Option<UserInputRequest> {
        let session_id = self.active_session_id.as_deref()?;
        if let Some(snapshot) = self.snapshot(session_id) {
            if let Some(request) = snapshot
                .pending_interactions
                .iter()
                .find_map(PendingInteraction::user_input_request)
            {
                return Some(request);
            }
        }
        self.conversations.get(session_id).and_then(|conv| {
            conv.pending_permissions
                .iter()
                .find_map(PendingInteraction::user_input_request)
        })
    }

    pub fn has_blocking_interaction(&self) -> bool {
        self.has_active_permission() || self.active_user_input().is_some()
    }

    pub fn toggle_user_input_option(&mut self, q_idx: usize, value: &str, multi: bool) {
        let entry = self.user_input_answers.entry(q_idx).or_default();
        if multi {
            if let Some(pos) = entry.iter().position(|item| item == value) {
                entry.remove(pos);
            } else {
                entry.push(value.to_string());
            }
        } else {
            *entry = vec![value.to_string()];
            self.user_input_custom.clear();
            self.user_input_custom_drafts.remove(&q_idx);
        }
    }

    pub fn set_user_input_question(&mut self, next_idx: usize) {
        let current = self.user_input_question_idx;
        if current != next_idx {
            let draft = self.user_input_custom.text.clone();
            if draft.is_empty() {
                self.user_input_custom_drafts.remove(&current);
            } else {
                self.user_input_custom_drafts.insert(current, draft);
            }
        }
        self.user_input_question_idx = next_idx;
        let draft = self
            .user_input_custom_drafts
            .get(&next_idx)
            .cloned()
            .unwrap_or_default();
        self.user_input_custom.replace_text(draft);
        let len = self.user_input_custom.text.len();
        self.user_input_custom.set_caret(len);
    }

    pub fn submit_user_input(&mut self, accept: bool) {
        let Some(request) = self.active_user_input() else {
            return;
        };
        let Some(session_id) = self.active_session_id.clone() else {
            return;
        };
        let questions = request.questions.clone();
        let answer = if !accept {
            serde_json::json!({ "action": "decline" })
        } else if !questions.is_empty() {
            let current_idx = self
                .user_input_question_idx
                .min(questions.len().saturating_sub(1));
            let current_custom = self.user_input_custom.text.clone();
            if current_custom.is_empty() {
                self.user_input_custom_drafts.remove(&current_idx);
            } else {
                self.user_input_custom_drafts
                    .insert(current_idx, current_custom);
            }
            let mut answers = serde_json::Map::new();
            let mut content = serde_json::Map::new();
            for (idx, question) in questions.iter().enumerate() {
                let custom = self
                    .user_input_custom_drafts
                    .get(&idx)
                    .map(|value| value.trim().to_string())
                    .unwrap_or_default();
                let values = if !question.multi_select && !custom.is_empty() {
                    // ZCode single-select semantics: typing a custom answer clears the
                    // previously selected option and submits only the custom text.
                    vec![custom]
                } else {
                    let mut values = self
                        .user_input_answers
                        .get(&idx)
                        .cloned()
                        .unwrap_or_default();
                    if !custom.is_empty() {
                        values.push(custom);
                    }
                    values
                };
                if values.is_empty() {
                    continue;
                }
                answers.insert(question.question.clone(), Value::String(values.join(", ")));
                let indexed = if question.multi_select {
                    Value::Array(
                        values
                            .iter()
                            .cloned()
                            .map(Value::String)
                            .collect::<Vec<_>>(),
                    )
                } else {
                    Value::String(values[0].clone())
                };
                content.insert(format!("answer_{idx}"), indexed);
            }
            content.insert("answers".to_string(), Value::Object(answers));
            if questions.len() == 1 {
                if let Some(single) = content.get("answer_0").cloned() {
                    content.insert("answer".to_string(), single);
                }
            }
            let mut root = serde_json::Map::new();
            root.insert("action".to_string(), Value::String("accept".to_string()));
            root.insert("content".to_string(), Value::Object(content));
            Value::Object(root)
        } else {
            let custom = self.user_input_custom.text.trim().to_string();
            if !custom.is_empty() {
                serde_json::json!({ "freeText": custom })
            } else if let Some(option_id) = self
                .user_input_answers
                .get(&0)
                .and_then(|values| values.first())
                .cloned()
            {
                serde_json::json!({ "optionId": option_id })
            } else {
                serde_json::json!({})
            }
        };
        match self.request_reply_user_input(&session_id, &request.interaction_id, answer) {
            Ok(Some(_)) => {}
            Ok(None) => {
                self.set_client_error("session.replyUserInput_failed", "bridge is not connected")
            }
            Err(err) => self.set_client_error("session.replyUserInput_failed", err.to_string()),
        }
        self.user_input_answers.clear();
        self.user_input_custom_drafts.clear();
        self.user_input_custom.clear();
        self.user_input_question_idx = 0;
    }

    // ── @ file / slash command completion ───────────────────────────────────

    fn close_mention_state(&mut self) {
        self.mention_open = false;
        self.mention_query.clear();
        self.mention_active_index = 0;
        self.mention_start_byte = None;
        self.mention_dismissed_key = None;
        self.mention_last_signature = None;
    }

    fn active_workspace_root(&self) -> Option<(String, Option<String>)> {
        if let Some(session_id) = self.active_session_id.as_deref() {
            if let Some(path) = self.session_workspace(session_id) {
                let identity = self.session_workspace_identity(session_id);
                return Some((path, identity));
            }
        }
        self.active_project()
            .or_else(|| self.projects.first())
            .and_then(|project| project.primary_root.clone())
            .filter(|root| !root.trim().is_empty())
            .map(|root| (root, None))
    }

    fn request_mention_files_search(&mut self, query: &str) {
        let Some((root_path, workspace_identity)) = self.active_workspace_root() else {
            self.mention_files_request = None;
            return;
        };
        let params = FilesSearchParams {
            root_path,
            workspace_identity,
            query: query.to_string(),
            limit: None,
            refresh: None,
        };
        match self.bridge_send("files.search", &params) {
            Ok(Some(id)) => {
                self.mention_files_request = Some((id, query.to_string()));
            }
            Ok(None) => {
                self.mention_files_request = None;
            }
            Err(err) => {
                self.mention_files_request = None;
                self.set_client_error("files.search_failed", err.to_string());
            }
        }
    }

    fn ensure_mention_commands_loaded(&mut self) {
        let Some((workspace_path, workspace_identity)) = self.active_workspace_root() else {
            return;
        };
        let key = workspace_identity
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| workspace_path.clone());
        if self.commands_loaded_workspace.as_deref() == Some(key.as_str()) {
            return;
        }
        let session_id = self.active_session_id.clone();
        let params = CommandsListParams {
            workspace_path,
            workspace_identity,
            session_id,
        };
        match self.bridge_send("commands.list", &params) {
            Ok(Some(_)) => {
                self.commands_loaded_workspace = Some(key.clone());
                self.commands_request_key = Some(key);
            }
            Ok(None) => {
                self.commands_loaded_workspace = None;
            }
            Err(err) => {
                self.commands_loaded_workspace = None;
                self.set_client_error("commands.list_failed", err.to_string());
            }
        }
    }

    pub fn update_mention_from_composer(&mut self) {
        let text = self.composer.text.clone();
        let mut caret = self.composer.focus.min(text.len());
        while caret > 0 && !text.is_char_boundary(caret) {
            caret -= 1;
        }
        let prefix = &text[..caret];
        let mut found: Option<(usize, char)> = None;
        for (idx, ch) in prefix.char_indices().rev() {
            if ch.is_whitespace() {
                break;
            }
            if ch == '@' || ch == '/' {
                let before_ok = prefix[..idx]
                    .chars()
                    .next_back()
                    .is_none_or(char::is_whitespace);
                if before_ok {
                    found = Some((idx, ch));
                }
                break;
            }
        }
        let Some((start, trigger)) = found else {
            self.close_mention_state();
            return;
        };
        let query = prefix[start + trigger.len_utf8()..].to_string();
        let signature = format!("{trigger}:{query}");
        self.mention_trigger = trigger;
        self.mention_query = query.clone();
        self.mention_start_byte = Some(start);
        if self.mention_dismissed_key.as_deref() == Some(signature.as_str()) {
            self.mention_open = false;
            return;
        }
        let changed = self.mention_last_signature.as_deref() != Some(signature.as_str());
        if changed {
            self.mention_active_index = 0;
            self.mention_last_signature = Some(signature);
        }
        self.mention_open = true;
        match trigger {
            '@' => {
                if changed {
                    self.request_mention_files_search(&query);
                }
            }
            '/' => self.ensure_mention_commands_loaded(),
            _ => {}
        }
    }

    pub fn mention_candidates(&self) -> Vec<MentionCandidate> {
        let query = self.mention_query.trim().to_lowercase();
        let matches_query = |text: &str| query.is_empty() || text.to_lowercase().contains(&query);
        let mut out = Vec::new();
        if self.mention_trigger == '@' {
            for file in &self.mention_files {
                if matches_query(&file.name) || matches_query(&file.relative_path) {
                    out.push(MentionCandidate::File(file.clone()));
                }
            }
        } else {
            for command in &self.mention_commands {
                let matched = matches_query(&command.name)
                    || command.description.as_deref().is_some_and(matches_query)
                    || command.input_hint.as_deref().is_some_and(matches_query);
                if matched {
                    out.push(MentionCandidate::Command(command.clone()));
                }
            }
            for skill in &self.mention_skills {
                let matched = matches_query(&skill.name)
                    || skill.description.as_deref().is_some_and(matches_query);
                if matched {
                    out.push(MentionCandidate::Skill(skill.clone()));
                }
            }
        }
        out
    }

    pub fn step_mention(&mut self, down: bool) {
        let count = self.mention_candidates().len();
        if count == 0 {
            self.mention_active_index = 0;
            return;
        }
        let current = self.mention_active_index.min(count - 1);
        let next = if down {
            if self.mention_trigger == '@' {
                (current + 1) % count
            } else {
                (current + 1).min(count - 1)
            }
        } else if self.mention_trigger == '@' {
            (current + count - 1) % count
        } else {
            current.saturating_sub(1)
        };
        self.mention_active_index = next;
    }

    pub fn accept_mention_selection(&mut self) -> bool {
        let candidates = self.mention_candidates();
        if candidates.is_empty() {
            return false;
        }
        let index = self.mention_active_index.min(candidates.len() - 1);
        let Some(candidate) = candidates.get(index).cloned() else {
            return false;
        };
        let insertion = match candidate {
            MentionCandidate::File(file) => {
                format!("[{}](./{}) ", file.name, file.relative_path)
            }
            MentionCandidate::Command(command) => format!("/{} ", command.name),
            MentionCandidate::Skill(skill) => {
                let path = skill.path.as_deref().unwrap_or(skill.name.as_str());
                format!("[${}]({}) ", skill.name, path)
            }
        };
        let text = self.composer.text.clone();
        let mut caret = self.composer.focus.min(text.len());
        while caret > 0 && !text.is_char_boundary(caret) {
            caret -= 1;
        }
        let Some(start) = self
            .mention_start_byte
            .filter(|start| *start <= caret && text.is_char_boundary(*start))
        else {
            return false;
        };
        let mut updated = String::with_capacity(text.len() + insertion.len());
        updated.push_str(&text[..start]);
        updated.push_str(&insertion);
        updated.push_str(&text[caret..]);
        self.composer.replace_text(updated);
        let new_caret = start + insertion.len();
        self.composer.set_caret(new_caret);
        self.close_mention_state();
        true
    }

    pub fn dismiss_mention(&mut self) {
        if !self.mention_open && self.mention_start_byte.is_none() && self.mention_query.is_empty()
        {
            return;
        }
        self.mention_dismissed_key =
            Some(format!("{}:{}", self.mention_trigger, self.mention_query));
        self.mention_open = false;
        self.mention_active_index = 0;
    }

    // ── Find in conversation ────────────────────────────────────────────────

    pub fn open_find(&mut self) {
        self.find_open = true;
    }

    pub fn close_find(&mut self) {
        self.find_open = false;
        self.find_scroll_row = None;
        self.pending_focus_composer = true;
    }

    pub fn find_matches_for(&self, sid: &str) -> Vec<i64> {
        let query = self.find_query.text.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        self.rows(sid)
            .iter()
            .filter(|row| row.kind == "userInput" || row.kind == "assistantText")
            .filter(|row| {
                let text = row.text_str();
                !text.is_empty() && text.to_lowercase().contains(&query)
            })
            .map(|row| row.row_id)
            .collect()
    }

    pub fn step_find(&mut self, next: bool) {
        let Some(session_id) = self.active_session_id.clone() else {
            self.find_active_index = 0;
            self.find_scroll_row = None;
            return;
        };
        let matches = self.find_matches_for(&session_id);
        if matches.is_empty() {
            self.find_active_index = 0;
            self.find_scroll_row = None;
            return;
        }
        let current = self.find_active_index.min(matches.len() - 1);
        let index = if next {
            (current + 1) % matches.len()
        } else {
            (current + matches.len() - 1) % matches.len()
        };
        self.find_active_index = index;
        self.find_scroll_row = Some(matches[index]);
    }

    fn require_workspace(&self, session_id: &str) -> io::Result<String> {
        self.session_workspace(session_id).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("no workspace path known for session {session_id}"),
            )
        })
    }

    fn foreground_execution_id(&self, session_id: &str) -> Option<String> {
        let snapshot = self.snapshot(session_id)?;
        snapshot.control.active_works.iter().find_map(|work| {
            work.get("foregroundExecutionId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
    }

    // ── High-level UI actions ───────────────────────────────────────────────

    pub fn select_session_and_subscribe(&mut self, session_id: &str) -> io::Result<Option<u64>> {
        self.set_last_error(None);
        self.select_session(session_id);
        self.pending_settle = true;
        self.stream_delta_pending = false;
        if self.settings.side_pane_open {
            let _ = self.refresh_workspace_data();
        }
        self.request_session_subscribe(session_id)
    }

    fn draft_send_target(&self) -> Option<(String, Option<String>)> {
        let primary_root = |project: &ProjectSummary| {
            project
                .primary_root
                .as_deref()
                .map(str::trim)
                .filter(|root| !root.is_empty())
                .map(ToOwned::to_owned)
        };
        if let Some(project) = self.active_project() {
            if let Some(root) = primary_root(project) {
                return Some((root, Some(project.id.clone())));
            }
        }
        if let Some(project) = self.projects.first() {
            if let Some(root) = primary_root(project) {
                return Some((root, Some(project.id.clone())));
            }
        }
        None
    }

    fn composer_missing_project_message(&self) -> String {
        match self.locale {
            Locale::ZhCn => "请先添加并打开一个项目，再发送消息。".to_string(),
            Locale::EnUs => "Add and open a project before sending a message.".to_string(),
        }
    }

    fn composer_missing_workspace_message(&self) -> String {
        match self.locale {
            Locale::ZhCn => "当前会话缺少工作区路径，请选择项目后重试。".to_string(),
            Locale::EnUs => {
                "This session has no workspace path; select a project and retry.".to_string()
            }
        }
    }

    fn pending_send_matches(&self, response_id: Option<u64>, stage: PendingSendStage) -> bool {
        let Some(pending) = self.pending_send.as_ref() else {
            return false;
        };
        pending.stage == stage
            && match pending.request_id {
                None => true,
                Some(expected) => response_id.is_none() || response_id == Some(expected),
            }
    }

    fn restore_pending_send(&mut self) -> bool {
        let Some(pending) = self.pending_send.take() else {
            return false;
        };
        let was_optimistic_draft =
            pending.session_id.is_none() && pending.stage == PendingSendStage::Creating;
        if !pending.local_id.is_empty() {
            self.local_prompts
                .retain(|echo| echo.local_id.as_str() != pending.local_id.as_str());
        }
        if let Some(session_id) = pending.session_id.as_deref() {
            let should_revert = self.sessions.iter().any(|session| {
                session.session_id == session_id && session.phase.as_deref() == Some("prewarming")
            });
            if should_revert {
                let (reverted_phase, reverted_status) = self
                    .conversations
                    .get(session_id)
                    .and_then(|conv| conv.status.as_ref())
                    .and_then(|status| {
                        if status.phase.is_empty() {
                            None
                        } else {
                            Some((
                                Some(status.phase.clone()),
                                phase_to_status(&status.phase).map(ToOwned::to_owned),
                            ))
                        }
                    })
                    .unwrap_or((None, None));
                if let Some(session) = self
                    .sessions
                    .iter_mut()
                    .find(|session| session.session_id == session_id)
                {
                    session.phase = reverted_phase;
                    session.status = reverted_status;
                }
            }
        }
        self.composer.replace_text(pending.raw_text);
        for attachment in pending.attachments {
            if !self
                .composer_attachments
                .iter()
                .any(|existing| existing.path == attachment.path)
            {
                self.composer_attachments.push(attachment);
            }
        }
        if was_optimistic_draft {
            // 创建失败时直接瞬切回草稿并恢复文字/附件，避免播放反向过渡动画。
            self.pending_instant = true;
            self.suppress_next_active_settle = false;
            self.draft_promoted_session = None;
            self.draft_transition_until_ms = 0;
            self.draft_transition_wake_pending = false;
        }
        true
    }

    fn allocate_local_prompt_echo(
        &mut self,
        session_id: Option<String>,
        text: String,
        attachments: &[Attachment],
        known_max_row_id: i64,
    ) -> String {
        self.next_local_prompt_seq = self.next_local_prompt_seq.saturating_add(1);
        let local_id = format!("lp-{}", self.next_local_prompt_seq);
        self.local_prompts.push(LocalPromptEcho {
            local_id: local_id.clone(),
            session_id,
            text,
            attachment_names: attachments
                .iter()
                .map(|attachment| attachment.name.clone())
                .collect(),
            known_max_row_id,
            created_at: now_ms(),
        });
        self.timeline_at_bottom = true;
        self.timeline_far_from_bottom = false;
        local_id
    }

    fn send_pending_after_subscribe(&mut self) {
        let Some(pending) = self.pending_send.as_ref() else {
            return;
        };
        let Some(session_id) = pending.session_id.clone() else {
            self.restore_pending_send();
            return;
        };
        let params = SessionSendParams {
            session_id,
            workspace_path: pending.workspace_path.clone(),
            workspace_identity: pending.workspace_identity.clone(),
            text: pending.text.clone(),
            requested_delivery: None,
            model_selection: pending.model_selection.clone(),
            mode: pending.mode.clone(),
            plan_enabled: pending.plan_enabled,
            attachments: if pending.attachments.is_empty() {
                None
            } else {
                Some(pending.attachments.clone())
            },
            command_id: None,
        };
        if let Some(pending) = self.pending_send.as_mut() {
            pending.stage = PendingSendStage::Sending;
            pending.request_id = None;
        }
        match self.request_session_send_with(params) {
            Ok(Some(request_id)) => {
                if let Some(pending) = self.pending_send.as_mut() {
                    pending.request_id = Some(request_id);
                }
            }
            Ok(None) => {
                self.restore_pending_send();
                self.set_client_error("composer.send_failed", "bridge is not connected");
            }
            Err(err) => {
                self.restore_pending_send();
                self.set_client_error("composer.send_failed", err.to_string());
            }
        }
    }

    fn handle_pending_send_response_err(
        &mut self,
        response_id: Option<u64>,
        method: &str,
        error: &BridgeError,
    ) -> bool {
        let stage = match method {
            "sessions.create" => PendingSendStage::Creating,
            "session.subscribe" => PendingSendStage::Subscribing,
            "session.send" => PendingSendStage::Sending,
            _ => return false,
        };
        if !self.pending_send_matches(response_id, stage) {
            return false;
        }
        self.restore_pending_send();
        self.set_last_error(Some(error.clone()));
        true
    }

    fn submit_composer_inner(&mut self) -> io::Result<(Option<u64>, Option<String>)> {
        if self.pending_send.is_some() {
            return Ok((None, None));
        }
        let raw_text = self.composer.text.clone();
        let text = raw_text.trim().to_string();
        let attachments = self.composer_attachments.clone();
        if text.is_empty() && attachments.is_empty() {
            return Ok((None, None));
        }
        let model_selection = self.models.active_selection.clone();
        let mode = Some(self.settings.mode.clone()).filter(|value| !value.trim().is_empty());
        let plan_enabled = Some(self.settings.plan_enabled);
        let history_text = text.clone();
        let attachment_param = if attachments.is_empty() {
            None
        } else {
            Some(attachments.clone())
        };

        if let Some(session_id) = self.active_session_id.clone() {
            let Some(workspace_path) = self.session_workspace(&session_id) else {
                self.set_client_error(
                    "composer.no_workspace",
                    self.composer_missing_workspace_message(),
                );
                return Ok((None, None));
            };
            let workspace_identity = self
                .session_by_id(&session_id)
                .and_then(|session| session.workspace_identity.clone());
            let project_id = self
                .session_by_id(&session_id)
                .and_then(|session| session.project_id.clone());
            let enqueue = self.is_session_streaming(&session_id)
                && self.snapshot(&session_id).is_some_and(|snap| {
                    snap.input_routing.get("mode").and_then(Value::as_str) == Some("enqueue")
                });
            let local_id = if enqueue {
                String::new()
            } else {
                let known_max_row_id = self
                    .rows(&session_id)
                    .iter()
                    .map(|row| row.row_id)
                    .max()
                    .unwrap_or(0);
                let local_id = self.allocate_local_prompt_echo(
                    Some(session_id.clone()),
                    text.clone(),
                    &attachments,
                    known_max_row_id,
                );
                if let Some(session) = self
                    .sessions
                    .iter_mut()
                    .find(|s| s.session_id == session_id)
                {
                    session.phase = Some("prewarming".into());
                    session.status = Some("running".into());
                }
                local_id
            };
            let pending = PendingSend {
                raw_text,
                text: text.clone(),
                attachments,
                model_selection: model_selection.clone(),
                mode: mode.clone(),
                plan_enabled,
                project_id,
                session_id: Some(session_id.clone()),
                workspace_path: workspace_path.clone(),
                workspace_identity: workspace_identity.clone(),
                local_id: local_id.clone(),
                stage: PendingSendStage::Sending,
                request_id: None,
            };
            self.composer.replace_text("");
            self.composer_attachments.clear();
            self.pending_send = Some(pending);
            let params = SessionSendParams {
                session_id,
                workspace_path,
                workspace_identity,
                text,
                requested_delivery: None,
                model_selection,
                mode,
                plan_enabled,
                attachments: attachment_param,
                command_id: None,
            };
            match self.request_session_send_with(params) {
                Ok(Some(id)) => {
                    if let Some(pending) = self.pending_send.as_mut() {
                        pending.request_id = Some(id);
                    }
                    self.record_prompt_history(&history_text);
                    let returned_local = (!local_id.is_empty()).then_some(local_id);
                    Ok((Some(id), returned_local))
                }
                Ok(None) => {
                    self.restore_pending_send();
                    Ok((None, None))
                }
                Err(err) => {
                    self.restore_pending_send();
                    self.set_client_error("composer.send_failed", err.to_string());
                    Err(err)
                }
            }
        } else {
            let Some((workspace_path, project_id)) = self.draft_send_target() else {
                let _ = self.close_all_popovers();
                self.add_project_open = true;
                self.set_client_error(
                    "composer.no_project",
                    self.composer_missing_project_message(),
                );
                return Ok((None, None));
            };
            let local_id = self.allocate_local_prompt_echo(None, text.clone(), &attachments, 0);
            let pending = PendingSend {
                raw_text,
                text: text.clone(),
                attachments,
                model_selection: model_selection.clone(),
                mode: mode.clone(),
                plan_enabled,
                project_id: project_id.clone(),
                session_id: None,
                workspace_path: workspace_path.clone(),
                workspace_identity: None,
                local_id: local_id.clone(),
                stage: PendingSendStage::Creating,
                request_id: None,
            };
            self.composer.replace_text("");
            self.composer_attachments.clear();
            self.pending_send = Some(pending);
            let params = SessionsCreateParams {
                project_id,
                workspace_path: Some(workspace_path),
                model_selection,
                first_message: None,
                mode,
                plan_enabled,
                session_id: None,
            };
            match self.request_session_create(params) {
                Ok(Some(id)) => {
                    if let Some(pending) = self.pending_send.as_mut() {
                        pending.request_id = Some(id);
                    }
                    if !self.settings.reduced_motion {
                        self.draft_transition_until_ms = now_ms().saturating_add(750);
                        self.draft_transition_wake_pending = true;
                    }
                    self.record_prompt_history(&history_text);
                    let returned_local = (!local_id.is_empty()).then_some(local_id);
                    Ok((Some(id), returned_local))
                }
                Ok(None) => {
                    self.restore_pending_send();
                    Ok((None, None))
                }
                Err(err) => {
                    self.restore_pending_send();
                    self.set_client_error("composer.create_failed", err.to_string());
                    Err(err)
                }
            }
        }
    }

    pub fn submit_composer_returning_local_id(&mut self) -> Option<String> {
        match self.submit_composer_inner() {
            Ok((_, local_id)) => local_id,
            Err(_) => None,
        }
    }

    pub fn submit_composer(&mut self) -> io::Result<Option<u64>> {
        self.submit_composer_inner().map(|(id, _)| id)
    }

    pub fn cancel_active_session(&mut self) -> io::Result<Option<u64>> {
        let Some(session_id) = self.active_session_id.clone() else {
            return Ok(None);
        };
        self.request_session_cancel(&session_id)
    }

    pub fn reply_permission_selected(
        &mut self,
        option_id: Option<&str>,
    ) -> io::Result<Option<u64>> {
        let Some(session_id) = self.active_session_id.clone() else {
            return Ok(None);
        };
        let Some(interaction) = self.permissions.active().cloned() else {
            return Ok(None);
        };
        let chosen = option_id
            .map(ToOwned::to_owned)
            .or_else(|| self.permissions.selected_option_id.clone());
        let free_text = if chosen.is_none() {
            non_empty_string(&self.permissions.free_text)
        } else {
            None
        };
        self.permissions.submitting = true;
        match self.request_reply_permission(
            &session_id,
            &interaction.interaction_id,
            chosen.as_deref(),
            free_text.as_deref(),
            None,
        ) {
            Ok(id) => Ok(id),
            Err(err) => {
                self.permissions.submitting = false;
                Err(err)
            }
        }
    }

    pub fn open_preview_file(&mut self, path: &str) -> io::Result<Option<u64>> {
        let current_path = self
            .preview
            .path
            .as_deref()
            .or_else(|| self.preview.file.as_ref().map(|file| file.path.as_str()));
        if current_path != Some(path) {
            self.reset_preview_file_modes();
        }
        self.preview.open_file(path);
        self.request_files_read(path, None, None)
    }

    pub fn open_preview_diff(
        &mut self,
        workspace_path: &str,
        path: &str,
    ) -> io::Result<Option<u64>> {
        self.preview.open_diff(path);
        self.request_git_diff(workspace_path, path, None, Some("unstaged"))
    }

    pub fn refresh_workspace_data(&mut self) -> io::Result<()> {
        let _ = self.request_projects_list(false)?;
        let _ = self.request_sessions_list(None, None, self.include_archived_sessions, false)?;
        let _ = self.request_models_list(None)?;
        let active = self.active_session_id.clone();
        let workspace = active
            .and_then(|session_id| self.session_workspace(&session_id))
            .or_else(|| {
                self.active_project()
                    .and_then(|project| project.primary_root.clone())
            });
        if let Some(workspace) = workspace {
            let _ = self.request_git_status(&workspace)?;
            let _ = self.request_git_branches(&workspace)?;
        }
        Ok(())
    }

    // ── Perf sampling ───────────────────────────────────────────────────────

    pub fn refresh_perf_stats(&mut self) -> PerfStats {
        self.perf_stats = read_proc_self_statm();
        self.perf_samples += 1;
        self.perf_stats
    }

    /// Visible RSS readings used by the sidebar (floor MiB) and demo bar (rounded MB).
    fn perf_visible_mib(stats: &PerfStats) -> (u64, u64) {
        let bytes = stats.rss_bytes as f64;
        let floor = stats.rss_bytes / (1024 * 1024);
        let rounded = (bytes / (1024.0 * 1024.0)).round() as u64;
        (floor, rounded)
    }

    /// Refresh perf counters when due; return true only when a displayed RSS
    /// reading changed so idle polls do not claim a redraw.
    pub fn refresh_perf_if_due(&mut self, now_ms_value: i64, interval_ms: i64) -> bool {
        if self.perf_samples == 0
            || now_ms_value.saturating_sub(self.perf_stats.sampled_at_ms) >= interval_ms.max(100)
        {
            let before = Self::perf_visible_mib(&self.perf_stats);
            self.refresh_perf_stats();
            let after = Self::perf_visible_mib(&self.perf_stats);
            before != after
        } else {
            false
        }
    }
}

fn non_empty_string(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn phase_to_status(phase: &str) -> Option<&'static str> {
    match phase {
        "prewarming" | "running" => Some("running"),
        "error" => Some("error"),
        "completedSuccess" | "completedInterrupted" => Some("completed"),
        "draft" | "" => None,
        _ => None,
    }
}

fn sort_projects(projects: &mut [ProjectSummary]) {
    projects.sort_by(|a, b| a.position.cmp(&b.position).then_with(|| a.id.cmp(&b.id)));
}

fn sort_sessions(sessions: &mut [SessionSummary]) {
    sessions.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
            .then_with(|| a.session_id.cmp(&b.session_id))
    });
}

fn upsert_pending(list: &mut Vec<PendingInteraction>, interaction: PendingInteraction) {
    if let Some(existing) = list
        .iter_mut()
        .find(|p| p.interaction_id == interaction.interaction_id)
    {
        *existing = interaction;
    } else {
        list.push(interaction);
    }
}

fn upsert_row(rows: &mut RowsWindow, row: ConversationRow) {
    match rows.window.binary_search_by_key(&row.row_id, |r| r.row_id) {
        Ok(index) => rows.window[index] = row,
        Err(index) => {
            let was_len = rows.window.len() as i64;
            rows.window.insert(index, row);
            if rows.total_count < was_len {
                rows.total_count = was_len;
            }
            rows.total_count = rows.total_count.saturating_add(1);
        }
    }
    if rows.first_row_id.is_none() {
        rows.first_row_id = rows.window.first().map(|r| r.row_id);
    }
}

fn remove_row(rows: &mut RowsWindow, row_id: i64) {
    if let Ok(index) = rows.window.binary_search_by_key(&row_id, |r| r.row_id) {
        rows.window.remove(index);
        rows.total_count = rows.total_count.saturating_sub(1);
    }
    rows.first_row_id = rows.window.first().map(|r| r.row_id);
}

fn normalize_session_mode(mode: &str) -> Option<&'static str> {
    match mode.trim() {
        "build" => Some("build"),
        "edit" => Some("edit"),
        "yolo" => Some("yolo"),
        "guarded" => Some("guarded"),
        "plan" => Some("build"),
        _ => None,
    }
}

fn transition_plan_enabled(config: &SessionConfigState) -> Option<bool> {
    if let Some(value) = config
        .plan_transition
        .as_ref()
        .and_then(|transition| transition.get("planEnabled"))
        .and_then(Value::as_bool)
    {
        return Some(value);
    }
    config
        .plan_enabled
        .or_else(|| (config.mode.trim() == "plan").then_some(true))
}

fn reduce_delta(conv: &mut ConversationState, delta: &ConversationDelta) -> bool {
    let mut perms_changed = false;
    match delta.op.as_str() {
        "row.appended" | "row.upserted" => {
            if let Some(row) = &delta.row {
                if let Some(snapshot) = conv.snapshot.as_mut() {
                    upsert_row(&mut snapshot.rows, row.clone());
                }
            }
        }
        "row.removed" => {
            if let Some(row_id) = delta.from_row_id.or(delta.row_id) {
                if let Some(snapshot) = conv.snapshot.as_mut() {
                    remove_row(&mut snapshot.rows, row_id);
                }
            }
        }
        "row.delta" => {
            if let (Some(row_id), Some(path), Some(append)) =
                (delta.row_id, delta.path.as_deref(), delta.append.as_deref())
            {
                if let Some(snapshot) = conv.snapshot.as_mut() {
                    if let Some(row) = snapshot.rows.window.iter_mut().find(|r| r.row_id == row_id)
                    {
                        row.append_stream_path(path, append);
                    }
                }
            }
        }
        "state.updated" => {
            if let Some(patch) = &delta.patch {
                if let Some(snapshot) = conv.snapshot.as_mut() {
                    snapshot.apply_patch(patch);
                    conv.revision = snapshot.revision;
                    if patch.contains("pendingInteractions") {
                        conv.pending_permissions = snapshot.pending_interactions.clone();
                        perms_changed = true;
                    }
                }
            }
        }
        _ => {}
    }
    if let Some(revision) = delta.revision {
        if let Some(snapshot) = conv.snapshot.as_mut() {
            snapshot.revision = revision;
        }
        conv.revision = revision;
    }
    if let Some(snapshot) = conv.snapshot.as_mut() {
        if snapshot.revision > conv.revision {
            conv.revision = snapshot.revision;
        }
    }
    conv.refresh_streaming();
    perms_changed
}

/// Keep only `scheme://host/path` followed by `?[redacted]` when the link
/// carries a query or fragment, so OAuth codes/state never render in settings.
fn redact_deep_link_url(url: &str) -> String {
    let url = url.trim();
    let cut = [url.find('?'), url.find('#')].into_iter().flatten().min();
    match cut {
        Some(index) => format!("{}?[redacted]", &url[..index]),
        None => url.to_string(),
    }
}

/// Replace API keys in provider/model config payloads with a placeholder before
/// they reach decoded state or the retained `last_result` JSON.
fn redact_api_keys(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                if key == "apiKey" || key == "api_key" {
                    if !child.is_null() {
                        *child = Value::String("[redacted]".to_string());
                    }
                } else {
                    redact_api_keys(child);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_api_keys(item);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn v4_snapshot_delta_reducer_applies_patches_and_resets() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::ZhCn);
        state.select_session("s1");

        let snapshot: ConversationSnapshot = serde_json::from_value(json!({
            "protocolVersion": 1,
            "sessionId": "s1",
            "logEpoch": "epoch_1",
            "seq": 10,
            "revision": 3,
            "control": {
                "phase": "running",
                "sessionEnded": false,
                "canStop": true,
                "stopState": "stoppable",
                "stopTargetKind": "assistant",
                "activeWorks": [{"kind": "primaryTurn"}],
                "lastError": null,
                "apiRetry": null
            },
            "meta": {"title": "Reducer test", "titleSource": "generated"},
            "config": {
                "provider": "zai",
                "model": "glm-4.7",
                "thought": "high",
                "thoughtLevels": ["low", "high"],
                "followupMode": "queue",
                "mode": "build"
            },
            "pendingInteractions": [],
            "rows": {
                "window": [
                    {"rowId": 1, "turnId": "turn_1", "createdAt": 1, "createdAtSeq": 1, "kind": "turnHeader", "origin": "userInput", "state": "running"},
                    {"rowId": 2, "turnId": "turn_1", "createdAt": 2, "createdAtSeq": 2, "kind": "userInput", "text": "hi"},
                    {"rowId": 3, "turnId": "turn_1", "createdAt": 3, "createdAtSeq": 3, "kind": "reasoning", "text": "think", "state": "streaming"},
                    {"rowId": 4, "turnId": "turn_1", "createdAt": 4, "createdAtSeq": 4, "kind": "toolCall", "toolCallId": "c1", "toolName": "bash", "status": "running", "inputText": ""}
                ],
                "totalCount": 4,
                "firstRowId": 1
            }
        }))
        .expect("snapshot fixture");

        let snapshot_event = SessionSnapshotEvent {
            session_id: "s1".into(),
            workspace_path: "/w".into(),
            workspace_identity: None,
            subscription_id: "sub_1".into(),
            topic: "conversation/s1".into(),
            log_epoch: "epoch_1".into(),
            from_seq: 0,
            to_seq: 10,
            sent_at: 100,
            snapshot: snapshot.clone(),
        };
        assert!(state.apply_snapshot_event(&snapshot_event));
        assert_eq!(state.rows("s1").len(), 4);
        assert!(state.is_session_streaming("s1"));
        // Thinking / tool folds default collapsed and toggle by (sessionId, rowId).
        assert!(!state.is_thinking_expanded("s1", 3));
        assert!(!state.is_tool_expanded("s1", 4));
        assert!(state.toggle_thinking("s1", 3));
        assert!(state.is_thinking_expanded("s1", 3));
        assert!(state.toggle_tool("s1", 4));
        assert!(state.is_tool_expanded("s1", 4));

        let delta_event: SessionDeltaEvent = serde_json::from_value(json!({
            "sessionId": "s1",
            "workspacePath": "/w",
            "subscriptionId": "sub_1",
            "topic": "conversation/s1",
            "fromSeq": 10,
            "toSeq": 13,
            "sentAt": 200,
            "deltas": [
                {"op": "row.appended", "row": {"rowId": 5, "turnId": "turn_1", "createdAt": 5, "createdAtSeq": 5, "kind": "assistantText", "text": "", "state": "streaming"}},
                {"op": "row.upserted", "row": {"rowId": 3, "turnId": "turn_1", "createdAt": 3, "createdAtSeq": 3, "kind": "reasoning", "text": "think", "state": "complete"}},
                {"op": "row.upserted", "row": {"rowId": 1, "turnId": "turn_1", "createdAt": 1, "createdAtSeq": 1, "kind": "turnHeader", "origin": "userInput", "state": "completedSuccess"}},
                {"op": "row.delta", "rowId": 5, "path": "text", "append": "Hello "},
                {"op": "row.delta", "rowId": 5, "path": "text", "append": "world"},
                {"op": "row.upserted", "row": {"rowId": 5, "turnId": "turn_1", "createdAt": 5, "createdAtSeq": 5, "kind": "assistantText", "text": "Hello world", "state": "complete"}},
                {"op": "row.upserted", "row": {"rowId": 4, "turnId": "turn_1", "createdAt": 4, "createdAtSeq": 4, "kind": "toolCall", "toolCallId": "c1", "toolName": "bash", "status": "success", "inputText": "done", "output": {"output": "ok"}}},
                {"op": "state.updated", "patch": {
                    "revision": 4,
                    "control": {
                        "phase": "completedSuccess",
                        "sessionEnded": true,
                        "canStop": false,
                        "stopState": "idle",
                        "stopTargetKind": "assistant",
                        "activeWorks": [],
                        "lastError": null,
                        "apiRetry": null
                    },
                    "pendingInteractions": []
                }}
            ]
        }))
        .expect("delta fixture");
        assert!(state.apply_delta_event(&delta_event));

        assert_eq!(state.row("s1", 5).unwrap().text_str(), "Hello world");
        let tool = state.row("s1", 4).unwrap();
        assert_eq!(tool.status.as_deref(), Some("success"));
        assert_eq!(tool.tool_output_text(), Some("ok"));
        {
            let snap = state.snapshot("s1").unwrap();
            assert_eq!(snap.revision, 4);
            assert_eq!(snap.rows.window.len(), 5);
            assert_eq!(snap.rows.total_count, 5);
            assert_eq!(
                snap.rows
                    .window
                    .iter()
                    .find(|r| r.row_id == 5)
                    .unwrap()
                    .text_str(),
                "Hello world"
            );
            assert_eq!(snap.control.phase, "completedSuccess");
            assert!(snap.control.session_ended);
        }
        assert_eq!(state.conversations["s1"].seq, 13);
        assert_eq!(state.conversations["s1"].revision, 4);
        assert!(!state.is_session_streaming("s1"));

        // Pending permission request → resolved through session.permission events.
        let permission_request: SessionPermissionEvent = serde_json::from_value(json!({
            "sessionId": "s1",
            "workspacePath": "/w",
            "subscriptionId": "sub_1",
            "action": "request",
            "interactionId": "int_1",
            "kind": "permission",
            "interaction": {
                "interactionId": "int_1",
                "kind": "permission",
                "createdAt": 1,
                "payload": {
                    "kind": "permission",
                    "toolCallId": "c1",
                    "toolName": "bash",
                    "summary": "Run tests?",
                    "detail": {},
                    "options": [{"optionId": "allow", "label": "Allow", "kind": "allowOnce"}]
                }
            }
        }))
        .unwrap();
        assert!(state.apply_permission_event(&permission_request));
        assert_eq!(state.conversations["s1"].pending_permissions.len(), 1);
        assert_eq!(state.permissions.pending.len(), 1);
        assert_eq!(
            state.permissions.selected_option_id.as_deref(),
            Some("allow")
        );

        let permission_resolved: SessionPermissionEvent = serde_json::from_value(json!({
            "sessionId": "s1",
            "workspacePath": "/w",
            "subscriptionId": "sub_1",
            "action": "resolved",
            "interactionId": "int_1",
            "kind": "permission",
            "interaction": null
        }))
        .unwrap();
        assert!(state.apply_permission_event(&permission_resolved));
        assert!(state.conversations["s1"].pending_permissions.is_empty());
        assert!(state.permissions.pending.is_empty());

        // reset via a fresh snapshot on the same subscription/epoch reset semantics.
        let mut reset_snapshot = snapshot;
        reset_snapshot.rows = RowsWindow::default();
        reset_snapshot.revision = 9;
        reset_snapshot.seq = 20;
        reset_snapshot.control.phase = "draft".into();
        reset_snapshot.control.active_works.clear();
        let reset_event = SessionSnapshotEvent {
            session_id: "s1".into(),
            workspace_path: "/w".into(),
            workspace_identity: None,
            subscription_id: "sub_1".into(),
            topic: "conversation/s1".into(),
            log_epoch: "epoch_2".into(),
            from_seq: 0,
            to_seq: 20,
            sent_at: 300,
            snapshot: reset_snapshot,
        };
        assert!(state.apply_snapshot_event(&reset_event));
        assert!(state.rows("s1").is_empty());
        assert_eq!(state.conversations["s1"].seq, 20);
        assert_eq!(state.conversations["s1"].log_epoch, "epoch_2");
        assert_eq!(state.snapshot("s1").unwrap().revision, 9);
    }

    fn poll_until(
        state: &mut AppState,
        timeout: std::time::Duration,
        mut cond: impl FnMut(&AppState) -> bool,
    ) {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            state.poll_bridge();
            if cond(state) {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for fake bridge; last_error={:?}",
                state.last_error
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn read_bridge_requests(log: &std::path::Path) -> Vec<Value> {
        std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str::<Value>(line).expect("request json"))
            .collect()
    }

    fn spawn_request_logging_bridge(
        tag: &str,
    ) -> (BridgeClient, std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("zcode-rune-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-bridge.mjs");
        let log = dir.join("requests.log");
        std::fs::write(
            &script,
            r#"
import fs from "node:fs";
import { fileURLToPath } from "node:url";
const logPath = fileURLToPath(new URL("./requests.log", import.meta.url));
let buffer = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => {
  buffer += chunk;
  let index;
  while ((index = buffer.indexOf("\n")) >= 0) {
    const line = buffer.slice(0, index);
    buffer = buffer.slice(index + 1);
    if (!line.trim()) continue;
    fs.appendFileSync(logPath, line + "\n");
  }
});
"#,
        )
        .unwrap();
        let client = BridgeClient::spawn(BridgeConfig::demo().with_bridge_entry(&script))
            .expect("spawn fake bridge");
        (client, dir, log)
    }

    #[test]
    fn composer_draft_autocreate_then_send_and_failure_restore() {
        let dir =
            std::env::temp_dir().join(format!("zcode-rune-composer-flow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-bridge.mjs");
        let log = dir.join("requests.log");
        std::fs::write(
            &script,
            r#"
import fs from "node:fs";
import { fileURLToPath } from "node:url";
const logPath = fileURLToPath(new URL("./requests.log", import.meta.url));
let buffer = "";
let acks = 0;
const sendLine = (value) => process.stdout.write(JSON.stringify(value) + "\n");
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => {
  buffer += chunk;
  let index;
  while ((index = buffer.indexOf("\n")) >= 0) {
    const line = buffer.slice(0, index);
    buffer = buffer.slice(index + 1);
    if (!line.trim()) continue;
    fs.appendFileSync(logPath, line + "\n");
    const req = JSON.parse(line);
    const params = req.params || {};
    if (req.method === "sessions.create") {
      if (String(params.workspacePath || "").includes("fail")) {
        sendLine({ id: req.id, error: { code: "test.create_failed", message: "create boom" } });
      } else {
        sendLine({
          id: req.id,
          result: {
            sessionId: "s-new",
            projectId: params.projectId || "p1",
            workspacePath: params.workspacePath || "/work/ok",
            workspaceIdentity: "ws-1",
            additionalDirectories: [],
            ackStatus: "accepted"
          }
        });
      }
    } else if (req.method === "session.subscribe") {
      sendLine({
        id: req.id,
        result: {
          sessionId: params.sessionId,
          workspacePath: params.workspacePath,
          subscriptionId: "sub-1",
          mode: "foreground",
          logEpoch: "e1",
          topic: "conversation/" + params.sessionId
        }
      });
    } else if (req.method === "session.send") {
      if (String(params.text || "").includes("FAIL")) {
        sendLine({ id: req.id, error: { code: "test.send_failed", message: "send boom" } });
      } else {
        acks += 1;
        sendLine({
          id: req.id,
          result: { ack: { commandId: "cmd-" + acks, status: "accepted", revisionAtDecision: 1 } }
        });
      }
    }
  }
});
"#,
        )
        .unwrap();

        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.projects.push(ProjectSummary {
            id: "p1".into(),
            name: "Project".into(),
            primary_root: Some("/work/ok".into()),
            ..Default::default()
        });
        state.settings.mode = "build".into();
        state.settings.plan_enabled = true;
        state
            .models
            .set_active(ModelSelection::new("zai", "glm-4.7", Some("max".into())));
        let client = BridgeClient::spawn(BridgeConfig::demo().with_bridge_entry(&script))
            .expect("spawn fake bridge");
        state.attach_bridge(client);

        // Draft submit (no active session): create → subscribe → send.
        state.composer.replace_text("hello draft");
        let first_id = state
            .submit_composer()
            .expect("submit draft")
            .expect("sessions.create request id");
        assert!(first_id > 0);
        assert_eq!(state.composer.text, "");
        assert!(state.pending_send.is_some());

        poll_until(&mut state, std::time::Duration::from_secs(5), |s| {
            s.pending_send.is_none()
                && s.active_session_id.as_deref() == Some("s-new")
                && s.last_error.is_none()
        });
        assert_eq!(
            state
                .conversation("s-new")
                .unwrap()
                .subscription_id
                .as_deref(),
            Some("sub-1")
        );
        let requests = read_bridge_requests(&log);
        let create = requests
            .iter()
            .find(|req| req["method"] == "sessions.create")
            .expect("sessions.create request");
        assert_eq!(create["params"]["projectId"], "p1");
        assert_eq!(create["params"]["workspacePath"], "/work/ok");
        assert_eq!(create["params"]["modelSelection"]["providerId"], "zai");
        assert_eq!(create["params"]["modelSelection"]["modelId"], "glm-4.7");
        assert_eq!(
            create["params"]["modelSelection"]["options"]["reasoningLevel"],
            "max"
        );
        assert_eq!(create["params"]["mode"], "build");
        assert_eq!(create["params"]["planEnabled"], true);
        let send = requests
            .iter()
            .find(|req| req["method"] == "session.send")
            .expect("session.send request");
        assert_eq!(send["params"]["sessionId"], "s-new");
        assert_eq!(send["params"]["workspacePath"], "/work/ok");
        assert_eq!(send["params"]["workspaceIdentity"], "ws-1");
        assert_eq!(send["params"]["text"], "hello draft");
        assert_eq!(send["params"]["mode"], "build");
        assert_eq!(send["params"]["planEnabled"], true);
        assert_eq!(send["params"]["modelSelection"]["providerId"], "zai");
        assert_eq!(
            send["params"]["modelSelection"]["options"]["reasoningLevel"],
            "max"
        );

        // Attachment-only send on an active session trims empty text and forwards attachments.
        state.composer.replace_text("   ");
        state
            .composer_attachments
            .push(Attachment::new("/tmp/only.png", "only.png"));
        state
            .submit_composer()
            .expect("submit attachment-only")
            .expect("session.send request id");
        poll_until(&mut state, std::time::Duration::from_secs(5), |s| {
            s.pending_send.is_none()
                && s.last_ack
                    .as_ref()
                    .is_some_and(|ack| ack.command_id == "cmd-2")
        });
        assert!(state.composer_attachments.is_empty());
        let requests = read_bridge_requests(&log);
        let sends: Vec<&Value> = requests
            .iter()
            .filter(|req| req["method"] == "session.send")
            .collect();
        assert_eq!(sends.len(), 2);
        assert_eq!(sends[1]["params"]["text"], "");
        assert_eq!(
            sends[1]["params"]["attachments"][0]["path"],
            "/tmp/only.png"
        );

        // Active-session send failure restores the draft and attachments.
        state.composer.replace_text("FAIL active draft");
        state
            .composer_attachments
            .push(Attachment::new("/tmp/fail.png", "fail.png"));
        state
            .submit_composer()
            .expect("submit failing send")
            .expect("session.send request id");
        poll_until(&mut state, std::time::Duration::from_secs(5), |s| {
            s.pending_send.is_none()
                && s.last_error
                    .as_ref()
                    .is_some_and(|err| err.code == "test.send_failed")
        });
        assert_eq!(state.composer.text, "FAIL active draft");
        assert_eq!(state.composer_attachments.len(), 1);
        assert_eq!(state.composer_attachments[0].path, "/tmp/fail.png");
        assert_eq!(state.last_error.as_ref().unwrap().message, "send boom");

        // Draft create failure also restores the composer and reports the error.
        state.composer_attachments.clear();
        state.last_error = None;
        state.clear_active_session();
        state.projects.push(ProjectSummary {
            id: "p2".into(),
            name: "Failing project".into(),
            primary_root: Some("/work/fail-create".into()),
            ..Default::default()
        });
        state.active_project_id = Some("p2".into());
        state.composer.replace_text("draft create fails");
        state
            .composer_attachments
            .push(Attachment::new("/tmp/draft-fail.png", "draft-fail.png"));
        state.submit_composer().expect("submit failing create");
        poll_until(&mut state, std::time::Duration::from_secs(5), |s| {
            s.pending_send.is_none()
                && s.last_error
                    .as_ref()
                    .is_some_and(|err| err.code == "test.create_failed")
        });
        assert_eq!(state.composer.text, "draft create fails");
        assert_eq!(state.composer_attachments.len(), 1);
        assert_eq!(state.composer_attachments[0].path, "/tmp/draft-fail.png");
        assert!(
            state
                .last_error
                .as_ref()
                .unwrap()
                .message
                .contains("create boom")
        );

        // No project: open the add-project modal and keep the draft.
        state.composer_attachments.clear();
        state.composer.replace_text("no project");
        state.projects.clear();
        state.active_project_id = None;
        state.last_error = None;
        assert!(
            state
                .submit_composer()
                .expect("no project submit")
                .is_none()
        );
        assert!(state.add_project_open);
        assert_eq!(state.composer.text, "no project");
        assert_eq!(
            state.last_error.as_ref().unwrap().code,
            "composer.no_project"
        );

        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn optimistic_draft_promotes_in_place_without_settle() {
        let dir = std::env::temp_dir().join(format!(
            "zcode-rune-optimistic-draft-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-bridge.mjs");
        std::fs::write(&script, "process.stdin.resume();\n").unwrap();

        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.projects.push(ProjectSummary {
            id: "p1".into(),
            name: "Project".into(),
            primary_root: Some("/work/ok".into()),
            ..Default::default()
        });
        let client = BridgeClient::spawn(BridgeConfig::demo().with_bridge_entry(&script))
            .expect("spawn fake bridge");
        state.attach_bridge(client);

        state.composer.replace_text("hello optimistic");
        let request_id = state
            .submit_composer()
            .expect("submit draft")
            .expect("sessions.create request id");
        assert!(state.has_pending_draft_send());
        assert!(state.in_conversation_view());
        assert_eq!(state.draft_local_prompts().len(), 1);
        assert_eq!(state.draft_local_prompts()[0].text, "hello optimistic");
        assert_eq!(state.draft_local_prompts()[0].local_id, "lp-1");

        let create = IncomingLine::parse(
            &json!({
                "id": request_id,
                "result": {
                    "sessionId": "s-new",
                    "projectId": "p1",
                    "workspacePath": "/work/ok",
                    "workspaceIdentity": "ws-1",
                    "additionalDirectories": [],
                    "ackStatus": "accepted"
                }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(create, Some("sessions.create".into())));
        assert_eq!(state.active_session_id.as_deref(), Some("s-new"));
        assert!(!state.has_pending_draft_send());
        assert!(state.in_conversation_view());
        assert!(state.draft_local_prompts().is_empty());
        assert_eq!(state.local_prompts_for("s-new").len(), 1);
        assert!(!state.pending_settle);
        assert!(state.suppress_next_active_settle);
        assert_eq!(state.draft_promoted_session.as_deref(), Some("s-new"));
        assert!(!state.stream_delta_pending);

        let snapshot: ConversationSnapshot = serde_json::from_value(json!({
            "protocolVersion": 1,
            "sessionId": "s-new",
            "logEpoch": "epoch-new",
            "seq": 1,
            "revision": 1,
            "control": {
                "phase": "running",
                "sessionEnded": false,
                "canStop": true,
                "stopState": "stoppable",
                "stopTargetKind": "assistant",
                "activeWorks": [],
                "lastError": null,
                "apiRetry": null
            },
            "rows": {
                "window": [{
                    "rowId": 1,
                    "turnId": "turn-new",
                    "createdAt": 1,
                    "createdAtSeq": 1,
                    "kind": "userInput",
                    "text": "hello optimistic"
                }],
                "totalCount": 1,
                "firstRowId": 1
            }
        }))
        .expect("snapshot fixture");
        let event = SessionSnapshotEvent {
            session_id: "s-new".into(),
            workspace_path: "/work/ok".into(),
            workspace_identity: None,
            subscription_id: "sub-new".into(),
            topic: "conversation/s-new".into(),
            log_epoch: "epoch-new".into(),
            from_seq: 0,
            to_seq: 1,
            sent_at: 1,
            snapshot,
        };
        assert!(state.apply_snapshot_event(&event));
        assert!(!state.pending_settle);
        assert_eq!(state.matched_local_id_for_row("s-new", 1), Some("lp-1"));
        assert!(state.local_prompts_for("s-new").is_empty());

        // 过渡窗口内的首次状态事件（!had_status）与二次快照同样不能触发 settle 截断动画。
        let status: SessionStatusEvent = serde_json::from_value(json!({
            "sessionId": "s-new",
            "workspacePath": "/work/ok",
            "subscriptionId": "sub-new",
            "revision": 2,
            "phase": "running",
            "sessionEnded": false,
            "canStop": true,
            "stopState": "stoppable"
        }))
        .expect("status fixture");
        assert!(state.apply_status_event(&status));
        assert!(!state.pending_settle);
        assert!(state.apply_snapshot_event(&event));
        assert!(!state.pending_settle);

        // 过渡窗口结束后且发送完成，后续快照恢复正常 settle。
        state.pending_send = None;
        state.draft_transition_until_ms = 0;
        assert!(state.apply_snapshot_event(&event));
        assert!(state.draft_promoted_session.is_none());
        assert!(state.pending_settle);

        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn draft_create_failure_restores_draft_instant_and_clears_optimistic_state() {
        let dir = std::env::temp_dir().join(format!(
            "zcode-rune-draft-create-failure-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-bridge.mjs");
        std::fs::write(&script, "process.stdin.resume();\n").unwrap();

        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.projects.push(ProjectSummary {
            id: "p1".into(),
            name: "Project".into(),
            primary_root: Some("/work/ok".into()),
            ..Default::default()
        });
        let client = BridgeClient::spawn(BridgeConfig::demo().with_bridge_entry(&script))
            .expect("spawn fake bridge");
        state.attach_bridge(client);

        state.composer.replace_text("hello failed");
        state
            .composer_attachments
            .push(Attachment::new("/tmp/fail.png", "fail.png"));
        let request_id = state
            .submit_composer()
            .expect("submit draft")
            .expect("sessions.create request id");
        assert!(state.has_pending_draft_send());
        assert_eq!(state.draft_local_prompts().len(), 1);

        let error = IncomingLine::parse(
            &json!({
                "id": request_id,
                "error": { "code": "test.create_failed", "message": "create boom" }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(error, Some("sessions.create".into())));
        assert!(state.pending_send.is_none());
        assert!(!state.has_pending_draft_send());
        assert!(!state.in_conversation_view());
        assert!(state.draft_local_prompts().is_empty());
        assert!(state.local_prompts.is_empty());
        assert_eq!(state.composer.text, "hello failed");
        assert_eq!(state.composer_attachments.len(), 1);
        assert_eq!(state.composer_attachments[0].path, "/tmp/fail.png");
        assert!(state.pending_instant);
        assert!(!state.suppress_next_active_settle);
        assert!(state.draft_promoted_session.is_none());
        assert_eq!(
            state.last_error.as_ref().map(|err| err.code.as_str()),
            Some("test.create_failed")
        );

        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn after_sessions_loaded_skips_duplicate_subscribe_while_creating_subscription() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        let (client, dir, _log) = spawn_request_logging_bridge("subscribe-race");
        state.attach_bridge(client);
        let sid = "s-race".to_string();
        state.upsert_session(SessionSummary {
            session_id: sid.clone(),
            workspace_path: "/work/ok".into(),
            title: "Race".into(),
            ..Default::default()
        });
        state.select_session(&sid);
        let before = state.connection.requests_sent;
        state.pending_send = Some(PendingSend {
            raw_text: "hi".into(),
            text: "hi".into(),
            attachments: Vec::new(),
            model_selection: None,
            mode: None,
            plan_enabled: None,
            project_id: None,
            session_id: Some(sid.clone()),
            workspace_path: "/work/ok".into(),
            workspace_identity: None,
            local_id: "lp-race".into(),
            stage: PendingSendStage::Subscribing,
            request_id: None,
        });
        state.after_sessions_loaded();
        assert_eq!(
            state.connection.requests_sent, before,
            "no duplicate session.subscribe while pending send is already subscribing"
        );

        state.pending_send.as_mut().unwrap().stage = PendingSendStage::Sending;
        state.after_sessions_loaded();
        assert_eq!(state.connection.requests_sent, before + 1);

        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn models_list_redacts_api_keys_before_storing_state() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        let line = json!({
            "id": 9,
            "result": {
                "revision": 1,
                "providers": [{
                    "providerId": "p1",
                    "providerName": "Provider 1",
                    "config": {
                        "access": { "apiKey": "sk-secret-123", "hasApiKey": true },
                        "models": []
                    },
                    "models": [{
                        "modelId": "m1",
                        "config": { "apiKey": "sk-model-secret-456" },
                        "reasoningLevels": ["high"]
                    }]
                }],
                "preferredSelection": { "providerId": "p1", "modelId": "m1" }
            }
        })
        .to_string();
        let parsed = IncomingLine::parse(&line).expect("models.list line");
        assert!(state.ingest_parsed(parsed, Some("models.list".into())));
        let last_result = state.last_result.as_ref().expect("last_result stored");
        assert_eq!(
            last_result["providers"][0]["config"]["access"]["apiKey"],
            "[redacted]"
        );
        assert_eq!(
            last_result["providers"][0]["models"][0]["config"]["apiKey"],
            "[redacted]"
        );
        let stored = serde_json::to_string(&state.models.providers).unwrap();
        assert!(!stored.contains("sk-secret-123"));
        assert!(!stored.contains("sk-model-secret-456"));
        assert!(
            !serde_json::to_string(last_result)
                .unwrap()
                .contains("sk-secret-123")
        );
        assert_eq!(
            state.models.providers[0].config["access"]["apiKey"],
            "[redacted]"
        );
        assert_eq!(
            state.models.providers[0].models[0].config["apiKey"],
            "[redacted]"
        );
        assert_eq!(
            state.models.providers[0].config["access"]["hasApiKey"],
            true
        );
    }

    #[test]
    fn deep_link_only_routes_oauth_callbacks_and_share_import() {
        assert_eq!(
            parse_deep_link_route("zcode://oauth/callback?code=a&state=b"),
            DeepLinkRoute::AuthCallback
        );
        assert_eq!(
            parse_deep_link_route("zcode-rune://auth/callback?code=a"),
            DeepLinkRoute::AuthCallback
        );
        assert_eq!(
            parse_deep_link_route("zcode://share/import?code=demo"),
            DeepLinkRoute::ShareImport
        );
        assert_eq!(
            parse_deep_link_route("zcode://settings?code=fake&state=fake"),
            DeepLinkRoute::Ignore
        );
        assert_eq!(
            parse_deep_link_route("https://example.com/auth/callback"),
            DeepLinkRoute::Ignore
        );

        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        assert!(
            state
                .handle_deep_link("zcode://share/import?code=share_demo")
                .expect("share deep link")
                .is_none()
        );
        assert!(state.m3.share_import_open);
        assert_eq!(state.m3.share_import_url.text, "share_demo");
        assert!(
            state
                .handle_deep_link("zcode://settings?code=fake&state=fake")
                .expect("non-auth deep link")
                .is_none()
        );
        assert_eq!(state.m3.share_import_url.text, "share_demo");
        assert!(
            state
                .handle_deep_link("zcode-rune://share/import?code=share%2Ddemo")
                .expect("rune share deep link")
                .is_none()
        );
        assert_eq!(state.m3.share_import_url.text, "share-demo");
    }

    #[test]
    fn cycle_session_mode_cycles_build_guarded_yolo_and_keeps_plan() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.settings.mode = "build".into();
        state.settings.plan_enabled = true;
        state.cycle_session_mode();
        assert_eq!(state.settings.mode, "guarded");
        assert!(state.settings.plan_enabled);

        state.cycle_session_mode();
        assert_eq!(state.settings.mode, "guarded");
        assert!(state.yolo_confirm_open);
        assert!(state.settings.plan_enabled);

        state.confirm_yolo_mode();
        assert_eq!(state.settings.mode, "yolo");
        assert!(!state.yolo_confirm_open);

        state.cycle_session_mode();
        assert_eq!(state.settings.mode, "build");
        assert!(state.settings.plan_enabled);

        state.request_set_permission_mode("yolo");
        assert!(state.yolo_confirm_open);
        assert_eq!(state.settings.mode, "build");
        state.request_set_permission_mode("guarded");
        assert_eq!(state.settings.mode, "guarded");
        assert!(!state.yolo_confirm_open);
    }

    #[test]
    fn deep_link_redacts_query_and_dedupes_by_raw_url() {
        let dir =
            std::env::temp_dir().join(format!("zcode-rune-deeplink-flow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-bridge.mjs");
        let log = dir.join("requests.log");
        std::fs::write(
            &script,
            r#"
import fs from "node:fs";
import { fileURLToPath } from "node:url";
const logPath = fileURLToPath(new URL("./requests.log", import.meta.url));
let buffer = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => {
  buffer += chunk;
  let index;
  while ((index = buffer.indexOf("\n")) >= 0) {
    const line = buffer.slice(0, index);
    buffer = buffer.slice(index + 1);
    if (!line.trim()) continue;
    fs.appendFileSync(logPath, line + "\n");
  }
});
"#,
        )
        .unwrap();

        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        let client = BridgeClient::spawn(BridgeConfig::demo().with_bridge_entry(&script))
            .expect("spawn fake bridge");
        state.attach_bridge(client);

        let raw_first = "zcode-rune://auth/callback?code=super-secret-code&state=secret-state";
        let first_id = state
            .handle_deep_link(raw_first)
            .expect("first deep link")
            .expect("first auth.handleCallback request");
        assert!(first_id > 0);
        assert_eq!(
            state.deep_link_last.as_deref(),
            Some("zcode-rune://auth/callback?[redacted]")
        );
        assert!(!state.deep_link_last.as_deref().unwrap().contains("secret"));
        assert_eq!(state.last_raw_deep_link.as_deref(), Some(raw_first));

        // Identical raw URL is deduped even though only the redacted form renders.
        assert!(
            state
                .handle_deep_link(raw_first)
                .expect("duplicate deep link")
                .is_none()
        );

        // Different token/state produces the same display value but is a new callback.
        let raw_second = "zcode-rune://auth/callback?code=another-secret&state=other-state";
        let second_id = state
            .handle_deep_link(raw_second)
            .expect("second deep link")
            .expect("second auth.handleCallback request");
        assert!(second_id > first_id);
        assert_eq!(
            state.deep_link_last.as_deref(),
            Some("zcode-rune://auth/callback?[redacted]")
        );
        assert_eq!(state.last_raw_deep_link.as_deref(), Some(raw_second));

        // Non-auth deep links are still remembered redacted and never forwarded.
        let raw_third = "zcode-rune://settings?token=hidden";
        assert!(
            state
                .handle_deep_link(raw_third)
                .expect("non-auth deep link")
                .is_none()
        );
        assert_eq!(
            state.deep_link_last.as_deref(),
            Some("zcode-rune://settings?[redacted]")
        );
        assert_eq!(state.last_raw_deep_link.as_deref(), Some(raw_third));

        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 2
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["method"], "auth.handleCallback");
        assert_eq!(requests[0]["params"]["url"], raw_first);
        assert_eq!(requests[1]["method"], "auth.handleCallback");
        assert_eq!(requests[1]["params"]["url"], raw_second);

        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sessions_changed_task_created_null_preserves_active_session_until_deleted() {
        let mut state = AppState::default();
        let sid = "sess_new_live".to_string();
        state.upsert_session(SessionSummary {
            session_id: sid.clone(),
            workspace_path: "/tmp/ws".into(),
            title: "New".into(),
            ..Default::default()
        });
        state.select_session(&sid);
        state.conversations.entry(sid.clone()).or_default();

        // Live bridge emits task_created with session: null right after sessions.create.
        state.apply_sessions_changed(SessionsChangedEvent {
            workspace_path: "/tmp/ws".into(),
            workspace_identity: None,
            session_id: Some(sid.clone()),
            reason: "task_created".into(),
            session: None,
            at: 1,
        });
        assert_eq!(state.active_session_id.as_deref(), Some(sid.as_str()));
        assert!(state.session_by_id(&sid).is_some());

        // Stale sessions.list without the newly subscribed session must not clear active selection.
        state.set_sessions(vec![]);
        assert_eq!(state.active_session_id.as_deref(), Some(sid.as_str()));
        assert!(state.session_by_id(&sid).is_some());

        // Explicit deletion removes both summary and active selection.
        state.apply_sessions_changed(SessionsChangedEvent {
            workspace_path: "/tmp/ws".into(),
            workspace_identity: None,
            session_id: Some(sid.clone()),
            reason: "task_deleted".into(),
            session: None,
            at: 2,
        });
        assert_eq!(state.active_session_id, None);
        assert!(state.session_by_id(&sid).is_none());
    }

    #[test]
    fn local_prompt_echo_lifecycle_reconciles_and_restores() {
        let dir = std::env::temp_dir().join(format!("zcode-rune-echo-flow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-bridge.mjs");
        std::fs::write(&script, "process.stdin.resume();\n").unwrap();

        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        let sid = "s-echo".to_string();
        state.upsert_session(SessionSummary {
            session_id: sid.clone(),
            workspace_path: "/work/echo".into(),
            title: "Echo".into(),
            ..Default::default()
        });
        state.select_session(&sid);
        state.settings.mode = "build".into();
        let client = BridgeClient::spawn(BridgeConfig::demo().with_bridge_entry(&script))
            .expect("spawn fake bridge");
        state.attach_bridge(client);

        state.composer.replace_text("hello echo");
        state
            .composer_attachments
            .push(Attachment::new("/tmp/echo.png", "echo.png"));
        let local_id = state
            .submit_composer_returning_local_id()
            .expect("optimistic local id");
        assert_eq!(local_id, "lp-1");
        assert_eq!(state.pending_send.as_ref().unwrap().local_id, local_id);
        let echoes = state.local_prompts_for(&sid);
        assert_eq!(echoes.len(), 1);
        assert_eq!(echoes[0].text, "hello echo");
        assert_eq!(echoes[0].attachment_names, vec!["echo.png".to_string()]);
        assert_eq!(echoes[0].known_max_row_id, 0);
        assert!(state.timeline_at_bottom);
        assert!(!state.timeline_far_from_bottom);
        assert_eq!(
            state.session_by_id(&sid).unwrap().phase.as_deref(),
            Some("prewarming")
        );
        assert_eq!(
            state.session_by_id(&sid).unwrap().status.as_deref(),
            Some("running")
        );

        // session.send ack clears pending_send but keeps the optimistic echo.
        let request_id = state.pending_send.as_ref().unwrap().request_id.unwrap();
        let ack = IncomingLine::parse(
            &json!({
                "id": request_id,
                "result": { "ack": { "commandId": "cmd-1", "status": "accepted", "revisionAtDecision": 1 } }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(ack, Some("session.send".into())));
        assert!(state.pending_send.is_none());
        assert_eq!(state.local_prompts_for(&sid).len(), 1);

        // The matching persisted userInput row reconciles the echo into the handoff map.
        let snapshot: ConversationSnapshot = serde_json::from_value(json!({
            "protocolVersion": 1,
            "sessionId": sid.clone(),
            "logEpoch": "epoch-echo",
            "seq": 1,
            "revision": 1,
            "control": {
                "phase": "running",
                "sessionEnded": false,
                "canStop": true,
                "stopState": "stoppable",
                "stopTargetKind": "assistant",
                "activeWorks": [],
                "lastError": null,
                "apiRetry": null
            },
            "rows": {
                "window": [{
                    "rowId": 7,
                    "turnId": "turn-echo",
                    "createdAt": 1,
                    "createdAtSeq": 1,
                    "kind": "userInput",
                    "text": "hello echo"
                }],
                "totalCount": 1,
                "firstRowId": 7
            }
        }))
        .expect("snapshot fixture");
        let event = SessionSnapshotEvent {
            session_id: sid.clone(),
            workspace_path: "/work/echo".into(),
            workspace_identity: None,
            subscription_id: "sub-echo".into(),
            topic: format!("conversation/{sid}"),
            log_epoch: "epoch-echo".into(),
            from_seq: 0,
            to_seq: 1,
            sent_at: 1,
            snapshot,
        };
        assert!(state.apply_snapshot_event(&event));
        assert!(state.local_prompts_for(&sid).is_empty());
        assert_eq!(state.matched_local_id_for_row(&sid, 7), Some("lp-1"));

        // A failed/in-flight prompt restore drops its echo and restores the draft.
        state.composer.replace_text("second echo");
        let second_id = state
            .submit_composer_returning_local_id()
            .expect("second optimistic local id");
        assert_eq!(second_id, "lp-2");
        assert_eq!(state.local_prompts_for(&sid)[0].known_max_row_id, 7);
        assert!(state.restore_pending_send());
        assert!(state.local_prompts_for(&sid).is_empty());
        assert_eq!(state.composer.text, "second echo");

        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn thinking_closing_retains_until_deadline_and_reopen_clears() {
        let mut state = AppState::default();
        state.last_poll_now = 10.0;
        assert!(state.toggle_thinking("s", 3));
        assert!(!state.is_thinking_closing("s", 3));
        assert!(!state.toggle_thinking("s", 3));
        assert!(state.is_thinking_closing("s", 3));
        assert!(state.is_thinking_mounted("s", 3));

        let mut tx = rune::Tx::default();
        assert!(!state.advance_disclosure_closings(10.2, &mut tx));
        assert!(state.is_thinking_closing("s", 3));
        assert!(state.advance_disclosure_closings(10.5, &mut tx));
        assert!(!state.is_thinking_closing("s", 3));
        assert!(!state.is_thinking_mounted("s", 3));

        assert!(state.toggle_thinking("s", 3));
        assert!(!state.toggle_thinking("s", 3));
        assert!(state.is_thinking_closing("s", 3));
        assert!(state.toggle_thinking("s", 3));
        assert!(!state.is_thinking_closing("s", 3));
        assert!(state.is_thinking_expanded("s", 3));
        assert!(state.is_thinking_mounted("s", 3));
    }

    #[test]
    fn phase_to_status_draft_none_and_session_sync_preserves_live_phase() {
        assert_eq!(phase_to_status("draft"), None);
        assert_eq!(phase_to_status("running"), Some("running"));

        let mut state = AppState::default();
        let sid = "s-live-sync";
        let mut snapshot = ConversationSnapshot::default();
        snapshot.session_id = sid.into();
        snapshot.control.phase = "running".into();
        let mut conv = ConversationState::default();
        conv.snapshot = Some(snapshot);
        state.conversations.insert(sid.into(), conv);

        state.upsert_session(SessionSummary {
            session_id: sid.into(),
            workspace_path: "/work/sync".into(),
            title: "Live".into(),
            ..Default::default()
        });
        assert_eq!(
            state.session_by_id(sid).unwrap().phase.as_deref(),
            Some("running")
        );
        assert_eq!(
            state.session_by_id(sid).unwrap().status.as_deref(),
            Some("running")
        );

        state.upsert_session(SessionSummary {
            session_id: sid.into(),
            workspace_path: "/work/sync".into(),
            title: "Stale".into(),
            phase: None,
            status: None,
            ..Default::default()
        });
        assert_eq!(
            state.session_by_id(sid).unwrap().phase.as_deref(),
            Some("running")
        );
        assert_eq!(
            state.session_by_id(sid).unwrap().status.as_deref(),
            Some("running")
        );

        state.set_sessions(vec![SessionSummary {
            session_id: sid.into(),
            workspace_path: "/work/sync".into(),
            title: "Stale list".into(),
            phase: None,
            status: None,
            ..Default::default()
        }]);
        assert_eq!(
            state.session_by_id(sid).unwrap().phase.as_deref(),
            Some("running")
        );
        assert_eq!(
            state.session_by_id(sid).unwrap().status.as_deref(),
            Some("running")
        );
    }

    #[test]
    fn popovers_and_copied_marker_lifecycle() {
        let mut state = AppState::default();
        assert!(!state.composer_focused);
        assert_eq!(state.palette_active_index, 0);

        state.models.picker_open = true;
        state.models.reasoning_open = true;
        state.diff_branch_menu_open = true;
        state.header_workspace_open = true;
        state.close_all_popovers_except("reasoning");
        assert!(!state.models.picker_open);
        assert!(state.models.reasoning_open);
        assert!(!state.diff_branch_menu_open);
        assert!(!state.header_workspace_open);
        state.header_workspace_open = true;
        assert!(state.close_all_popovers());
        assert!(!state.close_all_popovers());

        state.diff_branch_menu_open = true;
        state.header_workspace_open = true;
        state.select_session("s1");
        assert!(!state.diff_branch_menu_open);
        assert!(!state.header_workspace_open);
        state.diff_branch_menu_open = true;
        state.header_workspace_open = true;
        state.clear_active_session();
        assert!(!state.diff_branch_menu_open);
        assert!(!state.header_workspace_open);

        let _ = state.open_side_pane();
        state.diff_branch_menu_open = true;
        state.header_workspace_open = true;
        state.close_side_pane();
        assert!(!state.diff_branch_menu_open);
        assert!(!state.header_workspace_open);
        state.diff_branch_menu_open = true;
        state.header_workspace_open = true;
        state.close_overlays();
        assert!(!state.diff_branch_menu_open);
        assert!(!state.header_workspace_open);

        state.last_poll_now = 0.0;
        state.mark_copied("code");
        assert!(state.is_copied("code"));
        assert!(!state.is_copied("other"));
        let mut tx = rune::Tx::default();
        assert!(!state.advance_disclosure_closings(4.0, &mut tx));
        assert!(state.is_copied("code"));
        assert!(!state.advance_disclosure_closings(5.9, &mut tx));
        assert!(state.is_copied("code"));
        assert!(state.advance_disclosure_closings(6.0, &mut tx));
        assert!(!state.is_copied("code"));
    }

    #[test]
    fn prompt_history_recalls_and_restores_draft() {
        let mut state = AppState::default();
        state.record_prompt_history(" first ");
        state.record_prompt_history("first");
        state.record_prompt_history("second");
        assert_eq!(state.prompt_history.len(), 2);

        state.composer.replace_text("draft text");
        assert!(!state.step_prompt_history(true));
        state.composer.replace_text("");
        assert!(state.step_prompt_history(true));
        assert_eq!(state.composer.text, "second");
        assert_eq!(state.composer.anchor, state.composer.text.len());
        assert_eq!(state.composer.focus, state.composer.text.len());
        assert!(state.step_prompt_history(true));
        assert_eq!(state.composer.text, "first");
        assert!(state.step_prompt_history(true));
        assert_eq!(state.composer.text, "first");
        assert!(state.step_prompt_history(false));
        assert_eq!(state.composer.text, "second");
        assert!(state.step_prompt_history(false));
        assert_eq!(state.composer.text, "");
        assert!(state.prompt_history_idx.is_none());
        assert!(!state.step_prompt_history(false));

        state.composer.replace_text("");
        assert!(state.step_prompt_history(true));
        assert_eq!(state.composer.text, "second");
        state.reset_prompt_history_nav();
        assert!(state.prompt_history_idx.is_none());
        assert!(!state.step_prompt_history(true));

        state.composer.replace_text("");
        assert!(state.step_prompt_history(true));
        assert!(state.step_prompt_history(false));
        assert_eq!(state.composer.text, "");

        for i in 0..55 {
            state.record_prompt_history(&format!("p{i}"));
        }
        assert_eq!(state.prompt_history.len(), 50);
        assert_eq!(state.prompt_history.back().map(String::as_str), Some("p54"));
    }

    #[test]
    fn thinking_opening_and_auto_collapse_respect_user_toggle() {
        let mut state = AppState::default();
        state.select_session("s1");
        let mut snapshot = ConversationSnapshot::default();
        snapshot.session_id = "s1".into();
        snapshot.control.phase = "running".into();
        snapshot.rows.window.push(ConversationRow {
            row_id: 3,
            kind: "reasoning".into(),
            state: Some("streaming".into()),
            text: Some("think".into()),
            ..Default::default()
        });
        snapshot.rows.window.push(ConversationRow {
            row_id: 4,
            kind: "reasoning".into(),
            state: Some("streaming".into()),
            text: Some("user".into()),
            ..Default::default()
        });
        let mut conv = ConversationState::default();
        conv.session_id = "s1".into();
        conv.snapshot = Some(snapshot);
        state.conversations.insert("s1".into(), conv);

        state.last_poll_now = 10.0;
        state.set_thinking_expanded("s1", 3, true);
        assert!(state.is_thinking_opening("s1", 3));
        assert!(!state.is_thinking_settled_open("s1", 3));
        let mut tx = rune::Tx::default();
        assert!(state.advance_disclosure_closings(10.25, &mut tx));
        assert!(!state.is_thinking_opening("s1", 3));
        assert!(state.is_thinking_settled_open("s1", 3));

        assert!(state.toggle_thinking("s1", 4));
        assert!(state.thinking_user_toggled.contains(&("s1".to_string(), 4)));

        let delta = |row_id: i64, state_value: &str| SessionDeltaEvent {
            session_id: "s1".into(),
            workspace_path: "/w".into(),
            workspace_identity: None,
            subscription_id: "sub-1".into(),
            topic: "conversation/s1".into(),
            from_seq: 0,
            to_seq: 1,
            sent_at: 1,
            deltas: vec![ConversationDelta {
                op: "row.upserted".into(),
                row: Some(ConversationRow {
                    row_id,
                    kind: "reasoning".into(),
                    state: Some(state_value.into()),
                    ..Default::default()
                }),
                ..Default::default()
            }],
        };
        assert!(state.apply_delta_event(&delta(3, "streaming")));
        assert!(state.is_thinking_expanded("s1", 3));
        assert!(state.apply_delta_event(&delta(3, "complete")));
        assert!(!state.is_thinking_expanded("s1", 3));
        assert!(state.is_thinking_closing("s1", 3));
        assert!(state.apply_delta_event(&delta(4, "complete")));
        assert!(state.is_thinking_expanded("s1", 4));
        assert!(!state.is_thinking_closing("s1", 4));
    }

    #[test]
    fn snapshot_status_permission_batch_stays_settled_not_animated() {
        let mut state = AppState::default();
        let sid = "s-batch";
        state.upsert_session(SessionSummary {
            session_id: sid.into(),
            workspace_path: "/w".into(),
            title: "Batch".into(),
            ..Default::default()
        });
        state.set_client_error("old", "old error");
        assert!(state.last_error.is_some());
        let _ = state
            .select_session_and_subscribe(sid)
            .expect("select session");
        assert_eq!(state.active_session_id.as_deref(), Some(sid));
        assert!(state.pending_settle);
        assert!(!state.stream_delta_pending);

        let snapshot: ConversationSnapshot = serde_json::from_value(json!({
            "protocolVersion": 1,
            "sessionId": sid,
            "logEpoch": "epoch-batch",
            "seq": 1,
            "revision": 1,
            "control": {
                "phase": "running",
                "sessionEnded": false,
                "canStop": true,
                "stopState": "stoppable",
                "stopTargetKind": "assistant",
                "activeWorks": [],
                "lastError": null,
                "apiRetry": null
            },
            "rows": {
                "window": [{
                    "rowId": 1,
                    "turnId": "turn-1",
                    "createdAt": 1,
                    "createdAtSeq": 1,
                    "kind": "assistantText",
                    "text": "",
                    "state": "streaming"
                }],
                "totalCount": 1,
                "firstRowId": 1
            }
        }))
        .expect("snapshot fixture");
        let snapshot_event = SessionSnapshotEvent {
            session_id: sid.into(),
            workspace_path: "/w".into(),
            workspace_identity: None,
            subscription_id: "sub-1".into(),
            topic: format!("conversation/{sid}"),
            log_epoch: "epoch-batch".into(),
            from_seq: 0,
            to_seq: 1,
            sent_at: 1,
            snapshot,
        };
        assert!(state.apply_snapshot_event(&snapshot_event));
        assert!(state.pending_settle);
        assert!(!state.stream_delta_pending);

        let status: SessionStatusEvent = serde_json::from_value(json!({
            "sessionId": sid,
            "workspacePath": "/w",
            "subscriptionId": "sub-1",
            "revision": 1,
            "phase": "running",
            "sessionEnded": false,
            "canStop": true,
            "stopState": "stoppable",
            "stopTargetKind": "assistant",
            "activeWorkCount": 1,
            "hasBackgroundWork": false,
            "title": "Batch",
            "titleSource": "generated",
            "provider": "zai",
            "model": "glm-4.7",
            "thought": "high",
            "mode": "build",
            "lastError": null,
            "pendingInteraction": null
        }))
        .expect("status fixture");
        assert!(state.apply_status_event(&status));
        assert!(state.pending_settle);
        assert!(!state.stream_delta_pending);

        let permission: SessionPermissionEvent = serde_json::from_value(json!({
            "sessionId": sid,
            "workspacePath": "/w",
            "subscriptionId": "sub-1",
            "action": "request",
            "interactionId": "int-1",
            "kind": "permission",
            "interaction": {
                "interactionId": "int-1",
                "kind": "permission",
                "createdAt": 1,
                "payload": {
                    "kind": "permission",
                    "toolCallId": "c1",
                    "toolName": "bash",
                    "summary": "Run tests?",
                    "detail": {},
                    "options": [{"optionId": "allow", "label": "Allow", "kind": "allowOnce"}]
                }
            }
        }))
        .expect("permission fixture");
        assert!(state.apply_permission_event(&permission));
        assert!(state.pending_settle);
        assert!(!state.stream_delta_pending);

        state.pending_settle = false;
        let row_delta = SessionDeltaEvent {
            session_id: sid.into(),
            workspace_path: "/w".into(),
            workspace_identity: None,
            subscription_id: "sub-1".into(),
            topic: format!("conversation/{sid}"),
            from_seq: 1,
            to_seq: 2,
            sent_at: 2,
            deltas: vec![ConversationDelta {
                op: "row.delta".into(),
                row_id: Some(1),
                path: Some("text".into()),
                append: Some("Hello".into()),
                ..Default::default()
            }],
        };
        assert!(state.apply_delta_event(&row_delta));
        assert!(state.stream_delta_pending);

        state.stream_delta_pending = false;
        let state_updated = SessionDeltaEvent {
            session_id: sid.into(),
            workspace_path: "/w".into(),
            workspace_identity: None,
            subscription_id: "sub-1".into(),
            topic: format!("conversation/{sid}"),
            from_seq: 2,
            to_seq: 3,
            sent_at: 3,
            deltas: vec![ConversationDelta {
                op: "state.updated".into(),
                patch: Some(serde_json::from_value(json!({"revision": 3})).expect("state patch")),
                revision: Some(3),
                ..Default::default()
            }],
        };
        assert!(state.apply_delta_event(&state_updated));
        assert!(!state.stream_delta_pending);
    }

    #[test]
    fn zcode_settings_apply_maps_shared_fields_preserves_foreign_locale_and_clamps_window() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.apply_official_settings(&json!({
            "locale": "ja-JP",
            "localePreference": "ja-JP",
            "messageStreamShowReasoning": false,
            "zcodeInteractionBehavior": "guide",
            "desktopWindowSize": { "width": 100, "height": 200, "maximized": true }
        }));
        assert_eq!(state.locale, Locale::EnUs);
        assert_eq!(state.official_locale.as_deref(), Some("ja-JP"));
        assert!(!state.locale_explicit_override);
        assert!(!state.settings.show_thinking);
        assert_eq!(state.settings.followup_mode, "guide");
        assert_eq!(state.settings.window_width, 480.0);
        assert_eq!(state.settings.window_height, 640.0);
        assert!(state.settings.window_maximized);
        assert!(state.pending_settle);

        // An explicit Rune locale toggle marks an override locally...
        state.set_locale(Locale::ZhCn);
        assert_eq!(state.locale, Locale::ZhCn);
        assert!(state.locale_explicit_override);

        // ...but a subsequent official non-bilingual locale clears the override and
        // keeps Rune's local display locale without clobbering it.
        state.apply_official_settings(&json!({
            "locale": "ja-JP",
            "localePreference": "ja-JP",
            "messageStreamShowReasoning": false,
            "zcodeInteractionBehavior": "guide"
        }));
        assert_eq!(state.locale, Locale::ZhCn);
        assert_eq!(state.official_locale.as_deref(), Some("ja-JP"));
        assert!(!state.locale_explicit_override);

        // Official bilingual locale becomes authoritative again.
        state.apply_official_settings(&json!({
            "locale": "en-US",
            "localePreference": "en-US",
            "messageStreamShowReasoning": true,
            "zcodeInteractionBehavior": "queue",
            "desktopWindowSize": { "width": 1400, "height": 900, "maximized": false }
        }));
        assert_eq!(state.locale, Locale::EnUs);
        assert_eq!(state.official_locale.as_deref(), Some("en-US"));
        assert!(state.settings.show_thinking);
        assert_eq!(state.settings.followup_mode, "queue");
        assert_eq!(state.settings.window_width, 1400.0);
        assert_eq!(state.settings.window_height, 900.0);
        assert!(!state.settings.window_maximized);
    }

    #[test]
    fn mention_scan_dismiss_and_accept_work_without_regex() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.upsert_session(SessionSummary {
            session_id: "s1".into(),
            workspace_path: "/w".into(),
            title: "Mentions".into(),
            ..Default::default()
        });
        state.select_session("s1");
        state.mention_files.push(WorkspaceFileEntry {
            name: "main.rs".into(),
            path: "/w/src/main.rs".into(),
            relative_path: "src/main.rs".into(),
            kind: "file".into(),
        });
        state.mention_commands.push(SlashCommandEntry {
            name: "help".into(),
            description: Some("Show help".into()),
            ..Default::default()
        });
        state.mention_skills.push(SkillEntry {
            id: "skill-1".into(),
            name: "review".into(),
            description: Some("Review code".into()),
            path: Some("/skills/review/SKILL.md".into()),
            ..Default::default()
        });

        state.composer.replace_text("look @ma");
        state.composer.set_caret(state.composer.text.len());
        state.update_mention_from_composer();
        assert!(state.mention_open);
        assert_eq!(state.mention_trigger, '@');
        assert_eq!(state.mention_query, "ma");
        assert!(matches!(
            state.mention_candidates().first(),
            Some(MentionCandidate::File(_))
        ));
        assert!(state.accept_mention_selection());
        assert_eq!(state.composer.text, "look [main.rs](./src/main.rs) ");
        assert!(!state.mention_open);

        // Escape records the dismissed trigger:query signature until the token changes.
        state.composer.replace_text("@ma");
        state.composer.set_caret(state.composer.text.len());
        state.update_mention_from_composer();
        assert!(state.mention_open);
        state.dismiss_mention();
        assert!(!state.mention_open);
        state.update_mention_from_composer();
        assert!(!state.mention_open);
        state.composer.replace_text("@mai");
        state.composer.set_caret(state.composer.text.len());
        state.update_mention_from_composer();
        assert!(state.mention_open);

        // Non-whitespace before @ or whitespace inside the query does not trigger.
        state.composer.replace_text("mail@host");
        state.composer.set_caret(state.composer.text.len());
        state.update_mention_from_composer();
        assert!(!state.mention_open);
        state.composer.replace_text("@ma in");
        state.composer.set_caret(state.composer.text.len());
        state.update_mention_from_composer();
        assert!(!state.mention_open);

        // Slash lists commands then skills and replaces the token with canonical text.
        state.composer.replace_text("/re");
        state.composer.set_caret(state.composer.text.len());
        state.update_mention_from_composer();
        assert!(state.mention_open);
        assert_eq!(state.mention_trigger, '/');
        let candidates = state.mention_candidates();
        assert_eq!(candidates.len(), 1);
        assert!(matches!(candidates[0], MentionCandidate::Skill(_)));
        assert!(state.accept_mention_selection());
        assert_eq!(state.composer.text, "[$review](/skills/review/SKILL.md) ");

        state.composer.replace_text("/he");
        state.composer.set_caret(state.composer.text.len());
        state.update_mention_from_composer();
        assert!(state.accept_mention_selection());
        assert_eq!(state.composer.text, "/help ");
    }

    #[test]
    fn find_attachments_and_user_input_parsing_work() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.upsert_session(SessionSummary {
            session_id: "s1".into(),
            workspace_path: "/w".into(),
            title: "Find".into(),
            ..Default::default()
        });
        state.select_session("s1");
        let mut snapshot = ConversationSnapshot::default();
        snapshot.session_id = "s1".into();
        snapshot.rows.window.extend([
            ConversationRow {
                row_id: 1,
                kind: "userInput".into(),
                text: Some("First Needle".into()),
                ..Default::default()
            },
            ConversationRow {
                row_id: 2,
                kind: "reasoning".into(),
                text: Some("needle in reasoning".into()),
                ..Default::default()
            },
            ConversationRow {
                row_id: 3,
                kind: "assistantText".into(),
                text: Some("second needle".into()),
                ..Default::default()
            },
        ]);
        let mut conv = ConversationState::default();
        conv.session_id = "s1".into();
        conv.snapshot = Some(snapshot);
        state.conversations.insert("s1".into(), conv);

        state.open_find();
        assert!(state.find_open);
        state.open_find();
        assert!(state.find_open);
        state.find_query.replace_text("NEEDLE");
        assert_eq!(state.find_matches_for("s1"), vec![1, 3]);
        state.step_find(true);
        assert_eq!(state.find_scroll_row, Some(3));
        assert_eq!(state.find_active_index, 1);
        state.step_find(true);
        assert_eq!(state.find_scroll_row, Some(1));
        assert_eq!(state.find_active_index, 0);
        state.step_find(false);
        assert_eq!(state.find_scroll_row, Some(3));
        assert_eq!(state.find_active_index, 1);
        state.close_find();
        assert!(!state.find_open);
        assert_eq!(state.find_scroll_row, None);
        assert!(state.pending_focus_composer);

        // Empty pasted PNG bytes are ignored.
        assert!(!state.attach_pasted_image(&[]));
        assert!(state.composer_attachments.is_empty());

        // Pasted PNG creates one attachment; the 10-attachment cap rejects further ones.
        assert!(state.attach_pasted_image(&[137, 80, 78, 71]));
        assert_eq!(state.composer_attachments.len(), 1);
        let pasted_path = state.composer_attachments[0].path.clone();
        assert!(std::path::Path::new(&pasted_path).exists());
        while state.composer_attachments.len() < MAX_CHAT_ATTACHMENTS {
            let index = state.composer_attachments.len();
            state.composer_attachments.push(Attachment::new(
                format!("/tmp/dummy-{index}.png"),
                format!("dummy-{index}.png"),
            ));
        }
        assert!(!state.attach_pasted_image(&[137, 80, 78, 71]));
        assert_eq!(state.composer_attachments.len(), MAX_CHAT_ATTACHMENTS);
        assert_eq!(
            state.last_error.as_ref().map(|error| error.code.as_str()),
            Some("composer.attachment_limit")
        );
        let _ = state.attach_path("/tmp/over-limit-file.txt");
        assert_eq!(state.composer_attachments.len(), MAX_CHAT_ATTACHMENTS);
        let _ = std::fs::remove_file(&pasted_path);

        let interaction: PendingInteraction = serde_json::from_value(json!({
            "interactionId": "ui-1",
            "kind": "userInput",
            "createdAt": 1,
            "payload": {
                "kind": "userInput",
                "prompt": "Pick one",
                "freeText": false,
                "options": [{"optionId": "flat-a", "label": "Flat A", "description": "flat"}],
                "questions": [{
                    "header": "Config",
                    "question": "Which mode?",
                    "multiSelect": true,
                    "options": [
                        {"value": "fast", "label": "Fast", "description": "Quick path"},
                        {"value": "safe", "label": "Safe"}
                    ]
                }]
            }
        }))
        .expect("userInput interaction");
        let request = interaction.user_input_request().expect("parsed user input");
        assert_eq!(request.interaction_id, "ui-1");
        assert_eq!(request.prompt, "Pick one");
        assert!(!request.free_text_allowed);
        assert_eq!(request.options.len(), 1);
        assert_eq!(request.options[0].option_id, "flat-a");
        assert_eq!(request.questions.len(), 1);
        assert_eq!(request.questions[0].header.as_deref(), Some("Config"));
        assert_eq!(request.questions[0].question, "Which mode?");
        assert!(request.questions[0].multi_select);
        assert_eq!(request.questions[0].options[0].option_id, "fast");
        assert_eq!(
            request.questions[0].options[0].description.as_deref(),
            Some("Quick path")
        );

        let simple: PendingInteraction = serde_json::from_value(json!({
            "interactionId": "ui-2",
            "kind": "permission",
            "createdAt": 2,
            "payload": { "kind": "userInput", "prompt": "Any notes?" }
        }))
        .expect("simple userInput interaction");
        let simple_request = simple.user_input_request().expect("simple parsed");
        assert!(simple_request.free_text_allowed);
        assert!(simple_request.questions.is_empty());

        // Queue parsing tolerates alternate field names and defaults autoDrain to true.
        let mut snap = ConversationSnapshot::default();
        snap.queue = json!({
            "items": [{
                "id": "q1",
                "rawText": "queued text",
                "status": "queued",
                "editLock": { "editorId": "ed-1" },
                "attachments": [{ "name": "a.png" }]
            }]
        });
        let queue = snap.queue_view();
        assert!(queue.auto_drain);
        assert_eq!(queue.items.len(), 1);
        assert_eq!(queue.items[0].queue_item_id, "q1");
        assert_eq!(queue.items[0].text, "queued text");
        assert_eq!(queue.items[0].dispatch_state, "queued");
        assert_eq!(queue.items[0].edit_lock_editor_id.as_deref(), Some("ed-1"));
        assert_eq!(queue.items[0].attachment_names, vec!["a.png".to_string()]);
    }

    #[test]
    fn command_ack_noop_is_accepted() {
        let mut ack = CommandAck::default();
        for status in ["accepted", "duplicate", "noop"] {
            ack.status = status.to_string();
            assert!(ack.is_accepted(), "{status} should be accepted");
        }
        for status in ["rejected", "stale", "failed", ""] {
            ack.status = status.to_string();
            assert!(!ack.is_accepted(), "{status} should not be accepted");
        }
    }

    #[test]
    fn shared_settings_single_key_patch_and_save_never_syncs() {
        let (client, dir, log) = spawn_request_logging_bridge("settings-patch");
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::ZhCn);
        state.attach_bridge(client);

        state.patch_shared_settings(json!({ "messageStreamShowReasoning": false }));
        state.set_locale(Locale::EnUs);
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 2
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["method"], "settings.update");
        assert_eq!(
            requests[0]["params"]["patch"],
            json!({ "messageStreamShowReasoning": false })
        );
        assert!(
            requests[0]["params"]["patch"]
                .get("desktopWindowSize")
                .is_none()
        );
        assert_eq!(requests[1]["method"], "settings.update");
        assert_eq!(
            requests[1]["params"]["patch"],
            json!({ "locale": "en-US", "localePreference": "en-US" })
        );
        assert!(
            requests[1]["params"]["patch"]
                .get("desktopWindowSize")
                .is_none()
        );

        // Rune-only theme change + save_settings must never emit settings.update /
        // stale desktopWindowSize. scene_mode keeps the test off disk while still
        // proving save_settings skips shared sync with an active bridge.
        state.scene_mode = true;
        state.set_theme_pref(ThemePref::Light);
        assert!(state.save_settings().unwrap().is_none());
        state.patch_shared_settings(json!({ "messageStreamShowReasoning": true }));
        std::thread::sleep(std::time::Duration::from_millis(80));
        state.poll_bridge();
        assert_eq!(read_bridge_requests(&log).len(), 2);

        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn askuser_single_select_custom_text_overrides_selected_option() {
        let (client, dir, log) = spawn_request_logging_bridge("askuser-custom");
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.upsert_session(SessionSummary {
            session_id: "s1".into(),
            workspace_path: "/w".into(),
            title: "AskUser".into(),
            ..Default::default()
        });
        state.select_session("s1");
        let interaction: PendingInteraction = serde_json::from_value(json!({
            "interactionId": "ui-single",
            "kind": "userInput",
            "createdAt": 1,
            "payload": {
                "kind": "userInput",
                "prompt": "Pick one",
                "questions": [{
                    "header": "Choice",
                    "question": "Which option?",
                    "multiSelect": false,
                    "options": [
                        { "value": "opt-a", "label": "Option A" },
                        { "value": "opt-b", "label": "Option B" }
                    ]
                }]
            }
        }))
        .expect("userInput interaction");
        let mut snapshot = ConversationSnapshot::default();
        snapshot.session_id = "s1".into();
        snapshot.pending_interactions.push(interaction);
        let mut conv = ConversationState::default();
        conv.session_id = "s1".into();
        conv.snapshot = Some(snapshot);
        state.conversations.insert("s1".into(), conv);
        state.attach_bridge(client);

        state
            .user_input_answers
            .insert(0, vec!["opt-a".to_string()]);
        state.user_input_custom.replace_text("my custom answer");
        state.submit_user_input(true);

        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 1
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[0]["method"], "session.replyUserInput");
        let answer = &requests[0]["params"]["answer"];
        assert_eq!(answer["action"], json!("accept"));
        assert_eq!(
            answer["content"]["answers"]["Which option?"],
            json!("my custom answer")
        );
        assert_eq!(answer["content"]["answer_0"], json!("my custom answer"));
        assert_eq!(answer["content"]["answer"], json!("my custom answer"));
        assert!(!answer.to_string().contains("opt-a"));

        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn submit_editing_row_preserves_draft_until_accepted_non_blocked_ack() {
        let (client, dir, log) = spawn_request_logging_bridge("edit-row-ack");
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.upsert_session(SessionSummary {
            session_id: "s1".into(),
            workspace_path: "/w".into(),
            title: "Edit".into(),
            ..Default::default()
        });
        state.select_session("s1");
        let mut snapshot = ConversationSnapshot::default();
        snapshot.session_id = "s1".into();
        snapshot.revision = 7;
        snapshot.log_epoch = "epoch-edit".into();
        let mut conv = ConversationState::default();
        conv.session_id = "s1".into();
        conv.revision = 7;
        conv.log_epoch = "epoch-edit".into();
        conv.snapshot = Some(snapshot);
        state.conversations.insert("s1".into(), conv);
        state.attach_bridge(client);

        state.start_editing_row("s1", 3, "ent-3".into(), "original".into());
        state.composer.replace_text("edited draft");
        assert!(state.submit_editing_row());
        assert_eq!(state.composer.text, "edited draft");
        assert!(state.editing_row.is_some());
        assert!(state.pending_edit_request_id.is_some());
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 1
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[0]["method"], "session.editQuery");
        assert_eq!(requests[0]["params"]["rowId"], json!(3));
        assert_eq!(requests[0]["params"]["entityId"], json!("ent-3"));
        assert_eq!(requests[0]["params"]["newText"], json!("edited draft"));
        assert_eq!(requests[0]["params"]["baseRevision"], json!(7));
        assert_eq!(requests[0]["params"]["baseLogEpoch"], json!("epoch-edit"));
        assert_eq!(requests[0]["params"]["workspaceMode"], json!("preserve"));
        let id1 = requests[0]["id"].as_u64().expect("request id");

        let rejected = IncomingLine::parse(
            &json!({
                "id": id1,
                "result": {
                    "ok": true,
                    "ack": {
                        "commandId": "c1",
                        "status": "rejected",
                        "reasonCode": "guard.editUserOnly",
                        "message": "not latest",
                        "revisionAtDecision": 7
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(rejected, Some("session.editQuery".into())));
        assert!(state.editing_row.is_some());
        assert_eq!(state.composer.text, "edited draft");
        assert_eq!(
            state.last_error.as_ref().map(|error| error.code.as_str()),
            Some("guard.editUserOnly")
        );
        assert!(state.pending_edit_request_id.is_none());

        assert!(state.submit_editing_row());
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 2
        });
        let id2 = read_bridge_requests(&log)[1]["id"]
            .as_u64()
            .expect("request id 2");
        let blocked = IncomingLine::parse(
            &json!({
                "id": id2,
                "result": {
                    "ok": true,
                    "ack": {
                        "commandId": "c2",
                        "status": "accepted",
                        "revisionAtDecision": 7,
                        "result": {
                            "type": "editUserQuery",
                            "disposition": "blocked",
                            "reasonCode": "guard.workspaceBlocked",
                            "message": "blocked"
                        }
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(blocked, Some("session.editQuery".into())));
        assert!(state.editing_row.is_some());
        assert_eq!(state.composer.text, "edited draft");
        assert_eq!(
            state.last_error.as_ref().map(|error| error.code.as_str()),
            Some("guard.workspaceBlocked")
        );
        assert!(state.pending_edit_request_id.is_none());

        assert!(state.submit_editing_row());
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 3
        });
        let id3 = read_bridge_requests(&log)[2]["id"]
            .as_u64()
            .expect("request id 3");
        let failed = IncomingLine::parse(
            &json!({
                "id": id3,
                "error": { "code": "test.edit_failed", "message": "boom" }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(failed, Some("session.editQuery".into())));
        assert!(state.editing_row.is_some());
        assert_eq!(state.composer.text, "edited draft");
        assert!(state.pending_edit_request_id.is_none());

        assert!(state.submit_editing_row());
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 4
        });
        let id4 = read_bridge_requests(&log)[3]["id"]
            .as_u64()
            .expect("request id 4");
        let accepted = IncomingLine::parse(
            &json!({
                "id": id4,
                "result": {
                    "ok": true,
                    "ack": {
                        "commandId": "c4",
                        "status": "accepted",
                        "revisionAtDecision": 7,
                        "result": {
                            "type": "editUserQuery",
                            "disposition": "fork",
                            "sessionId": "s1"
                        }
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(accepted, Some("session.editQuery".into())));
        assert!(state.editing_row.is_none());
        assert_eq!(state.composer.text, "");
        assert!(state.pending_edit_request_id.is_none());

        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_save_ack_updates_preview_and_opening_another_file_resets_modes() {
        let (client, dir, log) = spawn_request_logging_bridge("m2-save-ack");
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.projects.push(ProjectSummary {
            id: "p1".into(),
            name: "Project".into(),
            primary_root: Some("/w".into()),
            ..Default::default()
        });
        state.active_project_id = Some("p1".into());
        let original = FileTextSlice {
            path: "/w/a.txt".into(),
            content: "old".into(),
            bytes_read: 3,
            total_bytes: 3,
            ..Default::default()
        };
        state.preview.open_file("/w/a.txt");
        state.preview.set_file(original.clone());
        state.files.preview = Some(original);
        state.enter_file_edit_mode("old");
        state.file_editor.replace_text("new content");
        state.file_dirty = true;
        state.table_raw_mode = true;
        state.attach_bridge(client);

        assert!(state.save_active_file());
        assert!(state.file_saving);
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 1
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[0]["method"], "files.write");
        assert_eq!(requests[0]["params"]["workspacePath"], json!("/w"));
        assert_eq!(requests[0]["params"]["path"], json!("/w/a.txt"));
        assert_eq!(requests[0]["params"]["content"], json!("new content"));
        let id = requests[0]["id"].as_u64().expect("save request id");

        let ack = IncomingLine::parse(
            &json!({ "id": id, "result": { "ok": true, "bytes": 11 } }).to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(ack, Some("files.write".into())));
        assert!(!state.file_saving);
        assert!(!state.file_dirty);
        assert!(state.file_edit_mode);
        assert_eq!(
            state.preview.file.as_ref().expect("preview file").content,
            "new content"
        );
        assert_eq!(
            state.files.preview.as_ref().expect("files preview").content,
            "new content"
        );

        let _ = state.open_preview_file("/w/b.txt").expect("open b");
        assert!(!state.file_edit_mode);
        assert!(!state.file_dirty);
        assert!(!state.table_raw_mode);
        assert_eq!(state.preview.path.as_deref(), Some("/w/b.txt"));

        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn git_log_file_search_and_tree_mutations_update_state_and_refresh_list() {
        let (client, dir, log) = spawn_request_logging_bridge("m2-git-files");
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.projects.push(ProjectSummary {
            id: "p1".into(),
            name: "Project".into(),
            primary_root: Some("/w".into()),
            ..Default::default()
        });
        state.active_project_id = Some("p1".into());
        state.attach_bridge(client);

        state.toggle_git_log();
        assert!(state.git_log_open);
        assert_eq!(state.git_busy.as_deref(), Some("log"));
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 1
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[0]["method"], "git.log");
        assert_eq!(requests[0]["params"]["workspacePath"], json!("/w"));
        let log_id = requests[0]["id"].as_u64().unwrap();
        let log_ack = IncomingLine::parse(
            &json!({
                "id": log_id,
                "result": { "commits": [{
                    "hash": "abcdef123456",
                    "shortHash": "abcdef1",
                    "subject": "Add M2",
                    "author": "Dev",
                    "date": "2026-12-19T00:00:00+00:00"
                }] }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(log_ack, Some("git.log".into())));
        assert!(state.git_busy.is_none());
        assert_eq!(state.git_log.len(), 1);
        assert_eq!(state.git_log[0].subject, "Add M2");

        state.request_files_search_text("needle");
        assert!(state.project_search_loading);
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 2
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[1]["method"], "files.searchText");
        assert_eq!(requests[1]["params"]["query"], json!("needle"));
        let search_id = requests[1]["id"].as_u64().unwrap();
        let search_ack = IncomingLine::parse(
            &json!({
                "id": search_id,
                "result": { "matches": [{
                    "path": "/w/src/lib.rs",
                    "relativePath": "src/lib.rs",
                    "line": 4,
                    "column": 2,
                    "text": "let needle = 1;"
                }] }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(search_ack, Some("files.searchText".into())));
        assert!(!state.project_search_loading);
        assert_eq!(state.project_search_results.len(), 1);
        assert_eq!(state.project_search_results[0].relative_path, "src/lib.rs");
        state.request_files_search_text("   ");
        assert!(state.project_search_results.is_empty());
        assert!(!state.project_search_loading);

        state.files.current_path = Some("/w/src".into());
        state.start_new_entry(true);
        state.new_entry_name.replace_text("newdir");
        state.submit_new_entry();
        assert_eq!(state.new_entry_is_dir, None);
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 3
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[2]["method"], "files.createDir");
        assert_eq!(requests[2]["params"]["path"], json!("/w/newdir"));
        let mkdir_id = requests[2]["id"].as_u64().unwrap();
        let mkdir_ack =
            IncomingLine::parse(&json!({ "id": mkdir_id, "result": { "ok": true } }).to_string())
                .unwrap();
        assert!(state.ingest_parsed(mkdir_ack, Some("files.createDir".into())));
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 4
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[3]["method"], "files.list");
        assert_eq!(requests[3]["params"]["path"], json!("/w"));

        state.delete_file_confirm = Some("/w/src/a.txt".into());
        state.request_file_delete("/w/src/a.txt");
        assert_eq!(state.delete_file_confirm, None);
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 5
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[4]["method"], "files.delete");
        assert_eq!(requests[4]["params"]["path"], json!("/w/src/a.txt"));
        let delete_id = requests[4]["id"].as_u64().unwrap();
        let delete_ack =
            IncomingLine::parse(&json!({ "id": delete_id, "result": { "ok": true } }).to_string())
                .unwrap();
        assert!(state.ingest_parsed(delete_ack, Some("files.delete".into())));
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 6
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[5]["method"], "files.list");
        assert_eq!(requests[5]["params"]["path"], json!("/w/src"));

        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_read_error_clears_loading_and_new_entry_targets_workspace_root() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.projects.push(ProjectSummary {
            id: "p1".into(),
            name: "Project".into(),
            primary_root: Some("/w".into()),
            ..Default::default()
        });
        state.active_project_id = Some("p1".into());

        state.preview.open_file("/w/missing.mp4");
        state.preview.loading = true;
        state.preview.file = Some(FileTextSlice {
            path: "/w/old.txt".into(),
            content: "old".into(),
            ..Default::default()
        });
        state.file_edit_mode = true;
        state.file_dirty = true;
        state.file_saving = true;
        state.pending_file_save = Some(PendingFileSave {
            request_id: 9,
            path: "/w/old.txt".into(),
            content: "old".into(),
        });
        let failed = IncomingLine::parse(
            &json!({
                "id": 42,
                "error": { "code": "files.not_found", "message": "missing file" }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(failed, Some("files.read".into())));
        assert!(!state.preview.loading);
        assert_eq!(state.preview.error.as_deref(), Some("missing file"));
        assert!(state.preview.file.is_none());
        assert!(!state.file_edit_mode);
        assert!(!state.file_dirty);
        assert!(!state.file_saving);
        assert!(state.pending_file_save.is_none());

        let (client, dir, log) = spawn_request_logging_bridge("m2c-new-entry-root");
        state.attach_bridge(client);
        // Expanding a subdirectory updates files.current_path, but new entries
        // must stay anchored to the workspace root shown in the header.
        state.files.current_path = Some("/w/data".into());
        state.files.entries = vec![FileEntry {
            name: "existing.txt".into(),
            path: "/w/existing.txt".into(),
            entry_type: "file".into(),
            is_symbolic_link: None,
        }];
        state.start_new_entry(false);
        assert_eq!(state.new_entry_target_dir.as_deref(), Some("/w"));
        state.new_entry_name.replace_text("existing.txt");
        state.submit_new_entry();
        assert_eq!(
            state.last_error.as_ref().map(|error| error.code.as_str()),
            Some("files.exists")
        );
        assert_eq!(state.new_entry_is_dir, Some(false));
        assert!(read_bridge_requests(&log).is_empty());

        state.new_entry_name.replace_text("fresh.txt");
        state.submit_new_entry();
        assert_eq!(state.new_entry_is_dir, None);
        assert_eq!(state.new_entry_target_dir, None);
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 1
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[0]["method"], "files.write");
        assert_eq!(requests[0]["params"]["workspacePath"], json!("/w"));
        assert_eq!(requests[0]["params"]["path"], json!("/w/fresh.txt"));
        assert_eq!(requests[0]["params"]["content"], json!(""));

        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn m3_rpc_injects_workspace_and_preserves_cua_restart_notice() {
        let (client, dir, log) = spawn_request_logging_bridge("m3c-rpc-workspace");
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.upsert_session(SessionSummary {
            session_id: "s1".into(),
            workspace_path: "/w".into(),
            workspace_identity: Some("ws-m3".into()),
            title: "M3".into(),
            ..Default::default()
        });
        state.select_session("s1");
        state.attach_bridge(client);

        state.m3_rpc("hooks.save", json!({ "hooks": [] }));
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 1
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[0]["method"], "hooks.save");
        assert_eq!(requests[0]["params"]["workspacePath"], json!("/w"));
        assert_eq!(requests[0]["params"]["workspaceIdentity"], json!("ws-m3"));

        state.m3_rpc(
            "automations.mutate",
            json!({ "action": "create", "payload": { "title": "x" } }),
        );
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 2
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[1]["method"], "automations.mutate");
        assert_eq!(requests[1]["params"]["workspacePath"], json!("/w"));
        assert_eq!(requests[1]["params"]["workspaceIdentity"], json!("ws-m3"));
        assert_eq!(requests[1]["params"]["action"], json!("create"));

        state.m3_rpc("cua.restartHelper", json!({}));
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 3
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[2]["method"], "cua.restartHelper");
        let restart_id = requests[2]["id"].as_u64().unwrap();
        let restart_ack = IncomingLine::parse(
            &json!({
                "id": restart_id,
                "result": { "ok": true, "message": "Helper restarted" }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(restart_ack, Some("cua.restartHelper".into())));
        assert_eq!(state.m3.status_notice.as_deref(), Some("Helper restarted"));
        assert_eq!(
            state
                .m3
                .data
                .get("cuaRestart")
                .and_then(|v| v.get("message")),
            Some(&json!("Helper restarted"))
        );
        poll_until(&mut state, std::time::Duration::from_secs(5), |_| {
            read_bridge_requests(&log).len() >= 4
        });
        let requests = read_bridge_requests(&log);
        assert_eq!(requests[3]["method"], "cua.status");
        let status_id = requests[3]["id"].as_u64().unwrap();
        let status_ack = IncomingLine::parse(
            &json!({
                "id": status_id,
                "result": { "available": true, "supported": true }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(status_ack, Some("cua.status".into())));
        assert_eq!(
            state.m3.data.get("cua").and_then(|v| v.get("available")),
            Some(&json!(true))
        );
        assert_eq!(
            state
                .m3
                .data
                .get("cuaRestart")
                .and_then(|v| v.get("message")),
            Some(&json!("Helper restarted"))
        );
        assert_eq!(state.m3.status_notice.as_deref(), Some("Helper restarted"));
        assert!(!state.m3_is_loading("cuaRestart"));

        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn share_progress_event_updates_state_and_mcp_save_clears_headers() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        let parsed = IncomingLine::parse(
            r#"{"event":"share.progress","params":{"pct":58,"stage":"uploading"}}"#,
        )
        .unwrap();
        match parsed.into_message() {
            IncomingMessage::Event(ev) => {
                assert_eq!(ev.name(), "share.progress");
                assert!(state.apply_bridge_event(ev));
            }
            other => panic!("expected share.progress event, got {other:?}"),
        }
        assert_eq!(state.m3.share_progress_pct, Some(58));
        assert_eq!(state.m3.share_progress_stage, "uploading");

        state
            .m3
            .mcp_headers_text
            .replace_text("Authorization: Bearer header-secret");
        let failed = state
            .m3
            .handle_m3_response("mcp.save", &json!({ "ok": false }));
        assert!(failed.is_none());
        assert_eq!(
            state.m3.mcp_headers_text.text,
            "Authorization: Bearer header-secret"
        );
        let refresh = state
            .m3
            .handle_m3_response("mcp.save", &json!({ "ok": true }));
        assert!(state.m3.mcp_headers_text.text.is_empty());
        assert_eq!(refresh.map(|(method, _)| method), Some("mcp.list"));
    }

    #[test]
    fn navigation_exits_secondary_views_and_truncates_forward_history() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        for sid in ["s-a", "s-b"] {
            state.upsert_session(SessionSummary {
                session_id: sid.into(),
                workspace_path: "/w".into(),
                title: sid.into(),
                ..Default::default()
            });
        }
        state.select_session("s-a");
        assert_eq!(
            state.nav_history,
            vec![
                NavEntry::Workspace(None),
                NavEntry::Workspace(Some("s-a".into()))
            ]
        );
        state.open_main_view(MainView::Automations);
        assert_eq!(state.main_view, MainView::Automations);
        // 在 Automations 中重新选择当前已激活的会话 A，也必须立刻退出到工作区。
        state.select_session("s-a");
        assert_eq!(state.main_view, MainView::Workspace);
        assert_eq!(state.active_session_id.as_deref(), Some("s-a"));
        assert_eq!(
            state.nav_history.last(),
            Some(&NavEntry::Workspace(Some("s-a".into())))
        );
        // 后退后选择另一会话，前进历史必须被截断。
        state.nav_back();
        assert_eq!(state.main_view, MainView::Automations);
        assert!(state.can_nav_forward());
        state.select_session("s-b");
        assert_eq!(state.main_view, MainView::Workspace);
        assert_eq!(state.active_session_id.as_deref(), Some("s-b"));
        assert!(!state.can_nav_forward());
        assert_eq!(
            state.nav_history.last(),
            Some(&NavEntry::Workspace(Some("s-b".into())))
        );
        // Settings 打开时选会话/新建草稿同样退出到工作区。
        state.settings_open = true;
        state.select_session("s-a");
        assert!(!state.settings_open);
        assert_eq!(state.main_view, MainView::Workspace);
        state.open_main_view(MainView::PluginStore);
        state.start_new_draft();
        assert_eq!(state.main_view, MainView::Workspace);
        assert_eq!(state.active_session_id, None);
        assert!(!state.can_nav_forward());
        assert_eq!(state.nav_history.last(), Some(&NavEntry::Workspace(None)));
    }

    #[test]
    fn navigation_history_replays_views_and_skips_deleted_sessions() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        for sid in ["s1", "s2"] {
            state.upsert_session(SessionSummary {
                session_id: sid.into(),
                workspace_path: "/w".into(),
                title: sid.into(),
                ..Default::default()
            });
        }
        state.select_session("s1");
        state.open_main_view(MainView::Automations);
        state.open_main_view(MainView::PluginStore);
        assert_eq!(
            state.nav_history,
            vec![
                NavEntry::Workspace(None),
                NavEntry::Workspace(Some("s1".into())),
                NavEntry::Automations,
                NavEntry::PluginStore,
            ]
        );
        assert_eq!(state.nav_index, 3);
        state.nav_back();
        assert_eq!(state.main_view, MainView::Automations);
        assert_eq!(state.nav_index, 2);
        state.nav_back();
        assert_eq!(state.main_view, MainView::Workspace);
        assert_eq!(state.active_session_id.as_deref(), Some("s1"));
        assert_eq!(state.nav_index, 1);
        state.nav_back();
        assert_eq!(state.active_session_id, None);
        assert_eq!(state.nav_index, 0);
        assert!(!state.can_nav_back());
        state.nav_forward();
        assert_eq!(state.active_session_id.as_deref(), Some("s1"));
        state.nav_forward();
        assert_eq!(state.main_view, MainView::Automations);
        // 相邻重复 open_main_view 不重复入栈。
        let len_before = state.nav_history.len();
        let index_before = state.nav_index;
        state.open_main_view(MainView::Automations);
        assert_eq!(state.nav_history.len(), len_before);
        assert_eq!(state.nav_index, index_before);
        // 删除的会话条目在后退/前进时被跳过；与当前项相同的视图条目也被跳过。
        state.select_session("s2");
        state.open_main_view(MainView::Automations);
        state.remove_session("s2");
        state.nav_back();
        assert_eq!(state.nav_index, 1);
        assert_eq!(state.active_session_id.as_deref(), Some("s1"));
        assert_eq!(state.main_view, MainView::Workspace);
        state.nav_forward();
        assert_eq!(state.nav_index, 2);
        assert_eq!(state.main_view, MainView::Automations);
        assert!(!state.can_nav_forward());
        // 历史长度上限 128，并同步调整游标。
        for index in 0..140 {
            state.push_nav_entry(if index % 2 == 0 {
                NavEntry::PluginStore
            } else {
                NavEntry::Automations
            });
        }
        assert_eq!(state.nav_history.len(), 128);
        assert_eq!(state.nav_index, 127);
    }

    #[test]
    fn optimistic_draft_create_replaces_workspace_none_nav_entry() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        let (client, dir, _log) = spawn_request_logging_bridge("nav-optimistic-create");
        state.attach_bridge(client);
        state.draft_transition_until_ms = 12_345;
        state.draft_transition_wake_pending = true;
        state.pending_send = Some(PendingSend {
            raw_text: "hi".into(),
            text: "hi".into(),
            attachments: Vec::new(),
            model_selection: None,
            mode: None,
            plan_enabled: None,
            project_id: Some("p".into()),
            session_id: None,
            workspace_path: "/w".into(),
            workspace_identity: None,
            local_id: "lp-1".into(),
            stage: PendingSendStage::Creating,
            request_id: Some(7),
        });
        assert_eq!(state.nav_history, vec![NavEntry::Workspace(None)]);
        let response = IncomingLine::parse(
            &json!({
                "id": 7,
                "result": {
                    "sessionId": "s-new",
                    "projectId": "p",
                    "workspacePath": "/w",
                    "workspaceIdentity": null,
                    "additionalDirectories": [],
                    "ackStatus": "accepted"
                }
            })
            .to_string(),
        )
        .unwrap();
        assert!(state.ingest_parsed(response, Some("sessions.create".into())));
        assert_eq!(
            state.nav_history,
            vec![NavEntry::Workspace(Some("s-new".into()))]
        );
        assert_eq!(state.nav_index, 0);
        assert_eq!(state.active_session_id.as_deref(), Some("s-new"));
        assert!(!state.pending_settle);
        assert!(state.suppress_next_active_settle);
        assert_eq!(state.draft_promoted_session.as_deref(), Some("s-new"));
        assert_eq!(state.draft_transition_until_ms, 12_345);
        assert!(state.draft_transition_wake_pending);
        state.stop_bridge();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reclicking_active_main_view_resets_subpage_without_duplicate_history() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state
            .m3
            .data
            .insert("automations".into(), json!({ "items": [1] }));
        state.m3.auto_editing_id = Some("auto-1".into());
        state.m3.auto_runs_open_id = Some("run-1".into());
        state.m3.auto_create_menu_open = true;
        state.m3.offpeak_form_open = true;
        state.m3.offpeak_tab = "history".into();
        state.m3.wf_selected_id = Some("wf-1".into());
        state.m3.wf_launch_id = Some("wf-1".into());
        state.m3.wf_meta_editing = true;
        state.m3.confirm_delete_key = Some("delete".into());
        state
            .m3
            .data
            .insert("autoUiFormError".into(), json!("boom"));
        state.open_main_view(MainView::Automations);
        assert_eq!(state.nav_history.len(), 2);
        assert_eq!(state.m3.auto_editing_id.as_deref(), Some("auto-1"));
        state.open_main_view(MainView::Automations);
        assert_eq!(state.nav_history.len(), 2);
        assert_eq!(state.nav_index, 1);
        assert!(state.m3.auto_editing_id.is_none());
        assert!(state.m3.auto_runs_open_id.is_none());
        assert!(!state.m3.auto_create_menu_open);
        assert!(!state.m3.offpeak_form_open);
        assert_eq!(state.m3.offpeak_tab, "tasks");
        assert!(state.m3.wf_selected_id.is_none());
        assert!(state.m3.wf_launch_id.is_none());
        assert!(!state.m3.wf_meta_editing);
        assert!(state.m3.confirm_delete_key.is_none());
        assert!(!state.m3.data.contains_key("autoUiFormError"));
        assert_eq!(
            state.m3.data.get("automations"),
            Some(&json!({ "items": [1] }))
        );

        state
            .m3
            .data
            .insert("plugins".into(), json!({ "items": [2] }));
        state.m3.ps_view = "detail".into();
        state.m3.selected_store_plugin = Some("plugin-1".into());
        state.m3.ps_sources_open = true;
        state.m3.ps_config_plugin_id = Some("plugin-1".into());
        state.m3.ps_config_json.replace_text("{}");
        state.open_main_view(MainView::PluginStore);
        assert_eq!(state.nav_history.len(), 3);
        assert_eq!(state.m3.ps_view, "detail");
        state.open_main_view(MainView::PluginStore);
        assert_eq!(state.nav_history.len(), 3);
        assert_eq!(state.nav_index, 2);
        assert_eq!(state.m3.ps_view, "store");
        assert!(state.m3.selected_store_plugin.is_none());
        assert!(!state.m3.ps_sources_open);
        assert!(state.m3.ps_config_plugin_id.is_none());
        assert!(state.m3.ps_config_json.text.is_empty());
        assert_eq!(state.m3.data.get("plugins"), Some(&json!({ "items": [2] })));
    }

    fn config_snapshot_event(
        session_id: &str,
        revision: i64,
        to_seq: i64,
        config: Value,
    ) -> SessionSnapshotEvent {
        let snapshot: ConversationSnapshot = serde_json::from_value(json!({
            "protocolVersion": 1,
            "sessionId": session_id,
            "logEpoch": "epoch-sync",
            "seq": to_seq,
            "revision": revision,
            "control": {
                "phase": "idle",
                "sessionEnded": false,
                "canStop": false,
                "stopState": "idle",
                "stopTargetKind": "unknown",
                "activeWorks": [],
                "lastError": null,
                "apiRetry": null
            },
            "meta": {"title": session_id, "titleSource": "generated"},
            "config": config,
            "pendingInteractions": [],
            "rows": {"window": [], "totalCount": 0, "firstRowId": null}
        }))
        .expect("config snapshot");
        SessionSnapshotEvent {
            session_id: session_id.into(),
            workspace_path: "/w".into(),
            workspace_identity: None,
            subscription_id: "sub-1".into(),
            topic: format!("conversation/{session_id}"),
            log_epoch: "epoch-sync".into(),
            from_seq: 0,
            to_seq,
            sent_at: 100,
            snapshot,
        }
    }

    fn config_delta_event(
        session_id: &str,
        revision: i64,
        to_seq: i64,
        config: Value,
    ) -> SessionDeltaEvent {
        serde_json::from_value(json!({
            "sessionId": session_id,
            "workspacePath": "/w",
            "subscriptionId": "sub-1",
            "topic": format!("conversation/{session_id}"),
            "fromSeq": to_seq - 1,
            "toSeq": to_seq,
            "sentAt": 200,
            "deltas": [{"op": "state.updated", "patch": {"revision": revision, "config": config}}]
        }))
        .expect("config delta")
    }

    #[test]
    fn session_config_sync_initial_grant_plan_and_session_switch() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.select_session("s1");
        let base_config = |mode: &str, plan: Value, grant: Value, transition: Value| {
            json!({
                "provider": "p",
                "model": "m",
                "thought": "",
                "thoughtLevels": [],
                "followupMode": "queue",
                "mode": mode,
                "planEnabled": plan,
                "permissionGrant": grant,
                "planTransition": transition
            })
        };
        assert!(state.apply_snapshot_event(&config_snapshot_event(
            "s1",
            1,
            1,
            base_config(
                "guarded",
                json!(true),
                json!({"interactionId": "g1"}),
                Value::Null
            )
        )));
        assert_eq!(state.settings.mode, "guarded");
        assert!(state.settings.plan_enabled);

        // 用户本地改了未发送的草稿模式，后续同 grant 的流式快照不得覆盖。
        state.settings.mode = "yolo".into();
        assert!(state.apply_snapshot_event(&config_snapshot_event(
            "s1",
            2,
            2,
            base_config(
                "build",
                json!(true),
                json!({"interactionId": "g1"}),
                Value::Null
            )
        )));
        assert_eq!(state.settings.mode, "yolo");

        // 新 permissionGrant 关联通过 delta 更新 mode，同时新 planTransition 更新 plan_enabled。
        state.settings.mode = "build".into();
        assert!(state.apply_delta_event(&config_delta_event(
            "s1",
            3,
            3,
            base_config(
                "yolo",
                json!(false),
                json!({"interactionId": "g2"}),
                json!({"toolCallId": "p1", "planEnabled": false})
            )
        )));
        assert_eq!(state.settings.mode, "yolo");
        assert!(!state.settings.plan_enabled);

        assert!(state.apply_delta_event(&config_delta_event(
            "s1",
            4,
            4,
            base_config(
                "build",
                json!(true),
                json!({"interactionId": "g2"}),
                json!({"toolCallId": "p2", "planEnabled": true})
            )
        )));
        assert_eq!(state.settings.mode, "yolo");
        assert!(state.settings.plan_enabled);

        // 非活动会话缓存快照；切换会话立即恢复其缓存配置。
        assert!(state.apply_snapshot_event(&config_snapshot_event(
            "s2",
            1,
            1,
            base_config("build", json!(false), Value::Null, Value::Null)
        )));
        assert_eq!(state.settings.mode, "yolo");
        state.select_session("s2");
        assert_eq!(state.settings.mode, "build");
        assert!(!state.settings.plan_enabled);

        let plan_snapshot = config_snapshot_event(
            "s3",
            1,
            1,
            base_config("plan", Value::Null, Value::Null, Value::Null),
        );
        assert!(state.apply_snapshot_event(&plan_snapshot));
        state.select_session("s3");
        assert_eq!(state.settings.mode, "build");
        assert!(state.settings.plan_enabled);

        state.select_session("s1");
        assert_eq!(state.settings.mode, "build");
        assert!(state.settings.plan_enabled);
    }

    #[test]
    fn reply_permission_rejected_ack_clears_submitting_and_surfaces_error() {
        let mut state = AppState::new(ThemeMode::ZaiDark, Locale::EnUs);
        state.permissions.submitting = true;
        let parsed = IncomingLine {
            id: Some(7),
            result: Some(json!({
                "ack": {
                    "commandId": "cmd-1",
                    "status": "rejected",
                    "reasonCode": "stale",
                    "message": "reply rejected",
                    "revisionAtDecision": 1
                }
            })),
            ..Default::default()
        };
        assert!(state.ingest_parsed(parsed, Some("session.replyPermission".into())));
        assert!(!state.permissions.submitting);
        let error = state.last_error.as_ref().expect("client error");
        assert_eq!(error.code, "stale");
        assert_eq!(error.message, "reply rejected");
        assert_eq!(
            state.last_ack.as_ref().map(|ack| ack.status.as_str()),
            Some("rejected")
        );
    }
}
