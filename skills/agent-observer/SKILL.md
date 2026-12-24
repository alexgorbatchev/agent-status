---
name: agent-observer
description: Use when operating agent-observer to monitor local coding-agent sessions and deliver telemetry to an Agent Status ingester.
author: alexgorbatchev
metadata:
  created_on: 2026-10-14 11:01
  last_modified: 2026-12-23 19:20
  status: current
---

## Running the daemon

Run `agent-observer` (no positional arguments) on the machine that owns the agent sessions, as the
Herdr user if dashboard terminal focus is wanted. It discovers Claude Code, Pi, Codex, OpenCode and
Antigravity CLI sessions, reads their storage read-only, and sends environment identity,
project/workspace metadata, lifecycle, transcript events and token observations to the ingester.
Keep it running while coding agents work; check its diagnostics to confirm it connected.

For an authenticated deployment, set `AGENT_STATUS_INGESTER_WS_URL` to the assigned `wss://`
endpoint and `AGENT_STATUS_TOKEN` to the assigned per-machine ingest token in the daemon's
environment. Keep the token in an owner-only secret store or a `0600` environment file, never in
command arguments, shell history, logs or Git. Issuance and revocation belong to the deployment
owner; the ingester's operator credential stays on the backend.

SIGINT or SIGTERM stops discovery, flushes checkpoints and closes the connection. Exit 0 means
metadata output or orderly shutdown; startup, argument, runtime and output errors exit 1 with one
error on stderr. Daemon stdout is empty. `AGENT=1`, `true` or `yes` (case-insensitive) selects
compact key-value logs and help; displayed home paths fold to `~`, persisted and transmitted paths
stay absolute.

## Options

Explicit flags override environment defaults.

| Flag | Type | Default | Behavior |
| --- | --- | --- | --- |
| --ingester-url | string | ws://127.0.0.1:4501/ws/ingest | Absolute ws or wss URL; AGENT_STATUS_INGESTER_WS_URL overrides default. |
| --token | string | empty | Bearer token; AGENT_STATUS_TOKEN overrides default. Never logged. |
| --env | string | empty | Environment label override. |
| --scan-interval | duration | 2s | Discovery interval. |
| --cursor-path | string | empty | Runtime default: XDG_CACHE_HOME/agent-status/observer-cursors.json. |
| --cursor-retention | duration | 24h | Inactive cursor retention; AGENT_STATUS_CURSOR_RETENTION overrides default. |
| --cursor-prune-interval | duration | 1h | Pruning interval; AGENT_STATUS_CURSOR_PRUNE_INTERVAL overrides default. |
| --cursor-flush-interval | duration | 2s | Persistence interval; AGENT_STATUS_CURSOR_FLUSH_INTERVAL overrides default. |
| --session-state-path | string | empty | AGENT_STATUS_SESSION_STATE_PATH, then XDG_CACHE_HOME/agent-status/observer-sessions.json. |
| --claude-sessions-dir | string | empty | Descriptor directory; then CLAUDE_SESSIONS_DIR or standard roots. |
| --claude-projects-dir | string | empty | Single transcript directory instead of the standard roots. |
| --pi-sessions-dir | string | empty | Pi sessions directory, else environment/default. |
| --codex-sessions-dir | string | empty | Codex sessions directory, else environment/default. |
| --opencode-db-path | string | empty | OpenCode database, else environment/default. |
| --agy-sessions-dir | string | empty | Antigravity CLI session directory, else environment/default. |
| --backfill | bool | false | Import stored sessions into an archival ingester; AGENT_STATUS_BACKFILL (true, 1, false, 0) overrides default. |
| --log-level | string | info | debug, info, warn, warning, error; case-insensitive; empty selects info. |
| --log-dir | string | empty | Rotating-log directory. |
| --log-file | string | empty | Exact rotating-log filename. |
| --help, -h | bool | false | Print help. |
| --version, -V | bool | false | Print raw version and newline. |

Durations are nonnegative Go-style values (`250ms`, `1.5s`, `1h30m`); `0` selects the timer's
normal default. Invalid explicit values are errors; invalid duration environment values are ignored.

## Identity and discovery

The environment label resolves from `--env`, `AI_ENV`, the first nonempty
`environment`/`env`/`label` field in `XDG_CONFIG_HOME/ai-registry/telemetry.json`, then hostname.
XDG_CONFIG_HOME falls back to `~/.config`, XDG_CACHE_HOME to `~/.cache`, XDG_DATA_HOME to
`~/.local/share`. OpenCode checkpoints use the cursor path with `.opencode` appended.

Session roots:

- Claude Code: CLAUDE_SESSIONS_DIR (when nonempty) replaces descriptor discovery in
  `XDG_DATA_HOME/ai-registry/claude-code/sessions` and `~/.claude/sessions`; CLAUDE_PROJECTS_DIR adds
  a transcript root before `XDG_DATA_HOME/ai-registry/claude-code/projects` and `~/.claude/projects`.
- Pi: PI_SESSIONS_DIR, then PI_CODING_AGENT_DIR/sessions, then `~/.pi/agent/sessions`.
- Codex: CODEX_SESSIONS_DIR, then CODEX_HOME/sessions, then `~/.codex/sessions`.
- OpenCode: OPENCODE_DB_PATH, then `XDG_DATA_HOME/opencode/opencode.db`.
- Antigravity CLI: AGY_SESSIONS_DIR, then GEMINI_HOME/antigravity-cli/brain or
  `~/.gemini/antigravity-cli/brain`.

Git on PATH resolves origin, branch, worktree and relative path without contacting a remote
(cached 30s). Normalized SSH and HTTPS origins identify one project; projects without an origin are
keyed by a hash of the local root.

## Delivery

Frames wait in a bounded queue until acknowledged; reconnect resends pending frames with the same
sequence, so duplicate delivery is possible; the ingester recognizes each event by its source
identity and stores it once. Checkpoints advance only after every event from a line is acknowledged,
and a restart replays transcripts from persisted checkpoints instead of a queue file. Backoff runs
from 500ms to 30s with jitter.

Dashboard terminal focus needs v0.1.2 or later on observer and ingester. Set `HERDR_SOCKET_PATH`
only when the socket is not at `$XDG_CONFIG_HOME/herdr/herdr.sock` or `~/.config/herdr/herdr.sock`.
On macOS focus also activates the application named by `HERDR_TERMINAL_APP`, else `TERM_PROGRAM`
(best effort).

## Importing stored sessions

`--backfill` imports the sessions already stored on the machine while live observation continues. It
needs an ingester in archival mode: against any other one the observer logs `backfill_refused` and
only observes. The import covers every format the parser reads: Claude Code, Codex, Pi, OpenCode,
Antigravity CLI, Cursor, Copilot, Gemini, Grok, Grokbot, Dsh, Muse and T3 Code, with their archived,
compressed, forked and subagent sessions. It reads the standard storage locations and the
harnesses' own environment variables; the directory flags above apply to live observation only.

Imported sessions keep their original times. They add history, tokens and cost, and do not appear in
live views, raise attention, or request summaries. A session that is running stays live.

Progress is saved per database in XDG_CACHE_HOME/agent-status/observer-backfill.json. A restart, an
ingester outage or a lost connection resumes the import, and later starts read only sessions that
changed. Deleting the file is safe: everything is read again and nothing is stored twice. After
restoring the ingester's database from a backup, stop the observer, delete the file and start it
again, because the file lists sessions the backup lacks.

Events stored before the ingester recorded event sources cannot be matched. Importing their session
replaces them and their totals. Only the machine that ran the session can do that; until then its
subagents and copies on other machines are refused and tried again at the next start.

`backfill_finished` reports sessions `imported`, `empty` and `failed`; `backfill_read` reports those
`skipped` as unchanged, `unreadable_records` and `oversized_records` (over 64 MiB, which no ingester
accepts). Each failure logs its harness and session ID, never
its content, and is tried again at the next start.

## Logging

Diagnostics go to stderr and a rotating disk log, by default `observer.log` in
XDG_STATE_HOME/agent-status/logs, then XDG_DATA_HOME/agent-status/logs, then
`~/.local/state/agent-status/logs`. AGENT_STATUS_LOG_TO_DISK=false, 0, no or off disables it.
AGENT_STATUS_LOG_FILE sets an exact filename and AGENT_STATUS_LOG_DIR a directory; CLI flags override
both. AGENT_STATUS_LOG_MAX_SIZE_MB (10), AGENT_STATUS_LOG_MAX_BACKUPS (5),
AGENT_STATUS_LOG_MAX_AGE_DAYS (14; zero backups or age means unlimited) and
AGENT_STATUS_LOG_COMPRESS (true) set rotation. A disk-open failure warns and continues; write or
flush errors make shutdown fail.

## Generated commands

`agent-observer skill` prints the Skills CLI install command and skill URL;
`agent-observer skill install <dir>` fetches this skill with Git into `<dir>/agent-observer`,
refusing an existing one. `agent-observer help [COMMAND]...` prints root or command help (the
positional [COMMAND]... is optional). `agent-observer completion` prints group help;
`agent-observer completion bash`, `agent-observer completion zsh`, `agent-observer completion fish`
and `agent-observer completion powershell` print a script.

## Contributing fixes

When you verify a bug in this tool or a mismatch between this skill and the tool, fix it in
<https://github.com/alexgorbatchev/agent-status> with a regression test that fails without the fix, and open a
pull request. Use a minimal sanitized reproduction; keep raw logs, transcripts, credentials, private
endpoints and caller data out of the pull request.
