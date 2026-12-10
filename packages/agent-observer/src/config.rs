pub use agent_common::machine::read_machine_id;
use agent_common::machine::{environment_id, platform_machine_id};
use agent_common::types::EnvironmentInfo;
use serde::Deserialize;
use std::path::{Path, PathBuf};

fn account(user: Option<uzers::User>, env: &dyn Fn(&str) -> Option<String>) -> (String, String) {
    if let Some(user) = user {
        return (
            user.uid().to_string(),
            user.name().to_string_lossy().into_owned(),
        );
    }
    let uid = env("UID")
        .filter(|uid| !uid.is_empty())
        .unwrap_or_else(|| "0".into());
    (uid, env("USER").unwrap_or_default())
}

/// Agent-status paths, resolved independently of the reusable watcher defaults.
#[derive(Clone, Debug)]
pub struct Paths {
    config_home: Option<PathBuf>,
    cache_home: Option<PathBuf>,
    home: Option<PathBuf>,
}

impl Paths {
    pub fn new(
        config_home: Option<PathBuf>,
        cache_home: Option<PathBuf>,
        home: Option<PathBuf>,
    ) -> Self {
        Self {
            config_home,
            cache_home,
            home,
        }
    }

    pub fn capture() -> Self {
        let variable = |name| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        Self::new(
            variable("XDG_CONFIG_HOME"),
            variable("XDG_CACHE_HOME"),
            dirs::home_dir(),
        )
    }

    pub fn telemetry_config(&self) -> Option<PathBuf> {
        self.config_home
            .clone()
            .or_else(|| self.home.as_ref().map(|h| h.join(".config")))
            .map(|p| p.join("ai-registry/telemetry.json"))
    }

    pub fn observer_cache(&self, name: impl AsRef<Path>) -> PathBuf {
        self.cache_home
            .clone()
            .or_else(|| self.home.as_ref().map(|h| h.join(".cache")))
            .unwrap_or_else(std::env::temp_dir)
            .join("agent-status")
            .join(name)
    }
}

/// Identity inputs are explicit so callers can resolve metadata without changing process globals.
#[derive(Clone, Debug)]
pub struct Identity {
    pub machine_id: String,
    pub hostname: String,
    pub uid: String,
    pub username: String,
}

impl Identity {
    pub fn capture() -> Self {
        let (uid, username) = account(uzers::get_user_by_uid(uzers::get_current_uid()), &|key| {
            std::env::var(key).ok()
        });
        Self {
            machine_id: platform_machine_id(),
            hostname: hostname::get()
                .map(|h| h.to_string_lossy().into_owned())
                .unwrap_or_default(),
            uid,
            username,
        }
    }

    pub fn environment_id(&self) -> String {
        let machine = if !self.machine_id.is_empty() {
            &self.machine_id
        } else if !self.hostname.is_empty() {
            &self.hostname
        } else {
            "fallback-machine"
        };
        environment_id(machine, &self.uid)
    }

    pub fn environment(&self, label: impl Into<String>, now_ms: i64) -> EnvironmentInfo {
        EnvironmentInfo {
            id: self.environment_id(),
            label: label.into(),
            hostname: if self.hostname.is_empty() {
                "unknown".into()
            } else {
                self.hostname.clone()
            },
            platform: if cfg!(target_os = "macos") {
                "darwin"
            } else {
                "linux"
            }
            .into(),
            user: if self.username.is_empty() {
                "unknown".into()
            } else {
                self.username.clone()
            },
            is_stale: false,
            last_heartbeat_at: now_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::account;

    #[test]
    fn unmapped_account_keeps_the_environment_fallback_used_for_observer_identity() {
        let env = |key: &str| match key {
            "UID" => Some("10741".into()),
            "USER" => Some("observer".into()),
            _ => None,
        };
        assert_eq!(account(None, &env), ("10741".into(), "observer".into()));
        assert_eq!(account(None, &|_| None), ("0".into(), String::new()));
        assert_eq!(
            account(None, &|_| Some(String::new())),
            ("0".into(), String::new())
        );
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct TelemetryConfig {
    environment: String,
    env: String,
    label: String,
}

pub fn resolve_label(flag: &str, ai_env: &str, config: Option<&Path>, hostname: &str) -> String {
    for value in [flag.trim(), ai_env.trim()] {
        if !value.is_empty() {
            return value.to_owned();
        }
    }
    if let Some(config) = config
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| serde_json::from_slice::<TelemetryConfig>(&bytes).ok())
    {
        for value in [config.environment, config.env, config.label] {
            if !value.is_empty() {
                return value;
            }
        }
    }
    if hostname.is_empty() {
        "unknown-host".into()
    } else {
        hostname.into()
    }
}
