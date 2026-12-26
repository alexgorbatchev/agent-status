//! Snapshot-safe dashboard queries. Every row retains native SQL NULL distinctions.
use crate::{Error, Result};
use agent_common::{
    types::*,
    usage::{self, Entry, Evidence, Report},
};
use rusqlite::{
    Connection, OptionalExtension, Row, Transaction, params, params_from_iter, types::Value,
};

#[derive(Clone, Debug, Default)]
pub struct AgentFilter {
    pub project: Option<String>,
    pub environment: Option<String>,
    pub lifecycle: Option<LifecycleState>,
    pub activity: Option<ActivityState>,
    pub hidden: Option<bool>,
    /// Only agents that were observed running and updated at or after this time. A session known
    /// only from an import has no run.
    pub live_since: Option<i64>,
}

/// Agents leave live views after this long without an update. Observation mode also deletes them.
/// Open runs are no exception: a machine that restarts never reports its sessions as ended.
pub const LIVE_WINDOW_MS: i64 = 30 * 24 * 3600 * 1000;

pub fn live_since(now: i64) -> Option<i64> {
    Some(now.saturating_sub(LIVE_WINDOW_MS))
}

/// The mode saved by the last ingester to configure this database.
pub fn retention(db: &Connection) -> Result<Option<Retention>> {
    let value: Option<String> = db
        .query_row(
            "SELECT value FROM settings WHERE name='retention'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    value
        .map(|value| value.parse().map_err(Error::Retention))
        .transpose()
}

const AGENT_QUERY: &str = "SELECT a.*,e.label AS env_label,e.hostname AS env_hostname,e.platform AS env_platform,
    e.user AS env_user,e.last_heartbeat_at AS env_heartbeat,
    (SELECT json_group_array(environment_id) FROM agent_environments WHERE agent_id=a.id) AS source_environments,
    (SELECT json_group_array(json_object('harness',harness,'sessionId',session_id)) FROM linked_sessions WHERE agent_id=a.id) AS linked_sessions,
    r.id AS run_id,r.pid AS run_pid,r.harness_version AS run_version,r.started_at AS run_started,r.ended_at AS run_ended
    FROM agents a JOIN environments e ON a.environment_id=e.id LEFT JOIN runs r ON a.current_run_id=r.id";

fn string_enum<T: serde::de::DeserializeOwned>(value: String) -> Result<T> {
    Ok(serde_json::from_value(serde_json::Value::String(value))?)
}

fn scan_agent(row: &Row<'_>, now: i64) -> Result<AgentState> {
    let run_id: Option<String> = row.get("run_id")?;
    let current_run = run_id
        .map(|id| -> Result<RunInfo> {
            Ok(RunInfo {
                id,
                pid: row.get("run_pid")?,
                harness_version: row.get("run_version")?,
                started_at: row.get("run_started")?,
                ended_at: row.get("run_ended")?,
            })
        })
        .transpose()?;
    let lifecycle = if current_run
        .as_ref()
        .is_some_and(|run| run.ended_at.is_none())
    {
        LifecycleState::Running
    } else {
        LifecycleState::Exited
    };
    let heartbeat: i64 = row.get("env_heartbeat")?;
    let subagents: Option<String> = row.get("active_subagents")?;
    let active_subagents = subagents
        .filter(|s| !s.trim().is_empty())
        .map(|s| serde_json::from_str(&s))
        .transpose()?
        .unwrap_or_default();
    let phase: Option<String> = row.get("phase")?;
    let cost: Option<f64> = row.get("cost_usd")?;
    let model: Option<String> = row.get("model")?;
    Ok(AgentState {
        id: row.get("id")?,
        session_id: row.get("session_id")?,
        harness: string_enum(row.get("harness")?)?,
        environment: EnvironmentInfo {
            id: row.get("environment_id")?,
            label: row.get("env_label")?,
            hostname: row.get("env_hostname")?,
            platform: row.get("env_platform")?,
            user: row.get("env_user")?,
            is_stale: heartbeat <= 0 || now.saturating_sub(heartbeat) > 30000,
            last_heartbeat_at: heartbeat,
        },
        project: ProjectInfo {
            id: row.get("project_id")?,
            name: row.get("project_name")?,
            canonical_root: row.get("canonical_root")?,
        },
        workspace: WorkspaceInfo {
            branch: row.get("branch")?,
            is_detached: row.get("is_detached")?,
            is_worktree: row.get("is_worktree")?,
            rel_path: row.get("worktree_rel_path")?,
            cwd: row.get("cwd")?,
        },
        activity: AgentActivity {
            lifecycle,
            current_run,
            activity: string_enum(row.get("activity")?)?,
            title: row.get("title")?,
            action: row.get("action")?,
            action_stale: row.get("action_stale")?,
            phase: phase.map(string_enum).transpose()?,
            active_tool: row.get("active_tool")?,
            active_target: row.get("active_target")?,
            active_tool_started_at: row.get("active_tool_started_at")?,
            question: row.get("question")?,
            last_thinking_excerpt: row.get("last_thinking_excerpt")?,
            last_error: row.get("last_error")?,
            rate_limit_reset_at: row.get("rate_limit_reset_at")?,
            retry_after_seconds: row.get("retry_after_seconds")?,
            model: model.filter(|s| !s.is_empty()),
            context_window: row.get("context_window")?,
            context_fullness: row.get("context_fullness")?,
            usage: TokenUsage {
                input: row.get("tokens_input")?,
                output: row.get("tokens_output")?,
                cache_read: row.get("tokens_cache_read")?,
                cache_write: row.get("tokens_cache_write")?,
                reasoning: row.get("tokens_reasoning")?,
                total: row.get("tokens_total")?,
            },
            cost: cost.map(|total| CostInfo {
                currency: "USD".into(),
                total,
                is_estimated: false,
            }),
            subagent_count: row.get("subagent_count")?,
            active_subagents,
            first_started_at: row.get("first_started_at")?,
            updated_at: row.get("updated_at")?,
            has_unseen_completion: if row.get::<_, bool>("has_unseen_completion")? {
                Some(true)
            } else {
                None
            },
            completed_at: row.get("completed_at")?,
            summary: row.get("summary")?,
            summary_updated_at: row.get("summary_updated_at")?,
        },
        is_hidden: row.get("is_hidden")?,
        hidden_at: row.get("hidden_at")?,
        source_environments: serde_json::from_str(&row.get::<_, String>("source_environments")?)?,
        linked_sessions: serde_json::from_str(&row.get::<_, String>("linked_sessions")?)?,
    })
}

/// The active credential allowed to receive focus requests where this agent runs now.
pub fn focus_token(db: &Connection, agent: &str) -> Result<Option<String>> {
    Ok(db
        .query_row(
            "SELECT f.token_id FROM agent_focus_tokens f JOIN ingest_tokens t ON t.id=f.token_id
        JOIN agents a ON a.id=f.agent_id AND a.environment_id=f.environment_id
        WHERE f.agent_id=? AND t.revoked_at IS NULL",
            [agent],
            |row| row.get(0),
        )
        .optional()?)
}

pub fn agent(db: &Connection, id: &str, now: i64) -> Result<AgentState> {
    let query = format!("{AGENT_QUERY} WHERE a.id=?");
    let mut statement = db.prepare_cached(&query)?;
    let mut rows = statement.query([id])?;
    rows.next()?
        .map(|row| scan_agent(row, now))
        .unwrap_or(Err(Error::NotFound))
}

pub fn agents(db: &Connection, filter: &AgentFilter, now: i64) -> Result<Vec<AgentState>> {
    let mut where_clauses: Vec<String> = Vec::new();
    let mut values = Vec::new();
    for (clause, value) in [
        ("a.project_id=?", filter.project.as_ref()),
        (
            "a.id IN (SELECT agent_id FROM agent_environments WHERE environment_id=?)",
            filter.environment.as_ref(),
        ),
    ] {
        if let Some(value) = value.filter(|s| !s.is_empty()) {
            where_clauses.push(clause.into());
            values.push(Value::Text(value.clone()));
        }
    }
    if let Some(activity) = filter.activity.as_ref().filter(|a| !a.as_str().is_empty()) {
        where_clauses.push("a.activity=?".into());
        values.push(Value::Text(activity.as_str().into()));
    }
    match filter.lifecycle {
        Some(LifecycleState::Running) => {
            where_clauses.push("r.id IS NOT NULL AND r.ended_at IS NULL".into())
        }
        Some(LifecycleState::Exited) => {
            where_clauses.push("(r.id IS NULL OR r.ended_at IS NOT NULL)".into())
        }
        _ => {}
    }
    if let Some(hidden) = filter.hidden {
        where_clauses.push("a.is_hidden=?".into());
        values.push(Value::Integer(i64::from(hidden)));
    }
    if let Some(since) = filter.live_since {
        where_clauses
            .push("a.updated_at>=? AND EXISTS(SELECT 1 FROM runs WHERE agent_id=a.id)".into());
        values.push(Value::Integer(since));
    }
    let condition = if where_clauses.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", where_clauses.join(" AND "))
    };
    let query = format!("{AGENT_QUERY}{condition} ORDER BY a.updated_at DESC,a.id ASC");
    let mut statement = db.prepare(&query)?;
    let mut rows = statement.query(params_from_iter(values))?;
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        result.push(scan_agent(row, now)?);
    }
    Ok(result)
}

pub fn last_sequence(db: &Connection, environment: &str) -> Result<i64> {
    Ok(db
        .prepare_cached("SELECT last_seq FROM observer_cursors WHERE environment_id=?")?
        .query_row([environment], |row| row.get(0))
        .optional()?
        .unwrap_or(0))
}

pub fn environments(db: &Connection, now: i64) -> Result<Vec<EnvironmentInfo>> {
    let mut statement = db.prepare("SELECT id,label,hostname,platform,user,last_heartbeat_at FROM environments ORDER BY label ASC,id ASC")?;
    Ok(statement
        .query_map([], |row| {
            let heartbeat: i64 = row.get(5)?;
            Ok(EnvironmentInfo {
                id: row.get(0)?,
                label: row.get(1)?,
                hostname: row.get(2)?,
                platform: row.get(3)?,
                user: row.get(4)?,
                last_heartbeat_at: heartbeat,
                is_stale: heartbeat <= 0 || now.saturating_sub(heartbeat) > 30000,
            })
        })?
        .collect::<std::result::Result<_, _>>()?)
}

/// Covers the live window. Reads environment and aggregate state within the caller's snapshot transaction.
pub fn status(tx: &Transaction<'_>, now: i64) -> Result<StatusResponse> {
    let environments = environments(tx, now)?;
    Ok(tx.query_row(
        include_str!("sql/status.sql"),
        params![now, now, now, now, now, now, live_since(now)],
        |row| {
            Ok(StatusResponse {
                status: "ok".into(),
                environments,
                active_agent_count: row.get(0)?,
                requires_attention_count: row.get(1)?,
                total_fleet_spend: row.get::<_, Option<f64>>(2)?.unwrap_or(0.0),
            })
        },
    )?)
}

/// Groups the agents in the live window.
pub fn projects(db: &Connection, now: i64) -> Result<Vec<ProjectGroup>> {
    let mut groups: Vec<ProjectGroup> = Vec::new();
    let filter = AgentFilter {
        live_since: live_since(now),
        ..Default::default()
    };
    for agent in agents(db, &filter, now)? {
        let index = groups
            .iter()
            .position(|group| group.project.id == agent.project.id)
            .unwrap_or_else(|| {
                groups.push(ProjectGroup {
                    project: agent.project.clone(),
                    ..Default::default()
                });
                groups.len() - 1
            });
        let group = &mut groups[index];
        group.total_cost += agent.activity.cost.as_ref().map_or(0.0, |cost| cost.total);
        group.active_agent_count += i64::from(agent.activity.lifecycle == LifecycleState::Running);
        group.agents.push(agent);
    }
    Ok(groups)
}

/// Whether some of an agent's events or totals have no known source, so a resent copy of them
/// cannot be recognized.
pub fn has_unsourced(db: &Connection, agent: &str) -> Result<bool> {
    Ok(db
        .prepare_cached("SELECT has_unsourced FROM agents WHERE id=?")?
        .query_row([agent], |row| row.get(0))
        .optional()?
        .unwrap_or(false))
}

/// Whether an event of this subagent is stored.
pub fn has_subagent(db: &Connection, agent: &str, subagent: &str) -> Result<bool> {
    Ok(db
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM event_sources WHERE agent_id=? AND subagent_id=?)",
        )?
        .query_row([agent, subagent], |row| row.get(0))?)
}

/// Whether a session was ever observed running, rather than only imported.
pub fn has_run(db: &Connection, agent: &str) -> Result<bool> {
    Ok(db
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM runs WHERE agent_id=?)")?
        .query_row([agent], |row| row.get(0))?)
}

pub fn distinct_subagents(db: &Connection, id: &str) -> Result<Vec<String>> {
    Ok(db.prepare("SELECT DISTINCT subagent_id FROM telemetry_events WHERE agent_id=? AND subagent_id IS NOT NULL AND subagent_id!='' ORDER BY subagent_id ASC")?
        .query_map([id],|row|row.get(0))?.collect::<std::result::Result<_,_>>()?)
}

/// Whether a native session is stored, whichever environment supplied it.
pub fn has_session(db: &Connection, session: &NativeSession) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM agents WHERE harness=? AND session_id=?)",
        [session.harness.as_str(), &session.session_id],
        |row| row.get(0),
    )?)
}

/// What an agent recorded of the work in one native session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkedWork {
    pub contribution: crate::write::Contribution,
    pub is_counted: bool,
}

fn linked_work(row: &Row<'_>) -> Result<LinkedWork> {
    let usage: Option<String> = row.get("usage_json")?;
    Ok(LinkedWork {
        contribution: crate::write::Contribution {
            usage: usage
                .map(|usage| serde_json::from_str(&usage))
                .transpose()?,
            cost: row.get("cost_usd")?,
        },
        is_counted: row.get("is_counted")?,
    })
}

pub fn linked_session(
    db: &Connection,
    agent: &str,
    session: &NativeSession,
) -> Result<Option<LinkedWork>> {
    let mut statement = db.prepare_cached(
        "SELECT * FROM linked_sessions WHERE agent_id=? AND harness=? AND session_id=?",
    )?;
    let mut rows = statement.query([agent, session.harness.as_str(), &session.session_id])?;
    rows.next()?.map(linked_work).transpose()
}

/// Agents whose totals include work that belongs to this native session.
pub fn counted_links(
    db: &Connection,
    harness: &HarnessType,
    session_id: &str,
) -> Result<Vec<(String, LinkedWork)>> {
    let mut statement = db.prepare_cached(
        "SELECT * FROM linked_sessions WHERE harness=? AND session_id=? AND is_counted",
    )?;
    let mut rows = statement.query([harness.as_str(), session_id])?;
    let mut links = Vec::new();
    while let Some(row) = rows.next()? {
        links.push((row.get("agent_id")?, linked_work(row)?));
    }
    Ok(links)
}

/// Whether this environment last reported that it closed the session.
pub fn has_closed_copy(db: &Connection, agent: &str, environment: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_environments
            WHERE agent_id=? AND environment_id=? AND open_frame='')",
        [agent, environment],
        |row| row.get(0),
    )?)
}

/// The most recently recorded process that has the session open outside `environment`, on a
/// machine that is still reporting. Its environment details are current.
pub fn open_copy(
    db: &Connection,
    agent: &str,
    environment: &str,
    now: i64,
) -> Result<Option<TelemetryFrame>> {
    let frames = db
        .prepare(
            "SELECT open_frame FROM agent_environments
            WHERE agent_id=? AND environment_id!=? AND open_frame!=''",
        )?
        .query_map([agent, environment], |row| row.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let environments = environments(db, now)?;
    let mut newest: Option<TelemetryFrame> = None;
    for frame in frames {
        let mut frame: TelemetryFrame = serde_json::from_str(&frame)?;
        let Some(environment) = environments
            .iter()
            .find(|environment| environment.id == frame.env_id && !environment.is_stale)
        else {
            continue;
        };
        frame.environment = environment.clone();
        if newest
            .as_ref()
            .is_none_or(|other| other.timestamp < frame.timestamp)
        {
            newest = Some(frame);
        }
    }
    Ok(newest)
}

/// The agent that already holds a globally unique session, whichever environment supplied it.
pub fn shared_session(db: &Connection, frame: &TelemetryFrame) -> Result<Option<String>> {
    if !is_global_session_id(&frame.harness, &frame.session_id) {
        return Ok(None);
    }
    Ok(db.prepare_cached("SELECT id FROM agents WHERE harness=? AND session_id=? ORDER BY updated_at DESC,id LIMIT 1")?.query_row(
            [frame.harness.as_str(), &frame.session_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// The stored delivery of an event's source. It remains after the event itself expires.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredSource {
    /// The frame's revision was already applied, or another copy supplied a newer one.
    pub is_duplicate: bool,
    /// Live observation has reported some revision. Otherwise live state does not reflect it.
    pub was_live: bool,
    pub revision: Option<String>,
    pub updated_at: Option<i64>,
    pub event_id: i64,
    pub contribution: crate::write::Contribution,
    pub observations: Vec<String>,
    /// The native session its contribution was recorded for.
    pub native_session: Option<NativeSession>,
}

pub fn event_source(db: &Connection, frame: &TelemetryFrame) -> Result<Option<StoredSource>> {
    let Some(source) = &frame.source else {
        return Ok(None);
    };
    let row = db
        .prepare_cached(
            "SELECT revision,event_id,usage_json,cost_usd,observations_json,
            revision IS ?4 OR EXISTS(SELECT 1 FROM superseded_revisions r WHERE r.agent_id=?1
                AND r.subagent_id=?2 AND r.source_id=?3 AND r.revision=?4)
                OR COALESCE(updated_at>?5,0),
            updated_at,native_session_json,was_live
            FROM event_sources WHERE agent_id=?1 AND subagent_id=?2 AND source_id=?3",
        )?
        .query_row(
            params![
                frame.agent_id,
                frame.subagent_id.as_deref().unwrap_or_default(),
                source.id,
                source.revision,
                source.updated_at
            ],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get(3)?,
                    row.get::<_, String>(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get(8)?,
                ))
            },
        )
        .optional()?;
    row.map(
        |(
            revision,
            event_id,
            usage,
            cost,
            observations,
            is_duplicate,
            updated_at,
            native_session,
            was_live,
        )| {
            Ok(StoredSource {
                is_duplicate,
                was_live,
                updated_at,
                native_session: native_session
                    .map(|session| serde_json::from_str(&session))
                    .transpose()?,
                observations: serde_json::from_str(&observations)?,
                revision,
                event_id,
                contribution: crate::write::Contribution {
                    usage: usage
                        .map(|usage| serde_json::from_str(&usage))
                        .transpose()?,
                    cost,
                },
            })
        },
    )
    .transpose()
}

/// Whether an editable record's prompt is already stored. Matches by creation time as well as
/// source, because events from before schema version 14 have no source.
pub fn is_repeated_prompt(db: &Connection, frame: &TelemetryFrame) -> Result<bool> {
    let editable = frame
        .source
        .as_ref()
        .is_some_and(|source| source.revision.is_some());
    if !editable || frame.event_type != "turn_start" {
        return Ok(false);
    }
    if event_source(db, frame)?.is_some() {
        return Ok(true);
    }
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM telemetry_events WHERE agent_id=? AND timestamp=?
            AND event_type='turn_start' AND COALESCE(subagent_id,'')=?)",
        params![
            frame.agent_id,
            frame.timestamp,
            frame.subagent_id.as_deref().unwrap_or_default()
        ],
        |row| row.get(0),
    )?)
}

/// Event IDs are returned in `seq`, matching the paginated dashboard log contract.
pub fn events(
    db: &Connection,
    id: &str,
    limit: i64,
    before: i64,
    subagent: Option<&str>,
    now: i64,
) -> Result<Vec<TelemetryFrame>> {
    let limit = if limit <= 0 { 100 } else { limit.min(1000) };
    let query = "SELECT te.id,te.subagent_id,te.event_type,te.timestamp,te.data_json,te.data_blob,tb.data
        FROM telemetry_events te
        LEFT JOIN telemetry_blobs tb ON tb.sha256=te.blob_sha256
        WHERE te.agent_id=? AND (?<=0 OR te.id<?) AND (? IS NULL OR te.subagent_id=?) ORDER BY te.id DESC LIMIT ?";
    let mut statement = db.prepare(query)?;
    let mut rows = statement.query(params![
        id,
        before,
        before,
        subagent.filter(|s| !s.is_empty()),
        subagent,
        limit
    ])?;
    let mut result = Vec::new();
    // Reading metadata after the first event keeps both reads within one SQLite statement snapshot.
    let mut metadata = None;
    while let Some(row) = rows.next()? {
        let agent = match &metadata {
            Some(agent) => agent,
            None => metadata.insert(agent(db, id, now)?),
        };
        let data_json: String = row.get(4)?;
        let data_blob: Option<Vec<u8>> = row.get(5)?;
        let blob_data: Option<Vec<u8>> = row.get(6)?;
        let data =
            crate::payload::decode_row(&data_json, data_blob.as_deref(), blob_data.as_deref())?;
        result.push(TelemetryFrame {
            version: "1.0".into(),
            seq: row.get(0)?,
            agent_id: agent.id.clone(),
            session_id: agent.session_id.clone(),
            env_id: agent.environment.id.clone(),
            environment: agent.environment.clone(),
            harness: agent.harness.clone(),
            project: agent.project.clone(),
            workspace: agent.workspace.clone(),
            pid: agent.activity.current_run.as_ref().map_or(0, |run| run.pid),
            harness_version: agent
                .activity
                .current_run
                .as_ref()
                .map_or_else(String::new, |run| run.harness_version.clone()),
            subagent_id: row.get::<_, Option<String>>(1)?.filter(|s| !s.is_empty()),
            event_type: row.get(2)?,
            timestamp: row.get(3)?,
            data: if data.is_empty() {
                Default::default()
            } else {
                serde_json::from_str(&data)?
            },
            source: None,
            is_historical: false,
        });
    }
    Ok(result)
}

pub fn usage(db: &Connection, id: &str, now: i64) -> Result<Report> {
    let agent = agent(db, id, now)?;
    let mut report = usage::Report::new(agent.id, agent.harness);
    let mut statement = db.prepare(include_str!("sql/read-usage.sql"))?;
    let mut rows = statement.query([id])?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        let entry = Entry {
            name: row.get(1)?,
            server: row.get(2)?,
            operation: row.get(3)?,
            count: row.get(4)?,
            first_used_at: row.get(5)?,
            last_used_at: row.get(6)?,
            latest_evidence: Evidence {
                source: row.get(7)?,
                event_type: row.get(8)?,
                timestamp: row.get(9)?,
                subagent_id: row.get(10)?,
                tool_call_id: row.get(11)?,
            },
        };
        match kind.as_str() {
            "skill" => report.skills.push(entry),
            "command" => report.commands.push(entry),
            "mcp" => report.mcp.push(entry),
            _ => {}
        }
    }
    Ok(report)
}

const TOKEN_QUERY: &str = "SELECT id,label,created_at,last_used_at,revoked_at FROM ingest_tokens";

fn scan_token(row: &Row<'_>) -> rusqlite::Result<IngestToken> {
    Ok(IngestToken {
        id: row.get(0)?,
        label: row.get(1)?,
        created_at: row.get(2)?,
        last_used_at: row.get(3)?,
        revoked_at: row.get(4)?,
    })
}

/// Every ingest token, newest first; equal creation times order by ascending ID.
pub fn ingest_tokens(db: &Connection) -> Result<Vec<IngestToken>> {
    Ok(db
        .prepare(&format!("{TOKEN_QUERY} ORDER BY created_at DESC,id ASC"))?
        .query_map([], scan_token)?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn ingest_token(db: &Connection, id: &str) -> Result<IngestToken> {
    db.query_row(&format!("{TOKEN_QUERY} WHERE id=?"), [id], scan_token)
        .optional()?
        .ok_or(Error::TokenNotFound)
}

/// Digest and ID of every non-revoked token, for callers that pre-filter presented secrets.
pub fn active_ingest_token_digests(db: &Connection) -> Result<Vec<([u8; 32], String)>> {
    Ok(db
        .prepare("SELECT token_hash,id FROM ingest_tokens WHERE revoked_at IS NULL")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Finds the non-revoked token whose stored digest matches `secret`.
pub fn active_ingest_token(db: &Connection, secret: &str) -> Result<Option<IngestToken>> {
    Ok(db
        .query_row(
            &format!("{TOKEN_QUERY} WHERE token_hash=? AND revoked_at IS NULL"),
            [&crate::token_hash(secret)[..]],
            scan_token,
        )
        .optional()?)
}
