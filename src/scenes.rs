//! Deterministic Phase 1-3 snapshot scenes for `scripts/snap.sh` (10 scenes).
//!
//! Each scene fully resets the relevant AppState fields so headless rendering is
//! 100% offline and deterministic: no bridge process, fixed timestamps, fixed
//! demo projects/sessions/models/files/git and a fixed performance sample.

use serde_json::{Value, json};

use crate::bridge::BridgeMode;
use crate::i18n::Locale;
use crate::protocol::*;
use crate::state::{AppState, BridgeStatus, ConversationState, FeatureCaps, PerfStats, PreviewTab};
use crate::theme::ThemeMode;

pub const SCENES: &[(&str, fn(&mut AppState))] = &[
    ("dark", dark),
    ("light", light),
    ("empty", empty),
    ("mega", mega),
    ("permission", permission),
    ("preview", preview),
    ("workflow", workflow),
    ("terminal", terminal),
    ("diff", diff),
    ("settings", settings),
];

const BASE_AT: i64 = 1_797_650_000_000;
const WS_RUNE: &str = "/workspace/zcode-rune";
const WS_CONSOLE: &str = "/workspace/demo-web";
const WS_MODELS: &str = "/workspace/demo-docs";

const PROJ_RUNE: &str = "proj_zcode_rune";
const PROJ_CONSOLE: &str = "proj_opencode_console";
const PROJ_MODELS: &str = "proj_models_dev";

const SID_UI: &str = "sess_rune_ui";
const SID_BRIDGE: &str = "sess_rune_bridge";
const SID_MEGA: &str = "sess_rune_mega";
const SID_GIT: &str = "sess_rune_git";
const SID_WORKFLOW: &str = "sess_rune_workflow";
const SID_DOCS: &str = "sess_rune_docs";
const SID_CONSOLE_FAILOVER: &str = "sess_console_failover";
const SID_CONSOLE_BILLING: &str = "sess_console_billing";
const SID_MODELS_PRICING: &str = "sess_models_pricing";
const SID_MODELS_REVIEW: &str = "sess_models_review";

const MEGA_TURNS: usize = 34;
const WF_BASE: i64 = BASE_AT - 12_000;

// ── Scene entry points ──────────────────────────────────────────────────────

fn dark(s: &mut AppState) {
    s.stop_bridge();
    base(s, ThemeMode::ZaiDark);
    s.select_session(SID_UI);
    s.set_thinking_expanded(SID_UI, 3, true);
    s.set_tool_expanded(SID_UI, 4, true);
    s.set_composer_text("把这份渲染结果同步到浅色主题，并检查 Mermaid 与 LaTeX 的对比度。");
}

fn light(s: &mut AppState) {
    s.stop_bridge();
    base(s, ThemeMode::ZaiLight);
    s.select_session(SID_UI);
    s.set_thinking_expanded(SID_UI, 3, true);
    s.set_tool_expanded(SID_UI, 4, true);
    s.set_composer_text("把这份渲染结果同步到浅色主题，并检查 Mermaid 与 LaTeX 的对比度。");
}

fn empty(s: &mut AppState) {
    s.stop_bridge();
    base(s, ThemeMode::ZaiDark);
    s.clear_active_session();
}

fn mega(s: &mut AppState) {
    s.stop_bridge();
    base(s, ThemeMode::ZaiDark);
    s.select_session(SID_MEGA);
    s.set_thinking_expanded(SID_MEGA, 3, true);
    s.set_tool_expanded(SID_MEGA, 4, true);
}

fn permission(s: &mut AppState) {
    s.stop_bridge();
    base(s, ThemeMode::ZaiDark);
    s.select_session(SID_BRIDGE);
    s.set_thinking_expanded(SID_BRIDGE, 3, true);
    s.set_tool_expanded(SID_BRIDGE, 4, true);
}

fn preview(s: &mut AppState) {
    s.stop_bridge();
    base(s, ThemeMode::ZaiDark);
    s.select_session(SID_UI);
    s.set_thinking_expanded(SID_UI, 3, true);
    s.set_tool_expanded(SID_UI, 4, true);
    s.open_side_pane();
    s.preview.open = true;
    s.preview
        .set_file_with_meta(theme_rs_slice(), theme_rs_meta());
    s.set_preview_tab(PreviewTab::Preview);
    s.preview.diff = s.git.diff.clone();
    s.git.selected_path = Some("src/theme.rs".to_string());
    s.git.changes_open = true;
}

fn workflow(s: &mut AppState) {
    s.stop_bridge();
    base(s, ThemeMode::ZaiDark);
    s.upsert_workflow(demo_workflow_run());
    s.select_workflow("wf_run_01");
    s.select_session(SID_WORKFLOW);
    // Running n3 is expanded by default; keep failed n5 collapsed so exactly one
    // node detail block is open in the workflow scene.
    s.tool_expanded
        .insert(("wf-node-wf_run_01-n5".to_string(), 0));
    s.set_composer_text("等待 n3 构建完成后继续汇总并生成发布建议。");
}

fn terminal(s: &mut AppState) {
    s.stop_bridge();
    base(s, ThemeMode::ZaiDark);
    s.select_session(SID_UI);
    s.set_thinking_expanded(SID_UI, 3, true);
    s.set_tool_expanded(SID_UI, 4, true);
    populate_terminals(s);
    s.open_side_pane();
    s.set_preview_tab(PreviewTab::Terminal);
    s.set_composer_text("cargo test 已经 5 个用例全过了，顺便看一下终端里的 git status。");
    s.composer_attachments = vec![example_text_attachment()];
}

fn diff(s: &mut AppState) {
    s.stop_bridge();
    base(s, ThemeMode::ZaiDark);
    s.select_session(SID_GIT);
    s.set_tool_expanded(SID_GIT, 5, true);
    populate_branches(s);
    let diff = theme_rs_diff();
    s.git.apply_diff(diff.clone());
    s.open_side_pane();
    s.preview.open_diff(diff.path.clone());
    s.preview.set_diff(diff);
    s.diff_split = false;
    s.set_commit_message("feat(ui): 接入终端面板与 Diff 视图");
}

fn settings(s: &mut AppState) {
    s.stop_bridge();
    base(s, ThemeMode::ZaiDark);
    s.select_session(SID_UI);
    s.set_thinking_expanded(SID_UI, 3, true);
    s.set_tool_expanded(SID_UI, 4, true);
    s.browser_ext = demo_browser_ext();
    s.auth = demo_auth_status();
    s.auth_pending = None;
    s.settings_open = true;
    s.command_palette_open = false;
}

// ── Shared deterministic demo state ─────────────────────────────────────────

fn base(s: &mut AppState, mode: ThemeMode) {
    s.set_theme_mode(mode);
    s.set_locale(Locale::ZhCn);
    s.close_overlays();
    s.settings.system_dark = mode.is_dark();
    s.settings.sidebar_open = true;
    s.settings.sidebar_width = 264.0;
    s.settings.side_pane_open = false;
    s.settings.side_pane_width = 0.0;
    s.settings.show_thinking = true;
    s.settings.show_timestamps = false;
    s.settings.followup_mode = "queue".to_string();
    s.settings.mode = "build".to_string();
    s.settings.plan_enabled = false;
    s.settings.ui_font_size_px = 14.0;
    s.settings.reduced_motion = false;
    s.settings.reduced_transparency = false;
    s.settings.increased_contrast = false;
    s.settings.developer_mode = false;
    s.set_window_size(1440.0, 900.0);

    s.sidebar_scroll = 0.0;
    s.conversation_scroll = 0.0;
    s.clear_composer();
    s.clear_search();
    s.cancel_rename_session();
    s.clear_commit_message();
    s.clear_add_project_path();
    s.clear_command_palette_query();

    s.active_project_id = None;
    s.active_session_id = None;
    s.pending_subscribe_session = None;
    s.projects_dirty = false;
    s.sessions_dirty = false;
    s.projects.clear();
    s.sessions.clear();
    s.conversations.clear();
    s.thinking_expanded.clear();
    s.tool_expanded.clear();
    s.preview = Default::default();
    s.permissions = Default::default();
    s.files = Default::default();
    s.git = Default::default();
    s.models = Default::default();
    s.terminal = Default::default();
    s.workflows.clear();
    s.workflow_selected_id = None;
    s.composer_attachments.clear();
    s.browser_ext = Default::default();
    s.auth = Default::default();
    s.auth_pending = None;
    s.diff_split = false;
    s.preview_highlight_line = None;
    s.deep_link_last = None;
    s.pending_file_dialog = None;
    s.demo_rate = 50.0;
    s.demo_chunk_chars = 160;

    s.connection.status = BridgeStatus::Ready;
    s.connection.mode = Some(BridgeMode::Demo);
    s.connection.info = Some(BridgeInfo {
        protocol_version: 1,
        bridge_version: "0.1.0".to_string(),
        mode: "demo".to_string(),
        zcode_version: "0.18.4".to_string(),
        zcode_commit: Some("82a618d4".to_string()),
        pid: 4242,
        started_at: BASE_AT - 600_000,
        capabilities: BridgeCapabilities {
            streaming: true,
            permissions: true,
            files: true,
            git: true,
            demo: true,
        },
    });
    s.connection.bootstrapped = true;
    s.connection.requests_sent = 48;
    s.connection.responses_ok = 48;
    s.connection.responses_err = 0;
    s.connection.events_received = 132;
    s.connection.last_pong_at = Some(BASE_AT - 1_000);
    s.connection.last_pong_nonce = Some(json!("scene-ping"));
    s.connection.last_error = None;
    s.connection.fatal_error = None;
    s.connection.stderr_tail.clear();
    s.connection.exit_code = None;
    s.connection.stdout_closed = false;
    s.connection.last_unknown_event = None;
    s.connection.feature_caps = FeatureCaps {
        terminal: true,
        git_write: true,
        workflow: true,
        browser_ext: true,
        auth: true,
        attachments: true,
    };
    s.bridge_lines_received = 196;
    s.bridge_events_received = 132;
    s.last_ack = None;
    s.last_error = None;
    s.last_result = None;

    s.perf_stats = demo_perf_stats();
    s.perf_samples = 64;

    s.set_projects(demo_projects());
    s.set_sessions(demo_sessions());
    populate_models(s);
    populate_files(s);
    populate_git(s);
    install_conversations(s);
}

fn demo_perf_stats() -> PerfStats {
    let page_size: u64 = 4096;
    let resident_pages: u64 = (143 * 1024 * 1024 + 368 * 1024) / page_size;
    PerfStats {
        ok: true,
        page_size,
        size_pages: 486_240,
        resident_pages,
        shared_pages: 18_432,
        text_pages: 9_216,
        lib_pages: 12_288,
        data_pages: 30_720,
        dt_pages: 0,
        vsize_bytes: 486_240 * page_size,
        rss_bytes: resident_pages * page_size,
        shared_bytes: 18_432 * page_size,
        sampled_at_ms: BASE_AT,
    }
}

fn demo_projects() -> Vec<ProjectSummary> {
    vec![
        project(
            PROJ_RUNE,
            "zcode-rune",
            WS_RUNE,
            0,
            true,
            6,
            BASE_AT - 60_000,
        ),
        project(
            PROJ_CONSOLE,
            "demo-web",
            WS_CONSOLE,
            1,
            false,
            2,
            BASE_AT - 300_000,
        ),
        project(
            PROJ_MODELS,
            "demo-docs",
            WS_MODELS,
            2,
            false,
            2,
            BASE_AT - 500_000,
        ),
    ]
}

fn project(
    id: &str,
    name: &str,
    path: &str,
    position: i64,
    pinned: bool,
    session_count: i64,
    updated_at: i64,
) -> ProjectSummary {
    ProjectSummary {
        id: id.to_string(),
        name: name.to_string(),
        name_overridden: false,
        host_id: "local".to_string(),
        roots: vec![ProjectRootInfo {
            root_path: path.to_string(),
            position: 0,
            is_primary: true,
        }],
        primary_root: Some(path.to_string()),
        primary_root_status: Some("ok".to_string()),
        pinned,
        deleted: false,
        position,
        created_at: BASE_AT - 86_400_000,
        updated_at,
        session_count,
        last_activity_at: Some(updated_at),
    }
}

fn demo_sessions() -> Vec<SessionSummary> {
    let mut billing = session(
        SID_CONSOLE_BILLING,
        PROJ_CONSOLE,
        WS_CONSOLE,
        "账本对账任务与缓存命中率分析",
        BASE_AT - 420_000,
        "completedSuccess",
        false,
        false,
    );
    billing.unread_at = Some(BASE_AT - 400_000);

    let docs = session(
        SID_DOCS,
        PROJ_RUNE,
        WS_RUNE,
        "README 与运行脚本整理",
        BASE_AT - 3_600_000,
        "completedSuccess",
        false,
        true,
    );

    vec![
        session(
            SID_UI,
            PROJ_RUNE,
            WS_RUNE,
            "富文本渲染：Markdown / Rust / LaTeX / Mermaid",
            BASE_AT - 60_000,
            "completedSuccess",
            true,
            false,
        ),
        session(
            SID_BRIDGE,
            PROJ_RUNE,
            WS_RUNE,
            "NDJSON 桥协议与权限回执",
            BASE_AT - 120_000,
            "running",
            false,
            false,
        ),
        session(
            SID_MEGA,
            PROJ_RUNE,
            WS_RUNE,
            "全链路评审：3200 行架构手册流式压测",
            BASE_AT - 180_000,
            "completedSuccess",
            false,
            false,
        ),
        session(
            SID_GIT,
            PROJ_RUNE,
            WS_RUNE,
            "Git diff 面板与文件树状态",
            BASE_AT - 240_000,
            "completedSuccess",
            false,
            false,
        ),
        session(
            SID_WORKFLOW,
            PROJ_RUNE,
            WS_RUNE,
            "发布前全链路验证（动态工作流）",
            WF_BASE + 4_280,
            "running",
            false,
            false,
        ),
        docs,
        session(
            SID_CONSOLE_FAILOVER,
            PROJ_CONSOLE,
            WS_CONSOLE,
            "推理路由 failover 排查",
            BASE_AT - 300_000,
            "completedSuccess",
            true,
            false,
        ),
        billing,
        session(
            SID_MODELS_PRICING,
            PROJ_MODELS,
            WS_MODELS,
            "补齐视频模型按秒分档定价",
            BASE_AT - 500_000,
            "completedSuccess",
            false,
            false,
        ),
        session(
            SID_MODELS_REVIEW,
            PROJ_MODELS,
            WS_MODELS,
            "PR 评审：reasoning effort 选项映射",
            BASE_AT - 640_000,
            "completedSuccess",
            false,
            false,
        ),
    ]
}

fn session(
    session_id: &str,
    project_id: &str,
    workspace_path: &str,
    title: &str,
    updated_at: i64,
    phase: &str,
    pinned: bool,
    archived: bool,
) -> SessionSummary {
    let status = match phase {
        "running" | "prewarming" => "running",
        "error" => "error",
        "completedSuccess" | "completedInterrupted" => "completed",
        _ => "idle",
    };
    SessionSummary {
        session_id: session_id.to_string(),
        project_id: Some(project_id.to_string()),
        host_id: "local".to_string(),
        workspace_path: workspace_path.to_string(),
        workspace_identity: Some(format!("local:{workspace_path}")),
        cwd: Some(workspace_path.to_string()),
        worktree_root: None,
        title: title.to_string(),
        title_overridden: false,
        created_at: updated_at - 1_800_000,
        updated_at,
        archived,
        pinned,
        unread_at: None,
        provider: Some("zai".to_string()),
        model: Some("glm-4.7".to_string()),
        thought_level: Some("high".to_string()),
        status: Some(status.to_string()),
        phase: Some(phase.to_string()),
        last_error: None,
    }
}

// ── Models / files / git ────────────────────────────────────────────────────

fn populate_models(s: &mut AppState) {
    let selection = ModelSelection::new("zai", "glm-4.7", Some("high".to_string()));
    s.models.apply_list(ModelsListResult {
        revision: 7,
        providers: vec![
            ModelProviderView {
                provider_id: "zai".to_string(),
                provider_name: Some("Z.ai".to_string()),
                template_id: Some("zai-api".to_string()),
                config: json!({
                    "api": { "type": "anthropic", "baseUrl": "https://api.z.ai/api/anthropic" },
                    "enabled": true
                }),
                models: vec![
                    model_option(
                        "glm-4.7",
                        &["low", "medium", "high"],
                        json!({
                            "enabled": true,
                            "optionSpecs": {
                                "reasoningLevel": { "values": ["low", "medium", "high"] }
                            }
                        }),
                    ),
                    model_option(
                        "glm-4.7-flash",
                        &["low", "medium", "high"],
                        json!({ "enabled": true }),
                    ),
                ],
            },
            ModelProviderView {
                provider_id: "deepseek".to_string(),
                provider_name: Some("DeepSeek".to_string()),
                template_id: Some("deepseek-api".to_string()),
                config: json!({
                    "api": { "type": "openai", "baseUrl": "https://api.deepseek.com/v1" },
                    "enabled": true
                }),
                models: vec![model_option(
                    "deepseek-v3",
                    &["low", "high", "max"],
                    json!({ "enabled": true }),
                )],
            },
        ],
        preferred_selection: Some(selection.clone()),
        effective_selection: Some(selection.clone()),
        selection_issue: None,
        default_selection: Some(selection.clone()),
    });
    s.models.set_active(selection);
    s.models.picker_open = false;
    s.models.reasoning_open = false;
}

fn model_option(model_id: &str, levels: &[&str], config: Value) -> ModelOptionView {
    ModelOptionView {
        model_id: model_id.to_string(),
        config,
        reasoning_levels: levels.iter().map(|l| (*l).to_string()).collect(),
    }
}

fn populate_files(s: &mut AppState) {
    s.files.current_path = Some(WS_RUNE.to_string());
    s.files.entries = vec![
        dir_entry("src", &abs("src")),
        dir_entry("docs", &abs("docs")),
        dir_entry("bridge", &abs("bridge")),
        dir_entry("scripts", &abs("scripts")),
        file_entry("Cargo.toml", &abs("Cargo.toml")),
        file_entry("README.md", &abs("README.md")),
        file_entry("rust-toolchain.toml", &abs("rust-toolchain.toml")),
    ];
    s.files.selected_path = Some(abs("src/theme.rs"));
    s.files.expanded_dirs.insert(abs("src"));
    s.files.expanded_dirs.insert(abs("docs"));
    s.files.show_hidden = false;
    s.files.loading = false;
    s.files.error = None;
    s.files.preview = Some(theme_rs_slice());
    s.files.preview_meta = Some(theme_rs_meta());
}

fn dir_entry(name: &str, path: &str) -> FileEntry {
    FileEntry {
        name: name.to_string(),
        path: path.to_string(),
        entry_type: "directory".to_string(),
        is_symbolic_link: Some(false),
    }
}

fn file_entry(name: &str, path: &str) -> FileEntry {
    FileEntry {
        name: name.to_string(),
        path: path.to_string(),
        entry_type: "file".to_string(),
        is_symbolic_link: Some(false),
    }
}

fn abs(rel: &str) -> String {
    format!("{WS_RUNE}/{rel}")
}

fn populate_git(s: &mut AppState) {
    let mut status = GitStatusResult::default();
    status.summary = json!({
        "workspacePath": WS_RUNE,
        "repoRoot": WS_RUNE,
        "workspaceInRepoPath": "",
        "autoRefreshWatchPaths": [],
        "branchName": "main",
        "trackingBranchName": "origin/main",
        "headRefType": "branch",
        "ahead": 2,
        "behind": 0,
        "isDirty": true,
        "isGitAvailable": true,
        "isRepository": true
    });
    status.unstaged = vec![
        change("src/theme.rs", "modified", "unstaged", 26, 0),
        change("src/ui/timeline.rs", "modified", "unstaged", 42, 6),
        change("src/scenes.rs", "modified", "unstaged", 214, 0),
    ];
    status.staged = vec![
        change("README.md", "modified", "staged", 12, 2),
        change("docs/ui-contract.md", "added", "staged", 28, 0),
    ];

    s.git.workspace_path = Some(WS_RUNE.to_string());
    s.git.apply_status(status);
    s.git.apply_diff(theme_rs_diff());
    s.git.changes_open = true;
    s.git.loading = false;
    s.git.error = None;
}

fn change(rel: &str, kind: &str, section: &str, added: i64, removed: i64) -> Value {
    json!({
        "path": abs(rel),
        "repoRelativePath": rel,
        "workspaceRelativePath": rel,
        "kind": kind,
        "section": section,
        "added": added,
        "removed": removed,
        "staged": section == "staged",
        "isStaged": section == "staged",
        "isUntracked": false,
        "isConflicted": false
    })
}

fn theme_rs_diff() -> GitDiffResult {
    GitDiffResult {
        path: "src/theme.rs".to_string(),
        availability: "patch".to_string(),
        patch: Some(THEME_DIFF.to_string()),
        before_content: Some(THEME_BEFORE.to_string()),
        after_content: Some(THEME_AFTER.to_string()),
        summary: Some("+26 -0".to_string()),
    }
}

fn theme_rs_slice() -> FileTextSlice {
    let content = THEME_RS_PREVIEW.to_string();
    let len = content.len() as u64;
    FileTextSlice {
        path: abs("src/theme.rs"),
        content,
        offset: 0,
        bytes_read: len,
        total_bytes: len,
        truncated: false,
        is_binary: false,
    }
}

fn theme_rs_meta() -> FilePreviewMeta {
    FilePreviewMeta {
        local_path: None,
        mime_type: Some("text/x-rust".to_string()),
        preview_kind: Some("text".to_string()),
        base64: None,
    }
}

fn populate_branches(s: &mut AppState) {
    s.git.apply_branches(GitBranchesResult {
        current: Some("main".to_string()),
        branches: vec![
            GitBranchInfo {
                name: "main".to_string(),
                current: true,
                upstream: Some("origin/main".to_string()),
                ahead: Some(2),
                behind: Some(0),
            },
            GitBranchInfo {
                name: "feat/terminal".to_string(),
                current: false,
                upstream: Some("origin/feat/terminal".to_string()),
                ahead: Some(1),
                behind: Some(0),
            },
            GitBranchInfo {
                name: "fix/ime".to_string(),
                current: false,
                upstream: None,
                ahead: None,
                behind: None,
            },
        ],
    });
    s.git.branches_loading = false;
}

fn example_text_attachment() -> Attachment {
    Attachment {
        path: abs("src/terminal.rs"),
        name: "terminal.rs".to_string(),
        kind: Some("text".to_string()),
        mime_type: Some("text/plain".to_string()),
        size_bytes: Some(12_233),
    }
}

fn demo_browser_ext() -> BrowserExtStatus {
    BrowserExtStatus {
        running: true,
        port: Some(47821),
        host: Some("127.0.0.1".to_string()),
        connected: true,
        extension_version: Some("0.5.1".to_string()),
        extension_path: Some(abs("extension/chrome")),
        generation: 3,
        tabs: vec![
            BrowserExtTab {
                id: 101,
                window_id: Some(1),
                title: "ZCode Console · Inference".to_string(),
                url: "https://console.opencode.ai/workspace/default/inference".to_string(),
                active: true,
                attached: Some(true),
            },
            BrowserExtTab {
                id: 102,
                window_id: Some(1),
                title: "GitHub · anomalyco/zcode-rune".to_string(),
                url: "https://github.com/anomalyco/zcode-rune".to_string(),
                active: false,
                attached: Some(false),
            },
        ],
        error: None,
    }
}

fn demo_auth_status() -> AuthStatusResult {
    AuthStatusResult {
        authenticated: true,
        provider: Some("zai".to_string()),
        account_label: Some("demo@z.ai".to_string()),
        login_url: "https://z.ai/login".to_string(),
        mode: "demo".to_string(),
    }
}

fn populate_terminals(s: &mut AppState) {
    s.terminal = Default::default();
    s.terminal
        .create_local("term_bash", "bash", "/bin/bash", WS_RUNE, 88, 24);
    if let Some(tab) = s.terminal.tab_mut("term_bash") {
        tab.push_output(&bash_terminal_log());
        tab.history = vec!["git status".to_string(), "cargo test --offline".to_string()];
        tab.history_idx = None;
    }
    s.terminal
        .create_local("term_cargo", "cargo", "/bin/bash", WS_RUNE, 88, 24);
    if let Some(tab) = s.terminal.tab_mut("term_cargo") {
        tab.push_output(&cargo_terminal_log());
        tab.history = vec!["cargo check --offline".to_string()];
        tab.history_idx = None;
    }
    s.terminal.select("term_bash");
}

fn bash_terminal_log() -> String {
    [
        "\x1b[1;32mdev@zcode-rune\x1b[0m:\x1b[1;34m~/zcode-rune\x1b[0m$ git status --short --branch",
        "## \x1b[36mmain\x1b[0m...origin/main [ahead 2]",
        "\x1b[32mM  README.md\x1b[0m",
        "\x1b[32mA  docs/ui-contract.md\x1b[0m",
        " \x1b[31mM src/theme.rs\x1b[0m",
        " \x1b[31mM src/ui/timeline.rs\x1b[0m",
        " \x1b[31mM src/scenes.rs\x1b[0m",
        "",
        "\x1b[1;32mdev@zcode-rune\x1b[0m:\x1b[1;34m~/zcode-rune\x1b[0m$ cargo test --offline",
        "   \x1b[1;34mCompiling\x1b[0m zcode-rune v0.1.0 (/workspace/zcode-rune)",
        "    \x1b[1;34mFinished\x1b[0m `test` profile [unoptimized + debuginfo] target(s) in 2.84s",
        "     \x1b[1;34mRunning\x1b[0m unittests src/main.rs (target/debug/deps/zcode-rune-7f3c2a1b9e4d)",
        "",
        "running 5 tests",
        "test markdown_ext::tests::footnotes_and_code_comments_preserve_code_and_clean_text ... \x1b[32mok\x1b[0m",
        "test persist::tests::persist_settings_round_trip_is_atomic ... \x1b[32mok\x1b[0m",
        "test protocol::tests::params_omit_none_fields ... \x1b[32mok\x1b[0m",
        "test state::tests::v4_snapshot_delta_reducer_applies_patches_and_resets ... \x1b[32mok\x1b[0m",
        "test terminal::tests::terminal_normalizes_ansi_cr_and_clear_screen ... \x1b[32mok\x1b[0m",
        "",
        "test result: \x1b[1;32mok\x1b[0m. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.42s",
        "",
        "\x1b[1;32mdev@zcode-rune\x1b[0m:\x1b[1;34m~/zcode-rune\x1b[0m$ ",
    ]
    .join("\r\n")
}

fn cargo_terminal_log() -> String {
    [
        "\x1b[1;32mdev@zcode-rune\x1b[0m:\x1b[1;34m~/zcode-rune\x1b[0m$ cargo check --offline",
        "    \x1b[1;34mChecking\x1b[0m zcode-rune v0.1.0 (/workspace/zcode-rune)",
        "    \x1b[1;34mFinished\x1b[0m `dev` profile [unoptimized + debuginfo] target(s) in 1.96s",
        "\x1b[1;32mdev@zcode-rune\x1b[0m:\x1b[1;34m~/zcode-rune\x1b[0m$ ",
    ]
    .join("\r\n")
}

// ── Conversations ───────────────────────────────────────────────────────────

fn install_conversations(s: &mut AppState) {
    if let Some(summary) = s.session_by_id(SID_UI).cloned() {
        add_conversation(s, &summary, "completedSuccess", 6, rich_rows(), Vec::new());
    }
    if let Some(summary) = s.session_by_id(SID_BRIDGE).cloned() {
        add_conversation(
            s,
            &summary,
            "running",
            3,
            permission_rows(),
            vec![permission_interaction()],
        );
    }
    if let Some(summary) = s.session_by_id(SID_MEGA).cloned() {
        add_conversation(s, &summary, "completedSuccess", 8, mega_rows(), Vec::new());
    }
    if let Some(summary) = s.session_by_id(SID_GIT).cloned() {
        add_conversation(s, &summary, "completedSuccess", 5, git_rows(), Vec::new());
    }
    if let Some(summary) = s.session_by_id(SID_WORKFLOW).cloned() {
        add_conversation(s, &summary, "running", 2, workflow_rows(), Vec::new());
        if let Some(conv) = s.conversations.get_mut(SID_WORKFLOW) {
            if let Some(snap) = conv.snapshot.as_mut() {
                snap.background_works = vec![json!({
                    "workId": "wf_run_01",
                    "kind": "workflow",
                    "title": "发布前全链路验证",
                    "status": "running",
                    "startedAt": WF_BASE
                })];
            }
        }
    }
}

fn add_conversation(
    s: &mut AppState,
    summary: &SessionSummary,
    phase: &str,
    revision: i64,
    rows: Vec<ConversationRow>,
    pending: Vec<PendingInteraction>,
) {
    let total = rows.len() as i64;
    let first_row_id = rows.first().map(|r| r.row_id);
    let pending_count = pending.len() as i64;
    let mut snap = ConversationSnapshot::default();
    snap.session_id = summary.session_id.clone();
    snap.log_epoch = "epoch_scene_1".to_string();
    snap.seq = total + 4;
    snap.revision = revision;
    snap.control = snapshot_control(phase);
    snap.meta = SessionMeta {
        title: summary.title.clone(),
        title_source: "generated".to_string(),
    };
    snap.config = SessionConfigState {
        provider: "zai".to_string(),
        model: "glm-4.7".to_string(),
        thought: "high".to_string(),
        thought_levels: vec!["low".to_string(), "medium".to_string(), "high".to_string()],
        followup_mode: "queue".to_string(),
        mode: "build".to_string(),
        model_selection: Some(ModelSelection::new(
            "zai",
            "glm-4.7",
            Some("high".to_string()),
        )),
        plan_enabled: Some(false),
        permission_grant: None,
        plan_transition: None,
    };
    snap.availability = json!({ "canSend": true });
    snap.input_routing = json!({ "mode": "enqueue" });
    snap.queue = json!({ "items": [], "autoDrain": true });
    snap.usage = usage_state();
    snap.pending_interactions = pending;
    snap.rows = RowsWindow {
        window: rows,
        total_count: total,
        first_row_id,
        has_more: false,
    };

    let ev = SessionSnapshotEvent {
        session_id: summary.session_id.clone(),
        workspace_path: summary.workspace_path.clone(),
        workspace_identity: summary.workspace_identity.clone(),
        subscription_id: format!("sub_{}", summary.session_id),
        topic: format!("session.{}", summary.session_id),
        log_epoch: snap.log_epoch.clone(),
        from_seq: 0,
        to_seq: snap.seq,
        sent_at: BASE_AT,
        snapshot: snap,
    };

    let mut conv = ConversationState::default();
    conv.apply_snapshot(&ev);
    conv.status = Some(status_event(
        summary,
        phase,
        revision,
        if pending_count > 0 {
            Some((pending_count, 0))
        } else {
            None
        },
    ));
    s.conversations.insert(summary.session_id.clone(), conv);
}

fn snapshot_control(phase: &str) -> SessionControl {
    let running = matches!(phase, "running" | "prewarming");
    SessionControl {
        phase: phase.to_string(),
        session_ended: matches!(phase, "completedSuccess" | "completedInterrupted" | "error"),
        can_stop: running,
        stop_state: if phase == "running" {
            "stoppable".to_string()
        } else {
            "idle".to_string()
        },
        stop_target_kind: "assistant".to_string(),
        active_works: if phase == "running" {
            vec![json!({ "kind": "primaryTurn", "startedAt": BASE_AT - 120_000 })]
        } else {
            Vec::new()
        },
        last_error: None,
        api_retry: None,
    }
}

fn status_event(
    summary: &SessionSummary,
    phase: &str,
    revision: i64,
    pending: Option<(i64, i64)>,
) -> SessionStatusEvent {
    let running = matches!(phase, "running" | "prewarming");
    SessionStatusEvent {
        session_id: summary.session_id.clone(),
        workspace_path: summary.workspace_path.clone(),
        workspace_identity: summary.workspace_identity.clone(),
        subscription_id: format!("sub_{}", summary.session_id),
        revision,
        phase: phase.to_string(),
        session_ended: matches!(phase, "completedSuccess" | "completedInterrupted" | "error"),
        can_stop: running,
        stop_state: if phase == "running" {
            "stoppable".to_string()
        } else {
            "idle".to_string()
        },
        stop_target_kind: "assistant".to_string(),
        active_work_count: if running { 1 } else { 0 },
        has_background_work: false,
        title: summary.title.clone(),
        title_source: "generated".to_string(),
        provider: "zai".to_string(),
        model: "glm-4.7".to_string(),
        thought: "high".to_string(),
        mode: "build".to_string(),
        last_error: None,
        pending_interaction: pending.map(|(permission_count, user_input_count)| {
            PendingInteractionCounts {
                permission_count,
                user_input_count,
            }
        }),
    }
}

fn usage_state() -> UsageState {
    UsageState {
        context_window: Some(ContextWindowUsage {
            used_tokens: Some(18_420),
            max_tokens: Some(200_000),
            auto_compact_threshold_tokens: Some(160_000),
            ..Default::default()
        }),
        cumulative: Some(CumulativeUsage {
            input_tokens: Some(24_800),
            output_tokens: Some(6_340),
            cache_read_tokens: Some(14_200),
            cache_write_tokens: Some(0),
            ..Default::default()
        }),
        ..Default::default()
    }
}

// ── Row builders ────────────────────────────────────────────────────────────

fn row_base(row_id: i64, turn_id: &str, kind: &str, created_at: i64) -> ConversationRow {
    ConversationRow {
        row_id,
        turn_id: turn_id.to_string(),
        created_at,
        created_at_seq: row_id,
        kind: kind.to_string(),
        ..Default::default()
    }
}

fn turn_header_row(row_id: i64, turn_id: &str, at: i64, state: &str) -> ConversationRow {
    ConversationRow {
        origin: Some("userInput".to_string()),
        execution_kind: Some("agent".to_string()),
        state: Some(state.to_string()),
        started_at: Some(at),
        ended_at: if state == "running" {
            None
        } else {
            Some(at + 3_200)
        },
        ..row_base(row_id, turn_id, "turnHeader", at)
    }
}

fn user_input_row(row_id: i64, turn_id: &str, at: i64, text: &str) -> ConversationRow {
    ConversationRow {
        origin: Some("realUser".to_string()),
        input_kind: Some("sendText".to_string()),
        text: Some(text.to_string()),
        source_command_id: Some(format!("cmd_scene_{row_id}")),
        ..row_base(row_id, turn_id, "userInput", at)
    }
}

fn reasoning_row(
    row_id: i64,
    turn_id: &str,
    at: i64,
    text: &str,
    duration_ms: i64,
    response_id: &str,
) -> ConversationRow {
    ConversationRow {
        text: Some(text.to_string()),
        state: Some("complete".to_string()),
        duration_ms: Some(duration_ms),
        assistant_response_id: Some(response_id.to_string()),
        ..row_base(row_id, turn_id, "reasoning", at)
    }
}

#[allow(clippy::too_many_arguments)]
fn tool_call_row(
    row_id: i64,
    turn_id: &str,
    at: i64,
    tool_name: &str,
    tool_call_id: &str,
    status: &str,
    response_id: &str,
    input: Value,
    output: Option<Value>,
) -> ConversationRow {
    let input_text = serde_json::to_string(&input).unwrap_or_default();
    let done = status == "success";
    ConversationRow {
        tool_call_id: Some(tool_call_id.to_string()),
        tool_name: Some(tool_name.to_string()),
        status: Some(status.to_string()),
        input_text: Some(input_text),
        input: Some(input),
        output,
        started_at: Some(at),
        ended_at: if done { Some(at + 640) } else { None },
        duration_ms: if done { Some(640) } else { None },
        assistant_response_id: Some(response_id.to_string()),
        ..row_base(row_id, turn_id, "toolCall", at)
    }
}

fn assistant_text_row(
    row_id: i64,
    turn_id: &str,
    at: i64,
    text: &str,
    response_id: &str,
) -> ConversationRow {
    ConversationRow {
        text: Some(text.to_string()),
        state: Some("complete".to_string()),
        assistant_response_id: Some(response_id.to_string()),
        ..row_base(row_id, turn_id, "assistantText", at)
    }
}

fn bash_output(text: &str) -> Value {
    json!({
        "output": text,
        "display": { "kind": "bash_output", "output": text }
    })
}

fn read_output(summary: &str, path: &str, lines: i64) -> Value {
    json!({
        "output": summary,
        "display": { "kind": "file_read", "path": path, "lines": lines, "output": summary }
    })
}

fn grep_output(summary: &str) -> Value {
    json!({
        "output": summary,
        "display": { "kind": "grep_output", "output": summary }
    })
}

// ── Rich conversation (dark / light / preview) ──────────────────────────────

fn rich_rows() -> Vec<ConversationRow> {
    let t0 = BASE_AT - 900_000;
    let t1 = BASE_AT - 840_000;
    let mut rows = Vec::with_capacity(11);

    rows.push(turn_header_row(1, "turn_rich_1", t0, "completedSuccess"));
    rows.push(user_input_row(
        2,
        "turn_rich_1",
        t0 + 10,
        "请展示 Markdown 标题、列表、引用、表格、脚注、Rust 代码块、行内与块级 LaTeX，以及 Mermaid 时序图。",
    ));
    rows.push(reasoning_row(
        3,
        "turn_rich_1",
        t0 + 20,
        "先核对 design-spec.md 的排版约束，再组织一份可直接用于无头截图的富文本样例：\n1. 代码块使用 rust 语言标记，保留类型与实现。\n2. 行内公式与块级公式分别覆盖 $...$ 与 $$...$$。\n3. Mermaid 使用时序图验证节点与连线布局。\n4. 表格、引用、列表与脚注放在同一段落流中检查行高。",
        1_280,
        "resp_rich_1",
    ));
    rows.push(tool_call_row(
        4,
        "turn_rich_1",
        t0 + 40,
        "read_file",
        "call_rich_read_spec",
        "success",
        "resp_rich_1",
        json!({ "path": "/workspace/zcode-rune/docs/design-spec.md" }),
        Some(read_output(
            "Read design-spec.md · 771 lines (82 KB)",
            "/workspace/zcode-rune/docs/design-spec.md",
            771,
        )),
    ));
    rows.push(tool_call_row(
        5,
        "turn_rich_1",
        t0 + 60,
        "bash",
        "call_rich_bash_check",
        "success",
        "resp_rich_1",
        json!({ "command": "cargo check --offline", "cwd": "/workspace/zcode-rune" }),
        Some(bash_output(
            "Finished `dev` profile [unoptimized + debuginfo] target(s) in 1.48s",
        )),
    ));
    rows.push(assistant_text_row(
        6,
        "turn_rich_1",
        t0 + 900,
        rich_turn_one_text(),
        "resp_rich_2",
    ));

    rows.push(turn_header_row(7, "turn_rich_2", t1, "completedSuccess"));
    rows.push(user_input_row(
        8,
        "turn_rich_2",
        t1 + 10,
        "如果对话有 3200 行，如何保持滚动与输入框在 60fps？请给出一张流程图和关键公式。",
    ));
    rows.push(reasoning_row(
        9,
        "turn_rich_2",
        t1 + 20,
        "3200 行压测会话需要把渲染开销控制在 16.6ms 帧预算内：只挂载视口附近的行，缓存 Markdown 解析与行高，收起的 thinking / tool 不参与布局。",
        940,
        "resp_rich_3",
    ));
    rows.push(tool_call_row(
        10,
        "turn_rich_2",
        t1 + 40,
        "grep",
        "call_rich_grep_virtual",
        "success",
        "resp_rich_3",
        json!({
            "pattern": "virtual|line_height|row_height",
            "path": "/workspace/rune/crates/rune-kit"
        }),
        Some(grep_output("9 matches in 3 files")),
    ));
    rows.push(assistant_text_row(
        11,
        "turn_rich_2",
        t1 + 900,
        rich_turn_two_text(),
        "resp_rich_4",
    ));

    rows
}

fn rich_turn_one_text() -> &'static str {
    r##"## 富文本渲染检查

下面覆盖标题、强调、列表、引用、表格、代码块、数学公式与 Mermaid 图，全部由本地对话快照驱动。

::code-comment{title="对话列宽约束" body="正文保持可读行长，消息内容列上限 768px，两侧留白 16px。" file="src/theme.rs" start=1 end=12 priority=1}

> 无头截图固定主题、语言与数据，不依赖网络或系统时间。

### Rust 代码块

```rust
#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub background: Color,
    pub foreground: Color,
}

impl Tokens {
    pub fn contrast_ratio(&self) -> f32 {
        let l1 = luminance(self.foreground);
        let l2 = luminance(self.background);
        (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
    }
}
```

### 数学公式

行内公式：消息列宽度上限 $w_{\max} = 768\text{px}$，两侧留白 $s = 16\text{px}$。

$$
\text{width}_{\text{bubble}} = \min\left(576,\; w_{\text{conversation}} - 2s\right)
$$

### Mermaid 时序

```mermaid
sequenceDiagram
    participant U as 用户
    participant R as Rune UI
    participant B as Bridge
    U->>R: 发送消息
    R->>B: session.send
    B-->>R: session.delta
    R-->>U: 流式渲染
```

| 组件 | 字号 | 行高 |
| --- | --- | --- |
| 正文 | 14px | 21px |
| 代码 | 13px | 20px |
| 说明 | 12px | 18px |

- 支持 **粗体**、*斜体*、`行内代码` 与 [链接](https://example.com)
- 列表项采用 1.5 倍行高，段落间距 20px[^1]

[^1]: 脚注同样由 Markdown 渲染器处理。
"##
}

fn rich_turn_two_text() -> &'static str {
    r##"### 3200 行对话的渲染管线

- **虚拟列表**：只挂载视口内约 12 行，滚动时按行高前缀和定位。
- **行高缓存**：Markdown 分块解析结果按 `rowId` 缓存，增量 delta 只失效对应行。
- **稳定分块**：思考与工具调用默认收起，避免长文本触发整列重排。

```mermaid
flowchart LR
    A[session.delta] --> B[行归约]
    B --> C[Markdown 分块解析]
    C --> D[行高缓存]
    D --> E[虚拟列表挂载]
    E --> F[增量绘制]
```

帧预算公式：

$$
T_{\text{frame}} = T_{\text{layout}} + T_{\text{paint}} + T_{\text{input}} \le 16.6\text{ms}
$$

| 场景 | 规模 | 目标帧时间 |
| --- | --- | --- |
| 普通对话 | 11 行消息 | < 4 ms |
| 压测会话 | 238 行 / 3,240+ 文本行 | < 12 ms |
"##
}

// ── Permission conversation ─────────────────────────────────────────────────

fn permission_interaction() -> PendingInteraction {
    PendingInteraction {
        interaction_id: "int_rune_1".to_string(),
        kind: "permission".to_string(),
        anchor_row_id: Some(4),
        created_at: BASE_AT - 120_000 + 900,
        auto_resolution: None,
        payload: json!({
            "kind": "permission",
            "toolCallId": "call_bridge_bash_1",
            "toolName": "bash",
            "summary": "运行桥协议测试：pnpm --filter @zcode/rune-bridge test",
            "detail": {
                "command": "pnpm --filter @zcode/rune-bridge test",
                "cwd": "/workspace/zcode-rune"
            },
            "freeText": true,
            "options": [
                { "optionId": "allow", "label": "允许一次", "kind": "allowOnce" },
                { "optionId": "allowAlways", "label": "始终允许", "kind": "allowAlways" },
                { "optionId": "deny", "label": "拒绝", "kind": "deny" }
            ]
        }),
        extra: Default::default(),
    }
}

fn permission_rows() -> Vec<ConversationRow> {
    let t = BASE_AT - 120_000;
    let cmd = json!({
        "command": "pnpm --filter @zcode/rune-bridge test",
        "cwd": "/workspace/zcode-rune"
    });
    let mut pending_tool = tool_call_row(
        4,
        "turn_bridge_1",
        t + 40,
        "bash",
        "call_bridge_bash_1",
        "pendingApproval",
        "resp_bridge_1",
        cmd,
        None,
    );
    pending_tool.approval_interaction_id = Some("int_rune_1".to_string());

    vec![
        turn_header_row(1, "turn_bridge_1", t, "running"),
        user_input_row(
            2,
            "turn_bridge_1",
            t + 10,
            "请实现 NDJSON 桥的权限回执流程，并在测试通过后汇报结果。",
        ),
        reasoning_row(
            3,
            "turn_bridge_1",
            t + 20,
            "先核对协议：subscribe ACK 先于 snapshot；权限请求必须等 replyPermission 后再续跑 bash 工具。\n同时确认 pendingInteractions 与 session.permission 事件保持幂等。",
            820,
            "resp_bridge_1",
        ),
        pending_tool,
    ]
}

// ── Git conversation ────────────────────────────────────────────────────────

fn git_rows() -> Vec<ConversationRow> {
    let t = BASE_AT - 240_000;
    vec![
        turn_header_row(1, "turn_git_1", t, "completedSuccess"),
        user_input_row(
            2,
            "turn_git_1",
            t + 10,
            "检查 docs/bridge-protocol.md 与 src/theme.rs 的改动并汇总 Git 状态。",
        ),
        reasoning_row(
            3,
            "turn_git_1",
            t + 20,
            "先看 git status，再读取未暂存文件的 diff 与 README 的暂存变更。",
            540,
            "resp_git_1",
        ),
        tool_call_row(
            4,
            "turn_git_1",
            t + 40,
            "bash",
            "call_git_status",
            "success",
            "resp_git_1",
            json!({ "command": "git status --short", "cwd": WS_RUNE }),
            Some(bash_output(
                " M src/theme.rs\n M src/ui/timeline.rs\n M src/scenes.rs\nM  README.md\nA  docs/ui-contract.md",
            )),
        ),
        tool_call_row(
            5,
            "turn_git_1",
            t + 60,
            "read_file",
            "call_git_diff_theme",
            "success",
            "resp_git_1",
            json!({ "path": "src/theme.rs" }),
            Some(json!({
                "output": "18 additions, 4 deletions",
                "display": {
                    "kind": "file_diff",
                    "path": "src/theme.rs",
                    "additions": 18,
                    "deletions": 4,
                    "patch": THEME_DIFF
                }
            })),
        ),
        assistant_text_row(6, "turn_git_1", t + 900, git_summary_text(), "resp_git_2"),
    ]
}

fn git_summary_text() -> &'static str {
    r##"## Git 状态汇总

当前分支 `main`，工作区有 5 个文件发生变化：

| 文件 | 状态 | 变更 |
| --- | --- | --- |
| src/theme.rs | unstaged modified | +26 / -0 |
| src/ui/timeline.rs | unstaged modified | +42 / -6 |
| src/scenes.rs | unstaged modified | +214 / -0 |
| README.md | staged modified | +12 / -2 |
| docs/ui-contract.md | staged added | +28 / -0 |

```text
 M src/theme.rs
 M src/ui/timeline.rs
 M src/scenes.rs
M  README.md
A  docs/ui-contract.md
```

> 建议先审查 `src/theme.rs` 的 token 变更，再提交 README 与契约文档。
"##
}

// ── Workflow conversation ───────────────────────────────────────────────────

fn workflow_launch_meta() -> Value {
    json!({
        "runId": "wf_run_01",
        "toolCallId": "launch_wf_01",
        "name": "发布前全链路验证",
        "scope": "project",
        "path": "/workspace/zcode-rune/.zcode/workflows/release-verify.md",
        "args": { "profile": "release", "checks": ["build", "protocol", "desktop"] },
        "description": "并行执行构建、协议兼容与桌面端回归检查"
    })
}

fn workflow_rows() -> Vec<ConversationRow> {
    let mut header = turn_header_row(1, "turn_workflow_1", WF_BASE, "running");
    header.origin = Some("workflowLaunch".to_string());
    header.execution_kind = Some("controlOnly".to_string());
    header
        .extra
        .insert("workflowLaunch".to_string(), workflow_launch_meta());

    let mut input = user_input_row(
        2,
        "turn_workflow_1",
        WF_BASE + 10,
        "运行工作流：发布前全链路验证",
    );
    input.origin = Some("workflowLaunch".to_string());
    input.input_origin = Some("desktop".to_string());
    input.source_command_id = Some("cmd_demo_workflow".to_string());
    input
        .extra
        .insert("workflowLaunch".to_string(), workflow_launch_meta());

    let mut text = assistant_text_row(
        3,
        "turn_workflow_1",
        WF_BASE + 20,
        workflow_launch_text(),
        "resp_workflow_1",
    );
    text.state = Some("complete".to_string());

    vec![header, input, text]
}

fn workflow_launch_text() -> &'static str {
    r##"动态工作流已启动（`wf_run_01`），正在并行执行 Rust 构建检查与桥协议回归；n5 等待 n3，n6 汇总全部节点。

- 当前运行：wf_run_01 · running
- 节点：7 个（2 read / 3 run / 2 synthesis）
- 并行分支：n3、n4 均依赖 n2"##
}

fn demo_workflow_run() -> WorkflowRun {
    WorkflowRun {
        id: "wf_run_01".to_string(),
        session_id: SID_WORKFLOW.to_string(),
        title: "发布前全链路验证".to_string(),
        status: "running".to_string(),
        started_at: WF_BASE,
        finished_at: None,
        duration_ms: Some(4_280),
        summary: Some("正在并行检查构建与协议兼容".to_string()),
        nodes: vec![
            workflow_node(
                "n1",
                "扫描改动文件",
                "world-read",
                "completed",
                &[],
                Some(WF_BASE),
                Some(320),
                "共发现 14 个受影响模块",
                "src/ui/preview.rs, bridge/src/demo.mjs, docs/phase2-contract.md, src/protocol.rs ...",
                None,
            ),
            workflow_node(
                "n2",
                "读取桥协议与工作流契约",
                "world-read",
                "completed",
                &["n1"],
                Some(WF_BASE + 340),
                Some(420),
                "解析 113 行 Phase 2 契约与 8 个事件",
                "docs/phase2-contract.md: terminal / git.write / workflow / browserExt / auth / attachments",
                None,
            ),
            workflow_node(
                "n3",
                "并行检查 Rust 构建",
                "world-run",
                "running",
                &["n2"],
                Some(WF_BASE + 800),
                Some(3_480),
                "cargo check 正在检查 zcode-rune",
                "cargo check --offline: 72/89 crates checked; target/debug 缓存命中 61%",
                None,
            ),
            workflow_node(
                "n4",
                "并行检查桥协议回归",
                "world-run",
                "completed",
                &["n2"],
                Some(WF_BASE + 800),
                Some(2_150),
                "37 个桥回归用例通过",
                "node bridge/test-demo.mjs → demo bridge test groups passed (phase2 additions included)",
                None,
            ),
            workflow_node(
                "n5",
                "桌面端截图对比",
                "world-run",
                "failed",
                &["n3"],
                Some(WF_BASE + 4_300),
                Some(2_180),
                "等待构建产物超时",
                "exit code 124: cargo build exceeded 180s window while n3 was still running",
                Some("workflow.timeout: node n3 did not settle within 180s"),
            ),
            workflow_node(
                "n6",
                "汇总验证结果",
                "synthesis",
                "pending",
                &["n3", "n4", "n5"],
                None,
                Some(0),
                "等待并行检查与截图节点完成",
                "requires n3, n4, n5 before synthesis can start",
                None,
            ),
            workflow_node(
                "n7",
                "生成发布建议",
                "synthesis",
                "blocked",
                &["n6"],
                None,
                Some(0),
                "等待汇总节点输出",
                "blocked by n6",
                None,
            ),
        ],
        extra: Default::default(),
    }
}

#[allow(clippy::too_many_arguments)]
fn workflow_node(
    id: &str,
    label: &str,
    kind: &str,
    status: &str,
    depends_on: &[&str],
    started_at: Option<i64>,
    duration_ms: Option<i64>,
    summary: &str,
    detail: &str,
    error: Option<&str>,
) -> WorkflowRunNode {
    WorkflowRunNode {
        id: id.to_string(),
        label: label.to_string(),
        kind: kind.to_string(),
        status: status.to_string(),
        depends_on: depends_on.iter().map(|s| (*s).to_string()).collect(),
        started_at,
        duration_ms,
        summary: Some(summary.to_string()),
        detail: Some(detail.to_string()),
        error: error.map(|value| value.to_string()),
        extra: Default::default(),
    }
}

// ── Mega conversation (238 rows, 3,240+ text lines) ─────────────────────────

fn mega_rows() -> Vec<ConversationRow> {
    let mut rows: Vec<ConversationRow> = Vec::with_capacity(MEGA_TURNS * 7);
    let mut row_id: i64 = 0;
    for turn in 0..MEGA_TURNS {
        let turn_id = format!("turn_mega_{turn:02}");
        let topic = MEGA_TOPICS[turn % MEGA_TOPICS.len()];
        let at = BASE_AT - 3_600_000 + (turn as i64) * 60_000;
        let r1 = turn as i64 % 5;

        row_id += 1;
        rows.push(turn_header_row(row_id, &turn_id, at, "completedSuccess"));
        row_id += 1;
        rows.push(user_input_row(
            row_id,
            &turn_id,
            at + 10,
            &format!(
                "第 {} 轮：请继续生成架构评审手册的第 {} 章「{}」，覆盖协议、并发、性能、测试与风险。",
                turn + 1,
                turn + 1,
                topic
            ),
        ));
        row_id += 1;
        rows.push(reasoning_row(
            row_id,
            &turn_id,
            at + 20,
            &mega_reasoning_text(turn, topic),
            1_400 + r1 * 220,
            &format!("resp_mega_{turn}_1"),
        ));
        row_id += 1;
        rows.push(tool_call_row(
            row_id,
            &turn_id,
            at + 30,
            "read_file",
            &format!("call_mega_{turn}_read"),
            "success",
            &format!("resp_mega_{turn}_1"),
            json!({ "path": "/workspace/zcode-rune/src/state.rs" }),
            Some(read_output(
                "Read state.rs · 2393 lines (92 KB)",
                "/workspace/zcode-rune/src/state.rs",
                2393,
            )),
        ));
        row_id += 1;
        rows.push(tool_call_row(
            row_id,
            &turn_id,
            at + 32,
            "grep",
            &format!("call_mega_{turn}_grep"),
            "success",
            &format!("resp_mega_{turn}_1"),
            json!({
                "pattern": "session.delta|row.appended|pendingInteractions",
                "path": "/workspace/zcode-rune/src"
            }),
            Some(grep_output(&format!("{} matches in 4 files", 12 + turn))),
        ));
        row_id += 1;
        rows.push(tool_call_row(
            row_id,
            &turn_id,
            at + 34,
            "bash",
            &format!("call_mega_{turn}_bash"),
            "success",
            &format!("resp_mega_{turn}_1"),
            json!({
                "command": format!("cargo test --offline unit::turn_{:02}", turn + 1),
                "cwd": "/workspace/zcode-rune"
            }),
            Some(bash_output(&format!(
                "test result: ok. {} passed; 0 failed; 0 ignored",
                12 + turn
            ))),
        ));
        row_id += 1;
        rows.push(assistant_text_row(
            row_id,
            &turn_id,
            at + 900,
            &mega_assistant_text(turn, topic),
            &format!("resp_mega_{turn}_2"),
        ));
    }
    rows
}

const MEGA_TOPICS: [&str; 8] = [
    "传输层与协议边界",
    "会话状态归约与增量同步",
    "虚拟列表与行高缓存",
    "并发工具调用的顺序保证",
    "权限审批与幂等回执",
    "主题令牌与 1:1 视觉还原",
    "无头渲染与帧时间基线",
    "故障注入与回放一致性",
];

fn mega_reasoning_text(turn: usize, topic: &str) -> String {
    format!(
        "正在审阅第 {} 章「{}」：\n1. 核对 session.snapshot 与 session.delta 的 seq 单调性，避免重复归约。\n2. 检查 rows.window 按 rowId 升序插入，保持虚拟列表 key 稳定。\n3. 评估同一帧内并发 toolCall 的分组渲染与详情展开隔离。\n4. 记录性能基线：238 行消息下的布局、绘制与滚动重绘耗时。\n5. 输出结论前复核风险清单与回归检查项。",
        turn + 1,
        topic
    )
}

fn mega_assistant_text(turn: usize, topic: &str) -> String {
    let n = turn + 1;
    let mut l: Vec<String> = Vec::with_capacity(140);
    l.push(format!("## 第 {n} 章 · {topic}"));
    l.push(String::new());
    l.push(format!(
        "本章聚焦「{topic}」在 ZCode Rune 客户端里的落地方式。评审对象是完整对话链路：Node 桥通过 NDJSON 发送 session.snapshot 与 session.delta，Rune UI 在本地归约为 ConversationRow 并渲染为时间线。"
    ));
    l.push(String::new());
    l.push(format!(
        "本章的基线快照固定为 3 个项目、9 个会话、238 行压测消息与 3,240 行以上文本；第 {n} 轮只读检查不依赖网络与系统时间。"
    ));
    l.push(String::new());
    l.push(
        "> 评审结论必须同时给出可复现步骤、观测指标与回滚路径；未验证的推断不得写成事实。"
            .to_string(),
    );
    l.push(String::new());
    l.push("### 协议与数据流".to_string());
    l.push(String::new());
    l.push(
        "- 请求按 `id + method + params` 编码，响应按 `id` 关联并区分 result / error。".to_string(),
    );
    l.push("- 事件以 `event + params` 编码，stdout 只允许一行一个 JSON 帧。".to_string());
    l.push(
        "- `subscribe` ACK 先于 snapshot；delta 的 `fromSeq` 必须与本地 `seq` 连续。".to_string(),
    );
    l.push(
        "- `row.appended`、`row.upserted`、`row.delta`、`state.updated` 按数组顺序归约。"
            .to_string(),
    );
    l.push(String::new());
    l.push("```rust".to_string());
    l.push("pub struct RowWindow {".to_string());
    l.push("    pub window: Vec<ConversationRow>,".to_string());
    l.push("    pub total_count: i64,".to_string());
    l.push("    pub first_row_id: Option<i64>,".to_string());
    l.push("}".to_string());
    l.push(String::new());
    l.push("impl RowWindow {".to_string());
    l.push("    pub fn upsert(&mut self, row: ConversationRow) {".to_string());
    l.push(
        "        match self.window.binary_search_by_key(&row.row_id, |r| r.row_id) {".to_string(),
    );
    l.push("            Ok(index) => self.window[index] = row,".to_string());
    l.push("            Err(index) => {".to_string());
    l.push("                let was_len = self.window.len() as i64;".to_string());
    l.push("                self.window.insert(index, row);".to_string());
    l.push("                if self.total_count < was_len {".to_string());
    l.push("                    self.total_count = was_len;".to_string());
    l.push("                }".to_string());
    l.push("                self.total_count = self.total_count.saturating_add(1);".to_string());
    l.push("            }".to_string());
    l.push("        }".to_string());
    l.push("        if self.first_row_id.is_none() {".to_string());
    l.push("            self.first_row_id = self.window.first().map(|r| r.row_id);".to_string());
    l.push("        }".to_string());
    l.push("    }".to_string());
    l.push("}".to_string());
    l.push("```".to_string());
    l.push(String::new());
    l.push("### 并发与背压".to_string());
    l.push(String::new());
    l.push("- 同一帧内允许连续追加多个并发 toolCall，每个调用持有独立 toolCallId。".to_string());
    l.push("- 权限请求挂起时保留 anchorRowId，审批完成后通过 resolved 事件移除。".to_string());
    l.push("- stdout 背压时暂停回放计时器，等待 drain 后再继续发送 delta。".to_string());
    l.push("- 重复的 commandId 返回 duplicate ACK，业务侧按幂等处理。".to_string());
    l.push("- 取消执行时使用 expectedForegroundExecutionId 防止误停新任务。".to_string());
    l.push(String::new());
    l.push("| 指标 | 基线 | 目标 | 本轮观测 |".to_string());
    l.push("| --- | --- | --- | --- |".to_string());
    l.push(format!(
        "| 归约耗时 p95 | 0.42 ms | < 1.0 ms | {} ms |",
        31 + turn % 9
    ));
    l.push(format!(
        "| 布局耗时 p95 | 1.80 ms | < 4.0 ms | {} ms |",
        180 + (turn % 7) * 11
    ));
    l.push("| 绘制耗时 p95 | 3.20 ms | < 8.0 ms | 3.10 ms |".to_string());
    l.push("| 输入延迟 p95 | 4.50 ms | < 8.0 ms | 4.20 ms |".to_string());
    l.push(format!(
        "| 峰值 RSS | 142 MiB | < 180 MiB | {} MiB |",
        138 + turn % 6
    ));
    l.push("| 帧预算 | 16.6 ms | 60 fps | 达标 |".to_string());
    l.push(String::new());
    l.push("### 帧时间模型".to_string());
    l.push(String::new());
    l.push("$$".to_string());
    l.push(
        r"T_{\text{frame}} = T_{\text{layout}} + T_{\text{paint}} + T_{\text{present}}".to_string(),
    );
    l.push(
        r"T_{\text{paint}} \le 8.3\text{ms} - T_{\text{layout}} - T_{\text{present}}".to_string(),
    );
    l.push(r"\text{budget}_{60fps} = \frac{1000}{60} \approx 16.67\text{ms}".to_string());
    l.push("$$".to_string());
    l.push(String::new());
    l.push("```mermaid".to_string());
    l.push("flowchart LR".to_string());
    l.push("  A[session.delta] --> B[行归约]".to_string());
    l.push("  B --> C[Markdown 分块解析]".to_string());
    l.push("  C --> D[行高缓存]".to_string());
    l.push("  D --> E[虚拟列表挂载]".to_string());
    l.push("  E --> F[增量绘制]".to_string());
    l.push("  F --> G[帧时间采样]".to_string());
    l.push("```".to_string());
    l.push(String::new());
    l.push("### 风险清单".to_string());
    l.push(String::new());
    let risks = [
        "长文本未分块解析导致单帧布局超时。",
        "重复 snapshot 覆盖尚未消费的流式增量。",
        "工具调用并发追加导致分组顺序抖动。",
        "权限卡片锚点行被折叠后失去视觉上下文。",
        "深浅主题切换时未重算语法高亮配色。",
        "Mermaid 图表尺寸超过内容列宽引发横向滚动。",
        "LaTeX 公式中的反斜杠在字符串拼接阶段被转义。",
        "虚拟列表缓存失效范围过大引发全量重排。",
        "行高变化后滚动锚点漂移导致视口跳动。",
        "rss 采样与帧时间采样使用不同时间基准。",
        "离线场景下系统字体缺失导致文本度量不一致。",
        "错误事件未记录 requestId 导致无法定位请求。",
    ];
    for (i, risk) in risks.iter().enumerate() {
        l.push(format!("{}. **R{}**：{}", i + 1, i + 1, risk));
    }
    l.push(String::new());
    l.push("### 检查清单".to_string());
    l.push(String::new());
    let checks = [
        "快照按 rowId 升序排列，firstRowId 与 window 首项一致。",
        "delta 的 fromSeq 连续，gapDetected 为 false。",
        "pendingInteractions 与 permissions 状态保持一致。",
        "thinking 折叠状态按 (sessionId, rowId) 隔离。",
        "toolCall 折叠状态按 (sessionId, rowId) 隔离。",
        "并发工具调用渲染顺序与到达顺序一致。",
        "权限审批卡片展示命令、工作目录与三个选项。",
        "bash 输出块保留换行并支持独立滚动。",
        "Markdown 表格列宽不超过消息列宽。",
        "Rust 代码块高亮不依赖外部进程。",
        "行内公式与块级公式都能在明暗主题下识别。",
        "Mermaid 时序图与流程图节点标签居中显示。",
        "长列表滚动时字体与间距不发生抖动。",
        "侧边栏项目分组与活跃会话高亮保持同步。",
        "模型选择显示 Z.ai / glm-4.7 / high。",
        "文件树展开状态与选中路径一致。",
        "Git 变更列表同时展示未暂存与已暂存条目。",
        "预览面板路径面包屑显示当前文件名。",
        "连接状态徽标显示 demo 桥已连接。",
        "性能采样展示约 142 MiB 的 RSS 读数。",
    ];
    for (i, check) in checks.iter().enumerate() {
        l.push(format!("- [x] {}. {}", i + 1, check));
    }
    l.push(String::new());
    l.push(format!(
        "本章结论：「{topic}」在当前基线下满足 60fps 帧预算；进入下一页前请按检查清单复核并附带可复现命令。"
    ));
    l.join("\n")
}

// ── Embedded preview text ───────────────────────────────────────────────────

const THEME_BEFORE: &str = r##"//! ZCode Zai Light / Zai Dark design tokens and Rune Kit theme construction.
//!
//! Colour values mirror `docs/design-spec.md` §1.4.

use std::collections::HashMap;
use std::sync::OnceLock;

use rune::{Color, TextStyle};
use rune_kit::{Kit, KitTheme, Radius, Type};

/// User-selectable Zai appearance. Rune's `KitEnv::dark` maps onto this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    /// Zai Dark is ZCode's default appearance when no preference is stored.
    #[default]
    ZaiDark,
    ZaiLight,
}

impl ThemeMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            ThemeMode::ZaiDark => "zai-dark",
            ThemeMode::ZaiLight => "zai-light",
        }
    }

    pub const fn is_dark(self) -> bool {
        matches!(self, ThemeMode::ZaiDark)
    }

    pub const fn toggle(self) -> ThemeMode {
        match self {
            ThemeMode::ZaiDark => ThemeMode::ZaiLight,
            ThemeMode::ZaiLight => ThemeMode::ZaiDark,
        }
    }
}

fn zai_dark_tokens() -> ZCodeTokens {
    ZCodeTokens {
        mode: ThemeMode::ZaiDark,
        background: hexv("#161616"),
        sidebar: hexv("#161616"),
        header: hexv("#202020"),
        panel: hexv("#202020"),
        card: hexv("#2B2B2B"),
        foreground: hexv("#F5F5F5"),
        foreground_subtle: rgba(212, 212, 212, 153),
        border: rgba(255, 255, 255, 26),
        primary: hexv("#FFFFFF"),
        ui_font_size: 14.0,
        header_height: 48.0,
    }
}
"##;

const THEME_AFTER: &str = r##"//! ZCode Zai Light / Zai Dark design tokens and Rune Kit theme construction.
//!
//! Colour values mirror `docs/design-spec.md` §1.4.

use std::collections::HashMap;
use std::sync::OnceLock;

use rune::{Color, TextStyle};
use rune_kit::{Kit, KitTheme, Radius, Type};

/// Spacing scale derived from ZCode's 4px base unit.
pub const SPACING_UNIT: f32 = 4.0;
/// Maximum width of the conversation column in logical pixels.
pub const CONTENT_MAX_WIDTH: f32 = 1152.0;

/// User-selectable Zai appearance. Rune's `KitEnv::dark` maps onto this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    /// Zai Dark is ZCode's default appearance when no preference is stored.
    #[default]
    ZaiDark,
    ZaiLight,
}

impl ThemeMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            ThemeMode::ZaiDark => "zai-dark",
            ThemeMode::ZaiLight => "zai-light",
        }
    }

    pub const fn is_dark(self) -> bool {
        matches!(self, ThemeMode::ZaiDark)
    }

    /// Human-readable appearance label for settings and docs.
    pub const fn label(self) -> &'static str {
        if self.is_dark() {
            "Zai Dark"
        } else {
            "Zai Light"
        }
    }

    /// Accent colour used for focus rings in both themes.
    pub const fn focus_ring(self) -> Color {
        match self {
            ThemeMode::ZaiDark => hexv("#00BCFF"),
            ThemeMode::ZaiLight => hexv("#00A6F4"),
        }
    }

    pub const fn toggle(self) -> ThemeMode {
        match self {
            ThemeMode::ZaiDark => ThemeMode::ZaiLight,
            ThemeMode::ZaiLight => ThemeMode::ZaiDark,
        }
    }
}

fn zai_dark_tokens() -> ZCodeTokens {
    ZCodeTokens {
        mode: ThemeMode::ZaiDark,
        background: hexv("#161616"),
        sidebar: hexv("#161616"),
        header: hexv("#202020"),
        panel: hexv("#202020"),
        card: hexv("#2B2B2B"),
        card_selected: hexv("#363636"),
        input: hexv("#2B2B2B"),
        input_border: rgba(255, 255, 255, 26),
        user_message_bubble: rgba(255, 255, 255, 20),
        foreground: hexv("#F5F5F5"),
        foreground_subtle: rgba(212, 212, 212, 153),
        border: rgba(255, 255, 255, 26),
        primary: hexv("#FFFFFF"),
        ui_font_size: 14.0,
        header_height: 48.0,
    }
}
"##;

const THEME_DIFF: &str = r##"diff --git a/src/theme.rs b/src/theme.rs
index 3440ce6..6e99c3f 100644
--- a/src/theme.rs
+++ b/src/theme.rs
@@ -8,6 +8,11 @@ use std::sync::OnceLock;
 use rune::{Color, TextStyle};
 use rune_kit::{Kit, KitTheme, Radius, Type};
 
+/// Spacing scale derived from ZCode's 4px base unit.
+pub const SPACING_UNIT: f32 = 4.0;
+/// Maximum width of the conversation column in logical pixels.
+pub const CONTENT_MAX_WIDTH: f32 = 1152.0;
+
 /// User-selectable Zai appearance. Rune's `KitEnv::dark` maps onto this.
 #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
 pub enum ThemeMode {
@@ -29,6 +34,23 @@ impl ThemeMode {
         matches!(self, ThemeMode::ZaiDark)
     }
 
+    /// Human-readable appearance label for settings and docs.
+    pub const fn label(self) -> &'static str {
+        if self.is_dark() {
+            "Zai Dark"
+        } else {
+            "Zai Light"
+        }
+    }
+
+    /// Accent colour used for focus rings in both themes.
+    pub const fn focus_ring(self) -> Color {
+        match self {
+            ThemeMode::ZaiDark => hexv("#00BCFF"),
+            ThemeMode::ZaiLight => hexv("#00A6F4"),
+        }
+    }
+
     pub const fn toggle(self) -> ThemeMode {
         match self {
             ThemeMode::ZaiDark => ThemeMode::ZaiLight,
@@ -45,6 +67,10 @@ fn zai_dark_tokens() -> ZCodeTokens {
         header: hexv("#202020"),
         panel: hexv("#202020"),
         card: hexv("#2B2B2B"),
+        card_selected: hexv("#363636"),
+        input: hexv("#2B2B2B"),
+        input_border: rgba(255, 255, 255, 26),
+        user_message_bubble: rgba(255, 255, 255, 20),
         foreground: hexv("#F5F5F5"),
         foreground_subtle: rgba(212, 212, 212, 153),
         border: rgba(255, 255, 255, 26),
"##;

const THEME_RS_PREVIEW: &str = r##"//! ZCode Zai Light / Zai Dark design tokens and Rune Kit theme construction.
//!
//! Colour values mirror `docs/design-spec.md` §1.4 (computed from ZCode's
//! `packages/ui/src/styles.css` at 82a618d4). The complete 458-token palette is
//! available through `ZCodeTokens::raw_color` / `raw_color_for`.

use std::collections::HashMap;
use std::sync::OnceLock;

use rune::{Color, TextStyle};
use rune_kit::{Kit, KitTheme, Radius, Type};

/// Spacing scale derived from ZCode's 4px base unit.
pub const SPACING_UNIT: f32 = 4.0;

/// User-selectable Zai appearance. Rune's `KitEnv::dark` maps onto this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    /// Zai Dark is ZCode's default appearance when no preference is stored.
    #[default]
    ZaiDark,
    ZaiLight,
}

impl ThemeMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            ThemeMode::ZaiDark => "zai-dark",
            ThemeMode::ZaiLight => "zai-light",
        }
    }

    pub const fn is_dark(self) -> bool {
        matches!(self, ThemeMode::ZaiDark)
    }

    pub const fn label(self) -> &'static str {
        if self.is_dark() {
            "Zai Dark"
        } else {
            "Zai Light"
        }
    }

    pub const fn toggle(self) -> ThemeMode {
        match self {
            ThemeMode::ZaiDark => ThemeMode::ZaiLight,
            ThemeMode::ZaiLight => ThemeMode::ZaiDark,
        }
    }
}

/// Exact ZCode visual tokens: colours, typography sizes/line-heights, radii and
/// layout/control dimensions for the Zai Dark or Zai Light appearance.
#[derive(Debug, Clone, Copy)]
pub struct ZCodeTokens {
    pub mode: ThemeMode,

    // ── semantic colours ────────────────────────────────────────────────────
    pub background: Color,
    pub sidebar: Color,
    pub header: Color,
    pub panel: Color,
    pub card: Color,
    pub card_selected: Color,
    pub foreground: Color,
    pub foreground_subtle: Color,
    pub foreground_subtlest: Color,
    pub border: Color,
    pub primary: Color,
    pub primary_foreground: Color,
    pub success: Color,
    pub warning: Color,
    pub destructive: Color,
    pub user_message_bubble: Color,
    pub diff_added: Color,
    pub diff_removed: Color,

    // ── typography ──────────────────────────────────────────────────────────
    pub ui_font_size: f32,
    pub text_xl: f32,
    pub text_lg: f32,
    pub text_base: f32,
    pub text_caption: f32,
    pub text_sm: f32,
    pub line_height_normal: f32,

    // ── layout & control dimensions ─────────────────────────────────────────
    pub header_height: f32,
    pub sidebar_min_width: f32,
    pub content_max_width: f32,
    pub composer_radius: f32,
    pub send_button_size: f32,
}

fn zai_dark_tokens() -> ZCodeTokens {
    ZCodeTokens {
        mode: ThemeMode::ZaiDark,
        background: hexv("#161616"),
        sidebar: hexv("#161616"),
        header: hexv("#202020"),
        panel: hexv("#202020"),
        card: hexv("#2B2B2B"),
        card_selected: hexv("#2B2B2B"),
        foreground: hexv("#F5F5F5"),
        foreground_subtle: rgba(212, 212, 212, 153),
        foreground_subtlest: rgba(212, 212, 212, 77),
        border: rgba(255, 255, 255, 26),
        primary: hexv("#FFFFFF"),
        primary_foreground: hexv("#000000"),
        success: hexv("#46BF72"),
        warning: hexv("#FF8A30"),
        destructive: hexv("#FF5C5C"),
        user_message_bubble: rgba(255, 255, 255, 20),
        diff_added: hexv("#46BF72"),
        diff_removed: hexv("#FF5C5C"),
        ui_font_size: 14.0,
        text_xl: 18.0,
        text_lg: 16.0,
        text_base: 14.0,
        text_caption: 13.0,
        text_sm: 12.0,
        line_height_normal: 1.5,
        header_height: 48.0,
        sidebar_min_width: 264.0,
        content_max_width: 1152.0,
        composer_radius: 16.0,
        send_button_size: 28.0,
    }
}
"##;
