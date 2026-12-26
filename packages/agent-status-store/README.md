`agent-status-store` stores Agent Status telemetry and dashboard state for ingesters, read-only servers, and offline debugging tools. It lets callers commit event history, usage observations, agent state, and delivery cursors together.

# What It Does

- **Durable state**: Stores environments, runs, agents, telemetry, observer cursors, explicit skill, command, and MCP usage, and per-machine ingest token digests.
- **Historical upgrades**: Migrates schema versions 1–20 and backfills usage from retained telemetry.
- **Compressed, deduplicated payloads**: Zstd-compresses medium and large telemetry payloads and deduplicates repeated large payloads by SHA-256 with reference-counted cleanup and offline streaming compaction.
- **Incremental reclamation**: An existing database is rebuilt once to enable incremental auto-vacuum. The rebuild can require up to twice the database size in free disk space and truncates the WAL afterward.
- **Dashboard queries**: Reads filtered agents, projects, attention counts, paginated events, subagents, and usage summaries.
- **Read-only access**: Opens dashboard databases without creating or upgrading them.

# How It Works

1. Open a writer or an existing read-only database.
2. Begin a transaction for related writes or a consistent aggregate snapshot.
3. Save state and query results using the shared Agent Status data types.
4. Commit successful writes before acknowledging their delivery.

# How it Really Works

1. Writer calls create missing parent directories and upgrade the database before returning. File databases use a write-ahead log, normal synchronization, foreign keys, and a five-second lock timeout.
2. Calls block the calling thread. Callers own connections and transactions and arrange their own asynchronous scheduling and synchronization.
3. Each schema version commits atomically. Unsupported versions, foreign-key violations, invalid stored JSON, and database failures return typed errors. A run counts as running only while it exists and has no recorded end time.
4. Pruning telemetry leaves durable usage, event sources and ingest tokens intact. Deleting an agent cascades to its usage and event sources.
5. An event with a source identity is stored once per agent and subagent. A new revision of that source replaces the stored event, its tokens and its usage entries. Revisions have no order, so one that was already replaced is always treated as a resend, even if the record was edited back to it. Events recorded before schema version 14 have no source, so a replay of them is stored again.
6. Nothing reads environment configuration or sends network traffic.

# Installation

This library is available in the local migration checkout:

```sh
cargo add agent-status-store --path ../agent-status/packages/agent-status-store
```

# Quick Start

```rust
use agent_status_store::{open_writer, read};

fn main() -> agent_status_store::Result<()> {
    let mut connection = open_writer(":memory:")?;
    let snapshot = connection.transaction()?;
    let status = read::status(&snapshot, 1_000)?;
    assert_eq!(status.active_agent_count, 0);
    assert_eq!(status.requires_attention_count, 0);
    Ok(())
}
```

# API

| Entry point | Result |
| :--- | :--- |
| `open_writer(path)` | Writable connection with migrations applied |
| `open_reader(path)` | Existing database opened read-only |
| `schema::migrate(&mut connection)` | Historical upgrades on an owned connection |
| `write::{save_agent, record_event, save_cursor}` | State, telemetry/usage, and cursor writes inside a caller transaction |
| `write::{upsert_environment, heartbeat, dropped_frames}` | Environment identity and delivery health updates |
| `write::{set_visibility, dismiss_completion, end_current_run}` | Explicit state mutations |
| `read::{linked_session, counted_links}`, `write::save_linked_session` | Work a T3 Code thread shares with a native session |
| `read::shared_session`, `write::{add_session_source, release_session}` | Find a session supplied by another environment, record suppliers, and hand over its run and focus |
| `read::event_source` | The stored delivery of an event's source, with the tokens and cost it added |
| `write::save_retention`, `read::retention` | The saved retention mode |
| `read::live_since` | Start of the 30-day live window used by `projects`, `status` and dashboard filters |
| `write::{prune, prune_events}` | Observation full pruning or archival raw-event-only pruning inside a transaction |
| `compact::compact_database` | Offline read-only streaming scrub, compression, deduplication, and compaction into a new database |
| `read::{agent, agents, projects, environments}` | Typed dashboard state and filtering |
| `read::{status, last_sequence}` | Snapshot fleet totals and persisted delivery progress |
| `read::{events, distinct_subagents, usage}` | Paginated history and durable usage summaries |
| `write::{create_ingest_token, revoke_ingest_token, touch_ingest_token}` | Ingest token creation (digest only), idempotent revocation, and last-use updates |
| `read::{ingest_tokens, ingest_token, active_ingest_token, active_ingest_token_digests}` | Token metadata, newest first, active-secret lookup, and active digests for in-memory filtering |
| `token_hash(secret)` | SHA-256 digest stored for an ingest token |

Event pagination is descending by event ID, uses an exclusive `before` cursor, defaults to 100 rows, and caps requests at 1,000 rows. Returned frames carry event IDs in `seq` and current agent metadata. Empty subagent filters select all events. Missing agents return `Error::NotFound` and missing ingest tokens `Error::TokenNotFound`; event queries with no matching rows return an empty vector. Revoking an already revoked token keeps its original `revoked_at`.

# License

[MIT](LICENSE), copyright 2026 Alex Gorbatchev.
