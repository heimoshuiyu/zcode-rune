//! Milestone 3-A state: 22-section categorized Settings navigation, ecosystem
//! modal tabs (automations / plugin store / bots / share), RPC response cache,
//! editor buffers and write-only secret inputs. Secrets are never logged or
//! persisted and are cleared on successful saves.

use std::collections::{HashMap, HashSet};

use rune::TextEdit;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsGroup {
    Basics,
    AgentCapabilities,
    DataAndStats,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsSection {
    General,
    Appearance,
    ModelProvider,
    Browser,
    ComputerUse,
    RemoteDevices,
    Shortcuts,
    WorkspaceFileSearch,
    Personalization,
    AgentBehavior,
    Memory,
    Subagents,
    Plugin,
    Mcp,
    Skill,
    Commands,
    Hooks,
    DataSync,
    Usage,
    Projects,
    Worktrees,
    Archives,
    Shares,
}

impl SettingsSection {
    pub const VISIBLE: &'static [Self] = &[
        Self::General,
        Self::Appearance,
        Self::ModelProvider,
        Self::Browser,
        Self::ComputerUse,
        Self::RemoteDevices,
        Self::Shortcuts,
        Self::Personalization,
        Self::AgentBehavior,
        Self::Memory,
        Self::Subagents,
        Self::Plugin,
        Self::Mcp,
        Self::Skill,
        Self::Commands,
        Self::Hooks,
        Self::DataSync,
        Self::Usage,
        Self::Projects,
        Self::Worktrees,
        Self::Archives,
        Self::Shares,
    ];

    pub const ALL: &'static [Self] = &[
        Self::General,
        Self::Appearance,
        Self::ModelProvider,
        Self::Browser,
        Self::ComputerUse,
        Self::RemoteDevices,
        Self::Shortcuts,
        Self::WorkspaceFileSearch,
        Self::Personalization,
        Self::AgentBehavior,
        Self::Memory,
        Self::Subagents,
        Self::Plugin,
        Self::Mcp,
        Self::Skill,
        Self::Commands,
        Self::Hooks,
        Self::DataSync,
        Self::Usage,
        Self::Projects,
        Self::Worktrees,
        Self::Archives,
        Self::Shares,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::ModelProvider => "modelProvider",
            Self::Browser => "browser",
            Self::ComputerUse => "computerUse",
            Self::RemoteDevices => "remoteDevices",
            Self::Shortcuts => "shortcuts",
            Self::WorkspaceFileSearch => "workspaceFileSearch",
            Self::Personalization => "personalization",
            Self::AgentBehavior => "agentBehavior",
            Self::Memory => "memory",
            Self::Subagents => "subagents",
            Self::Plugin => "plugin",
            Self::Mcp => "mcp",
            Self::Skill => "skill",
            Self::Commands => "commands",
            Self::Hooks => "hooks",
            Self::DataSync => "dataSync",
            Self::Usage => "usage",
            Self::Projects => "projects",
            Self::Worktrees => "worktrees",
            Self::Archives => "archives",
            Self::Shares => "shares",
        }
    }

    pub fn group(self) -> SettingsGroup {
        match self {
            Self::General
            | Self::Appearance
            | Self::ModelProvider
            | Self::Browser
            | Self::ComputerUse
            | Self::RemoteDevices
            | Self::Shortcuts
            | Self::WorkspaceFileSearch => SettingsGroup::Basics,
            Self::Personalization
            | Self::AgentBehavior
            | Self::Memory
            | Self::Subagents
            | Self::Plugin
            | Self::Mcp
            | Self::Skill
            | Self::Commands
            | Self::Hooks => SettingsGroup::AgentCapabilities,
            Self::DataSync
            | Self::Usage
            | Self::Projects
            | Self::Worktrees
            | Self::Archives
            | Self::Shares => SettingsGroup::DataAndStats,
        }
    }

    pub fn is_hidden(self) -> bool {
        matches!(self, Self::WorkspaceFileSearch)
    }

    pub fn label(self, zh: bool) -> &'static str {
        match (self, zh) {
            (Self::General, true) => "常规",
            (Self::General, false) => "General",
            (Self::Appearance, true) => "外观",
            (Self::Appearance, false) => "Appearance",
            (Self::ModelProvider, true) => "模型设置",
            (Self::ModelProvider, false) => "Model settings",
            (Self::Browser, true) => "浏览器控制",
            (Self::Browser, false) => "Browser Use",
            (Self::ComputerUse, true) => "电脑控制",
            (Self::ComputerUse, false) => "Computer Use",
            (Self::RemoteDevices, true) => "远程设备",
            (Self::RemoteDevices, false) => "Remote devices",
            (Self::Shortcuts, true) => "键盘快捷键",
            (Self::Shortcuts, false) => "Keyboard Shortcuts",
            (Self::WorkspaceFileSearch, true) => "工作区搜索范围",
            (Self::WorkspaceFileSearch, false) => "Workspace Search Scope",
            (Self::Personalization, true) => "个性化",
            (Self::Personalization, false) => "Personalization",
            (Self::AgentBehavior, true) => "行为与工具",
            (Self::AgentBehavior, false) => "Behavior and tools",
            (Self::Memory, true) => "记忆",
            (Self::Memory, false) => "Memory",
            (Self::Subagents, true) => "子智能体",
            (Self::Subagents, false) => "Subagents",
            (Self::Plugin, true) => "插件",
            (Self::Plugin, false) => "Plugins",
            (Self::Mcp, true) => "MCP 服务器",
            (Self::Mcp, false) => "MCP Servers",
            (Self::Skill, true) => "技能",
            (Self::Skill, false) => "Skills",
            (Self::Commands, true) => "命令",
            (Self::Commands, false) => "Commands",
            (Self::Hooks, true) => "钩子",
            (Self::Hooks, false) => "Hooks",
            (Self::DataSync, true) => "数据同步",
            (Self::DataSync, false) => "Data sync",
            (Self::Usage, true) => "使用统计",
            (Self::Usage, false) => "Usage stats",
            (Self::Projects, true) => "项目管理",
            (Self::Projects, false) => "Project Management",
            (Self::Worktrees, true) => "Worktrees",
            (Self::Worktrees, false) => "Worktrees",
            (Self::Archives, true) => "归档管理",
            (Self::Archives, false) => "Archive management",
            (Self::Shares, true) => "分享管理",
            (Self::Shares, false) => "Shares",
        }
    }

    pub fn keywords(self) -> &'static str {
        match self {
            Self::General => "general system proxy terminal shell 常规 系统 代理 终端",
            Self::Appearance => "appearance theme locale font 外观 主题 语言 字体",
            Self::ModelProvider => {
                "model provider byok api key upstream coding plan 模型 供应商 密钥"
            }
            Self::Browser => "browser extension chrome automation 浏览器 扩展 自动化",
            Self::ComputerUse => {
                "computer use cua accessibility screen recording 电脑 控制 辅助功能 录屏"
            }
            Self::RemoteDevices => "remote devices ssh source server 远程 设备 服务器",
            Self::Shortcuts => "shortcuts keyboard keybindings 快捷键 键盘",
            Self::WorkspaceFileSearch => {
                "workspace file search ignore gitignore zcodeignore 工作区 搜索 忽略"
            }
            Self::Personalization => "personalization instructions agents.md custom 个性化 指令",
            Self::AgentBehavior => "agent behavior tools thinking reasoning 行为 工具 思考",
            Self::Memory => "memory user project 记忆",
            Self::Subagents => "subagents agents 子智能体 代理",
            Self::Plugin => "plugin plugins extensions store 插件 扩展 商店",
            Self::Mcp => "mcp servers model context protocol 服务器",
            Self::Skill => "skill skills 技能",
            Self::Commands => "commands slash custom 命令",
            Self::Hooks => "hooks events command 钩子 事件",
            Self::DataSync => "data sync sync settings backup 数据 同步",
            Self::Usage => "usage stats tokens cost coding plan 使用 统计 用量 费用",
            Self::Projects => "projects management storage size 项目 管理",
            Self::Worktrees => "worktrees git branch cleanup 工作树",
            Self::Archives => "archives archived sessions delete restore 归档 历史 会话",
            Self::Shares => "shares share links publish 分享 链接",
        }
    }
}

impl Default for SettingsSection {
    fn default() -> Self {
        Self::General
    }
}

impl SettingsGroup {
    pub fn label(self, zh: bool) -> &'static str {
        match (self, zh) {
            (Self::Basics, true) => "基础设置",
            (Self::Basics, false) => "Basics",
            (Self::AgentCapabilities, true) => "Agent 能力",
            (Self::AgentCapabilities, false) => "Agent capabilities",
            (Self::DataAndStats, true) => "数据与统计",
            (Self::DataAndStats, false) => "Data and statistics",
        }
    }
}

pub const BOTS_RECOVERY_SUCCESS_NOTICE: &str =
    "已备份并恢复，可以继续添加机器人。备份位于原文件同一目录。";
pub const WORKFLOW_LAUNCH_SUCCESS_NOTICE: &str = "已在新会话中启动工作流";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainView {
    Workspace,
    Automations,
    PluginStore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EcosystemModal {
    None,
    WebRemoteControl,
    Bots,
    Share,
}

impl Default for EcosystemModal {
    fn default() -> Self {
        Self::None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarViewMode {
    Projects,
    Grouped,
    Timeline,
    Unread,
}

impl Default for SidebarViewMode {
    fn default() -> Self {
        Self::Projects
    }
}

#[derive(Debug, Clone, Default)]
pub struct BotQrState {
    pub bot_id: String,
    pub provider: String,
    pub domain: String,
    pub session_id: String,
    pub qr_url: String,
    pub user_code: String,
    pub status: String,
    pub interval_ms: u64,
    pub expires_at_ms: u64,
    pub next_poll_ms: u64,
    pub in_flight: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct BotBindCode {
    pub bot_id: String,
    pub code: String,
    pub expires_at_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ShortcutRecording {
    pub command_id: String,
    pub binding_index: Option<usize>,
    pub preview: Option<String>,
    pub error: Option<String>,
    pub conflict_binding: Option<String>,
    pub conflict_owner: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutomationsTab {
    Automations,
    Workflows,
    OffPeak,
}

impl Default for AutomationsTab {
    fn default() -> Self {
        Self::Automations
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreTab {
    All,
    Public,
    Community,
    Personal,
    Sources,
}

impl Default for StoreTab {
    fn default() -> Self {
        Self::All
    }
}

/// Map an RPC method (or an already-domain key) to the m3 data/loading/error key.
pub fn domain_key_for(method: &str) -> &str {
    match method {
        "system.info" => "system",
        "instructions.get" | "instructions.save" => "instructions",
        "ignore.read" | "ignore.write" | "ignore.transform" => "ignore",
        "cua.status" => "cua",
        "cua.restartHelper" => "cuaRestart",
        "providers.get"
        | "providers.createFromTemplate"
        | "providers.saveCustom"
        | "providers.setEnabled"
        | "providers.deleteCustom"
        | "providers.reorder"
        | "providers.addModel"
        | "providers.updateModel"
        | "providers.deleteModel"
        | "providers.setFamilySelection" => "providers",
        "providers.getCodingPlanCredits" => "codingPlanCredits",
        "providers.test" => "providerTest",
        "memory.load" | "memory.save" | "memory.clear" => "memory",
        "memory.listProject" => "projectMemories",
        "memory.readProject" => "projectMemoryContent",
        "subagents.list"
        | "subagents.setEnabled"
        | "subagents.save"
        | "subagents.delete"
        | "subagents.setModelOverride" => "subagents",
        "plugins.list"
        | "plugins.setEnabled"
        | "plugins.install"
        | "plugins.uninstall"
        | "plugins.update"
        | "plugins.restoreBuiltin"
        | "plugins.configure"
        | "plugins.setTrust" => "plugins",
        "plugins.describe" => "pluginDetail",
        "plugins.sources" => "pluginSources",
        "mcp.list" | "mcp.save" | "mcp.delete" | "mcp.setTrust" => "mcp",
        "mcp.oauth" => "mcpOAuth",
        "skills.list" | "skills.setEnabled" | "skills.delete" | "skills.setCommon" => "skills",
        "commands.list" | "commands.save" | "commands.delete" | "commands.setEnabled" => "commands",
        "hooks.list" | "hooks.save" | "hooks.setTrust" => "hooks",
        "usage.get" => "usage",
        "usage.codingPlan" => "usageCodingPlan",
        "usage.reset" => "usageReset",
        "projects.list" | "projects.manage" => "projects",
        "worktrees.list" | "worktrees.remove" | "worktrees.prune" => "worktrees",
        "sync.status" => "sync",
        "remoteDevices.snapshot" => "remoteDevices",
        "shares.list" | "shares.mutate" => "shares",
        "shares.publish" => "sharePublished",
        "shares.capabilities" => "shareCaps",
        "shares.preflight" => "sharePreflight",
        "shares.getPreview" => "sharePreview",
        "shares.import" => "shareImport",
        "settingsSync.detect" => "settingsSyncDetect",
        "settingsSync.importSelected" | "settingsSync.copyClaudeAgents" => "settingsSyncAction",
        "automations.list" | "automations.mutate" => "automations",
        "automations.runs" => "automationRuns",
        "automations.offPeak" => "offPeakHistory",
        "automations.workflow" => "workflowDetail",
        "system.updateDataBaseDir" => "systemDataDir",
        "bots.list" | "bots.mutate" | "bots.save" | "bots.delete" => "bots",
        "settings.get" | "settings.update" => "settings",
        "browserExt.status"
        | "browserExt.start"
        | "browserExt.stop"
        | "browserExt.tabs"
        | "browserExt.describe"
        | "browserExt.execute" => "browser",
        "sessions.list" => "sessions",
        _ => method.split('.').next().unwrap_or(method),
    }
}

pub struct M3State {
    pub section: SettingsSection,
    pub settings_search: TextEdit,
    pub ecosystem_modal: EcosystemModal,
    pub automations_tab: AutomationsTab,
    pub store_tab: StoreTab,
    pub loading: HashSet<String>,
    pub errors: HashMap<String, String>,
    pub status_notice: Option<String>,
    pub data: HashMap<String, Value>,

    // General (proxy / terminal) form synced from official settings when clean.
    pub proxy_url: TextEdit,
    pub proxy_no_proxy: TextEdit,
    pub proxy_ca_cert: TextEdit,
    pub terminal_font: TextEdit,
    pub general_dirty: bool,
    pub general_synced: bool,

    // Workspace file-search ignore editor.
    pub ignore_editor: TextEdit,
    pub ignore_dirty: bool,
    pub ignore_loaded: bool,

    // Personalization (AGENTS.md).
    pub instructions_editor: TextEdit,
    pub instructions_dirty: bool,
    pub instructions_max_bytes: usize,
    pub instructions_path: String,

    // Memory.
    pub memory_editor: TextEdit,
    pub memory_dirty: bool,
    pub selected_project_memory: Option<String>,

    // BYOK provider form (byok_api_key is write-only).
    pub byok_form_open: bool,
    pub byok_edit_id: Option<String>,
    pub byok_label: TextEdit,
    pub byok_base_url: TextEdit,
    pub byok_api_format: String,
    pub byok_api_key: TextEdit,
    pub byok_models: TextEdit,

    // ModelProvider 1:1 split pane / template / editor / model form.
    pub mp_selected_id: Option<String>,
    pub mp_adding_template: bool,
    pub mp_template_search: TextEdit,
    pub mp_edit_name: TextEdit,
    pub mp_edit_base_url: TextEdit,
    pub mp_edit_api_format: String,
    pub mp_edit_api_key: TextEdit,
    pub mp_edit_headers: TextEdit,
    pub mp_edit_loaded_id: Option<String>,
    pub mp_model_form_open: bool,
    pub mp_model_edit_id: Option<String>,
    pub mp_model_id: TextEdit,
    pub mp_model_name: TextEdit,
    pub mp_model_context: TextEdit,
    pub mp_model_max_out: TextEdit,
    pub mp_model_vision: bool,
    pub mp_model_reasoning: bool,
    pub mp_model_tools: bool,
    pub mp_family_mode_open: bool,

    // Usage stats 1:1 tabs / range / chart controls.
    pub usage_tab: String,
    pub usage_range: String,
    pub usage_heatmap_mode: String,
    pub usage_cp_metric: String,
    pub usage_cp_group: String,
    pub usage_reset_confirm: bool,

    // Automations / Workflows / Off-Peak 1:1 state.
    pub auto_page_tab: String,
    pub auto_inner_tab: String,
    pub auto_status_filter: String,
    pub auto_editing_id: Option<String>,
    pub auto_edit_unit: String,
    pub auto_edit_interval: TextEdit,
    pub auto_edit_hour: TextEdit,
    pub auto_edit_minute: TextEdit,
    pub auto_edit_days: HashSet<u8>,
    pub auto_edit_recurring: bool,
    pub auto_edit_max_runs: TextEdit,
    pub auto_edit_workspace: Option<String>,
    pub auto_runs_open_id: Option<String>,
    pub auto_create_menu_open: bool,
    pub wf_selected_id: Option<String>,
    pub wf_launch_id: Option<String>,
    pub wf_launch_args: HashMap<String, TextEdit>,
    pub pending_workflow_launch_session: Option<String>,
    pub wf_meta_editing: bool,
    pub wf_meta_name: TextEdit,
    pub wf_meta_desc: TextEdit,
    pub offpeak_form_open: bool,
    pub offpeak_title: TextEdit,
    pub offpeak_prompt: TextEdit,
    pub offpeak_workspace: Option<String>,
    pub offpeak_permission_mode: String,
    pub offpeak_model_id: String,
    pub offpeak_reasoning: String,
    pub offpeak_tab: String,

    // Shortcuts search.
    pub shortcuts_search: TextEdit,

    // Subagent form.
    pub subagent_form_open: bool,
    pub subagent_edit_id: Option<String>,
    pub subagent_name: TextEdit,
    pub subagent_desc: TextEdit,
    pub subagent_model: TextEdit,
    pub subagent_instructions: TextEdit,
    pub subagent_tools: TextEdit,
    pub subagent_thought: String,
    pub subagent_perm: String,

    // Plugin / Store / Skill / Command / Project searches.
    pub plugin_search: TextEdit,
    pub store_search: TextEdit,
    pub skill_search: TextEdit,
    pub command_search: TextEdit,
    pub project_search: TextEdit,
    pub selected_store_plugin: Option<String>,

    // Plugin Store 1:1 view state.
    pub ps_view: String,
    pub ps_segment: String,
    pub ps_expanded_cats: HashSet<String>,
    pub ps_sources_open: bool,
    pub ps_add_source_url: TextEdit,
    pub ps_add_source_name: TextEdit,
    pub ps_config_plugin_id: Option<String>,
    pub ps_config_json: TextEdit,
    pub ps_auto_refreshed: bool,

    // MCP form (mcp_env_text / mcp_headers_text are write-only).
    pub mcp_form_open: bool,
    pub mcp_name: TextEdit,
    pub mcp_transport: String,
    pub mcp_command: TextEdit,
    pub mcp_args: TextEdit,
    pub mcp_url: TextEdit,
    pub mcp_env_text: TextEdit,
    pub mcp_headers_text: TextEdit,

    // Command form.
    pub cmd_form_open: bool,
    pub cmd_edit_mode: bool,
    pub cmd_name: TextEdit,
    pub cmd_desc: TextEdit,
    pub cmd_hint: TextEdit,
    pub cmd_body: TextEdit,

    // Hook form.
    pub hook_form_open: bool,
    pub hook_event: TextEdit,
    pub hook_matcher: TextEdit,
    pub hook_command: TextEdit,
    pub hook_type: String,
    pub hook_args: TextEdit,
    pub hook_shell: TextEdit,
    pub hook_timeout: TextEdit,
    pub hook_async: bool,
    pub hook_status_msg: TextEdit,

    // Automation form.
    pub auto_form_open: bool,
    pub auto_title: TextEdit,
    pub auto_prompt: TextEdit,
    pub auto_schedule: TextEdit,

    // Bot form (bot_secret is write-only; legacy inline form fields kept).
    pub bot_form_open: bool,
    pub bot_name: TextEdit,
    pub bot_provider: String,
    pub bot_secret: TextEdit,

    // 1:1 Bots dialog state (bots_token_edit is write-only, cleared on save OK).
    pub bots_selected_id: Option<String>,
    pub bots_creating: bool,
    pub bots_creating_provider: Option<String>,
    pub bots_entry_provider: Option<String>,
    pub bots_rename_active: bool,
    pub bots_rename_edit: TextEdit,
    pub bots_token_edit: TextEdit,
    pub bots_qr: Option<BotQrState>,
    pub bots_bind_code: Option<BotBindCode>,
    pub bots_confirm_delete: Option<(String, String)>,
    pub bots_confirm_recover: bool,
    pub bots_recovering: bool,
    pub bots_saving_groups: HashSet<String>,
    pub bots_retrying_delivery: HashSet<String>,

    // Keyboard shortcuts recording / key-search state.
    pub shortcut_recording: Option<ShortcutRecording>,
    pub shortcut_key_search_armed: bool,
    pub shortcut_key_search_binding: Option<String>,
    pub shortcut_saving: bool,
    pub shortcut_save_failed: bool,

    // Share form / dialog 1:1 state.
    pub share_visibility: String,
    pub share_importable: bool,
    pub share_expires_days: u32,
    pub share_mode: String,
    pub share_selected_turns: HashSet<String>,
    pub share_disclosed: bool,
    pub share_progress_pct: Option<u8>,
    pub share_progress_stage: String,
    pub share_import_open: bool,
    pub share_import_url: TextEdit,

    // External import dialog state.
    pub import_modal_open: bool,
    pub import_selected_ids: HashSet<String>,

    // Generic 2-step delete confirmation tag.
    pub confirm_delete_key: Option<String>,

    // Pending request context used to attach response-only feedback.
    pending_project_measure: Option<String>,
    pending_bot_action: Option<String>,
    pending_bot_requests: HashMap<u64, BotRequestContext>,
    pending_request_hints: HashMap<u64, PendingRequestHint>,
    bot_followups: Vec<(&'static str, Value)>,
    pub(crate) bots_next_status_ms: u64,
    pub(crate) bots_status_in_flight: bool,
    pub(crate) bots_bind_countdown_sec: Option<u64>,
}

#[derive(Debug, Clone, Default)]
struct PendingRequestHint {
    action: String,
    target_id: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct BotRequestContext {
    action: String,
    bot_id: Option<String>,
    provider: Option<String>,
    group_id: Option<String>,
    delivery_id: Option<String>,
    secret_save: bool,
}

impl Default for M3State {
    fn default() -> Self {
        Self {
            section: SettingsSection::General,
            settings_search: TextEdit::new(""),
            ecosystem_modal: EcosystemModal::None,
            automations_tab: AutomationsTab::Automations,
            store_tab: StoreTab::All,
            loading: HashSet::new(),
            errors: HashMap::new(),
            status_notice: None,
            data: HashMap::new(),
            proxy_url: TextEdit::new(""),
            proxy_no_proxy: TextEdit::new(""),
            proxy_ca_cert: TextEdit::new(""),
            terminal_font: TextEdit::new(""),
            general_dirty: false,
            general_synced: false,
            ignore_editor: TextEdit::new(""),
            ignore_dirty: false,
            ignore_loaded: false,
            instructions_editor: TextEdit::new(""),
            instructions_dirty: false,
            instructions_max_bytes: 0,
            instructions_path: String::new(),
            memory_editor: TextEdit::new(""),
            memory_dirty: false,
            selected_project_memory: None,
            byok_form_open: false,
            byok_edit_id: None,
            byok_label: TextEdit::new(""),
            byok_base_url: TextEdit::new(""),
            byok_api_format: "openai".to_string(),
            byok_api_key: TextEdit::new(""),
            byok_models: TextEdit::new(""),
            mp_selected_id: None,
            mp_adding_template: false,
            mp_template_search: TextEdit::new(""),
            mp_edit_name: TextEdit::new(""),
            mp_edit_base_url: TextEdit::new(""),
            mp_edit_api_format: "openai".to_string(),
            mp_edit_api_key: TextEdit::new(""),
            mp_edit_headers: TextEdit::new(""),
            mp_edit_loaded_id: None,
            mp_model_form_open: false,
            mp_model_edit_id: None,
            mp_model_id: TextEdit::new(""),
            mp_model_name: TextEdit::new(""),
            mp_model_context: TextEdit::new(""),
            mp_model_max_out: TextEdit::new(""),
            mp_model_vision: false,
            mp_model_reasoning: false,
            mp_model_tools: true,
            mp_family_mode_open: false,
            usage_tab: "app".to_string(),
            usage_range: "7d".to_string(),
            usage_heatmap_mode: "daily".to_string(),
            usage_cp_metric: "credits".to_string(),
            usage_cp_group: "model".to_string(),
            usage_reset_confirm: false,
            auto_page_tab: "automations".to_string(),
            auto_inner_tab: "scheduled".to_string(),
            auto_status_filter: "all".to_string(),
            auto_editing_id: None,
            auto_edit_unit: "day".to_string(),
            auto_edit_interval: TextEdit::new("1"),
            auto_edit_hour: TextEdit::new("09"),
            auto_edit_minute: TextEdit::new("00"),
            auto_edit_days: HashSet::new(),
            auto_edit_recurring: true,
            auto_edit_max_runs: TextEdit::new(""),
            auto_edit_workspace: None,
            auto_runs_open_id: None,
            auto_create_menu_open: false,
            wf_selected_id: None,
            wf_launch_id: None,
            wf_launch_args: HashMap::new(),
            pending_workflow_launch_session: None,
            wf_meta_editing: false,
            wf_meta_name: TextEdit::new(""),
            wf_meta_desc: TextEdit::new(""),
            offpeak_form_open: false,
            offpeak_title: TextEdit::new(""),
            offpeak_prompt: TextEdit::new(""),
            offpeak_workspace: None,
            offpeak_permission_mode: "guarded".to_string(),
            offpeak_model_id: String::new(),
            offpeak_reasoning: "medium".to_string(),
            offpeak_tab: "tasks".to_string(),
            shortcuts_search: TextEdit::new(""),
            subagent_form_open: false,
            subagent_edit_id: None,
            subagent_name: TextEdit::new(""),
            subagent_desc: TextEdit::new(""),
            subagent_model: TextEdit::new(""),
            subagent_instructions: TextEdit::new(""),
            subagent_tools: TextEdit::new(""),
            subagent_thought: String::new(),
            subagent_perm: String::new(),
            plugin_search: TextEdit::new(""),
            store_search: TextEdit::new(""),
            skill_search: TextEdit::new(""),
            command_search: TextEdit::new(""),
            project_search: TextEdit::new(""),
            selected_store_plugin: None,
            ps_view: "store".to_string(),
            ps_segment: "public".to_string(),
            ps_expanded_cats: HashSet::new(),
            ps_sources_open: false,
            ps_add_source_url: TextEdit::new(""),
            ps_add_source_name: TextEdit::new(""),
            ps_config_plugin_id: None,
            ps_config_json: TextEdit::new(""),
            ps_auto_refreshed: false,
            mcp_form_open: false,
            mcp_name: TextEdit::new(""),
            mcp_transport: "stdio".to_string(),
            mcp_command: TextEdit::new(""),
            mcp_args: TextEdit::new(""),
            mcp_url: TextEdit::new(""),
            mcp_env_text: TextEdit::new(""),
            mcp_headers_text: TextEdit::new(""),
            cmd_form_open: false,
            cmd_edit_mode: false,
            cmd_name: TextEdit::new(""),
            cmd_desc: TextEdit::new(""),
            cmd_hint: TextEdit::new(""),
            cmd_body: TextEdit::new(""),
            hook_form_open: false,
            hook_event: TextEdit::new(""),
            hook_matcher: TextEdit::new(""),
            hook_command: TextEdit::new(""),
            hook_type: "command".to_string(),
            hook_args: TextEdit::new(""),
            hook_shell: TextEdit::new(""),
            hook_timeout: TextEdit::new(""),
            hook_async: false,
            hook_status_msg: TextEdit::new(""),
            auto_form_open: false,
            auto_title: TextEdit::new(""),
            auto_prompt: TextEdit::new(""),
            auto_schedule: TextEdit::new(""),
            bot_form_open: false,
            bot_name: TextEdit::new(""),
            bot_provider: "feishu".to_string(),
            bot_secret: TextEdit::new(""),
            bots_selected_id: None,
            bots_creating: false,
            bots_creating_provider: None,
            bots_entry_provider: None,
            bots_rename_active: false,
            bots_rename_edit: TextEdit::new(""),
            bots_token_edit: TextEdit::new(""),
            bots_qr: None,
            bots_bind_code: None,
            bots_confirm_delete: None,
            bots_confirm_recover: false,
            bots_recovering: false,
            bots_saving_groups: HashSet::new(),
            bots_retrying_delivery: HashSet::new(),
            shortcut_recording: None,
            shortcut_key_search_armed: false,
            shortcut_key_search_binding: None,
            shortcut_saving: false,
            shortcut_save_failed: false,
            share_visibility: "link".to_string(),
            share_importable: false,
            share_expires_days: 7,
            share_mode: "all".to_string(),
            share_selected_turns: HashSet::new(),
            share_disclosed: false,
            share_progress_pct: None,
            share_progress_stage: String::new(),
            share_import_open: false,
            share_import_url: TextEdit::new(""),
            import_modal_open: false,
            import_selected_ids: HashSet::new(),
            confirm_delete_key: None,
            pending_project_measure: None,
            pending_bot_action: None,
            pending_bot_requests: HashMap::new(),
            pending_request_hints: HashMap::new(),
            bot_followups: Vec::new(),
            bots_next_status_ms: 0,
            bots_status_in_flight: false,
            bots_bind_countdown_sec: None,
        }
    }
}

impl M3State {
    /// Remember request context needed to enrich mutation responses that do
    /// not echo their action/project id (projects.manage measure / bots test).
    /// For bots.mutate requests the context is keyed by bridge request id so
    /// concurrent status / QR polling responses cannot be confused.
    pub fn note_request(&mut self, method: &str, params: &Value, request_id: Option<u64>) {
        match method {
            "projects.manage" => {
                if params.get("action").and_then(Value::as_str) == Some("measure") {
                    self.pending_project_measure = params
                        .get("projectId")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(ToOwned::to_owned);
                } else {
                    self.pending_project_measure = None;
                }
            }
            "bots.mutate" => {
                let payload = params.get("payload").filter(|value| value.is_object());
                let get_str = |key: &str| {
                    params
                        .get(key)
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(ToOwned::to_owned)
                        .or_else(|| {
                            payload
                                .and_then(|value| value.get(key))
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|value| !value.is_empty())
                                .map(ToOwned::to_owned)
                        })
                };
                let action = params
                    .get("action")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let bot_id = get_str("id").or_else(|| get_str("botId"));
                let provider = get_str("provider").or_else(|| get_str("domain"));
                let group_id = get_str("chatId").or_else(|| get_str("groupId"));
                let delivery_id = get_str("deliveryId");
                let secret_save = action == "save"
                    && payload.is_some_and(|value| {
                        let nested_bot = value
                            .get("bot")
                            .filter(|nested| nested.is_object())
                            .unwrap_or(value);
                        [
                            "credentialValue",
                            "secret",
                            "token",
                            "botToken",
                            "appSecret",
                            "webhookSecretValue",
                        ]
                        .iter()
                        .any(|key| {
                            value
                                .get(*key)
                                .or_else(|| nested_bot.get(*key))
                                .and_then(Value::as_str)
                                .is_some_and(|text| !text.trim().is_empty())
                        })
                    });
                match action.as_str() {
                    "setGroupEnabled" => {
                        if let Some(group_id) = group_id.clone() {
                            self.bots_saving_groups.insert(group_id);
                        }
                    }
                    "retryPrivateDelivery" => {
                        if let Some(delivery_id) = delivery_id.clone() {
                            self.bots_retrying_delivery.insert(delivery_id);
                        }
                    }
                    "recoverStorage" => {
                        self.bots_recovering = true;
                        self.bots_confirm_recover = false;
                    }
                    "status" => {
                        if request_id.is_some() {
                            self.bots_status_in_flight = true;
                        }
                    }
                    "beginFeishu" | "beginWeixin" => {
                        let provider = if action == "beginFeishu" {
                            provider.clone().unwrap_or_else(|| "feishu".to_string())
                        } else {
                            "weixin".to_string()
                        };
                        let bot_id = bot_id.clone().unwrap_or_default();
                        let needs_placeholder = !bot_id.is_empty()
                            && self
                                .bots_qr
                                .as_ref()
                                .is_none_or(|qr| qr.bot_id != bot_id || qr.status != "starting");
                        if needs_placeholder {
                            let interval_ms = if provider == "weixin" { 3000 } else { 5000 };
                            self.bots_qr = Some(BotQrState {
                                bot_id,
                                provider: provider.clone(),
                                domain: provider,
                                status: "starting".to_string(),
                                interval_ms,
                                ..Default::default()
                            });
                        }
                    }
                    _ => {}
                }
                self.pending_bot_action = if action.is_empty() {
                    None
                } else {
                    Some(action.clone())
                };
                if let Some(request_id) = request_id {
                    self.pending_bot_requests.insert(
                        request_id,
                        BotRequestContext {
                            action,
                            bot_id,
                            provider,
                            group_id,
                            delivery_id,
                            secret_save,
                        },
                    );
                }
            }
            _ => {}
        }
        if let Some(request_id) = request_id {
            let action = params
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let target_id = ["pluginId", "automationId", "id", "sourceId", "serverName"]
                .iter()
                .find_map(|key| {
                    params
                        .get(*key)
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(ToOwned::to_owned)
                        .or_else(|| {
                            params
                                .get("payload")
                                .and_then(|payload| payload.get(*key))
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|value| !value.is_empty())
                                .map(ToOwned::to_owned)
                        })
                });
            self.pending_request_hints
                .insert(request_id, PendingRequestHint { action, target_id });
        }
    }

    pub fn take_followup(&mut self) -> Option<(&'static str, Value)> {
        if self.bot_followups.is_empty() {
            None
        } else {
            Some(self.bot_followups.remove(0))
        }
    }

    pub fn bot_allows_auto_bind(&self, bot_id: &str) -> bool {
        if self.bots_selected_id.as_deref() != Some(bot_id) {
            return false;
        }
        let Some(bot) = self.cached_bot(bot_id) else {
            return false;
        };
        let provider = bot_provider(&bot);
        if !matches!(provider.as_str(), "feishu" | "lark" | "telegram") {
            return false;
        }
        if !bot_has_secret(&bot) || bot_is_bound(&bot) {
            return false;
        }
        if matches!(provider.as_str(), "feishu" | "lark") {
            let runtime_error = self
                .data
                .get("bots")
                .and_then(|data| data.get("runtime"))
                .and_then(Value::as_array)
                .is_some_and(|runtime| {
                    runtime.iter().any(|entry| {
                        json_str(entry, "botId") == Some(bot_id)
                            && json_str(entry, "status") == Some("error")
                    })
                });
            if runtime_error {
                return false;
            }
        }
        true
    }

    pub fn needs_bot_states_refresh(&self) -> bool {
        let Some(selected) = self.bots_selected_id.as_deref() else {
            return false;
        };
        let Some(bot) = self.cached_bot(selected) else {
            return false;
        };
        if bot_provider(&bot) != "weixin" || !bot_has_secret(&bot) {
            return false;
        }
        let states = self
            .data
            .get("bots")
            .and_then(|data| data.get("botStates"))
            .and_then(Value::as_array);
        !states.is_some_and(|states| {
            states.iter().any(|state| {
                json_str(state, "botId") == Some(selected)
                    && state
                        .get("weixinActivatedAt")
                        .and_then(Value::as_u64)
                        .is_some()
            })
        })
    }

    pub fn bind_code_params(&self, bot_id: &str) -> Value {
        let allowed_workspaces = self
            .cached_bot(bot_id)
            .and_then(|bot| bot.get("allowedWorkspaces").cloned())
            .unwrap_or_else(|| json!(["*"]));
        json!({
            "action": "createBindCode",
            "id": bot_id,
            "payload": {
                "botId": bot_id,
                "ttlMs": 30000,
                "allowedWorkspaces": allowed_workspaces,
            }
        })
    }

    pub fn clear_loading(&mut self, key_or_method: &str) {
        self.loading.remove(key_or_method);
        let domain = domain_key_for(key_or_method);
        self.loading.remove(domain);
    }

    /// Sync General proxy/terminal editors from official AppSettings when the
    /// user has no unsaved edits in that form.
    pub fn sync_general_from_settings(&mut self, settings: &Value) {
        let Some(obj) = settings.as_object() else {
            return;
        };
        self.general_synced = true;
        if self.general_dirty {
            return;
        }
        let text = |key: &str| obj.get(key).and_then(Value::as_str).unwrap_or("");
        self.proxy_url.replace_text(text("httpProxy"));
        self.proxy_no_proxy.replace_text(text("httpProxyNoProxy"));
        self.proxy_ca_cert.replace_text(text("httpProxyCaCertPath"));
        self.terminal_font.replace_text(text("terminalFontFamily"));
    }

    pub fn handle_m3_error(&mut self, method: &str, message: &str) {
        self.handle_m3_error_with_id(method, None, message);
    }

    pub fn handle_m3_error_with_id(
        &mut self,
        method: &str,
        request_id: Option<u64>,
        message: &str,
    ) {
        if let Some(request_id) = request_id {
            self.pending_request_hints.remove(&request_id);
        }
        match method {
            "projects.manage" => self.pending_project_measure = None,
            "settings.update" => {
                if self.shortcut_saving {
                    self.shortcut_saving = false;
                    self.shortcut_save_failed = true;
                }
            }
            "bots.mutate" => {
                let context = request_id
                    .and_then(|id| self.pending_bot_requests.remove(&id))
                    .or_else(|| {
                        self.pending_bot_action
                            .take()
                            .map(|action| BotRequestContext {
                                action,
                                ..Default::default()
                            })
                    });
                if let Some(context) = context {
                    self.handle_bot_error(&context, message);
                } else {
                    self.bots_recovering = false;
                    self.bots_status_in_flight = false;
                    if let Some(qr) = self.bots_qr.as_mut() {
                        qr.in_flight = false;
                    }
                }
            }
            _ => {}
        }
        self.clear_loading(method);
        let domain = domain_key_for(method).to_string();
        let message = if message.trim().is_empty() {
            "Request failed".to_string()
        } else {
            message.to_string()
        };
        self.errors.insert(domain.clone(), message.clone());
        self.errors.insert(method.to_string(), message);
    }

    /// Store the latest response, sync editor buffers when clean, clear
    /// write-only secret inputs after successful saves, and return the refresh
    /// RPC (if any) for state.rs to dispatch.
    pub fn handle_m3_response(
        &mut self,
        method: &str,
        result: &Value,
    ) -> Option<(&'static str, Value)> {
        self.handle_m3_response_with_id(method, None, result)
    }

    pub fn handle_m3_response_with_id(
        &mut self,
        method: &str,
        request_id: Option<u64>,
        result: &Value,
    ) -> Option<(&'static str, Value)> {
        self.clear_loading(method);
        let key = domain_key_for(method).to_string();
        self.errors.remove(&key);
        self.errors.remove(method);
        let request_hint = request_id
            .and_then(|id| self.pending_request_hints.remove(&id))
            .unwrap_or_default();
        let request_action = request_hint.action.clone();
        let request_target = request_hint.target_id.clone();
        let preserve_cached_data = matches!(
            method,
            "providers.createFromTemplate"
                | "providers.saveCustom"
                | "providers.setEnabled"
                | "providers.deleteCustom"
                | "providers.reorder"
                | "providers.addModel"
                | "providers.updateModel"
                | "providers.deleteModel"
                | "providers.setFamilySelection"
                | "automations.runs"
                | "automations.offPeak"
                | "automations.workflow"
                | "plugins.sources"
                | "plugins.configure"
                | "plugins.setTrust"
                | "settingsSync.importSelected"
                | "settingsSync.copyClaudeAgents"
                | "subagents.setModelOverride"
                | "skills.setCommon"
        );
        if method != "bots.mutate" && !preserve_cached_data {
            self.data.insert(key, result.clone());
        }

        let success = result.get("ok").and_then(Value::as_bool).unwrap_or(true);
        let pending_bot_action = if method == "bots.mutate" {
            self.pending_bot_action.take()
        } else {
            None
        };
        let bot_context = if method == "bots.mutate" {
            request_id
                .and_then(|id| self.pending_bot_requests.remove(&id))
                .or_else(|| {
                    pending_bot_action.clone().map(|action| BotRequestContext {
                        action,
                        ..Default::default()
                    })
                })
        } else {
            None
        };
        let bot_action = bot_context
            .as_ref()
            .map(|context| context.action.clone())
            .unwrap_or_default();

        match method {
            "instructions.get" => {
                if !self.instructions_dirty {
                    if let Some(content) = result.get("content").and_then(Value::as_str) {
                        self.instructions_editor.replace_text(content);
                    }
                }
                if let Some(max_bytes) = result.get("maxBytes").and_then(Value::as_u64) {
                    self.instructions_max_bytes = max_bytes as usize;
                }
                if let Some(path) = result.get("path").and_then(Value::as_str) {
                    self.instructions_path = path.to_string();
                }
            }
            "instructions.save" => {
                if success {
                    self.instructions_dirty = false;
                }
            }
            "ignore.read" => {
                if !self.ignore_dirty {
                    if let Some(content) = result.get("content").and_then(Value::as_str) {
                        self.ignore_editor.replace_text(content);
                    }
                }
                self.ignore_loaded = true;
            }
            "ignore.write" => {
                if success {
                    self.ignore_dirty = false;
                }
            }
            "ignore.transform" => {
                if success {
                    self.ignore_dirty = false;
                    if let Some(content) = result.get("content").and_then(Value::as_str) {
                        if !self.ignore_dirty {
                            self.ignore_editor.replace_text(content);
                        }
                    }
                }
            }
            "memory.load" => {
                if !self.memory_dirty {
                    if let Some(content) = result.get("content").and_then(Value::as_str) {
                        self.memory_editor.replace_text(content);
                    }
                }
            }
            "memory.save" | "memory.clear" => {
                if success {
                    self.memory_dirty = false;
                }
            }
            "settings.get" | "settings.update" => {
                if let Some(settings) = result.get("settings") {
                    self.sync_general_from_settings(settings);
                }
                if method == "settings.update" && self.shortcut_saving {
                    self.shortcut_saving = false;
                    self.shortcut_save_failed = false;
                }
            }
            "cua.restartHelper" => {
                if let Some(message) = result
                    .get("message")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|message| !message.is_empty())
                {
                    self.status_notice = Some(message.to_string());
                }
            }
            "projects.manage" => {
                let measure_id = self
                    .pending_project_measure
                    .take()
                    .or_else(|| {
                        result
                            .get("projectId")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                    })
                    .or_else(|| {
                        result
                            .get("result")
                            .and_then(|value| value.get("projectId"))
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                    });
                if let Some(project_id) = measure_id {
                    let size_bytes =
                        result.get("sizeBytes").and_then(Value::as_u64).or_else(|| {
                            result
                                .get("result")
                                .and_then(|value| value.get("sizeBytes"))
                                .and_then(Value::as_u64)
                        });
                    if let Some(size_bytes) = size_bytes {
                        let sizes = self
                            .data
                            .entry("projectSizes".to_string())
                            .or_insert_with(|| Value::Object(serde_json::Map::new()));
                        if let Some(map) = sizes.as_object_mut() {
                            map.insert(project_id, json!(size_bytes));
                        }
                    }
                }
            }
            "automations.runs" => {
                let payload = response_payload(result);
                let has_runs = payload.get("runs").is_some() || result.get("runs").is_some();
                if request_action != "delete" || has_runs {
                    self.data
                        .insert("automationRuns".to_string(), result.clone());
                }
            }
            "automations.offPeak" => {
                let payload = response_payload(result);
                let has_history =
                    payload.get("history").is_some() || result.get("history").is_some();
                if request_action == "history" || has_history {
                    self.data
                        .insert("offPeakHistory".to_string(), result.clone());
                }
            }
            "automations.workflow" => {
                let payload = response_payload(result);
                let has_workflow =
                    payload.get("workflow").is_some() || result.get("workflow").is_some();
                let has_runs = payload.get("runs").is_some() || result.get("runs").is_some();
                if matches!(request_action.as_str(), "get" | "updateMeta" | "move") || has_workflow
                {
                    self.data
                        .insert("workflowDetail".to_string(), result.clone());
                }
                if request_action == "listRuns" || has_runs {
                    self.data.insert("workflowRuns".to_string(), result.clone());
                }
                if success && request_action == "launch" {
                    let session_id = payload
                        .get("sessionId")
                        .or_else(|| result.get("sessionId"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|session_id| !session_id.is_empty())
                        .map(ToOwned::to_owned);
                    if let Some(session_id) = session_id {
                        self.status_notice = Some(WORKFLOW_LAUNCH_SUCCESS_NOTICE.to_string());
                        self.wf_launch_id = None;
                        self.wf_launch_args.clear();
                        self.pending_workflow_launch_session = Some(session_id);
                    }
                }
            }
            "plugins.sources" => {
                self.data
                    .insert("pluginSources".to_string(), result.clone());
            }
            "bots.list" => {
                self.handle_bots_list_response(result);
            }
            "bots.mutate" => {
                self.handle_bots_mutate_response(bot_context.as_ref(), result, success);
            }
            _ => {}
        }

        if success {
            match method {
                "providers.saveCustom" => {
                    self.byok_api_key.clear();
                    self.mp_edit_api_key.clear();
                    self.mp_edit_headers.clear();
                }
                "providers.createFromTemplate" => {
                    let payload = response_payload(result);
                    let provider = payload
                        .get("provider")
                        .filter(|value| value.is_object())
                        .or_else(|| result.get("provider").filter(|value| value.is_object()));
                    let provider_id = provider
                        .and_then(|value| {
                            value
                                .get("id")
                                .or_else(|| value.get("providerId"))
                                .and_then(Value::as_str)
                        })
                        .or_else(|| {
                            payload
                                .get("providerId")
                                .or_else(|| payload.get("id"))
                                .and_then(Value::as_str)
                        })
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(ToOwned::to_owned);
                    if let Some(provider_id) = provider_id {
                        self.mp_selected_id = Some(provider_id);
                    }
                    self.mp_adding_template = false;
                    self.mp_template_search.clear();
                    self.mp_family_mode_open = false;
                    self.mp_edit_loaded_id = None;
                    self.mp_edit_api_key.clear();
                    self.mp_edit_headers.clear();
                    self.mp_model_form_open = false;
                    self.mp_model_edit_id = None;
                }
                "providers.addModel" | "providers.updateModel" => {
                    self.mp_model_form_open = false;
                    self.mp_model_edit_id = None;
                    self.mp_model_id.clear();
                    self.mp_model_name.clear();
                    self.mp_model_context.clear();
                    self.mp_model_max_out.clear();
                }
                "providers.deleteModel" => {
                    let payload = response_payload(result);
                    if let Some(model_id) = payload
                        .get("modelId")
                        .or_else(|| payload.get("id"))
                        .and_then(Value::as_str)
                    {
                        if self.mp_model_edit_id.as_deref() == Some(model_id) {
                            self.mp_model_form_open = false;
                            self.mp_model_edit_id = None;
                        }
                    }
                }
                "providers.setFamilySelection" => {
                    self.mp_family_mode_open = false;
                }
                "bots.mutate" => {
                    if bot_action.is_empty() || bot_action == "save" || bot_action == "toggle" {
                        self.bot_secret.clear();
                    }
                    if bot_action.is_empty() || bot_action == "save" {
                        self.bots_token_edit.clear();
                    }
                }
                "mcp.save" => {
                    self.mcp_env_text.clear();
                    self.mcp_headers_text.clear();
                }
                _ => {}
            }
        }

        if !success {
            return None;
        }
        match method {
            "instructions.save" => Some(("instructions.get", json!({}))),
            "ignore.write" => Some(("ignore.read", json!({}))),
            "cua.restartHelper" => Some(("cua.status", json!({}))),
            "providers.createFromTemplate"
            | "providers.saveCustom"
            | "providers.setEnabled"
            | "providers.deleteCustom"
            | "providers.reorder"
            | "providers.addModel"
            | "providers.updateModel"
            | "providers.deleteModel"
            | "providers.setFamilySelection" => Some(("providers.get", json!({}))),
            "memory.save" | "memory.clear" => Some(("memory.load", json!({}))),
            "subagents.setEnabled" | "subagents.save" | "subagents.delete" => {
                Some(("subagents.list", json!({})))
            }
            "plugins.setEnabled"
            | "plugins.install"
            | "plugins.uninstall"
            | "plugins.update"
            | "plugins.restoreBuiltin" => Some(("plugins.list", json!({ "includeStore": true }))),
            "mcp.save" | "mcp.delete" | "mcp.setTrust" => Some(("mcp.list", json!({}))),
            "skills.setEnabled" | "skills.delete" => Some(("skills.list", json!({}))),
            "commands.save" | "commands.delete" | "commands.setEnabled" => {
                Some(("commands.list", json!({ "includeDisabled": true })))
            }
            "hooks.save" | "hooks.setTrust" => Some(("hooks.list", json!({}))),
            "projects.manage" => Some(("projects.list", json!({}))),
            "worktrees.remove" | "worktrees.prune" => Some(("worktrees.list", json!({}))),
            "shares.publish" | "shares.mutate" | "shares.import" => {
                Some(("shares.list", json!({})))
            }
            "automations.mutate" => Some(("automations.list", json!({}))),
            "automations.runs" => {
                let has_runs =
                    response_payload(result).get("runs").is_some() || result.get("runs").is_some();
                let delete_like =
                    request_action == "delete" || (request_action.is_empty() && !has_runs);
                if delete_like {
                    let automation_id = request_target
                        .clone()
                        .or_else(|| self.auto_runs_open_id.clone());
                    if let Some(automation_id) = automation_id {
                        Some((
                            "automations.runs",
                            json!({ "action": "list", "automationId": automation_id }),
                        ))
                    } else {
                        Some(("automations.list", json!({})))
                    }
                } else {
                    None
                }
            }
            "automations.offPeak" => {
                let history_response = request_action == "history"
                    || (request_action.is_empty()
                        && (response_payload(result).get("history").is_some()
                            || result.get("history").is_some()));
                if history_response {
                    None
                } else {
                    Some(("automations.list", json!({})))
                }
            }
            "automations.workflow" => {
                let has_detail = response_payload(result).get("workflow").is_some()
                    || result.get("workflow").is_some()
                    || response_payload(result).get("runs").is_some()
                    || result.get("runs").is_some()
                    || result.get("sessionId").is_some();
                if matches!(
                    request_action.as_str(),
                    "updateMeta" | "move" | "saveFromRun"
                ) || (request_action.is_empty() && !has_detail && result.get("ok").is_some())
                {
                    Some(("automations.list", json!({})))
                } else {
                    None
                }
            }
            "plugins.configure" | "plugins.setTrust" => {
                let plugin_id = request_target
                    .clone()
                    .or_else(|| self.ps_config_plugin_id.clone());
                if let Some(plugin_id) = plugin_id {
                    self.queue_followup("plugins.describe", json!({ "pluginId": plugin_id }));
                }
                Some(("plugins.list", json!({ "includeStore": true })))
            }
            "plugins.list" => {
                // 全新数据目录首次打开插件市场时，上游官方源缓存尚未拉取（catalog 为空）；
                // 仅在存在启用源且本会话尚未自动刷新过时触发一次 refresh，避免离线环境死循环。
                if !self.ps_auto_refreshed {
                    let catalog_empty = result
                        .get("catalog")
                        .and_then(Value::as_array)
                        .is_some_and(Vec::is_empty);
                    let has_enabled_source = result
                        .get("sources")
                        .and_then(Value::as_array)
                        .is_some_and(|sources| {
                            sources.iter().any(|src| {
                                src.get("enabled").and_then(Value::as_bool).unwrap_or(true)
                            })
                        });
                    if catalog_empty && has_enabled_source {
                        self.ps_auto_refreshed = true;
                        Some(("plugins.sources", json!({ "action": "refresh" })))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            "plugins.sources" => {
                if request_action == "refresh" {
                    self.ps_auto_refreshed = true;
                }
                if matches!(request_action.as_str(), "add" | "remove" | "refresh") {
                    let has_sources = response_payload(result).get("sources").is_some()
                        || result.get("sources").is_some();
                    if !has_sources {
                        self.queue_followup("plugins.sources", json!({ "action": "list" }));
                    }
                    Some(("plugins.list", json!({ "includeStore": true })))
                } else {
                    None
                }
            }
            "settingsSync.importSelected" | "settingsSync.copyClaudeAgents" => {
                Some(("settingsSync.detect", json!({})))
            }
            "subagents.setModelOverride" => Some(("subagents.list", json!({}))),
            "skills.setCommon" => Some(("skills.list", json!({}))),
            "mcp.oauth" => {
                let authorize = result
                    .get("authorizeUrl")
                    .or_else(|| response_payload(result).get("authorizeUrl"))
                    .and_then(Value::as_str)
                    .is_some_and(|url| !url.trim().is_empty());
                if request_action == "start" || (request_action.is_empty() && authorize) {
                    Some(("mcp.list", json!({})))
                } else {
                    None
                }
            }
            "bots.mutate" => {
                if bot_action.is_empty()
                    || matches!(
                        bot_action.as_str(),
                        "save"
                            | "delete"
                            | "test"
                            | "toggle"
                            | "resetState"
                            | "recoverStorage"
                            | "removeSecret"
                            | "unbind"
                            | "setGroupEnabled"
                            | "retryPrivateDelivery"
                    )
                {
                    Some(("bots.list", json!({})))
                } else if matches!(bot_action.as_str(), "pollFeishu" | "pollWeixin")
                    && response_status(result) == "success"
                {
                    Some(("bots.list", json!({})))
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn handle_bots_list_response(&mut self, result: &Value) {
        let old_selected = self.bots_selected_id.clone();
        let bots = extract_bots_list(result).unwrap_or_default();
        let bot_id = |bot: &Value| {
            bot.get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(ToOwned::to_owned)
        };
        if self.ecosystem_modal == EcosystemModal::Bots {
            if let Some(provider) = self.bots_entry_provider.take() {
                if let Some(existing) = bots
                    .iter()
                    .find(|bot| bot_provider(bot) == provider)
                    .and_then(|bot| bot_id(bot))
                {
                    self.bots_selected_id = Some(existing);
                    self.bots_creating = false;
                    self.bots_creating_provider = None;
                } else {
                    self.bots_selected_id = None;
                    self.bots_creating = true;
                    self.bots_creating_provider = Some(provider.clone());
                    let params = draft_bot_params(&provider);
                    self.queue_followup("bots.mutate", params);
                }
            }
        }
        if !self.bots_creating {
            let current_valid = self.bots_selected_id.as_ref().is_some_and(|id| {
                bots.iter()
                    .filter_map(|bot| bot_id(bot))
                    .any(|candidate| &candidate == id)
            });
            if !current_valid {
                self.bots_selected_id = bots.iter().find_map(|bot| bot_id(bot));
            }
        }
        if let Some(bind) = self.bots_bind_code.clone() {
            if bots
                .iter()
                .find(|bot| bot_id(bot).as_deref() == Some(bind.bot_id.as_str()))
                .is_some_and(bot_is_bound)
            {
                self.bots_bind_code = None;
            }
        }
        if self.bots_selected_id != old_selected {
            self.bots_rename_active = false;
            self.bots_qr = None;
        }
        self.bots_status_in_flight = false;
        self.bots_next_status_ms = unix_now_ms().saturating_add(2000);
    }

    fn handle_bots_mutate_response(
        &mut self,
        context: Option<&BotRequestContext>,
        result: &Value,
        success: bool,
    ) {
        let action = context.map(|ctx| ctx.action.as_str()).unwrap_or("");
        if !success {
            if let Some(message) = result_message(result) {
                self.status_notice = Some(message.to_string());
            }
            if let Some(context) = context {
                self.handle_bot_error(context, result_message(result).unwrap_or("Request failed"));
            }
            return;
        }
        match action {
            "save" => self.handle_bot_save_response(context, result),
            "delete" => {
                let bot_id = context
                    .and_then(|ctx| ctx.bot_id.clone())
                    .or_else(|| response_bot_id(result));
                if let Some(bot_id) = bot_id {
                    if self.bots_selected_id.as_deref() == Some(bot_id.as_str()) {
                        self.bots_selected_id = None;
                    }
                    if self.bots_qr.as_ref().is_some_and(|qr| qr.bot_id == bot_id) {
                        self.bots_qr = None;
                    }
                    if self
                        .bots_bind_code
                        .as_ref()
                        .is_some_and(|bind| bind.bot_id == bot_id)
                    {
                        self.bots_bind_code = None;
                    }
                    if self
                        .bots_confirm_delete
                        .as_ref()
                        .is_some_and(|(id, _)| id == &bot_id)
                    {
                        self.bots_confirm_delete = None;
                    }
                }
            }
            "removeSecret" => {
                let bot_id = context
                    .and_then(|ctx| ctx.bot_id.clone())
                    .or_else(|| response_bot_id(result));
                if let Some(bot_id) = bot_id {
                    if self.bots_qr.as_ref().is_some_and(|qr| qr.bot_id == bot_id) {
                        self.bots_qr = None;
                    }
                    if self
                        .bots_bind_code
                        .as_ref()
                        .is_some_and(|bind| bind.bot_id == bot_id)
                    {
                        self.bots_bind_code = None;
                    }
                }
                self.bot_secret.clear();
                self.bots_token_edit.clear();
            }
            "unbind" => {
                let bot_id = context
                    .and_then(|ctx| ctx.bot_id.clone())
                    .or_else(|| response_bot_id(result));
                if let Some(bot_id) = bot_id {
                    if self
                        .bots_bind_code
                        .as_ref()
                        .is_some_and(|bind| bind.bot_id == bot_id)
                    {
                        self.bots_bind_code = None;
                    }
                    let bot = extract_bot(result)
                        .cloned()
                        .or_else(|| self.cached_bot(&bot_id));
                    if let Some(bot) = bot {
                        let provider = bot_provider(&bot);
                        if matches!(provider.as_str(), "feishu" | "lark" | "telegram")
                            && bot_has_secret(&bot)
                            && !bot_is_bound(&bot)
                        {
                            self.queue_bind_code(&bot_id);
                        }
                    }
                }
            }
            "createBindCode" => {
                let payload = response_payload(result);
                let code = json_str(payload, "code")
                    .or_else(|| json_str(result, "code"))
                    .map(str::to_owned);
                if let Some(code) = code {
                    let bot_id = context
                        .and_then(|ctx| ctx.bot_id.clone())
                        .or_else(|| json_str(payload, "botId").map(str::to_owned))
                        .or_else(|| self.bots_selected_id.clone())
                        .unwrap_or_default();
                    let expires_at_ms = json_u64(payload.get("expiresAt"))
                        .or_else(|| json_u64(result.get("expiresAt")))
                        .map(normalize_epoch_ms)
                        .unwrap_or_else(|| unix_now_ms().saturating_add(30_000));
                    self.bots_bind_code = Some(BotBindCode {
                        bot_id,
                        code,
                        expires_at_ms,
                    });
                    self.bots_bind_countdown_sec = None;
                }
            }
            "beginFeishu" => self.handle_begin_feishu_response(context, result),
            "pollFeishu" => self.handle_poll_feishu_response(context, result),
            "beginWeixin" => self.handle_begin_weixin_response(context, result),
            "pollWeixin" => self.handle_poll_weixin_response(context, result),
            "status" => self.merge_bots_status_response(result),
            "recoverStorage" => {
                self.bots_recovering = false;
                self.bots_confirm_recover = false;
                self.bots_selected_id = None;
                self.bots_creating = true;
                self.bots_creating_provider = None;
                self.bots_qr = None;
                self.bots_bind_code = None;
                self.bots_rename_active = false;
                self.bots_bind_countdown_sec = None;
                self.bot_secret.clear();
                self.bots_token_edit.clear();
                self.status_notice = Some(BOTS_RECOVERY_SUCCESS_NOTICE.to_string());
            }
            "setGroupEnabled" => {
                if let Some(context) = context {
                    if let Some(group_id) = &context.group_id {
                        self.bots_saving_groups.remove(group_id);
                    } else {
                        self.bots_saving_groups.clear();
                    }
                }
            }
            "retryPrivateDelivery" => {
                if let Some(context) = context {
                    if let Some(delivery_id) = &context.delivery_id {
                        self.bots_retrying_delivery.remove(delivery_id);
                    } else {
                        self.bots_retrying_delivery.clear();
                    }
                }
            }
            "test" => {
                if let Some(message) = result_message(result) {
                    self.status_notice = Some(message.to_string());
                }
                self.data.insert("botTest".to_string(), result.clone());
            }
            _ => {}
        }
        if let Some(message) = result_message(result) {
            if matches!(
                action,
                "delete"
                    | "removeSecret"
                    | "unbind"
                    | "recoverStorage"
                    | "createBindCode"
                    | "toggle"
                    | "resetState"
            ) {
                self.status_notice = Some(message.to_string());
            }
        }
    }

    fn handle_bot_save_response(&mut self, context: Option<&BotRequestContext>, result: &Value) {
        self.bots_token_edit.clear();
        self.bot_secret.clear();
        self.bots_rename_active = false;
        let bot = extract_bot(result).cloned();
        let saved_id = bot
            .as_ref()
            .and_then(|value| json_str(value, "id").map(str::to_owned))
            .or_else(|| response_bot_id(result))
            .or_else(|| context.and_then(|ctx| ctx.bot_id.clone()));
        let creating_provider = self.bots_creating_provider.take();
        if creating_provider.is_some() || self.bots_creating {
            self.bots_creating = false;
            if let Some(saved_id) = saved_id.clone() {
                self.bots_selected_id = Some(saved_id);
            }
        } else if self.bots_selected_id.is_none() {
            if let Some(saved_id) = saved_id.clone() {
                self.bots_selected_id = Some(saved_id);
            }
        }
        if let Some(provider) = creating_provider {
            if let Some(saved_id) = saved_id.clone() {
                let interval_ms = if provider == "weixin" { 3000 } else { 5000 };
                if matches!(provider.as_str(), "feishu" | "lark" | "weixin") {
                    self.bots_qr = Some(BotQrState {
                        bot_id: saved_id.clone(),
                        provider: provider.clone(),
                        domain: provider.clone(),
                        status: "starting".to_string(),
                        interval_ms,
                        ..Default::default()
                    });
                    let action = if provider == "weixin" {
                        "beginWeixin"
                    } else {
                        "beginFeishu"
                    };
                    let mut payload = json!({ "botId": saved_id });
                    if action == "beginFeishu" {
                        payload["domain"] = json!(provider);
                    }
                    self.queue_followup(
                        "bots.mutate",
                        json!({
                            "action": action,
                            "id": saved_id,
                            "payload": payload,
                        }),
                    );
                }
            }
        }
        if context.is_some_and(|ctx| ctx.secret_save) {
            if let Some(saved_id) = saved_id {
                let bot = bot.or_else(|| self.cached_bot(&saved_id));
                if let Some(bot) = bot {
                    if bot_provider(&bot) == "telegram"
                        && bot_has_secret(&bot)
                        && !bot_is_bound(&bot)
                    {
                        self.queue_bind_code(&saved_id);
                    }
                }
            }
        }
    }

    fn handle_begin_feishu_response(
        &mut self,
        context: Option<&BotRequestContext>,
        result: &Value,
    ) {
        let payload = response_payload(result);
        let provider = context
            .and_then(|ctx| ctx.provider.clone())
            .or_else(|| json_str(payload, "domain").map(str::to_owned))
            .unwrap_or_else(|| "feishu".to_string());
        let bot_id = context
            .and_then(|ctx| ctx.bot_id.clone())
            .or_else(|| self.bots_qr.as_ref().map(|qr| qr.bot_id.clone()))
            .unwrap_or_default();
        let interval_ms = response_interval_ms(payload, 5, 5000);
        let now = unix_now_ms();
        let domain = json_str(payload, "pollDomain")
            .or_else(|| json_str(payload, "domain"))
            .unwrap_or(provider.as_str())
            .to_string();
        let expires_at_ms = json_u64(payload.get("expiresAt"))
            .or_else(|| json_u64(payload.get("expires_at")))
            .filter(|value| *value > 0)
            .map(normalize_epoch_ms)
            .unwrap_or_else(|| now.saturating_add(600_000));
        let status = json_str(payload, "status").unwrap_or("pending").to_string();
        self.bots_qr = Some(BotQrState {
            bot_id,
            provider,
            domain,
            session_id: json_str(payload, "deviceCode")
                .or_else(|| json_str(payload, "device_code"))
                .or_else(|| json_str(payload, "sessionId"))
                .unwrap_or("")
                .to_string(),
            qr_url: json_str(payload, "qrUrl")
                .or_else(|| json_str(payload, "qr_url"))
                .unwrap_or("")
                .to_string(),
            user_code: json_str(payload, "userCode")
                .or_else(|| json_str(payload, "user_code"))
                .unwrap_or("")
                .to_string(),
            status,
            interval_ms,
            expires_at_ms,
            next_poll_ms: now.saturating_add(interval_ms),
            in_flight: false,
            error: result_message(result).map(str::to_owned),
        });
    }

    fn handle_poll_feishu_response(&mut self, context: Option<&BotRequestContext>, result: &Value) {
        let payload = response_payload(result);
        let status = json_str(payload, "status").unwrap_or("pending").to_string();
        let expected_bot = context
            .and_then(|ctx| ctx.bot_id.clone())
            .or_else(|| self.bots_qr.as_ref().map(|qr| qr.bot_id.clone()))
            .unwrap_or_default();
        let Some(mut qr) = self.bots_qr.clone() else {
            return;
        };
        if !expected_bot.is_empty() && qr.bot_id != expected_bot {
            return;
        }
        qr.in_flight = false;
        let mut clear = false;
        match status.as_str() {
            "success" => {
                clear = true;
                let provider = qr.provider.clone();
                let bot_id = qr.bot_id.clone();
                let bound = extract_bot(result).is_some_and(bot_is_bound);
                if matches!(provider.as_str(), "feishu" | "lark") && !bound && !bot_id.is_empty() {
                    self.queue_bind_code(&bot_id);
                }
                if let Some(message) = result_message(result) {
                    self.status_notice = Some(message.to_string());
                }
            }
            "access_denied" | "expired" | "error" => {
                qr.status = status.clone();
                qr.error = result_message(result).map(str::to_owned);
                qr.next_poll_ms = 0;
            }
            _ => {
                qr.status = "pending".to_string();
                if let Some(domain) =
                    json_str(payload, "pollDomain").or_else(|| json_str(payload, "domain"))
                {
                    qr.domain = domain.to_string();
                }
                qr.interval_ms = response_interval_ms(payload, 5, qr.interval_ms);
                if let Some(expires) = json_u64(payload.get("expiresAt"))
                    .or_else(|| json_u64(payload.get("expires_at")))
                {
                    qr.expires_at_ms = normalize_epoch_ms(expires);
                }
                qr.next_poll_ms = unix_now_ms().saturating_add(qr.interval_ms);
                qr.error = None;
            }
        }
        if clear {
            self.bots_qr = None;
        } else {
            self.bots_qr = Some(qr);
        }
    }

    fn handle_begin_weixin_response(
        &mut self,
        context: Option<&BotRequestContext>,
        result: &Value,
    ) {
        let payload = response_payload(result);
        let bot_id = context
            .and_then(|ctx| ctx.bot_id.clone())
            .or_else(|| self.bots_qr.as_ref().map(|qr| qr.bot_id.clone()))
            .unwrap_or_default();
        let interval_ms = response_interval_ms(payload, 3, 3000);
        let now = unix_now_ms();
        let expires_at_ms = json_u64(payload.get("expiresAt"))
            .or_else(|| json_u64(payload.get("expires_at")))
            .filter(|value| *value > 0)
            .map(normalize_epoch_ms)
            .unwrap_or_else(|| {
                let seconds = json_u64(payload.get("expires_in")).unwrap_or(120).max(1);
                now.saturating_add(seconds.saturating_mul(1000))
            });
        let status = json_str(payload, "status").unwrap_or("pending").to_string();
        self.bots_qr = Some(BotQrState {
            bot_id,
            provider: "weixin".to_string(),
            domain: "weixin".to_string(),
            session_id: json_str(payload, "qrCode")
                .or_else(|| json_str(payload, "qrcode"))
                .or_else(|| json_str(payload, "qr_code"))
                .unwrap_or("")
                .to_string(),
            qr_url: json_str(payload, "qrUrl")
                .or_else(|| json_str(payload, "qr_url"))
                .or_else(|| json_str(payload, "qrcode_img_content"))
                .unwrap_or("")
                .to_string(),
            user_code: String::new(),
            status,
            interval_ms,
            expires_at_ms,
            next_poll_ms: now.saturating_add(interval_ms),
            in_flight: false,
            error: result_message(result).map(str::to_owned),
        });
    }

    fn handle_poll_weixin_response(&mut self, context: Option<&BotRequestContext>, result: &Value) {
        let payload = response_payload(result);
        let status = json_str(payload, "status")
            .or_else(|| json_str(payload, "qrcode_status"))
            .or_else(|| json_str(payload, "qr_status"))
            .unwrap_or("pending")
            .to_string();
        let expected_bot = context
            .and_then(|ctx| ctx.bot_id.clone())
            .or_else(|| self.bots_qr.as_ref().map(|qr| qr.bot_id.clone()))
            .unwrap_or_default();
        let Some(mut qr) = self.bots_qr.clone() else {
            return;
        };
        if !expected_bot.is_empty() && qr.bot_id != expected_bot {
            return;
        }
        qr.in_flight = false;
        let mut clear = false;
        match status.as_str() {
            "success" => {
                clear = true;
                if let Some(message) = result_message(result) {
                    self.status_notice = Some(message.to_string());
                }
                let bot_id = qr.bot_id.clone();
                if !bot_id.is_empty() {
                    self.bots_selected_id = Some(bot_id);
                }
            }
            "expired" | "error" => {
                qr.status = status.clone();
                qr.error = result_message(result).map(str::to_owned);
                qr.next_poll_ms = 0;
            }
            _ => {
                if status == "scanned" {
                    qr.status = "scanned".to_string();
                } else {
                    qr.status = "pending".to_string();
                }
                qr.interval_ms = response_interval_ms(payload, 3, qr.interval_ms);
                qr.next_poll_ms = unix_now_ms().saturating_add(qr.interval_ms);
                qr.error = None;
            }
        }
        if clear {
            self.bots_qr = None;
            self.bots_bind_code = None;
        } else {
            self.bots_qr = Some(qr);
        }
    }

    fn merge_bots_status_response(&mut self, result: &Value) {
        let payload = response_payload(result);
        let runtime = payload
            .get("runtime")
            .or_else(|| payload.get("botRuntime"))
            .or_else(|| {
                payload
                    .get("status")
                    .and_then(|status| status.get("botRuntime"))
            })
            .cloned();
        let bot_states = payload
            .get("botStates")
            .or_else(|| payload.get("states"))
            .cloned();
        let storage_issues = payload.get("storageIssues").cloned();
        let bots_array = payload
            .get("bots")
            .filter(|value| value.is_array())
            .or_else(|| {
                payload
                    .get("config")
                    .and_then(|config| config.get("bots"))
                    .filter(|value| value.is_array())
            })
            .cloned();
        let running = payload.get("running").cloned();
        let map = self.ensure_bots_data();
        if let Some(value) = runtime {
            map.insert("runtime".to_string(), value);
        }
        if let Some(value) = bot_states {
            map.insert("botStates".to_string(), value);
        }
        if let Some(value) = storage_issues {
            map.insert("storageIssues".to_string(), value);
        }
        if let Some(value) = bots_array {
            map.insert("bots".to_string(), value);
        }
        if let Some(value) = running {
            map.insert("running".to_string(), value);
        }
        self.bots_status_in_flight = false;
        self.bots_next_status_ms = unix_now_ms().saturating_add(2000);
        if let Some(bind) = self.bots_bind_code.clone() {
            if self
                .cached_bot(&bind.bot_id)
                .as_ref()
                .is_some_and(bot_is_bound)
            {
                self.bots_bind_code = None;
            }
        }
    }

    fn handle_bot_error(&mut self, context: &BotRequestContext, message: &str) {
        match context.action.as_str() {
            "save" => {
                if self.bots_creating {
                    self.bots_creating = false;
                    self.bots_creating_provider = None;
                }
            }
            "recoverStorage" => {
                self.bots_recovering = false;
                self.bots_confirm_recover = false;
            }
            "setGroupEnabled" => {
                if let Some(group_id) = &context.group_id {
                    self.bots_saving_groups.remove(group_id);
                } else {
                    self.bots_saving_groups.clear();
                }
            }
            "retryPrivateDelivery" => {
                if let Some(delivery_id) = &context.delivery_id {
                    self.bots_retrying_delivery.remove(delivery_id);
                } else {
                    self.bots_retrying_delivery.clear();
                }
            }
            "status" => {
                self.bots_status_in_flight = false;
                self.bots_next_status_ms = unix_now_ms().saturating_add(2000);
            }
            "beginFeishu" | "beginWeixin" => {
                let bot_id = context.bot_id.clone().unwrap_or_default();
                if self
                    .bots_qr
                    .as_ref()
                    .is_some_and(|qr| bot_id.is_empty() || qr.bot_id == bot_id)
                {
                    self.bots_qr = None;
                }
            }
            "pollFeishu" => {
                let bot_id = context.bot_id.clone().unwrap_or_default();
                if let Some(qr) = self.bots_qr.as_mut() {
                    if bot_id.is_empty() || qr.bot_id == bot_id {
                        qr.in_flight = false;
                        qr.status = "error".to_string();
                        qr.error = Some(message.to_string());
                        qr.next_poll_ms = 0;
                    }
                }
            }
            "pollWeixin" => {
                let bot_id = context.bot_id.clone().unwrap_or_default();
                if let Some(qr) = self.bots_qr.as_mut() {
                    if bot_id.is_empty() || qr.bot_id == bot_id {
                        qr.in_flight = false;
                        qr.next_poll_ms = unix_now_ms().saturating_add(qr.interval_ms.max(1000));
                    }
                }
            }
            _ => {}
        }
    }

    fn queue_bind_code(&mut self, bot_id: &str) {
        if bot_id.trim().is_empty() {
            return;
        }
        let params = self.bind_code_params(bot_id);
        self.queue_followup("bots.mutate", params);
    }

    fn queue_followup(&mut self, method: &'static str, params: Value) {
        let duplicate = self
            .bot_followups
            .iter()
            .any(|(existing_method, existing)| {
                *existing_method == method
                    && existing.get("action") == params.get("action")
                    && existing.get("id") == params.get("id")
            });
        if !duplicate {
            self.bot_followups.push((method, params));
        }
    }

    fn cached_bot(&self, bot_id: &str) -> Option<Value> {
        let data = self.data.get("bots")?;
        let payload = data
            .get("result")
            .filter(|value| value.get("bots").is_some())
            .unwrap_or(data);
        let bots = payload.get("bots").and_then(Value::as_array).or_else(|| {
            payload
                .get("config")
                .and_then(|config| config.get("bots"))
                .and_then(Value::as_array)
        })?;
        bots.iter()
            .find(|bot| json_str(bot, "id") == Some(bot_id))
            .cloned()
    }

    fn ensure_bots_data(&mut self) -> &mut serde_json::Map<String, Value> {
        let entry = self
            .data
            .entry("bots".to_string())
            .or_insert_with(|| json!({}));
        if !entry.is_object() {
            *entry = json!({});
        }
        entry.as_object_mut().expect("bots data object")
    }

    /// 重复点击已激活的“自动化”导航时回到该页首层（与编辑页/详情页返回按钮一致），
    /// 已缓存的列表数据保持不动，仅清掉二级页面与确认/错误状态。
    pub fn reset_automations_subpage(&mut self) {
        self.auto_editing_id = None;
        self.auto_runs_open_id = None;
        self.auto_create_menu_open = false;
        self.offpeak_form_open = false;
        self.offpeak_tab = "tasks".to_string();
        self.data
            .insert("offpeakOpenSelect".to_string(), Value::Null);
        self.data.remove("autoOffpeakEditingId");
        self.data.remove("autoUiFormError");
        self.data.remove("autoUiEditTab");
        self.wf_selected_id = None;
        self.wf_launch_id = None;
        self.wf_meta_editing = false;
        self.data.remove("wfUiMoveId");
        self.data.remove("wfUiError");
        self.data.remove("wfUiLaunchError");
        self.confirm_delete_key = None;
    }

    /// 重复点击已激活的“插件市场”导航时回到商店首层（与详情/管理页返回一致），
    /// 保留已加载的插件/市场列表数据，仅关闭详情、管理与市场内浮层。
    pub fn reset_plugin_store_subpage(&mut self) {
        self.ps_view = "store".to_string();
        self.selected_store_plugin = None;
        self.ps_sources_open = false;
        self.ps_add_source_url.clear();
        self.ps_add_source_name.clear();
        self.ps_config_plugin_id = None;
        self.ps_config_json.clear();
    }
}

pub fn draft_bot_params(provider: &str) -> Value {
    let provider = provider.trim();
    let reply_mode = if matches!(provider, "feishu" | "lark") {
        "streaming_card"
    } else {
        "assistant_changes"
    };
    let mut payload = json!({
        "name": "",
        "provider": provider,
        "enabled": true,
        "allowedWorkspaces": ["*"],
        "allowedCommands": {
            "status": true,
            "new": true,
            "workspace": true,
            "model": true,
            "mode": true,
            "thoughtLevel": true,
            "reply": true,
        },
        "currentOptions": {},
        "replyMode": reply_mode,
    });
    if provider == "webhook" {
        payload["webhookAuthHeaderName"] = json!("x-zcode-bot-secret");
    }
    json!({ "action": "save", "payload": payload })
}

fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn json_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn json_u64(value: Option<&Value>) -> Option<u64> {
    value.and_then(|value| {
        value.as_u64().or_else(|| {
            value
                .as_f64()
                .filter(|number| number.is_finite() && *number >= 0.0)
                .map(|number| number as u64)
        })
    })
}

fn normalize_epoch_ms(value: u64) -> u64 {
    if value > 0 && value < 10_000_000_000 {
        value.saturating_mul(1000)
    } else {
        value
    }
}

fn response_payload(result: &Value) -> &Value {
    result
        .get("result")
        .filter(|value| value.is_object())
        .unwrap_or(result)
}

fn response_status(result: &Value) -> &str {
    json_str(response_payload(result), "status")
        .or_else(|| json_str(result, "status"))
        .unwrap_or("")
}

fn response_interval_ms(payload: &Value, default_seconds: u64, fallback_ms: u64) -> u64 {
    if let Some(ms) = json_u64(payload.get("intervalMs")) {
        return ms.max(1000);
    }
    let seconds = json_u64(payload.get("interval")).unwrap_or(default_seconds);
    if seconds == 0 && payload.get("interval").is_some() {
        return 1000;
    }
    let ms = seconds.max(1).saturating_mul(1000);
    if ms == 0 { fallback_ms } else { ms }
}

fn response_bot_id(result: &Value) -> Option<String> {
    extract_bot(result)
        .and_then(|bot| json_str(bot, "id").map(str::to_owned))
        .or_else(|| {
            let payload = response_payload(result);
            json_str(payload, "id")
                .or_else(|| json_str(payload, "botId"))
                .map(str::to_owned)
        })
        .or_else(|| json_str(result, "id").map(str::to_owned))
}

fn extract_bot(result: &Value) -> Option<&Value> {
    let payload = response_payload(result);
    if let Some(bot) = payload.get("bot").filter(|value| value.is_object()) {
        return Some(bot);
    }
    if let Some(bot) = payload
        .get("config")
        .and_then(|config| config.get("bot"))
        .filter(|value| value.is_object())
    {
        return Some(bot);
    }
    if payload.get("id").is_some() && payload.get("provider").is_some() {
        return Some(payload);
    }
    result.get("bot").filter(|value| value.is_object())
}

fn extract_bots_list(result: &Value) -> Option<Vec<Value>> {
    let payload = response_payload(result);
    let bots = payload
        .get("bots")
        .and_then(Value::as_array)
        .or_else(|| {
            payload
                .get("config")
                .and_then(|config| config.get("bots"))
                .and_then(Value::as_array)
        })
        .or_else(|| result.get("bots").and_then(Value::as_array))?;
    Some(bots.clone())
}

fn bot_provider(bot: &Value) -> String {
    json_str(bot, "provider").unwrap_or("").to_string()
}

fn bot_has_secret(bot: &Value) -> bool {
    bot.get("hasSecret")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| {
            json_str(bot, "credentialRef").is_some() || json_str(bot, "webhookSecretRef").is_some()
        })
}

fn bot_is_bound(bot: &Value) -> bool {
    json_str(bot, "providerUserId").is_some()
        || bot.get("bound").and_then(Value::as_bool) == Some(true)
}

fn result_message(result: &Value) -> Option<&str> {
    json_str(result, "message").or_else(|| json_str(response_payload(result), "message"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_sections_have_22_visible_and_23_total_with_unique_ids() {
        assert_eq!(SettingsSection::VISIBLE.len(), 22);
        assert_eq!(SettingsSection::ALL.len(), 23);
        assert!(SettingsSection::WorkspaceFileSearch.is_hidden());
        assert!(!SettingsSection::VISIBLE.contains(&SettingsSection::WorkspaceFileSearch));
        assert!(SettingsSection::ALL.contains(&SettingsSection::WorkspaceFileSearch));
        let mut ids = HashSet::new();
        for section in SettingsSection::ALL {
            assert!(ids.insert(section.id()), "duplicate id {}", section.id());
            assert!(!section.label(true).is_empty());
            assert!(!section.label(false).is_empty());
            assert!(!section.keywords().is_empty());
        }
        let visible_basics = SettingsSection::VISIBLE
            .iter()
            .filter(|section| section.group() == SettingsGroup::Basics)
            .count();
        let visible_capabilities = SettingsSection::VISIBLE
            .iter()
            .filter(|section| section.group() == SettingsGroup::AgentCapabilities)
            .count();
        let visible_data = SettingsSection::VISIBLE
            .iter()
            .filter(|section| section.group() == SettingsGroup::DataAndStats)
            .count();
        assert_eq!(visible_basics, 7);
        assert_eq!(visible_capabilities, 9);
        assert_eq!(visible_data, 6);
    }

    #[test]
    fn successful_saves_clear_secret_inputs_and_return_refresh_rpc() {
        let mut m3 = M3State::default();
        m3.byok_api_key.replace_text("sk-secret");
        m3.mp_edit_api_key.replace_text("sk-mp-secret");
        m3.mp_edit_headers
            .replace_text("Authorization: Bearer header-secret");
        m3.bot_secret.replace_text("bot-secret");
        m3.mcp_env_text.replace_text("TOKEN=secret");

        let first_empty = m3.handle_m3_response(
            "plugins.list",
            &json!({ "catalog": [], "sources": [{ "id": "official", "enabled": true }] }),
        );
        assert_eq!(
            first_empty.map(|(m, p)| (m, p["action"].clone())),
            Some(("plugins.sources", json!("refresh")))
        );
        let second_empty = m3.handle_m3_response(
            "plugins.list",
            &json!({ "catalog": [], "sources": [{ "id": "official", "enabled": true }] }),
        );
        assert!(second_empty.is_none());

        let failed = m3.handle_m3_response("providers.saveCustom", &json!({ "ok": false }));
        assert!(failed.is_none());
        assert_eq!(m3.byok_api_key.text, "sk-secret");
        assert_eq!(m3.mp_edit_api_key.text, "sk-mp-secret");
        assert_eq!(
            m3.mp_edit_headers.text,
            "Authorization: Bearer header-secret"
        );

        let refresh = m3.handle_m3_response("providers.saveCustom", &json!({ "ok": true }));
        assert!(m3.byok_api_key.text.is_empty());
        assert!(m3.mp_edit_api_key.text.is_empty());
        assert!(m3.mp_edit_headers.text.is_empty());
        assert_eq!(refresh.map(|(method, _)| method), Some("providers.get"));

        let refresh = m3.handle_m3_response("mcp.save", &json!({ "ok": true }));
        assert!(m3.mcp_env_text.text.is_empty());
        assert_eq!(refresh.map(|(method, _)| method), Some("mcp.list"));

        let refresh = m3.handle_m3_response("bots.mutate", &json!({ "ok": true }));
        assert!(m3.bot_secret.text.is_empty());
        assert_eq!(refresh.map(|(method, _)| method), Some("bots.list"));
    }
}
