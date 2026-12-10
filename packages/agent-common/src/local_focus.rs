//! Verifies live local sessions before selecting a terminal pane.
use crate::{
    focus::{MAX_TARGETS, Outcome, Presence, Session},
    herdr::{Client, Error},
    types::HarnessType,
};
use agent_watcher::{Config, Harness, Snapshotter, scanner::SnapshotProvider};
use std::{path::PathBuf, sync::Arc};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

struct Observed {
    presence: Presence,
    cwd: PathBuf,
}

pub struct LocalFocus {
    snapshotter: Arc<Snapshotter>,
    processes: Arc<dyn SnapshotProvider>,
    scanning: Arc<Semaphore>,
    herdr: Arc<Client>,
}

impl LocalFocus {
    pub fn new(config: Config, herdr: Arc<Client>) -> Self {
        Self {
            processes: config.process_snapshot_provider.clone(),
            snapshotter: Arc::new(Snapshotter::new(config)),
            scanning: Arc::new(Semaphore::new(1)),
            herdr,
        }
    }

    pub fn socket_path(home: Option<PathBuf>, lookup: impl Fn(&str) -> Option<String>) -> PathBuf {
        let nonempty = |name| lookup(name).filter(|value| !value.is_empty());
        if let Some(path) = nonempty("HERDR_SOCKET_PATH") {
            return path.into();
        }
        nonempty("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.unwrap_or_default().join(".config"))
            .join("herdr/herdr.sock")
    }

    pub async fn presence(&self, cancel: &CancellationToken) -> Vec<Presence> {
        let Some(sessions) = self.scan(cancel).await else {
            return Vec::new();
        };
        sessions
            .into_iter()
            .take(MAX_TARGETS)
            .map(|seen| seen.presence)
            .collect()
    }

    /// The remote path requires a unique PID pane. The legacy local path may also
    /// match the observed local session's cwd and harness.
    pub async fn focus(
        &self,
        cancel: &CancellationToken,
        session: &Session,
        expected_start: Option<i64>,
        allow_local_fallback: bool,
        deadline: tokio::time::Instant,
    ) -> Outcome {
        if !session.valid() {
            return Outcome::NoTarget;
        }
        let Some(sessions) = self.scan(cancel).await else {
            return Outcome::Busy;
        };
        let mut matches = sessions
            .into_iter()
            .filter(|seen| seen.presence.session == *session);
        let Some(seen) = matches.next() else {
            return Outcome::NoTarget;
        };
        if matches.next().is_some()
            || expected_start.is_some_and(|start| start != seen.presence.process_started_at)
        {
            return Outcome::NoTarget;
        }
        if self.herdr.ping(cancel).await.is_err() {
            return Outcome::Unavailable;
        }
        let pane = if allow_local_fallback {
            self.herdr
                .find_pane(
                    cancel,
                    session.pid,
                    seen.cwd.to_str().unwrap_or_default(),
                    session.harness.as_str(),
                )
                .await
        } else {
            self.herdr.find_unique_pid_pane(cancel, session.pid).await
        };
        let pane = match pane {
            Ok(pane) => pane,
            Err(Error::PaneNotFound) => return Outcome::NoTarget,
            Err(_) => return Outcome::Unavailable,
        };
        if !self.process_still_matches(cancel, &seen.presence).await {
            return Outcome::NoTarget;
        }
        if tokio::time::Instant::now() >= deadline {
            return Outcome::TimedOut;
        }
        match self.herdr.focus_pane(cancel, &pane.pane_id).await {
            Ok(()) => Outcome::Focused {
                pane_id: pane.pane_id,
                workspace_id: pane.workspace_id,
                tab_id: pane.tab_id,
            },
            Err(_) => Outcome::Unknown,
        }
    }

    async fn scan(&self, cancel: &CancellationToken) -> Option<Vec<Observed>> {
        let permit = self.scanning.clone().try_acquire_owned().ok()?;
        let snapshotter = self.snapshotter.clone();
        let processes = self.processes.clone();
        let cancel = cancel.child_token();
        let _guard = cancel.clone().drop_guard();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let sessions = snapshotter.snapshot(&cancel).sessions;
            let running = processes.snapshot(&cancel).ok()?;
            Some(
                sessions
                    .into_iter()
                    .filter_map(|seen| {
                        let process = running.process(seen.pid)?;
                        let session = Session {
                            session_id: seen.session_id,
                            harness: harness_type(seen.harness),
                            pid: i64::from(seen.pid),
                        };
                        (process.alive
                            && process.create_time > 0
                            && !seen.subagent
                            && session.valid())
                        .then_some(Observed {
                            presence: Presence {
                                session,
                                process_started_at: process.create_time,
                            },
                            cwd: seen.cwd,
                        })
                    })
                    .collect(),
            )
        })
        .await
        .ok()
        .flatten()
    }

    async fn process_still_matches(&self, cancel: &CancellationToken, seen: &Presence) -> bool {
        let Ok(permit) = self.scanning.clone().try_acquire_owned() else {
            return false;
        };
        let processes = self.processes.clone();
        let seen = seen.clone();
        let cancel = cancel.child_token();
        let _guard = cancel.clone().drop_guard();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            processes.snapshot(&cancel).is_ok_and(|processes| {
                processes
                    .process(seen.session.pid as i32)
                    .is_some_and(|process| {
                        process.alive && process.create_time == seen.process_started_at
                    })
            })
        })
        .await
        .unwrap_or(false)
    }
}

pub fn harness_type(harness: Harness) -> HarnessType {
    match harness {
        Harness::ClaudeCode => HarnessType::ClaudeCode,
        Harness::Pi => HarnessType::Pi,
        Harness::Codex => HarnessType::Codex,
        Harness::Opencode => HarnessType::Opencode,
        Harness::Agy => HarnessType::Agy,
    }
}
