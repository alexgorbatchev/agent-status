Agent Status tracks coding-agent sessions and usage in a web dashboard and provides offline tools for inspecting recorded sessions. Its daemons and diagnostic CLI are written in Rust.

# What It Does

- **Observe sessions:** Follow Claude Code, Pi, Codex, OpenCode, and Antigravity CLI activity and deliver acknowledged telemetry.
- **Ingest activity:** Commit telemetry, current state, usage, and delivery checkpoints together.
- **Serve queries:** Provide read-only database queries and live streams to the web dashboard, forwarding explicit mutations to the ingester.
- **Diagnose locally:** Replay transcripts, inspect stored records, and audit native session discovery.

# How It Works

1. Run an ingester to own the database and local notification socket.
2. Run observers on machines hosting coding agents.
3. Run the server against the ingester's database and socket for dashboard clients.
4. Use Agent Debug independently for local replay and inspection.

# How it Really Works

The six Cargo packages share one workspace lockfile. The dashboard uses Bun and React. The ingester owns persistent writes while the server opens its database read-only. Observers retain unacknowledged deliveries across reconnects. Debug normally replays in memory and writes only when explicitly exporting a database. Provider summarization is configurable and can incur charges.

| Package | Role | Documentation |
| :--- | :--- | :--- |
| `agent-common` | Shared telemetry, usage, models, logging | [API and configuration](packages/agent-common/README.md) |
| `agent-status-store` | Transactional SQLite schema and queries | [Storage API](packages/agent-status-store/README.md) |
| `agent-observer` | Local discovery and acknowledged delivery | [Observer guide](packages/agent-observer/README.md) |
| `agent-ingester` | Durable ingestion and activity classification | [Ingester guide](packages/agent-ingester/README.md) |
| `agent-server` | Queries, streams, mutation forwarding | [Server guide](packages/agent-server/README.md) |
| `agent-debug` | Offline replay and diagnostics | [Debug guide](packages/agent-debug/README.md) |
| `ui-web` | Live fleet, activity, and log dashboard | [Frontend guide](packages/ui-web/AGENTS.md) |

Cargo pins the external `agent-parser`, `agent-watcher`, and `cli-command-kit` Git revisions. The dashboard and its tests live in [`packages/ui-web`](packages/ui-web/).

# Installation

Download `agent-observer` for Linux x86-64, Linux ARM64, or Apple silicon from [GitHub Releases](https://github.com/alexgorbatchev/agent-status/releases). The same release provides `agent-ingester` and `agent-server` for Linux x86-64. Linux binaries target glibc 2.35 or newer. Each archive contains the executable and its license, and the release provides SHA-256 checksums.

Build an executable with `just debug build`, `just observer build`, `just ingester build`, or `just server build`. Each recipe copies its optimized executable into that package's `bin/` directory. The Cargo packages declare their required Rust versions. Install dashboard dependencies with `just ui setup` and build the bundle with `just ui build`.

# Quick Start

```sh
just --list --list-submodules
just debug run --version
just debug run-ai session replay session.jsonl
just test
```

With [devhost](https://github.com/alexgorbatchev/devhost) configured, `just start` runs the dashboard and daemons behind local HTTPS. Use `just status` to locate the current checkout's stack and `just stop` to stop it.

Run `just <module> check` for a Rust package's strict formatting, Clippy, tests, and coverage gate, or `just check` for the workspace. `just ui test-e2e` builds the native daemons and exercises the dashboard in Chromium.

# Run in Containers

Build both images from the repository root.

```sh
docker build --file Dockerfile.backend --tag agent-status-backend .
docker build --file Dockerfile.dashboard --tag agent-status-dashboard .
```

The backend starts the ingester before the read-only API server. Mount a named volume at `/data` to keep the SQLite database and ingest credentials across container replacements. If you use a bind mount, make the directory writable by UID and GID `10001`.

Set `AGENT_STATUS_TOKEN` to a private ingester operator token. `AGENT_STATUS_INGESTER_TOKEN` defaults to that token and must match it when set. The API forwards this credential internally for writes and token management. The API expects an authenticated reverse proxy by default. For direct API clients, `AGENT_STATUS_SERVER_TOKEN` enables separate client bearer authentication. Set optional provider keys as described in the [ingester guide](packages/agent-ingester/README.md).

To keep all history, set `AGENT_STATUS_RETENTION_MODE=archival`. The default, `observation`, deletes telemetry after 48 hours and idle agents after 30 days. The database remembers `archival` if the variable is later missing. Explicitly setting `observation` on an archive permanently deletes its old history within an hour, so back up `/data` first.

An archive can also take in the sessions from before you installed Agent Status. Start each observer with `--backfill` or `AGENT_STATUS_BACKFILL=1`. It imports everything stored on that machine in the background and resumes after interruptions.

For a local run, bind the ports to loopback and set `AGENT_STATUS_TOKEN` in your shell before starting the backend.

```sh
export AGENT_STATUS_TOKEN="$(openssl rand -hex 32)"
docker run --rm -d --name agent-status-backend \
  --env AGENT_STATUS_TOKEN --env AGENT_STATUS_NO_SUMMARIZE=1 \
  --mount type=volume,source=agent-status-data,target=/data \
  -p 127.0.0.1:4501:4501 -p 127.0.0.1:4502:4502 agent-status-backend
docker run --rm -d --name agent-status-dashboard \
  -p 127.0.0.1:3000:8080 agent-status-dashboard
curl --fail http://127.0.0.1:4501/healthz
curl --fail http://127.0.0.1:4502/api/v1/status
```

Open [the local dashboard](http://localhost:3000) and use the Tokens button to issue a credential for each observer. For a deployment, keep the container ports private and route requests through a TLS reverse proxy.

| Host | Request paths | Target |
| :--- | :--- | :--- |
| Authenticated dashboard | `/api/*`, `/ws/*` | Backend API on port 4502 |
| Authenticated dashboard | All other paths | Dashboard on port 8080 |
| Public observer ingress | Exactly `/ws/ingest` and `/healthz` | Backend ingester on port 4501 |

Preserve the dashboard host header, support WebSocket upgrades, and stream SSE responses. The HTTPS dashboard uses its own origin for API requests. Reject every other path on the public ingest host, including the ingester's internal API. Configure observers with the public `wss://` ingress URL and their issued tokens.

The backend health check probes both HTTP services. To change their listen addresses and health-check targets, set `AGENT_STATUS_INGESTER_ADDR` or `AGENT_STATUS_SERVER_ADDR`.

# Operational References

Each bare `skill` command prints an installation pointer. Run `<cli> skill install <dir>` to use Git to fetch the guide and its companion files into `<dir>/<cli>`. The usage documents live at these repository-root paths:

- [Agent Debug](skills/agent-debug/SKILL.md)
- [Agent Observer](skills/agent-observer/SKILL.md)
- [Agent Ingester](skills/agent-ingester/SKILL.md)
- [Agent Server](skills/agent-server/SKILL.md)

Read the selected package's guide and skill before configuring live services.

# License

[MIT](LICENSE), copyright 2026 Alex Gorbatchev.
