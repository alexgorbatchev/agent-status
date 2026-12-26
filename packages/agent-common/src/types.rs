pub use agent_parser::{
    DiffHunk, DiffLine, EventData, FileModification, Image, NativeSession, TokenUsage,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::SerializeMap};

macro_rules! string_enum {
    ($name:ident { $($variant:ident = $value:literal),+ $(,)? }) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum $name { $($variant,)+ Unknown(String) }
        impl $name {
            pub fn as_str(&self) -> &str { match self { $(Self::$variant => $value,)+ Self::Unknown(s) => s } }
        }
        impl Default for $name { fn default() -> Self { Self::Unknown(String::new()) } }
        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok,S::Error> { s.serialize_str(self.as_str()) }
        }
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self,D::Error> {
                let s = String::deserialize(d)?;
                Ok(match s.as_str() { $($value => Self::$variant,)+ _ => Self::Unknown(s) })
            }
        }
    };
}
string_enum!(LifecycleState { Running = "RUNNING", Exited = "EXITED" });
string_enum!(ActivityState { Busy = "BUSY", WaitingQuestion = "WAITING_QUESTION", Error = "ERROR", RateLimited = "RATE_LIMITED", Idle = "IDLE" });
string_enum!(HarnessType { ClaudeCode = "claude-code", Pi = "pi", Codex = "codex", Opencode = "opencode", Agy = "agy", Copilot = "copilot", Cursor = "cursor", Dsh = "dsh", Gemini = "gemini", Grok = "grok", Grokbot = "grokbot", Muse = "muse", T3Code = "t3-code" });
string_enum!(AgentPhase { Planning = "planning", Editing = "editing", Testing = "testing", Debugging = "debugging", Investigating = "investigating" });
string_enum!(SubagentStatus { Running = "running", Completed = "completed", Settling = "settling" });

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EnvironmentInfo {
    pub id: String,
    pub label: String,
    pub hostname: String,
    pub platform: String,
    pub user: String,
    pub is_stale: bool,
    pub last_heartbeat_at: i64,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkspaceInfo {
    pub is_worktree: bool,
    pub branch: String,
    pub is_detached: bool,
    pub rel_path: Option<String>,
    pub cwd: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectInfo {
    pub id: String,
    pub name: String,
    pub canonical_root: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CostInfo {
    pub currency: String,
    pub total: f64,
    pub is_estimated: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RunInfo {
    pub id: String,
    pub pid: i64,
    pub harness_version: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SubagentSummary {
    pub id: String,
    pub activity: ActivityState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_tool: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(skip_serializing_if = "empty_subagent_status")]
    pub status: SubagentStatus,
    #[serde(skip_serializing_if = "is_zero")]
    pub started_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<i64>,
}
fn empty_subagent_status(value: &SubagentStatus) -> bool {
    value.as_str().is_empty()
}
fn is_zero(value: &i64) -> bool {
    *value == 0
}
fn null_vec<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

macro_rules! activity {
    ($($(#[$attribute:meta])* $field:ident: $ty:ty),* $(,)?) => {
        #[derive(Clone, Debug, Default, PartialEq, Serialize)]
        #[serde(rename_all = "camelCase")]
        pub struct AgentActivity {
            $($(#[$attribute])* pub $field: $ty,)*
            #[serde(skip_serializing_if = "Option::is_none")] pub has_unseen_completion: Option<bool>,
            #[serde(skip_serializing_if = "Option::is_none")] pub completed_at: Option<i64>,
        }
        #[derive(Default, Deserialize)]
        #[serde(default, rename_all = "camelCase")]
        struct ActivityWire {
            $($(#[$attribute])* $field: $ty,)*
            has_unseen_completion: Option<bool>, completed_at: Option<i64>,
            #[serde(rename = "has_unseen_completion")] snake_unseen: Option<bool>,
            #[serde(rename = "completed_at")] snake_completed: Option<i64>,
        }
        impl<'de> Deserialize<'de> for AgentActivity {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self,D::Error> {
                let wire = ActivityWire::deserialize(d)?;
                Ok(Self { $($field: wire.$field,)*
                    has_unseen_completion: wire.has_unseen_completion.or(wire.snake_unseen),
                    completed_at: wire.completed_at.or(wire.snake_completed),
                })
            }
        }
    }
}
activity! {
    lifecycle: LifecycleState, activity: ActivityState, title: String, action: String,
    #[serde(skip_serializing_if = "Option::is_none")] summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] summary_updated_at: Option<i64>,
    action_stale: bool, phase: Option<AgentPhase>, active_tool: Option<String>, active_target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] active_tool_started_at: Option<i64>,
    question: Option<String>, last_thinking_excerpt: Option<String>, last_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] rate_limit_reset_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")] retry_after_seconds: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")] model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] context_window: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")] context_fullness: Option<f64>,
    usage: TokenUsage, cost: Option<CostInfo>, subagent_count: i64,
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "null_vec")] active_subagents: Vec<SubagentSummary>,
    current_run: Option<RunInfo>, first_started_at: i64, updated_at: i64,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentState {
    pub id: String,
    pub session_id: String,
    pub harness: HarnessType,
    pub environment: EnvironmentInfo,
    pub project: ProjectInfo,
    pub workspace: WorkspaceInfo,
    pub activity: AgentActivity,
    pub is_hidden: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden_at: Option<i64>,
    /// Every environment that supplied this session. `environment` is the one running it last.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub source_environments: Vec<String>,
    /// Native sessions that also record work in this T3 Code thread. While one is stored, its own
    /// totals count that work and this agent's do not.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub linked_sessions: Vec<NativeSession>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StatusResponse {
    pub status: String,
    pub environments: Vec<EnvironmentInfo>,
    pub active_agent_count: i64,
    pub requires_attention_count: i64,
    pub total_fleet_spend: f64,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectGroup {
    pub project: ProjectInfo,
    pub agents: Vec<AgentState>,
    pub total_cost: f64,
    pub active_agent_count: i64,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TelemetryFrame {
    pub version: String,
    pub seq: i64,
    pub env_id: String,
    pub environment: EnvironmentInfo,
    pub agent_id: String,
    pub session_id: String,
    pub subagent_id: Option<String>,
    pub pid: i64,
    pub harness: HarnessType,
    pub harness_version: String,
    pub project: ProjectInfo,
    pub workspace: WorkspaceInfo,
    pub timestamp: i64,
    pub event_type: String,
    pub data: EventData,
    /// Absent for lifecycle events and frames from observers that predate source identities.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<EventSource>,
    /// Read from a stored session rather than observed. It adds history and totals, and never
    /// changes live state. A historical `run_started` only describes the session.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_historical: bool,
}
impl TelemetryFrame {
    /// The subagent inside this session that the event belongs to. A child session names itself in
    /// every event, which makes it the session, not a subagent of it.
    pub fn inner_subagent(&self) -> Option<&str> {
        self.subagent_id
            .as_deref()
            .filter(|id| !id.is_empty() && *id != self.session_id)
    }
}
impl From<agent_parser::Harness> for HarnessType {
    fn from(harness: agent_parser::Harness) -> Self {
        serde_json::from_value(serde_json::Value::from(harness.as_str()))
            .expect("harness types deserialize from any string")
    }
}
/// Whether a session ID can only name one session anywhere, so copies on two machines are the
/// same session. True for IDs holding a UUID and for OpenCode IDs. Shorter IDs may repeat.
pub fn is_global_session_id(harness: &HarnessType, id: &str) -> bool {
    if *harness == HarnessType::Opencode
        && id
            .strip_prefix("ses_")
            .is_some_and(|rest| rest.len() >= 20 && rest.chars().all(|c| c.is_ascii_alphanumeric()))
    {
        return true;
    }
    let mut digits = 0;
    id.chars().any(|c| {
        if c.is_ascii_hexdigit() {
            digits += 1;
        } else if c != '-' {
            digits = 0;
        }
        digits == 32
    })
}
/// Identifies the native record behind an event within its harness session and subagent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EventSource {
    pub id: String,
    /// Changes when the harness edits the record in place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    /// When the harness last changed the record. Orders revisions from different copies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ObserverMessage {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub env_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<EnvironmentInfo>,
    #[serde(skip_serializing_if = "is_zero")]
    pub since: i64,
    #[serde(skip_serializing_if = "is_zero")]
    pub dropped: i64,
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "null_vec")]
    pub frames: Vec<TelemetryFrame>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub herdr_focus_v1: bool,
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "null_vec")]
    pub focus_presence: Vec<crate::focus::Presence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus_result: Option<crate::focus::Result>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct IngesterMessage {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub up_to: i64,
    /// With an error: the last sequence of the frames that were refused and must not be resent.
    #[serde(skip_serializing_if = "is_zero")]
    pub rejected: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub code: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub herdr_focus_v1: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus_request: Option<crate::focus::Request>,
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ServerEvent {
    #[serde(rename = "type")]
    pub kind: String,
    pub at: i64,
    pub agent: Option<AgentState>,
    #[serde(deserialize_with = "null_vec")]
    pub agents: Vec<AgentState>,
    pub agent_id: String,
    pub environment: Option<EnvironmentInfo>,
    #[serde(deserialize_with = "null_vec")]
    pub environments: Vec<EnvironmentInfo>,
    pub event: Option<TelemetryFrame>,
}
impl Serialize for ServerEvent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("type", &self.kind)?;
        map.serialize_entry("at", &self.at)?;
        if let Some(value) = &self.agent {
            map.serialize_entry("agent", value)?;
        }
        if self.kind == "snapshot" || !self.agents.is_empty() {
            map.serialize_entry("agents", &self.agents)?;
        }
        if !self.agent_id.is_empty() {
            map.serialize_entry("agentId", &self.agent_id)?;
        }
        if let Some(value) = &self.environment {
            map.serialize_entry("environment", value)?;
        }
        if self.kind == "snapshot" || !self.environments.is_empty() {
            map.serialize_entry("environments", &self.environments)?;
        }
        if let Some(value) = &self.event {
            map.serialize_entry("event", value)?;
        }
        map.end()
    }
}
/// How long an ingester keeps history. It covers the whole database.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Retention {
    /// Expire telemetry and inactive agents.
    #[default]
    Observation,
    /// Keep everything.
    Archival,
}
impl Retention {
    /// The WebSocket upgrade response header that tells observers the active mode.
    pub const HEADER: &'static str = "agent-status-retention";
    /// Names the database, so an observer knows whether its earlier import went there.
    pub const DATABASE_HEADER: &'static str = "agent-status-database";
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observation => "observation",
            Self::Archival => "archival",
        }
    }
}
impl std::str::FromStr for Retention {
    type Err = String;
    fn from_str(value: &str) -> Result<Self, String> {
        match value {
            "observation" => Ok(Self::Observation),
            "archival" => Ok(Self::Archival),
            _ => Err(format!(
                "retention mode must be observation or archival, not {value:?}"
            )),
        }
    }
}
/// Per-machine observer ingest credential metadata. The secret itself is never part of this record.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct IngestToken {
    pub id: String,
    pub label: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub revoked_at: Option<i64>,
}
