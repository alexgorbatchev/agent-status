//! Stored sessions reach a real ingester's archive once, and never look live there.
use agent_common::types::*;
use agent_ingester::runtime::{Daemon, Schedule};
use agent_observer::{backfill, runtime, shipper};
use agent_parser::{DiscoverOptions, Harness};
use agent_status_store::read;
use agent_watcher::scanner::{ProcessMeta, ProcessSnapshot};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{task::JoinHandle, time::timeout};
use tokio_util::sync::CancellationToken;

struct Ingester {
    cancel: CancellationToken,
    task: JoinHandle<Result<(), agent_ingester::runtime::Error>>,
    addr: String,
    database: PathBuf,
}

impl Ingester {
    async fn start(root: &Path, name: &str, addr: &str, mode: Retention) -> Self {
        let database = root.join(format!("{name}.db"));
        let socket = root.join(format!("{name}.sock"));
        let agent_ingester::cli::Action::Serve(options) = agent_ingester::cli::parse_with_env(
            [
                "agent-ingester",
                "--addr",
                addr,
                "--no-summarize",
                "--db",
                database.to_str().unwrap(),
                "--notify-sock",
                socket.to_str().unwrap(),
                "--token",
                "local",
                "--retention-mode",
                mode.as_str(),
                "--archival-event-retention",
                "0",
            ],
            cli_command_kit::Mode::Agent,
            &mut Vec::new(),
            |_| None,
            agent_ingester::config::Paths::new(None),
        )
        .unwrap() else {
            panic!("expected daemon options")
        };
        let daemon = Daemon::bind(*options).await.unwrap();
        let addr = daemon.address().to_string();
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let task = tokio::spawn(async move { daemon.run(&stop, Schedule::default()).await });
        Self {
            cancel,
            task,
            addr,
            database,
        }
    }

    fn url(&self) -> String {
        format!("ws://{}/ws/ingest", self.addr)
    }

    fn db(&self) -> Connection {
        agent_status_store::open_reader(&self.database).unwrap()
    }

    fn events(&self) -> i64 {
        self.db()
            .query_row("SELECT COUNT(*) FROM telemetry_events", [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    async fn stop(self) {
        self.cancel.cancel();
        timeout(Duration::from_secs(10), self.task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
}

async fn eventually(what: &str, mut condition: impl FnMut() -> bool) {
    timeout(Duration::from_secs(20), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out: {what}"));
}

fn file(home: &Path, path: &str, contents: impl AsRef<[u8]>) {
    let path = home.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

fn root() -> (tempfile::TempDir, PathBuf) {
    std::fs::create_dir_all(".tmp").unwrap();
    // Unix socket paths are short, so this cannot be below the package.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    (dir, path)
}

/// One minimal session of every format, two more from an archive, and a subagent.
fn every_format(home: &Path) {
    file(
        home,
        ".claude/projects/work/claude.jsonl",
        r#"{"type":"user","uuid":"u1","sessionId":"claude","cwd":"/work","timestamp":"2026-01-01T00:00:00Z","message":{"role":"user","content":"claude prompt"}}
{"type":"assistant","uuid":"a1","sessionId":"claude","timestamp":"2026-01-01T00:00:01Z","message":{"id":"m","role":"assistant","content":[{"type":"text","text":"answer"}],"usage":{"input_tokens":5,"output_tokens":2}}}
"#,
    );
    file(
        home,
        ".claude/projects/work/claude/subagents/agent-kid.jsonl",
        r#"{"type":"user","uuid":"k1","sessionId":"claude","agentId":"kid","isSidechain":true,"timestamp":"2026-01-01T00:00:01Z","message":{"role":"user","content":"child task"}}
"#,
    );
    file(
        home,
        ".claude/projects/work/claude/subagents/agent-kid.meta.json",
        r#"{"agentType":"general"}"#,
    );
    file(
        home,
        ".pi/agent/sessions/work/pi.jsonl",
        r#"{"type":"session","id":"pi","timestamp":"2026-01-01T00:00:00Z","cwd":"/work"}
{"type":"message","id":"e1","timestamp":"2026-01-01T00:00:00Z","message":{"role":"user","content":[{"type":"text","text":"pi prompt"}]}}
"#,
    );
    let codex = |id: &str| {
        format!(
            r#"{{"type":"session_meta","timestamp":"2026-01-01T00:00:00Z","payload":{{"id":"{id}","cwd":"/work","timestamp":"2026-01-01T00:00:00Z","history_mode":"paginated"}}}}
{{"type":"event_msg","timestamp":"2026-01-01T00:00:01Z","payload":{{"type":"task_started"}}}}
{{"type":"event_msg","timestamp":"2026-01-01T00:00:01Z","payload":{{"type":"item_completed","item":{{"type":"UserMessage","id":"i1","content":[{{"type":"text","text":"codex prompt"}}]}}}}}}
{{"type":"response_item","timestamp":"2026-01-01T00:00:02Z","payload":{{"type":"message","role":"assistant","content":[{{"type":"output_text","text":"done"}}]}}}}
"#
        )
    };
    let current = "0199c0de-1111-7222-8333-444455556666";
    let archived = "0199c0de-1111-7222-8333-444455557777";
    file(
        home,
        &format!(".codex/sessions/2026/01/01/rollout-2026-01-01T00-00-00-{current}.jsonl"),
        codex(current),
    );
    file(
        home,
        &format!(".codex/archived_sessions/rollout-2026-01-01T00-00-00-{archived}.jsonl.zst"),
        zstd::encode_all(codex(archived).as_bytes(), 1).unwrap(),
    );
    file(
        home,
        ".gemini/antigravity-cli/brain/agy/.system_generated/logs/transcript.jsonl",
        r#"{"step_index":0,"type":"USER_INPUT","source":"USER_EXPLICIT","created_at":"2026-01-01T00:00:00Z","content":"agy prompt"}
"#,
    );
    file(
        home,
        ".cursor/projects/work/agent-transcripts/cursor/cursor.jsonl",
        r#"{"role":"user","message":{"content":[{"type":"text","text":"cursor prompt"}]}}
"#,
    );
    file(
        home,
        ".gemini/tmp/project/chats/session-main.jsonl",
        r#"{"sessionId":"gemini","projectHash":"p","messages":[{"id":"1","type":"user","timestamp":"2026-01-01T00:00:00Z","content":"gemini prompt"}]}
"#,
    );
    file(
        home,
        ".copilot/session-state/copilot/events.jsonl",
        r#"{"type":"session.start","timestamp":"2026-01-01T00:00:00Z","data":{"context":{"cwd":"/work"}}}
{"id":"u","type":"user.message","data":{"content":"copilot prompt"}}
"#,
    );
    file(
        home,
        ".grok/sessions/work/one/summary.json",
        r#"{"info":{"id":"grok","cwd":"/work"}}"#,
    );
    file(
        home,
        ".grok/sessions/work/one/chat_history.jsonl",
        r#"{"type":"user","prompt_index":1,"content":"grok prompt"}
"#,
    );
    file(
        home,
        ".dsh/sessions/work/dsh/session.jsonl",
        r#"{"type":"session","id":"dsh","createdAt":1000,"cwd":"/work"}
{"type":"user/message","time":1300,"data":{"source":{"kind":"user"},"content":[{"type":"text","text":"dsh prompt"}]}}
"#,
    );
    file(
        home,
        "agents/agent-demo/sessions/muse.jsonl",
        r#"{"type":"session_header","session_id":"muse"}
{"type":"item","source":"runtime.chats","created_at":"2026-01-01T00:00:00Z","item":{"type":"message","role":"user","text":"muse prompt"}}
"#,
    );
    file(home, "sand-data/search-index.db", "");
    Connection::open(home.join("sand-data/search-index.db"))
        .unwrap()
        .execute_batch("CREATE TABLE messages(id TEXT,agent_id TEXT,role TEXT,body TEXT,timestamp_ms INTEGER,seq INTEGER);
            INSERT INTO messages VALUES('b','grokbot','user','grokbot prompt',102,1);")
        .unwrap();
    file(home, ".local/share/opencode/opencode.db", "");
    Connection::open(home.join(".local/share/opencode/opencode.db"))
        .unwrap()
        .execute_batch(r#"CREATE TABLE session(id TEXT,directory TEXT,parent_id TEXT,title TEXT,time_created INTEGER,time_updated INTEGER);
            INSERT INTO session VALUES('opencode','/work',NULL,'title',1,2);
            CREATE TABLE message(id TEXT,session_id TEXT,time_created INTEGER,time_updated INTEGER,data TEXT);
            CREATE TABLE part(id TEXT,message_id TEXT,session_id TEXT,time_created INTEGER,time_updated INTEGER,data TEXT);
            INSERT INTO message VALUES('u','opencode',2,2,'{"role":"user"}');
            INSERT INTO part VALUES('2','u','opencode',2,2,'{"type":"text","text":"opencode prompt"}');"#)
        .unwrap();
    file(home, ".t3/userdata/statev2.sqlite", "");
    Connection::open(home.join(".t3/userdata/statev2.sqlite"))
        .unwrap()
        .execute_batch(r#"CREATE TABLE projection_projects(project_id TEXT PRIMARY KEY,workspace_root TEXT);
            INSERT INTO projection_projects VALUES('project','/work');
            CREATE TABLE orchestration_v2_projection_threads(thread_id TEXT PRIMARY KEY,project_id TEXT,title TEXT,created_at TEXT,updated_at TEXT,archived_at TEXT,deleted_at TEXT,payload_json TEXT);
            CREATE TABLE orchestration_v2_projection_messages(message_id TEXT PRIMARY KEY,thread_id TEXT,role TEXT,created_at TEXT,payload_json TEXT);
            CREATE TABLE orchestration_v2_projection_turn_items(turn_item_id TEXT PRIMARY KEY,thread_id TEXT,run_id TEXT,ordinal INTEGER,payload_json TEXT);
            INSERT INTO orchestration_v2_projection_threads VALUES('t3','project','Demo','2026-01-01T00:00:00Z','2026-01-01T00:00:01Z',NULL,NULL,'{}');
            INSERT INTO orchestration_v2_projection_turn_items VALUES('i','t3','run',1,'{"id":"i","type":"user_message","messageId":"m","text":"t3-code prompt","inputIntent":"turn_start","startedAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:01Z"}');"#)
        .unwrap();
}

/// Everything below `path` with its contents.
fn contents(path: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(path).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(contents(&path));
        } else {
            found.insert(path.clone(), std::fs::read(path).unwrap());
        }
    }
    found
}

/// Runs the real daemon until it logs `until`, and returns its log.
async fn run_daemon(home: &Path, state: &Path, ingester: &Ingester, until: &str) -> String {
    let log = state.join("observer.log");
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_agent-observer"));
    command
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", home)
        .env("XDG_CACHE_HOME", state.join("cache"))
        .env("AGENT_STATUS_LOG_TO_DISK", "false")
        .env("AGENT", "1")
        .args(["--backfill", "--token", "local", "--ingester-url"])
        .arg(ingester.url())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&log).unwrap())
        .kill_on_drop(true);
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    let mut child = command.spawn().unwrap();
    let text = || std::fs::read_to_string(&log).unwrap_or_default();
    let finished = timeout(Duration::from_secs(20), async {
        while !text().contains(until) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    assert!(finished.await.is_ok(), "{}", text());
    let pid = child.id().unwrap().to_string();
    assert!(
        std::process::Command::new("kill")
            .args(["-TERM", &pid])
            .status()
            .unwrap()
            .success()
    );
    let status = timeout(Duration::from_secs(10), child.wait())
        .await
        .unwrap();
    assert!(status.unwrap().success());
    text()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_daemon_imports_a_session_of_every_format_and_skips_it_the_next_time() {
    let (_dir, root) = root();
    let home = root.join("home");
    every_format(&home);
    // The subagent changed last.
    let subagent = home.join(".claude/projects/work/claude/subagents/agent-kid.jsonl");
    std::fs::File::options()
        .append(true)
        .open(subagent)
        .unwrap()
        .set_modified(std::time::SystemTime::now() + Duration::from_secs(5))
        .unwrap();
    let ingester = Ingester::start(&root, "all", "127.0.0.1:0", Retention::Archival).await;
    let before = contents(&home);
    let log = run_daemon(&home, &root, &ingester, "backfill_finished").await;
    assert!(log.contains("imported=15"), "{log}");
    assert!(log.contains("failed=0"), "{log}");
    assert!(log.contains("unreadable_locations=0"), "{log}");
    assert!(!log.contains(" prompt"), "the log has no content: {log}");
    assert_eq!(contents(&home), before, "agent storage is unchanged");

    let db = ingester.db();
    let now = 1_800_000_000_000;
    let agents = read::agents(&db, &Default::default(), now).unwrap();
    let mut found = BTreeMap::<String, usize>::new();
    for agent in &agents {
        let harness = agent.harness.as_str();
        *found.entry(harness.into()).or_default() += 1;
        assert_eq!(agent.activity.lifecycle, LifecycleState::Exited);
        assert_eq!(agent.activity.current_run, None);
        assert_eq!(
            agent.id,
            format!("{}:{harness}:{}", agent.environment.id, agent.session_id)
        );
        let events = read::events(&db, &agent.id, 100, 0, None, now).unwrap();
        let name = if harness == "antigravity-cli" {
            "agy"
        } else {
            harness
        };
        let name = if harness == "claude-code" {
            "claude"
        } else {
            name
        };
        assert!(
            events
                .iter()
                .any(|event| event.data.content.as_deref() == Some(&format!("{name} prompt"))),
            "{harness}: {events:?}"
        );
    }
    assert_eq!(found.len(), Harness::ALL.len(), "{found:?}");
    assert_eq!(found["codex"], 2);
    assert_eq!(agents.len(), 14);
    let claude = agents.iter().find(|a| a.session_id == "claude").unwrap();
    assert_eq!(claude.activity.subagent_count, 1);
    assert_eq!(claude.activity.usage.input, 5);
    assert_eq!(claude.project.name, "work");
    let cursor = agents.iter().find(|a| a.session_id == "cursor").unwrap();
    assert_eq!(cursor.project.name, "Unknown project");
    let live = read::AgentFilter {
        live_since: Some(0),
        ..Default::default()
    };
    assert!(read::agents(&db, &live, now).unwrap().is_empty());

    // Subagents follow their sessions, which decide what the dashboard says about them.
    let kinds: Vec<_> = read::events(&db, &claude.id, 100, 0, None, now)
        .unwrap()
        .into_iter()
        .rev()
        .map(|event| event.subagent_id)
        .collect();
    assert_eq!(kinds[..2], [None, None]);
    assert!(kinds[2].is_some());

    let events = ingester.events();
    file(
        &home,
        ".pi/agent/sessions/work/new.jsonl",
        r#"{"type":"session","id":"new","timestamp":"2026-01-01T00:00:00Z","cwd":"/work"}
{"type":"message","id":"e1","timestamp":"2026-01-01T00:00:00Z","message":{"role":"user","content":[{"type":"text","text":"new"}]}}
"#,
    );
    let log = run_daemon(&home, &root, &ingester, "backfill_finished").await;
    assert!(log.contains("skipped=15"), "{log}");
    assert!(log.contains("imported=1"), "{log}");
    assert_eq!(ingester.events(), events + 1);
    ingester.stop().await;
}

/// An in-process observer that sees no processes unless told, and finds Pi sessions below `home`.
struct Observer {
    cancel: CancellationToken,
    /// A failed test must not wait for an import that nobody stops.
    _guard: tokio_util::sync::DropGuard,
    task: JoinHandle<Result<(), runtime::Error>>,
}

impl Observer {
    fn start(root: &Path, ingester: &Ingester, processes: Vec<ProcessMeta>) -> Self {
        Self::start_with(root, &ingester.url(), processes, Harness::Pi)
    }

    fn start_with(root: &Path, url: &str, processes: Vec<ProcessMeta>, harness: Harness) -> Self {
        let home = root.join("home");
        let watcher = agent_watcher::Config {
            harnesses: vec![agent_watcher::Harness::Pi],
            scan_interval: Duration::from_millis(10),
            cursor_flush_interval: Duration::from_millis(5),
            pi_sessions_dir: home.join(".pi/agent/sessions"),
            cursor_path: root.join("cursors.json"),
            session_state_path: root.join("sessions.json"),
            process_snapshot_provider: Arc::new(move |_: &CancellationToken| {
                Ok(ProcessSnapshot::from_processes(processes.clone()))
            }),
            ..Default::default()
        };
        let mut config = shipper::Config::new(
            url.parse().unwrap(),
            EnvironmentInfo {
                id: "env".into(),
                platform: "linux".into(),
                ..Default::default()
            },
        );
        config.bearer_token = "local".into();
        config.initial_backoff = Duration::from_millis(10);
        config.max_backoff = Duration::from_millis(50);
        let options = backfill::Options {
            discover: Arc::new(move |is_cancelled| {
                agent_parser::discover_archive(
                    &DiscoverOptions {
                        home: home.clone(),
                        harnesses: vec![harness],
                    },
                    is_cancelled,
                )
            }),
            progress_path: root.join("progress.json"),
        };
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        Self {
            _guard: cancel.clone().drop_guard(),
            cancel,
            task: tokio::spawn(
                async move { runtime::run(&stop, watcher, config, Some(options)).await },
            ),
        }
    }

    async fn stop(self) {
        self.cancel.cancel();
        timeout(Duration::from_secs(10), self.task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
}

fn imported(root: &Path) -> usize {
    std::fs::read(root.join("progress.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .map_or(0, |progress| {
            progress["sessions"].as_object().unwrap().len()
        })
}

fn pi_session(home: &Path, id: &str, messages: usize) {
    let mut lines = vec![
        json!({"type":"session","id":id,"version":3,"cwd":home,"timestamp":"2026-01-01T00:00:00Z"}),
    ];
    lines.extend((0..messages).map(|index| {
        json!({"type":"message","id":format!("m{index}"),"timestamp":format!("2026-01-01T00:{:02}:{:02}Z", index / 60 % 60, index % 60),
            "message":{"role":"assistant","stopReason":"stop","content":[{"type":"text","text":format!("answer {index}")}],
            "usage":{"input":1,"output":1,"totalTokens":2}}})
    }));
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    file(home, &format!(".pi/agent/sessions/work/{id}.jsonl"), text);
}

type History = Vec<(String, i64, EventData)>;

/// Every stored session with its history, without what depends on when it was stored.
fn stored(ingester: &Ingester) -> Vec<(AgentState, History)> {
    let db = ingester.db();
    let mut agents = read::agents(&db, &Default::default(), 0).unwrap();
    agents.sort_by(|a, b| a.id.cmp(&b.id));
    agents
        .into_iter()
        .map(|mut agent| {
            agent.environment = Default::default();
            let events = read::events(&db, &agent.id, 1000, 0, None, 0)
                .unwrap()
                .into_iter()
                .map(|event| (event.event_type, event.timestamp, event.data))
                .collect();
            (agent, events)
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_import_survives_an_ingester_outage_and_an_observer_restart_without_a_trace() {
    const SESSIONS: usize = 12;
    let (_dir, root) = root();
    for index in 0..SESSIONS {
        pi_session(&root.join("home"), &format!("s{index}"), 350);
    }
    let whole = Ingester::start(&root, "whole", "127.0.0.1:0", Retention::Archival).await;
    let observer = Observer::start(&root, &whole, vec![]);
    eventually("the whole import", || imported(&root) == SESSIONS).await;
    observer.stop().await;
    let expected = stored(&whole);
    assert_eq!(expected.len(), SESSIONS);
    let events = whole.events();
    assert!(events >= 350 * SESSIONS as i64);
    whole.stop().await;

    // The progress of one database says nothing about another.
    let ingester = Ingester::start(&root, "parts", "127.0.0.1:0", Retention::Archival).await;
    let observer = Observer::start(&root, &ingester, vec![]);
    eventually("the first events", || ingester.events() > 0).await;
    let addr = ingester.addr.clone();
    ingester.stop().await;
    let ingester = Ingester::start(&root, "parts", &addr, Retention::Archival).await;
    let resumed = ingester.events();
    assert!(resumed < events, "the outage interrupted the import");
    eventually("events after the outage", || ingester.events() > resumed).await;
    observer.stop().await;
    let interrupted = ingester.events();
    assert!(interrupted < events, "the restart interrupted the import");
    let observer = Observer::start(&root, &ingester, vec![]);
    eventually("the resumed import", || imported(&root) == SESSIONS).await;
    observer.stop().await;
    assert_eq!(ingester.events(), events);
    assert!(stored(&ingester) == expected, "the history is the same");
    ingester.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_session_that_runs_during_the_import_is_live_and_stored_once() {
    let (_dir, root) = root();
    let home = root.join("home");
    pi_session(&home, "running", 5);
    let ingester = Ingester::start(&root, "live", "127.0.0.1:0", Retention::Archival).await;
    let process = ProcessMeta {
        pid: 42,
        name: "pi".into(),
        alive: true,
        cwd: home.clone(),
        ..Default::default()
    };
    let observer = Observer::start(&root, &ingester, vec![process]);
    let agent = || read::agent(&ingester.db(), "env:pi:running", 0).ok();
    eventually("both read the session", || {
        imported(&root) == 1
            && agent().is_some_and(|agent| agent.activity.lifecycle == LifecycleState::Running)
    })
    .await;
    // The live reader is done once a later message arrives.
    let path = home.join(".pi/agent/sessions/work/running.jsonl");
    let mut text = std::fs::read_to_string(&path).unwrap();
    text += &format!(
        "{}\n",
        json!({"type":"message","id":"last","timestamp":"2026-01-01T01:00:00Z",
        "message":{"role":"user","content":[{"type":"text","text":"last"}]}})
    );
    std::fs::write(&path, text).unwrap();
    eventually("the last prompt", || {
        agent().is_some_and(|agent| agent.activity.activity == ActivityState::Busy)
    })
    .await;
    observer.stop().await;
    let agent = agent().unwrap();
    assert_eq!(agent.activity.usage.total, 10);
    let ids: i64 = ingester
        .db()
        .query_row(
            "SELECT COUNT(*) FROM telemetry_events WHERE event_type='turn_end'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(ids, 5);
    ingester.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_observing_ingester_gets_no_import_until_it_becomes_an_archive() {
    let (_dir, root) = root();
    pi_session(&root.join("home"), "stored", 3);
    let ingester = Ingester::start(&root, "mode", "127.0.0.1:0", Retention::Observation).await;
    let observer = Observer::start(&root, &ingester, vec![]);
    let is_connected =
        |ingester: &Ingester| !read::environments(&ingester.db(), 0).unwrap().is_empty();
    eventually("the observer connects", || is_connected(&ingester)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(ingester.events(), 0);
    assert!(!observer.task.is_finished(), "live observation continues");
    let addr = ingester.addr.clone();
    ingester.stop().await;
    let ingester = Ingester::start(&root, "mode", &addr, Retention::Archival).await;
    eventually("the import", || imported(&root) == 1).await;
    assert_eq!(ingester.events(), 3);
    observer.stop().await;
    ingester.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_daemon_says_why_it_does_not_import_into_an_observing_ingester() {
    let (_dir, root) = root();
    let home = root.join("home");
    pi_session(&home, "stored", 3);
    let ingester = Ingester::start(&root, "refused", "127.0.0.1:0", Retention::Observation).await;
    let log = run_daemon(&home, &root, &ingester, "backfill_refused").await;
    assert!(log.contains("level=ERROR"), "{log}");
    assert!(log.contains("--retention-mode archival"), "{log}");
    assert!(log.contains("observer_shutting_down"), "{log}");
    assert_eq!(ingester.events(), 0);
    ingester.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn waiting_for_the_ingester_does_not_hold_the_database_of_a_running_application() {
    let (_dir, root) = root();
    let home = root.join("home");
    every_format(&home);
    let app = Connection::open(home.join(".t3/userdata/statev2.sqlite")).unwrap();
    app.execute_batch(
        r#"PRAGMA journal_mode=WAL;
        WITH RECURSIVE n(i) AS (SELECT 2 UNION ALL SELECT i+1 FROM n WHERE i<1000)
        INSERT INTO orchestration_v2_projection_turn_items SELECT 'i'||i,'t3','run',i,
        json_object('id','i'||i,'type','reasoning','text','thought '||i,'startedAt','2026-01-01T00:00:00Z','updatedAt','2026-01-01T00:00:01Z') FROM n;"#,
    )
    .unwrap();
    // An ingester that accepts the import and then stops answering.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws/ingest", listener.local_addr().unwrap());
    let observer = Observer::start_with(&root, &url, vec![], Harness::T3Code);
    let (stream, _) = listener.accept().await.unwrap();
    #[allow(clippy::result_large_err)]
    let mut socket = tokio_tungstenite::accept_hdr_async(
        stream,
        |_: &tokio_tungstenite::tungstenite::handshake::server::Request,
         mut response: tokio_tungstenite::tungstenite::handshake::server::Response| {
            let headers = response.headers_mut();
            headers.insert(Retention::HEADER, "archival".parse().unwrap());
            headers.insert(Retention::DATABASE_HEADER, "database".parse().unwrap());
            Ok(response)
        },
    )
    .await
    .unwrap();
    let mut batches = 0;
    while batches < 4 {
        let message = futures_util::StreamExt::next(&mut socket)
            .await
            .unwrap()
            .unwrap();
        batches += usize::from(
            message
                .to_text()
                .is_ok_and(|text| text.contains("isHistorical")),
        );
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    app.execute_batch("CREATE TABLE later(value)").unwrap();
    let is_busy: bool = app
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))
        .unwrap();
    assert!(!is_busy, "the application can shrink its log");
    observer.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn backfill_strips_inline_base64_images_before_shipping() {
    let (_dir, root) = root();
    let home = root.join("home");
    let fake_b64 = "q6ur".repeat(2048);
    file(
        &home,
        ".pi/agent/sessions/work/img.jsonl",
        format!(
            "{}\n{}\n",
            json!({"type":"session","id":"img","version":3,"cwd":"/work","timestamp":"2026-01-01T00:00:00Z"}),
            json!({"type":"message","id":"m1","timestamp":"2026-01-01T00:00:01Z","message":{"role":"user","content":[{"type":"text","text":"look"},{"type":"image","mimeType":"image/png","data":fake_b64}]}})
        ),
    );
    let ingester = Ingester::start(&root, "img", "127.0.0.1:0", Retention::Archival).await;
    let log = run_daemon(&home, &root, &ingester, "backfill_finished").await;
    assert!(log.contains("imported=1"), "{log}");

    let db = ingester.db();
    let agents = read::agents(&db, &Default::default(), 1_800_000_000_000).unwrap();
    assert_eq!(agents.len(), 1);
    let events = read::events(&db, &agents[0].id, 10, 0, None, 1_800_000_000_000).unwrap();
    let img_event = events
        .iter()
        .find(|event| !event.data.images.is_empty())
        .expect("image metadata preserved");
    assert!(img_event.data.images[0].data.is_empty());
    assert_eq!(img_event.data.images[0].media_type, "image/png");
    assert_eq!(
        img_event.data.native.as_ref().unwrap()["strippedImages"][0]["byteSize"],
        2048 * 3
    );
    ingester.stop().await;
}
