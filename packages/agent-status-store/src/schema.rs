//! Historical schema changes, each committed atomically before the next migration.
use crate::{Error, Result};
use agent_common::{types::TelemetryFrame, usage};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::collections::HashSet;

pub const VERSION: i64 = 20;

pub fn migrate(db: &mut Connection) -> Result<()> {
    let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if !(0..=VERSION).contains(&version) {
        return Err(Error::SchemaVersion(version));
    }
    for next in version + 1..=VERSION {
        if next == 6 {
            rebuild_agents(db, next, "", |tx| {
                tx.execute_batch(include_str!("sql/v6.sql"))?;
                Ok(())
            })?;
            continue;
        }
        if next == 11 {
            rebuild_agents(db, next, "", |tx| {
                replace_harness_check(
                    tx,
                    "harness IN ('claude-code','pi','codex','opencode')",
                    "harness IN ('claude-code','pi','codex','opencode','agy')",
                )
            })?;
            continue;
        }
        if next == 16 {
            // The code names the harnesses. A database list would need a rebuild for each new
            // one, and rejecting an unknown name blocks its observer's delivery. The copy keeps
            // every agent ID, so rows that refer to agents stay valid. Checking all of them
            // takes a minute on a large archive.
            rebuild_agents(db, next, "(agents)", |tx| {
                replace_harness_check(
                    tx,
                    "harness IN ('claude-code','pi','codex','opencode','agy')",
                    "harness != ''",
                )
            })?;
            continue;
        }
        let tx = db.transaction()?;
        match next {
            1 => tx.execute_batch(include_str!("sql/v1.sql"))?,
            2 => tx.execute_batch(
                "ALTER TABLE agents ADD COLUMN is_hidden INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE agents ADD COLUMN hidden_at INTEGER;
                CREATE INDEX IF NOT EXISTS idx_agents_hidden ON agents(is_hidden);",
            )?,
            3 => {
                tx.execute_batch("ALTER TABLE agents ADD COLUMN active_tool_started_at INTEGER;")?
            }
            4 => tx.execute_batch("ALTER TABLE agents ADD COLUMN active_subagents TEXT;")?,
            5 => tx.execute_batch(
                "ALTER TABLE agents ADD COLUMN model TEXT;
                ALTER TABLE agents ADD COLUMN context_window INTEGER;
                ALTER TABLE agents ADD COLUMN context_fullness REAL;",
            )?,
            7 => add_columns(
                &tx,
                "agents",
                &[
                    ("rate_limit_reset_at", "INTEGER"),
                    ("retry_after_seconds", "INTEGER"),
                ],
            )?,
            8 => add_columns(
                &tx,
                "agents",
                &[
                    ("has_unseen_completion", "INTEGER NOT NULL DEFAULT 0"),
                    ("completed_at", "INTEGER"),
                ],
            )?,
            9 => tx.execute_batch(
                "ALTER TABLE agents ADD COLUMN summary TEXT;
                ALTER TABLE agents ADD COLUMN summary_updated_at INTEGER;",
            )?,
            10 => {
                tx.execute_batch(include_str!("sql/usage.sql"))?;
                backfill_usage(&tx)?;
            }
            12 => tx.execute_batch(
                "CREATE TABLE ingest_tokens (
                    id TEXT PRIMARY KEY,
                    label TEXT NOT NULL,
                    token_hash BLOB NOT NULL UNIQUE,
                    created_at INTEGER NOT NULL,
                    last_used_at INTEGER,
                    revoked_at INTEGER
                );",
            )?,
            13 => tx.execute_batch(
                "CREATE TABLE agent_focus_tokens (
                    agent_id TEXT PRIMARY KEY REFERENCES agents(id) ON DELETE CASCADE,
                    token_id TEXT NOT NULL REFERENCES ingest_tokens(id)
                );",
            )?,
            14 => tx.execute_batch(include_str!("sql/v14.sql"))?,
            15 => tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS settings (
                    name TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                ) WITHOUT ROWID;
                CREATE INDEX IF NOT EXISTS idx_events_agent ON telemetry_events(agent_id, id);",
            )?,
            17 => {
                add_columns(&tx, "event_sources", &[("updated_at", "INTEGER")])?;
                tx.execute_batch(include_str!("sql/v17.sql"))?;
            }
            18 => {
                add_columns(&tx, "event_sources", &[("native_session_json", "TEXT")])?;
                tx.execute_batch(include_str!("sql/v18.sql"))?;
            }
            19 => {
                add_columns(
                    &tx,
                    "event_sources",
                    &[("was_live", "INTEGER NOT NULL DEFAULT 1")],
                )?;
                add_columns(
                    &tx,
                    "agents",
                    &[
                        ("has_unsourced", "INTEGER NOT NULL DEFAULT 0"),
                        ("unsourced_until", "INTEGER"),
                    ],
                )?;
                tx.execute_batch(include_str!("sql/v19.sql"))?;
            }
            20 => {
                add_columns(
                    &tx,
                    "telemetry_events",
                    &[("data_blob", "BLOB"), ("blob_sha256", "BLOB")],
                )?;
                tx.execute_batch(include_str!("sql/v20.sql"))?;
            }
            _ => unreachable!("every version in the bounded migration sequence is implemented"),
        }
        tx.pragma_update(None, "user_version", next)?;
        tx.commit()?;
    }
    Ok(())
}

fn add_columns(tx: &Transaction<'_>, table: &str, columns: &[(&str, &str)]) -> Result<()> {
    let existing: HashSet<String> = tx
        .prepare(&format!("PRAGMA table_info({table})"))?
        .query_map([], |row| row.get(1))?
        .collect::<std::result::Result<_, _>>()?;
    // Both identifiers and declarations come exclusively from the static migration list.
    for &(name, declaration) in columns {
        if !existing.contains(name) {
            tx.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN {name} {declaration}"
            ))?;
        }
    }
    Ok(())
}

/// `check` limits the foreign key check to one table. Empty checks every table, which reads
/// all stored telemetry.
fn rebuild_agents(
    db: &mut Connection,
    version: i64,
    check: &str,
    rebuild: impl FnOnce(&Transaction<'_>) -> Result<()>,
) -> Result<()> {
    // SQLite requires disabling foreign keys before entering the rebuild transaction.
    db.pragma_update(None, "foreign_keys", false)?;
    let result = (|| {
        let tx = db.transaction()?;
        rebuild(&tx)?;
        let violation = tx
            .query_row(&format!("PRAGMA foreign_key_check{check}"), [], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .optional()?;
        if let Some((table, rowid, parent)) = violation {
            return Err(Error::ForeignKey {
                table,
                parent,
                rowid,
            });
        }
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
        Ok(())
    })();
    let restored = db.pragma_update(None, "foreign_keys", true);
    result?;
    restored?;
    Ok(())
}

fn replace_harness_check(tx: &Transaction<'_>, old: &str, new: &str) -> Result<()> {
    let definition: String = tx.query_row(
        "SELECT sql FROM sqlite_schema WHERE type='table' AND name='agents'",
        [],
        |row| row.get(0),
    )?;
    let (_, columns) = definition.split_once('(').ok_or(Error::AgentSchema)?;
    if columns.contains(new) {
        return Ok(());
    }
    if !columns.contains(old) {
        return Err(Error::AgentSchema);
    }
    let columns = columns.replacen(old, new, 1);
    let objects = tx
        .prepare("SELECT sql FROM sqlite_schema WHERE tbl_name='agents' AND type IN ('index','trigger') AND sql IS NOT NULL")?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    tx.execute_batch(&format!("CREATE TABLE agents_new ({columns}"))?;
    tx.execute_batch(
        "INSERT INTO agents_new SELECT * FROM agents;
        DROP TABLE agents;
        ALTER TABLE agents_new RENAME TO agents;",
    )?;
    for statement in objects {
        tx.execute_batch(&statement)?;
    }
    Ok(())
}

pub(crate) fn record_usage(tx: &Transaction<'_>, frame: &TelemetryFrame) -> Result<Vec<String>> {
    let mut added = Vec::new();
    for observation in usage::extract(frame) {
        let evidence = observation.evidence;
        let inserted = tx.execute("INSERT INTO usage_observations
            (agent_id,observation_id,subagent_id,kind,name,server,operation,observed_at,source,event_type,tool_call_id)
            VALUES(?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(agent_id,observation_id) DO NOTHING",
            params![frame.agent_id,observation.id,evidence.subagent_id,observation.kind,observation.name,
                observation.server,observation.operation,evidence.timestamp,evidence.source,evidence.event_type,evidence.tool_call_id])?;
        if inserted > 0 {
            added.push(observation.id);
        }
    }
    Ok(added)
}

fn backfill_usage(tx: &Transaction<'_>) -> Result<()> {
    let mut statement = tx.prepare(
        "SELECT te.agent_id,te.subagent_id,a.harness,te.event_type,te.timestamp,te.data_json
        FROM telemetry_events te JOIN agents a ON a.id=te.agent_id
        WHERE te.event_type IN ('tool_call','tool_use','turn_start','user_prompt') ORDER BY te.id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let data: String = row.get(5)?;
        let harness: String = row.get(2)?;
        let frame = TelemetryFrame {
            agent_id: row.get(0)?,
            subagent_id: row.get(1)?,
            harness: serde_json::from_value(serde_json::Value::String(harness))?,
            event_type: row.get(3)?,
            timestamp: row.get(4)?,
            data: serde_json::from_str(&data)?,
            ..Default::default()
        };
        record_usage(tx, &frame)?;
    }
    Ok(())
}
