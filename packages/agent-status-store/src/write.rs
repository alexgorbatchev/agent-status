//! Mutations require a native transaction; the caller controls the complete commit boundary.
use crate::{Error, Result, read, schema};
use agent_common::types::{
    AgentState, EnvironmentInfo, IngestToken, NativeSession, Retention, TelemetryFrame, TokenUsage,
};
use rusqlite::{OptionalExtension, Transaction, params};

/// For statements that run for every event, which would otherwise be parsed each time.
fn execute(tx: &Transaction<'_>, sql: &str, params: impl rusqlite::Params) -> Result<usize> {
    Ok(tx.prepare_cached(sql)?.execute(params)?)
}

pub fn upsert_environment(tx: &Transaction<'_>, environment: &EnvironmentInfo) -> Result<()> {
    execute(tx, "INSERT INTO environments(id,label,hostname,platform,user,dropped_frames,last_heartbeat_at)
        VALUES(?,?,?,?,?,0,?) ON CONFLICT(id) DO UPDATE SET label=excluded.label,hostname=excluded.hostname,
        platform=excluded.platform,user=excluded.user,last_heartbeat_at=excluded.last_heartbeat_at",
        params![environment.id,environment.label,environment.hostname,environment.platform,environment.user,environment.last_heartbeat_at])?;
    Ok(())
}

pub fn heartbeat(tx: &Transaction<'_>, environment: &str, timestamp: i64) -> Result<()> {
    tx.execute(
        "UPDATE environments SET last_heartbeat_at=? WHERE id=?",
        params![timestamp, environment],
    )?;
    Ok(())
}

pub fn dropped_frames(tx: &Transaction<'_>, environment: &str, count: i64) -> Result<()> {
    tx.execute(
        "UPDATE environments SET dropped_frames=dropped_frames+? WHERE id=?",
        params![count, environment],
    )?;
    Ok(())
}

pub fn save_cursor(tx: &Transaction<'_>, environment: &str, sequence: i64) -> Result<()> {
    execute(
        tx,
        "INSERT INTO observer_cursors(environment_id,last_seq) VALUES(?,?)
        ON CONFLICT(environment_id) DO UPDATE SET last_seq=excluded.last_seq",
        params![environment, sequence],
    )?;
    Ok(())
}

/// Claims a new focus binding where the agent runs now, or replaces a revoked credential. A
/// currently active binding survives reconnects, restarts, and changes to the current run.
pub fn bind_focus_token(tx: &Transaction<'_>, agent: &str, token: &str) -> Result<bool> {
    if let Some(active) = read::focus_token(tx, agent)? {
        return Ok(active == token);
    }
    Ok(tx.execute(
        "INSERT INTO agent_focus_tokens(agent_id,environment_id,token_id)
        SELECT a.id,a.environment_id,t.id FROM agents a JOIN ingest_tokens t
            ON t.id=?2 AND t.revoked_at IS NULL WHERE a.id=?1
        ON CONFLICT(agent_id,environment_id) DO UPDATE SET token_id=excluded.token_id
        WHERE EXISTS(
            SELECT 1 FROM ingest_tokens WHERE id=agent_focus_tokens.token_id AND revoked_at IS NOT NULL
        )",
        params![agent, token],
    )? != 0)
}

/// Records that an environment supplied this session.
pub fn add_session_source(
    tx: &Transaction<'_>,
    agent: &str,
    environment: &EnvironmentInfo,
) -> Result<()> {
    upsert_environment(tx, environment)?;
    execute(
        tx,
        "INSERT INTO agent_environments(agent_id,environment_id) VALUES(?,?) ON CONFLICT DO NOTHING",
        params![agent, environment.id],
    )?;
    Ok(())
}

/// What is known about a session's process in one environment that is not running it.
#[derive(Clone, Copy, Debug)]
pub enum Copy<'a> {
    /// Nothing, or this environment runs the session.
    Unknown,
    /// Its `run_started` frame. It has not ended.
    Open(&'a TelemetryFrame),
    Closed,
}

pub fn save_copy(
    tx: &Transaction<'_>,
    agent: &str,
    environment: &str,
    copy: Copy<'_>,
) -> Result<()> {
    let frame = match copy {
        Copy::Unknown => None,
        Copy::Open(frame) => Some(serde_json::to_string(frame)?),
        Copy::Closed => Some(String::new()),
    };
    tx.execute(
        "UPDATE agent_environments SET open_frame=? WHERE agent_id=? AND environment_id=?",
        params![frame, agent, environment],
    )?;
    Ok(())
}

/// The tokens and cost one event adds to its agent's totals, or would add if a native session did
/// not count them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contribution {
    pub usage: Option<TokenUsage>,
    pub cost: f64,
}

/// Saves what an agent recorded of the work in one native session.
pub fn save_linked_session(
    tx: &Transaction<'_>,
    agent: &str,
    session: &NativeSession,
    work: &read::LinkedWork,
) -> Result<()> {
    let usage = work
        .contribution
        .usage
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    execute(
        tx,
        "INSERT INTO linked_sessions(agent_id,harness,session_id,usage_json,cost_usd,is_counted)
        VALUES(?,?,?,?,?,?) ON CONFLICT(agent_id,harness,session_id) DO UPDATE SET
        usage_json=excluded.usage_json,cost_usd=excluded.cost_usd,is_counted=excluded.is_counted",
        params![
            agent,
            session.harness.as_str(),
            session.session_id,
            usage,
            work.contribution.cost,
            work.is_counted
        ],
    )?;
    Ok(())
}

/// Forgets a link that no stored event has any more.
pub fn drop_unused_link(
    tx: &Transaction<'_>,
    agent: &str,
    session: &NativeSession,
) -> Result<bool> {
    Ok(tx.execute(
        "DELETE FROM linked_sessions WHERE agent_id=?1 AND harness=?2 AND session_id=?3
        AND NOT EXISTS(SELECT 1 FROM event_sources WHERE agent_id=?1 AND native_session_json=?4)",
        params![
            agent,
            session.harness.as_str(),
            session.session_id,
            serde_json::to_string(session)?
        ],
    )? > 0)
}

/// Stores an event, or replaces the stored event of an earlier revision of its source.
/// Callers skip duplicates with [`read::event_source`] before changing any state.
pub fn record_event(
    tx: &Transaction<'_>,
    frame: &TelemetryFrame,
    contribution: &Contribution,
) -> Result<i64> {
    record_event_with_storage(tx, frame, contribution, true)
}

/// Like [`record_event`], but when `store_event` is `false` (for expired archival history) omits
/// the raw `telemetry_events` row while still recording usage observations and source identity.
pub fn record_event_with_storage(
    tx: &Transaction<'_>,
    frame: &TelemetryFrame,
    contribution: &Contribution,
    store_event: bool,
) -> Result<i64> {
    let stored = read::event_source(tx, frame)?;
    let previous = stored
        .as_ref()
        .map(|stored| stored.event_id)
        .filter(|&id| id > 0);
    let id = if store_event {
        let data = serde_json::to_string(&frame.data)?;
        let encoded = crate::payload::encode_json(&data)?;
        let cols = crate::payload::store_encoded(tx, &encoded)?;
        let old_sha: Option<Vec<u8>> = match previous {
            Some(id) => tx
                .prepare_cached("SELECT blob_sha256 FROM telemetry_events WHERE id=?")?
                .query_row([id], |row| row.get(0))
                .optional()?
                .flatten(),
            None => None,
        };
        let replaced = match previous {
            Some(id) => {
                execute(
                    tx,
                    "UPDATE telemetry_events SET event_type=?,timestamp=?,data_json=?,data_blob=?,blob_sha256=? WHERE id=?",
                    params![
                        frame.event_type,
                        frame.timestamp,
                        cols.data_json,
                        cols.data_blob,
                        cols.blob_sha256,
                        id
                    ],
                )? > 0
            }
            None => false,
        };
        if replaced && let Some(old_sha) = old_sha {
            crate::payload::release_blob(tx, &old_sha)?;
        }
        match previous {
            Some(id) if replaced => id,
            _ => {
                execute(
                    tx,
                    "INSERT INTO telemetry_events(agent_id,subagent_id,event_type,timestamp,data_json,data_blob,blob_sha256) VALUES(?,?,?,?,?,?,?)",
                    params![
                        frame.agent_id,
                        frame.subagent_id,
                        frame.event_type,
                        frame.timestamp,
                        cols.data_json,
                        cols.data_blob,
                        cols.blob_sha256
                    ],
                )?;
                tx.last_insert_rowid()
            }
        }
    } else {
        if let Some(prev_id) = previous {
            crate::payload::release_blobs_where(tx, "id=?", [prev_id])?;
            execute(tx, "DELETE FROM telemetry_events WHERE id=?", [prev_id])?;
        }
        0
    };
    for observation in stored.iter().flat_map(|stored| &stored.observations) {
        execute(
            tx,
            "DELETE FROM usage_observations WHERE agent_id=? AND observation_id=?",
            params![frame.agent_id, observation],
        )?;
    }
    let observations = schema::record_usage(tx, frame)?;
    if let Some(source) = &frame.source {
        let subagent = frame.subagent_id.as_deref().unwrap_or_default();
        if let Some(superseded) = stored.and_then(|stored| stored.revision)
            && Some(&superseded) != source.revision.as_ref()
        {
            execute(
                tx,
                "INSERT INTO superseded_revisions(agent_id,subagent_id,source_id,revision)
                VALUES(?,?,?,?) ON CONFLICT DO NOTHING",
                params![frame.agent_id, subagent, source.id, superseded],
            )?;
        }
        let usage = contribution
            .usage
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        execute(
            tx,
            "INSERT INTO event_sources(agent_id,subagent_id,source_id,revision,event_id,usage_json,cost_usd,observations_json,updated_at,native_session_json,was_live)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,
                -- An event that replaces one without a source was seen live then.
                NOT ?11 OR COALESCE((SELECT unsourced_until>=?12 FROM agents WHERE id=?1),0))
            ON CONFLICT(agent_id,subagent_id,source_id) DO UPDATE SET
            revision=excluded.revision,event_id=excluded.event_id,usage_json=excluded.usage_json,cost_usd=excluded.cost_usd,
            observations_json=excluded.observations_json,updated_at=excluded.updated_at,
            native_session_json=excluded.native_session_json,was_live=MAX(was_live,excluded.was_live)",
            params![
                frame.agent_id,
                subagent,
                source.id,
                source.revision,
                id,
                usage,
                contribution.cost,
                serde_json::to_string(&observations)?,
                source.updated_at,
                frame
                    .data
                    .native_session
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?,
                frame.is_historical,
                frame.timestamp
            ],
        )?;
    } else if !matches!(frame.event_type.as_str(), "run_started" | "run_exited") {
        execute(
            tx,
            "UPDATE agents SET has_unsourced=1 WHERE id=?",
            [&frame.agent_id],
        )?;
    }
    Ok(id)
}

/// Stores an event again whose row expired. Its source and what it added to totals remain.
pub fn restore_event(
    tx: &Transaction<'_>,
    frame: &TelemetryFrame,
    stored: &read::StoredSource,
) -> Result<()> {
    let source = frame
        .source
        .as_ref()
        .filter(|source| source.revision == stored.revision);
    let Some(source) = source else { return Ok(()) };
    let is_stored: bool = if stored.event_id > 0 {
        tx.prepare_cached("SELECT EXISTS(SELECT 1 FROM telemetry_events WHERE id=?)")?
            .query_row([stored.event_id], |row| row.get(0))?
    } else {
        false
    };
    if is_stored {
        return Ok(());
    }
    let data = serde_json::to_string(&frame.data)?;
    let encoded = crate::payload::encode_json(&data)?;
    let cols = crate::payload::store_encoded(tx, &encoded)?;
    execute(
        tx,
        "INSERT INTO telemetry_events(agent_id,subagent_id,event_type,timestamp,data_json,data_blob,blob_sha256) VALUES(?,?,?,?,?,?,?)",
        params![
            frame.agent_id,
            frame.subagent_id,
            frame.event_type,
            frame.timestamp,
            cols.data_json,
            cols.data_blob,
            cols.blob_sha256
        ],
    )?;
    execute(
        tx,
        "UPDATE event_sources SET event_id=? WHERE agent_id=? AND subagent_id=? AND source_id=?",
        params![
            tx.last_insert_rowid(),
            frame.agent_id,
            frame.subagent_id.as_deref().unwrap_or_default(),
            source.id
        ],
    )?;
    Ok(())
}

/// Removes events that cannot be recognized when their session is imported. Returns what the
/// remaining events add to the agent's totals.
pub fn remove_unsourced(tx: &Transaction<'_>, agent: &str) -> Result<Contribution> {
    crate::payload::release_blobs_where(
        tx,
        "agent_id=?1 AND event_type NOT IN ('run_started','run_exited') AND id NOT IN (SELECT event_id FROM event_sources WHERE agent_id=?1)",
        [agent],
    )?;
    tx.execute(
        "DELETE FROM telemetry_events WHERE agent_id=?1 AND event_type NOT IN ('run_started','run_exited')
        AND id NOT IN (SELECT event_id FROM event_sources WHERE agent_id=?1)",
        [agent],
    )?;
    tx.execute(
        "DELETE FROM usage_observations WHERE agent_id=?1 AND observation_id NOT IN (
            SELECT value FROM event_sources, json_each(observations_json) WHERE agent_id=?1)",
        [agent],
    )?;
    tx.execute(
        "UPDATE agents SET has_unsourced=0,unsourced_until=updated_at WHERE id=?",
        [agent],
    )?;
    let mut statement = tx.prepare(
        "SELECT usage_json,cost_usd FROM event_sources s WHERE agent_id=?1 AND NOT EXISTS(
            SELECT 1 FROM linked_sessions l WHERE l.agent_id=?1 AND NOT l.is_counted
            AND l.harness=json_extract(s.native_session_json,'$.harness')
            AND l.session_id=json_extract(s.native_session_json,'$.sessionId'))",
    )?;
    let mut rows = statement.query([agent])?;
    let mut usage = TokenUsage::default();
    let mut cost = 0.0;
    while let Some(row) = rows.next()? {
        if let Some(added) = row.get::<_, Option<String>>(0)? {
            let added: TokenUsage = serde_json::from_str(&added)?;
            usage.input = usage.input.saturating_add(added.input);
            usage.output = usage.output.saturating_add(added.output);
            usage.cache_read = usage.cache_read.saturating_add(added.cache_read);
            usage.cache_write = usage.cache_write.saturating_add(added.cache_write);
            usage.reasoning = usage.reasoning.saturating_add(added.reasoning);
            usage.total = usage.total.saturating_add(added.total);
        }
        cost += row.get::<_, f64>(1)?;
    }
    Ok(Contribution {
        usage: Some(usage),
        cost,
    })
}

pub fn save_agent(tx: &Transaction<'_>, agent: &AgentState) -> Result<()> {
    upsert_environment(tx, &agent.environment)?;
    let activity = &agent.activity;
    if let Some(run) = &activity.current_run {
        execute(tx, "INSERT INTO runs(id,agent_id,pid,harness_version,started_at,ended_at) VALUES(?,?,?,?,?,?)
            ON CONFLICT(id) DO UPDATE SET pid=excluded.pid,harness_version=excluded.harness_version,
            started_at=excluded.started_at,ended_at=excluded.ended_at",
            params![run.id,agent.id,run.pid,run.harness_version,run.started_at,run.ended_at])?;
    }
    let run_id = activity
        .current_run
        .as_ref()
        .filter(|run| run.ended_at.is_none())
        .map(|run| &run.id);
    let active_subagents = if activity.active_subagents.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&activity.active_subagents)?)
    };
    execute(
        tx,
        include_str!("sql/save-agent.sql"),
        params![
            agent.id,
            agent.session_id,
            agent.environment.id,
            agent.harness.as_str(),
            agent.project.id,
            agent.project.name,
            agent.project.canonical_root,
            agent.workspace.branch,
            agent.workspace.is_detached,
            agent.workspace.is_worktree,
            agent.workspace.rel_path,
            agent.workspace.cwd,
            run_id,
            activity.activity.as_str(),
            activity.title,
            activity.action,
            activity.action_stale,
            activity.phase.as_ref().map(|phase| phase.as_str()),
            activity.active_tool,
            activity.active_target,
            activity.active_tool_started_at,
            activity.question,
            activity.last_thinking_excerpt,
            activity.last_error,
            activity.rate_limit_reset_at,
            activity.retry_after_seconds,
            activity.usage.input,
            activity.usage.output,
            activity.usage.cache_read,
            activity.usage.cache_write,
            activity.usage.reasoning,
            activity.usage.total,
            activity.cost.as_ref().map(|cost| cost.total),
            activity.subagent_count,
            active_subagents,
            activity.first_started_at,
            activity.updated_at,
            agent.is_hidden,
            agent.hidden_at,
            activity.model,
            activity.context_window,
            activity.context_fullness,
            activity.has_unseen_completion.unwrap_or(false),
            activity.completed_at,
            activity.summary,
            activity.summary_updated_at
        ],
    )?;
    execute(
        tx,
        "INSERT INTO agent_environments(agent_id,environment_id) VALUES(?,?) ON CONFLICT DO NOTHING",
        params![agent.id, agent.environment.id],
    )?;
    Ok(())
}

pub fn set_visibility(
    tx: &Transaction<'_>,
    id: &str,
    hidden: bool,
    hidden_at: Option<i64>,
    now: i64,
) -> Result<()> {
    if tx.execute(
        "UPDATE agents SET is_hidden=?,hidden_at=?,updated_at=? WHERE id=?",
        params![hidden, hidden_at, now, id],
    )? == 0
    {
        return Err(Error::NotFound);
    }
    Ok(())
}

pub fn dismiss_completion(tx: &Transaction<'_>, id: &str) -> Result<()> {
    if tx.execute(
        "UPDATE agents SET has_unseen_completion=0,completed_at=NULL WHERE id=?",
        [id],
    )? == 0
    {
        return Err(Error::NotFound);
    }
    Ok(())
}

pub fn end_current_run(tx: &Transaction<'_>, id: &str, ended_at: i64) -> Result<()> {
    let current: Option<Option<String>> = tx
        .query_row(
            "SELECT current_run_id FROM agents WHERE id=?",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(Some(run)) = current {
        tx.execute(
            "UPDATE runs SET ended_at=? WHERE id=?",
            params![ended_at, run],
        )?;
    }
    tx.execute(
        "UPDATE agents SET current_run_id=NULL,active_tool_started_at=NULL WHERE id=?",
        [id],
    )?;
    Ok(())
}

/// Stores only the SHA-256 digest of `secret`; the plaintext never reaches the database.
pub fn create_ingest_token(
    tx: &Transaction<'_>,
    id: &str,
    label: &str,
    secret: &str,
    now: i64,
) -> Result<IngestToken> {
    tx.execute(
        "INSERT INTO ingest_tokens(id,label,token_hash,created_at) VALUES(?,?,?,?)",
        params![id, label, &crate::token_hash(secret)[..], now],
    )?;
    read::ingest_token(tx, id)
}

/// Idempotent: an already revoked token keeps its original revocation time.
pub fn revoke_ingest_token(tx: &Transaction<'_>, id: &str, now: i64) -> Result<IngestToken> {
    if tx.execute(
        "UPDATE ingest_tokens SET revoked_at=COALESCE(revoked_at,?) WHERE id=?",
        params![now, id],
    )? == 0
    {
        return Err(Error::TokenNotFound);
    }
    read::ingest_token(tx, id)
}

pub fn touch_ingest_token(tx: &Transaction<'_>, id: &str, now: i64) -> Result<()> {
    if tx.execute(
        "UPDATE ingest_tokens SET last_used_at=? WHERE id=?",
        params![now, id],
    )? == 0
    {
        return Err(Error::TokenNotFound);
    }
    Ok(())
}

/// The database's own identity, created on first use. An archive that starts to expire history
/// gets a new one.
pub fn database_id(tx: &Transaction<'_>) -> Result<String> {
    tx.execute(
        "INSERT INTO settings(name,value) VALUES('database_id',lower(hex(randomblob(16))))
        ON CONFLICT(name) DO NOTHING",
        [],
    )?;
    Ok(tx.query_row(
        "SELECT value FROM settings WHERE name='database_id'",
        [],
        |row| row.get(0),
    )?)
}

/// Remembers the mode, so a restart without the setting cannot start expiring an archive.
pub fn save_retention(tx: &Transaction<'_>, retention: Retention) -> Result<()> {
    if retention == Retention::Observation && read::retention(tx)? == Some(Retention::Archival) {
        // Its cleanup deletes history that observers remember as imported into this database.
        tx.execute("DELETE FROM settings WHERE name='database_id'", [])?;
    }
    tx.execute(
        "INSERT INTO settings(name,value) VALUES('retention',?)
        ON CONFLICT(name) DO UPDATE SET value=excluded.value",
        [retention.as_str()],
    )?;
    Ok(())
}

/// Deletes raw telemetry events older than `events_before` while keeping sessions, totals,
/// event sources, usage observations, and ingest tokens intact.
pub fn prune_events(tx: &Transaction<'_>, events_before: i64) -> Result<usize> {
    crate::payload::release_blobs_where(tx, "timestamp<?", [events_before])?;
    let removed = tx.execute(
        "DELETE FROM telemetry_events WHERE timestamp<?",
        [events_before],
    )?;
    Ok(removed)
}

/// Retention covers telemetry, agents, and runs only; ingest tokens are never pruned.
pub fn prune(tx: &Transaction<'_>, events_before: i64, agents_before: i64) -> Result<()> {
    prune_events(tx, events_before)?;
    crate::payload::release_blobs_where(
        tx,
        "agent_id IN (SELECT id FROM agents WHERE updated_at<?)",
        [agents_before],
    )?;
    tx.execute("DELETE FROM agents WHERE updated_at<?", [agents_before])?;
    tx.execute("DELETE FROM runs WHERE (ended_at IS NOT NULL AND ended_at<?) OR agent_id NOT IN (SELECT id FROM agents)",[agents_before])?;
    Ok(())
}
