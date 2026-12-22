//! Bridge NDJSON v1 wire types (docs/bridge-protocol.md §2-§6, §11).
//!
//! Every struct accepts unknown fields (serde's default) and uses
//! `#[serde(default)]` so additive ZCode v4 fields never break a parse.

use std::collections::BTreeMap;

use serde::de::{DeserializeOwned, Error as DeError};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

pub type TimestampMs = i64;

// ── Transport envelope ───────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct ClientRequest<P: Serialize> {
    pub id: u64,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<P>,
}

impl<P: Serialize> ClientRequest<P> {
    pub fn new(id: u64, method: impl Into<String>, params: Option<P>) -> Self {
        Self {
            id,
            method: method.into(),
            params,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct IncomingLine {
    pub id: Option<u64>,
    pub method: Option<String>,
    pub params: Option<Value>,
    pub event: Option<String>,
    pub result: Option<Value>,
    pub error: Option<BridgeError>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl IncomingLine {
    pub fn parse(line: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(line)
    }

    /// Classify a decoded line into a response, event or malformed frame.
    pub fn into_message(self) -> IncomingMessage {
        let IncomingLine {
            id,
            event,
            params,
            result,
            error,
            ..
        } = self;
        if let Some(event) = event {
            if id.is_some() {
                return IncomingMessage::Malformed("line has both id and event".into());
            }
            let params = params.unwrap_or(Value::Null);
            let parsed = match event.as_str() {
                "bridge.ready" => serde_json::from_value::<BridgeInfo>(params.clone())
                    .map(BridgeEvent::BridgeReady),
                "bridge.error" => serde_json::from_value::<BridgeErrorEvent>(params.clone())
                    .map(BridgeEvent::BridgeError),
                "session.snapshot" => {
                    serde_json::from_value::<SessionSnapshotEvent>(params.clone())
                        .map(BridgeEvent::SessionSnapshot)
                }
                "session.delta" => serde_json::from_value::<SessionDeltaEvent>(params.clone())
                    .map(BridgeEvent::SessionDelta),
                "session.status" => serde_json::from_value::<SessionStatusEvent>(params.clone())
                    .map(BridgeEvent::SessionStatus),
                "session.permission" => {
                    serde_json::from_value::<SessionPermissionEvent>(params.clone())
                        .map(BridgeEvent::SessionPermission)
                }
                "projects.changed" => {
                    serde_json::from_value::<ProjectsChangedEvent>(params.clone())
                        .map(BridgeEvent::ProjectsChanged)
                }
                "sessions.changed" => {
                    serde_json::from_value::<SessionsChangedEvent>(params.clone())
                        .map(BridgeEvent::SessionsChanged)
                }
                "terminal.data" => serde_json::from_value::<TerminalDataEvent>(params.clone())
                    .map(BridgeEvent::TerminalData),
                "terminal.exit" => serde_json::from_value::<TerminalExitEvent>(params.clone())
                    .map(BridgeEvent::TerminalExit),
                "browserExt.changed" => serde_json::from_value::<BrowserExtStatus>(params.clone())
                    .map(BridgeEvent::BrowserExtChanged),
                "auth.changed" => serde_json::from_value::<AuthStatusResult>(params.clone())
                    .map(BridgeEvent::AuthChanged),
                "models.changed" => Ok(BridgeEvent::ModelsChanged(params)),
                "settings.changed" => {
                    serde_json::from_value::<SettingsChangedEvent>(params.clone())
                        .map(BridgeEvent::SettingsChanged)
                }
                "share.progress" => Ok(BridgeEvent::ShareProgress(params)),
                _ => return IncomingMessage::UnknownEvent { event, params },
            };
            match parsed {
                Ok(ev) => IncomingMessage::Event(ev),
                Err(err) => {
                    IncomingMessage::Malformed(format!("invalid params for {event}: {err}"))
                }
            }
        } else if let Some(err) = error {
            IncomingMessage::ResponseErr { id, error: err }
        } else if let Some(id) = id {
            IncomingMessage::ResponseOk {
                id,
                result: result.unwrap_or(Value::Null),
            }
        } else {
            IncomingMessage::Malformed("line has neither id nor event".into())
        }
    }
}

#[derive(Debug, Clone)]
pub enum IncomingMessage {
    ResponseOk { id: u64, result: Value },
    ResponseErr { id: Option<u64>, error: BridgeError },
    Event(BridgeEvent),
    UnknownEvent { event: String, params: Value },
    Malformed(String),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BridgeError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
}

// ── Shared bridge types ──────────────────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BridgeCapabilities {
    pub streaming: bool,
    pub permissions: bool,
    pub files: bool,
    pub git: bool,
    pub demo: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BridgeInfo {
    pub protocol_version: u8,
    pub bridge_version: String,
    pub mode: String,
    pub zcode_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zcode_commit: Option<String>,
    pub pid: u32,
    pub started_at: TimestampMs,
    pub capabilities: BridgeCapabilities,
}

impl BridgeInfo {
    pub fn is_demo(&self) -> bool {
        self.mode == "demo"
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HelloParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HelloResult {
    pub info: BridgeInfo,
    pub now: TimestampMs,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PingParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nonce: Option<Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PingResult {
    pub pong: bool,
    pub now: TimestampMs,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nonce: Option<Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelSelectionOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_level: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelSelection {
    pub provider_id: String,
    pub model_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<ModelSelectionOptions>,
}

impl ModelSelection {
    pub fn new(
        provider_id: impl Into<String>,
        model_id: impl Into<String>,
        reasoning_level: Option<String>,
    ) -> Self {
        Self {
            provider_id: provider_id.into(),
            model_id: model_id.into(),
            options: reasoning_level.map(|reasoning_level| ModelSelectionOptions {
                reasoning_level: Some(reasoning_level),
            }),
        }
    }

    pub fn reasoning_level(&self) -> Option<&str> {
        self.options
            .as_ref()
            .and_then(|o| o.reasoning_level.as_deref())
    }

    pub fn label(&self) -> String {
        format!("{}/{}", self.provider_id, self.model_id)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectRootInfo {
    pub root_path: String,
    pub position: i64,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub name_overridden: bool,
    pub host_id: String,
    pub roots: Vec<ProjectRootInfo>,
    pub primary_root: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_root_status: Option<String>,
    pub pinned: bool,
    pub deleted: bool,
    pub position: i64,
    pub created_at: TimestampMs,
    pub updated_at: TimestampMs,
    pub session_count: i64,
    pub last_activity_at: Option<TimestampMs>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionLastError {
    pub code: Option<String>,
    pub message: String,
    pub trace_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionSummary {
    pub session_id: String,
    pub project_id: Option<String>,
    pub host_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub cwd: Option<String>,
    pub worktree_root: Option<String>,
    pub title: String,
    pub title_overridden: bool,
    pub created_at: TimestampMs,
    pub updated_at: TimestampMs,
    pub archived: bool,
    pub pinned: bool,
    pub unread_at: Option<TimestampMs>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub thought_level: Option<String>,
    pub status: Option<String>,
    pub phase: Option<String>,
    pub last_error: Option<SessionLastError>,
}

impl SessionSummary {
    pub fn workspace_key(&self) -> &str {
        match self.workspace_identity.as_deref() {
            Some(id) if !id.trim().is_empty() => id,
            _ => &self.workspace_path,
        }
    }
}

// ── Events ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", content = "params")]
pub enum BridgeEvent {
    #[serde(rename = "bridge.ready")]
    BridgeReady(BridgeInfo),
    #[serde(rename = "bridge.error")]
    BridgeError(BridgeErrorEvent),
    #[serde(rename = "session.snapshot")]
    SessionSnapshot(SessionSnapshotEvent),
    #[serde(rename = "session.delta")]
    SessionDelta(SessionDeltaEvent),
    #[serde(rename = "session.status")]
    SessionStatus(SessionStatusEvent),
    #[serde(rename = "session.permission")]
    SessionPermission(SessionPermissionEvent),
    #[serde(rename = "projects.changed")]
    ProjectsChanged(ProjectsChangedEvent),
    #[serde(rename = "sessions.changed")]
    SessionsChanged(SessionsChangedEvent),
    #[serde(rename = "terminal.data")]
    TerminalData(TerminalDataEvent),
    #[serde(rename = "terminal.exit")]
    TerminalExit(TerminalExitEvent),
    #[serde(rename = "browserExt.changed")]
    BrowserExtChanged(BrowserExtStatus),
    #[serde(rename = "auth.changed")]
    AuthChanged(AuthStatusResult),
    #[serde(rename = "models.changed")]
    ModelsChanged(Value),
    #[serde(rename = "settings.changed")]
    SettingsChanged(SettingsChangedEvent),
    #[serde(rename = "share.progress")]
    ShareProgress(Value),
}

impl BridgeEvent {
    pub fn name(&self) -> &'static str {
        match self {
            BridgeEvent::BridgeReady(_) => "bridge.ready",
            BridgeEvent::BridgeError(_) => "bridge.error",
            BridgeEvent::SessionSnapshot(_) => "session.snapshot",
            BridgeEvent::SessionDelta(_) => "session.delta",
            BridgeEvent::SessionStatus(_) => "session.status",
            BridgeEvent::SessionPermission(_) => "session.permission",
            BridgeEvent::ProjectsChanged(_) => "projects.changed",
            BridgeEvent::SessionsChanged(_) => "sessions.changed",
            BridgeEvent::TerminalData(_) => "terminal.data",
            BridgeEvent::TerminalExit(_) => "terminal.exit",
            BridgeEvent::BrowserExtChanged(_) => "browserExt.changed",
            BridgeEvent::AuthChanged(_) => "auth.changed",
            BridgeEvent::ModelsChanged(_) => "models.changed",
            BridgeEvent::SettingsChanged(_) => "settings.changed",
            BridgeEvent::ShareProgress(_) => "share.progress",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BridgeErrorEvent {
    pub code: String,
    pub message: String,
    pub request_id: Option<u64>,
    pub fatal: bool,
    pub details: Option<Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionSnapshotEvent {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub subscription_id: String,
    pub topic: String,
    pub log_epoch: String,
    pub from_seq: i64,
    pub to_seq: i64,
    pub sent_at: TimestampMs,
    pub snapshot: ConversationSnapshot,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionDeltaEvent {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub subscription_id: String,
    pub topic: String,
    pub from_seq: i64,
    pub to_seq: i64,
    pub sent_at: TimestampMs,
    pub deltas: Vec<ConversationDelta>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PendingInteractionCounts {
    pub permission_count: i64,
    pub user_input_count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionStatusEvent {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub subscription_id: String,
    pub revision: i64,
    pub phase: String,
    pub session_ended: bool,
    pub can_stop: bool,
    pub stop_state: String,
    pub stop_target_kind: String,
    pub active_work_count: i64,
    pub has_background_work: bool,
    pub title: String,
    pub title_source: String,
    pub provider: String,
    pub model: String,
    pub thought: String,
    pub mode: String,
    pub last_error: Option<Value>,
    pub pending_interaction: Option<PendingInteractionCounts>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionPermissionEvent {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub subscription_id: String,
    pub action: String,
    pub interaction_id: String,
    pub kind: String,
    pub interaction: Option<Value>,
}

impl SessionPermissionEvent {
    pub fn pending_interaction(&self) -> Option<PendingInteraction> {
        self.interaction
            .as_ref()
            .and_then(|v| serde_json::from_value::<PendingInteraction>(v.clone()).ok())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectsChangedEvent {
    pub reason: String,
    pub project_id: Option<String>,
    pub at: TimestampMs,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsChangedEvent {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub session_id: Option<String>,
    pub reason: String,
    pub session: Option<SessionSummary>,
    pub at: TimestampMs,
}

// ── v4 ConversationSnapshot (§6.1, §6.2) ─────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionControl {
    pub phase: String,
    pub session_ended: bool,
    pub can_stop: bool,
    pub stop_state: String,
    pub stop_target_kind: String,
    pub active_works: Vec<Value>,
    pub last_error: Option<Value>,
    pub api_retry: Option<Value>,
}

impl Default for SessionControl {
    fn default() -> Self {
        Self {
            phase: "draft".into(),
            session_ended: false,
            can_stop: false,
            stop_state: "idle".into(),
            stop_target_kind: "unknown".into(),
            active_works: Vec::new(),
            last_error: None,
            api_retry: None,
        }
    }
}

impl SessionControl {
    pub fn is_running(&self) -> bool {
        matches!(self.phase.as_str(), "prewarming" | "running")
            || !self.active_works.is_empty()
            || matches!(self.stop_state.as_str(), "stoppable" | "stopping")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionMeta {
    pub title: String,
    pub title_source: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionConfigState {
    pub provider: String,
    pub model: String,
    pub thought: String,
    pub thought_levels: Vec<String>,
    pub followup_mode: String,
    pub mode: String,
    pub model_selection: Option<ModelSelection>,
    pub plan_enabled: Option<bool>,
    pub permission_grant: Option<Value>,
    pub plan_transition: Option<Value>,
}

impl Default for SessionConfigState {
    fn default() -> Self {
        Self {
            provider: String::new(),
            model: String::new(),
            thought: String::new(),
            thought_levels: Vec::new(),
            followup_mode: "queue".into(),
            mode: "build".into(),
            model_selection: None,
            plan_enabled: None,
            permission_grant: None,
            plan_transition: None,
        }
    }
}

impl SessionConfigState {
    pub fn effective_selection(&self) -> Option<ModelSelection> {
        if !self.provider.is_empty() && !self.model.is_empty() {
            Some(ModelSelection::new(
                self.provider.clone(),
                self.model.clone(),
                if self.thought.is_empty() {
                    None
                } else {
                    Some(self.thought.clone())
                },
            ))
        } else {
            self.model_selection.clone()
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ContextWindowUsage {
    pub used_tokens: Option<i64>,
    pub max_tokens: Option<i64>,
    pub auto_compact_threshold_tokens: Option<i64>,
    pub cache: Option<Value>,
    pub breakdown: Option<Value>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CumulativeUsage {
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cache_read_tokens: Option<i64>,
    pub cache_write_tokens: Option<i64>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UsageState {
    pub context_window: Option<ContextWindowUsage>,
    pub cumulative: Option<CumulativeUsage>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

pub const PERMISSION_FULL_ACCESS_OPTION_ID: &str = "fullAccess";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PermissionOption {
    pub option_id: String,
    pub label: String,
    #[serde(rename = "kind")]
    pub kind: String,
    pub response: Option<Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PermissionRequestPayload {
    #[serde(rename = "kind")]
    pub kind: String,
    pub tool_call_id: String,
    pub tool_name: String,
    pub summary: String,
    pub detail: Value,
    pub free_text: Option<bool>,
    pub origin: Option<Value>,
    pub display: Option<Value>,
    pub mode_switch: Option<String>,
    pub full_access_option: Option<Value>,
    pub options: Vec<PermissionOption>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl PermissionRequestPayload {
    /// 官方 CLI 将 fullAccessOption/modeSwitch 放在 payload.options 之外，这里补齐为统一可渲染选项。
    pub fn effective_options(&self) -> Vec<PermissionOption> {
        let mut options = self.options.clone();
        if options
            .iter()
            .any(|option| option.option_id == PERMISSION_FULL_ACCESS_OPTION_ID)
        {
            return options;
        }
        if let Some(raw) = self.full_access_option.as_ref() {
            let mut option: PermissionOption =
                serde_json::from_value(raw.clone()).unwrap_or_default();
            if option.option_id.trim().is_empty() {
                option.option_id = PERMISSION_FULL_ACCESS_OPTION_ID.to_string();
            }
            if option.label.trim().is_empty() {
                option.label = "Full access".to_string();
            }
            if option.kind.trim().is_empty() {
                option.kind = "custom".to_string();
            }
            options.push(option);
        } else if self.mode_switch.as_deref() == Some("fullAccessOnly") {
            options.push(PermissionOption {
                option_id: PERMISSION_FULL_ACCESS_OPTION_ID.to_string(),
                label: "Full access".to_string(),
                kind: "custom".to_string(),
                response: Some(serde_json::json!({ "decision": "deny" })),
            });
        }
        options
    }
}

pub const MAX_CHAT_ATTACHMENTS: usize = 10;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkspaceFileEntry {
    pub name: String,
    pub path: String,
    pub relative_path: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SlashCommandEntry {
    pub name: String,
    pub description: Option<String>,
    pub input_hint: Option<String>,
    pub source: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SkillEntry {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub path: Option<String>,
    pub scope: Option<String>,
    pub plugin_name: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QueueItemView {
    pub queue_item_id: String,
    pub text: String,
    pub dispatch_state: String,
    pub edit_lock_editor_id: Option<String>,
    pub attachment_names: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QueueStateView {
    pub items: Vec<QueueItemView>,
    pub auto_drain: bool,
    pub pause_reason: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UserInputOption {
    pub option_id: String,
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UserInputQuestion {
    pub header: Option<String>,
    pub question: String,
    pub multi_select: bool,
    pub options: Vec<UserInputOption>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UserInputRequest {
    pub interaction_id: String,
    pub prompt: String,
    pub questions: Vec<UserInputQuestion>,
    pub options: Vec<UserInputOption>,
    pub free_text_allowed: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PendingInteraction {
    pub interaction_id: String,
    pub kind: String,
    pub anchor_row_id: Option<i64>,
    pub created_at: TimestampMs,
    pub auto_resolution: Option<Value>,
    pub payload: Value,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl PendingInteraction {
    pub fn permission_payload(&self) -> Option<PermissionRequestPayload> {
        if self.payload.get("kind").and_then(Value::as_str) != Some("permission") {
            return None;
        }
        serde_json::from_value(self.payload.clone()).ok()
    }

    pub fn summary(&self) -> String {
        if let Some(p) = self.permission_payload() {
            return p.summary;
        }
        self.payload
            .get("prompt")
            .and_then(Value::as_str)
            .or_else(|| self.payload.get("summary").and_then(Value::as_str))
            .unwrap_or("")
            .to_string()
    }

    pub fn tool_name(&self) -> Option<String> {
        self.payload
            .get("toolName")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
    }

    pub fn options(&self) -> Vec<PermissionOption> {
        self.permission_payload()
            .map(|p| p.effective_options())
            .unwrap_or_default()
    }

    pub fn user_input_request(&self) -> Option<UserInputRequest> {
        let payload_kind = self.payload.get("kind").and_then(Value::as_str);
        if self.kind != "userInput" && payload_kind != Some("userInput") {
            return None;
        }
        let parse_options = |value: Option<&Value>| -> Vec<UserInputOption> {
            let Some(items) = value.and_then(Value::as_array) else {
                return Vec::new();
            };
            items
                .iter()
                .filter_map(|item| {
                    let obj = item.as_object()?;
                    let option_id = obj
                        .get("optionId")
                        .or_else(|| obj.get("value"))
                        .or_else(|| obj.get("id"))
                        .or_else(|| obj.get("option_id"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let label = obj
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or(option_id.as_str())
                        .to_string();
                    if option_id.is_empty() && label.is_empty() {
                        return None;
                    }
                    Some(UserInputOption {
                        option_id,
                        label,
                        description: obj
                            .get("description")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned),
                    })
                })
                .collect()
        };
        let prompt = self
            .payload
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let questions = self
            .payload
            .get("questions")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let obj = item.as_object()?;
                        let question = obj
                            .get("question")
                            .or_else(|| obj.get("prompt"))
                            .or_else(|| obj.get("text"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if question.is_empty() {
                            return None;
                        }
                        Some(UserInputQuestion {
                            header: obj
                                .get("header")
                                .and_then(Value::as_str)
                                .map(ToOwned::to_owned),
                            question,
                            multi_select: obj
                                .get("multiSelect")
                                .or_else(|| obj.get("multi_select"))
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                            options: parse_options(obj.get("options")),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let options = parse_options(self.payload.get("options"));
        let free_text_allowed = self
            .payload
            .get("freeText")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        Some(UserInputRequest {
            interaction_id: self.interaction_id.clone(),
            prompt,
            questions,
            options,
            free_text_allowed,
        })
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowsWindow {
    pub window: Vec<ConversationRow>,
    pub total_count: i64,
    pub first_row_id: Option<i64>,
    #[serde(default)]
    pub has_more: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ConversationRow {
    pub row_id: i64,
    pub turn_id: String,
    pub entity_id: Option<String>,
    pub product_turn_id: Option<String>,
    pub visibility: Option<String>,
    pub created_at: TimestampMs,
    pub created_at_seq: i64,
    pub actions: Option<Value>,
    pub kind: String,
    // Convenience fields across row kinds; unknown kinds stay losslessly in `extra`.
    pub text: Option<String>,
    pub state: Option<String>,
    pub origin: Option<String>,
    pub execution_kind: Option<String>,
    pub input_kind: Option<String>,
    pub input_origin: Option<String>,
    pub source_command_id: Option<String>,
    pub assistant_response_id: Option<String>,
    pub model: Option<String>,
    pub duration_ms: Option<i64>,
    pub started_at: Option<TimestampMs>,
    pub ended_at: Option<TimestampMs>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub status: Option<String>,
    pub input_text: Option<String>,
    pub input: Option<Value>,
    pub output: Option<Value>,
    pub display: Option<Value>,
    pub error: Option<Value>,
    pub progress: Option<Value>,
    pub approval_interaction_id: Option<String>,
    pub summary_text: Option<String>,
    pub child_session_id: Option<String>,
    pub parent_tool_call_id: Option<String>,
    pub subagent_type: Option<String>,
    pub artifact_version_id: Option<String>,
    pub display_name: Option<String>,
    pub artifact_type: Option<String>,
    pub mime_type: Option<String>,
    pub size_bytes: Option<i64>,
    pub sha256: Option<String>,
    pub reference: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl ConversationRow {
    pub fn text_str(&self) -> &str {
        self.text.as_deref().unwrap_or("")
    }

    pub fn is_turn_header(&self) -> bool {
        self.kind == "turnHeader"
    }
    pub fn is_user_input(&self) -> bool {
        self.kind == "userInput"
    }
    pub fn is_assistant_text(&self) -> bool {
        self.kind == "assistantText"
    }
    pub fn is_reasoning(&self) -> bool {
        self.kind == "reasoning"
    }
    pub fn is_tool_call(&self) -> bool {
        self.kind == "toolCall"
    }
    pub fn is_unreadable(&self) -> bool {
        self.kind == "unreadable"
    }

    /// Per-row parse error stored on tolerant "unreadable" placeholder rows.
    pub fn parse_error(&self) -> Option<&str> {
        self.extra.get("parseError").and_then(Value::as_str)
    }

    pub fn entity_id(&self) -> Option<&str> {
        self.entity_id
            .as_deref()
            .or_else(|| self.extra.get("entityId").and_then(Value::as_str))
    }

    fn action_flag(&self, key: &str) -> bool {
        self.actions
            .as_ref()
            .or_else(|| self.extra.get("actions"))
            .and_then(|actions| actions.get(key))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn can_edit(&self) -> bool {
        self.action_flag("canEdit")
    }

    pub fn can_fork(&self) -> bool {
        self.action_flag("canFork")
    }

    pub fn can_rewind_files(&self) -> bool {
        self.action_flag("canRewindFiles")
    }

    pub fn is_complete(&self) -> bool {
        !self.is_streaming() && !matches!(self.state.as_deref(), Some("streaming" | "interrupted"))
    }

    pub fn is_streaming(&self) -> bool {
        matches!(self.state.as_deref(), Some("streaming"))
            || matches!(self.status.as_deref(), Some("inputStreaming" | "running"))
    }
    pub fn is_failed(&self) -> bool {
        matches!(self.state.as_deref(), Some("failed" | "interrupted"))
            || matches!(self.status.as_deref(), Some("error" | "cancelled"))
    }

    /// Tool call output text, preferring the display projection then raw output.
    pub fn tool_output_text(&self) -> Option<&str> {
        let output = self.output.as_ref()?;
        output
            .get("display")
            .and_then(|d| d.get("output").or_else(|| d.get("text")))
            .and_then(Value::as_str)
            .or_else(|| output.get("output").and_then(Value::as_str))
            .or_else(|| output.get("text").and_then(Value::as_str))
    }

    pub fn tool_error_message(&self) -> Option<&str> {
        self.error
            .as_ref()
            .and_then(|e| e.get("message").or_else(|| e.get("code")))
            .and_then(Value::as_str)
    }

    /// Apply a `row.delta` streamable path (`text`, `inputText`, `output.text`, `summaryText`).
    pub fn append_stream_path(&mut self, path: &str, append: &str) {
        match path {
            "text" => {
                self.text.get_or_insert_with(String::new).push_str(append);
            }
            "inputText" => {
                self.input_text
                    .get_or_insert_with(String::new)
                    .push_str(append);
            }
            "summaryText" => {
                self.summary_text
                    .get_or_insert_with(String::new)
                    .push_str(append);
            }
            "output.text" => {
                let out = self.output.get_or_insert_with(|| serde_json::json!({}));
                if !out.is_object() {
                    *out = serde_json::json!({});
                }
                let obj = out.as_object_mut().expect("object");
                let target = if obj.get("text").is_some_and(Value::is_string) {
                    "text"
                } else if obj.get("output").is_some_and(Value::is_string) {
                    "output"
                } else {
                    "text"
                };
                match obj.get_mut(target) {
                    Some(Value::String(s)) => s.push_str(append),
                    _ => {
                        obj.insert(target.to_string(), Value::String(append.to_string()));
                    }
                }
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSnapshot {
    pub protocol_version: u8,
    pub session_id: String,
    pub log_epoch: String,
    pub seq: i64,
    pub revision: i64,
    pub runtime_initialization: Option<Value>,
    pub control: SessionControl,
    pub availability: Value,
    pub input_routing: Value,
    pub meta: SessionMeta,
    pub config: SessionConfigState,
    pub model_transition: Option<Value>,
    pub usage: UsageState,
    pub queue: Value,
    pub pending_interactions: Vec<PendingInteraction>,
    pub pending_commands: Vec<Value>,
    pub background_works: Vec<Value>,
    pub subagents: Option<Value>,
    pub workflow_runs: Option<Value>,
    pub goal: Option<Value>,
    pub plan: Option<Value>,
    pub latest_file_changes: Option<Value>,
    pub workspace_hook_admission: Option<Value>,
    pub workspace_mcp_admission: Option<Value>,
    pub activity_summary_dismissed: Option<Value>,
    pub activity_avatar_dismissed: Option<Value>,
    pub completed_activity_count: Option<i64>,
    pub rows: RowsWindow,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl<'de> Deserialize<'de> for ConversationSnapshot {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let mut obj = match value {
            Value::Object(map) => map,
            _ => return Err(D::Error::custom("snapshot: expected object")),
        };
        let mut out = ConversationSnapshot::default();
        macro_rules! simple_field {
            ($key:literal, $ty:ty, $slot:expr) => {
                if let Some(v) = obj.remove($key) {
                    $slot = serde_json::from_value::<$ty>(v)
                        .map_err(|err| D::Error::custom(format!("snapshot.{}: {}", $key, err)))?;
                }
            };
        }
        simple_field!("protocolVersion", u8, out.protocol_version);
        simple_field!("sessionId", String, out.session_id);
        simple_field!("logEpoch", String, out.log_epoch);
        simple_field!("seq", i64, out.seq);
        simple_field!("revision", i64, out.revision);
        if let Some(v) = obj.remove("runtimeInitialization") {
            out.runtime_initialization = opt_value(&v);
        }
        if let Some(v) = obj.remove("control") {
            out.control = parse_session_control(v, "snapshot.control").map_err(D::Error::custom)?;
        }
        if let Some(v) = obj.remove("availability") {
            out.availability = v;
        }
        if let Some(v) = obj.remove("inputRouting") {
            out.input_routing = v;
        }
        if let Some(v) = obj.remove("meta") {
            out.meta = parse_meta(v, "snapshot.meta").map_err(D::Error::custom)?;
        }
        if let Some(v) = obj.remove("config") {
            out.config = parse_session_config(v, "snapshot.config").map_err(D::Error::custom)?;
        }
        if let Some(v) = obj.remove("modelTransition") {
            out.model_transition = opt_value(&v);
        }
        if let Some(v) = obj.remove("usage") {
            out.usage = parse_usage(v, "snapshot.usage").map_err(D::Error::custom)?;
        }
        if let Some(v) = obj.remove("queue") {
            out.queue = v;
        }
        if let Some(v) = obj.remove("pendingInteractions") {
            out.pending_interactions =
                parse_pending_interactions(v, "snapshot.pendingInteractions")
                    .map_err(D::Error::custom)?;
        }
        simple_field!("pendingCommands", Vec<Value>, out.pending_commands);
        simple_field!("backgroundWorks", Vec<Value>, out.background_works);
        if let Some(v) = obj.remove("subagents") {
            out.subagents = opt_value(&v);
        }
        if let Some(v) = obj.remove("workflowRuns") {
            out.workflow_runs = opt_value(&v);
        }
        if let Some(v) = obj.remove("goal") {
            out.goal = opt_value(&v);
        }
        if let Some(v) = obj.remove("plan") {
            out.plan = opt_value(&v);
        }
        if let Some(v) = obj.remove("latestFileChanges") {
            out.latest_file_changes = opt_value(&v);
        }
        if let Some(v) = obj.remove("workspaceHookAdmission") {
            out.workspace_hook_admission = opt_value(&v);
        }
        if let Some(v) = obj.remove("workspaceMcpAdmission") {
            out.workspace_mcp_admission = opt_value(&v);
        }
        if let Some(v) = obj.remove("activitySummaryDismissed") {
            out.activity_summary_dismissed = opt_value(&v);
        }
        if let Some(v) = obj.remove("activityAvatarDismissed") {
            out.activity_avatar_dismissed = opt_value(&v);
        }
        if let Some(v) = obj.remove("completedActivityCount") {
            out.completed_activity_count = if v.is_null() {
                None
            } else {
                Some(serde_json::from_value::<i64>(v).map_err(|err| {
                    D::Error::custom(format!("snapshot.completedActivityCount: {err}"))
                })?)
            };
        }
        if let Some(v) = obj.remove("rows") {
            out.rows = parse_rows_window(v, "snapshot.rows").map_err(D::Error::custom)?;
        }
        for (key, value) in obj {
            out.extra.insert(key, value);
        }
        Ok(out)
    }
}
impl Default for ConversationSnapshot {
    fn default() -> Self {
        Self {
            protocol_version: 1,
            session_id: String::new(),
            log_epoch: String::new(),
            seq: 0,
            revision: 0,
            runtime_initialization: None,
            control: SessionControl::default(),
            availability: Value::Null,
            input_routing: Value::Null,
            meta: SessionMeta::default(),
            config: SessionConfigState::default(),
            model_transition: None,
            usage: UsageState::default(),
            queue: Value::Null,
            pending_interactions: Vec::new(),
            pending_commands: Vec::new(),
            background_works: Vec::new(),
            subagents: None,
            workflow_runs: None,
            goal: None,
            plan: None,
            latest_file_changes: None,
            workspace_hook_admission: None,
            workspace_mcp_admission: None,
            activity_summary_dismissed: None,
            activity_avatar_dismissed: None,
            completed_activity_count: None,
            rows: RowsWindow::default(),
            extra: BTreeMap::new(),
        }
    }
}

fn opt_value(v: &Value) -> Option<Value> {
    if v.is_null() { None } else { Some(v.clone()) }
}

impl ConversationSnapshot {
    /// Apply a key-level `state.updated` patch: present keys replace wholesale;
    /// absent keys are untouched (never deep-merged), per §4.4.
    pub fn apply_patch(&mut self, patch: &StatePatch) {
        for (key, value) in &patch.0 {
            match key.as_str() {
                "revision" => {
                    if let Some(v) = value.as_i64() {
                        self.revision = v;
                    }
                }
                "control" => {
                    if let Ok(v) = serde_json::from_value::<SessionControl>(value.clone()) {
                        self.control = v;
                    }
                }
                "availability" => self.availability = value.clone(),
                "inputRouting" => self.input_routing = value.clone(),
                "meta" => {
                    if let Ok(v) = serde_json::from_value::<SessionMeta>(value.clone()) {
                        self.meta = v;
                    }
                }
                "config" => {
                    if let Ok(v) = serde_json::from_value::<SessionConfigState>(value.clone()) {
                        self.config = v;
                    }
                }
                "usage" => {
                    if let Ok(v) = serde_json::from_value::<UsageState>(value.clone()) {
                        self.usage = v;
                    }
                }
                "queue" => self.queue = value.clone(),
                "pendingInteractions" => {
                    self.pending_interactions =
                        serde_json::from_value::<Vec<PendingInteraction>>(value.clone())
                            .unwrap_or_default();
                }
                "pendingCommands" => {
                    self.pending_commands =
                        serde_json::from_value::<Vec<Value>>(value.clone()).unwrap_or_default();
                }
                "backgroundWorks" => {
                    self.background_works =
                        serde_json::from_value::<Vec<Value>>(value.clone()).unwrap_or_default();
                }
                "runtimeInitialization" => self.runtime_initialization = opt_value(value),
                "modelTransition" => self.model_transition = opt_value(value),
                "subagents" => self.subagents = opt_value(value),
                "workflowRuns" => self.workflow_runs = opt_value(value),
                "goal" => self.goal = opt_value(value),
                "plan" => self.plan = opt_value(value),
                "latestFileChanges" => self.latest_file_changes = opt_value(value),
                "workspaceHookAdmission" => self.workspace_hook_admission = opt_value(value),
                "workspaceMcpAdmission" => self.workspace_mcp_admission = opt_value(value),
                "activitySummaryDismissed" => self.activity_summary_dismissed = opt_value(value),
                "activityAvatarDismissed" => self.activity_avatar_dismissed = opt_value(value),
                "completedActivityCount" => self.completed_activity_count = value.as_i64(),
                other => {
                    self.extra.insert(other.to_string(), value.clone());
                }
            }
        }
    }

    pub fn phase(&self) -> &str {
        &self.control.phase
    }

    pub fn streaming(&self) -> bool {
        self.control.is_running()
            || self.rows.window.iter().any(|r| r.is_streaming())
            || !self.pending_interactions.is_empty() && !self.control.session_ended
    }

    pub fn queue_view(&self) -> QueueStateView {
        let queue = &self.queue;
        let items = queue
            .get("items")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let obj = item.as_object()?;
                        let queue_item_id = obj
                            .get("queueItemId")
                            .or_else(|| obj.get("id"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let text = obj
                            .get("text")
                            .or_else(|| obj.get("rawText"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let dispatch_state = obj
                            .get("dispatch")
                            .and_then(|dispatch| dispatch.get("state"))
                            .and_then(Value::as_str)
                            .or_else(|| obj.get("dispatchState").and_then(Value::as_str))
                            .or_else(|| obj.get("status").and_then(Value::as_str))
                            .unwrap_or("")
                            .to_string();
                        let edit_lock_editor_id = obj
                            .get("editLock")
                            .and_then(|lock| lock.get("editorId"))
                            .and_then(Value::as_str)
                            .or_else(|| obj.get("editLockEditorId").and_then(Value::as_str))
                            .map(ToOwned::to_owned);
                        let attachment_names = obj
                            .get("attachments")
                            .and_then(Value::as_array)
                            .map(|attachments| {
                                attachments
                                    .iter()
                                    .filter_map(|attachment| {
                                        attachment
                                            .as_object()
                                            .and_then(|a| a.get("name"))
                                            .and_then(Value::as_str)
                                            .or_else(|| attachment.as_str())
                                            .map(ToOwned::to_owned)
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        if queue_item_id.is_empty() && text.is_empty() {
                            return None;
                        }
                        Some(QueueItemView {
                            queue_item_id,
                            text,
                            dispatch_state,
                            edit_lock_editor_id,
                            attachment_names,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let auto_drain = queue
            .get("autoDrain")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let pause_reason = queue
            .get("pauseReason")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        QueueStateView {
            items,
            auto_drain,
            pause_reason,
        }
    }
}

impl<'de> Deserialize<'de> for RowsWindow {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        parse_rows_window(value, "rows").map_err(D::Error::custom)
    }
}

fn expect_object(value: Value, path: &str) -> Result<serde_json::Map<String, Value>, String> {
    match value {
        Value::Object(map) => Ok(map),
        _ => Err(format!("{path}: expected object")),
    }
}

fn take_typed<T: DeserializeOwned>(
    obj: &mut serde_json::Map<String, Value>,
    key: &str,
    path: &str,
    slot: &mut T,
) -> Result<(), String> {
    if let Some(value) = obj.remove(key) {
        *slot = serde_json::from_value::<T>(value).map_err(|err| format!("{path}.{key}: {err}"))?;
    }
    Ok(())
}

fn take_opt_value(obj: &mut serde_json::Map<String, Value>, key: &str, slot: &mut Option<Value>) {
    if let Some(value) = obj.remove(key) {
        *slot = opt_value(&value);
    }
}

fn take_opt_i64(
    obj: &mut serde_json::Map<String, Value>,
    key: &str,
    path: &str,
    slot: &mut Option<i64>,
) -> Result<(), String> {
    if let Some(value) = obj.remove(key) {
        *slot = if value.is_null() {
            None
        } else {
            Some(
                serde_json::from_value::<i64>(value)
                    .map_err(|err| format!("{path}.{key}: {err}"))?,
            )
        };
    }
    Ok(())
}

fn parse_meta(value: Value, path: &str) -> Result<SessionMeta, String> {
    let mut obj = expect_object(value, path)?;
    let mut out = SessionMeta::default();
    take_typed(&mut obj, "title", path, &mut out.title)?;
    take_typed(&mut obj, "titleSource", path, &mut out.title_source)?;
    Ok(out)
}

fn parse_model_selection(value: Value, path: &str) -> Result<ModelSelection, String> {
    let mut obj = expect_object(value, path)?;
    let mut out = ModelSelection::default();
    take_typed(&mut obj, "providerId", path, &mut out.provider_id)?;
    take_typed(&mut obj, "modelId", path, &mut out.model_id)?;
    if let Some(options) = obj.remove("options") {
        if options.is_null() {
            out.options = None;
        } else {
            let opt_path = format!("{path}.options");
            let mut options_obj = expect_object(options, &opt_path)?;
            let mut parsed = ModelSelectionOptions::default();
            if let Some(level) = options_obj.remove("reasoningLevel") {
                parsed.reasoning_level = if level.is_null() {
                    None
                } else {
                    Some(
                        serde_json::from_value::<String>(level)
                            .map_err(|err| format!("{opt_path}.reasoningLevel: {err}"))?,
                    )
                };
            }
            out.options = Some(parsed);
        }
    }
    Ok(out)
}

fn parse_session_control(value: Value, path: &str) -> Result<SessionControl, String> {
    let mut obj = expect_object(value, path)?;
    let mut out = SessionControl::default();
    take_typed(&mut obj, "phase", path, &mut out.phase)?;
    take_typed(&mut obj, "sessionEnded", path, &mut out.session_ended)?;
    take_typed(&mut obj, "canStop", path, &mut out.can_stop)?;
    take_typed(&mut obj, "stopState", path, &mut out.stop_state)?;
    take_typed(&mut obj, "stopTargetKind", path, &mut out.stop_target_kind)?;
    take_typed(&mut obj, "activeWorks", path, &mut out.active_works)?;
    take_opt_value(&mut obj, "lastError", &mut out.last_error);
    take_opt_value(&mut obj, "apiRetry", &mut out.api_retry);
    Ok(out)
}

fn parse_session_config(value: Value, path: &str) -> Result<SessionConfigState, String> {
    let mut obj = expect_object(value, path)?;
    let mut out = SessionConfigState::default();
    take_typed(&mut obj, "provider", path, &mut out.provider)?;
    take_typed(&mut obj, "model", path, &mut out.model)?;
    take_typed(&mut obj, "thought", path, &mut out.thought)?;
    take_typed(&mut obj, "thoughtLevels", path, &mut out.thought_levels)?;
    take_typed(&mut obj, "followupMode", path, &mut out.followup_mode)?;
    take_typed(&mut obj, "mode", path, &mut out.mode)?;
    if let Some(v) = obj.remove("modelSelection") {
        out.model_selection = if v.is_null() {
            None
        } else {
            Some(parse_model_selection(v, &format!("{path}.modelSelection"))?)
        };
    }
    if let Some(v) = obj.remove("planEnabled") {
        out.plan_enabled = if v.is_null() {
            None
        } else {
            Some(
                serde_json::from_value::<bool>(v)
                    .map_err(|err| format!("{path}.planEnabled: {err}"))?,
            )
        };
    }
    take_opt_value(&mut obj, "permissionGrant", &mut out.permission_grant);
    take_opt_value(&mut obj, "planTransition", &mut out.plan_transition);
    Ok(out)
}

fn parse_context_window_usage(value: Value, path: &str) -> Result<ContextWindowUsage, String> {
    let mut obj = expect_object(value, path)?;
    let mut out = ContextWindowUsage::default();
    take_opt_i64(&mut obj, "usedTokens", path, &mut out.used_tokens)?;
    take_opt_i64(&mut obj, "maxTokens", path, &mut out.max_tokens)?;
    take_opt_i64(
        &mut obj,
        "autoCompactThresholdTokens",
        path,
        &mut out.auto_compact_threshold_tokens,
    )?;
    take_opt_value(&mut obj, "cache", &mut out.cache);
    take_opt_value(&mut obj, "breakdown", &mut out.breakdown);
    out.extra = obj.into_iter().collect();
    Ok(out)
}

fn parse_cumulative_usage(value: Value, path: &str) -> Result<CumulativeUsage, String> {
    let mut obj = expect_object(value, path)?;
    let mut out = CumulativeUsage::default();
    take_opt_i64(&mut obj, "inputTokens", path, &mut out.input_tokens)?;
    take_opt_i64(&mut obj, "outputTokens", path, &mut out.output_tokens)?;
    take_opt_i64(
        &mut obj,
        "cacheReadTokens",
        path,
        &mut out.cache_read_tokens,
    )?;
    take_opt_i64(
        &mut obj,
        "cacheWriteTokens",
        path,
        &mut out.cache_write_tokens,
    )?;
    out.extra = obj.into_iter().collect();
    Ok(out)
}

fn parse_usage(value: Value, path: &str) -> Result<UsageState, String> {
    let mut obj = expect_object(value, path)?;
    let mut out = UsageState::default();
    if let Some(v) = obj.remove("contextWindow") {
        out.context_window = if v.is_null() {
            None
        } else {
            Some(parse_context_window_usage(
                v,
                &format!("{path}.contextWindow"),
            )?)
        };
    }
    if let Some(v) = obj.remove("cumulative") {
        out.cumulative = if v.is_null() {
            None
        } else {
            Some(parse_cumulative_usage(v, &format!("{path}.cumulative"))?)
        };
    }
    out.extra = obj.into_iter().collect();
    Ok(out)
}

fn parse_pending_interaction(value: Value, path: &str) -> Result<PendingInteraction, String> {
    let mut obj = expect_object(value, path)?;
    let mut out = PendingInteraction::default();
    take_typed(&mut obj, "interactionId", path, &mut out.interaction_id)?;
    take_typed(&mut obj, "kind", path, &mut out.kind)?;
    take_opt_i64(&mut obj, "anchorRowId", path, &mut out.anchor_row_id)?;
    take_typed(&mut obj, "createdAt", path, &mut out.created_at)?;
    take_opt_value(&mut obj, "autoResolution", &mut out.auto_resolution);
    if let Some(payload) = obj.remove("payload") {
        out.payload = payload;
    }
    out.extra = obj.into_iter().collect();
    Ok(out)
}

fn parse_pending_interactions(value: Value, path: &str) -> Result<Vec<PendingInteraction>, String> {
    let items = match value {
        Value::Array(items) => items,
        _ => return Err(format!("{path}: expected array")),
    };
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.into_iter().enumerate() {
        out.push(parse_pending_interaction(
            item,
            &format!("{path}[{index}]"),
        )?);
    }
    Ok(out)
}

fn validate_conversation_row_fields(value: &Value, path: &str) -> Result<(), String> {
    let Some(obj) = value.as_object() else {
        return Err(format!("{path}: expected object"));
    };
    for key in ["rowId", "createdAt", "createdAtSeq"] {
        if let Some(v) = obj.get(key) {
            if v.as_i64().is_none() && v.as_u64().is_none() {
                return Err(format!("{path}.{key}: expected integer"));
            }
            if v.as_u64().is_some_and(|n| n > i64::MAX as u64) {
                return Err(format!("{path}.{key}: integer out of range"));
            }
        }
    }
    for key in ["durationMs", "startedAt", "endedAt", "sizeBytes"] {
        if let Some(v) = obj.get(key) {
            if !v.is_null() && v.as_i64().is_none() && v.as_u64().is_none() {
                return Err(format!("{path}.{key}: expected integer or null"));
            }
        }
    }
    for key in ["turnId", "kind"] {
        if let Some(v) = obj.get(key) {
            if !v.is_string() {
                return Err(format!("{path}.{key}: expected string"));
            }
        }
    }
    for key in [
        "entityId",
        "productTurnId",
        "visibility",
        "text",
        "state",
        "origin",
        "executionKind",
        "inputKind",
        "inputOrigin",
        "sourceCommandId",
        "assistantResponseId",
        "model",
        "toolCallId",
        "toolName",
        "status",
        "inputText",
        "approvalInteractionId",
        "summaryText",
        "childSessionId",
        "parentToolCallId",
        "subagentType",
        "artifactVersionId",
        "displayName",
        "artifactType",
        "mimeType",
        "sha256",
        "reference",
    ] {
        if let Some(v) = obj.get(key) {
            if !v.is_null() && !v.is_string() {
                return Err(format!("{path}.{key}: expected string or null"));
            }
        }
    }
    Ok(())
}

fn unreadable_row_placeholder(value: &Value, parse_error: String) -> ConversationRow {
    let obj = value.as_object();
    let get_str = |key: &str| {
        obj.and_then(|map| map.get(key))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let get_int = |key: &str| {
        obj.and_then(|map| map.get(key))
            .and_then(Value::as_i64)
            .unwrap_or(0)
    };
    let mut extra = BTreeMap::new();
    if let Some(kind) = obj.and_then(|map| map.get("kind")).and_then(Value::as_str) {
        extra.insert("sourceKind".to_string(), Value::String(kind.to_string()));
    }
    extra.insert("parseError".to_string(), Value::String(parse_error));
    ConversationRow {
        row_id: get_int("rowId"),
        turn_id: get_str("turnId"),
        created_at: get_int("createdAt"),
        created_at_seq: get_int("createdAtSeq"),
        kind: "unreadable".to_string(),
        extra,
        ..Default::default()
    }
}

fn parse_rows_window(value: Value, path: &str) -> Result<RowsWindow, String> {
    let mut obj = expect_object(value, path)?;
    let mut out = RowsWindow::default();
    let has_more_explicit = obj.contains_key("hasMore");
    if let Some(v) = obj.remove("hasMore") {
        out.has_more = if v.is_null() {
            false
        } else {
            serde_json::from_value::<bool>(v).map_err(|err| format!("{path}.hasMore: {err}"))?
        };
    }
    if let Some(v) = obj.remove("totalCount") {
        out.total_count = if v.is_null() {
            0
        } else {
            serde_json::from_value::<i64>(v).map_err(|err| format!("{path}.totalCount: {err}"))?
        };
    }
    if let Some(v) = obj.remove("firstRowId") {
        out.first_row_id = if v.is_null() {
            None
        } else {
            Some(
                serde_json::from_value::<i64>(v)
                    .map_err(|err| format!("{path}.firstRowId: {err}"))?,
            )
        };
    }
    if let Some(v) = obj.remove("window") {
        let items = match v {
            Value::Array(items) => items,
            _ => return Err(format!("{path}.window: expected array")),
        };
        let mut rows = Vec::with_capacity(items.len());
        for (index, item) in items.into_iter().enumerate() {
            let row_path = format!("{path}.window[{index}]");
            if let Err(message) = validate_conversation_row_fields(&item, &row_path) {
                rows.push(unreadable_row_placeholder(&item, message));
                continue;
            }
            match serde_json::from_value::<ConversationRow>(item.clone()) {
                Ok(row) => rows.push(row),
                Err(err) => rows.push(unreadable_row_placeholder(
                    &item,
                    format!("{row_path}: {err}"),
                )),
            }
        }
        out.window = rows;
    }
    if !has_more_explicit {
        out.has_more = out
            .window
            .first()
            .zip(out.first_row_id)
            .is_some_and(|(row, first)| row.row_id > first);
    }
    Ok(out)
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StatePatch(pub BTreeMap<String, Value>);

impl StatePatch {
    pub fn contains(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.0.keys()
    }
    pub fn revision(&self) -> Option<i64> {
        self.0.get("revision").and_then(Value::as_i64)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ConversationDelta {
    pub op: String,
    pub row: Option<ConversationRow>,
    pub row_id: Option<i64>,
    pub from_row_id: Option<i64>,
    pub path: Option<String>,
    pub append: Option<String>,
    pub patch: Option<StatePatch>,
    pub run_id: Option<String>,
    pub revision: Option<i64>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

// ── Method params & results (§5, §11) ────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectsListParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_deleted: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectsListResult {
    pub projects: Vec<ProjectSummary>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectsOpenParams {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectsOpenResult {
    pub project: ProjectSummary,
    pub created: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectsRemoveParams {
    pub project_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purge_data: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectsRemoveResult {
    pub project_id: String,
    pub removed: bool,
    pub purged: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsListParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_archived: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_deleted: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsListResult {
    pub sessions: Vec<SessionSummary>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsCreateParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsCreateResult {
    pub session_id: String,
    pub project_id: Option<String>,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub additional_directories: Vec<String>,
    pub ack_status: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsRenameParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub title: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsRenameResult {
    pub session: SessionSummary,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsDeleteParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsDeleteResult {
    pub session_id: String,
    pub deleted: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LogEpochSeq {
    pub log_epoch: String,
    pub seq: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionSubscribeParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<LogEpochSeq>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionSubscribeResult {
    pub session_id: String,
    pub workspace_path: String,
    pub subscription_id: String,
    pub mode: String,
    pub log_epoch: String,
    pub topic: String,
    pub open_timing: Option<Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionUnsubscribeParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub subscription_id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionUnsubscribeResult {
    pub unsubscribed: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionSendParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested_delivery: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<Attachment>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionCancelParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_foreground_execution_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionReplyPermissionParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub interaction_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<BTreeMap<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CommandAckResult {
    pub ack: CommandAck,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CommandAck {
    pub memory_enabled: Option<bool>,
    pub ttft_excluded: Option<String>,
    pub command_id: String,
    pub status: String,
    pub reason_code: Option<String>,
    pub message: Option<String>,
    pub revision_at_decision: i64,
    pub result: Option<Value>,
}

impl CommandAck {
    pub fn is_accepted(&self) -> bool {
        matches!(self.status.as_str(), "accepted" | "duplicate" | "noop")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelsListParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection: Option<ModelSelection>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelOptionView {
    pub model_id: String,
    pub config: Value,
    pub reasoning_levels: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelProviderView {
    pub provider_id: String,
    pub provider_name: Option<String>,
    pub template_id: Option<String>,
    pub config: Value,
    pub models: Vec<ModelOptionView>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelsListResult {
    pub revision: i64,
    pub providers: Vec<ModelProviderView>,
    pub preferred_selection: Option<ModelSelection>,
    pub effective_selection: Option<ModelSelection>,
    pub selection_issue: Option<String>,
    pub default_selection: Option<ModelSelection>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelsSelectParams {
    pub provider_id: String,
    pub model_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_level: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelsSelectResult {
    pub selection: ModelSelection,
    pub scope: String,
    pub ack: Option<CommandAck>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesListParams {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_hidden: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    #[serde(rename = "type")]
    pub entry_type: String,
    pub is_symbolic_link: Option<bool>,
}

impl FileEntry {
    pub fn is_dir(&self) -> bool {
        self.entry_type == "directory" || self.entry_type == "dir"
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesListResult {
    pub path: String,
    pub entries: Vec<FileEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesReadParams {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FileTextSlice {
    pub path: String,
    pub content: String,
    pub offset: u64,
    pub bytes_read: u64,
    pub total_bytes: u64,
    pub truncated: bool,
    pub is_binary: bool,
}

/// Extended `files.read` metadata (Phase 2 §4). Deserialized alongside the
/// legacy `FileTextSlice` fields and stored in `FilesState`/`PreviewState`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilePreviewMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base64: Option<String>,
}

impl FilePreviewMeta {
    pub fn is_image(&self) -> bool {
        matches!(self.preview_kind.as_deref(), Some("image" | "svg"))
            || self
                .mime_type
                .as_deref()
                .is_some_and(|m| m.starts_with("image/"))
    }

    pub fn has_local_image(&self) -> bool {
        self.is_image() && self.local_path.as_deref().is_some_and(|p| !p.is_empty())
    }

    pub fn effective_kind(&self, path: &str, is_binary: bool) -> String {
        if let Some(kind) = self.preview_kind.as_deref() {
            return kind.to_string();
        }
        if self.is_image() {
            return "image".to_string();
        }
        if is_binary {
            return "binary".to_string();
        }
        let path = path.to_ascii_lowercase();
        if path.ends_with(".md") || path.ends_with(".markdown") || path.ends_with(".mdx") {
            "markdown".to_string()
        } else if path.ends_with(".svg") {
            "svg".to_string()
        } else if path.ends_with(".png")
            || path.ends_with(".jpg")
            || path.ends_with(".jpeg")
            || path.ends_with(".webp")
            || path.ends_with(".gif")
        {
            "image".to_string()
        } else if path.ends_with(".pdf") {
            "pdf".to_string()
        } else if path.ends_with(".html") || path.ends_with(".htm") {
            "html".to_string()
        } else if path.ends_with(".mp4")
            || path.ends_with(".webm")
            || path.ends_with(".mp3")
            || path.ends_with(".wav")
        {
            "media".to_string()
        } else {
            "text".to_string()
        }
    }
}

/// Wire shape of a `files.read` result: legacy slice fields + optional Phase 2 metadata.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FileReadResult {
    pub path: String,
    pub content: String,
    pub offset: u64,
    pub bytes_read: u64,
    pub total_bytes: u64,
    pub truncated: bool,
    pub is_binary: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base64: Option<String>,
}

impl FileReadResult {
    pub fn into_parts(self) -> (FileTextSlice, FilePreviewMeta) {
        let meta = FilePreviewMeta {
            local_path: self.local_path,
            mime_type: self.mime_type,
            preview_kind: self.preview_kind,
            base64: self.base64,
        };
        let slice = FileTextSlice {
            path: self.path,
            content: self.content,
            offset: self.offset,
            bytes_read: self.bytes_read,
            total_bytes: self.total_bytes,
            truncated: self.truncated,
            is_binary: self.is_binary,
        };
        (slice, meta)
    }
}

impl FileTextSlice {
    pub fn display_name(&self) -> &str {
        self.path.rsplit(['/', '\\']).next().unwrap_or(&self.path)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitStatusParams {
    pub workspace_path: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitStatusResult {
    pub summary: Value,
    pub unstaged: Vec<Value>,
    pub staged: Vec<Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitDiffParams {
    pub workspace_path: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub staged: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitDiffResult {
    pub path: String,
    pub availability: String,
    pub patch: Option<String>,
    pub before_content: Option<String>,
    pub after_content: Option<String>,
    pub summary: Option<String>,
}

// ── Demo-only methods (§7.4) ─────────────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DemoConfigureParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chunk_chars: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_approve_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DemoConfigureResult {
    pub rate: f64,
    pub chunk_chars: u32,
    pub paused: bool,
    pub auto_approve_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DemoReplayParams {
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DemoReplayResult {
    pub started: bool,
    pub session_id: String,
    pub total_chunks: u64,
    pub total_lines: u64,
    pub estimated_duration_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DemoStateParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DemoSessionState {
    pub session_id: String,
    pub streaming: bool,
    pub paused: bool,
    pub chunks_emitted: u64,
    pub total_chunks: u64,
    pub subscribers: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DemoStateResult {
    pub sessions: Vec<DemoSessionState>,
}

// ── Phase 2/3: Terminal PTY (§1) ─────────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TerminalCreateParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cols: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TerminalCreateResult {
    pub id: String,
    pub shell: String,
    pub cwd: String,
    pub cols: u32,
    pub rows: u32,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TerminalWriteParams {
    pub id: String,
    pub data: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TerminalResizeParams {
    pub id: String,
    pub cols: u32,
    pub rows: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TerminalDisposeParams {
    pub id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OkResult {
    pub ok: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TerminalDataEvent {
    pub id: String,
    pub data: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TerminalExitEvent {
    pub id: String,
    pub exit_code: i32,
}

// ── Phase 2/3: Git branches & writes (§2) ────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitBranchesParams {
    pub workspace_path: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitBranchInfo {
    pub name: String,
    pub current: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ahead: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behind: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitBranchesResult {
    pub current: Option<String>,
    pub branches: Vec<GitBranchInfo>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitSwitchBranchParams {
    pub workspace_path: String,
    pub branch: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitSwitchBranchResult {
    pub ok: bool,
    pub branch: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitPathsParams {
    pub workspace_path: String,
    pub paths: Vec<String>,
}

pub type GitStageParams = GitPathsParams;
pub type GitUnstageParams = GitPathsParams;
pub type GitDiscardParams = GitPathsParams;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitCommitParams {
    pub workspace_path: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitCommitResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

// ── Phase 2/3: Workflow timeline (§3) ────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkflowRunNode {
    pub id: String,
    pub label: String,
    #[serde(rename = "kind")]
    pub kind: String,
    pub status: String,
    pub depends_on: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<TimestampMs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl WorkflowRunNode {
    pub fn is_terminal(&self) -> bool {
        matches!(self.status.as_str(), "completed" | "failed" | "blocked")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkflowRun {
    pub id: String,
    pub session_id: String,
    pub title: String,
    pub status: String,
    pub started_at: TimestampMs,
    pub finished_at: Option<TimestampMs>,
    pub duration_ms: Option<i64>,
    pub summary: Option<String>,
    pub nodes: Vec<WorkflowRunNode>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl WorkflowRun {
    pub fn is_running(&self) -> bool {
        matches!(self.status.as_str(), "pending" | "running")
    }

    pub fn completed_nodes(&self) -> usize {
        self.nodes
            .iter()
            .filter(|n| n.status == "completed")
            .count()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkflowListRunsParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkflowListRunsResult {
    pub runs: Vec<WorkflowRun>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkflowGetRunParams {
    pub run_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkflowGetRunResult {
    pub run: WorkflowRun,
}

// ── Phase 2/3: Attachments & rich file preview metadata (§4) ─────────────────

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Attachment {
    pub path: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

impl Attachment {
    pub fn new(path: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            name: name.into(),
            ..Default::default()
        }
    }
}

// ── Phase 2/3: Chrome extension bridge (§5) ──────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrowserExtStatusParams {}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrowserExtStartParams {}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrowserExtStopParams {}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrowserExtTabsParams {}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrowserExtTab {
    pub id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_id: Option<i64>,
    pub title: String,
    pub url: String,
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attached: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrowserExtStatus {
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    pub connected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension_path: Option<String>,
    pub generation: i64,
    pub tabs: Vec<BrowserExtTab>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl BrowserExtStatus {
    pub fn active_tab(&self) -> Option<&BrowserExtTab> {
        self.tabs
            .iter()
            .find(|tab| tab.active)
            .or_else(|| self.tabs.first())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrowserExtTabsResult {
    pub tabs: Vec<BrowserExtTab>,
}

// ── Phase 2/3: Auth / OAuth (§6) ─────────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AuthStatusParams {}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AuthStatusResult {
    pub authenticated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_label: Option<String>,
    pub login_url: String,
    #[serde(rename = "mode")]
    pub mode: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AuthStartOAuthParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AuthStartOAuthResult {
    pub authorize_url: String,
    pub state: String,
    pub provider: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AuthHandleCallbackParams {
    pub url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AuthHandleCallbackResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

// ── Milestone 1 settings, auth, session, queue and catalog RPCs ─────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SettingsGetParams {}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SettingsUpdateParams {
    pub patch: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SettingsResult {
    pub settings: Value,
}

pub type SettingsGetResult = SettingsResult;
pub type SettingsUpdateResult = SettingsResult;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SettingsChangedEvent {
    pub keys: Vec<String>,
    pub settings: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AuthLogoutParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub all: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AuthLogoutResult {
    pub ok: bool,
    pub auth: AuthStatusResult,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsPinParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub pinned: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsPinResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionSummary>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsArchiveParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub archived: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsArchiveResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionSummary>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsSetUnreadParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub unread: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_unread_at: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionsSetUnreadResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionSummary>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionLoadOlderParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub before_row_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionLoadOlderResult {
    pub rows: Vec<ConversationRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_seq: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_revision: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_log_epoch: Option<String>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionReplyUserInputParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub interaction_id: String,
    pub answer: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionReplyUserInputResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ack: Option<CommandAck>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionEditQueryParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub row_id: i64,
    pub entity_id: String,
    pub new_text: String,
    pub base_revision: i64,
    pub base_log_epoch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<Attachment>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionForkParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub row_id: i64,
    pub entity_id: String,
    pub base_revision: i64,
    pub base_log_epoch: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionRewindFilesParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub row_id: i64,
    pub entity_id: String,
    pub base_revision: i64,
    pub base_log_epoch: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionCommandResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ack: Option<CommandAck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QueueDeleteParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub queue_item_id: String,
    pub base_revision: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QueueSendNowParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub queue_item_id: String,
    pub base_revision: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QueueEditParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub queue_item_id: String,
    pub new_text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QueueSetAutoDrainParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub auto_drain: bool,
    pub base_revision: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QueueSetFollowupModeParams {
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub mode: String,
    pub base_revision: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesSearchParams {
    pub root_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub query: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesSearchResult {
    pub files: Vec<WorkspaceFileEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CommandsListParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CommandsListResult {
    pub commands: Vec<SlashCommandEntry>,
    pub skills: Vec<SkillEntry>,
}

// ── Milestone 2 workbench power RPCs ─────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitCommitEntry {
    pub hash: String,
    pub short_hash: String,
    pub subject: String,
    pub author: String,
    pub date: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TextSearchMatch {
    pub path: String,
    pub relative_path: String,
    pub line: u32,
    pub column: u32,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrowserBackendDescriptor {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation: Option<i64>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub backend_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_support_overrides: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrowserExtDescribeParams {}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrowserExtDescribeResult {
    pub browsers: Vec<BrowserBackendDescriptor>,
    pub connected_count: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrowserExtExecuteParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser_id: Option<String>,
    pub session_id: String,
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub command: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrowserExtExecuteResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitPushParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub set_upstream: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitOutputResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

pub type GitPushResult = GitOutputResult;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitPullParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

pub type GitPullResult = GitOutputResult;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitFetchParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

pub type GitFetchResult = GitOutputResult;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitCreateBranchParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkout: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitCreateBranchResult {
    pub ok: bool,
    pub branch: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitDeleteBranchParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub force: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitDeleteBranchResult {
    pub ok: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitStashParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

pub type GitStashResult = GitOutputResult;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitStashPopParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

pub type GitStashPopResult = GitOutputResult;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitLogParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitLogResult {
    pub commits: Vec<GitCommitEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesWriteParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub path: String,
    pub content: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesWriteResult {
    pub ok: bool,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesCreateDirParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub path: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesCreateDirResult {
    pub ok: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesRenameParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesRenameResult {
    pub ok: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesDeleteParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub path: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesDeleteResult {
    pub ok: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesSearchTextParams {
    pub workspace_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    pub query: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FilesSearchTextResult {
    pub matches: Vec<TextSearchMatch>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_omit_none_fields() {
        macro_rules! assert_no_null {
            ($($ty:ty),+ $(,)?) => {
                $({
                    let value = serde_json::to_string(&<$ty as Default>::default()).unwrap();
                    assert!(
                        !value.contains("null"),
                        "{} serialized null: {value}",
                        stringify!($ty)
                    );
                })+
            };
        }
        assert_no_null!(
            HelloParams,
            PingParams,
            ProjectsListParams,
            ProjectsOpenParams,
            ProjectsRemoveParams,
            SessionsListParams,
            SessionsCreateParams,
            SessionsRenameParams,
            SessionsDeleteParams,
            SessionSubscribeParams,
            SessionUnsubscribeParams,
            SessionSendParams,
            SessionCancelParams,
            SessionReplyPermissionParams,
            ModelsListParams,
            ModelsSelectParams,
            FilesListParams,
            FilesReadParams,
            GitStatusParams,
            GitDiffParams,
            DemoConfigureParams,
            DemoReplayParams,
            DemoStateParams,
            TerminalCreateParams,
            TerminalWriteParams,
            TerminalResizeParams,
            TerminalDisposeParams,
            GitBranchesParams,
            GitSwitchBranchParams,
            GitStageParams,
            GitUnstageParams,
            GitDiscardParams,
            GitCommitParams,
            WorkflowListRunsParams,
            WorkflowGetRunParams,
            BrowserExtStatusParams,
            BrowserExtStartParams,
            BrowserExtStopParams,
            BrowserExtTabsParams,
            AuthStatusParams,
            AuthStartOAuthParams,
            AuthHandleCallbackParams,
        );

        // Optional-only params serialize as empty objects, not null-filled maps.
        assert_eq!(
            serde_json::to_string(&TerminalCreateParams::default()).unwrap(),
            "{}"
        );
        assert_eq!(
            serde_json::to_string(&ModelsListParams::default()).unwrap(),
            "{}"
        );
        assert_eq!(
            serde_json::to_string(&WorkflowListRunsParams::default()).unwrap(),
            "{}"
        );
        assert_eq!(
            serde_json::to_string(&AuthStartOAuthParams::default()).unwrap(),
            "{}"
        );

        // SessionSendParams omits every optional field (incl. attachments) when None.
        let send = serde_json::to_string(&SessionSendParams::default()).unwrap();
        for omitted in [
            "workspaceIdentity",
            "requestedDelivery",
            "modelSelection",
            "attachments",
            "commandId",
        ] {
            assert!(
                !send.contains(omitted),
                "SessionSendParams should omit {omitted}: {send}"
            );
        }
        // When present, attachments serialize camelCase with skipped None metadata.
        let with_attachment = SessionSendParams {
            session_id: "s1".into(),
            workspace_path: "/w".into(),
            text: "hi".into(),
            attachments: Some(vec![Attachment::new("/tmp/a.png", "a.png")]),
            ..Default::default()
        };
        let json = serde_json::to_value(&with_attachment).unwrap();
        assert_eq!(json["attachments"][0]["path"], "/tmp/a.png");
        assert!(json["attachments"][0].get("mimeType").is_none());
        assert!(json["attachments"][0].get("sizeBytes").is_none());
    }

    #[test]
    fn real_v4_snapshot_with_object_activity_and_tolerant_rows_parses() {
        let mut snapshot: ConversationSnapshot = serde_json::from_value(serde_json::json!({
            "protocolVersion": 1,
            "sessionId": "s-live",
            "logEpoch": "epoch-live",
            "seq": 42,
            "revision": 7,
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
            "meta": {"title": "Live session", "titleSource": "generated"},
            "config": {
                "provider": "zai",
                "model": "glm-4.7",
                "thought": "high",
                "thoughtLevels": ["low", "high"],
                "followupMode": "queue",
                "mode": "build"
            },
            "pendingInteractions": [],
            "queue": {"items": []},
            "activitySummaryDismissed": {
                "at": 1700000000123_i64,
                "subagentIds": ["sa_1"],
                "workIds": ["w_1"],
                "workflowRunIds": ["wf_1"]
            },
            "activityAvatarDismissed": {
                "at": 1700000000456_i64,
                "subagentIds": [],
                "workIds": [],
                "workflowRunIds": []
            },
            "completedActivityCount": 3,
            "rows": {
                "window": [
                    {
                        "rowId": 1,
                        "turnId": "turn_1",
                        "createdAt": 1,
                        "createdAtSeq": 1,
                        "kind": "userInput",
                        "text": "hello",
                        "actions": [{"id": "copy"}]
                    },
                    {
                        "rowId": "not-an-int",
                        "turnId": "turn_1",
                        "createdAt": 2,
                        "createdAtSeq": 2,
                        "kind": "assistantText",
                        "text": "malformed row"
                    },
                    {
                        "rowId": 2,
                        "turnId": "turn_1",
                        "createdAt": 3,
                        "createdAtSeq": 3,
                        "kind": "toolCall",
                        "toolCallId": "call_1",
                        "toolName": "bash",
                        "status": "running",
                        "input": {"command": "ls"},
                        "output": {"output": "ok"},
                        "error": {"message": "warn"},
                        "actions": [{"id": "retry"}],
                        "marker": {"type": "compact", "tokensBefore": 10, "tokensAfter": 4},
                        "lane": "main",
                        "activeMs": 15
                    }
                ],
                "totalCount": 3,
                "firstRowId": 1
            }
        }))
        .expect("real object-shaped snapshot parses");

        assert_eq!(
            snapshot.activity_summary_dismissed.as_ref().unwrap()["subagentIds"][0],
            "sa_1"
        );
        assert_eq!(
            snapshot.activity_avatar_dismissed.as_ref().unwrap()["at"],
            1700000000456_i64
        );
        assert_eq!(snapshot.completed_activity_count, Some(3));
        assert_eq!(snapshot.rows.window.len(), 3);

        let first = &snapshot.rows.window[0];
        assert_eq!(first.kind, "userInput");
        assert_eq!(first.text.as_deref(), Some("hello"));
        assert!(first.actions.is_some());

        let broken = &snapshot.rows.window[1];
        assert!(broken.is_unreadable());
        let err = broken.parse_error().expect("parse error path");
        assert!(
            err.contains("snapshot.rows.window[1].rowId"),
            "unexpected path: {err}"
        );
        assert_eq!(
            broken.extra.get("sourceKind").and_then(Value::as_str),
            Some("assistantText")
        );

        let tool = &snapshot.rows.window[2];
        assert_eq!(tool.kind, "toolCall");
        assert!(tool.input.is_some());
        assert_eq!(tool.tool_output_text(), Some("ok"));
        assert_eq!(tool.tool_error_message(), Some("warn"));
        assert_eq!(tool.extra.get("marker").unwrap()["type"], "compact");
        assert_eq!(tool.extra.get("lane").and_then(Value::as_str), Some("main"));
        assert_eq!(tool.extra.get("activeMs").and_then(Value::as_i64), Some(15));

        // Patch path keeps object-shaped dismissal payloads intact.
        let patch: StatePatch = serde_json::from_value(serde_json::json!({
            "activitySummaryDismissed": {
                "at": 1700000000999_i64,
                "subagentIds": [],
                "workIds": ["w_2"],
                "workflowRunIds": []
            }
        }))
        .unwrap();
        snapshot.apply_patch(&patch);
        assert_eq!(
            snapshot.activity_summary_dismissed.as_ref().unwrap()["workIds"][0],
            "w_2"
        );
    }

    #[test]
    fn permission_effective_options_match_full_access_switch_contract() {
        let base = || {
            serde_json::json!([
                {"optionId": "allowOnce", "label": "Allow once", "kind": "allowOnce"},
                {"optionId": "deny", "label": "Deny", "kind": "deny"}
            ])
        };
        let choose: PermissionRequestPayload = serde_json::from_value(serde_json::json!({
            "kind": "permission",
            "options": base(),
            "modeSwitch": "choose",
            "fullAccessOption": { "response": { "decision": "deny" } }
        }))
        .unwrap();
        let options = choose.effective_options();
        assert_eq!(options.len(), 3);
        assert_eq!(options[2].option_id, PERMISSION_FULL_ACCESS_OPTION_ID);
        assert_eq!(options[2].label, "Full access");
        assert_eq!(options[2].kind, "custom");
        assert_eq!(options[2].response.as_ref().unwrap()["decision"], "deny");

        let only: PermissionRequestPayload = serde_json::from_value(serde_json::json!({
            "kind": "permission",
            "options": base(),
            "modeSwitch": "fullAccessOnly"
        }))
        .unwrap();
        let options = only.effective_options();
        assert_eq!(options.len(), 3);
        assert_eq!(options[2].option_id, PERMISSION_FULL_ACCESS_OPTION_ID);
        assert_eq!(options[2].response.as_ref().unwrap()["decision"], "deny");

        let present: PermissionRequestPayload = serde_json::from_value(serde_json::json!({
            "kind": "permission",
            "options": [
                {"optionId": "allowOnce", "label": "Allow once", "kind": "allowOnce"},
                {"optionId": "fullAccess", "label": "Custom switch", "kind": "custom"}
            ],
            "modeSwitch": "choose",
            "fullAccessOption": {"optionId": "fullAccess", "label": "Other", "kind": "custom"}
        }))
        .unwrap();
        let options = present.effective_options();
        assert_eq!(options.len(), 2);
        assert_eq!(options[1].label, "Custom switch");

        let none: PermissionRequestPayload = serde_json::from_value(serde_json::json!({
            "kind": "permission",
            "options": base()
        }))
        .unwrap();
        assert_eq!(none.effective_options().len(), 2);

        let interaction = PendingInteraction {
            interaction_id: "int-1".into(),
            kind: "permission".into(),
            payload: serde_json::json!({
                "kind": "permission",
                "options": base(),
                "modeSwitch": "fullAccessOnly"
            }),
            ..Default::default()
        };
        assert!(
            interaction
                .options()
                .iter()
                .any(|option| option.option_id == PERMISSION_FULL_ACCESS_OPTION_ID)
        );
        let mut permissions = crate::state::PermissionsState::default();
        permissions.replace(vec![interaction]);
        assert_eq!(permissions.selected_option_id.as_deref(), Some("allowOnce"));
        assert!(permissions.select_option(PERMISSION_FULL_ACCESS_OPTION_ID));
        assert_eq!(
            permissions.selected_option_id.as_deref(),
            Some(PERMISSION_FULL_ACCESS_OPTION_ID)
        );
    }
}
