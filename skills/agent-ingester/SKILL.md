---
name: agent-ingester
description: Use when operating agent-ingester to receive, classify, persist, and publish Agent Status telemetry.
author: alexgorbatchev
metadata:
  created_on: 2026-10-14 12:27
  last_modified: 2026-12-10 13:17
  status: current
---

## Install the skill

Use `agent-ingester skill install <dir>` to fetch this skill and companion files using Git. The command creates missing parent directories, refuses an existing `<dir>/agent-ingester`, and prints `installed: <path>`. Run `agent-ingester help skill install` for usage.

## Execution

For an authenticated deployment, set the ingester's operator credential in
`AGENT_STATUS_TOKEN` and supply the same value to `agent-server` through
`AGENT_STATUS_INGESTER_TOKEN`. Keep both in owner-only backend service
configuration. Have the deployment owner issue a separate per-machine ingest
token for each observer. SIGINT or SIGTERM stops acceptance, cancels pending
summaries, and joins owned resources with a five-second deadline. Exit 0 means
metadata output or orderly shutdown; argument, startup, runtime, and output
errors exit 1. Errors appear once on stderr; daemon stdout is empty.

Set AGENT=1, true, or yes, ignoring case and surrounding whitespace, for compact
logs and help. Human logs use timestamp and level tags. Displayed home paths
fold to ~; database and transmitted paths retain their actual values.

## `agent-ingester`

Start the HTTP/WebSocket telemetry daemon. Accept zero positional arguments.
Explicit flags override environment settings. Metadata commands finish before
loading daemon configuration or opening files or network listeners.

| Flag | Short | Type | Default | Behavior |
| --- | --- | --- | --- | --- |
| --addr | — | string | :4501 | AGENT_STATUS_INGESTER_ADDR overrides default; numeric port required. |
| --token | — | string | development token | AGENT_STATUS_TOKEN overrides default; operator credential for internal controls. WebSocket ingest also accepts it for compatibility. |
| --db | — | string | empty | Runtime default: XDG_DATA_HOME/agent-status/agent-status.db, then ~/.local/share/agent-status/agent-status.db. |
| --notify-sock | — | string | empty | Runtime default: XDG_RUNTIME_DIR/agent-status/notify.sock, then the system /tmp directory's agent-status/notify.sock. |
| --no-summarize | — | bool | false | AGENT_STATUS_NO_SUMMARIZE=1 disables summaries; bare flag means true; --no-summarize=false explicitly enables them. |
| --litellm-url | — | string | empty | LITELLM_BASE_URL, then OPENAI_BASE_URL; OpenAI-compatible base URL. |
| --litellm-key | — | string | empty | LITELLM_API_KEY, then LITELLM_KEY, then OPENAI_API_KEY. |
| --summarizer-model | — | string | empty | AGENT_STATUS_SUMMARIZER_MODEL, then provider defaults; applies to all configured providers. |
| --idle-grace-period | — | duration | 5s | AGENT_STATUS_IDLE_GRACE_PERIOD overrides default; delay from terminal root turn end to IDLE. |
| --log-dir | — | string | empty | AGENT_STATUS_LOG_DIR or the default rotating-log directory. |
| --log-file | — | string | empty | AGENT_STATUS_LOG_FILE or ingester.log; exact filename. |
| --log-level | — | string | info | debug, info, warn, warning, error; case-insensitive, surrounding whitespace ignored. Empty selects info. |
| --help | -h | bool | false | Print help and exit. |
| --version | -V | bool | false | Print raw version and newline. |

Supply nonnegative durations with ns, us, µs, μs, ms, s, m, h, fractions, or
compound values such as 1h30m. Bare 0 means zero grace. Invalid environment
duration falls back to 5s and logs an error; invalid explicit values fail offline.
An empty explicit token disables authentication for the internal agent
controls only; token management then always returns 401. WebSocket ingest still
requires an Authorization header with the Bearer prefix.

### Ingest tokens

/ws/ingest accepts `Authorization: Bearer <value>` when the value equals the
operator token (constant-time comparison) or is a non-revoked per-machine
ingest token. Ingest tokens are `ast_` plus 43 characters of unpadded base64url
encoding 32 random bytes from the operating system. Only their SHA-256 digests
are stored. The daemon keeps the active digests in memory, loaded at startup
and updated in commit order by creation and revocation, so an unknown secret
is refused without database work. A successful ingest-token handshake records
`lastUsedAt`. Anything else returns 401 `Unauthorized`; a storage failure during
the lookup of a known token returns 503.
Ingest tokens never authorize internal HTTP routes, and telemetry pruning never
removes them.

### Persistence and notifications

Observers connect to /ws/ingest using Bearer authentication and version 1.0
frames. hello binds the connection to an environment. frames advances its
sequence cursor only in the transaction that commits state, events, usage, and
heartbeat; ACK is sent afterward as {"type":"ack","upTo":N}. Replayed durable
sequences are skipped. Invalid or failed batches return typed error messages
without ACK; a connection keeps its original environment identity.

The notification socket sends newline-delimited JSON, beginning with hello,
then environment_upsert, agent_upsert, and log_append events. A slow reader is
disconnected. Existing active sockets and unrelated paths are preserved.
Reconciliation checks local processes at startup and every 30s. Hourly cleanup
prunes telemetry older than 48h and agents older than 30d, with stale runs/usage.

Internal HTTP routes use the configured operator token only. PATCH
`/api/v1/internal/agents/{id}` accepts an `isHidden` boolean,
`dismissCompletion=true`, or both.
Successful mutations return the updated agent and publish its notification.
Malformed/empty changes return 400; missing agents 404; database failures 500.
POST `…/{id}/focus` focuses a running agent's Herdr pane. For a remote agent,
the request uses the current observer connection authenticated by that agent's
reporting credential. Focus requires v0.1.2 or later on both sides. A same-machine
agent can use the ingester's local Herdr socket after a local session check.
Success returns `ok`, `paneId`, `workspaceId`, and `tabId`. Missing agents or
panes return 404, exited agents return 409, and unavailable or busy focus returns
503. A 502 or 504 means the effect is unknown. Lookup failures return 500.
`/healthz` returns `ok` plus newline without authentication for all HTTP methods.

Manage ingest tokens with the operator token. These routes always require a
nonempty operator token: a missing, wrong, or unconfigured token returns 401
`{"error":"unauthorized"}`. Every token-route response, including errors,
carries `Cache-Control: no-store`. Token JSON has
`id` (16 hex characters), `label`, `createdAt`, `lastUsedAt`, and `revokedAt`
(epoch milliseconds, null when unset).

- GET `/api/v1/internal/tokens` returns 200 `{"tokens":[...]}`, newest first
  with ties by ascending id.
- POST `/api/v1/internal/tokens` with `{"label":"devbox"}` trims the label and
  returns 201 `{"token":{...},"secret":"ast_..."}`. The secret is returned only
  here. A label outside 1-64 characters returns 400
  `{"error":"label must be 1-64 characters"}`; a malformed body or missing
  string label returns 400 `{"error":"invalid request body"}`.
- DELETE `/api/v1/internal/tokens/{id}` returns 200 with the token and
  `revokedAt`; repeating it keeps the original time. An unknown id returns 404
  `{"error":"token not found"}`. Revocation closes every open /ws/ingest
  connection authenticated with that token.
- Database failures return 500 with a JSON `error`.

### Providers and logging

OpenAI-compatible configuration is selected when its URL or key is nonempty;
default model is gpt-4o-mini. GEMINI_API_KEY enables gemini-2.0-flash;
ANTHROPIC_API_KEY enables claude-3-5-haiku-latest. Providers are tried in that
order, each with a 10s deadline. Failed/malformed responses use the next provider
or deterministic fallback. Summaries are debounced for 10s, serial per agent,
parallel across agents, with ten pending latest contexts. Rate-limited activity
uses a fixed local description. Context is bounded and recursively scrubbed.

`HERDR_SOCKET_PATH` selects the local socket, defaulting to
`$XDG_CONFIG_HOME/herdr/herdr.sock` or `~/.config/herdr/herdr.sock`. The observer
uses this setting on its own machine and requires a unique pane with the live
session PID. Same-machine ingester focus can also match the verified local
session's working directory and harness. On macOS the process performing focus
can also activate the application named by `HERDR_TERMINAL_APP` or, if unset,
`TERM_PROGRAM`. Activation is best effort.

AGENT_STATUS_LOG_TO_DISK=false, 0, no, or off disables disk output. AGENT_STATUS_LOG_FILE sets
an exact filename; AGENT_STATUS_LOG_DIR selects a directory. Default directory is
XDG_STATE_HOME/agent-status/logs, then XDG_DATA_HOME/agent-status/logs, then
~/.local/state/agent-status/logs; filename ingester.log. AGENT_STATUS_LOG_MAX_SIZE_MB
defaults to 10, AGENT_STATUS_LOG_MAX_BACKUPS to 5, AGENT_STATUS_LOG_MAX_AGE_DAYS to 14, and
AGENT_STATUS_LOG_COMPRESS to true. Zero backups or age means unlimited for that limit.
The same false values disable compression. CLI paths override environment.
Disk-open failures warn and continue on stderr; write/flush errors fail shutdown.

## Workflow

```sh
agent-ingester --version
AGENT_STATUS_NO_SUMMARIZE=1 agent-ingester --addr 127.0.0.1:4501
```

The loopback example uses the development default. Optional provider requests
may incur billing.

## `agent-ingester skill`

Print the Skills CLI installation command and skill URL, with identical bytes
in both output modes. Use `agent-ingester skill install <dir>` to fetch the
published skill with Git.

## `agent-ingester completion`

Print group help when no shell is supplied.

## `agent-ingester completion bash`

Print Bash completion; source <(agent-ingester completion bash).

## `agent-ingester completion zsh`

Print Zsh completion; enable compinit before sourcing the generated script.

## `agent-ingester completion fish`

Print Fish completion; agent-ingester completion fish | source.

## `agent-ingester completion powershell`

Print PowerShell completion; pipe to Out-String | Invoke-Expression.
Every shell command accepts zero positional arguments or command-specific flags.

## `agent-ingester help [COMMAND]...`

Print root help or the named command's help, including help skill, help completion,
help completion bash, help completion zsh, help completion fish,
help completion powershell, and help help. The positional [COMMAND]... is an
optional command path. --help (-h) is a bool, default false, on every command.
Agent help begins with the skill-reading alert; raw version output remains plain.

### `agent-ingester help skill`

Print skill-command help.

### `agent-ingester help completion`

Print completion-group help.

### `agent-ingester help completion bash`

Print Bash completion-command help.

### `agent-ingester help completion zsh`

Print Zsh completion-command help.

### `agent-ingester help completion fish`

Print Fish completion-command help.

### `agent-ingester help completion powershell`

Print PowerShell completion-command help.

### `agent-ingester help help`

Print help-command help.

### `agent-ingester completion help`

Print completion-group help or help for a shell command named as its argument.

### `agent-ingester completion help bash`

Print Bash completion-command help.

### `agent-ingester completion help zsh`

Print Zsh completion-command help.

### `agent-ingester completion help fish`

Print Fish completion-command help.

### `agent-ingester completion help powershell`

Print PowerShell completion-command help.

### `agent-ingester completion help help`

Print completion help-command help.

## Contributing fixes

Diagnose verified bugs or skill mismatches locally and continue authorized
work. Obtain explicit user permission before publishing a public GitHub issue,
pull request, or comment. Use a minimal sanitized reproduction and exclude raw
logs, transcripts, credentials, private endpoints, and caller data.
