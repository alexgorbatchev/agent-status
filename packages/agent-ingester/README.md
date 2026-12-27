`agent-ingester` receives coding-agent telemetry for Agent Status, records it durably, and publishes current activity to local consumers. Run it alongside `agent-observer` and the Agent Status server.

# What It Does

- **Durable delivery:** Acknowledges telemetry only after state, events, usage, and sequence checkpoints commit together.
- **Activity tracking:** Classifies root and subagent work, attention, rate limits, idle periods, completion, and process exits.
- **Optional summaries:** Produces short activity descriptions through OpenAI-compatible, Gemini, or Anthropic endpoints, with deterministic fallback.
- **Internal control:** Publishes Unix-socket notifications, handles visibility and completion, and routes Herdr focus to the observer for the active session.
- **Per-machine ingest tokens:** Issues, lists, and revokes observer credentials so one leaked token can be revoked without rotating the others.

# How It Works

- Start the daemon with an operator bearer token shared with the server. Observers use either that token or their own ingest token.
- Observers connect to `/ws/ingest` and send environment metadata and numbered telemetry frames.
- The daemon stores each accepted batch and acknowledges its highest durable sequence. Repeated acknowledged frames are skipped.
- Local subscribers receive environment, agent, and event notifications. The server reads the same database and forwards control requests.

# How it Really Works

- The default listener is `:4501`, accepting IPv4 and IPv6 when the host supports both. Configure a specific host to limit listening interfaces.
- The database is `$XDG_DATA_HOME/agent-status/agent-status.db`, falling back to `~/.local/share/agent-status/agent-status.db`. The notification socket is `$XDG_RUNTIME_DIR/agent-status/notify.sock`, falling back to `/tmp/agent-status/notify.sock`; its permissions are 0600.
- Ingest tokens are `ast_` plus 43 base64url characters from 32 operating-system random bytes. The database stores only SHA-256 digests; the secret is returned once at creation. They authenticate `/ws/ingest` only, record their last use, and never authorize internal routes. Revoking one closes the connections it authenticated. Active digests are held in memory, so unknown secrets are refused without database work.
- Token management requires a nonempty operator token; with `--token ""` it always returns 401 while the agent controls stay open. Token responses carry `Cache-Control: no-store`.
- Reconciliation checks local processes at startup and every 30 seconds. In observation mode, hourly maintenance removes telemetry older than 48 hours and agents idle for 30 days, with associated stale usage and runs. Archival mode keeps sessions, runs, summaries, token/cost totals, usage observations, and event sources forever while expiring raw telemetry events older than `--archival-event-retention` (default `180d`; `0` disables expiry). Inline image bytes are stripped to metadata, oversized text/JSON fields are truncated at 256 KiB, and stored event payloads are zstd-compressed and SHA-256 deduplicated. The database remembers its mode when the setting is absent. Explicitly switching an archive to observation permanently deletes its old history within an hour.
- Optional summaries send bounded, recursively scrubbed event context to configured providers. Provider billing applies. Each provider has a ten-second deadline; failures preserve deterministic summaries. Up to ten pending contexts per agent are retained, favoring newer work.
- Slow notification consumers are disconnected. An existing active socket or unrelated file at the configured path causes startup failure; it is preserved.
- Daemon stdout is empty. Diagnostics go to stderr and, by default, rotating disk logs. `AGENT=1` selects compact output; displayed home paths fold to `~`. Metadata and orderly shutdown exit 0; argument, startup, runtime, and output errors exit 1.
- SIGINT and SIGTERM stop accepting connections, cancel pending summaries, and join owned resources within a five-second shutdown deadline. Partially sent or unacknowledged telemetry remains replayable by observers.

A session copied to another machine is stored once. Every machine that supplied it is recorded, and events only one copy has are added. The machine with the newest activity owns the live status and terminal focus. This applies to sessions identified by a UUID and to OpenCode sessions; other IDs can repeat, so those sessions stay separate. Copies stored before the upgrade are not merged.

A T3 Code thread and the native sessions behind it describe the same work. All of the thread's events are stored. Tokens and cost of a linked session count once, in the native session when it is stored and in the thread otherwise, whichever arrives first.

# Installation

Download a published Linux binary from the [Agent Status releases](https://github.com/alexgorbatchev/agent-status/releases), or build the local executable at `bin/agent-ingester`.

# Setup

- Configure `AGENT_STATUS_TOKEN` as the operator token. Give each observer either that value or its own ingest token created through the server's token routes. The source default is a fixed development token; configure your own token before exposing the listener.
- Set `AGENT_STATUS_NO_SUMMARIZE=1` for local deterministic summaries. Otherwise configure provider credentials described in [the operational skill](../../skills/agent-ingester/SKILL.md); provider requests may incur charges.
- For remote focus, enroll each observer with its own ingest token and use v0.1.2 or later on both components. Run Herdr on the observer's machine. For same-machine focus the ingester can use its local Herdr socket after validating the live session. Set `HERDR_SOCKET_PATH` on the process that performs focus when the socket differs from `$XDG_CONFIG_HOME/herdr/herdr.sock` or `~/.config/herdr/herdr.sock`.

# Quick Start

```sh
agent-ingester --version
AGENT_STATUS_NO_SUMMARIZE=1 agent-ingester --addr 127.0.0.1:4501
```

Sample Output for `--version`:

```text
0.1.3
```

In another terminal, `curl http://127.0.0.1:4501/healthz` returns `ok` followed by a newline.

# Options & Flags

Explicit flags override environment defaults.

| Flag | Short | Default | Description |
| :--- | :--- | :--- | :--- |
| `--addr <address>` | — | `AGENT_STATUS_INGESTER_ADDR` or `:4501` | HTTP/WebSocket listen address with numeric port. |
| `--token <token>` | — | `AGENT_STATUS_TOKEN` or development token | Operator authentication for ingest and internal controls. |
| `--db <path>` | — | XDG data database | Shared SQLite database. |
| `--notify-sock <path>` | — | XDG runtime notification socket | Local subscriber socket. |
| `--retention-mode <mode>` | — | `AGENT_STATUS_RETENTION_MODE`, the database's last mode, or `observation` | `observation` expires history; `archival` keeps sessions/totals and bounds raw events. |
| `--archival-event-retention <duration>` | — | `AGENT_STATUS_ARCHIVAL_EVENT_RETENTION` or `180d` | Age after which archival mode expires raw telemetry events (`0` disables expiry). |
| `--no-summarize[=true|false]` | — | `AGENT_STATUS_NO_SUMMARIZE=1` or false | Disable provider summaries; explicit false enables them. |
| `--litellm-url <url>` | — | Provider URL environment settings | OpenAI-compatible base URL. |
| `--litellm-key <key>` | — | Provider key environment settings | OpenAI-compatible API key. |
| `--summarizer-model <model>` | — | `AGENT_STATUS_SUMMARIZER_MODEL` or per-provider default | Override every configured provider's model. |
| `--idle-grace-period <duration>` | — | `AGENT_STATUS_IDLE_GRACE_PERIOD` or `5s` | Nonnegative delay before BUSY becomes IDLE after turn end. |
| `--log-dir <path>` | — | `AGENT_STATUS_LOG_DIR` or XDG state logs | Rotating log directory. |
| `--log-file <path>` | — | `AGENT_STATUS_LOG_FILE` or `ingester.log` | Exact rotating log filename. |
| `--log-level <level>` | — | `info` | debug, info, warn, warning, or error. |
| `--help` | `-h` | false | Print help. |
| `--version` | `-V` | false | Print raw version. |

Bare `skill` prints the installation pointer. `skill install <dir>` uses Git to fetch the guide and its companion files into `<dir>/agent-ingester`. `compact --output <dest.db> [--input <src.db>] [--event-retention <duration>]` scrubs inline images, truncates oversized fields, compresses, deduplicates, and compacts an existing database into a new file. `completion bash|zsh|fish|powershell` prints a shell script. `help [COMMAND]...` prints command help. The full interface, environment settings, API contracts, and examples are in [the operational skill](../../skills/agent-ingester/SKILL.md).

# Behavior and limits

Cross-environment WebSocket reassignment is rejected. Failed database updates return HTTP 500 rather than a misleading 404. Nested secret fields are scrubbed before summarization; malformed provider output falls back locally. Ambiguous model-price prefixes choose the most specific match deterministically. A new targetless tool clears stale target text, and terminal/error events clear in-flight state so late tool events cannot override attention or completion. Every background batch commits atomically. Maintenance timers receive fair scheduling.

The transport is HTTP/1.1 with WebSocket upgrades and a ten-second header deadline. Address ports are numeric. Herdr RPC responses are bounded to 64 MiB and must include the matching response ID and newline delimiter. Focus on macOS can also activate the terminal application configured in `HERDR_TERMINAL_APP` or `TERM_PROGRAM`.

# License

[MIT](LICENSE), copyright 2026 Alex Gorbatchev. The inspected Go source has no license file; this project uses the cli-best-practices skill's mandatory MIT default and retains source provenance.
