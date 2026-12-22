# Rust core contract (Wave 2 — rust-foundation)

Date: 2026-12-19. Repository: `/workspace/zcode-rune`（未提交，工作区改动由各 Wave 2 worker 保留）。
Scope: 本 worker 仅创建/修改专属文件：`rust-toolchain.toml`、`Cargo.toml`、`.gitignore`、`src/{theme,i18n,protocol,bridge,state,icons,main}.rs`、`docs/rust-contract.md`；`Cargo.lock` 由 `cargo check` 自动生成。
未修改：`bridge/`、`scripts/`、`README.md`、`assets/`、`docs/` 既有规范、`/workspace/rune`、`/workspace/ZCode`。

## 1. 构建验证与耗时

- 工具链：`rust-toolchain.toml` 固定 `channel = "1.99.1"`（rustc/cargo 1.99.1）。edition 2024。
- 依赖（Cargo.toml）：
  - `rune = { path = "../rune/crates/rune", features = ["tooling", "native-file-dialog"] }`（默认 features 含 headless/devtools/desktop-shell/text-full/text-edit/virtual-list 等）
  - `rune-kit = { path = "../rune/crates/rune-kit", features = ["markdown", "mermaid", "math"] }`
  - `rune-kit-core = { path = "../rune/crates/rune-kit-core" }`、`serde`（derive）、`serde_json`
  - 未启用 jxl 等缺失可选特性；全程 `cargo check --offline` 成功。
- 实际命令：`cd /workspace/zcode-rune && cargo check --offline`（target dir 默认 `target/`，已 `.gitignore`）
  - 冷启动（含编译/检查整个 Rune 依赖图）：**exit 0，wall 100.48s**（real 1m40.477s；输出 4423 行，其中绝大多数为 Rune 上游 warning）。
  - 首轮我方 9 个错误修复后增量：**exit 0，real 3.402s**。
  - 最终复核（清理 dead_code、移除 SessionUiState、ZCODE_ROOT 兼容后）：**exit 0，real 1.66s；zcode-rune 0 error / 0 warning**；仅 `rune` crate 自身 9 条上游 unused-import warning。
- 未执行：`cargo build`、`cargo test`、无头 `--snap` 运行（超出本 worker 必需门禁；见 §9 Wave 3 注意）。

## 2. 文件清单

| 文件 | 行数 | 作用 |
|---|---:|---|
| `rust-toolchain.toml` | 3 | channel 1.99.1 |
| `Cargo.toml` | 21 | crate `zcode-rune`、bin、edition 2024、依赖 |
| `.gitignore` | 4 | `/target`、`*.png`、`*.mp4`、`*.jsonl` |
| `src/theme.rs` | ~850 | Zai Dark/Light tokens、typography、build_kit/KitTheme、458-token raw lookup |
| `src/i18n.rs` | 140 | Locale ZhCn/EnUs、内嵌 i18n-phase1.json、t/tf 及 fallback |
| `src/protocol.rs` | 1378 | Bridge NDJSON v1 全套 serde 类型 + v4 snapshot/row/delta 强类型 + 辅助方法 |
| `src/bridge.rs` | 869 | BridgeConfig/BridgeMode、CLI/env 解析、BridgeClient 进程与线程、类型化请求 |
| `src/state.rs` | ~2394 | AppState 全部字段、snapshot/delta 归约、领域状态与 mutator、请求/响应处理、perf |
| `src/icons.rs` | 351 | 65 个 lucide 风格 24×24 stroke 1.5 图标 + helper |
| `src/main.rs` | 117 | 最小可编译占位 AppSpec 入口（Wave 3 替换） |

## 3. CLI / 环境变量（BridgeConfig）

`BridgeConfig::from_env_args()`：先 `from_env()`，再用 `apply_args(std::env::args().skip(1))` 覆盖；未知参数（Rune 的 `--snap/--scene/--size/--trace/--duration/--fps/--theme` 等）原样忽略，不消费其值，留给 Rune 自己的 tooling parser。注意本应用主题初始值用 `--zcode-theme`，避免与 Rune 的 `--theme dark|light` 冲突。

环境变量（优先级从高到低按列出的首个非空）：
- `ZCODE_RUNE_BRIDGE` / `ZCODE_RUNE_BRIDGE_MODE`：`demo|live|no-bridge|off|none|0|1`
- `ZCODE_RUNE_ZCODE_ROOT` / `ZCODE_ROOT`（live 根，默认 sibling `../ZCode`，本机 `/workspace/ZCode`）
- `ZCODE_RUNE_BRIDGE_ENTRY`（默认 `<repo>/bridge/index.mjs`，不存在时回退 `bridge/src/main.mjs`）
- `ZCODE_RUNE_NODE`（默认 `node`）
- `ZCODE_RUNE_DEMO_RATE`（clamp 1..=2000）、`ZCODE_RUNE_DEMO_CHUNK_CHARS`（>=1）、`ZCODE_RUNE_DEMO_AUTO_APPROVE_MS`
- `ZCODE_RUNE_LIVE_DATA_DIR` / `ZCODE_RUNE_BRIDGE_DATA_DIR`（仅 live：设置子进程 HOME 与 ZCODE_DATA_BASE_DIR）
- `ZCODE_RUNE_INITIAL_SESSION` / `ZCODE_RUNE_SESSION`
- `ZCODE_RUNE_INITIAL_THEME` / `ZCODE_RUNE_THEME`（`system|light|dark|zai-light|zai-dark`）
- `ZCODE_RUNE_INITIAL_LOCALE` / `ZCODE_RUNE_LOCALE`（`zh-CN`、`en-US`、`zh`、`en` 等）

CLI flags（均支持 `--flag value` 与 `--flag=value`）：
- `--demo`、`--live`、`--no-bridge`（`--offline` 同义）、`--bridge <mode>`
- `--demo-rate <f64>`、`--demo-chunk-chars <u32>`、`--demo-auto-approve-ms <u64>`
- `--zcode-root <path>`、`--bridge-entry <path>`、`--node <bin>`、`--live-data-dir <dir>`
- `--zcode-session` / `--initial-session <id>`、`--zcode-theme` / `--initial-theme <mode>`、`--zcode-locale` / `--initial-locale <tag>`

默认：`BridgeMode::Demo`（离线安全，脚本传 `--live` 即切 live）；zcode_root = `ZCODE_ROOT` 或 sibling `../ZCode`；entry = `bridge/index.mjs`；demo_rate/chunk_chars/auto_approve_ms 未设时由 bridge 默认。
`main.rs` 的 `AppSpec::setup/poll` 已接 `bridge::BridgeClient`：`set_waker` + `poll_bridge()` + `refresh_perf_if_due(now_ms(), 1000)` + `tx.wake_after(1s)`。

## 4. `theme.rs` 公开清单

- `enum ThemeMode { ZaiDark (Default), ZaiLight }`
  - `as_str() -> "zai-dark"|"zai-light"`、`css_class() -> "theme-zai-dark"|"theme-zai-light"`、`is_dark()`、`toggle()`、`from_pref(pref, system_dark) -> Option<ThemeMode>`（接受 `light/dark/zai-light/zai-dark/system`）、`from_pref_or_default`、`resolve`。
- `raw_color_for(mode: ThemeMode, name: &str) -> Option<Color>`：从内嵌的 `docs/theme-tokens-computed.json` 懒解析全部 4 主题 × 458 token；`name` 可传 `--color-background` 或 `background`。
- `struct ZCodeTokens`：**198 个字段** = `mode` + **112 个 Color** + **85 个 f32**。全部色值来自 design-spec §1.4（Zai Light/Dark 精确 rgba/hex），字体尺度 14/18/16/13/12/10/9/24/30/16，行高 1.25/1.375/1.5/1.625/2.0，圆角 2/4/6/8/12/16/24/full，尺寸含 header 48、sidebar 264(min)/50%、content 1152、draft 768、inset 16、conversation min 360、user bubble 576/max、side pane min 240/open 45%/default 52%、tab bar 48、preview header 40、resize handle 4/2、composer radius 16/padding 12/min 40/max 160、send 28、button 20/24/28/32、icons 16/14/12/20/24、thinking max 240/pad 14/row gap 20、permission radius 16/padding 12/gap 12/badge 20、terminal 30%/140/50%、dialog 16 等。
  - 主要颜色字段名（112 全列表见源码）：`background, background_alt, background_win_alt, sidebar, header, panel, card, card_selected, card_border, popover, popover_foreground, popover_header, popover_border, menu, menu_hover, input, input_focused, input_border, input_border_hover, input_border_focused, surface, surface_hover, hover, selected, accent, user_message_bubble, tag, foreground, foreground_subtle, foreground_subtlest, foreground_inverse, brand, primary, primary_foreground, secondary, border, border_hover, border_focus, success*, warning*, destructive*, resize_handle, icon_blue, icon_purple, interaction_*, progress_*, idle_task*, diff_*, git_*, toast, tooltip*, find_highlight*, terminal_*（含 bright_*）, markdown_inline_code, tab*, workflow_*, voice_input_*`。
  - 方法：`for_mode(mode)`、`zai(mode)`、`zai_dark()`、`zai_light()`、`raw_color(&self, name)`、`typography() -> ZCodeType`。
  - 关键锚点校验示例：Zai Dark `background #161616 / header #202020 / card #2B2B2B / foreground #F5F5F5 / border rgba(255,255,255,26) / user_message_bubble rgba(255,255,255,20) / destructive #FF5C5C`；Zai Light `background #F8F8F8 / sidebar #F0F0F0 / header+card #FFFFFF / foreground #171717 / border rgba(13,13,13,26) / user_message_bubble rgba(13,13,13,13) / destructive #E03131`。
- `struct ZCodeType`：`xl, lg, base, base_medium, caption, sm, sm_medium, xs, xs_medium, xs_2, settings_title, settings_title_lg, mono, mono_sm, semibold, button` 16 个 TextStyle（design-spec 行高比：base 1.5、XL 27、lg 24、caption 19.5、sm 18、xs 15、settings 24@32 / 30@36、mono 13@20 / 12@18）。
- `tokens_for_mode(mode)`、`tokens(mode)`、`build_kit(mode) -> Kit`（Kit::neutral + Palette/Type/Radius 映射；ui 14@20、ui_compact 18、body 16@24、text_small 13@19.5、small/xsmall 12@16、mono 13@20）、`zcode_kit(dark)`、`build_kit_theme(mode) -> KitTheme`（KitTheme::fixed）、`kit_theme_auto() -> KitTheme`（跟随 KitEnv::dark）、`zcode_kit_theme()`、`hex_color(&str)`、`rgba_color(r,g,b,a)`。

## 5. `i18n.rs` 公开清单

- `enum Locale { ZhCn (Default), EnUs }`：`ALL`、`tag()`/`as_tag()`（`zh-CN`/`en-US`）、`native_name()`、`toggle()`、`from_tag(tag) -> Option<Locale>`（zh/zh-CN/en/en-US 及前缀匹配）、`from_tag_or_default()`、`detect_system()`（LC_ALL/LC_MESSAGES/LANG）。
- 内嵌 `include_str!("../docs/i18n-phase1.json")`（150 key × 2 locale），OnceLock 缓存解析。
- `lookup(locale, key) -> Option<&'static str>`、`t(locale, key) -> String`（缺失：目标 locale → en-US → key 本身）、`tf(locale, key, &[(name, value)])`（替换 `{name}`）、`t1(locale, key, name, value)`、`key_count(locale)`。

## 6. `protocol.rs` 公开清单

全部 camelCase、`#[serde(default)]`、忽略未知字段（无 `deny_unknown_fields`）。
- 传输：`TimestampMs`、`ClientRequest<P: Serialize>`、`IncomingLine { id, method, params, event, result, error, extra }`（`parse(line)`、`into_message() -> IncomingMessage`）、`IncomingMessage { ResponseOk{id,result}, ResponseErr{id,error}, Event(BridgeEvent), UnknownEvent{event,params}, Malformed(String) }`、`BridgeError`、`BridgeCapabilities`、`BridgeInfo`、`HelloParams/Result`、`PingParams/Result`。
- 共享：`ModelSelectionOptions`、`ModelSelection`（`new`、`reasoning_level`、`label`）、`ProjectRootInfo`、`ProjectSummary`、`SessionLastError`、`SessionSummary`（`workspace_key`）。
- 事件：`BridgeEvent`（adjacent tag `event/params`，含 `name()`）8 变体：`BridgeReady(BridgeInfo)`、`BridgeError(BridgeErrorEvent)`、`SessionSnapshot(SessionSnapshotEvent)`、`SessionDelta(SessionDeltaEvent)`、`SessionStatus(SessionStatusEvent)`、`SessionPermission(SessionPermissionEvent)`、`ProjectsChanged(ProjectsChangedEvent)`、`SessionsChanged(SessionsChangedEvent)`；另有 `PendingInteractionCounts`、`SessionPermissionEvent::pending_interaction()`。
- v4 强类型（§6）：`ConversationSnapshot`（`Default`、`apply_patch(&StatePatch)`、`phase()`、`streaming()`；含 `control: SessionControl`、`availability`、`inputRouting`、`meta: SessionMeta`、`config: SessionConfigState`、`usage: UsageState`、`queue`、`pendingInteractions`、`rows: RowsWindow`、`extra`）、`SessionControl`（`is_running`）、`SessionMeta`、`SessionConfigState`（`effective_selection`）、`ContextWindowUsage`、`CumulativeUsage`、`UsageState`、`RowsWindow`、`ConversationRow`（`text_str/is_* /is_streaming/is_failed/tool_output_text/tool_error_message/append_stream_path`，未知 kind/字段保留在 `extra`）、`ConversationDelta { op,row,row_id,from_row_id,path,append,patch,run_id,revision,extra }`、`StatePatch(BTreeMap<String,Value>)`（`contains/get/keys/revision`；存在键整键替换、缺席键不动）、`PendingInteraction`（`permission_payload/summary/tool_name/options`）、`PermissionRequestPayload`、`PermissionOption`、`UserInputOption`。
- 方法参数/结果（全 23 个方法）：`ProjectsList/Open/Remove`、`SessionsList/Create/Rename/Delete`、`LogEpochSeq`、`SessionSubscribe/Unsubscribe/Send/Cancel/ReplyPermission`、`CommandAckResult`、`CommandAck`（`is_accepted`）、`ModelsListParams/Result`、`ModelOptionView`、`ModelProviderView`、`ModelsSelectParams/Result`、`FilesListParams/Result`、`FileEntry`（`is_dir`）、`FilesReadParams`、`FileTextSlice`、`GitStatusParams/Result`、`GitDiffParams/Result`、`DemoConfigureParams/Result`、`DemoReplayParams/Result`、`DemoStateParams`、`DemoSessionState`、`DemoStateResult`。

## 7. `bridge.rs` 公开清单

- `enum BridgeMode { Demo (Default), Live, NoBridge }`：`as_str()`、`from_str_lossy`、`is_active`。
- `struct BridgeConfig { mode, zcode_root, bridge_entry, node_bin, demo_rate, demo_chunk_chars, demo_auto_approve_ms, live_data_dir, initial_session, initial_theme, initial_locale }`；`new/demo/live/no_bridge`、全部 `with_*` builder、`from_env_args/from_env/apply_args`、`resolved_entry`、`effective_zcode_root`；模块函数 `default_zcode_root()`、`default_bridge_entry()`。
- `enum BridgeOutput { Line(String), Stderr(String), Closed }`。
- `struct BridgeClient`：
  - `spawn(config) -> io::Result<Self>`（NoBridge 返回 inert client；demo/live 传 `--demo|--live`、`--zcode-root`、`--demo-rate`、`--demo-chunk-chars`、`--demo-auto-approve-ms`；live 设置 child cwd=zcode_root、`ZCODE_ROOT`/`ZCODE_RUNE_ZCODE_ROOT`、可选 `HOME`+`ZCODE_DATA_BASE_DIR`；stdout/stderr 独立读线程）
  - stdout 线程每行 `tx.send(Line)` 后调用共享 `rune::Waker`；EOF 发 `Closed` 并 wake；stderr 线程写入有界 ring（容量 240 行）并同样发 `Stderr` + wake；mpsc 由 client 持有；
  - 生命周期/检查：`config/mode/is_active/is_closed/pid/uptime`、`set_waker/clear_waker`、`drain_output/recv_timeout`、`try_exit_code/exit_code`、`stderr_lines/stderr_tail(max)/stderr_text/clear_stderr`、`pending_count/pending_methods/take_pending_method`；
  - 请求：`request_raw(method, Option<Value>)`、`request_typed<P: Serialize>(method, Option<&P>)`、`request_no_params(method)`，均返回 `io::Result<u64>` 并记录 pending method 供响应关联；
  - 类型化方法（每个协议方法一个）：`hello, ping, projects_list, projects_open, projects_remove, sessions_list, sessions_create, sessions_rename, sessions_delete, session_subscribe, session_unsubscribe, session_send, session_cancel, session_reply_permission, models_list, models_select, files_list, files_read, git_status, git_diff, demo_configure, demo_replay, demo_state`；
  - `close()` / `Drop`：先 drop stdin（触发 Node bridge EOF 退出），最多等待 350ms 轮询 `try_wait`，超时 `kill()` + `wait()`，再 join 两个读线程；NoBridge 直接置 closed；幂等；
  - 模块函数 `spawn_demo(config)`、`spawn_live(config)`。

## 8. `state.rs` 公开清单

常量：`THEME_STORAGE_KEY="zcode-theme"`、`FONT_SIZE_STORAGE_KEY="zcode-ui-font-size-px"`、`UI_FONT_SIZE_MIN=12`、`UI_FONT_SIZE_MAX=20`、`PAGE_SIZE_BYTES=4096`；`now_ms()`。
- `PerfStats { ok, page_size, size_pages, resident_pages, shared_pages, text_pages, lib_pages, data_pages, dt_pages, vsize_bytes, rss_bytes, shared_bytes, sampled_at_ms }`；`read_proc_self_statm()` / `read_perf_stats()` 解析 `/proc/self/statm` 7 字段（×4096）。
- `ThemePref { System, Light, Dark }`（`from_str_lossy/as_str/resolve`）；`PreviewTab { Preview, File, Diff, Terminal }`（`ALL/as_str/label_key`）；`BridgeStatus { Disconnected, Ready, Failed, Exited }`。
- `BridgeConnection { status, mode, info, last_error, fatal_error, stderr_tail, exit_code, stdout_closed, bootstrapped, requests_sent, responses_ok, responses_err, events_received, last_pong_at, last_pong_nonce, last_unknown_event }`。
- `ConversationState { session_id, workspace_path, workspace_identity, subscription_id, topic, log_epoch, seq, revision, snapshot: Option<ConversationSnapshot>, status: Option<SessionStatusEvent>, pending_permissions, streaming, gap_detected }` + `rows/rows_mut/row/apply_snapshot/refresh_streaming`。
- 领域状态：`ModelsState`（`revision, providers, preferred_selection, effective_selection, selection_issue, default_selection, active_selection, picker_open, reasoning_open`；`apply_list/set_default/set_active/find_provider/find_model/reasoning_levels/selected_reasoning_levels`）
  `FilesState`（`current_path, entries, preview, selected_path, show_hidden, expanded_dirs, loading, error`；`apply_list/apply_read/select/toggle_dir/is_dir_expanded`）
  `GitState`（`workspace_path, status, diff, selected_path, changes_open, loading, error`；`apply_status/apply_diff/change_count/branch_name`）
  `PreviewState`（`open, tab, path, file, diff, wrap, loading, error`；`open_file/open_diff/open_tab/close/set_file/set_diff/toggle_wrap`）
  `PermissionsState`（`pending, resolved_ids, active_id, selected_option_id, free_text, submitting`；`replace/upsert/resolve/active/active_permission/ensure_selected_option/select_option/pending_count`）
  `SettingsState`（`theme_pref, system_dark, ui_font_size_px, sidebar_open, sidebar_width, side_pane_open, side_pane_width, reduced_motion, reduced_transparency, increased_contrast, developer_mode, show_thinking, show_timestamps, followup_mode, mode, plan_enabled, window_width, window_height`；`apply_font_size/adjust_font_size/font_scale/toggle_sidebar/set_sidebar_width/toggle_side_pane/default_side_pane_width/open_side_pane/close_side_pane/set_side_pane_width/set_window_size`）。
- `struct AppState` 字段：
  - 主题/语言：`tokens, kit_theme, theme_mode, locale, settings`
  - bridge：`connection, bridge: Option<BridgeClient>, bridge_lines_received, bridge_events_received, last_ack, last_error, last_result`
  - 项目/会话：`projects, sessions, active_project_id, active_session_id, include_archived_sessions, pending_subscribe_session, projects_dirty, sessions_dirty, last_projects_changed, last_sessions_changed`
  - v4：`conversations: HashMap<String, ConversationState>, thinking_expanded: HashSet<(String,i64)>, tool_expanded: HashSet<(String,i64)>`
  - 编辑器：`composer: TextEdit, search: TextEdit, rename_task: TextEdit`
  - 领域：`models, files, git, permissions, preview`
  - 壳层 UI flags：`settings_open, command_palette_open, add_project_open, rename_session_id, sidebar_scroll, conversation_scroll`
  - demo：`demo_config, demo_last_replay, demo_state`
  - perf：`perf_stats, perf_samples`
  - 构造：`AppState::new(theme_mode, locale)`、`from_config(&BridgeConfig)`、`Default`（ZaiDark + ZhCn）。
- AppState mutator/API（按域）：
  - 主题/语言：`set_theme_mode, set_theme_pref, set_system_dark, toggle_theme, theme_storage_value, apply_theme_storage, set_locale, toggle_locale, apply_locale_tag, tr, trf`
  - 设置：`set_ui_font_size, adjust_ui_font_size, font_scale, toggle_sidebar, set_sidebar_width, toggle_side_pane, open_side_pane, close_side_pane, set_side_pane_width, set_window_size, set_preview_tab, toggle_reduced_motion, toggle_developer_mode, set_followup_mode, set_mode, set_plan_enabled`
  - TextEdit：`composer_text, set_composer_text, clear_composer, take_composer_text, search_text, set_search_text, clear_search, rename_text, set_rename_text, clear_rename, begin_rename_session, cancel_rename_session`
  - 项目/会话：`set_projects, upsert_project, remove_project, select_project, project_by_id, active_project, set_sessions, upsert_session, remove_session, select_session, clear_active_session, session_by_id, active_session, sessions_for_project, session_workspace, set_include_archived_sessions, close_overlays`
  - v4 查询：`conversation, snapshot, rows, row, is_session_streaming`；thinking/tool 折叠：`toggle_thinking, set_thinking_expanded, is_thinking_expanded, toggle_tool, set_tool_expanded, is_tool_expanded, collapse_session_disclosures, collapse_all_disclosures`（key = `(session_id, row_id)`，默认全收起；同一 session 重放 snapshot 不清折叠状态，删除/移除 session 才清理）
  - bridge 生命周期/事件：`start_bridge(&BridgeConfig), attach_bridge, stop_bridge, set_bridge_waker, poll_bridge, ingest_line, ingest_parsed, apply_bridge_event, apply_snapshot_event, apply_delta_event, apply_status_event, apply_permission_event, apply_projects_changed, apply_sessions_changed`
  - 请求包装（返回 `io::Result<Option<u64>>`，无 bridge/inert 返回 `Ok(None)`）：`request_hello, request_ping, request_projects_list, request_project_open, request_project_remove, request_sessions_list, request_session_create, request_session_rename, request_session_delete, request_session_subscribe, request_session_unsubscribe, request_session_send_with, request_session_send, request_session_cancel, request_reply_permission, request_models_list, request_models_select, request_files_list, request_files_read, request_git_status, request_git_diff, request_demo_configure, request_demo_replay, request_demo_state`
  - 高层动作：`select_session_and_subscribe, submit_composer, cancel_active_session, reply_permission_selected, open_preview_file, open_preview_diff, refresh_workspace_data`
  - perf：`refresh_perf_stats, refresh_perf_if_due(now_ms, interval_ms)`
- 归约语义（已实现）：
  - `session.snapshot`：整量替换该 session 的 snapshot/rows/epoch/seq/revision/subscription/pendingInteractions；按 rowId 升序；同一 subscriptionId 再次 snapshot 视为重置（demo.replay reset）；同步 session summary 的 title/titleOverridden/provider/model/thought/phase/status，并刷新 active permissions。
  - `session.delta`：按数组顺序逐条归约；`row.appended`/`row.upserted` 按 rowId 替换/有序插入（new 时 totalCount+1）；`row.removed` 按 fromRowId/rowId 删除（totalCount-1）；`row.delta` 支持 `text`/`inputText`/`summaryText`/`output.text`（output.text 优先追加 `output.text`，否则已有 `output.output`，否则新建 `output.text`）；`state.updated` 逐键整键替换（缺键保持；pendingInteractions 变化同步 active permissions）；未知 op/pluginUi.* 忽略且不崩溃；记录 `gap_detected`（fromSeq != conv.seq）并以最后 toSeq/revision 为准。
  - `session.status`：更新 conversation.status/revision/streaming、snapshot.control（phase/sessionEnded/canStop/stopState/stopTargetKind，activeWorkCount=0 清 activeWorks）及 session summary 元数据/lastError；`session.permission`：request upsert（含 snapshot.pendingInteractions），resolved 移除，仅 active session 同步到 `permissions`；`projects.changed` 标 dirty 并自动 `projects.list`；`sessions.changed` 有 session 则 upsert，无 session 且有 sessionId 则移除，否则标 dirty 并拉取。
  - `bridge.ready`：记录 info/capabilities/pid、status=Ready，首次自动请求 `projects.list`、`sessions.list`（含 archived）、`models.list`；`hello` 响应/`bridge.error` 同样处理；响应按请求 id 关联记录的方法（pending map）分发到对应领域状态；`sessions.list` 返回后若存在 initial_session 则选中并自动 subscribe，并清理无效 initial_session。
  - thinking/tool 展开默认 false；permission 默认选中首个 allowOnce、其次 allowAlways、再首个选项；freeText 支持 `reply_permission_selected(None)` 读 `permissions.free_text`。

## 9. `icons.rs` / `main.rs` 与 Wave 3 注意

- `icons.rs`：65 个 `pub static Icon`（以 lucide 路径、view 24、`<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">`），含 `CHEVRON_*、CHECK、COPY、INFO、TRIANGLE_ALERT、SEARCH、PLUS、MINUS、X、ARROW_*、TRASH_2、FOLDER*、FILE*、IMAGE、EXTERNAL_LINK、REFRESH_CW、ROTATE_CCW、UNDO_2、PENCIL、EYE、DOWNLOAD、GLOBE、GIT_BRANCH、SQUARE_TERMINAL、SQUARE、CIRCLE*、LOADER_CIRCLE、BRAIN、CLOCK、TARGET、WRENCH、HAND、PACKAGE、ROCKET、MAXIMIZE_2、PANEL_LEFT/RIGHT*、PANEL_FULL_VIEW_*、MESSAGE_SQUARE*、SETTINGS、SUN、MOON、MONITOR、LANGUAGES、ELLIPSIS、PAPERCLIP、WINDOW_MAXIMIZE/RESTORE`；`ALL: &[(&str,&Icon)]`；`DEFAULT_SIZE=16`、`SMALL_SIZE=14`、`TINY_SIZE=12`；`icon_el(icon,size,color)`、`icon_default`、`send_arrow`、`stop_square`、`by_name("chevron-right")`、`lookup("arrow_up")`。
- `main.rs`：占位 `AppSpec<AppState>`，title "ZCode"，size 1280×800，min 880×560，`setup=state.set_bridge_waker`，`poll=state.poll_bridge | perf 1s | tx.wake_after(1s)`，view 用 `cx.with_kit(&state.kit_theme, |cx| ...)` 验证 KitTheme 接线，显示 bridge/theme/locale/projects/sessions/RSS/last error。**Wave 3 替换 view/main 时保留 `init_state` 的 `BridgeConfig::from_env_args() + AppState::from_config + refresh_perf_stats + start_bridge` 与 poll/setup 接线即可。**
- 注意：scripts/snap.sh 传 `--scene dark|light|empty|mega`，占位 main 的 `scenes: &[]` 尚未定义场景（Wave 3 补齐 `AppSpec::scenes` 与完整 UI）；本 worker 未改动 scripts，也不声称可截图。
- 本 worker 未在真实运行时启动 `BridgeClient` 或跑 demo/live 端到端（仅 `cargo check` 门禁；bridge 本身由 bridge-demo/bridge-live worker 测试）。`BridgeClient::spawn` 默认入口 `/workspace/zcode-rune/bridge/index.mjs` 现已存在且参数名与 bridge/index.mjs 对齐（`--demo/--live/--zcode-root/--demo-rate/--demo-chunk-chars/--demo-auto-approve-ms`）。

## 10. Wave 6 — Phase 2/3 Foundation (2026-12-19)

Scope: only `Cargo.toml`、`src/{protocol,bridge,state,persist,terminal,markdown_ext,main}.rs`、`docs/{rune-api,rust-contract}.md` were modified; `bridge/`、`src/ui/*`、`scenes.rs`、`scripts/`、`~/rune`、`~/ZCode` untouched.

### 10.1 Cargo features / profiles
- `[features] default = ["tooling"]`, `tooling = ["rune/tooling"]`; `rune` dependency now only enables `["native-file-dialog"]` (tooling forwarded by our feature, not hard-enabled).
- `[profile.release-thin]` inherits `release`, `lto = "thin"`, `codegen-units = 16`, `strip = "symbols"` (existing `[profile.release] opt-level=3 strip=symbols` preserved).
- `main.rs` only gained `pub mod persist; pub mod terminal; pub mod markdown_ext;`.

### 10.2 `src/persist.rs`
- Path: `$XDG_CONFIG_HOME/zcode-rune/settings.json`, fallback `$HOME/.config/zcode-rune/settings.json`; helpers `config_root_dir_with(xdg, home)`, `settings_path_with(...)`, `config_root_dir()`, `settings_path()`, `running_under_scene()` (true for `--scene` / `--scene=...`).
- `PersistedSettings` (`camelCase`, `#[serde(default)]`, unknown/missing fields tolerated): `theme_pref` (serialized as `system|light|dark`, deserialized lossily via `ThemePref::from_str_lossy`), `locale` (BCP-47 tag string), `ui_font_size_px`, `sidebar_width`, `side_pane_width`, `reduced_motion`, `show_thinking`, `demo_rate`, `demo_chunk_chars`; `Default` = Dark / `zh-CN` / 14 / 264 / 0 / false / true / 50.0 / 160.
- `load_from_path`, `load_optional`, `load()` (missing file → `Ok(None)`, invalid JSON → `InvalidData`), `save_to_path(path, &settings)` (create dirs, write `<name>.tmp`, `flush`+`sync_all`, `rename`; temp removed on rename failure), `save(&settings)` (returns `Ok(None)` when `running_under_scene()`, otherwise writes resolved path).
- `AppState::from_config` loads persisted settings unless running under `--scene`, before explicit CLI/env initial theme/locale overrides; `AppState::persisted_settings()`, `apply_persisted_settings(&saved)`, `save_settings()`, `reload_settings()`.

### 10.3 `src/terminal.rs`
- `TerminalTab { id, title, shell, cwd, cols: u32, rows: u32, log: rune_kit::AnsiLog, exited_code: Option<i32>, input: TextEdit, history: Vec<String>, history_idx: Option<usize>, pending_escape (private) }`.
  - `new(id,title,shell,cwd,cols,rows)`, `push_output(&str)`, `mark_exited(i32)`, `resize(cols,rows)`, `clear()`, `output_text() -> String` (via `AnsiLog::plain_text`), `submit_input() -> Option<String>` (trims trailing CR/LF, pushes dedup history, clears input, resets history idx), `history_previous() -> Option<String>`, `history_next() -> Option<String>`.
  - Normalisation: ANSI SGR / CR overwrite / CRLF / `CSI K` handled by `AnsiLog` (`overwrite_cr` default true); app-side scanner filters `CSI 2J`/`CSI 3J` (clears `log`) and `CSI H`/`CSI f` (cursor-home no-op), passes other CSI/ESC through to `AnsiLog`, and buffers partial CSI sequences across `terminal.data` chunks (`pending_escape`).
- `TerminalState { tabs: Vec<TerminalTab>, active_id: Option<String> }` (`Default`/`new`): `tab`, `tab_mut`, `active`, `active_mut`, `select(id)`, `upsert_created(&TerminalCreateResult)`, `create_local(id,title,shell,cwd,cols,rows)`, `apply_data(id,data)` (creates minimal placeholder tab if data arrives early), `apply_exit(id,code)`, `resize(id,cols,rows)`, `remove(id)` / `dispose(id)`, `tab_count()`.
- `AppState` integration: `terminal: TerminalState`; bridge events `terminal.data`/`terminal.exit`; response `terminal.create` upserts+activates; request wrappers `request_terminal_create`, `request_terminal_create_default(cwd)`, `request_terminal_write`, `request_terminal_resize`, `request_terminal_dispose`; helpers `terminal_submit_input()`, `terminal_send_raw(id,data)`.

### 10.4 `src/markdown_ext.rs`
- Footnotes: `Footnote { id, index, marker, content }`, `FootnoteProjection { visible_text, footnotes }`, `preprocess_footnotes(&str) -> FootnoteProjection`.
  - Extracts `[^id]: content` definitions (with indented/blank-line continuation lines), removes them from visible text, replaces referenced `[^id]` outside fenced/inline code with Unicode superscript digits (`¹²³...`, via `superscript_digits(n)`), preserves undefined references literally, appends `---` + `¹ content` bottom section in reference order (unreferenced definitions follow). Fenced blocks (```/~~~) and inline code spans are preserved verbatim via `markdown_code_ranges(content) -> Vec<(usize,usize)>`.
- Code comments: `CodeComment { title, body, file, start_line: Option<u32>, end_line: Option<u32>, priority: Option<u8>, source_start, source_end, raw }`, `CodeCommentProjection { comments, visible_text }`, `project_code_comments(&str) -> CodeCommentProjection`, `extract_code_comments(&str) -> Vec<CodeComment>`, `strip_code_comments(&str) -> String`.
  - Parses `::code-comment{...}` (also accepts `:::` compatibility) outside Markdown code ranges; ZCode-compatible parameter syntax: whitespace/comma separated `key=value`, ASCII quotes `"`/`'`, Chinese smart quotes `“…”`/`‘…’`, backslash escapes (unknown escapes preserved like TS parser), required non-empty `title`/`body`/`file`, optional positive `start`/`end` (end defaults to start, invalid range omitted), `priority` 0..=3; ignores code-block/inline-code occurrences and invalid directives remain in text. Valid directives are removed line-wise when alone on the line, otherwise collapsed to one space; source byte ranges/raw retained.
- `MarkdownProjection { visible_text, code_comments, footnotes }` + `preprocess_markdown(&str)` runs code-comment projection then footnotes.

### 10.5 `src/protocol.rs` additions (all `#[serde(default)]` + unknown fields ignored)
- New/changed events: `BridgeEvent::{TerminalData(TerminalDataEvent), TerminalExit(TerminalExitEvent), BrowserExtChanged(BrowserExtStatus)}` (`terminal.data` `{id,data}`, `terminal.exit` `{id,exitCode}`, `browserExt.changed` = `BrowserExtStatus`); `IncomingLine::into_message()` parses them.
- Params/results:
  - Terminal: `TerminalCreateParams { cwd?, cols?, rows?, title? }`, `TerminalCreateResult { id, shell, cwd, cols, rows, title? }`, `TerminalWriteParams { id, data }`, `TerminalResizeParams { id, cols, rows }`, `TerminalDisposeParams { id }`, `OkResult { ok }`, `TerminalDataEvent`, `TerminalExitEvent`.
  - Git: `GitBranchesParams { workspacePath }`, `GitBranchInfo { name, current, upstream?, ahead?, behind? }`, `GitBranchesResult { current?, branches }`, `GitSwitchBranchParams { workspacePath, branch }`, `GitSwitchBranchResult { ok, branch }`, `GitPathsParams { workspacePath, paths }` + aliases `GitStageParams`/`GitUnstageParams`/`GitDiscardParams`, `GitCommitParams { workspacePath, message }`, `GitCommitResult { ok, hash?, summary? }`.
  - Workflow: `WorkflowRunNode { id, label, kind, status, dependsOn, startedAt?, durationMs?, summary?, detail?, error?, extra }` (`is_terminal`), `WorkflowRun { id, sessionId, title, status, startedAt, finishedAt?, durationMs?, summary?, nodes, extra }` (`is_running`, `completed_nodes`), `WorkflowListRunsParams`, `WorkflowListRunsResult`, `WorkflowGetRunParams { runId, sessionId?, workspacePath? }`, `WorkflowGetRunResult`.
  - Attachments/preview: `Attachment { path, name, kind?, mimeType?, sizeBytes? }` (`new`); `SessionSendParams.attachments: Option<Vec<Attachment>>` (skip none). **Frozen `scenes.rs` literal constraint**: `FileTextSlice` keeps its original 7 fields; extended `files.read` metadata is `FilePreviewMeta { localPath?, mimeType?, previewKind?, base64? }` (`is_image`, `has_local_image`, `effective_kind`) + wire struct `FileReadResult` (original fields + extended; `into_parts() -> (FileTextSlice, FilePreviewMeta)`), stored in `FilesState.preview_meta` and `PreviewState.meta`.
  - Browser extension: `BrowserExtStatusParams/StartParams/StopParams/TabsParams {}` (serialize `{}`), `BrowserExtTab { id, windowId?, title, url, active, attached? }`, `BrowserExtStatus { running, port?, host?, connected, extensionVersion?, extensionPath?, generation, tabs, error? }` (`active_tab`), `BrowserExtTabsResult { tabs }`.
  - Auth: `AuthStatusParams {}`, `AuthStatusResult { authenticated, provider?, accountLabel?, loginUrl, mode }`, `AuthStartOAuthParams { provider? }`, `AuthStartOAuthResult { authorizeUrl, state, provider }`, `AuthHandleCallbackParams { url }`, `AuthHandleCallbackResult { ok, message? }`.
- All *Params Option fields now carry `skip_serializing_if = "Option::is_none"` (verified 64 fields across all 41 *Params types by unit test).
- **Capabilities constraint**: `BridgeInfo`/`BridgeCapabilities` structs unchanged (frozen `scenes.rs` literal); unknown optional capability strings (`terminal`, `git.write`, `workflow`, `browserExt`, `auth`, `attachments`) are tolerated and additionally captured from raw `bridge.ready`/`hello` JSON into `BridgeConnection.feature_caps: FeatureCaps { terminal, git_write, workflow, browser_ext, auth, attachments }` with truthy Bool/String/Array/Number/Object handling; `AppState::supports_*()` getters. Bootstrap conditionally requests `auth.status` / `browserExt.status` / `workflow.listRuns` when advertised.

### 10.6 `src/bridge.rs` typed methods (23 prior + 19 new = 42)
New: `terminal_create`, `terminal_write`, `terminal_resize`, `terminal_dispose`, `git_branches`, `git_switch_branch`, `git_stage`, `git_unstage`, `git_discard`, `git_commit`, `workflow_list_runs`, `workflow_get_run`, `browser_ext_status`, `browser_ext_start`, `browser_ext_stop`, `browser_ext_tabs`, `auth_status`, `auth_start_oauth`, `auth_handle_callback` (each serializes its typed Params; all return `io::Result<u64>` request id).

### 10.7 `src/state.rs` additions
- New AppState fields: `commit_message: TextEdit`, `add_project_path: TextEdit`, `command_palette_query: TextEdit`, `terminal: TerminalState`, `workflows: Vec<WorkflowRun>`, `workflow_selected_id: Option<String>`, `composer_attachments: Vec<Attachment>`, `browser_ext: BrowserExtStatus`, `auth: AuthStatusResult`, `auth_pending: Option<AuthStartOAuthResult>`, `diff_split: bool`, `preview_highlight_line: Option<usize>`, `deep_link_last: Option<String>`, `pending_file_dialog: Option<PendingFileDialog>`, `demo_rate: f64`, `demo_chunk_chars: u32`; `GitState` adds `branches: Vec<GitBranchInfo>`, `current_branch: Option<String>`, `branches_loading: bool`, `last_commit: Option<GitCommitResult>` (methods `apply_branches`, `set_current_branch`, `branch_names`); `FilesState.preview_meta: Option<FilePreviewMeta>` + `apply_read_with_meta`; `PreviewState.meta: Option<FilePreviewMeta>` + `set_file_with_meta`, `preview_kind()`, `local_image_path()`, `mime_type()`; `BridgeConnection.feature_caps`; new `FeatureCaps`, `PendingFileDialogKind { File, Folder, Save }`, `PendingFileDialog { kind, purpose, title }`.
- Mutators/helpers: editors `commit_message_text/set_commit_message/clear_commit_message`, `add_project_path_text/set_add_project_path/clear_add_project_path`, `confirm_add_project`, `command_palette_text/set_command_palette_query/clear_command_palette`; `toggle_diff_split/set_diff_split`; `set_preview_highlight_line/clear_preview_highlight`; attachments `attachment_from_path(&Path)` (infers kind image/text/pdf/office/media/binary + MIME + size), `attach_path`, `remove_composer_attachment`, `clear_composer_attachments`; dialogs `begin_file_dialog(kind,purpose,title)`, `begin_add_project_dialog`, `begin_attach_dialog`, `clear_pending_file_dialog`, `apply_file_dialog_result(Option<&str>)`; workflows `workflow_by_id`, `selected_workflow`, `select_workflow`, `upsert_workflow`; deep link `handle_deep_link(url)` (stores `deep_link_last`, routes auth-callback URLs to `auth.handleCallback`); git `submit_commit_message(workspace)`; terminal `terminal_submit_input()`, `terminal_send_raw(id,data)`.
- Request wrappers (`io::Result<Option<u64>>`): `request_terminal_create(_default)`, `request_terminal_write/resize/dispose`, `request_git_branches/switch_branch/stage/unstage/discard/commit`, `request_workflow_list_runs/get_run`, `request_browser_ext_status/start/stop/tabs`, `request_auth_status/start_oauth/handle_callback`. `submit_composer` now includes `composer_attachments` and clears them on successful send.
- Responses: `terminal.create/write/resize/dispose`, `git.branches/switchBranch/stage/unstage/discard/commit` (on success refresh `git.status`, commit clears message), `workflow.listRuns/getRun` (upsert + selected id), `browserExt.status/start/stop/tabs`, `auth.status/startOAuth/handleCallback`, `files.read` decodes `FileReadResult` → `(slice, meta)` and updates both `files.preview_meta` and `preview.meta` when preview open, `demo.configure` updates `demo_rate`/`demo_chunk_chars`.
- Events: `terminal.data` → `terminal.apply_data`, `terminal.exit` → `terminal.apply_exit`, `browserExt.changed` → `browser_ext = status`. `capture_capabilities` reads raw `bridge.ready`/`hello` params; `supports_terminal/git_write/workflow/browser_ext/auth/attachments`; bootstrap conditionally fetches new domains when feature caps are advertised.

### 10.8 Tests & verification (5 focused `#[cfg(test)]` tests)
1. `protocol::tests::params_omit_none_fields` — all 41 *Params defaults serialize with no `null`; optional-only Params → `{}`; `SessionSendParams` omits all None optionals incl. attachments, present attachments camelCase with skipped None metadata.
2. `state::tests::v4_snapshot_delta_reducer_applies_patches_and_resets` — snapshot install, rows/totalCount/streaming, thinking/tool default collapsed + toggles, delta row.append/delta/upsert/state.updated patch revision/control, tool output, permission request→resolved sync, snapshot reset on same subscription.
3. `persist::tests::persist_settings_round_trip_is_atomic` — XDG/HOME path precedence, atomic save (no `.tmp` left), full field round-trip, additive unknown fields/default fallback.
4. `terminal::tests::terminal_normalizes_ansi_cr_and_clear_screen` — SGR + CR overwrite + CRLF, CSI 2J/3J clear, CSI 1;1H home dropped, split CSI across chunks, TerminalState data/exit, input history navigation.
5. `markdown_ext::tests::footnotes_and_code_comments_preserve_code_and_clean_text` — code fence/inline code preservation, valid directive fields (quotes/escaped Windows path/start/end/priority), invalid directive left intact, footnote superscript marker + bottom section + undefined ref preserved.
- Commands (offline): `cargo check --offline` → **exit 0** (first run after Cargo feature change rebuilt graph in 2m13s; incremental 5.7s; final 1.49s, `zcode-rune` 0 errors/0 warnings; only upstream Rune warnings).
- `cargo test --offline` → **exit 0, 5 passed; 0 failed** (final run 4.87s; first test-link run 13s).
- `docs/rune-api.md` §7 appended with verified Rune 5c175346 APIs: AnsiLog/AnsiLogView/LogView, DiffView/DiffState/diff::parse, rune_shell open_path/reveal_path, Tx::open_url, FileDialogs/FileDialogOptions/Tx dialog methods, on_open_url/on_open_files + url_schemes (no `on_deep_link`/singular `on_open_file`), rune::image decode_rgba_scaled/svg_rgba_with_options/Pixels/Markdown::images, El::on_drag/Drag/Phase/ResizeEdge.