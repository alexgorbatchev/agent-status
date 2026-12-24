//! Imported history: stored and counted like live telemetry, and never shown as live.
use agent_common::types::*;
use agent_ingester::{
    classifier::Config,
    ingestion::{Error, Ingestion},
};
use agent_status_store::read;
use rusqlite::Connection;

const SESSION: &str = "0199c0de-1111-7222-8333-444455556666";
const AGENT: &str = "env:codex:0199c0de-1111-7222-8333-444455556666";
const THREAD: &str = "env:t3-code:thread";
const START: i64 = 1_000_000;

fn ingester() -> Ingestion {
    let mut db = Connection::open_in_memory().unwrap();
    agent_status_store::schema::migrate(&mut db).unwrap();
    let mut ingest = Ingestion::from_connection(
        db,
        Config {
            summarize: true,
            ..Default::default()
        },
    );
    ingest
        .configure_retention(Some(Retention::Archival))
        .unwrap();
    ingest
        .classifier_mut()
        .pricing_mut()
        .merge_json(br#"{"local":{"input_cost_per_token":0.5}}"#)
        .unwrap();
    ingest
}

/// The live form of an event. `id` names its record; `run_started` has none.
fn live(event: &str, id: &str, at: i64) -> TelemetryFrame {
    TelemetryFrame {
        version: "1.0".into(),
        env_id: "env".into(),
        environment: EnvironmentInfo {
            id: "env".into(),
            platform: "linux".into(),
            ..Default::default()
        },
        agent_id: AGENT.into(),
        session_id: SESSION.into(),
        pid: 12,
        harness: HarnessType::Codex,
        event_type: event.into(),
        timestamp: START + at,
        source: (!id.is_empty()).then(|| EventSource {
            id: id.into(),
            ..Default::default()
        }),
        data: EventData {
            content: Some(format!("content {id}")),
            tool_name: (event == "tool_call").then(|| "shell".into()),
            usage: (event == "turn_end").then(|| TokenUsage {
                input: 10,
                ..Default::default()
            }),
            stop_reason: (event == "turn_end").then(|| "stop".into()),
            model: (event == "turn_end").then(|| "local".into()),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn stored(frame: TelemetryFrame) -> TelemetryFrame {
    TelemetryFrame {
        pid: 0,
        is_historical: true,
        ..frame
    }
}

/// A session with a finished turn, a subagent, and a turn that never ended.
fn session() -> Vec<TelemetryFrame> {
    let mut titled = live("title", "3", 300);
    titled.data.title = Some("Renamed".into());
    let mut subagent = live("turn_end", "4", 400);
    subagent.subagent_id = Some("child".into());
    let mut header = live("run_started", "", 100);
    header.data.title = Some("First".into());
    vec![
        header,
        live("turn_start", "1", 100),
        live("turn_end", "2", 200),
        titled,
        subagent,
        live("turn_start", "5", 500),
        live("tool_call", "6", 600),
    ]
}

/// Sends frames as a restarted observer does, numbering them from one.
fn send(ingest: &mut Ingestion, frames: Vec<TelemetryFrame>) -> agent_ingester::ingestion::Batch {
    ingest.hello(frames[0].environment.clone(), 0, 1).unwrap();
    let frames: Vec<_> = (1..)
        .zip(frames)
        .map(|(seq, frame)| TelemetryFrame { seq, ..frame })
        .collect();
    ingest.process_frames("env", &frames, START + 700).unwrap()
}

fn import(ingest: &mut Ingestion, frames: Vec<TelemetryFrame>) {
    let last = frames.len() as i64;
    let batch = send(ingest, frames.into_iter().map(stored).collect());
    assert_eq!(batch.up_to, last);
    assert!(batch.updates.is_empty(), "{:?}", batch.updates);
    assert!(batch.events.is_empty());
    assert!(batch.summaries.is_empty());
}

/// Imports into a session that dashboards show, which then need its new totals.
fn import_live(ingest: &mut Ingestion, frames: Vec<TelemetryFrame>) {
    let batch = send(ingest, frames.into_iter().map(stored).collect());
    assert_eq!(batch.updates.len(), 1);
    assert_eq!(batch.updates[0], agent(ingest, AGENT));
    assert!(batch.events.is_empty() && batch.summaries.is_empty());
}

fn agent(ingest: &Ingestion, id: &str) -> AgentState {
    read::agent(ingest.connection(), id, START).unwrap()
}

fn events(ingest: &Ingestion) -> Vec<TelemetryFrame> {
    read::events(ingest.connection(), AGENT, 100, 0, None, START).unwrap()
}

fn in_live_views(ingest: &mut Ingestion) -> bool {
    let now = START + 700;
    let filter = read::AgentFilter {
        live_since: read::live_since(now),
        ..Default::default()
    };
    let is_listed = !read::agents(ingest.connection(), &filter, now)
        .unwrap()
        .is_empty();
    let groups = read::projects(ingest.connection(), now).unwrap();
    assert_eq!(is_listed, !groups.is_empty());
    is_listed
}

#[test]
fn observation_mode_refuses_an_import_it_would_delete() {
    let mut ingest = ingester();
    ingest
        .configure_retention(Some(Retention::Observation))
        .unwrap();
    let mut frame = stored(live("turn_start", "1", 0));
    frame.seq = 1;
    assert!(matches!(
        ingest.process_frames("env", &[frame], START),
        Err(Error::Retention)
    ));
    assert!(read::agent(ingest.connection(), AGENT, START).is_err());
}

#[test]
fn an_unfinished_imported_session_is_complete_and_never_looks_live() {
    let mut ingest = ingester();
    import(&mut ingest, session());
    let check = |ingest: &mut Ingestion| {
        let agent = agent(ingest, AGENT);
        let activity = &agent.activity;
        assert_eq!(activity.lifecycle, LifecycleState::Exited);
        assert_eq!(activity.activity, ActivityState::Idle);
        assert_eq!(activity.current_run, None);
        assert_eq!(activity.has_unseen_completion, None);
        assert_eq!(activity.active_tool, None);
        assert_eq!(
            (activity.first_started_at, activity.updated_at),
            (START + 100, START + 600)
        );
        assert_eq!(activity.title, "Renamed");
        assert_eq!(activity.model.as_deref(), Some("local"));
        assert_eq!(activity.usage.input, 20);
        assert_eq!(activity.cost.as_ref().unwrap().total, 10.0);
        assert_eq!(activity.subagent_count, 1);
        // The header describes the session and is not one of its events.
        assert_eq!(events(ingest).len(), 6);
        assert!(!in_live_views(ingest));
    };
    check(&mut ingest);
    assert_eq!(ingest.classifier().next_deadline(), None);
    let batch = ingest.tick(START + 31 * 60 * 1000).unwrap();
    assert!(batch.updates.is_empty() && batch.summaries.is_empty());
    check(&mut ingest);
}

#[test]
fn an_interrupted_import_that_runs_again_stores_the_same_history() {
    let mut whole = ingester();
    import(&mut whole, session());
    for interruption in 1..=session().len() {
        let mut ingest = ingester();
        import(&mut ingest, session()[..interruption].to_vec());
        import(&mut ingest, session());
        import(&mut ingest, session());
        assert_eq!(agent(&ingest, AGENT), agent(&whole, AGENT));
        assert_eq!(events(&ingest), events(&whole));
    }
}

#[test]
fn a_running_session_that_was_imported_first_becomes_live_and_counts_once() {
    // Without the start, the observer continued from its saved position.
    for skip in [0, 1, 5] {
        let mut ingest = ingester();
        import(&mut ingest, session());
        let batch = send(&mut ingest, session().split_off(skip));
        assert_eq!(batch.updates.len(), 7 - skip);
        let running = agent(&ingest, AGENT);
        assert_eq!(running.activity.lifecycle, LifecycleState::Running);
        assert_eq!(running.activity.activity, ActivityState::Busy);
        assert_eq!(running.activity.active_tool.as_deref(), Some("shell"));
        assert_eq!(running.activity.current_run.as_ref().unwrap().pid, 12);
        assert_eq!(running.activity.usage.input, 20);
        assert_eq!(running.activity.cost.as_ref().unwrap().total, 10.0);
        assert!(in_live_views(&mut ingest));

        // Now these are ordinary duplicates, for the observer and for the import.
        let before = events(&ingest);
        let batch = send(&mut ingest, session().split_off(skip.max(1)));
        assert!(batch.updates.is_empty());
        import(&mut ingest, session());
        assert_eq!(agent(&ingest, AGENT), running);
        assert_eq!(events(&ingest), before);
        let sourced = before
            .iter()
            .filter(|event| event.event_type != "run_started");
        assert_eq!(sourced.count(), 6);
    }
}

#[test]
fn a_new_event_of_an_imported_session_makes_it_live() {
    let mut ingest = ingester();
    import(&mut ingest, session());
    send(&mut ingest, vec![live("turn_start", "7", 650)]);
    let running = agent(&ingest, AGENT);
    assert_eq!(running.activity.lifecycle, LifecycleState::Running);
    assert_eq!(running.activity.activity, ActivityState::Busy);
    assert!(in_live_views(&mut ingest));
}

#[test]
fn importing_the_start_of_a_running_session_leaves_its_live_state() {
    let mut ingest = ingester();
    send(&mut ingest, session().split_off(5));
    let before = agent(&ingest, AGENT);
    import_live(&mut ingest, session());
    let after = agent(&ingest, AGENT);
    assert_eq!(after.activity.usage.input, 20);
    assert_eq!(after.activity.first_started_at, START + 100);
    assert_eq!(after.activity.updated_at, before.activity.updated_at);
    assert_eq!(after.activity.current_run, before.activity.current_run);
    assert_eq!(after.activity.activity, ActivityState::Busy);
    assert_eq!(after.activity.active_tool, before.activity.active_tool);
    assert_eq!(events(&ingest).len(), 6);
    // Timers continue from memory and keep the imported totals.
    let batch = ingest.tick(START + 31 * 60 * 1000).unwrap();
    assert_eq!(batch.updates.len(), 1);
    let activity = &batch.updates[0].activity;
    assert_eq!(activity.usage.input, 20);
    assert_eq!(activity.title, "First");
    assert_eq!(activity.model.as_deref(), Some("local"));
    assert_eq!(activity.first_started_at, START + 100);
}

#[test]
fn a_live_thread_reports_new_totals_when_its_native_session_is_imported() {
    let threaded = || {
        let mut thread = live("usage", "t1", 200);
        thread.harness = HarnessType::T3Code;
        thread.session_id = "thread".into();
        thread.agent_id = THREAD.into();
        thread.data.model = Some("local".into());
        thread.data.usage = Some(TokenUsage {
            input: 10,
            ..Default::default()
        });
        thread.data.native_session = Some(NativeSession {
            harness: serde_json::from_value(serde_json::json!("codex")).unwrap(),
            session_id: SESSION.into(),
        });
        thread
    };
    let finished = || stored(live("turn_end", "2", 200));
    let mut ingest = ingester();
    send(&mut ingest, vec![threaded()]);
    let batch = send(&mut ingest, vec![finished()]);
    assert_eq!(batch.updates.len(), 1);
    assert_eq!(batch.updates[0].id, THREAD);
    assert_eq!(batch.updates[0].activity.usage.input, 0);

    // A thread that was itself imported is corrected without appearing in dashboards.
    let mut ingest = ingester();
    import(&mut ingest, vec![threaded()]);
    assert_eq!(agent(&ingest, THREAD).activity.usage.input, 10);
    import(&mut ingest, vec![finished()]);
    assert_eq!(agent(&ingest, THREAD).activity.usage.input, 0);
    assert_eq!(agent(&ingest, AGENT).activity.usage.input, 10);
}

#[test]
fn the_session_and_not_its_subagent_decides_where_it_ran() {
    let mut ingest = ingester();
    let place = |mut frame: TelemetryFrame, name: &str| {
        frame.project.name = name.into();
        frame.workspace.cwd = format!("/{name}");
        frame
    };
    let mut frames = session();
    let subagent = frames.remove(4);
    import(&mut ingest, vec![place(subagent, "elsewhere")]);
    let frames: Vec<_> = frames
        .into_iter()
        .map(|frame| place(frame, "project"))
        .collect();
    import(&mut ingest, frames);
    let imported = agent(&ingest, AGENT);
    assert_eq!(imported.project.name, "project");
    assert_eq!(imported.workspace.cwd, "/project");
    // What was resolved while it ran is better than what its directory shows later.
    let mut start = place(live("run_started", "", 650), "worktree");
    start.workspace.is_worktree = true;
    send(&mut ingest, vec![start, live("run_exited", "", 660)]);
    send(
        &mut ingest,
        vec![place(live("turn_start", "7", 670), "worktree")],
    );
    import_live(
        &mut ingest,
        vec![place(live("turn_start", "8", 680), "project")],
    );
    assert_eq!(agent(&ingest, AGENT).project.name, "worktree");
}

#[test]
fn an_import_from_another_machine_adds_history_without_taking_the_session_over() {
    let mut ingest = ingester();
    import(&mut ingest, session()[..3].to_vec());
    let copies: Vec<_> = (1..)
        .zip(session())
        .map(|(seq, frame)| TelemetryFrame {
            seq,
            env_id: "other".into(),
            environment: EnvironmentInfo {
                id: "other".into(),
                platform: "linux".into(),
                ..Default::default()
            },
            agent_id: format!("other:codex:{SESSION}"),
            ..stored(frame)
        })
        .collect();
    let batch = ingest
        .process_frames("other", &copies, START + 700)
        .unwrap();
    assert!(batch.updates.is_empty());
    let shared = agent(&ingest, AGENT);
    assert_eq!(shared.environment.id, "env");
    assert_eq!(shared.source_environments, ["env", "other"]);
    assert_eq!(shared.activity.lifecycle, LifecycleState::Exited);
    assert_eq!(shared.activity.usage.input, 20);
    assert_eq!(events(&ingest).len(), 6);
}

#[test]
fn a_database_keeps_its_identity_and_another_one_has_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let id = |name: &str| {
        Ingestion::open(dir.path().join(name), Config::default())
            .unwrap()
            .database_id()
            .unwrap()
    };
    let first = id("first.db");
    assert_eq!(first.len(), 32);
    assert_eq!(id("first.db"), first);
    // Observation deletes what was imported, so observers have to import it again.
    let mut ingest = Ingestion::open(dir.path().join("first.db"), Config::default()).unwrap();
    let mut id_in = |mode| {
        ingest.configure_retention(Some(mode)).unwrap();
        ingest.database_id().unwrap()
    };
    assert_eq!(id_in(Retention::Archival), first);
    let observed = id_in(Retention::Observation);
    assert_ne!(observed, first);
    assert_eq!(id_in(Retention::Observation), observed);
    assert_eq!(id_in(Retention::Archival), observed);
    assert_ne!(id("second.db"), first);
}

#[test]
fn events_stored_without_a_source_are_replaced_by_their_imported_session() {
    let mut whole = ingester();
    import(&mut whole, session());
    let unsourced = |frame: TelemetryFrame| TelemetryFrame {
        source: None,
        ..frame
    };
    let mut ingest = ingester();
    send(&mut ingest, session().into_iter().map(unsourced).collect());
    assert_eq!(agent(&ingest, AGENT).activity.usage.input, 20);
    // Retention deletes events and keeps totals.
    ingest
        .connection()
        .execute(
            "DELETE FROM telemetry_events WHERE timestamp<?",
            [START + 250],
        )
        .unwrap();

    // Another machine's copy or a subagent might be incomplete, so neither replaces them.
    let mut copy = stored(live("turn_end", "2", 200));
    copy.seq = 1;
    copy.env_id = "other".into();
    copy.environment.id = "other".into();
    copy.agent_id = format!("other:codex:{SESSION}");
    let mut subagent = stored(session().remove(4));
    subagent.seq = 100;
    for frame in [copy, subagent] {
        let environment = frame.env_id.clone();
        let result = ingest.process_frames(&environment, &[frame], START);
        assert!(matches!(result, Err(Error::Unsourced)));
    }
    assert_eq!(agent(&ingest, AGENT).activity.usage.input, 20);

    import_live(&mut ingest, session());
    for _ in 0..2 {
        let imported = agent(&ingest, AGENT);
        assert_eq!(imported.activity.usage, agent(&whole, AGENT).activity.usage);
        assert_eq!(imported.activity.cost, agent(&whole, AGENT).activity.cost);
        assert_eq!(events(&ingest).len(), 6);
        import(&mut ingest, session());
    }
}

/// An editable record, as OpenCode sends them.
fn revised(event: &str, id: &str, at: i64, revision: &str) -> TelemetryFrame {
    let mut frame = live(event, id, at);
    frame.source.as_mut().unwrap().revision = Some(revision.into());
    frame
}

#[test]
fn an_import_between_two_live_revisions_of_a_prompt_leaves_its_turn_finished() {
    let mut ingest = ingester();
    let turn = vec![
        revised("turn_start", "1", 100, "r1"),
        live("turn_end", "2", 200),
    ];
    send(&mut ingest, turn);
    ingest.tick(START + 60_000).unwrap();
    assert_eq!(agent(&ingest, AGENT).activity.activity, ActivityState::Idle);
    import_live(&mut ingest, vec![revised("turn_start", "1", 100, "r2")]);
    send(&mut ingest, vec![revised("turn_start", "1", 100, "r2")]);
    assert_eq!(agent(&ingest, AGENT).activity.activity, ActivityState::Idle);
}

#[test]
fn a_prompt_that_was_only_imported_starts_its_turn_even_in_a_new_revision() {
    let mut ingest = ingester();
    import(&mut ingest, vec![revised("turn_start", "1", 100, "r1")]);
    send(&mut ingest, vec![revised("turn_start", "1", 100, "r2")]);
    assert_eq!(agent(&ingest, AGENT).activity.activity, ActivityState::Busy);
}

#[test]
fn an_import_restores_events_that_observation_mode_deleted() {
    let mut ingest = ingester();
    send(&mut ingest, session());
    let before = (agent(&ingest, AGENT), events(&ingest));
    ingest
        .connection()
        .execute("DELETE FROM telemetry_events", [])
        .unwrap();
    for _ in 0..2 {
        import(&mut ingest, session());
        let restored = events(&ingest);
        let expected = before
            .1
            .iter()
            .filter(|event| event.source.is_none() && event.event_type != "run_started");
        assert!(
            restored
                .iter()
                .map(|event| (&event.event_type, event.timestamp, &event.data))
                .eq(expected.map(|event| (&event.event_type, event.timestamp, &event.data)))
        );
        assert_eq!(agent(&ingest, AGENT), before.0);
    }
}

#[test]
fn a_finished_turn_without_sources_stays_finished_after_its_import() {
    for revision in ["r1", "r2"] {
        let mut ingest = ingester();
        let mut turn = vec![live("turn_start", "1", 100), live("turn_end", "2", 200)];
        turn.iter_mut().for_each(|frame| frame.source = None);
        send(&mut ingest, turn);
        ingest.tick(START + 60_000).unwrap();
        import_live(
            &mut ingest,
            vec![
                revised("turn_start", "1", 100, "r1"),
                live("turn_end", "2", 200),
            ],
        );
        let resent = vec![
            revised("turn_start", "1", 100, revision),
            live("turn_end", "2", 200),
        ];
        let batch = send(&mut ingest, resent);
        assert_eq!(batch.updates.len(), usize::from(revision == "r2"));
        assert!(batch.summaries.is_empty());
        assert_eq!(agent(&ingest, AGENT).activity.activity, ActivityState::Idle);
    }
}

#[test]
fn dashboards_learn_that_unmatched_totals_are_gone_even_if_every_event_is_known() {
    let mut ingest = ingester();
    let mut unsourced = live("turn_end", "", 200);
    unsourced.source = None;
    send(&mut ingest, vec![live("turn_end", "2", 200), unsourced]);
    assert_eq!(agent(&ingest, AGENT).activity.usage.input, 20);
    import_live(&mut ingest, vec![live("turn_end", "2", 200)]);
    assert_eq!(agent(&ingest, AGENT).activity.usage.input, 10);
}
