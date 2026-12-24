---
created_on: 2026-10-14 12:27
last_modified: 2026-12-23 19:20
status: current
---

# Agent ingester

## Commands

- `just check`: package formatting, strict Clippy, all tests, and at least 90% line coverage.
- `just build`: optimized binary at `bin/agent-ingester`.
- `just run <args>` and `just run-ai <args>`: human and compact output.

## Contracts

- Keep schema and database primitives in agent-status-store. Keep classifier transitions independent of transport and wall-clock acquisition.
- Commit agent state, raw telemetry, usage, environment heartbeat, and sequence cursor in one transaction before sending an ACK. Restore classifier context on transaction failure; failed batches emit neither ACK nor state notifications.
- Stored ingest tokens authenticate `/ws/ingest` only; internal routes accept only the operator token, and token management also rejects an empty operator token. Token responses send `Cache-Control: no-store`.
- Refuse unknown ingest secrets from the in-memory active-digest set without owner-thread work. Load the set and apply creations, revocations, and connection registration on the owner thread in commit order; the database lookup stays authoritative, so revocation always closes connections it authenticated and admits no new ones.
- Check an event's source identity inside the ingestion transaction, before classification. Acknowledge a duplicate without changing state, totals or notifications. For a new revision, remove the previous contribution before adding the new one. Never make this optional.
- Expire history only in observation mode. Without an explicit setting, continue the mode saved in the database, and fail startup on an invalid one, so a lost or mistyped setting never deletes an archive.
- Store historical frames without the live classifier: no run, status, attention, summary, timer or notification. Refuse them in observation mode. When live observation later reports an imported event, apply it to live state and count it once. A session without a run stays out of live views.
- After a storage failure that a retry could fix, close the WebSocket connection. An ACK for a later batch would also cover the failed one.
- Bind a WebSocket connection to its first environment identity. Preserve replay deduplication and observer generation semantics.
- Merge a session from another environment only when its ID is globally unique. An environment that has the session open takes over the run, workspace and focus when it has newer activity. An older event from a copy adds history and tokens without touching live state. A handover clears the previous machine's subagents, tool and in-memory state. When the owner exits, a machine that still has the session open takes over. A child session names itself as the subagent of every event: use `TelemetryFrame::inner_subagent` to tell it from a subagent inside a session. Apply another copy's version of a stored record only when both update times prove it newer. Sessions stored separately before this rule stay separate.
- Read fresh rows for summaries, timers, reconciliation, and HTTP mutations. Apply all background updates atomically. Reject summaries from an old context generation or run.
- Keep completion sticky until acknowledged, dismissed, or replaced by a new root turn. Attention states outrank BUSY; terminal/error events clear in-flight state.
- Store Pi `!command` events and resent prompts without touching turn state, timers, generations or summary context. No turn end follows them, so any change can leave a finished agent busy. Recognize a resent prompt by its stored record, never by comparing times.
- Keep summary workers serial per agent, parallel across agents, with ten pending latest-context jobs. Cancel and join owned tasks on shutdown. Schedule classifier deadlines through the owner's watch channel; use fair selection across maintenance timers.
- Native HTTP header deadlines are per connection. Keep graceful HTTP, WebSocket, Unix notification, dispatcher, and database shutdown bounded and owned.
- Refuse to unlink unrelated files, symlinks, active sockets, or replacement socket inodes. Notification backpressure evicts slow consumers rather than blocking ingestion.
- Scrub excluded prompt keys recursively. Never print credentials, raw bearer tokens, or credential-bearing endpoint URLs. Pass terminal application names as subprocess arguments rather than AppleScript source.
- Keep `../../skills/agent-ingester/SKILL.md` synchronized in the same change as commands, arguments, flags, defaults, environment, outputs, or side effects. Update metadata and compare it with the live command tree.
- Bare `skill` prints a compiled installation pointer offline. `skill install <dir>` uses Git to install the guide and companion files under `<dir>/agent-ingester`.

## Verification and boundaries

- Read applicable skills before editing. Any runtime change requires a corresponding behavioral test-file change and at least 90% measured line coverage; scripts are excluded.
- Record red/green regressions and genuine implementation-disable failures, then restore source bytes and rerun tests. Use real local SQLite, HTTP/WebSocket/Unix servers, and subprocesses.
- Keep temporary evidence in `.tmp/`; scope formatters to this package and preserve sibling ownership.
- Keep standing instructions here and progress/history outside AGENTS.md.
- Never publish releases, tags, packages, or production deployments without explicit authorization. Do not contact live agent services or language-model providers during verification.
