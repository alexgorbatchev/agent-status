---
created_on: 2026-10-14 10:49
last_modified: 2026-12-23 17:47
status: current
---

# Agent Status storage

Shared SQLite schema, writer operations, and dashboard queries for Agent Status services and offline debugging.

## Commands

- `just check`: package formatting, strict Clippy, behavioral tests, and line coverage.
- `just build`: optimized library build.
- `just test`: real SQLite migration, transaction, and query tests.

## Contracts

- Keep callers on native `rusqlite::Connection` and `Transaction`; every mutation receives the caller's transaction. Event, usage, derived state, and observer cursor belong in one transaction before acknowledgement.
- Readers open databases read-only and never migrate or create them. Aggregate status queries receive a transaction to preserve one snapshot.
- Preserve historical schema versions 1–19 and usage backfill. Foreign keys must be disabled before the version-six, version-eleven and version-sixteen rebuild transactions and restored after failure as well as success. Validate foreign keys before committing the rebuild. A rebuild that keeps every agent ID checks only the agents table, because a full check reads all telemetry.
- Accept any nonempty harness name. `HarnessType` names the known ones, and an unknown one from a newer observer must not block its delivery.
- Lifecycle is RUNNING only when a referenced run exists and has no end time. Use this rule consistently in individual, filtered, grouped, and aggregate queries.
- Keep usage and ingest tokens independent of telemetry retention; deduplicate native observation identity within each agent.
- Keep event source identities and their token contributions until their agent is deleted. Telemetry expires earlier, and a replay after that must not add its tokens again.
- Hold a session once, however many environments supplied it. `agent_environments` lists them all, and `environment_id` is the one running it last. Environment filters match any supplier. Focus credentials belong to an agent and environment pair, so continuing a session never releases another machine's credential.
- Store every T3 Code event, including those a native session repeats. `linked_sessions` holds the repeated work, which counts in the thread's totals only while the native session is not stored. Link by recorded session ID, never by text.
- Limit fleet-wide dashboard queries to the live window: agents updated in the last 30 days, whether or not their run is open. An archive holds far more, and one agent stays readable by ID.
- Store only SHA-256 digests of ingest token secrets. Revocation is idempotent and keeps the original revocation time.
- Propagate corrupt stored JSON as a typed error rather than silently returning fabricated empty state.

## Boundaries

- Read applicable skills before changing source or documentation. Runtime changes require corresponding behavioral test changes and at least 90% measured line coverage; `scripts/` is excluded.
- Prove meaningful changes by temporarily disabling them, recording the expected failing test, restoring the implementation, and rerunning checks.
- Use `.tmp/` for evidence and temporary files. Keep source checkouts and sibling projects untouched; scope formatters to this package.
- Persist standing rules in place; keep progress and handoffs outside this file.
- Never publish releases, tags, packages, or production deployments without explicit authorization.
