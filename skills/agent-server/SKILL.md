---
name: agent-server
description: Use when operating agent-server to serve Agent Status queries and live streams.
author: alexgorbatchev
metadata:
  created_on: 2026-10-14 13:35
  last_modified: 2026-12-23 17:47
  status: current
---

## Running the service

`agent-server` serves HTTP against the database written by `agent-ingester`, which must already
exist. Reads use read-only SQLite transactions; mutations are forwarded to the ingester. Daemon
stdout is empty; diagnostics go to stderr. SIGINT or SIGTERM shuts down within five seconds. Exit 0
means metadata output or shutdown; exit 1 means argument, startup, service, logging or output
failure.

```sh
AGENT=1 agent-server --addr 127.0.0.1:4502 --cors-origin http://localhost:3000
```

| Option | Type | Default and behavior |
| --- | --- | --- |
| `--addr`, `-a` | string | `:4502`; host:port or :port; port 0 picks a free port |
| `--db` | path | `$XDG_DATA_HOME/agent-status/agent-status.db`, otherwise `~/.local/share/agent-status/agent-status.db` |
| `--socket` | path | `$XDG_RUNTIME_DIR/agent-status/notify.sock`, otherwise `/tmp/agent-status/notify.sock` |
| `--ingester-url` | string | `$AGENT_STATUS_INGESTER_URL`, otherwise `http://127.0.0.1:4501` |
| `--ingester-token` | string | `$AGENT_STATUS_INGESTER_TOKEN`, otherwise empty; an explicit empty flag overrides the environment |
| `--cors-origin` | CSV string value, repeatable | `http://localhost:3000`; the first occurrence replaces the default, later ones append; quote comma-containing fields with CSV double quotes |
| `--token` | string | `$AGENT_STATUS_TOKEN`, otherwise empty; empty disables authentication; an explicit empty flag overrides the environment |
| `--log-level` | string | `info`; debug, info, warn, warning, error; case insensitive |
| `--log-dir` | path | `$AGENT_STATUS_LOG_DIR`, otherwise the shared logging state directory |
| `--log-file` | path | `$AGENT_STATUS_LOG_FILE`, otherwise `server.log` in the log directory |
| `--help`, `-h` | bool | Print help |
| `--version`, `-V` | bool | Print the raw package version and newline |

`AGENT=1`, `true` or `yes` selects compact diagnostics and help. `XDG_STATE_HOME` selects the default
log state directory; `AGENT_STATUS_LOG_TO_DISK=false`, `0` or `no` disables disk logging;
`AGENT_STATUS_LOG_MAX_SIZE_MB`, `AGENT_STATUS_LOG_MAX_BACKUPS`, `AGENT_STATUS_LOG_MAX_AGE_DAYS` and
`AGENT_STATUS_LOG_COMPRESS` set rotation. Non-UTF-8 token, ingester-token or ingester-URL
environment values fail validation.

## Authentication

Send `Authorization: Bearer <token>`; the `token` and `access_token` query parameters also work but
put credentials in URLs, and a Bearer header wins. Forwarded mutations carry exactly one ingester
credential: a nonempty ingester token, else the configured server token when authentication is on,
else the incoming Authorization header. Query credentials are never forwarded. Keep
`AGENT_STATUS_INGESTER_TOKEN` in owner-only service configuration.

## HTTP queries

GET JSON from `/api/v1/status`, `/api/v1/projects`, `/api/v1/environments`, `/api/v1/agents`,
`/api/v1/agents/{id}`, `/api/v1/agents/{id}/usage`, `/api/v1/agents/{id}/logs` and `/api/v1/tokens`.
Encode an agent ID as one path component.

- Status, projects, agents and stream snapshots cover agents updated in the last 30 days, and total
  spend covers the same agents. Older ones in an archive stay readable by ID.
- An agent's `sourceEnvironments` lists every environment that supplied the session, and
  `environment` is the one running it last. The `environment` filter matches any of them.
- A T3 Code thread's `linkedSessions` lists the native sessions behind it. A stored one counts the
  shared tokens and cost, so the thread's totals leave them out. Shared events carry
  `nativeSession`.
- Agents filter by `project`, `environment`, `lifecycle`, `activity` and `hidden=true|false`.
- Logs take positive `limit` (default 100, maximum 1000), positive `before` event ID, and `subagent`
  (empty selects top-level events).
- Tokens return `{"tokens":[...]}` with `id`, `label`, `createdAt`, `lastUsedAt` and `revokedAt`
  (epoch milliseconds, `null` when unset), newest first. Secrets are never listed.
- Unknown agents return 404; failed queries return 500.

## Mutations

Each is forwarded to the ingester with the body unchanged, and the upstream status and JSON body are
returned. One attempt, 5-second deadline, no redirect replay; transport failures return 502.

- `PATCH /api/v1/agents/{id}` with an `isHidden` boolean, `dismissCompletion=true`, or both (400 if
  neither). `POST /api/v1/agents/{id}/focus` focuses the agent's terminal.
- `POST /api/v1/tokens` with `{"label":"<machine>"}` (1-64 characters after trimming) returns 201
  `{"token":{...},"secret":"ast_..."}`; the secret appears only in this response.
  `DELETE /api/v1/tokens/{id}` revokes a token (repeats keep the original `revokedAt`; 404
  `{"error":"token not found"}` for an unknown ID) and closes observer connections that used it.
  Token routes respond with `Cache-Control: no-store`.

## Live streams

`/api/v1/events` (SSE, heartbeat every 15s) and `/ws/events` (WebSocket) send a snapshot then
ServerEvent updates; `/api/v1/agents/{id}/live-tail` streams that agent's telemetry frames. Each
subscriber buffers 64 updates: a slow global subscriber is disconnected and log or live-tail frames
may be dropped, so reconnect for a fresh snapshot. Updates may repeat around reconciliation.
WebSocket origins allow same-host and configured patterns; client application data closes the
socket with code 1008.

## Generated commands

`agent-server skill` prints the Skills CLI install command and skill URL;
`agent-server skill install <dir>` fetches this skill with Git into `<dir>/agent-server`, refusing an
existing one. `agent-server help [command]` prints root or command help. `agent-server completion`
prints group help; `agent-server completion bash`, `agent-server completion zsh`,
`agent-server completion fish` and `agent-server completion powershell` print a script.

## Contributing fixes

When you verify a bug in this tool or a mismatch between this skill and the tool, fix it in
<https://github.com/alexgorbatchev/agent-status> with a regression test that fails without the fix, and open a
pull request. Use a minimal sanitized reproduction; keep raw logs, transcripts, credentials, private
endpoints and caller data out of the pull request.
