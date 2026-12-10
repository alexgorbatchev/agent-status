//! The optional, typed terminal-focus extension to telemetry WebSockets.
use crate::types::HarnessType;
use serde::{Deserialize, Serialize};

pub const MAX_TARGETS: usize = 128;
pub const MAX_MESSAGE_BYTES: usize = 128 * 1024;
pub const TIMEOUT_MS: i64 = 3_500;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub session_id: String,
    pub harness: HarnessType,
    pub pid: i64,
}

impl Session {
    pub fn agent_id(&self, environment: &str) -> String {
        format!(
            "{environment}:{}:{}",
            self.harness.as_str(),
            self.session_id
        )
    }

    pub fn valid(&self) -> bool {
        self.pid > 0
            && self.pid <= i64::from(i32::MAX)
            && !self.session_id.is_empty()
            && self.session_id.len() <= 256
            && !matches!(self.harness, HarnessType::Unknown(_))
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Presence {
    pub session: Session,
    pub process_started_at: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub sequence: u64,
    pub run_id: String,
    pub session: Session,
    pub expires_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_started_at: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Result {
    pub sequence: u64,
    pub run_id: String,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    Focused {
        #[serde(rename = "paneId")]
        pane_id: String,
        #[serde(rename = "workspaceId")]
        workspace_id: String,
        #[serde(rename = "tabId")]
        tab_id: String,
    },
    NoTarget,
    Unavailable,
    Busy,
    TimedOut,
    Unknown,
}
