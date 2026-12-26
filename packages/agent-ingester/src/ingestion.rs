//! A single SQLite owner: acknowledged telemetry, classifier state, and usage share a commit boundary.
use crate::{
    classifier::{self, Classifier, Config, Outcome, SummaryJob},
    summarizer::SummaryResult,
};
use agent_common::{
    focus::{self, Presence, Session},
    types::*,
};
use agent_status_store::{
    read::{self, LinkedWork, StoredSource},
    write::{self, Contribution},
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::Path,
    time::Duration,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Store(#[from] agent_status_store::Error),
    #[error("SQLite transaction failed")]
    Sql(#[from] rusqlite::Error),
    #[error("unsupported telemetry version")]
    Version,
    #[error("telemetry environment does not match this observer connection")]
    Environment,
    #[error("telemetry agent identity is empty or belongs to another environment")]
    Identity,
    #[error("importing stored sessions needs an ingester in archival mode")]
    Retention,
    #[error("the machine that ran this session must import it first")]
    Unsourced,
    #[error("telemetry sequence must be positive")]
    Sequence,
    #[error("state change contains no supported fields")]
    EmptyState,
}
impl Error {
    /// Whether storing the same frames again could succeed. Data that is refused stays refused.
    pub(crate) fn is_retryable(&self) -> bool {
        use rusqlite::ErrorCode::{ConstraintViolation, TooBig, TypeMismatch};
        let (Self::Store(agent_status_store::Error::Sql(error)) | Self::Sql(error)) = self else {
            return matches!(self, Self::Store(agent_status_store::Error::Io(_)));
        };
        error
            .sqlite_error_code()
            .is_some_and(|code| !matches!(code, ConstraintViolation | TooBig | TypeMismatch))
    }
}
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StateChange {
    pub is_hidden: Option<bool>,
    pub dismiss_completion: Option<bool>,
}
#[derive(Debug, Default)]
pub struct Batch {
    pub up_to: i64,
    pub updates: Vec<AgentState>,
    pub events: Vec<TelemetryFrame>,
    pub summaries: Vec<SummaryJob>,
}
#[derive(Clone)]
pub(crate) struct FocusTarget {
    pub agent_id: String,
    pub environment: String,
    pub run_id: String,
    pub session: Session,
}

impl FocusTarget {
    pub fn from_agent(agent: &AgentState) -> Option<Self> {
        let run = agent.activity.current_run.as_ref()?;
        let session = Session {
            session_id: agent.session_id.clone(),
            harness: agent.harness.clone(),
            pid: run.pid,
        };
        if agent.activity.lifecycle != LifecycleState::Running
            || run.ended_at.is_some()
            || !session.valid()
        {
            return None;
        }
        Some(Self {
            agent_id: agent.id.clone(),
            environment: agent.environment.id.clone(),
            run_id: run.id.clone(),
            session,
        })
    }
}

pub(crate) struct FocusGrant {
    pub target: FocusTarget,
    pub process_started_at: Option<i64>,
}

/// What the environment that sent a frame is to the session it belongs to.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    /// It runs the session, or the session is new.
    Owner,
    /// It continues a copy of the session, so live state moves to it.
    Successor,
    /// It holds a copy with an event the shared history lacks.
    Archive,
    /// Its process lifecycle says nothing about the session's current run.
    Ignored,
}
impl Role {
    fn of_copy(agent: &AgentState, frame: &TelemetryFrame, is_edit: bool, is_closed: bool) -> Self {
        let is_running =
            agent.activity.lifecycle == LifecycleState::Running && !agent.environment.is_stale;
        match frame.event_type.as_str() {
            "run_exited" => Self::Ignored,
            "run_started" if frame.inner_subagent().is_some() => Self::Ignored,
            "run_started" if is_running => Self::Ignored,
            "run_started" => Self::Successor,
            // Another copy of a record we have is not new activity, and neither is a record that
            // arrives after its process ended.
            _ if !is_closed && !is_edit && frame.timestamp >= agent.activity.updated_at => {
                Self::Successor
            }
            _ => Self::Archive,
        }
    }
}
/// Drops what described the previous environment's processes. A turn end finishes a turn whose
/// start this session already recorded.
fn hand_over(activity: &mut AgentActivity, frame: &TelemetryFrame) {
    // `run_started` opens its own run.
    activity.current_run =
        (frame.event_type != "run_started").then(|| classifier::run(frame, frame.timestamp));
    activity.lifecycle = LifecycleState::Running;
    let ends_turn = frame.event_type == "turn_end" && frame.inner_subagent().is_none();
    activity.activity = if ends_turn {
        ActivityState::Busy
    } else {
        ActivityState::Idle
    };
    activity.active_subagents.clear();
    activity.action.clear();
    activity.phase = None;
    activity.last_error = None;
    activity.active_tool = None;
    activity.active_target = None;
    activity.active_tool_started_at = None;
    activity.question = None;
    activity.rate_limit_reset_at = None;
    activity.retry_after_seconds = None;
}
/// The previous environment's process, which may still have the session open. Whether that
/// machine is still reporting is checked when this is used.
fn open_frame(agent: &AgentState, successor: &TelemetryFrame) -> Option<TelemetryFrame> {
    let run = agent.activity.current_run.as_ref()?;
    (agent.activity.lifecycle == LifecycleState::Running).then(|| TelemetryFrame {
        version: successor.version.clone(),
        env_id: agent.environment.id.clone(),
        environment: agent.environment.clone(),
        agent_id: agent.id.clone(),
        session_id: agent.session_id.clone(),
        subagent_id: successor
            .subagent_id
            .clone()
            .filter(|id| *id == successor.session_id),
        pid: run.pid,
        harness: agent.harness.clone(),
        harness_version: run.harness_version.clone(),
        project: agent.project.clone(),
        workspace: agent.workspace.clone(),
        timestamp: run.started_at,
        event_type: "run_started".into(),
        ..Default::default()
    })
}
fn is_global_native_session(session: &NativeSession) -> bool {
    let harness = HarnessType::from(session.harness);
    is_global_session_id(&harness, &session.session_id)
}
fn find_agent(db: &Connection, id: &str, now: i64) -> Result<Option<AgentState>> {
    match read::agent(db, id, now) {
        Ok(agent) => Ok(Some(agent)),
        Err(agent_status_store::Error::NotFound) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn total_cost(activity: &AgentActivity) -> f64 {
    activity.cost.as_ref().map_or(0.0, |cost| cost.total)
}
fn difference(a: &TokenUsage, b: &TokenUsage) -> TokenUsage {
    TokenUsage {
        input: a.input.saturating_sub(b.input),
        output: a.output.saturating_sub(b.output),
        cache_read: a.cache_read.saturating_sub(b.cache_read),
        cache_write: a.cache_write.saturating_sub(b.cache_write),
        reasoning: a.reasoning.saturating_sub(b.reasoning),
        total: a.total.saturating_sub(b.total),
    }
}
/// Measured from the totals, so a later price change cannot make it differ from what was added.
fn contribution(
    frame: &TelemetryFrame,
    before: &(TokenUsage, f64),
    after: &AgentActivity,
) -> Contribution {
    Contribution {
        usage: frame
            .data
            .usage
            .as_ref()
            .map(|_| difference(&after.usage, &before.0)),
        cost: total_cost(after) - before.1,
    }
}
/// Adds one event's contribution to the work recorded for its native session.
fn add_linked(total: &mut Contribution, added: &Contribution) {
    if let Some(added) = &added.usage {
        // `a - (0 - b)` adds with the same saturation as the rest of the accounting.
        total.usage = Some(difference(
            &total.usage.take().unwrap_or_default(),
            &difference(&TokenUsage::default(), added),
        ));
    }
    total.cost += added.cost;
}
/// Reverses what an earlier revision of an event recorded, where that revision recorded it.
/// The edit may link the event to another session, or to none.
fn reverse(
    tx: &rusqlite::Transaction<'_>,
    agent: &mut AgentState,
    stored: &StoredSource,
) -> Result<()> {
    let linked = match &stored.native_session {
        Some(session) => read::linked_session(tx, &agent.id, session)?.map(|work| (session, work)),
        None => None,
    };
    if let Some((session, mut work)) = linked {
        if let (Some(total), Some(removed)) =
            (&mut work.contribution.usage, &stored.contribution.usage)
        {
            *total = difference(total, removed);
        }
        work.contribution.cost -= stored.contribution.cost;
        write::save_linked_session(tx, &agent.id, session, &work)?;
        if !work.is_counted {
            return Ok(());
        }
    }
    withdraw(&mut agent.activity, &stored.contribution);
    Ok(())
}
/// Removes what an earlier revision added, so the new revision is counted once.
fn withdraw(activity: &mut AgentActivity, previous: &Contribution) {
    if let Some(usage) = &previous.usage {
        activity.usage = difference(&activity.usage, usage);
    }
    if let Some(cost) = &mut activity.cost {
        cost.total = (cost.total - previous.cost).max(0.0);
    }
}

pub struct Ingestion {
    db: Connection,
    classifier: Classifier,
    retention: Retention,
    archival_event_retention: Duration,
}
impl Ingestion {
    pub fn open(path: impl AsRef<Path>, config: Config) -> Result<Self> {
        Ok(Self::from_connection(
            agent_status_store::open_writer(path)?,
            config,
        ))
    }
    pub fn from_connection(db: Connection, config: Config) -> Self {
        Self {
            db,
            classifier: Classifier::new(config),
            retention: Retention::default(),
            archival_event_retention: crate::config::DEFAULT_ARCHIVAL_EVENT_RETENTION,
        }
    }
    /// Sets how long archival mode keeps raw telemetry events (`Duration::ZERO` disables expiry).
    pub fn set_archival_event_retention(&mut self, retention: Duration) {
        self.archival_event_retention = retention;
    }
    pub fn archival_event_retention(&self) -> Duration {
        self.archival_event_retention
    }
    fn archival_event_cutoff(&self, now: i64) -> Option<i64> {
        if self.retention != Retention::Archival || self.archival_event_retention.is_zero() {
            return None;
        }
        let window_ms =
            i64::try_from(self.archival_event_retention.as_millis()).unwrap_or(i64::MAX);
        Some(now.saturating_sub(window_ms))
    }
    /// Applies and saves a requested mode, or continues the one saved in the database.
    pub fn configure_retention(&mut self, requested: Option<Retention>) -> Result<Retention> {
        self.retention = match requested {
            Some(mode) => {
                let tx = self.db.transaction()?;
                write::save_retention(&tx, mode)?;
                tx.commit()?;
                mode
            }
            None => read::retention(&self.db)?.unwrap_or_default(),
        };
        Ok(self.retention)
    }
    pub fn connection(&self) -> &Connection {
        &self.db
    }
    pub fn classifier(&self) -> &Classifier {
        &self.classifier
    }
    pub fn classifier_mut(&mut self) -> &mut Classifier {
        &mut self.classifier
    }

    pub fn hello(
        &mut self,
        mut environment: EnvironmentInfo,
        since: i64,
        now: i64,
    ) -> Result<EnvironmentInfo> {
        if environment.id.is_empty() {
            return Err(Error::Environment);
        }
        environment.last_heartbeat_at = now;
        environment.is_stale = false;
        let tx = self.db.transaction()?;
        write::upsert_environment(&tx, &environment)?;
        if since == 0 {
            write::save_cursor(&tx, &environment.id, 0)?;
        }
        tx.commit()?;
        Ok(environment)
    }
    pub fn heartbeat(&mut self, environment: &str, now: i64, dropped: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        write::heartbeat(&tx, environment, now)?;
        if dropped > 0 {
            write::dropped_frames(&tx, environment, dropped)?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn accept_hello(
        &mut self,
        environment: Option<EnvironmentInfo>,
        id: &str,
        since: i64,
        dropped: i64,
        now: i64,
    ) -> Result<Option<EnvironmentInfo>> {
        if id.is_empty()
            || environment
                .as_ref()
                .is_some_and(|env| !env.id.is_empty() && env.id != id)
        {
            return Err(Error::Environment);
        }
        let mut environment = environment;
        let tx = self.db.transaction()?;
        if let Some(environment) = environment.as_mut() {
            environment.id = id.into();
            environment.last_heartbeat_at = now;
            environment.is_stale = false;
            write::upsert_environment(&tx, environment)?;
            if dropped > 0 {
                write::dropped_frames(&tx, id, dropped)?;
            }
        }
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM environments WHERE id=?)",
            [id],
            |row| row.get(0),
        )?;
        if since == 0 && exists {
            write::save_cursor(&tx, id, 0)?;
        }
        tx.commit()?;
        Ok(environment)
    }
    pub fn process_frames(
        &mut self,
        environment: &str,
        frames: &[TelemetryFrame],
        clock: i64,
    ) -> Result<Batch> {
        self.process_frames_from(environment, frames, clock, None)
            .map(|(batch, _)| batch)
    }

    pub(crate) fn process_frames_from(
        &mut self,
        environment: &str,
        frames: &[TelemetryFrame],
        clock: i64,
        focus_token: Option<&str>,
    ) -> Result<(Batch, Vec<FocusGrant>)> {
        if environment.is_empty() {
            return Err(Error::Environment);
        }
        for frame in frames {
            if frame.version != "1.0" {
                return Err(Error::Version);
            }
            if frame.env_id != environment
                || (!frame.environment.id.is_empty() && frame.environment.id != environment)
            {
                return Err(Error::Environment);
            }
            if frame.agent_id.is_empty() {
                return Err(Error::Identity);
            }
            if frame.seq <= 0 {
                return Err(Error::Sequence);
            }
            if frame.is_historical && self.retention == Retention::Observation {
                return Err(Error::Retention);
            }
        }
        let archival_cutoff = self.archival_event_cutoff(clock);
        let mut checkpoints = BTreeMap::new();
        let result = (|| {
            let tx = self.db.transaction()?;
            let mut batch = Batch {
                up_to: read::last_sequence(&tx, environment)?,
                ..Default::default()
            };
            let mut grants = BTreeMap::new();
            // Agents whose totals changed without an event of their own to publish.
            let mut corrected = BTreeSet::new();
            // The flag marks a process another environment opened earlier and still has open.
            let mut queue: VecDeque<_> =
                frames.iter().map(|frame| (frame.clone(), false)).collect();
            while let Some((mut frame, is_reopened)) = queue.pop_front() {
                let owner = frame.env_id.clone();
                let environment = if is_reopened { &owner } else { environment };
                if !is_reopened {
                    if frame.seq <= batch.up_to {
                        continue;
                    }
                    if frame.timestamp == 0 {
                        frame.timestamp = clock;
                    }
                    // Strip inline image bytes and cap oversized text fields before classifying or persisting.
                    agent_common::payload::sanitize_event_data(&mut frame.data);
                    frame.environment.id = environment.into();
                    // The ingestion connection's heartbeat is authoritative, not a transcript's event time.
                    frame.environment.last_heartbeat_at = clock;
                    frame.environment.is_stale = false;
                }
                let own_id = Session {
                    session_id: frame.session_id.clone(),
                    harness: frame.harness.clone(),
                    pid: frame.pid,
                }
                .agent_id(environment);
                let is_canonical = frame.agent_id == own_id;
                let mut existing = find_agent(&tx, &frame.agent_id, clock)?;
                if existing.is_none()
                    && let Some(shared) = read::shared_session(&tx, &frame)?
                {
                    existing = find_agent(&tx, &shared, clock)?;
                    frame.agent_id = shared;
                }
                // A copied session changes the shared agent, not the one the frame names.
                if !checkpoints.contains_key(&frame.agent_id) {
                    checkpoints.insert(
                        frame.agent_id.clone(),
                        self.classifier.checkpoint(&frame.agent_id),
                    );
                }
                let stored = read::event_source(&tx, &frame)?;
                let mut role = Role::Owner;
                // The import may store a running session's event first. Live state still needs it.
                let is_observed_now = !frame.is_historical
                    && stored.as_ref().is_some_and(|stored| {
                        !stored.was_live
                            && frame
                                .source
                                .as_ref()
                                .is_some_and(|source| source.revision == stored.revision)
                    });
                let mut is_duplicate =
                    !is_observed_now && stored.as_ref().is_some_and(|stored| stored.is_duplicate);
                if let Some(agent) = &mut existing {
                    if agent.environment.id != environment {
                        if agent.session_id != frame.session_id
                            || agent.harness != frame.harness
                            || !is_global_session_id(&frame.harness, &frame.session_id)
                        {
                            return Err(Error::Identity);
                        }
                        role = if is_reopened {
                            Role::Successor
                        } else if frame.is_historical {
                            Role::Archive
                        } else {
                            Role::of_copy(
                                agent,
                                &frame,
                                stored.is_some(),
                                read::has_closed_copy(&tx, &agent.id, environment)?,
                            )
                        };
                        // Without both times, nothing shows that this copy's version is newer.
                        is_duplicate |= stored.as_ref().is_some_and(|stored| {
                            let sent = frame.source.as_ref().and_then(|source| source.updated_at);
                            stored.updated_at.is_none() || sent <= stored.updated_at
                        });
                    }
                    write::add_session_source(&tx, &agent.id, &frame.environment)?;
                    if !agent.source_environments.iter().any(|id| id == environment) {
                        agent.source_environments.push(environment.into());
                        agent.source_environments.sort();
                    }
                }
                // Events from before sources were recorded cannot be matched, so the import replaces
                // them. Another machine's copy or a subagent might not have all of them.
                if frame.is_historical
                    && frame.source.is_some()
                    && let Some(agent) = &mut existing
                    && read::has_unsourced(&tx, &agent.id)?
                {
                    if agent.environment.id != environment || frame.inner_subagent().is_some() {
                        return Err(Error::Unsourced);
                    }
                    let kept = write::remove_unsourced(&tx, &agent.id)?;
                    agent.activity.usage = kept.usage.unwrap_or_default();
                    if let Some(cost) = &mut agent.activity.cost {
                        cost.total = kept.cost;
                    }
                    self.classifier.sync_totals(agent);
                    write::save_agent(&tx, agent)?;
                    if read::has_run(&tx, &agent.id)? {
                        corrected.insert(agent.id.clone());
                    }
                }
                if role == Role::Ignored && frame.inner_subagent().is_none() {
                    let copy = if frame.event_type == "run_started" {
                        write::Copy::Open(&frame)
                    } else {
                        write::Copy::Closed
                    };
                    write::save_copy(&tx, &frame.agent_id, environment, copy)?;
                }
                if role == Role::Ignored || is_duplicate {
                    // Acknowledge it and change no state. A duplicate can be a replay under a new
                    // sequence number or a copy from another environment.
                    if frame.is_historical
                        && let Some(stored) = &stored
                        && archival_cutoff.is_none_or(|cutoff| frame.timestamp >= cutoff)
                    {
                        // Observation mode deleted the event before this became an archive.
                        write::restore_event(&tx, &frame, stored)?;
                    }
                    batch.up_to = frame.seq;
                    continue;
                }
                let is_new_session = existing.is_none();
                // An imported session looks ended. The first live event shows that it runs.
                if role == Role::Owner
                    && !frame.is_historical
                    && frame.event_type != "run_exited"
                    && let Some(agent) = &mut existing
                    && agent.activity.lifecycle == LifecycleState::Exited
                    && !read::has_run(&tx, &agent.id)?
                {
                    agent.activity.lifecycle = LifecycleState::Running;
                    agent.activity.current_run = Some(classifier::run(&frame, frame.timestamp));
                }
                if let (Some(agent), Some(stored)) = (&mut existing, &stored) {
                    reverse(&tx, agent, stored)?;
                }
                // Links by an ID that could repeat might name another session.
                frame.data.native_session = frame
                    .data
                    .native_session
                    .take()
                    .filter(is_global_native_session);
                let mut linked = match &frame.data.native_session {
                    Some(session) => {
                        let work = match read::linked_session(&tx, &frame.agent_id, session)? {
                            Some(work) => work,
                            None => LinkedWork {
                                is_counted: !read::has_session(&tx, session)?,
                                ..Default::default()
                            },
                        };
                        Some((session.clone(), work))
                    }
                    None => None,
                };
                let is_counted = linked.as_ref().is_none_or(|(_, work)| work.is_counted);
                if role == Role::Successor
                    && let Some(agent) = &mut existing
                {
                    if let Some(left_open) = open_frame(agent, &frame) {
                        write::save_copy(
                            &tx,
                            &agent.id,
                            &agent.environment.id,
                            write::Copy::Open(&left_open),
                        )?;
                    }
                    write::save_copy(&tx, &agent.id, environment, write::Copy::Unknown)?;
                    write::end_current_run(&tx, &agent.id, clock)?;
                    hand_over(&mut agent.activity, &frame);
                    // In-memory state describes the previous environment's processes.
                    self.classifier.remove(&agent.id);
                }
                let before = existing
                    .as_ref()
                    .map(|agent| (agent.activity.usage.clone(), total_cost(&agent.activity)))
                    .unwrap_or_default();
                // Scans the agent's whole history, so only when restoring its state. History adds to
                // it only with a subagent that is new.
                let adds_history = frame.is_historical || role == Role::Archive;
                let is_known = |id| read::has_subagent(&tx, &frame.agent_id, id);
                let seen = if self.classifier.tracks(&frame.agent_id)
                    || adds_history && frame.inner_subagent().map_or(Ok(true), is_known)?
                {
                    Vec::new()
                } else {
                    let mut seen = read::distinct_subagents(&tx, &frame.agent_id)?;
                    seen.retain(|id| *id != frame.session_id);
                    seen
                };
                let was_live = frame.is_historical && read::has_run(&tx, &frame.agent_id)?;
                let mut outcome = if frame.is_historical {
                    Outcome {
                        agent: self.classifier.import(existing, &frame, &seen, was_live),
                        summary: None,
                    }
                } else if role == Role::Archive
                    && let Some(agent) = existing
                {
                    self.classifier.add_history(agent, &frame, &seen)
                } else {
                    self.classifier.process_event(
                        existing,
                        &frame,
                        &seen,
                        clock,
                        match &stored {
                            // Live state never saw a prompt that was only imported.
                            Some(stored) if !stored.was_live => false,
                            _ => read::is_repeated_prompt(&tx, &frame)?,
                        },
                    )
                };
                let contribution = contribution(&frame, &before, &outcome.agent.activity);
                if !is_counted {
                    // The native session counts this work.
                    withdraw(&mut outcome.agent.activity, &contribution);
                    self.classifier.sync_totals(&outcome.agent);
                }
                if let Some((session, _)) = &linked
                    && !outcome.agent.linked_sessions.contains(session)
                {
                    outcome.agent.linked_sessions.push(session.clone());
                }
                write::save_agent(&tx, &outcome.agent)?;
                if let Some((session, work)) = &mut linked {
                    add_linked(&mut work.contribution, &contribution);
                    write::save_linked_session(&tx, &outcome.agent.id, session, work)?;
                }
                // A stored session's header describes it and is not one of its records.
                if !frame.is_historical || frame.source.is_some() {
                    let store_event =
                        archival_cutoff.is_none_or(|cutoff| frame.timestamp >= cutoff);
                    write::record_event_with_storage(&tx, &frame, &contribution, store_event)?;
                }
                if let Some(old) = stored.and_then(|stored| stored.native_session)
                    && frame.data.native_session.as_ref() != Some(&old)
                    && write::drop_unused_link(&tx, &outcome.agent.id, &old)?
                {
                    outcome
                        .agent
                        .linked_sessions
                        .retain(|session| *session != old);
                }
                if is_new_session {
                    // T3 Code threads that arrived first counted this session's work themselves.
                    for (id, mut work) in
                        read::counted_links(&tx, &frame.harness, &frame.session_id)?
                    {
                        if !checkpoints.contains_key(&id) {
                            checkpoints.insert(id.clone(), self.classifier.checkpoint(&id));
                        }
                        let mut thread = read::agent(&tx, &id, clock)?;
                        withdraw(&mut thread.activity, &work.contribution);
                        write::save_agent(&tx, &thread)?;
                        self.classifier.sync_totals(&thread);
                        work.is_counted = false;
                        if let Some(session) = thread.linked_sessions.iter().find(|session| {
                            session.harness.as_str() == frame.harness.as_str()
                                && session.session_id == frame.session_id
                        }) {
                            write::save_linked_session(&tx, &id, session, &work)?;
                        }
                        // Dashboards do not show a thread that was only imported.
                        if !frame.is_historical || read::has_run(&tx, &id)? {
                            corrected.insert(id);
                        }
                    }
                }
                if let Some(token) = focus_token
                    && !is_reopened
                    && !frame.is_historical
                    && grants.len() < focus::MAX_TARGETS
                    && frame.subagent_id.is_none()
                    && let Some(target) = FocusTarget::from_agent(&outcome.agent)
                    && target.session.pid == frame.pid
                    && target.session.session_id == frame.session_id
                    && target.session.harness == frame.harness
                    && is_canonical
                    && target.environment == environment
                    && write::bind_focus_token(&tx, &target.agent_id, token)?
                {
                    grants.insert(
                        target.agent_id.clone(),
                        FocusGrant {
                            target,
                            process_started_at: None,
                        },
                    );
                }
                batch.up_to = frame.seq;
                if frame.is_historical {
                    // Dashboards show live sessions. Imported ones appear when queried.
                    if was_live && frame.source.is_some() {
                        corrected.insert(outcome.agent.id);
                    }
                    continue;
                }
                if role == Role::Owner && frame.inner_subagent().is_none() {
                    if frame.event_type == "run_started" {
                        write::save_copy(&tx, &frame.agent_id, environment, write::Copy::Unknown)?;
                    } else if frame.event_type == "run_exited" {
                        write::save_copy(&tx, &frame.agent_id, environment, write::Copy::Closed)?;
                        if let Some(mut open) =
                            read::open_copy(&tx, &frame.agent_id, environment, clock)?
                        {
                            open.seq = frame.seq;
                            queue.push_front((open, true));
                        }
                    }
                }
                batch.updates.push(outcome.agent);
                batch.events.push(frame);
                batch.summaries.extend(outcome.summary);
            }
            // These follow the updates that belong to an event, which pair with it by position.
            for id in corrected {
                batch.updates.push(read::agent(&tx, &id, clock)?);
            }
            write::save_cursor(&tx, environment, batch.up_to)?;
            tx.commit()?;
            Ok((batch, grants.into_values().collect()))
        })();
        if result.is_err() {
            for (id, checkpoint) in checkpoints {
                self.classifier.rollback(&id, checkpoint);
            }
        }
        result
    }
    pub(crate) fn accept_focus_presence(
        &mut self,
        environment: &str,
        token: &str,
        presence: Vec<Presence>,
        now: i64,
    ) -> Result<Vec<FocusGrant>> {
        let tx = self.db.transaction()?;
        let mut grants = Vec::new();
        for seen in presence.into_iter().take(focus::MAX_TARGETS) {
            if !seen.session.valid() || seen.process_started_at <= 0 {
                continue;
            }
            let mut id = seen.session.agent_id(environment);
            let mut agent = find_agent(&tx, &id, now)?;
            if agent.is_none()
                && let Some(shared) = read::shared_session(
                    &tx,
                    &TelemetryFrame {
                        harness: seen.session.harness.clone(),
                        session_id: seen.session.session_id.clone(),
                        ..Default::default()
                    },
                )?
            {
                agent = find_agent(&tx, &shared, now)?;
                id = shared;
            }
            let Some(agent) = agent else { continue };
            if let Some(target) = FocusTarget::from_agent(&agent)
                && target.environment == environment
                && target.session == seen.session
                && write::bind_focus_token(&tx, &id, token)?
            {
                grants.push(FocusGrant {
                    target,
                    process_started_at: Some(seen.process_started_at),
                });
            }
        }
        tx.commit()?;
        Ok(grants)
    }

    pub fn change_state(&mut self, id: &str, change: StateChange, now: i64) -> Result<AgentState> {
        let dismiss = change.dismiss_completion == Some(true);
        if change.is_hidden.is_none() && !dismiss {
            return Err(Error::EmptyState);
        }
        let tx = self.db.transaction()?;
        read::agent(&tx, id, now)?;
        if dismiss {
            write::dismiss_completion(&tx, id)?;
        }
        if let Some(hidden) = change.is_hidden {
            write::set_visibility(&tx, id, hidden, hidden.then_some(now), now)?;
        }
        let result = read::agent(&tx, id, now)?;
        tx.commit()?;
        if dismiss {
            self.classifier.dismiss_completion(id);
        }
        Ok(result)
    }
    pub fn apply_summary(
        &mut self,
        id: &str,
        job: &SummaryJob,
        result: SummaryResult,
        now: i64,
    ) -> Result<Option<AgentState>> {
        let checkpoint = self.classifier.checkpoint(id);
        let result = (|| {
            let tx = self.db.transaction()?;
            let mut agent = match read::agent(&tx, id, now) {
                Ok(agent) => agent,
                Err(agent_status_store::Error::NotFound) => return Ok(None),
                Err(error) => return Err(error.into()),
            };
            if !self.classifier.apply_summary(&mut agent, job, result, now) {
                return Ok(None);
            }
            write::save_agent(&tx, &agent)?;
            tx.commit()?;
            Ok(Some(agent))
        })();
        if result.is_err() {
            self.classifier.rollback(id, checkpoint);
        }
        result
    }
    pub fn tick(&mut self, now: i64) -> Result<Batch> {
        let ids = self.classifier.due_agents(now);
        let checkpoints: Vec<_> = ids
            .iter()
            .map(|id| (id.clone(), self.classifier.checkpoint(id)))
            .collect();
        let result = (|| {
            let tx = self.db.transaction()?;
            let mut batch = Batch::default();
            for id in ids {
                let agent = match read::agent(&tx, &id, now) {
                    Ok(agent) => agent,
                    Err(agent_status_store::Error::NotFound) => {
                        self.classifier.remove(&id);
                        continue;
                    }
                    Err(error) => return Err(error.into()),
                };
                let Some(outcome) = self.classifier.tick(agent, now) else {
                    continue;
                };
                write::save_agent(&tx, &outcome.agent)?;
                batch.updates.push(outcome.agent);
                batch.summaries.extend(outcome.summary);
            }
            tx.commit()?;
            Ok(batch)
        })();
        if result.is_err() {
            for (id, checkpoint) in checkpoints {
                self.classifier.rollback(&id, checkpoint);
            }
        }
        result
    }
    /// Resolves an active stored ingest token and records its use in one transaction.
    pub fn authenticate_token(&mut self, secret: &str, now: i64) -> Result<Option<IngestToken>> {
        let tx = self.db.transaction()?;
        let Some(token) = read::active_ingest_token(&tx, secret)? else {
            return Ok(None);
        };
        write::touch_ingest_token(&tx, &token.id, now)?;
        tx.commit()?;
        Ok(Some(token))
    }
    pub fn create_token(
        &mut self,
        id: &str,
        label: &str,
        secret: &str,
        now: i64,
    ) -> Result<IngestToken> {
        let tx = self.db.transaction()?;
        let token = write::create_ingest_token(&tx, id, label, secret, now)?;
        tx.commit()?;
        Ok(token)
    }
    pub fn revoke_token(&mut self, id: &str, now: i64) -> Result<IngestToken> {
        let tx = self.db.transaction()?;
        let token = write::revoke_ingest_token(&tx, id, now)?;
        tx.commit()?;
        Ok(token)
    }
    /// Names this database to observers.
    pub fn database_id(&mut self) -> Result<String> {
        let tx = self.db.transaction()?;
        let id = write::database_id(&tx)?;
        tx.commit()?;
        Ok(id)
    }
    /// Expires old history in observation mode, and expires raw telemetry events past the
    /// configured archival event retention window while keeping sessions, totals, and usage.
    pub fn prune(&mut self, now: i64) -> Result<()> {
        if self.retention == Retention::Archival {
            let Some(cutoff) = self.archival_event_cutoff(now) else {
                return Ok(());
            };
            let tx = self.db.transaction()?;
            write::prune_events(&tx, cutoff)?;
            tx.commit()?;
            self.db.execute_batch("PRAGMA incremental_vacuum(1000)")?;
            return Ok(());
        }
        let tx = self.db.transaction()?;
        write::prune(
            &tx,
            now.saturating_sub(48 * 3600 * 1000),
            now.saturating_sub(read::LIVE_WINDOW_MS),
        )?;
        tx.commit()?;
        self.db.execute_batch("PRAGMA incremental_vacuum(1000)")?;
        Ok(())
    }
    pub fn reconcile(
        &mut self,
        snapshot: &agent_watcher::scanner::ProcessSnapshot,
        config: &crate::reconciler::ReconcileConfig,
        now: i64,
    ) -> Result<Batch> {
        let tx = self.db.transaction()?;
        let agents = read::agents(
            &tx,
            &read::AgentFilter {
                environment: config.environment.clone(),
                lifecycle: Some(LifecycleState::Running),
                ..Default::default()
            },
            now,
        )?;
        let mut batch = Batch::default();
        for agent in agents {
            if agent.activity.lifecycle == LifecycleState::Exited
                // The filter also finds sessions this environment supplied but another one runs.
                || config
                    .environment
                    .as_deref()
                    .is_some_and(|id| !id.is_empty() && id != agent.environment.id)
                || (config.environment.as_deref().unwrap_or_default().is_empty()
                    && !config.hostname.is_empty()
                    && !agent.environment.hostname.is_empty()
                    && agent.environment.hostname != config.hostname)
            {
                continue;
            }
            let (pid, started) = agent
                .activity
                .current_run
                .as_ref()
                .map_or((0, 0), |run| (run.pid, run.started_at));
            let terminated = if pid > 0 {
                !crate::reconciler::process_alive(snapshot, pid, started)
            } else {
                now.saturating_sub(agent.activity.updated_at)
                    >= i64::try_from(config.abandoned_after.as_millis()).unwrap_or(i64::MAX)
            };
            if terminated {
                write::end_current_run(&tx, &agent.id, now)?;
                batch.updates.push(read::agent(&tx, &agent.id, now)?);
            }
        }
        tx.commit()?;
        for agent in &batch.updates {
            self.classifier.remove(&agent.id);
        }
        Ok(batch)
    }
}
