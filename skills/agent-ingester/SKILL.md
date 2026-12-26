---
name: agent-ingester
description: Use when operating agent-ingester to receive, classify, persist, and publish Agent Status telemetry.
author: alexgorbatchev
metadata:
  created_on: 2026-10-14 12:27
  last_modified: 2026-12-26 14:25
  status: current
---

## Running the daemon

`agent-ingester` (no positional arguments) starts the HTTP/WebSocket telemetry daemon. Metadata
commands finish before any configuration, file or listener is opened.

```sh
AGENT_STATUS_NO_SUMMARIZE=1 agent-ingester --addr 127.0.0.1:4501
```

For an authenticated deployment, set the operator credential in `AGENT_STATUS_TOKEN` and give the
same value to `agent-server` as `AGENT_STATUS_INGESTER_TOKEN`; keep both in owner-only backend
service configuration. The deployment owner issues a separate per-machine ingest token for each
observer. Summary providers may incur billing.

SIGINT or SIGTERM stops acceptance, cancels pending summaries and joins owned resources within five
seconds. Exit 0 means metadata output or orderly shutdown; argument, startup, runtime and output
errors exit 1 with one error on stderr. Daemon stdout is empty. `AGENT=1`, `true` or `yes`
(case-insensitive) selects compact logs and help.

## Options

Explicit flags override environment settings.

| Flag | Type | Default | Behavior |
| --- | --- | --- | --- |
| --addr | string | :4501 | AGENT_STATUS_INGESTER_ADDR overrides default; numeric port required. |
| --token | string | development token | AGENT_STATUS_TOKEN overrides default; operator credential. An empty explicit token disables auth on internal agent controls only; token management then always returns 401. |
| --db | string | empty | Runtime default: XDG_DATA_HOME/agent-status/agent-status.db, then ~/.local/share/agent-status/agent-status.db. |
| --notify-sock | string | empty | Runtime default: XDG_RUNTIME_DIR/agent-status/notify.sock, then the system /tmp directory's agent-status/notify.sock. |
| --retention-mode | string | empty | AGENT_STATUS_RETENTION_MODE overrides default; `observation` or `archival`, anything else fails startup. Empty continues the mode saved in the database, or observation for a new one. |
| --archival-event-retention | duration | 180d | AGENT_STATUS_ARCHIVAL_EVENT_RETENTION overrides default; expires raw telemetry events older than this age in archival mode while keeping sessions, totals, usage, and source records. Accepts `0` (unlimited), `<N>d`, or Go durations; invalid values fail startup. |
| --no-summarize | bool | false | AGENT_STATUS_NO_SUMMARIZE=1 disables summaries; --no-summarize=false re-enables them. |
| --litellm-url | string | empty | LITELLM_BASE_URL, then OPENAI_BASE_URL; OpenAI-compatible base URL. |
| --litellm-key | string | empty | LITELLM_API_KEY, then LITELLM_KEY, then OPENAI_API_KEY. |
| --summarizer-model | string | empty | AGENT_STATUS_SUMMARIZER_MODEL, then provider defaults; applies to all providers. |
| --idle-grace-period | duration | 5s | AGENT_STATUS_IDLE_GRACE_PERIOD overrides default; delay from root turn end to IDLE. Invalid environment values fall back to 5s. |
| --log-dir | string | empty | AGENT_STATUS_LOG_DIR or the default rotating-log directory. |
| --log-file | string | empty | AGENT_STATUS_LOG_FILE or ingester.log; exact filename. |
| --log-level | string | info | debug, info, warn, warning, error; case-insensitive; empty selects info. |
| --help, -h | bool | false | Print help. |
| --version, -V | bool | false | Print raw version and newline. |

Durations are nonnegative Go-style values (`250ms`, `1h30m`); `0` means zero grace.

## Ingest protocol and tokens

Observers connect to `/ws/ingest` with `Authorization: Bearer <value>` and version 1.0 frames. The
value must equal the operator token or a non-revoked per-machine ingest token; anything else returns
401 `Unauthorized` (503 on a storage failure looking up a known token). `hello` binds the connection
to an environment. A `frames` batch commits state, events, usage, heartbeat and its sequence cursor
in one transaction, then the daemon sends `{"type":"ack","upTo":N}`. Replayed sequences are skipped;
failed batches return a typed error without ACK. `rejected` in the error is the last sequence of a
batch that would fail again; without it the daemon closes the connection so that the observer resends.

Ingest tokens are `ast_` plus 43 unpadded base64url characters; only SHA-256 digests are stored.
They never authorize internal HTTP routes and pruning never removes them.

## Internal HTTP routes

All require the operator token. `/healthz` returns `ok` without authentication.

- PATCH `/api/v1/internal/agents/{id}` with an `isHidden` boolean, `dismissCompletion=true`, or both,
  returns the updated agent and publishes a notification. 400 for empty or malformed changes, 404
  for a missing agent, 500 on database failure.
- POST `/api/v1/internal/agents/{id}/focus` focuses the agent's Herdr pane (v0.1.2 or later on both
  observer and ingester). A remote agent is focused through its current observer connection; a
  same-machine agent through the local Herdr socket. Success returns `ok`, `paneId`, `workspaceId`
  and `tabId`; 404 missing agent or pane, 409 exited agent, 503 unavailable or busy, 500 lookup
  failure. 502 or 504 means the effect is unknown.
- Token routes need a nonempty operator token (else 401 `{"error":"unauthorized"}`) and always send
  `Cache-Control: no-store`. Token JSON has `id` (16 hex characters), `label`, `createdAt`,
  `lastUsedAt` and `revokedAt` (epoch milliseconds, null when unset).
  - GET `/api/v1/internal/tokens` returns 200 `{"tokens":[...]}`, newest first, ties by ascending id.
  - POST `/api/v1/internal/tokens` with `{"label":"devbox"}` returns 201
    `{"token":{...},"secret":"ast_..."}`. The secret appears only here. 400 for a label outside 1-64
    characters after trimming or a malformed body.
  - DELETE `/api/v1/internal/tokens/{id}` returns 200 with `revokedAt` (repeats keep the original
    time) and closes every `/ws/ingest` connection using that token; 404 `{"error":"token not found"}`
    for an unknown id.
  - Database failures return 500 with a JSON `error`.

The notification socket streams newline-delimited JSON: `hello`, then `environment_upsert`,
`agent_upsert` and `log_append`; slow readers are disconnected. An agent without an update in the
last 30d is announced as `agent_removed` instead of `agent_upsert`. Events carry a source identity, so a
resent event is acknowledged but stored and counted once, even after its telemetry expired. This has
no setting. Events from older observers, and those stored before the upgrade, cannot be matched.

Observation mode deletes telemetry older than 48h and agents idle for 30d every hour. Archival mode
keeps sessions, runs, summaries, token/cost totals, usage observations, and event sources forever,
and expires raw telemetry events older than `--archival-event-retention` (default `180d`; `0` keeps
raw events forever). Inline image bytes are stripped to metadata (media type, byte size, SHA-256
hash, and any URL/file ID), embedded base64 images are scrubbed from tool outputs, text and
structured JSON fields are capped at 256 KiB with a truncation marker, and stored payloads are
zstd-compressed and deduplicated by SHA-256. The database remembers its retention mode, so dropping
the setting does not expire an archive. Explicitly starting an archive with `observation`
permanently deletes its old history at the next cleanup, within an hour. The dashboard shows agents
updated in the last 30d in both modes. The `/ws/ingest` upgrade response reports the mode in an
`agent-status-retention` header. `agent-status-database` identifies the database. Frames marked
`isHistorical` import stored sessions and are refused with code `retention` in observation mode;
historical frames older than the archival event retention window record session metadata, totals,
usage, and sources without storing raw event rows. Code `unsourced` refuses a copy or a subagent of
a session with events from before sources were recorded, until the machine that ran it imports it.
An archive that is switched to observation gets a new database ID.

## Offline database compaction

`agent-ingester compact` streams an existing SQLite database (read-only) into a brand-new compacted
file: it strips inline image bytes, truncates text/JSON fields over 256 KiB, zstd-compresses and
SHA-256-deduplicates event payloads, and optionally expires old raw events while preserving every
session, run, token/cost total, usage observation, event source, and ingest token. Refuses an
existing output path.

| Flag | Type | Default | Behavior |
| --- | --- | --- | --- |
| --input, -i | string | empty | Source SQLite database path; defaults to the standard runtime database path. |
| --output, -o | string | required | Destination SQLite database path (must not already exist). |
| --event-retention | duration | 180d | Expire raw telemetry events older than this age (`0` keeps all raw events). |

## Summaries, focus and logging

Providers are tried in order with a 10s deadline each, then a deterministic fallback:
OpenAI-compatible (enabled by a nonempty URL or key, default model gpt-4o-mini), GEMINI_API_KEY
(gemini-2.0-flash), ANTHROPIC_API_KEY (claude-3-5-haiku-latest). Context sent to providers is
bounded and scrubbed.

`HERDR_SOCKET_PATH` selects the local Herdr socket, defaulting to `$XDG_CONFIG_HOME/herdr/herdr.sock`
or `~/.config/herdr/herdr.sock`. On macOS focus also activates the application named by
`HERDR_TERMINAL_APP`, else `TERM_PROGRAM` (best effort).

Logs go to stderr and `ingester.log` in XDG_STATE_HOME/agent-status/logs, then
XDG_DATA_HOME/agent-status/logs, then `~/.local/state/agent-status/logs`.
AGENT_STATUS_LOG_TO_DISK=false, 0, no or off disables disk output. AGENT_STATUS_LOG_MAX_SIZE_MB (10),
AGENT_STATUS_LOG_MAX_BACKUPS (5), AGENT_STATUS_LOG_MAX_AGE_DAYS (14; zero backups or age means
unlimited) and AGENT_STATUS_LOG_COMPRESS (true) set rotation. Write or flush errors fail shutdown.

## Generated commands

`agent-ingester skill` prints the Skills CLI install command and skill URL;
`agent-ingester skill install <dir>` fetches this skill with Git into `<dir>/agent-ingester`,
refusing an existing one. `agent-ingester help [COMMAND]...` prints root or command help (the
positional [COMMAND]... is optional). `agent-ingester completion` prints group help;
`agent-ingester completion bash`, `agent-ingester completion zsh`, `agent-ingester completion fish`
and `agent-ingester completion powershell` print a script.

## Contributing fixes

When you verify a bug in this tool or a mismatch between this skill and the tool, fix it in
<https://github.com/alexgorbatchev/agent-status> with a regression test that fails without the fix, and open a
pull request. Use a minimal sanitized reproduction; keep raw logs, transcripts, credentials, private
endpoints and caller data out of the pull request.
