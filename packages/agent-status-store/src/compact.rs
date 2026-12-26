//! Streaming offline compaction: scrub inline images, truncate oversized fields, compress, deduplicate, and optionally expire old raw events into a new SQLite database.
use crate::{Error, Result, open_reader, open_writer, payload, schema};
use agent_common::payload::{MAX_TEXT_FIELD_BYTES, SanitizeStats, sanitize_json_str_with_limit};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::Value};
use std::{collections::HashSet, fs, path::Path};

/// Options controlling an offline database compaction run.
#[derive(Clone, Debug)]
pub struct CompactOptions {
    /// Drop raw telemetry events older than `now_ms - max_event_age_ms` while preserving sessions, totals, and usage.
    pub max_event_age_ms: Option<i64>,
    /// Reference timestamp (Unix milliseconds) used with `max_event_age_ms`.
    pub now_ms: i64,
    /// Maximum retained byte length for individual text and structured JSON fields.
    pub max_text_field_bytes: usize,
    /// Number of telemetry events copied per transaction.
    pub batch_size: usize,
}

impl Default for CompactOptions {
    fn default() -> Self {
        Self {
            max_event_age_ms: None,
            now_ms: 0,
            max_text_field_bytes: MAX_TEXT_FIELD_BYTES,
            batch_size: 2000,
        }
    }
}

/// Measured results of a compaction run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompactReport {
    pub source_bytes: u64,
    pub output_bytes: u64,
    pub events_read: u64,
    pub events_kept: u64,
    pub events_expired: u64,
    pub blobs_unique: u64,
    pub blobs_deduplicated: u64,
    pub sanitize: SanitizeStats,
}

struct RawEventRow {
    id: i64,
    agent_id: String,
    subagent_id: Option<String>,
    event_type: String,
    timestamp: i64,
    data_json: String,
    data_blob: Option<Vec<u8>>,
    blob_data: Option<Vec<u8>>,
}

const METADATA_TABLES: &[&str] = &[
    "environments",
    "runs",
    "agents",
    "agent_environments",
    "ingest_tokens",
    "agent_focus_tokens",
    "observer_cursors",
    "settings",
    "usage_observations",
    "event_sources",
    "superseded_revisions",
    "linked_sessions",
];

/// Rebuilds `input` into a brand-new compacted schema-v20 database at `output`.
/// Opens `input` strictly read-only and removes `output` if the build fails partway through.
pub fn compact_database(
    input: &Path,
    output: &Path,
    options: &CompactOptions,
    mut progress: impl FnMut(&CompactReport),
) -> Result<CompactReport> {
    if output.exists() {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("output database already exists: {}", output.display()),
        )));
    }
    let source_bytes = sqlite_footprint_bytes(input)?;
    let src = open_reader(input)?;
    let src_version: i64 = src.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if !(1..=schema::VERSION).contains(&src_version) {
        return Err(Error::SchemaVersion(src_version));
    }

    let result = (|| -> Result<CompactReport> {
        let mut dst = open_writer(output)?;
        dst.execute_batch("PRAGMA foreign_keys=OFF; PRAGMA synchronous=OFF;")?;

        let tx = dst.transaction()?;
        for &table in METADATA_TABLES {
            copy_table_if_present(&src, &tx, table)?;
        }
        tx.commit()?;

        let mut report = CompactReport {
            source_bytes,
            ..Default::default()
        };
        let cutoff = options
            .max_event_age_ms
            .filter(|&age| age > 0)
            .map(|age| options.now_ms.saturating_sub(age));
        let batch_size = options.batch_size.max(1) as i64;
        let has_v20 = table_has_column(&src, "telemetry_events", "data_blob")?
            && table_exists(&src, "telemetry_blobs")?;

        let read_sql = if has_v20 {
            "SELECT te.id,te.agent_id,te.subagent_id,te.event_type,te.timestamp,te.data_json,te.data_blob,tb.data
             FROM telemetry_events te
             LEFT JOIN telemetry_blobs tb ON tb.sha256=te.blob_sha256
             WHERE te.id>? ORDER BY te.id ASC LIMIT ?"
        } else {
            "SELECT te.id,te.agent_id,te.subagent_id,te.event_type,te.timestamp,te.data_json,NULL,NULL
             FROM telemetry_events te
             WHERE te.id>? ORDER BY te.id ASC LIMIT ?"
        };

        let mut last_id = 0i64;
        let mut max_seen_id = 0i64;
        loop {
            let mut stmt = src.prepare_cached(read_sql)?;
            let batch: Vec<RawEventRow> = stmt
                .query_map(params![last_id, batch_size], |row| {
                    Ok(RawEventRow {
                        id: row.get(0)?,
                        agent_id: row.get(1)?,
                        subagent_id: row.get(2)?,
                        event_type: row.get(3)?,
                        timestamp: row.get(4)?,
                        data_json: row.get(5)?,
                        data_blob: row.get(6)?,
                        blob_data: row.get(7)?,
                    })
                })?
                .collect::<std::result::Result<_, _>>()?;
            if batch.is_empty() {
                break;
            }
            let tx = dst.transaction()?;
            for row in batch {
                last_id = row.id;
                max_seen_id = max_seen_id.max(row.id);
                report.events_read += 1;
                if cutoff.is_some_and(|min_ts| row.timestamp < min_ts) {
                    report.events_expired += 1;
                    continue;
                }
                let decoded = payload::decode_row(
                    &row.data_json,
                    row.data_blob.as_deref(),
                    row.blob_data.as_deref(),
                )?;
                let (cleaned, stats) =
                    sanitize_json_str_with_limit(&decoded, options.max_text_field_bytes)?;
                report.sanitize.merge(stats);
                let encoded = payload::encode_json(&cleaned)?;
                let cols = payload::store_encoded(&tx, &encoded)?;
                if cols.blob_sha256.is_some() {
                    if cols.dedup_hit {
                        report.blobs_deduplicated += 1;
                    } else {
                        report.blobs_unique += 1;
                    }
                }
                tx.prepare_cached(
                    "INSERT INTO telemetry_events(id,agent_id,subagent_id,event_type,timestamp,data_json,data_blob,blob_sha256)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                )?
                .execute(params![
                    row.id,
                    row.agent_id,
                    row.subagent_id,
                    row.event_type,
                    row.timestamp,
                    cols.data_json,
                    cols.data_blob,
                    cols.blob_sha256
                ])?;
                report.events_kept += 1;
            }
            tx.commit()?;
            progress(&report);
        }

        // Preserve the autoincrement high-water mark so future IDs never collide with event_sources.
        let src_seq: i64 = src
            .query_row(
                "SELECT seq FROM sqlite_sequence WHERE name='telemetry_events'",
                [],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0)
            .max(max_seen_id);
        if src_seq > 0 {
            let updated = dst.execute(
                "UPDATE sqlite_sequence SET seq=MAX(seq,?1) WHERE name='telemetry_events'",
                [src_seq],
            )?;
            if updated == 0 {
                dst.execute(
                    "INSERT INTO sqlite_sequence(name,seq) VALUES('telemetry_events',?1)",
                    [src_seq],
                )?;
            }
        }

        dst.flush_prepared_statement_cache();
        dst.execute_batch(
            "PRAGMA foreign_keys=ON;
             PRAGMA synchronous=NORMAL;
             PRAGMA wal_checkpoint(TRUNCATE);",
        )?;
        let violation = dst
            .query_row("PRAGMA foreign_key_check(agents)", [], |row| {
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
        drop(dst);
        report.output_bytes = sqlite_footprint_bytes(output)?;
        Ok(report)
    })();

    if result.is_err() {
        let _ = fs::remove_file(output);
        let _ = fs::remove_file(sidecar_path(output, "-wal"));
        let _ = fs::remove_file(sidecar_path(output, "-shm"));
    }
    result
}

fn sqlite_footprint_bytes(path: &Path) -> Result<u64> {
    let mut total = fs::metadata(path)?.len();
    for suffix in ["-wal", "-shm"] {
        if let Ok(meta) = fs::metadata(sidecar_path(path, suffix)) {
            total += meta.len();
        }
    }
    Ok(total)
}

fn sidecar_path(path: &Path, suffix: &str) -> std::path::PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    os.into()
}

fn table_exists(db: &Connection, table: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?)",
        [table],
        |row| row.get(0),
    )?)
}

fn table_columns(db: &Connection, table: &str) -> Result<Vec<String>> {
    let mut stmt = db.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(cols)
}

fn table_has_column(db: &Connection, table: &str, column: &str) -> Result<bool> {
    Ok(table_columns(db, table)?.iter().any(|name| name == column))
}

fn copy_table_if_present(
    src: &Connection,
    dst: &rusqlite::Transaction<'_>,
    table: &str,
) -> Result<()> {
    if !table_exists(src, table)? {
        return Ok(());
    }
    let src_cols = table_columns(src, table)?;
    let dst_cols: HashSet<String> = table_columns(dst, table)?.into_iter().collect();
    let shared: Vec<String> = src_cols
        .into_iter()
        .filter(|col| dst_cols.contains(col))
        .collect();
    if shared.is_empty() {
        return Ok(());
    }
    let col_list = shared.join(",");
    let placeholders = vec!["?"; shared.len()].join(",");
    let select_sql = format!("SELECT {col_list} FROM {table}");
    let insert_sql = format!("INSERT OR REPLACE INTO {table}({col_list}) VALUES({placeholders})");
    let mut read_stmt = src.prepare(&select_sql)?;
    let mut write_stmt = dst.prepare(&insert_sql)?;
    let mut rows = read_stmt.query([])?;
    let width = shared.len();
    while let Some(row) = rows.next()? {
        let mut values = Vec::with_capacity(width);
        for index in 0..width {
            values.push(row.get::<_, Value>(index)?);
        }
        write_stmt.execute(params_from_iter(values))?;
    }
    Ok(())
}
