---
name: agent-debug
description: Use when replaying, validating, viewing, or auditing Agent Status sessions with agent-debug.
author: alexgorbatchev
metadata:
  created_on: 2026-10-14 15:01
  last_modified: 2026-12-16 05:43
  status: current
---

Use `AGENT=1` for compact results and `--json` for structured output where available. Read
[configuration](references/setup.md) for session discovery paths, database search order, remote
reads, summarization providers and logging variables.

## Workflow

```sh
AGENT=1 agent-debug session replay session.jsonl --json
AGENT=1 agent-debug session validate session.jsonl --json
AGENT=1 agent-debug session replay session.jsonl --export-db replay.db --diff
AGENT=1 agent-debug db inspect session --db replay.db --json
AGENT=1 agent-debug event list session --db replay.db --asc --limit 0 --json
```

Prefer a file path or exact session ID; partial filename matches resolve only when unique. For a
multi-session OpenCode database, pass `--session-id`. Replay accepts an unterminated transcript
(recording failed checks); validation requires termination. Default replay synthesizes missing
lifecycle boundaries; strict mode keeps native ones.

Results go to stdout, diagnostics to stderr. Success exits 0; parsing, validation, cancellation,
I/O, runtime and output failures exit 1. JSON durations are nanoseconds; timestamps are milliseconds
unless a field formats UTC text. Database comparisons are read-only, but `--export-db` writes and may
leave partial committed state after a failure. Only `--summarize` sends transcript-derived input to
the configured providers.

## Options

Bool `--debug[=true|false]`, default false, works anywhere and writes diagnostic logs to stderr.
`--help` / `-h` is a bool, default false, on every command; root `--version` / `-V`, bool, default
false, prints the raw version. Boolean flags accept a bare flag as true or `--flag=true|false`; their
default is false unless stated. `--harness`, `--session-id`, `--cwd`, `--env`, `--until-event`,
`--export-db`, `--db`, `--type`, `--subagent-id` and `--server-url` are string options.
`agent-debug` alone, and any bare group, prints its command tree.

## Sessions

`agent-debug session list <file-or-database>` lists every session in an OpenCode database (ID, title,
directory, creation time, cost, token total).

`agent-debug session replay <file-or-session-id>` replays through offline ingestion and verifies
server read projections:

- `--harness <claude-code|pi|codex|opencode|agy>`, string, default empty for auto detection.
- `--session-id <string>`, default empty; select an OpenCode session or override identity.
- `--cwd <path>`, string, default empty; override the working directory for Git resolution.
- `--env <string>`, default `debug`; replay environment label.
- `--json[=bool]`, default false; write the full result instead of the summary.
- `--strict-lifecycle[=bool]`, alias `--no-synthetic-lifecycle`, default false; keep native boundaries.
- `--until-line <uint>`, default 0 for all lines; stop after source line N.
- `--until-event <string>`, default empty; stop after the first matching telemetry event.
- `--diff[=bool]`, default false; include state changes.
- `--stop-on-error[=bool]`, default false; stop at the first parse or ingestion failure.
- `--summarize[=bool]`, default false; enable configured live providers.
- `--export-db <path>`, string, default empty; write replayed telemetry to SQLite.
- `--db <path|auto>`, string, default empty; compare against persisted monitoring state.

`agent-debug session validate <file-or-session-id>` checks harness detection, framing, lifecycle
termination, nonnegative usage/pricing and read queries, writing the report before failing. It takes
replay's `--harness`, `--session-id`, `--cwd`, `--env`, `--json` and `--strict-lifecycle` /
`--no-synthetic-lifecycle`; `--db <path|auto>`, default empty, adds a database discrepancy check.

`agent-debug session view <file-or-session-id>` renders replayed state as a card, compact record or
JSON; it takes replay's `--harness`, `--session-id`, `--cwd`, `--env`, `--json`, `--until-line` and
`--until-event`.

## Fleet, events and database

`agent-debug fleet inspect [file-or-database-or-session-id]...` groups replayed transcripts and
persisted agents by project and worktree; JSON is an array of agents. It takes replay's `--harness`,
`--cwd`, `--env`, `--json`; `--db <path|auto>` defaults to `auto` and is read when no targets are
given. `.db` targets load persisted agents; transcript targets are replayed.

`agent-debug event list <session-id>` reads telemetry matching full or partial identifiers:

- `--db <path|auto>`, string, default `auto`.
- `--limit <int64>`, default 20; 0 means unlimited.
- `--type <CSV>`, string, default empty; select event types.
- `--subagent-id <string>`, default empty; filter one subagent.
- `--include-subagents[=bool]`, default true.
- `--desc[=bool]`, default true; newest first.
- `--asc[=bool]`, default false; oldest first, overriding `--desc`.
- `--json[=bool]`, default false; array with typed payloads and summaries.

`agent-debug event inspect <id>` reads one event by positive integer ID (absent ID fails);
`agent-debug db inspect <session-id>` reads an agent, its runs, event count and time window by exact
session or agent ID. Both take `--db <path|auto>`, default `auto`, and `--json[=bool]`, default
false. Comparisons count only active runs.

## Processes and agents

`agent-debug scanner audit` pairs live processes with session headers and reports paired and orphan
rows; `agent-debug scanner list` and `agent-debug process list` run the same audit. Options:
`--harness <claude|pi|codex|opencode|agy>`, string, default empty for all; `--cwd <path>`, string,
default empty, matches that directory and descendants; `--json[=bool]`, default false. Corrupt files
produce stderr diagnostics without failing; directory and database errors fail.

`agent-debug agent list` writes headerless TSV: PID, harness, session ID, hostname, working
directory, title, for running agents. Without options it scans local sessions. `--db <path>`, string,
reads local monitoring state instead and excludes `--all`. `--all[=bool]`, default false, queries
agent-server for every monitored machine; `--server-url <HTTP(S) URL>`, string, needs `--all=true`.

`agent-debug agent usage <agent-id>` queries agent-server for skill, command and MCP observations.
`--server-url <HTTP(S) URL>`, string, overrides the server URL; `--json[=bool]`, default false,
writes the full report. One attempt, no redirects, ten-second deadline.

## Generated commands

`agent-debug skill` prints the Skills CLI install command and skill URL;
`agent-debug skill install <dir>` fetches this skill and its references with Git into
`<dir>/agent-debug`, refusing an existing one. `agent-debug help [command...]` prints command help.
`agent-debug completion bash`, `agent-debug completion zsh`, `agent-debug completion fish` and
`agent-debug completion powershell` print a completion script.

## Contributing fixes

When you verify a bug in this tool or a mismatch between this skill and the tool, fix it in
<https://github.com/alexgorbatchev/agent-status> with a regression test that fails without the fix, and open a
pull request. Use a minimal sanitized reproduction; keep raw logs, transcripts, credentials, private
endpoints and caller data out of the pull request.
