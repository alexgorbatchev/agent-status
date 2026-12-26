//! Environment-backed defaults resolved only after offline command handling.
use std::{path::PathBuf, time::Duration};

pub struct Paths {
    home: Option<PathBuf>,
}
impl Paths {
    pub fn new(home: Option<PathBuf>) -> Self {
        Self { home }
    }
    pub fn capture() -> Self {
        Self::new(dirs::home_dir())
    }
    pub fn database(&self, lookup: &impl Fn(&str) -> Option<String>) -> PathBuf {
        nonempty(lookup, "XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| self.home.clone().unwrap_or_default().join(".local/share"))
            .join("agent-status/agent-status.db")
    }
    pub fn notify_socket(&self, lookup: &impl Fn(&str) -> Option<String>) -> PathBuf {
        nonempty(lookup, "XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("agent-status/notify.sock")
    }
    pub fn herdr_socket(&self, lookup: &impl Fn(&str) -> Option<String>) -> PathBuf {
        agent_common::local_focus::LocalFocus::socket_path(self.home.clone(), lookup)
    }
}
pub fn nonempty(lookup: &impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    lookup(name).filter(|value| !value.is_empty())
}
/// Default age after which archival mode expires raw telemetry events while keeping sessions and totals.
pub const DEFAULT_ARCHIVAL_EVENT_RETENTION: Duration = Duration::from_secs(180 * 24 * 3600);

pub fn duration(value: &str) -> Result<Duration, String> {
    if matches!(value, "0" | "+0" | "-0") {
        return Ok(Duration::ZERO);
    }
    let nanos = value
        .parse::<go_duration::GoDuration>()
        .map_err(|_| "expected a duration such as 5s, 250ms, or 1h".to_string())?
        .nanoseconds();
    u64::try_from(nanos)
        .map(Duration::from_nanos)
        .map_err(|_| "duration must be nonnegative".into())
}

/// Parses a retention duration supporting `0` (unlimited), `<N>d` day counts, or Go durations.
pub fn retention_duration(value: &str) -> Result<Duration, String> {
    let trimmed = value.trim();
    if matches!(trimmed, "0" | "+0" | "-0" | "0d") {
        return Ok(Duration::ZERO);
    }
    if let Some(days) = trimmed.strip_suffix('d') {
        let count: u64 = days
            .parse()
            .map_err(|_| "expected a nonnegative duration such as 180d, 720h, or 0".to_string())?;
        let secs = count
            .checked_mul(86_400)
            .ok_or_else(|| "duration overflows supported range".to_string())?;
        return Ok(Duration::from_secs(secs));
    }
    duration(trimmed)
        .map_err(|_| "expected a nonnegative duration such as 180d, 720h, or 0".to_string())
}
